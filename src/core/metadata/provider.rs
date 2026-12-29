use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{ReleaseCandidate, ReleaseTrack};

pub const USER_AGENT: &str = "chevelle/0.2.0 (https://github.com/ArthurWillers/chevelle)";
const MUSICBRAINZ_MIN_INTERVAL: Duration = Duration::from_millis(1050);

/// Chromaprint fingerprint output from `fpcalc -json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioFingerprint {
    pub duration: f64,
    pub fingerprint: String,
}

/// Check if `fpcalc` (Chromaprint) is available in PATH.
pub fn find_fpcalc() -> Option<PathBuf> {
    which::which("fpcalc").ok()
}

/// Human-friendly warning when `fpcalc` is missing.
pub fn fpcalc_missing_warning() -> String {
    "fpcalc (Chromaprint) is not installed; falling back to lower-confidence text search. \
     Install chromaprint (Arch: sudo pacman -S chromaprint | Debian/Ubuntu: sudo apt install libchromaprint-tools | Fedora: sudo dnf install chromaprint-tools)."
        .to_string()
}

/// Run `fpcalc -json <path>` to compute Chromaprint fingerprint.
pub async fn run_fpcalc(
    fpcalc_bin: &Path,
    audio_path: &Path,
) -> Result<AudioFingerprint, ChevelleError> {
    let output = Command::new(fpcalc_bin)
        .args(["-json", &audio_path.to_string_lossy()])
        .output()
        .await?;

    if !output.status.success() {
        return Err(ChevelleError::ProcessFailed {
            tool: "fpcalc".to_string(),
            code: output.status.code(),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    serde_json::from_slice::<AudioFingerprint>(&output.stdout)
        .map_err(|e| ChevelleError::InvalidArgument(format!("Invalid fpcalc JSON output: {e}")))
}

/// Disk cache for AcoustID / MusicBrainz JSON responses.
#[derive(Debug, Clone)]
pub struct MetadataCache {
    dir: PathBuf,
}

impl MetadataCache {
    pub fn default_cache_dir() -> PathBuf {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("chevelle").join("metadata");
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(".cache/chevelle/metadata")
    }

    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn key_path(&self, namespace: &str, key: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(namespace.as_bytes());
        hasher.update(b":");
        hasher.update(key.as_bytes());
        let hex = format!("{:x}", hasher.finalize());
        self.dir.join(format!("{namespace}-{}.json", &hex[..24]))
    }

    pub fn get(&self, namespace: &str, key: &str) -> Option<String> {
        let path = self.key_path(namespace, key);
        let body = std::fs::read_to_string(&path).ok()?;
        if is_error_payload(&body) {
            // Invalidate poisoned error responses cached by older versions.
            let _ = std::fs::remove_file(&path);
            return None;
        }
        Some(body)
    }

    pub fn put(&self, namespace: &str, key: &str, body: &str) {
        if is_error_payload(body) {
            return;
        }
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = std::fs::write(self.key_path(namespace, key), body);
        }
    }
}

/// Online metadata client for AcoustID, MusicBrainz (1 req/s rate-limited), and Cover Art Archive.
pub struct OnlineMetadataClient {
    http: reqwest::Client,
    cache: MetadataCache,
    acoustid_api_key: Option<String>,
    last_mb_request: Mutex<Option<Instant>>,
}

impl OnlineMetadataClient {
    pub fn new(acoustid_api_key: Option<String>) -> Result<Self, ChevelleError> {
        Self::with_cache_dir(acoustid_api_key, MetadataCache::default_cache_dir())
    }

    pub fn with_cache_dir(
        acoustid_api_key: Option<String>,
        cache_dir: PathBuf,
    ) -> Result<Self, ChevelleError> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;

        Ok(Self {
            http,
            cache: MetadataCache::new(cache_dir),
            acoustid_api_key: acoustid_api_key.filter(|k| !k.trim().is_empty()),
            last_mb_request: Mutex::new(None),
        })
    }

    pub fn has_acoustid_key(&self) -> bool {
        self.acoustid_api_key.is_some()
    }

    async fn respect_mb_rate_limit(&self) {
        let mut guard = self.last_mb_request.lock().await;
        if let Some(prev) = *guard {
            let elapsed = prev.elapsed();
            if elapsed < MUSICBRAINZ_MIN_INTERVAL {
                tokio::time::sleep(MUSICBRAINZ_MIN_INTERVAL - elapsed).await;
            }
        }
        *guard = Some(Instant::now());
    }

    /// Lookup recording MBIDs and scores via AcoustID using Chromaprint fingerprint.
    pub async fn lookup_acoustid(
        &self,
        fp: &AudioFingerprint,
    ) -> Result<Vec<(String, f64)>, ChevelleError> {
        let Some(ref api_key) = self.acoustid_api_key else {
            return Ok(Vec::new());
        };

        let cache_key = format!("{}:{}", fp.duration.round() as u64, fp.fingerprint);
        if let Some(cached) = self.cache.get("acoustid", &cache_key) {
            return parse_acoustid_response(200, &cached);
        }

        let resp = self
            .http
            .get("https://api.acoustid.org/v2/lookup")
            .query(&[
                ("client", api_key.as_str()),
                ("meta", "recordings"),
                ("duration", &format!("{}", fp.duration.round() as u64)),
                ("fingerprint", fp.fingerprint.as_str()),
            ])
            .send()
            .await
            .map_err(|e| {
                // Never include the request URL so the AcoustID API key cannot leak into logs/errors.
                ChevelleError::InvalidArgument(format!(
                    "AcoustID request failed: {}",
                    e.without_url()
                ))
            })?;

        let status = resp.status();
        let text = resp.text().await.map_err(|e| {
            ChevelleError::InvalidArgument(format!("AcoustID read failed: {}", e.without_url()))
        })?;

        let recordings = parse_acoustid_response(status.as_u16(), &text)?;
        self.cache.put("acoustid", &cache_key, &text);
        Ok(recordings)
    }

    /// Fetch MusicBrainz release candidates for a recording MBID.
    pub async fn fetch_releases_for_recording(
        &self,
        recording_mbid: &str,
        confidence: f64,
        from_text_fallback: bool,
    ) -> Result<Vec<ReleaseCandidate>, ChevelleError> {
        let body = if let Some(cached) = self.cache.get("mb-recording", recording_mbid) {
            cached
        } else {
            self.respect_mb_rate_limit().await;
            let url = format!(
                "https://musicbrainz.org/ws/2/recording/{recording_mbid}?inc=releases+release-groups+artists+isrcs&fmt=json"
            );
            let resp = self.http.get(&url).send().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz request failed: {e}"))
            })?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz read failed: {e}"))
            })?;
            validate_mb_response(status.as_u16(), &text)?;
            self.cache.put("mb-recording", recording_mbid, &text);
            text
        };

        let release_ids = extract_release_ids_from_recording(&body);
        let mut candidates = Vec::new();
        for rid in release_ids.into_iter().take(6) {
            if let Ok(Some(cand)) = self
                .fetch_release_details(&rid, confidence, from_text_fallback)
                .await
            {
                candidates.push(cand);
            }
        }
        Ok(candidates)
    }

    /// Text-only fallback search on MusicBrainz when fpcalc/AcoustID key is unavailable.
    pub async fn search_recording_by_text(
        &self,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> Result<Vec<(String, f64)>, ChevelleError> {
        let mut parts = vec![format!("recording:\"{}\"", title.replace('"', " "))];
        if let Some(a) = artist.filter(|s| !s.trim().is_empty()) {
            parts.push(format!("artist:\"{}\"", a.replace('"', " ")));
        }
        if let Some(al) = album.filter(|s| !s.trim().is_empty()) {
            parts.push(format!("release:\"{}\"", al.replace('"', " ")));
        }
        let query = parts.join(" AND ");

        let body = if let Some(cached) = self.cache.get("mb-search", &query) {
            cached
        } else {
            self.respect_mb_rate_limit().await;
            let resp = self
                .http
                .get("https://musicbrainz.org/ws/2/recording")
                .query(&[("query", query.as_str()), ("limit", "5"), ("fmt", "json")])
                .send()
                .await
                .map_err(|e| {
                    ChevelleError::InvalidArgument(format!("MusicBrainz search failed: {e}"))
                })?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz read failed: {e}"))
            })?;
            validate_mb_response(status.as_u16(), &text)?;
            self.cache.put("mb-search", &query, &text);
            text
        };

        Ok(parse_mb_search_recordings(&body))
    }

    /// Fetch full MusicBrainz release details including media/tracks, release-group, and genres.
    pub async fn fetch_release_details(
        &self,
        release_mbid: &str,
        confidence: f64,
        from_text_fallback: bool,
    ) -> Result<Option<ReleaseCandidate>, ChevelleError> {
        let body = if let Some(cached) = self.cache.get("mb-release", release_mbid) {
            cached
        } else {
            self.respect_mb_rate_limit().await;
            let url = format!(
                "https://musicbrainz.org/ws/2/release/{release_mbid}?inc=recordings+artist-credits+release-groups+genres+isrcs&fmt=json"
            );
            let resp = self.http.get(&url).send().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz release failed: {e}"))
            })?;
            let status = resp.status();
            if status.as_u16() == 404 {
                return Ok(None);
            }
            let text = resp.text().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz read failed: {e}"))
            })?;
            validate_mb_response(status.as_u16(), &text)?;
            self.cache.put("mb-release", release_mbid, &text);
            text
        };

        Ok(parse_mb_release_json(&body, confidence, from_text_fallback))
    }

    /// Fetch official front cover art from Cover Art Archive for the chosen release,
    /// falling back to its release-group. Never uses generic image search.
    pub async fn fetch_cover_art(
        &self,
        release_mbid: &str,
        release_group_mbid: &str,
    ) -> Option<(Vec<u8>, String)> {
        let urls = [
            format!("https://coverartarchive.org/release/{release_mbid}/front-500"),
            format!("https://coverartarchive.org/release/{release_mbid}/front"),
            format!("https://coverartarchive.org/release-group/{release_group_mbid}/front-500"),
            format!("https://coverartarchive.org/release-group/{release_group_mbid}/front"),
        ];

        for url in urls {
            if let Ok(resp) = self.http.get(&url).send().await
                && resp.status().is_success()
                && let Ok(bytes) = resp.bytes().await
                && !bytes.is_empty()
            {
                return Some((bytes.to_vec(), url));
            }
        }
        None
    }
}

/// Clean a yt-dlp / raw filename stem into `(Option<artist>, clean_title)` for MusicBrainz text fallback.
/// Handles `--restrict-filenames` patterns such as `01_Bon_Jovi_-_Livin_On_A_Prayer_Official_Music_Video`.
pub fn parse_filename_query(stem: &str) -> (Option<String>, String) {
    // Strip leading track numbers like "01_", "01 - ", "01."
    let mut s = stem.trim().to_string();
    let trimmed_num = s.trim_start_matches(|c: char| c.is_ascii_digit());
    if trimmed_num.len() < s.len() {
        let rest = trimmed_num.trim_start_matches(['_', '-', '.', ' ']);
        if !rest.is_empty() {
            s = rest.to_string();
        }
    }

    // Split on " - " or "_-_" to separate Artist and Title when present
    let (artist_raw, title_raw) = if let Some((a, t)) = s.split_once("_-_") {
        (Some(a.to_string()), t.to_string())
    } else if let Some((a, t)) = s.split_once(" - ") {
        (Some(a.to_string()), t.to_string())
    } else {
        (None, s)
    };

    let clean_part = |raw: &str| -> String {
        let replaced = raw.replace('_', " ").replace(['(', ')', '[', ']'], " ");
        // Strip multi-word YouTube/video phrases first (case-insensitive)
        let phrases = [
            "official music video",
            "official lyric video",
            "official video",
            "official audio",
            "music video",
            "lyric video",
        ];
        let mut out = replaced;
        for phrase in phrases {
            loop {
                let lower = out.to_lowercase();
                let Some(pos) = lower.find(phrase) else {
                    break;
                };
                let mut rebuilt = String::with_capacity(out.len());
                rebuilt.push_str(&out[..pos]);
                rebuilt.push(' ');
                rebuilt.push_str(&out[pos + phrase.len()..]);
                out = rebuilt;
            }
        }
        // Strip standalone noise tokens by word boundary so real words are never mangled
        let noise_words = ["lyrics", "remastered", "remaster", "4k", "uhd", "hd", "hq"];
        let cleaned = out
            .split_whitespace()
            .filter(|w| {
                let lw = w.to_lowercase();
                if noise_words.contains(&lw.as_str()) {
                    return false;
                }
                !(w.len() == 4
                    && w.chars().all(|c| c.is_ascii_digit())
                    && (*w >= "1950" && *w <= "2099"))
            })
            .collect::<Vec<_>>()
            .join(" ");
        cleaned.trim().to_string()
    };

    let artist = artist_raw.map(|a| clean_part(&a)).filter(|a| !a.is_empty());
    let title = clean_part(&title_raw);
    (artist, title)
}

/// Official Cover Art Archive URL for a release.
pub fn cover_art_archive_url(release_mbid: &str) -> String {
    format!("https://coverartarchive.org/release/{release_mbid}/front-500")
}

/// Returns true if a cached/raw API body is invalid JSON or represents an API error
/// (e.g. AcoustID `{"status":"error",...}` or MusicBrainz `{"error":...}`).
pub fn is_error_payload(body: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        return true;
    };
    if val.get("status").and_then(|s| s.as_str()) == Some("error") {
        return true;
    }
    if val.get("error").is_some() {
        return true;
    }
    false
}

/// Validate and parse an AcoustID HTTP response. Never returns `Ok(vec![])` on HTTP or API errors.
pub fn parse_acoustid_response(
    status_code: u16,
    body: &str,
) -> Result<Vec<(String, f64)>, ChevelleError> {
    let val = serde_json::from_str::<serde_json::Value>(body).map_err(|_| {
        ChevelleError::InvalidArgument(format!(
            "AcoustID returned an unreadable response (HTTP {status_code})."
        ))
    })?;

    let is_api_error = val.get("status").and_then(|s| s.as_str()) == Some("error");
    if !(200..300).contains(&status_code) || is_api_error {
        let err_obj = val.get("error");
        let code = err_obj.and_then(|e| e.get("code")).and_then(|c| c.as_i64());
        let msg = err_obj
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown AcoustID error");

        if code == Some(4) || msg.to_lowercase().contains("invalid api key") {
            return Err(ChevelleError::InvalidArgument(
                "AcoustID API key is invalid — create a free Application API key at \
                 https://acoustid.org/new-application and update it in Settings."
                    .to_string(),
            ));
        }

        return Err(ChevelleError::InvalidArgument(format!(
            "AcoustID API error (HTTP {status_code}): {msg}"
        )));
    }

    Ok(parse_acoustid_recordings(body))
}

fn validate_mb_response(status_code: u16, body: &str) -> Result<(), ChevelleError> {
    if !(200..300).contains(&status_code) {
        let api_msg = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string));
        let detail = api_msg.unwrap_or_else(|| format!("HTTP {status_code}"));
        return Err(ChevelleError::InvalidArgument(format!(
            "MusicBrainz API error ({detail})"
        )));
    }
    if is_error_payload(body) {
        return Err(ChevelleError::InvalidArgument(
            "MusicBrainz returned an error payload".to_string(),
        ));
    }
    Ok(())
}

/// Parse AcoustID lookup response into `(recording_mbid, score)` pairs.
pub fn parse_acoustid_recordings(json: &str) -> Vec<(String, f64)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(results) = val.get("results").and_then(|r| r.as_array()) {
        for item in results {
            let score = item.get("score").and_then(|s| s.as_f64()).unwrap_or(0.0);
            if let Some(recs) = item.get("recordings").and_then(|r| r.as_array()) {
                for rec in recs {
                    if let Some(id) = rec.get("id").and_then(|s| s.as_str()) {
                        out.push((id.to_string(), score));
                    }
                }
            }
        }
    }
    out
}

/// Parse MusicBrainz text search recordings into `(recording_mbid, normalized_score)`.
pub fn parse_mb_search_recordings(json: &str) -> Vec<(String, f64)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(recs) = val.get("recordings").and_then(|r| r.as_array()) {
        for rec in recs {
            let score = rec.get("score").and_then(|s| s.as_f64()).unwrap_or(0.0) / 100.0;
            if let Some(id) = rec.get("id").and_then(|s| s.as_str()) {
                // Cap text-only confidence below auto-select threshold.
                out.push((id.to_string(), (score * 0.75).min(0.75)));
            }
        }
    }
    out
}

fn extract_release_ids_from_recording(json: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    val.get("releases")
        .and_then(|r| r.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|rel| rel.get("id").and_then(|s| s.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Parse MusicBrainz `/ws/2/release/<mbid>` JSON into a `ReleaseCandidate`.
pub fn parse_mb_release_json(
    json: &str,
    confidence: f64,
    from_text_fallback: bool,
) -> Option<ReleaseCandidate> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let release_mbid = val.get("id")?.as_str()?.to_string();
    let title = val.get("title")?.as_str()?.to_string();
    let status = val
        .get("status")
        .and_then(|s| s.as_str())
        .map(str::to_string);
    let date = val.get("date").and_then(|s| s.as_str()).map(str::to_string);
    let country = val
        .get("country")
        .and_then(|s| s.as_str())
        .map(str::to_string);

    let rg = val.get("release-group");
    let release_group_mbid = rg
        .and_then(|g| g.get("id"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let primary_type = rg
        .and_then(|g| g.get("primary-type"))
        .and_then(|s| s.as_str())
        .map(str::to_string);
    let secondary_types = rg
        .and_then(|g| g.get("secondary-types"))
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let first_release_date = rg
        .and_then(|g| g.get("first-release-date"))
        .and_then(|s| s.as_str())
        .map(str::to_string);

    let album_artist = format_artist_credit(val.get("artist-credit"))
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let genre = val
        .get("genres")
        .and_then(|g| g.as_array())
        .or_else(|| rg.and_then(|g| g.get("genres")).and_then(|g| g.as_array()))
        .and_then(|arr| arr.first())
        .and_then(|g| g.get("name"))
        .and_then(|s| s.as_str())
        .map(str::to_string);

    let media = val.get("media").and_then(|m| m.as_array());
    let disc_count = media.map(|m| m.len() as u32).unwrap_or(1).max(1);

    let mut tracks = Vec::new();
    if let Some(media_arr) = media {
        for (m_idx, medium) in media_arr.iter().enumerate() {
            let disc_number = medium
                .get("position")
                .and_then(|p| p.as_u64())
                .map(|p| p as u32)
                .unwrap_or((m_idx + 1) as u32);
            if let Some(track_arr) = medium.get("tracks").and_then(|t| t.as_array()) {
                for (t_idx, tr) in track_arr.iter().enumerate() {
                    let rec = tr.get("recording");
                    let recording_mbid = rec
                        .and_then(|r| r.get("id"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    let track_title = tr
                        .get("title")
                        .and_then(|s| s.as_str())
                        .or_else(|| rec.and_then(|r| r.get("title")).and_then(|s| s.as_str()))
                        .unwrap_or("Unknown Track")
                        .to_string();
                    let track_artist = format_artist_credit(
                        tr.get("artist-credit")
                            .or_else(|| rec.and_then(|r| r.get("artist-credit"))),
                    )
                    .unwrap_or_else(|| album_artist.clone());
                    let track_number = tr
                        .get("position")
                        .and_then(|p| p.as_u64())
                        .map(|p| p as u32)
                        .unwrap_or((t_idx + 1) as u32);
                    let duration_seconds = tr
                        .get("length")
                        .or_else(|| rec.and_then(|r| r.get("length")))
                        .and_then(|ms| ms.as_f64())
                        .map(|ms| ms / 1000.0);
                    let isrc = rec
                        .and_then(|r| r.get("isrcs"))
                        .and_then(|a| a.as_array())
                        .and_then(|a| a.first())
                        .and_then(|s| s.as_str())
                        .map(str::to_string);

                    tracks.push(ReleaseTrack {
                        recording_mbid,
                        title: track_title,
                        artist: track_artist,
                        track_number,
                        disc_number,
                        duration_seconds,
                        isrc,
                    });
                }
            }
        }
    }

    Some(ReleaseCandidate {
        release_mbid,
        release_group_mbid,
        title,
        album_artist,
        primary_type,
        secondary_types,
        status,
        date,
        first_release_date,
        country,
        disc_count,
        tracks,
        genre,
        match_confidence: confidence,
        from_text_fallback,
    })
}

fn format_artist_credit(credit: Option<&serde_json::Value>) -> Option<String> {
    let arr = credit?.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let mut out = String::new();
    for item in arr {
        if let Some(name) = item.get("name").and_then(|s| s.as_str()).or_else(|| {
            item.get("artist")
                .and_then(|a| a.get("name"))
                .and_then(|s| s.as_str())
        }) {
            out.push_str(name);
        }
        if let Some(join) = item.get("joinphrase").and_then(|s| s.as_str()) {
            out.push_str(join);
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{
    FileTagPlan, ReleaseCandidate, ReleaseTrack, artists_compatible, format_clean_filename,
    has_compilation_title_pattern, is_alternate_version_title, is_deluxe_or_remaster_edition,
    normalize_title, titles_compatible,
};
use crate::core::metadata::tagger::TagSnapshot;

pub const USER_AGENT: &str = "chevelle/0.2.0 (https://github.com/ArthurWillers/chevelle)";
const MUSICBRAINZ_MIN_INTERVAL: Duration = Duration::from_millis(1050);

/// Release-group summary embedded in AcoustID `meta=recordings+releasegroups` responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcoustIdReleaseGroup {
    pub id: String,
    pub title: String,
    pub primary_type: Option<String>,
    pub secondary_types: Vec<String>,
    pub artists: Vec<String>,
}

/// Recording match returned by AcoustID or MusicBrainz text search, including optional metadata
/// used to reject false-positive fingerprint matches before fetching releases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingMatch {
    pub mbid: String,
    pub score: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    #[serde(default)]
    pub release_groups: Vec<AcoustIdReleaseGroup>,
}

/// Unified track search result returned by `chevelle search-track --json` (iTunes / MusicBrainz).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackSearchResult {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub genre: Option<String>,
    pub release_mbid: Option<String>,
    pub release_group_mbid: Option<String>,
    pub recording_mbid: Option<String>,
    pub cover_art_url: Option<String>,
    pub external_url: Option<String>,
    pub canonical_score: i32,
}

impl TrackSearchResult {
    /// Convert this search result into a `FileTagPlan` ready for `Before / After Preview`.
    pub fn to_file_tag_plan(
        &self,
        file_path: PathBuf,
        before: TagSnapshot,
        matched_by: &str,
    ) -> FileTagPlan {
        let after = TagSnapshot {
            title: Some(self.title.clone()),
            artist: Some(self.artist.clone()),
            album: Some(self.album.clone()),
            album_artist: Some(self.album_artist.clone()),
            year: self.year,
            track_number: self.track_number,
            track_total: self.track_total,
            disc_number: self.disc_number.or(Some(1)),
            disc_total: self.disc_total.or(Some(1)),
            genre: self.genre.clone().or_else(|| before.genre.clone()),
            isrc: before.isrc.clone(),
            recording_mbid: self.recording_mbid.clone(),
            release_mbid: self.release_mbid.clone(),
            has_cover: self.cover_art_url.is_some() || before.has_cover,
            cover_summary: before.cover_summary.clone(),
        };
        let proposed_filename = format_clean_filename(&after, &file_path);
        FileTagPlan {
            path: file_path,
            before,
            after,
            matched_by: matched_by.to_string(),
            cover_art_url: self.cover_art_url.clone(),
            release_group_mbid: self.release_group_mbid.clone(),
            proposed_filename,
        }
    }
}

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

    /// Perform a rate-limited GET to MusicBrainz, retrying once on HTTP 503/429 after 2s.
    /// Returns `Ok(None)` on HTTP 404.
    async fn mb_get_text(
        &self,
        url: &str,
        query: &[(&str, &str)],
    ) -> Result<Option<String>, ChevelleError> {
        for attempt in 0..2 {
            self.respect_mb_rate_limit().await;
            let mut req = self.http.get(url);
            if !query.is_empty() {
                req = req.query(query);
            }
            let resp = req.send().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz request failed: {e}"))
            })?;
            let status = resp.status();
            let code = status.as_u16();
            if code == 404 {
                return Ok(None);
            }
            let text = resp.text().await.map_err(|e| {
                ChevelleError::InvalidArgument(format!("MusicBrainz read failed: {e}"))
            })?;
            if (code == 503 || code == 429) && attempt == 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            validate_mb_response(code, &text)?;
            return Ok(Some(text));
        }
        Ok(None)
    }

    /// Lookup recording MBIDs and scores via AcoustID using Chromaprint fingerprint.
    pub async fn lookup_acoustid(
        &self,
        fp: &AudioFingerprint,
    ) -> Result<Vec<(String, f64)>, ChevelleError> {
        let matches = self.lookup_acoustid_matches(fp).await?;
        Ok(matches.into_iter().map(|m| (m.mbid, m.score)).collect())
    }

    /// Lookup recording matches (MBID, score, title, artist) via AcoustID.
    pub async fn lookup_acoustid_matches(
        &self,
        fp: &AudioFingerprint,
    ) -> Result<Vec<RecordingMatch>, ChevelleError> {
        let Some(ref api_key) = self.acoustid_api_key else {
            return Ok(Vec::new());
        };

        let cache_key = format!("{}:{}", fp.duration.round() as u64, fp.fingerprint);
        if let Some(cached) = self.cache.get("acoustid-rg", &cache_key) {
            return parse_acoustid_matches_response(200, &cached);
        }

        let resp = self
            .http
            .get("https://api.acoustid.org/v2/lookup")
            .query(&[
                ("client", api_key.as_str()),
                ("meta", "recordings+releasegroups"),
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

        let matches = parse_acoustid_matches_response(status.as_u16(), &text)?;
        self.cache.put("acoustid-rg", &cache_key, &text);
        Ok(matches)
    }

    /// Fetch MusicBrainz release candidates for a recording MBID, prioritizing Official studio Albums
    /// BEFORE capping requests so famous hits aren't buried behind compilations/singles.
    pub async fn fetch_releases_for_recording(
        &self,
        recording_mbid: &str,
        confidence: f64,
        from_text_fallback: bool,
    ) -> Result<Vec<ReleaseCandidate>, ChevelleError> {
        let body = if let Some(cached) = self.cache.get("mb-recording", recording_mbid) {
            cached
        } else {
            let url = format!(
                "https://musicbrainz.org/ws/2/recording/{recording_mbid}?inc=releases+release-groups+artists+isrcs&fmt=json"
            );
            let Some(text) = self.mb_get_text(&url, &[]).await? else {
                return Ok(Vec::new());
            };
            self.cache.put("mb-recording", recording_mbid, &text);
            text
        };

        let release_ids = select_prioritized_release_ids(&body, 8);
        let mut candidates = Vec::new();
        for rid in release_ids {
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
        let matches = self
            .search_recording_matches_by_text(title, artist, album)
            .await?;
        Ok(matches.into_iter().map(|m| (m.mbid, m.score)).collect())
    }

    /// Text-only fallback search returning full `RecordingMatch` entries (with title & artist).
    pub async fn search_recording_matches_by_text(
        &self,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> Result<Vec<RecordingMatch>, ChevelleError> {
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
            let Some(text) = self
                .mb_get_text(
                    "https://musicbrainz.org/ws/2/recording",
                    &[("query", query.as_str()), ("limit", "5"), ("fmt", "json")],
                )
                .await?
            else {
                return Ok(Vec::new());
            };
            self.cache.put("mb-search", &query, &text);
            text
        };

        Ok(parse_mb_search_matches(&body))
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
            let url = format!(
                "https://musicbrainz.org/ws/2/release/{release_mbid}?inc=recordings+artist-credits+release-groups+genres+isrcs&fmt=json"
            );
            let Some(text) = self.mb_get_text(&url, &[]).await? else {
                return Ok(None);
            };
            self.cache.put("mb-release", release_mbid, &text);
            text
        };

        Ok(parse_mb_release_json(&body, confidence, from_text_fallback))
    }

    /// Search iTunes Search API (zero-key, fast, typo-tolerant, crisp artwork) as fallback or manual search.
    pub async fn search_itunes_tracks(
        &self,
        term: &str,
        expected_artist: Option<&str>,
        expected_title: Option<&str>,
        limit: usize,
    ) -> Result<Vec<TrackSearchResult>, ChevelleError> {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let limit_str = limit.clamp(1, 25).to_string();
        let cache_key = format!("{trimmed}|{limit_str}");
        let body = if let Some(cached) = self.cache.get("itunes-search", &cache_key) {
            cached
        } else {
            let resp = self
                .http
                .get("https://itunes.apple.com/search")
                .query(&[
                    ("term", trimmed),
                    ("media", "music"),
                    ("entity", "song"),
                    ("limit", limit_str.as_str()),
                ])
                .send()
                .await
                .map_err(|e| {
                    ChevelleError::InvalidArgument(format!("iTunes search failed: {e}"))
                })?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| ChevelleError::InvalidArgument(format!("iTunes read failed: {e}")))?;
            if !status.is_success() {
                return Err(ChevelleError::InvalidArgument(format!(
                    "iTunes Search API error (HTTP {})",
                    status.as_u16()
                )));
            }
            self.cache.put("itunes-search", &cache_key, &text);
            text
        };

        Ok(parse_itunes_search_json_with_query(
            &body,
            Some(trimmed),
            expected_artist,
            expected_title,
        ))
    }

    /// Fetch Deezer album metadata (year, compilation flag, track total, genre, track numbers).
    pub async fn fetch_deezer_album_meta(&self, album_id: u64) -> Option<DeezerAlbumMeta> {
        let key = album_id.to_string();
        let body = if let Some(cached) = self.cache.get("deezer-album", &key) {
            cached
        } else {
            let url = format!("https://api.deezer.com/album/{album_id}");
            let resp = self.http.get(&url).send().await.ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let text = resp.text().await.ok()?;
            if is_error_payload(&text) {
                return None;
            }
            self.cache.put("deezer-album", &key, &text);
            text
        };
        parse_deezer_album_meta(&body)
    }

    /// Search Deezer public API (zero-key, fast, 500x500 covers) and enrich top 5 unique albums
    /// with release year, compilation detection, track numbers, and genre.
    pub async fn search_deezer_tracks(
        &self,
        term: &str,
        expected_artist: Option<&str>,
        expected_title: Option<&str>,
        limit: usize,
    ) -> Result<Vec<TrackSearchResult>, ChevelleError> {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let limit_str = limit.clamp(1, 25).to_string();
        let cache_key = format!("{trimmed}|{limit_str}");
        let body = if let Some(cached) = self.cache.get("deezer-search", &cache_key) {
            cached
        } else {
            let resp = self
                .http
                .get("https://api.deezer.com/search")
                .query(&[("q", trimmed), ("limit", limit_str.as_str())])
                .send()
                .await
                .map_err(|e| {
                    ChevelleError::InvalidArgument(format!("Deezer search failed: {e}"))
                })?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| ChevelleError::InvalidArgument(format!("Deezer read failed: {e}")))?;
            if !status.is_success() || is_error_payload(&text) {
                return Err(ChevelleError::InvalidArgument(format!(
                    "Deezer Search API error (HTTP {})",
                    status.as_u16()
                )));
            }
            self.cache.put("deezer-search", &cache_key, &text);
            text
        };

        let mut parsed =
            parse_deezer_search_json(&body, Some(trimmed), expected_artist, expected_title);

        let mut album_ids = Vec::new();
        for (_, aid, _) in &parsed {
            if let Some(id) = *aid
                && !album_ids.contains(&id)
            {
                album_ids.push(id);
                if album_ids.len() >= 5 {
                    break;
                }
            }
        }

        let mut metas = std::collections::HashMap::<u64, DeezerAlbumMeta>::new();
        for id in album_ids {
            if let Some(meta) = self.fetch_deezer_album_meta(id).await {
                metas.insert(id, meta);
            }
        }

        let mut results: Vec<TrackSearchResult> = parsed
            .drain(..)
            .map(|(mut r, aid, tid)| {
                if let Some(id) = aid
                    && let Some(meta) = metas.get(&id)
                {
                    if meta.year.is_some() {
                        r.year = meta.year;
                    }
                    if meta.track_total.is_some() {
                        r.track_total = meta.track_total;
                    }
                    if let Some(ref aa) = meta.album_artist
                        && !aa.is_empty()
                    {
                        r.album_artist = aa.clone();
                    }
                    if meta.genre.is_some() {
                        r.genre = meta.genre.clone();
                    }
                    if let Some(t) = tid
                        && let Some(&pos) = meta.track_positions.get(&t)
                    {
                        r.track_number = Some(pos);
                    }
                    let mut score = score_search_track_result(
                        &r.title,
                        &r.artist,
                        &r.album,
                        &r.album_artist,
                        r.year,
                        Some(trimmed),
                        expected_artist,
                        expected_title,
                    );
                    if meta.is_compilation {
                        score -= 150;
                    }
                    r.canonical_score = score;
                }
                r
            })
            .collect();

        results.sort_by(|a, b| {
            b.canonical_score
                .cmp(&a.canonical_score)
                .then_with(|| a.year.unwrap_or(u32::MAX).cmp(&b.year.unwrap_or(u32::MAX)))
        });
        Ok(results)
    }

    /// Download cover art from an allowed official host (`coverartarchive.org` or `*.mzstatic.com`).
    pub async fn fetch_cover_art_url(&self, url: &str) -> Option<Vec<u8>> {
        if !is_allowed_cover_url(url) {
            return None;
        }
        let resp = self.http.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        if bytes.is_empty() {
            None
        } else {
            Some(bytes.to_vec())
        }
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
            "official video clip",
            "official video",
            "official audio",
            "music video",
            "lyric video",
            "video clip",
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
        let noise_words = [
            "official",
            "video",
            "lyrics",
            "remastered",
            "remaster",
            "version",
            "4k",
            "uhd",
            "hd",
            "hq",
        ];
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

/// Validate and parse an AcoustID HTTP response into full `RecordingMatch` entries.
pub fn parse_acoustid_matches_response(
    status_code: u16,
    body: &str,
) -> Result<Vec<RecordingMatch>, ChevelleError> {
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

    let mut out = Vec::new();
    if let Some(results) = val.get("results").and_then(|r| r.as_array()) {
        for item in results {
            let score = item.get("score").and_then(|s| s.as_f64()).unwrap_or(0.0);
            if let Some(recs) = item.get("recordings").and_then(|r| r.as_array()) {
                for rec in recs {
                    if let Some(id) = rec.get("id").and_then(|s| s.as_str()) {
                        let title = rec
                            .get("title")
                            .and_then(|s| s.as_str())
                            .map(str::to_string);
                        let artist = rec
                            .get("artists")
                            .and_then(|a| a.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|a| a.get("name").and_then(|s| s.as_str()))
                                    .collect::<Vec<_>>()
                                    .join(" & ")
                            })
                            .filter(|s| !s.is_empty());
                        let release_groups = rec
                            .get("releasegroups")
                            .and_then(|rgs| rgs.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|rg| {
                                        let rg_id = rg.get("id")?.as_str()?.to_string();
                                        let rg_title = rg
                                            .get("title")
                                            .and_then(|s| s.as_str())
                                            .unwrap_or("")
                                            .to_string();
                                        let primary_type = rg
                                            .get("type")
                                            .and_then(|s| s.as_str())
                                            .map(str::to_string);
                                        let secondary_types = rg
                                            .get("secondarytypes")
                                            .and_then(|a| a.as_array())
                                            .map(|sa| {
                                                sa.iter()
                                                    .filter_map(|v| v.as_str().map(str::to_string))
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        let artists = rg
                                            .get("artists")
                                            .and_then(|a| a.as_array())
                                            .map(|aa| {
                                                aa.iter()
                                                    .filter_map(|v| {
                                                        v.get("name")
                                                            .and_then(|s| s.as_str())
                                                            .map(str::to_string)
                                                    })
                                                    .collect()
                                            })
                                            .unwrap_or_default();
                                        Some(AcoustIdReleaseGroup {
                                            id: rg_id,
                                            title: rg_title,
                                            primary_type,
                                            secondary_types,
                                            artists,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        out.push(RecordingMatch {
                            mbid: id.to_string(),
                            score,
                            title,
                            artist,
                            release_groups,
                        });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Validate and parse an AcoustID HTTP response. Never returns `Ok(vec![])` on HTTP or API errors.
pub fn parse_acoustid_response(
    status_code: u16,
    body: &str,
) -> Result<Vec<(String, f64)>, ChevelleError> {
    let matches = parse_acoustid_matches_response(status_code, body)?;
    Ok(matches.into_iter().map(|m| (m.mbid, m.score)).collect())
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

/// Parse MusicBrainz text search recordings into full `RecordingMatch` entries.
pub fn parse_mb_search_matches(json: &str) -> Vec<RecordingMatch> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(recs) = val.get("recordings").and_then(|r| r.as_array()) {
        for rec in recs {
            let score = rec.get("score").and_then(|s| s.as_f64()).unwrap_or(0.0) / 100.0;
            if let Some(id) = rec.get("id").and_then(|s| s.as_str()) {
                let title = rec
                    .get("title")
                    .and_then(|s| s.as_str())
                    .map(str::to_string);
                let artist = format_artist_credit(rec.get("artist-credit"));
                // Cap text-only confidence below auto-select threshold.
                out.push(RecordingMatch {
                    mbid: id.to_string(),
                    score: (score * 0.75).min(0.75),
                    title,
                    artist,
                    release_groups: Vec::new(),
                });
            }
        }
    }
    out
}

/// Parse MusicBrainz text search recordings into `(recording_mbid, normalized_score)`.
pub fn parse_mb_search_recordings(json: &str) -> Vec<(String, f64)> {
    parse_mb_search_matches(json)
        .into_iter()
        .map(|m| (m.mbid, m.score))
        .collect()
}

/// Score, prioritize, and deduplicate release IDs from `/ws/2/recording/<id>?inc=releases+release-groups`
/// BEFORE capping to `max_count`, so canonical Official studio Albums are never lost behind
/// compilations, singles, or live bootlegs.
pub fn select_prioritized_release_ids(json: &str, max_count: usize) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = val.get("releases").and_then(|r| r.as_array()) else {
        return Vec::new();
    };

    struct RankedRelease {
        id: String,
        rg_id: String,
        score: i32,
        year: u32,
        country_rank: u8,
    }

    let mut ranked: Vec<RankedRelease> = arr
        .iter()
        .filter_map(|rel| {
            let id = rel.get("id")?.as_str()?.to_string();
            let rg = rel.get("release-group");
            let rg_id = rg
                .and_then(|g| g.get("id"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();

            let mut score: i32 = 0;

            match rg
                .and_then(|g| g.get("primary-type"))
                .and_then(|s| s.as_str())
                .map(str::to_lowercase)
                .as_deref()
            {
                Some("album") => score += 100,
                Some("ep") => score -= 35,
                Some("single") => score -= 70,
                Some(_) => score -= 40,
                None => score -= 20,
            }

            match rel
                .get("status")
                .and_then(|s| s.as_str())
                .map(str::to_lowercase)
                .as_deref()
            {
                Some("official") => score += 80,
                Some("bootleg") | Some("pseudo-release") => score -= 160,
                Some("promotion") => score -= 50,
                _ => score -= 20,
            }

            if let Some(secs) = rg
                .and_then(|g| g.get("secondary-types"))
                .and_then(|a| a.as_array())
            {
                for s in secs.iter().filter_map(|v| v.as_str()) {
                    match s.to_lowercase().as_str() {
                        "compilation" => score -= 150,
                        "dj-mix" | "mixtape/street" => score -= 130,
                        "remix" => score -= 90,
                        "soundtrack" => score -= 80,
                        "live" => score -= 60,
                        _ => {}
                    }
                }
            }

            let date_str = rel
                .get("date")
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    rg.and_then(|g| g.get("first-release-date"))
                        .and_then(|s| s.as_str())
                });
            let year = date_str
                .and_then(|s| s.get(..4))
                .and_then(|y| y.parse::<u32>().ok())
                .unwrap_or(u32::MAX);

            let country_rank = match rel.get("country").and_then(|s| s.as_str()) {
                Some("US") => 0,
                Some("XW") => 1,
                Some("GB") => 2,
                Some("BR") => 3,
                Some(_) => 4,
                None => 5,
            };

            Some(RankedRelease {
                id,
                rg_id,
                score,
                year,
                country_rank,
            })
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.year.cmp(&b.year))
            .then_with(|| a.country_rank.cmp(&b.country_rank))
            .then_with(|| a.id.cmp(&b.id))
    });

    // Keep at most 2 editions per release-group so slots cover distinct albums cleanly
    let mut rg_counts = std::collections::HashMap::<String, usize>::new();
    let mut selected = Vec::with_capacity(max_count);
    for r in ranked {
        if selected.len() >= max_count {
            break;
        }
        if !r.rg_id.is_empty() {
            let count = rg_counts.entry(r.rg_id.clone()).or_insert(0);
            if *count >= 2 {
                continue;
            }
            *count += 1;
        }
        selected.push(r.id);
    }
    selected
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

/// Allow-list for fetching cover art bytes from official CDNs only.
pub fn is_allowed_cover_url(url: &str) -> bool {
    if url.starts_with("https://coverartarchive.org/") {
        return true;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
        return host.ends_with(".mzstatic.com")
            || host == "mzstatic.com"
            || host.ends_with(".dzcdn.net")
            || host == "dzcdn.net";
    }
    false
}

/// Shared canonical ranking score for zero-key track search results (iTunes & Deezer).
#[allow(clippy::too_many_arguments)]
pub fn score_search_track_result(
    title: &str,
    artist: &str,
    album: &str,
    album_artist: &str,
    year: Option<u32>,
    query: Option<&str>,
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> i32 {
    let mut score: i32 = 100;
    let album_lower = album.to_lowercase();
    let aa_lower = album_artist.to_lowercase();
    if aa_lower == "various artists"
        || has_compilation_title_pattern(album)
        || album_lower.contains("compilation")
        || album_lower.contains("soundtrack")
    {
        score -= 150;
    }
    if is_deluxe_or_remaster_edition(album) {
        score -= 35;
    }

    let exp_wants_alt = expected_title.is_some_and(is_alternate_version_title)
        || query.is_some_and(is_alternate_version_title);
    if !exp_wants_alt && (is_alternate_version_title(title) || is_alternate_version_title(album)) {
        score -= 110;
    }

    let norm_artist = normalize_title(artist);
    let norm_title = normalize_title(title);

    if let Some(q) = query {
        let norm_q = normalize_title(q);
        let q_tokens: std::collections::HashSet<&str> =
            norm_q.split_whitespace().filter(|w| w.len() >= 2).collect();
        if !q_tokens.is_empty() {
            let haystack = format!("{norm_artist} {norm_title}");
            let hay_tokens: std::collections::HashSet<&str> = haystack.split_whitespace().collect();
            let title_tokens: std::collections::HashSet<&str> =
                norm_title.split_whitespace().collect();

            for tok in &q_tokens {
                if hay_tokens.contains(tok) {
                    score += 35;
                }
            }

            let stop_words = ["the", "in", "of", "on", "at", "to", "an", "and"];
            let significant_q: Vec<&&str> = q_tokens
                .iter()
                .filter(|t| !stop_words.contains(*t))
                .collect();
            let title_check = if significant_q.is_empty() {
                q_tokens.iter().collect::<Vec<_>>()
            } else {
                significant_q
            };
            if title_check.iter().all(|tok| !title_tokens.contains(*tok)) {
                score -= 80;
            }
        }
    }

    if let Some(ea) = expected_artist
        .map(normalize_title)
        .filter(|s| s.len() >= 2)
        && ea == norm_artist
    {
        score += 45;
    }
    if let Some(et) = expected_title.map(normalize_title).filter(|s| s.len() >= 2)
        && et == norm_title
    {
        score += 45;
    }
    if let Some(y) = year
        && (1950..=2030).contains(&y)
    {
        score += ((2030 - y) / 2) as i32;
    }
    score
}

/// Enriched Deezer album metadata fetched from `/album/<id>`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeezerAlbumMeta {
    pub year: Option<u32>,
    pub is_compilation: bool,
    pub track_total: Option<u32>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track_positions: std::collections::HashMap<u64, u32>,
}

/// Parse Deezer `/album/<id>` JSON into `DeezerAlbumMeta`.
pub fn parse_deezer_album_meta(json: &str) -> Option<DeezerAlbumMeta> {
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let year = val
        .get("release_date")
        .and_then(|s| s.as_str())
        .and_then(|s| s.get(..4))
        .and_then(|y| y.parse::<u32>().ok());
    let is_compilation = val
        .get("record_type")
        .and_then(|s| s.as_str())
        .is_some_and(|rt| rt.eq_ignore_ascii_case("compile"));
    let track_total = val
        .get("nb_tracks")
        .and_then(|n| n.as_u64())
        .map(|n| n as u32);
    let album_artist = val
        .get("artist")
        .and_then(|a| a.get("name"))
        .and_then(|s| s.as_str())
        .map(str::to_string);
    let genre = val
        .get("genres")
        .and_then(|g| g.get("data"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|g| g.get("name"))
        .and_then(|s| s.as_str())
        .map(str::to_string);

    let mut track_positions = std::collections::HashMap::new();
    if let Some(tracks) = val
        .get("tracks")
        .and_then(|t| t.get("data"))
        .and_then(|a| a.as_array())
    {
        for (idx, tr) in tracks.iter().enumerate() {
            if let Some(id) = tr.get("id").and_then(|n| n.as_u64()) {
                let pos = tr
                    .get("track_position")
                    .and_then(|n| n.as_u64())
                    .map(|n| n as u32)
                    .unwrap_or((idx + 1) as u32);
                track_positions.insert(id, pos);
            }
        }
    }

    Some(DeezerAlbumMeta {
        year,
        is_compilation,
        track_total,
        album_artist,
        genre,
        track_positions,
    })
}

/// Parse Deezer `/search` JSON into `(TrackSearchResult, Option<album_id>, Option<track_id>)`.
pub fn parse_deezer_search_json(
    json: &str,
    query: Option<&str>,
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> Vec<(TrackSearchResult, Option<u64>, Option<u64>)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = val.get("data").and_then(|r| r.as_array()) else {
        return Vec::new();
    };

    let norm_exp_artist = expected_artist
        .map(normalize_title)
        .filter(|s| s.len() >= 2);
    let norm_exp_title = expected_title.map(normalize_title).filter(|s| s.len() >= 2);

    let mut results = Vec::new();
    for item in arr {
        let Some(title) = item
            .get("title")
            .and_then(|s| s.as_str())
            .map(str::to_string)
        else {
            continue;
        };
        let Some(artist) = item
            .get("artist")
            .and_then(|a| a.get("name"))
            .and_then(|s| s.as_str())
            .map(str::to_string)
        else {
            continue;
        };

        let norm_artist = normalize_title(&artist);
        let norm_title = normalize_title(&title);

        if let Some(ref ea) = norm_exp_artist
            && !artists_compatible(ea, &norm_artist)
        {
            continue;
        }
        if let Some(ref et) = norm_exp_title
            && !titles_compatible(et, &norm_title)
        {
            continue;
        }

        let album_obj = item.get("album");
        let album = album_obj
            .and_then(|a| a.get("title"))
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        let album_id = album_obj.and_then(|a| a.get("id")).and_then(|n| n.as_u64());
        let track_id = item.get("id").and_then(|n| n.as_u64());
        let cover_art_url = album_obj
            .and_then(|a| {
                a.get("cover_big")
                    .or_else(|| a.get("cover_xl"))
                    .or_else(|| a.get("cover_medium"))
            })
            .and_then(|s| s.as_str())
            .map(str::to_string);
        let external_url = item
            .get("link")
            .and_then(|s| s.as_str())
            .map(str::to_string);

        let score = score_search_track_result(
            &title,
            &artist,
            &album,
            &artist,
            None,
            query,
            expected_artist,
            expected_title,
        );

        results.push((
            TrackSearchResult {
                source: "deezer".to_string(),
                title,
                artist: artist.clone(),
                album,
                album_artist: artist,
                year: None,
                track_number: None,
                track_total: None,
                disc_number: Some(1),
                disc_total: Some(1),
                genre: None,
                release_mbid: None,
                release_group_mbid: None,
                recording_mbid: None,
                cover_art_url,
                external_url,
                canonical_score: score,
            },
            album_id,
            track_id,
        ));
    }

    results.sort_by_key(|a| std::cmp::Reverse(a.0.canonical_score));
    results
}

/// Parse iTunes Search API JSON into canonically ranked `TrackSearchResult` entries.
/// Upgrades artwork from `100x100bb` to `600x600bb`. When `expected_artist` or `expected_title`
/// is supplied (automatic fallback), incompatible candidates are filtered out.
pub fn parse_itunes_search_json(
    json: &str,
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> Vec<TrackSearchResult> {
    parse_itunes_search_json_with_query(json, None, expected_artist, expected_title)
}

/// Parse iTunes Search API JSON with optional query token relevance scoring.
pub fn parse_itunes_search_json_with_query(
    json: &str,
    query: Option<&str>,
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> Vec<TrackSearchResult> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(arr) = val.get("results").and_then(|r| r.as_array()) else {
        return Vec::new();
    };

    let norm_exp_artist = expected_artist
        .map(normalize_title)
        .filter(|s| s.len() >= 2);
    let norm_exp_title = expected_title.map(normalize_title).filter(|s| s.len() >= 2);

    let mut results = Vec::new();
    for item in arr {
        if item.get("wrapperType").and_then(|s| s.as_str()) != Some("track") {
            continue;
        }
        if item.get("kind").and_then(|s| s.as_str()) != Some("song") {
            continue;
        }
        let Some(title) = item
            .get("trackName")
            .and_then(|s| s.as_str())
            .map(str::to_string)
        else {
            continue;
        };
        let Some(artist) = item
            .get("artistName")
            .and_then(|s| s.as_str())
            .map(str::to_string)
        else {
            continue;
        };
        let album = item
            .get("collectionName")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string();
        let album_artist = item
            .get("collectionArtistName")
            .and_then(|s| s.as_str())
            .unwrap_or(&artist)
            .to_string();

        let norm_artist = normalize_title(&artist);
        let norm_title = normalize_title(&title);

        if let Some(ref ea) = norm_exp_artist
            && !artists_compatible(ea, &norm_artist)
        {
            continue;
        }
        if let Some(ref et) = norm_exp_title
            && !titles_compatible(et, &norm_title)
        {
            continue;
        }

        let year = item
            .get("releaseDate")
            .and_then(|s| s.as_str())
            .and_then(|s| s.get(..4))
            .and_then(|y| y.parse::<u32>().ok());
        let track_number = item
            .get("trackNumber")
            .and_then(|n| n.as_u64())
            .map(|n| n as u32);
        let track_total = item
            .get("trackCount")
            .and_then(|n| n.as_u64())
            .map(|n| n as u32);
        let disc_number = item
            .get("discNumber")
            .and_then(|n| n.as_u64())
            .map(|n| n as u32);
        let disc_total = item
            .get("discCount")
            .and_then(|n| n.as_u64())
            .map(|n| n as u32);
        let genre = item
            .get("primaryGenreName")
            .and_then(|s| s.as_str())
            .map(str::to_string);
        let cover_art_url = item
            .get("artworkUrl100")
            .and_then(|s| s.as_str())
            .map(|u| u.replace("100x100bb", "600x600bb"));
        let external_url = item
            .get("trackViewUrl")
            .and_then(|s| s.as_str())
            .map(str::to_string);

        let score = score_search_track_result(
            &title,
            &artist,
            &album,
            &album_artist,
            year,
            query,
            expected_artist,
            expected_title,
        );

        results.push(TrackSearchResult {
            source: "itunes".to_string(),
            title,
            artist,
            album,
            album_artist,
            year,
            track_number,
            track_total,
            disc_number,
            disc_total,
            genre,
            release_mbid: None,
            release_group_mbid: None,
            recording_mbid: None,
            cover_art_url,
            external_url,
            canonical_score: score,
        });
    }

    results.sort_by(|a, b| {
        b.canonical_score
            .cmp(&a.canonical_score)
            .then_with(|| a.year.unwrap_or(u32::MAX).cmp(&b.year.unwrap_or(u32::MAX)))
    });
    results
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

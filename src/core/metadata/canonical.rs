use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::metadata::provider::{
    RecordingMatch, cover_source_from_url, parse_filename_query,
};
use crate::core::metadata::tagger::TagSnapshot;

/// Default minimum confidence (0.0..=1.0) required to auto-select a canonical release.
pub const DEFAULT_CONFIDENCE_THRESHOLD: f64 = 0.80;
/// Minimum score gap over the runner-up to avoid ambiguity.
pub const MIN_SCORE_MARGIN: i32 = 15;

/// Track entry in a MusicBrainz release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseTrack {
    pub recording_mbid: String,
    pub title: String,
    pub artist: String,
    pub track_number: u32,
    pub disc_number: u32,
    pub duration_seconds: Option<f64>,
    pub isrc: Option<String>,
}

/// Candidate release from MusicBrainz (associated with a release-group).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseCandidate {
    pub release_mbid: String,
    pub release_group_mbid: String,
    pub title: String,
    pub album_artist: String,
    /// Primary release-group type: "Album", "Single", "EP", "Broadcast", "Other"
    pub primary_type: Option<String>,
    /// Secondary release-group types: "Compilation", "Soundtrack", "Live", "Remix", "DJ-mix", "Mixtape/Street", etc.
    pub secondary_types: Vec<String>,
    /// MusicBrainz release status: "Official", "Promotion", "Bootleg", "Pseudo-Release"
    pub status: Option<String>,
    /// Release date in YYYY, YYYY-MM, or YYYY-MM-DD format.
    pub date: Option<String>,
    /// Earliest first-release date of the release-group.
    pub first_release_date: Option<String>,
    pub country: Option<String>,
    pub disc_count: u32,
    pub tracks: Vec<ReleaseTrack>,
    pub genre: Option<String>,
    /// Recognition score from AcoustID or text matching (0.0..=1.0).
    pub match_confidence: f64,
    /// True when matched only via text fallback instead of Chromaprint/AcoustID.
    pub from_text_fallback: bool,
}

/// True when an album title strongly indicates a compilation, greatest-hits package,
/// tribute, karaoke, or multi-year anthology rather than an original studio album.
/// Avoids false positives on studio album titles containing bare words like "ultimate"
/// ("The Ultimate Sin") or "gold" ("Gold Against the Soul").
pub fn has_compilation_title_pattern(title: &str) -> bool {
    let lower = title.to_lowercase();
    let phrases = [
        "youtube",
        "greatest hits",
        "best of",
        "very best",
        "anthology",
        "essential",
        "collection",
        "the classics",
        "years of",
        "first harvest",
        "super hits",
        "ultimate hits",
        "ultimate collection",
        "definitive",
        "complete singles",
        "the singles",
        "lullaby versions",
        "performs ",
        "tribute",
        "karaoke",
        "in the style of",
        "hits of",
        "the hits",
        "& hits",
        "rock anthems",
        "metal anthems",
        "pop anthems",
        "greatest ",
        "solid gold",
        "pure gold",
        "gold collection",
        "re-recorded",
    ];
    if phrases.iter().any(|p| lower.contains(p)) {
        return true;
    }
    has_year_range(&lower)
}

fn has_year_range(lower: &str) -> bool {
    let chars: Vec<char> = lower.chars().collect();
    let mut i = 0;
    while i + 9 <= chars.len() {
        if chars[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            let start: u32 = chars[i..i + 4]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(0);
            let mut j = i + 4;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && matches!(chars[j], '-' | '\u{2013}' | '\u{2014}') {
                j += 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if j + 4 <= chars.len() && chars[j..j + 4].iter().all(|c| c.is_ascii_digit()) {
                    let end: u32 = chars[j..j + 4]
                        .iter()
                        .collect::<String>()
                        .parse()
                        .unwrap_or(0);
                    if (1950..=2030).contains(&start) && (1950..=2030).contains(&end) && end > start
                    {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// True when an album title indicates a deluxe, expanded, anniversary, or remastered reissue.
pub fn is_deluxe_or_remaster_edition(title: &str) -> bool {
    let lower = title.to_lowercase();
    let markers = [
        "deluxe",
        "expanded",
        "anniversary",
        "bonus track",
        "remastered",
        "remaster",
        "special edition",
        "collector's edition",
    ];
    markers.iter().any(|m| lower.contains(m))
}

impl ReleaseCandidate {
    /// Parse release year as `u32` (prefers `first_release_date`, falls back to `date`).
    pub fn canonical_year(&self) -> Option<u32> {
        parse_year(self.first_release_date.as_deref()).or_else(|| parse_year(self.date.as_deref()))
    }

    pub fn release_year(&self) -> Option<u32> {
        parse_year(self.date.as_deref())
    }

    /// True if this release is clearly non-canonical (compilation, bootleg, pseudo-release, YouTube mix, etc.).
    pub fn is_penalized_source(&self) -> bool {
        let status = self.status.as_deref().unwrap_or("").to_lowercase();
        if status == "bootleg" || status == "pseudo-release" {
            return true;
        }
        if self.secondary_types.iter().any(|t| {
            let l = t.to_lowercase();
            matches!(
                l.as_str(),
                "compilation" | "dj-mix" | "mixtape/street" | "remix"
            )
        }) {
            return true;
        }
        let artist_lower = self.album_artist.to_lowercase();
        has_compilation_title_pattern(&self.title) || artist_lower == "various artists"
    }
}

/// Scored candidate with explanation reasons and UI-ready metadata summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredCandidate {
    pub candidate: ReleaseCandidate,
    pub score: i32,
    pub reasons: Vec<String>,
    #[serde(default)]
    pub track_count: usize,
    #[serde(default)]
    pub cover_url: String,
    #[serde(default)]
    pub musicbrainz_url: String,
    #[serde(default)]
    pub sample_tracks: Vec<String>,
}

/// Result of canonical album selection ("canonical or nothing").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum CanonicalDecision {
    Selected {
        chosen: Box<ScoredCandidate>,
        alternatives: Vec<ScoredCandidate>,
    },
    Ambiguous {
        candidates: Vec<ScoredCandidate>,
        reason: String,
    },
    None {
        reason: String,
    },
}

/// Score a release candidate according to Chevelle's canonical rules.
pub fn score_candidate(
    candidate: &ReleaseCandidate,
    earliest_official_year: Option<u32>,
) -> ScoredCandidate {
    let mut score: i32 = 0;
    let mut reasons = Vec::new();

    // Primary type
    match candidate
        .primary_type
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("album") => {
            score += 100;
            reasons.push("+100 primary type Album".into());
        }
        Some("ep") => {
            score -= 35;
            reasons.push("-35 primary type EP".into());
        }
        Some("single") => {
            score -= 70;
            reasons.push("-70 primary type Single".into());
        }
        Some(other) => {
            score -= 40;
            reasons.push(format!("-40 primary type {other}"));
        }
        None => {
            score -= 20;
            reasons.push("-20 missing primary type".into());
        }
    }

    // Status
    match candidate
        .status
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("official") => {
            score += 80;
            reasons.push("+80 status Official".into());
        }
        Some("bootleg") => {
            score -= 160;
            reasons.push("-160 status Bootleg".into());
        }
        Some("pseudo-release") => {
            score -= 160;
            reasons.push("-160 status Pseudo-Release".into());
        }
        Some("promotion") => {
            score -= 50;
            reasons.push("-50 status Promotion".into());
        }
        _ => {
            score -= 20;
            reasons.push("-20 unknown status".into());
        }
    }

    // Secondary types (penalize compilations, soundtracks, live, remixes, mixes)
    for sec in &candidate.secondary_types {
        match sec.to_lowercase().as_str() {
            "compilation" => {
                score -= 130;
                reasons.push("-130 secondary type Compilation".into());
            }
            "soundtrack" => {
                score -= 80;
                reasons.push("-80 secondary type Soundtrack".into());
            }
            "live" => {
                score -= 60;
                reasons.push("-60 secondary type Live".into());
            }
            "remix" => {
                score -= 90;
                reasons.push("-90 secondary type Remix".into());
            }
            "dj-mix" | "mixtape/street" => {
                score -= 120;
                reasons.push(format!("-120 secondary type {sec}"));
            }
            _ => {}
        }
    }

    // Reject YouTube / disguised compilation indicators / deluxe reissues
    let title_lower = candidate.title.to_lowercase();
    if title_lower.contains("youtube") || title_lower.contains("yt rip") {
        score -= 200;
        reasons.push("-200 YouTube compilation source".into());
    } else if has_compilation_title_pattern(&candidate.title) {
        score -= 130;
        reasons.push("-130 compilation-style title".into());
    }
    if is_deluxe_or_remaster_edition(&candidate.title) {
        score -= 35;
        reasons.push("-35 deluxe/remaster/expanded edition".into());
    }
    if candidate
        .album_artist
        .eq_ignore_ascii_case("various artists")
    {
        score -= 90;
        reasons.push("-90 Various Artists compilation".into());
    }

    // Prefer earliest original release over later reissues
    if let (Some(earliest), Some(rel_year)) = (earliest_official_year, candidate.release_year()) {
        if rel_year == earliest {
            score += 30;
            reasons.push(format!("+30 original release year ({rel_year})"));
        } else if rel_year > earliest {
            let penalty = ((rel_year - earliest) as i32).min(40);
            score -= penalty;
            reasons.push(format!(
                "-{penalty} later reissue ({rel_year} vs {earliest})"
            ));
        }
    }

    // Match confidence bonus
    let conf_pts = (candidate.match_confidence.clamp(0.0, 1.0) * 40.0).round() as i32;
    score += conf_pts;
    reasons.push(format!(
        "+{conf_pts} match confidence ({:.0}%)",
        candidate.match_confidence * 100.0
    ));

    if candidate.from_text_fallback {
        score -= 25;
        reasons.push("-25 text fallback (lower confidence)".into());
    }

    let cover_url = format!(
        "https://coverartarchive.org/release/{}/front-500",
        candidate.release_mbid
    );
    let musicbrainz_url = format!("https://musicbrainz.org/release/{}", candidate.release_mbid);
    let sample_tracks = candidate
        .tracks
        .iter()
        .take(8)
        .map(|t| format!("{:02}. {}", t.track_number, t.title))
        .collect();

    ScoredCandidate {
        track_count: candidate.tracks.len(),
        cover_url,
        musicbrainz_url,
        sample_tracks,
        candidate: candidate.clone(),
        score,
        reasons,
    }
}

/// Select the canonical album from candidates, or return `Ambiguous`/`None` if uncertain.
pub fn select_canonical_release(
    candidates: &[ReleaseCandidate],
    confidence_threshold: f64,
) -> CanonicalDecision {
    if candidates.is_empty() {
        return CanonicalDecision::None {
            reason: "No candidate releases found.".to_string(),
        };
    }

    // Find earliest official non-compilation year to reward original releases.
    let earliest_official_year = candidates
        .iter()
        .filter(|c| {
            c.status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("official"))
                .unwrap_or(false)
                && !c.is_penalized_source()
        })
        .filter_map(ReleaseCandidate::release_year)
        .min();

    let mut scored: Vec<ScoredCandidate> = candidates
        .iter()
        .map(|c| score_candidate(c, earliest_official_year))
        .collect();

    scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                let ay = a.candidate.release_year().unwrap_or(u32::MAX);
                let by = b.candidate.release_year().unwrap_or(u32::MAX);
                ay.cmp(&by)
            })
            .then_with(|| a.candidate.release_mbid.cmp(&b.candidate.release_mbid))
    });

    let best = &scored[0];

    // Never auto-select a penalized source (compilation, bootleg, pseudo-release, YouTube, etc.)
    if best.candidate.is_penalized_source() || best.score < 80 {
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason: "No clean official studio album found; manual selection required.".to_string(),
        };
    }

    // Low confidence or text-only fallback: ask the user instead of deciding silently.
    if best.candidate.match_confidence < confidence_threshold || best.candidate.from_text_fallback {
        let reason = format!(
            "Confidence too low for automatic tagging ({:.0}%{}); choose an album manually.",
            best.candidate.match_confidence * 100.0,
            if best.candidate.from_text_fallback {
                ", text fallback"
            } else {
                ""
            }
        );
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    // Tie or near-tie with runner-up: never decide silently.
    if let Some(second) = scored.get(1)
        && (best.score - second.score) < MIN_SCORE_MARGIN
        && !second.candidate.is_penalized_source()
    {
        let reason = format!(
            "Close tie between '{}' ({}) and '{}' ({}); please choose.",
            best.candidate.title, best.score, second.candidate.title, second.score
        );
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    let chosen = scored.remove(0);
    CanonicalDecision::Selected {
        chosen: Box::new(chosen),
        alternatives: scored,
    }
}

/// Returns true when a title/album indicates an alternate version (live, demo, remix,
/// acoustic, symphonic, 5.1 mix, karaoke, tribute, etc.) rather than the studio recording.
pub fn is_alternate_version_title(s: &str) -> bool {
    let lower = s.to_lowercase();
    let markers = [
        "(live",
        " live)",
        "[live",
        " live]",
        "- live",
        "(demo",
        " demo)",
        "(remix",
        " remix)",
        "(acoustic",
        " acoustic)",
        "symphonic",
        "5.1 mix",
        "reworked",
        "karaoke",
        "instrumental",
        "new version",
        "tribute",
        "radio edit",
        "club mix",
        "extended mix",
    ];
    markers.iter().any(|m| lower.contains(m))
        || lower.ends_with(" live")
        || lower.starts_with("live ")
        || lower.contains(" live ")
}

/// Rank and deduplicate `RecordingMatch` entries from AcoustID / MusicBrainz search results,
/// rejecting clear false positives when the local file has descriptive artist/title metadata.
/// Prefers clean studio `Album` release-groups and penalizes live/demo/remix versions unless asked for.
pub fn select_ranked_recording_matches<'a>(
    matches: &'a [RecordingMatch],
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
    max_count: usize,
) -> Vec<&'a RecordingMatch> {
    if matches.is_empty() || max_count == 0 {
        return Vec::new();
    }

    let norm_exp_artist = expected_artist
        .map(normalize_title)
        .filter(|s| s.len() >= 2);
    let norm_exp_title = expected_title
        .map(normalize_title)
        .filter(|s| s.len() >= 3 && !is_generic_track_name(s));
    let exp_wants_alt = expected_title.is_some_and(is_alternate_version_title);

    // Count occurrences per MBID so recordings corroborated by multiple AcoustID results get a boost.
    let mut counts = std::collections::HashMap::<&str, usize>::new();
    for m in matches {
        *counts.entry(m.mbid.as_str()).or_insert(0) += 1;
    }

    let mut ranked: Vec<(&'a RecordingMatch, i32)> = Vec::new();
    let mut seen = HashSet::<&str>::new();

    for m in matches {
        if !seen.insert(m.mbid.as_str()) {
            continue;
        }
        let mut rank: i32 = (m.score.clamp(0.0, 1.0) * 100.0).round() as i32;

        if let Some(ref exp_a) = norm_exp_artist
            && let Some(ref cand_a) = m.artist
        {
            if artists_compatible(exp_a, &normalize_title(cand_a)) {
                rank += 60;
            } else {
                // Reject clear artist mismatch (e.g. Michael Jackson vs random artist)
                continue;
            }
        }

        if let Some(ref exp_t) = norm_exp_title
            && let Some(ref cand_t) = m.title
        {
            if titles_compatible(exp_t, &normalize_title(cand_t)) {
                rank += 60;
            } else {
                // Reject clear title mismatch (e.g. Billie Jean vs Viet Nam)
                continue;
            }
        }

        // Penalize alternate versions (live/demo/remix/symphonic) unless the local file asked for one.
        if !exp_wants_alt && m.title.as_deref().is_some_and(is_alternate_version_title) {
            rank -= 90;
        }

        // Reward recordings tied to a clean studio Album release-group by the expected artist.
        if !m.release_groups.is_empty() {
            let has_clean_album = m.release_groups.iter().any(|rg| {
                let is_album = rg
                    .primary_type
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case("album"));
                let clean_secondary = rg.secondary_types.is_empty();
                let artist_ok = match (&norm_exp_artist, rg.artists.is_empty()) {
                    (Some(exp_a), false) => rg
                        .artists
                        .iter()
                        .any(|a| artists_compatible(exp_a, &normalize_title(a))),
                    _ => true,
                };
                is_album && clean_secondary && artist_ok
            });
            if has_clean_album {
                rank += 80;
            } else {
                rank -= 70;
            }
        }

        let freq = counts.get(m.mbid.as_str()).copied().unwrap_or(1);
        rank += ((freq.saturating_sub(1)).min(5) * 4) as i32;

        ranked.push((m, rank));
    }

    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.0.score.total_cmp(&a.0.score))
            .then_with(|| a.0.mbid.cmp(&b.0.mbid))
    });

    ranked.into_iter().take(max_count).map(|(m, _)| m).collect()
}

/// Select the best `RecordingMatch` from AcoustID / MusicBrainz search results,
/// rejecting clear false positives when the local file has descriptive artist/title metadata.
pub fn select_best_recording_match<'a>(
    matches: &'a [RecordingMatch],
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> Option<&'a RecordingMatch> {
    select_ranked_recording_matches(matches, expected_artist, expected_title, 1)
        .into_iter()
        .next()
}

/// Canonical release selector for `--per-track` mode (mixed playlists / loose tracks):
/// - Rejects releases whose `album_artist` contradicts `expected_artist` (never picks a random artist's album).
/// - Deterministically breaks ties when tied top candidates are official editions of the **same** album
///   (same `release_group_mbid` or same normalized title + artist): earliest/most complete date -> US/XW/GB/BR -> score.
/// - Still returns `Ambiguous` when genuinely different albums tie or confidence is too low ("canonical or nothing").
pub fn select_canonical_release_for_track(
    candidates: &[ReleaseCandidate],
    confidence_threshold: f64,
    expected_artist: Option<&str>,
) -> CanonicalDecision {
    select_canonical_release_for_track_with_title(
        candidates,
        confidence_threshold,
        expected_artist,
        None,
    )
}

/// Same as `select_canonical_release_for_track`, also penalizing releases where the matched
/// track is an alternate version (live/demo/remix) when `expected_title` does not ask for one.
pub fn select_canonical_release_for_track_with_title(
    candidates: &[ReleaseCandidate],
    confidence_threshold: f64,
    expected_artist: Option<&str>,
    expected_title: Option<&str>,
) -> CanonicalDecision {
    let norm_exp_artist = expected_artist
        .map(normalize_title)
        .filter(|s| s.len() >= 2);
    let norm_exp_title = expected_title.map(normalize_title).filter(|s| s.len() >= 2);
    let exp_wants_alt = expected_title.is_some_and(is_alternate_version_title);

    // Filter out releases whose album_artist contradicts the track's known artist
    let filtered: Vec<ReleaseCandidate> = if let Some(ref exp_a) = norm_exp_artist {
        candidates
            .iter()
            .filter(|c| {
                let aa = normalize_title(&c.album_artist);
                !aa.is_empty() && artists_compatible(exp_a, &aa)
            })
            .cloned()
            .collect()
    } else {
        candidates.to_vec()
    };

    if filtered.is_empty() {
        return CanonicalDecision::None {
            reason: "No canonical studio album matching the track's artist was found.".to_string(),
        };
    }

    let earliest_official_year = filtered
        .iter()
        .filter(|c| {
            c.status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("official"))
                .unwrap_or(false)
                && !c.is_penalized_source()
        })
        .filter_map(ReleaseCandidate::canonical_year)
        .min();

    let mut scored: Vec<ScoredCandidate> = filtered
        .iter()
        .map(|c| {
            let mut sc = score_candidate(c, earliest_official_year);
            if !exp_wants_alt
                && let Some(ref et) = norm_exp_title
                && let Some(matching_track) = c
                    .tracks
                    .iter()
                    .find(|t| titles_compatible(et, &normalize_title(&t.title)))
                && is_alternate_version_title(&matching_track.title)
            {
                sc.score -= 120;
                sc.reasons
                    .push("-120 alternate version track (live/demo/remix)".into());
            }
            sc
        })
        .collect();

    scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| compare_edition_preference(&a.candidate, &b.candidate))
    });

    let best = &scored[0];

    if best.candidate.is_penalized_source() || best.score < 80 {
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason: "No clean official studio album found; skipped.".to_string(),
        };
    }

    if best.candidate.match_confidence < confidence_threshold || best.candidate.from_text_fallback {
        let reason = format!(
            "Confidence too low for automatic tagging ({:.0}%{}).",
            best.candidate.match_confidence * 100.0,
            if best.candidate.from_text_fallback {
                ", text fallback"
            } else {
                ""
            }
        );
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    // Check if any close runner-up is a genuinely DIFFERENT album.
    // Same-album editions (US vs GB, 1986 vs 1986-08) are broken deterministically above.
    let conflicting_reason = scored
        .iter()
        .skip(1)
        .find(|other| {
            (best.score - other.score) < MIN_SCORE_MARGIN
                && !other.candidate.is_penalized_source()
                && !same_album_edition(&best.candidate, &other.candidate)
        })
        .map(|second| {
            format!(
                "Close tie between different albums '{}' ({}) and '{}' ({}).",
                best.candidate.title, best.score, second.candidate.title, second.score
            )
        });

    if let Some(reason) = conflicting_reason {
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    let chosen = scored.remove(0);
    CanonicalDecision::Selected {
        chosen: Box::new(chosen),
        alternatives: scored,
    }
}

fn same_album_edition(a: &ReleaseCandidate, b: &ReleaseCandidate) -> bool {
    if !a.release_group_mbid.is_empty()
        && !b.release_group_mbid.is_empty()
        && a.release_group_mbid == b.release_group_mbid
    {
        return true;
    }
    normalize_title(&a.title) == normalize_title(&b.title)
        && normalize_title(&a.album_artist) == normalize_title(&b.album_artist)
}

fn compare_edition_preference(a: &ReleaseCandidate, b: &ReleaseCandidate) -> std::cmp::Ordering {
    let ay = a.release_year().unwrap_or(u32::MAX);
    let by = b.release_year().unwrap_or(u32::MAX);
    ay.cmp(&by)
        .then_with(|| {
            // Within the same year, prefer fuller date (YYYY-MM-DD > YYYY-MM > YYYY) and earlier date
            let ad = a.date.as_deref().unwrap_or("9999-99-99");
            let bd = b.date.as_deref().unwrap_or("9999-99-99");
            bd.len().cmp(&ad.len()).then_with(|| ad.cmp(bd))
        })
        .then_with(|| {
            country_priority(a.country.as_deref()).cmp(&country_priority(b.country.as_deref()))
        })
        .then_with(|| a.release_mbid.cmp(&b.release_mbid))
}

fn country_priority(country: Option<&str>) -> u8 {
    match country {
        Some("US") => 0,
        Some("XW") => 1,
        Some("GB") => 2,
        Some("BR") => 3,
        Some(_) => 4,
        None => 5,
    }
}

fn is_generic_track_name(norm: &str) -> bool {
    let words: Vec<&str> = norm.split_whitespace().collect();
    if words.is_empty() {
        return true;
    }
    matches!(
        words[0],
        "track" | "audio" | "song" | "untitled" | "demo" | "cdtrack"
    ) && words.len() <= 2
}

pub(crate) fn artists_compatible(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return true;
    }
    if a == b || a.contains(b) || b.contains(a) {
        return true;
    }
    let a_compact: String = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b_compact: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    if a_compact.len() >= 3
        && b_compact.len() >= 3
        && (a_compact == b_compact
            || a_compact.contains(&b_compact)
            || b_compact.contains(&a_compact))
    {
        return true;
    }
    // Check significant token overlap (handles "Artist feat. X" vs "Artist")
    let a_tokens: HashSet<&str> = a.split_whitespace().filter(|w| w.len() >= 3).collect();
    let b_tokens: HashSet<&str> = b.split_whitespace().filter(|w| w.len() >= 3).collect();
    !a_tokens.is_empty()
        && !b_tokens.is_empty()
        && a_tokens.intersection(&b_tokens).next().is_some()
}

pub(crate) fn titles_compatible(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return true;
    }
    if a == b || (a.len() >= 4 && b.len() >= 4 && (a.contains(b) || b.contains(a))) {
        return true;
    }
    let a_compact: String = a.chars().filter(|c| !c.is_whitespace()).collect();
    let b_compact: String = b.chars().filter(|c| !c.is_whitespace()).collect();
    if a_compact.len() >= 4
        && b_compact.len() >= 4
        && (a_compact == b_compact
            || a_compact.contains(&b_compact)
            || b_compact.contains(&a_compact))
    {
        return true;
    }
    let a_tokens: HashSet<&str> = a.split_whitespace().filter(|w| w.len() >= 3).collect();
    let b_tokens: HashSet<&str> = b.split_whitespace().filter(|w| w.len() >= 3).collect();
    if a_tokens.is_empty() || b_tokens.is_empty() {
        return a == b;
    }
    let overlap = a_tokens.intersection(&b_tokens).count();
    let min_len = a_tokens.len().min(b_tokens.len());
    overlap * 2 >= min_len && overlap >= 1
}

/// Input file with its current tag snapshot and optional recognized recording MBID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalTrackInput {
    pub path: PathBuf,
    pub duration_seconds: f64,
    pub current_tags: TagSnapshot,
    pub recording_mbid: Option<String>,
}

/// Planned tag change for a single file (before vs. after preview).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileTagPlan {
    pub path: PathBuf,
    #[serde(default)]
    pub before: TagSnapshot,
    pub after: TagSnapshot,
    #[serde(default)]
    pub matched_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_art_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_group_mbid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_filename: Option<String>,
}

/// Format a safe, clean filename (`"{artist} - {title}.{ext}"`) from canonical tags.
/// Strips forbidden filesystem characters, collapses whitespace, and refuses traversal (`..`).
pub fn format_clean_filename(
    snap: &TagSnapshot,
    original_path: &std::path::Path,
) -> Option<String> {
    let title = snap
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let raw_stem = match snap
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(artist) => format!("{artist} - {title}"),
        None => title.to_string(),
    };
    let clean_stem = sanitize_filename_component(&raw_stem)?;
    let ext = original_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()));

    Some(match ext {
        Some(ext) => format!("{clean_stem}.{ext}"),
        None => clean_stem,
    })
}

/// Sanitize a single filename basename component (never allows path separators or `..`).
pub fn sanitize_filename_component(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    let collapsed = out
        .replace("..", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Missing track from the chosen canonical release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingTrack {
    pub disc_number: u32,
    pub track_number: u32,
    pub title: String,
}

/// Unify `cover_art_url` across tracks that share the same normalized `(album_artist, album)`
/// so two songs from the same album (e.g. *Thriller*) always embed the exact same cover image
/// even when matched from different releases or providers.
pub fn unify_album_cover_urls(plan: &mut AlbumTagPlan) {
    let mut best_by_album =
        std::collections::HashMap::<(String, String), (u8, String, Option<String>)>::new();

    let url_rank = |url: &str| -> u8 {
        if url.contains("mzstatic.com") {
            4
        } else if url.contains("dzcdn.net") {
            3
        } else if url.contains("coverartarchive.org/release-group/") {
            2
        } else if url.contains("coverartarchive.org") {
            1
        } else {
            0
        }
    };

    for fp in &plan.file_plans {
        let Some(ref url) = fp.cover_art_url else {
            continue;
        };
        if url.trim().is_empty() {
            continue;
        }
        let album = fp
            .after
            .album
            .as_deref()
            .map(normalize_title)
            .unwrap_or_default();
        if album.is_empty() {
            continue;
        }
        let artist = fp
            .after
            .album_artist
            .as_deref()
            .or(fp.after.artist.as_deref())
            .map(normalize_title)
            .unwrap_or_default();
        let rank = url_rank(url);
        let key = (artist, album);
        match best_by_album.get(&key) {
            Some((existing_rank, _, _)) if *existing_rank >= rank => {}
            _ => {
                let source = fp
                    .cover_source
                    .clone()
                    .or_else(|| Some(cover_source_from_url(url)));
                best_by_album.insert(key, (rank, url.clone(), source));
            }
        }
    }

    for fp in &mut plan.file_plans {
        let album = fp
            .after
            .album
            .as_deref()
            .map(normalize_title)
            .unwrap_or_default();
        if album.is_empty() {
            continue;
        }
        let artist = fp
            .after
            .album_artist
            .as_deref()
            .or(fp.after.artist.as_deref())
            .map(normalize_title)
            .unwrap_or_default();
        if let Some((_, canonical_url, canonical_source)) = best_by_album.get(&(artist, album)) {
            fp.cover_art_url = Some(canonical_url.clone());
            fp.cover_source = canonical_source.clone();
        }
    }
}

/// Complete album unification plan for a folder or collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumTagPlan {
    pub release_mbid: String,
    #[serde(default)]
    pub release_group_mbid: String,
    #[serde(default)]
    pub album_title: String,
    #[serde(default)]
    pub album_artist: String,
    pub year: Option<u32>,
    pub file_plans: Vec<FileTagPlan>,
    #[serde(default)]
    pub unmatched_files: Vec<PathBuf>,
    #[serde(default)]
    pub missing_tracks: Vec<MissingTrack>,
    pub cover_art_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_source: Option<String>,
    #[serde(default)]
    pub musicbrainz_url: String,
}

/// Unify local files against one chosen canonical release.
/// Reports files that don't belong to the album and tracks missing from the folder.
pub fn unify_album(
    files: &[LocalTrackInput],
    release: &ReleaseCandidate,
    cover_art_url: Option<String>,
) -> AlbumTagPlan {
    let mut file_plans = Vec::new();
    let mut unmatched_files = Vec::new();
    let mut matched_track_indices: HashSet<usize> = HashSet::new();

    // Precompute track totals per disc.
    let mut disc_totals = std::collections::HashMap::<u32, u32>::new();
    for t in &release.tracks {
        let entry = disc_totals.entry(t.disc_number).or_insert(0);
        *entry = (*entry).max(t.track_number);
    }
    let year = release.canonical_year();

    for file in files {
        let matched = find_matching_track(file, &release.tracks, &matched_track_indices);
        match matched {
            Some((track_idx, matched_by)) => {
                matched_track_indices.insert(track_idx);
                let rt = &release.tracks[track_idx];
                let track_total = disc_totals.get(&rt.disc_number).copied();
                let after = TagSnapshot {
                    title: Some(rt.title.clone()),
                    artist: Some(rt.artist.clone()),
                    album: Some(release.title.clone()),
                    album_artist: Some(release.album_artist.clone()),
                    year,
                    track_number: Some(rt.track_number),
                    track_total,
                    disc_number: Some(rt.disc_number),
                    disc_total: Some(release.disc_count.max(1)),
                    genre: release
                        .genre
                        .clone()
                        .or_else(|| file.current_tags.genre.clone()),
                    isrc: rt.isrc.clone().or_else(|| file.current_tags.isrc.clone()),
                    recording_mbid: Some(rt.recording_mbid.clone()),
                    release_mbid: Some(release.release_mbid.clone()),
                    has_cover: cover_art_url.is_some() || file.current_tags.has_cover,
                    cover_summary: file.current_tags.cover_summary.clone(),
                };
                let proposed_filename = format_clean_filename(&after, &file.path);
                let cover_source = cover_art_url.as_deref().map(cover_source_from_url);
                file_plans.push(FileTagPlan {
                    path: file.path.clone(),
                    before: file.current_tags.clone(),
                    after,
                    matched_by,
                    cover_art_url: cover_art_url.clone(),
                    cover_source,
                    release_group_mbid: Some(release.release_group_mbid.clone()),
                    proposed_filename,
                });
            }
            None => {
                unmatched_files.push(file.path.clone());
            }
        }
    }

    let missing_tracks = release
        .tracks
        .iter()
        .enumerate()
        .filter(|(idx, _)| !matched_track_indices.contains(idx))
        .map(|(_, t)| MissingTrack {
            disc_number: t.disc_number,
            track_number: t.track_number,
            title: t.title.clone(),
        })
        .collect();

    let cover_source = cover_art_url.as_deref().map(cover_source_from_url);
    AlbumTagPlan {
        release_mbid: release.release_mbid.clone(),
        release_group_mbid: release.release_group_mbid.clone(),
        album_title: release.title.clone(),
        album_artist: release.album_artist.clone(),
        year,
        file_plans,
        unmatched_files,
        missing_tracks,
        cover_art_url,
        cover_source,
        musicbrainz_url: format!("https://musicbrainz.org/release/{}", release.release_mbid),
    }
}

/// Build a canonical `FileTagPlan` for a single track against its chosen canonical release
/// (used in `--per-track` mode for mixed playlists / loose tracks).
pub fn build_single_track_plan(
    file: &LocalTrackInput,
    release: &ReleaseCandidate,
    cover_art_url: Option<String>,
) -> Option<FileTagPlan> {
    let plan = unify_album(std::slice::from_ref(file), release, cover_art_url);
    plan.file_plans.into_iter().next()
}

fn find_matching_track(
    file: &LocalTrackInput,
    tracks: &[ReleaseTrack],
    used: &HashSet<usize>,
) -> Option<(usize, String)> {
    // Extract cleaned artist & title from filename (handles yt-dlp `_` and video suffixes)
    let stem = file
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (inferred_artist, inferred_title) = parse_filename_query(&stem);

    let file_artist = file
        .current_tags
        .artist
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or(inferred_artist);
    let norm_file_artist = file_artist.as_deref().map(normalize_title);

    let artist_compatible = |track_artist: &str| -> bool {
        let Some(ref fa) = norm_file_artist else {
            return true;
        };
        if fa.is_empty() {
            return true;
        }
        let ta = normalize_title(track_artist);
        ta.is_empty() || artists_compatible(fa, &ta)
    };

    // Candidate title strings: existing tag title first, then cleaned filename title
    let mut title_candidates = Vec::new();
    if let Some(ref tag_title) = file.current_tags.title
        && !tag_title.trim().is_empty()
    {
        let norm = normalize_title(tag_title);
        if !norm.is_empty() {
            title_candidates.push(norm);
        }
        let (_, cleaned_tag) = parse_filename_query(tag_title);
        let norm_cleaned = normalize_title(&cleaned_tag);
        if !norm_cleaned.is_empty() && !title_candidates.contains(&norm_cleaned) {
            title_candidates.push(norm_cleaned);
        }
    }
    let norm_inferred = normalize_title(&inferred_title);
    if !norm_inferred.is_empty() && !title_candidates.contains(&norm_inferred) {
        title_candidates.push(norm_inferred);
    }

    let descriptive_titles: Vec<&String> = title_candidates
        .iter()
        .filter(|t| t.len() >= 3 && !is_generic_track_name(t))
        .collect();

    // 1. Exact recording MBID match — still sanity-checked against descriptive artist/title
    // so a false-positive AcoustID fingerprint never tags "Billie Jean" as "Viet Nam".
    if let Some(ref mbid) = file.recording_mbid
        && let Some((idx, tr)) = tracks
            .iter()
            .enumerate()
            .find(|(i, t)| !used.contains(i) && t.recording_mbid == *mbid)
    {
        let artist_ok = artist_compatible(&tr.artist);
        let title_ok = descriptive_titles.is_empty()
            || descriptive_titles
                .iter()
                .any(|dt| titles_compatible(dt, &normalize_title(&tr.title)));
        if artist_ok && title_ok {
            return Some((idx, "recording_mbid".to_string()));
        }
    }

    // 2. Normalized title match (exact first, then spaceless/substring; prefers duration within 5s)
    for norm_file in &title_candidates {
        let compact_file: String = norm_file.chars().filter(|c| !c.is_whitespace()).collect();
        let mut exact_matches: Vec<usize> = tracks
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                if used.contains(i) || !artist_compatible(&t.artist) {
                    return false;
                }
                let nt = normalize_title(&t.title);
                if nt == *norm_file {
                    return true;
                }
                let ct: String = nt.chars().filter(|c| !c.is_whitespace()).collect();
                compact_file.len() >= 4 && ct == compact_file
            })
            .map(|(i, _)| i)
            .collect();

        if !exact_matches.is_empty() {
            exact_matches.sort_by(|&a, &b| {
                let da = tracks[a]
                    .duration_seconds
                    .map(|d| (d - file.duration_seconds).abs())
                    .unwrap_or(f64::MAX);
                let db = tracks[b]
                    .duration_seconds
                    .map(|d| (d - file.duration_seconds).abs())
                    .unwrap_or(f64::MAX);
                da.total_cmp(&db)
            });
            return Some((exact_matches[0], "title".to_string()));
        }

        if norm_file.len() >= 4
            && let Some((idx, _)) = tracks.iter().enumerate().find(|(i, t)| {
                if used.contains(i) || !artist_compatible(&t.artist) {
                    return false;
                }
                let norm_t = normalize_title(&t.title);
                norm_t.len() >= 4 && titles_compatible(norm_file, &norm_t)
            })
        {
            return Some((idx, "title".to_string()));
        }
    }

    // 3. Track number + duration within 5 seconds
    if let Some(tn) = file.current_tags.track_number
        && let Some((idx, _)) = tracks.iter().enumerate().find(|(i, t)| {
            if used.contains(i) || t.track_number != tn || !artist_compatible(&t.artist) {
                return false;
            }
            t.duration_seconds
                .map(|d| (d - file.duration_seconds).abs() <= 5.0)
                .unwrap_or(true)
        })
    {
        return Some((idx, "track_number_and_duration".to_string()));
    }

    None
}

pub(crate) fn normalize_title(s: &str) -> String {
    let stripped = s.trim().trim_start_matches(|c: char| {
        c.is_ascii_digit() || c == '.' || c == '-' || c == '_' || c == ' '
    });
    let mut cleaned = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        match ch {
            '\'' | '\u{2019}' | '\u{2018}' | '`' => {} // drop apostrophes without splitting words
            '_' | '-' | '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}'
            | '\u{2212}' | '/' | '.' | ':' => cleaned.push(' '),
            c if c.is_alphanumeric() || c.is_whitespace() => cleaned.push(c),
            _ => {}
        }
    }
    cleaned
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_year(date: Option<&str>) -> Option<u32> {
    let s = date?.trim();
    if s.len() >= 4 {
        s[..4].parse::<u32>().ok()
    } else {
        None
    }
}

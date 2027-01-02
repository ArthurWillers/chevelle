use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{
    AlbumTagPlan, CanonicalDecision, DEFAULT_CONFIDENCE_THRESHOLD, FileTagPlan, LocalTrackInput,
    build_single_track_plan, select_best_recording_match,
    select_canonical_release_for_track_with_title,
};
use crate::core::metadata::provider::OnlineMetadataClient;
use crate::core::metadata::tagger::TagSnapshot;
use crate::core::metadata::{IdentifyProgressEvent, IdentifyReport, scan_collection};
use crate::core::preferences::{AiProvider, Preferences};

/// Selectable model entry returned by `chevelle ai-discover --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiModelOption {
    pub id: String,
    pub label: String,
}

/// Discovered AI provider or installed local CLI harness (`opencode`, `agy`, `codex`, `claude`, `ollama`, or API).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredAiProvider {
    pub id: String,
    pub label: String,
    /// `"harness"` (installed CLI), `"local"` (Ollama), or `"api"` (API key).
    pub kind: String,
    pub installed: bool,
    pub binary_path: Option<String>,
    pub needs_api_key: bool,
    pub needs_base_url: bool,
    pub models: Vec<AiModelOption>,
}

/// Parse `agy models` stdout (`<id>\t<Display Name>`) into `AiModelOption`s.
pub fn parse_agy_models_output(stdout: &str) -> Vec<AiModelOption> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Fetching") {
            continue;
        }
        if let Some((id, label)) = trimmed.split_once('\t') {
            let id = id.trim();
            let label = label.trim();
            if !id.is_empty() {
                out.push(AiModelOption {
                    id: id.to_string(),
                    label: if label.is_empty() {
                        id.to_string()
                    } else {
                        label.to_string()
                    },
                });
            }
        }
    }
    out
}

/// Parse `opencode models` stdout into `AiModelOption`s.
pub fn parse_opencode_models_output(stdout: &str) -> Vec<AiModelOption> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let token = line.split_whitespace().next().unwrap_or("").trim();
        if token.contains('/') && !token.starts_with("http") && !token.starts_with('-') {
            out.push(AiModelOption {
                id: token.to_string(),
                label: token.to_string(),
            });
        }
    }
    out
}

/// Parse `ollama list` stdout (`NAME  ID  SIZE  MODIFIED`) into `AiModelOption`s.
pub fn parse_ollama_list_output(stdout: &str) -> Vec<AiModelOption> {
    let mut out = Vec::new();
    for (idx, line) in stdout.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (idx == 0 && trimmed.to_uppercase().starts_with("NAME")) {
            continue;
        }
        if let Some(name) = trimmed.split_whitespace().next()
            && !name.is_empty()
        {
            out.push(AiModelOption {
                id: name.to_string(),
                label: name.to_string(),
            });
        }
    }
    out
}

async fn run_probe_stdout(bin: &Path, args: &[&str]) -> Option<String> {
    let fut = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output();
    let out = tokio::time::timeout(Duration::from_secs(4), fut)
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Detect installed AI harnesses (`opencode`, `agy`, `codex`, `claude`, `ollama`) and list
/// ready-to-pick models so the user never has to type commands, URLs, or model strings by hand.
pub async fn discover_ai_providers() -> Vec<DiscoveredAiProvider> {
    let mut providers = Vec::new();

    // 1. OpenCode (includes OpenCode Free models)
    let opencode_bin = which::which("opencode").ok();
    let mut opencode_models = vec![
        AiModelOption {
            id: "default".into(),
            label: "Default (OpenCode configured)".into(),
        },
        AiModelOption {
            id: "opencode/big-pickle".into(),
            label: "OpenCode Free · Big Pickle".into(),
        },
        AiModelOption {
            id: "opencode/gpt-5-nano".into(),
            label: "OpenCode Free · GPT-5 Nano".into(),
        },
        AiModelOption {
            id: "opencode/minimax-m2.5-free".into(),
            label: "OpenCode Free · MiniMax M2.5".into(),
        },
    ];
    if let Some(ref bin) = opencode_bin
        && let Some(stdout) = run_probe_stdout(bin, &["models"]).await
    {
        let live = parse_opencode_models_output(&stdout);
        for m in live {
            if !opencode_models.iter().any(|x| x.id == m.id) {
                opencode_models.push(m);
            }
        }
    }
    providers.push(DiscoveredAiProvider {
        id: "opencode".into(),
        label: "OpenCode".into(),
        kind: "harness".into(),
        installed: opencode_bin.is_some(),
        binary_path: opencode_bin.map(|p| p.display().to_string()),
        needs_api_key: false,
        needs_base_url: false,
        models: opencode_models,
    });

    // 2. Antigravity (`agy`)
    let agy_bin = which::which("agy").ok();
    let mut agy_models = if let Some(ref bin) = agy_bin {
        run_probe_stdout(bin, &["models"])
            .await
            .map(|s| parse_agy_models_output(&s))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if agy_models.is_empty() {
        agy_models = vec![
            AiModelOption {
                id: "default".into(),
                label: "Default (Antigravity)".into(),
            },
            AiModelOption {
                id: "gemini-4-neon-medium".into(),
                label: "Gemini Neon (Medium)".into(),
            },
            AiModelOption {
                id: "gemini-4-carbon-medium".into(),
                label: "Gemini Carbon (Medium)".into(),
            },
        ];
    }
    providers.push(DiscoveredAiProvider {
        id: "antigravity".into(),
        label: "Antigravity (agy)".into(),
        kind: "harness".into(),
        installed: agy_bin.is_some(),
        binary_path: agy_bin.map(|p| p.display().to_string()),
        needs_api_key: false,
        needs_base_url: false,
        models: agy_models,
    });

    // 3. Codex CLI (`codex`)
    let codex_bin = which::which("codex").ok();
    providers.push(DiscoveredAiProvider {
        id: "codex".into(),
        label: "Codex CLI".into(),
        kind: "harness".into(),
        installed: codex_bin.is_some(),
        binary_path: codex_bin.map(|p| p.display().to_string()),
        needs_api_key: false,
        needs_base_url: false,
        models: vec![
            AiModelOption {
                id: "default".into(),
                label: "Default (Codex configured)".into(),
            },
            AiModelOption {
                id: "gpt-5.4-mini".into(),
                label: "GPT-5.4 Mini (fast)".into(),
            },
            AiModelOption {
                id: "gpt-5.4".into(),
                label: "GPT-5.4".into(),
            },
            AiModelOption {
                id: "o4-mini".into(),
                label: "o4-mini".into(),
            },
        ],
    });

    // 4. Claude Code (`claude`)
    let claude_bin = which::which("claude").ok();
    providers.push(DiscoveredAiProvider {
        id: "claude-code".into(),
        label: "Claude Code".into(),
        kind: "harness".into(),
        installed: claude_bin.is_some(),
        binary_path: claude_bin.map(|p| p.display().to_string()),
        needs_api_key: false,
        needs_base_url: false,
        models: vec![
            AiModelOption {
                id: "default".into(),
                label: "Default (Claude Code)".into(),
            },
            AiModelOption {
                id: "haiku".into(),
                label: "Claude Haiku (fast)".into(),
            },
            AiModelOption {
                id: "sonnet".into(),
                label: "Claude Sonnet".into(),
            },
            AiModelOption {
                id: "opus".into(),
                label: "Claude Opus".into(),
            },
        ],
    });

    // 5. Ollama (local models)
    let ollama_bin = which::which("ollama").ok();
    let mut ollama_models = if let Some(ref bin) = ollama_bin {
        run_probe_stdout(bin, &["list"])
            .await
            .map(|s| parse_ollama_list_output(&s))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if ollama_models.is_empty() {
        ollama_models = vec![
            AiModelOption {
                id: "llama3.2".into(),
                label: "llama3.2".into(),
            },
            AiModelOption {
                id: "qwen2.5:7b".into(),
                label: "qwen2.5:7b".into(),
            },
        ];
    }
    providers.push(DiscoveredAiProvider {
        id: "ollama".into(),
        label: "Ollama (Local)".into(),
        kind: "local".into(),
        installed: ollama_bin.is_some(),
        binary_path: ollama_bin.map(|p| p.display().to_string()),
        needs_api_key: false,
        needs_base_url: true,
        models: ollama_models,
    });

    // 6. Gemini API (API key)
    providers.push(DiscoveredAiProvider {
        id: "gemini".into(),
        label: "Gemini (API key)".into(),
        kind: "api".into(),
        installed: true,
        binary_path: None,
        needs_api_key: true,
        needs_base_url: false,
        models: vec![
            AiModelOption {
                id: "gemini-2.5-flash".into(),
                label: "Gemini 2.5 Flash".into(),
            },
            AiModelOption {
                id: "gemini-2.5-pro".into(),
                label: "Gemini 2.5 Pro".into(),
            },
        ],
    });

    // 7. OpenAI-compatible API (API key + Base URL)
    providers.push(DiscoveredAiProvider {
        id: "openai-compatible".into(),
        label: "OpenAI-compatible (API key)".into(),
        kind: "api".into(),
        installed: true,
        binary_path: None,
        needs_api_key: true,
        needs_base_url: true,
        models: vec![
            AiModelOption {
                id: "gpt-4o-mini".into(),
                label: "gpt-4o-mini".into(),
            },
            AiModelOption {
                id: "gpt-4.1-mini".into(),
                label: "gpt-4.1-mini".into(),
            },
            AiModelOption {
                id: "gpt-4o".into(),
                label: "gpt-4o".into(),
            },
        ],
    });

    providers
}

/// Candidate release hint passed to the optional AI assistant (never raw audio).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiCandidateHint {
    pub release_mbid: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub score: i32,
}

/// Existing match summary sent to the AI assistant during `--verify` mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiProposedMatch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub matched_by: String,
}

/// Local metadata payload sent to the AI assistant for a single unmatched, ambiguous,
/// or already-matched (verification) track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiTrackInput {
    pub path: PathBuf,
    pub filename: String,
    pub duration_seconds: f64,
    pub current_tags: TagSnapshot,
    pub reason: String,
    pub candidates: Vec<AiCandidateHint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_match: Option<AiProposedMatch>,
}

/// Structured JSON suggestion returned by an AI provider for one track.
/// Strict role: the AI NEVER invents final tags directly; it either selects one of the
/// MusicBrainz candidates (`release_mbid`) or suggests clean `{ artist, title }` for
/// Chevelle to re-verify against MusicBrainz & Cover Art Archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiTrackSuggestion {
    pub filename: String,
    #[serde(default)]
    pub release_mbid: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SuggestionsEnvelope {
    suggestions: Vec<AiTrackSuggestion>,
}

/// Build the strict system + user prompt sent to any AI provider.
pub fn build_ai_assist_prompt(tracks: &[AiTrackInput]) -> String {
    let payload = serde_json::to_string_pretty(tracks).unwrap_or_else(|_| "[]".to_string());
    format!(
        "You assist an audio CD tagger (Chevelle) with ONLY unmatched or ambiguous tracks.\n\
         Rules:\n\
         1. Return STRICT JSON matching {{\"suggestions\": [{{\"filename\": \"...\", \"release_mbid\": null|\"...\", \"artist\": null|\"...\", \"title\": null|\"...\", \"album\": null|\"...\", \"note\": null|\"...\"}}]}}.\n\
         2. Either choose a `release_mbid` from the provided `candidates`, OR return clean canonical `artist`, `title`, and optional studio `album` so Chevelle can re-query MusicBrainz and iTunes.\n\
         3. Never invent track numbers or bootleg compilations. If unsure, omit the track or leave fields null.\n\n\
         Tracks:\n{payload}"
    )
}

/// Build the strict verification prompt sent when checking already-identified tracks.
/// The AI only returns entries for tracks whose `proposed_match` looks wrong or non-canonical.
pub fn build_ai_verify_prompt(tracks: &[AiTrackInput]) -> String {
    let payload = serde_json::to_string_pretty(tracks).unwrap_or_else(|_| "[]".to_string());
    format!(
        "You audit ALREADY-IDENTIFIED tracks in an audio CD tagger (Chevelle).\n\
         For each track, compare `filename`, `duration_seconds`, and `current_tags` against `proposed_match`.\n\
         Rules:\n\
         1. Return STRICT JSON matching {{\"suggestions\": [{{\"filename\": \"...\", \"release_mbid\": null|\"...\", \"artist\": \"...\", \"title\": \"...\", \"album\": \"...\", \"note\": \"...\"}}]}}.\n\
         2. If `proposed_match` is already the correct song, artist, and original official studio album, OMIT that track from `suggestions`.\n\
         3. Only include a track when `proposed_match` is WRONG (wrong song, wrong artist, cover/tribute/karaoke, live/remix version instead of studio, greatest hits/compilation instead of original studio album). Provide the canonical `artist`, `title`, original studio `album`, and brief `note` explaining why.\n\
         4. Never invent track numbers. If unsure, omit the track.\n\n\
         Tracks:\n{payload}"
    )
}

/// Strip ANSI terminal escape sequences (e.g. colored output from `opencode run`).
fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for seq_c in chars.by_ref() {
                if seq_c.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Parse structured JSON suggestions from an AI provider response (supports ANSI colors, raw JSON, or ```json fenced blocks).
pub fn parse_ai_suggestions_json(raw: &str) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let cleaned = strip_ansi_codes(raw);
    let trimmed = cleaned.trim();
    let json_slice = extract_json_block(trimmed).unwrap_or(trimmed);

    if let Ok(env) = serde_json::from_str::<SuggestionsEnvelope>(json_slice) {
        return Ok(env.suggestions);
    }
    if let Ok(list) = serde_json::from_str::<Vec<AiTrackSuggestion>>(json_slice) {
        return Ok(list);
    }

    Err(ChevelleError::InvalidArgument(
        "AI provider returned invalid JSON; expected {\"suggestions\": [...]}.".to_string(),
    ))
}

fn extract_json_block(text: &str) -> Option<&str> {
    if let Some(start) = text.find("```json") {
        let after = &text[start + 7..];
        if let Some(end) = after.find("```") {
            return Some(after[..end].trim());
        }
    }
    if let Some(start) = text.find("```") {
        let after = &text[start + 3..];
        if let Some(end) = after.find("```") {
            let candidate = after[..end].trim();
            if candidate.starts_with('{') || candidate.starts_with('[') {
                return Some(candidate);
            }
        }
    }
    // Scan for balanced `{...}` objects containing `"suggestions"`, respecting JSON string literals.
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut depth = 0usize;
            let mut in_str = false;
            let mut escape = false;
            let mut j = i;
            while j < bytes.len() {
                let b = bytes[j];
                if in_str {
                    if escape {
                        escape = false;
                    } else if b == b'\\' {
                        escape = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else {
                    match b {
                        b'"' => in_str = true,
                        b'{' => depth += 1,
                        b'}' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                let slice = &text[i..=j];
                                if slice.contains("\"suggestions\"") {
                                    return Some(slice);
                                }
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                j += 1;
            }
        }
        i += 1;
    }
    if let (Some(s), Some(e)) = (text.find('{'), text.rfind('}'))
        && s < e
    {
        return Some(&text[s..=e]);
    }
    if let (Some(s), Some(e)) = (text.find('['), text.rfind(']'))
        && s < e
    {
        return Some(&text[s..=e]);
    }
    None
}

/// Query the configured optional AI provider for clean `{ artist, title }` or candidate `release_mbid`
/// suggestions. Never logs or leaks `ai_api_key`.
pub async fn request_ai_suggestions(
    prefs: &Preferences,
    tracks: &[AiTrackInput],
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let prompt = build_ai_assist_prompt(tracks);
    request_ai_suggestions_with_prompt(prefs, tracks, &prompt).await
}

/// Query the configured optional AI provider with a custom prompt (used by both assist and verify).
pub async fn request_ai_suggestions_with_prompt(
    prefs: &Preferences,
    tracks: &[AiTrackInput],
    prompt: &str,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    if !prefs.ai_enabled || prefs.ai_provider == AiProvider::None {
        return Err(ChevelleError::InvalidArgument(
            "AI Assist is disabled. Enable it and choose a provider in Settings.".to_string(),
        ));
    }
    if tracks.is_empty() {
        return Ok(Vec::new());
    }

    match prefs.ai_provider {
        AiProvider::None => Err(ChevelleError::InvalidArgument(
            "No AI provider selected in Settings.".to_string(),
        )),
        AiProvider::Opencode => {
            let bin = which::which("opencode").map_err(|_| {
                ChevelleError::InvalidArgument(
                    "OpenCode CLI (`opencode`) is not installed or not in PATH — install it or pick another provider in Settings."
                        .to_string(),
                )
            })?;
            request_harness_cli(
                &bin,
                AiProvider::Opencode,
                prefs.ai_model.as_deref(),
                prompt,
            )
            .await
        }
        AiProvider::Antigravity => {
            let bin = which::which("agy").map_err(|_| {
                ChevelleError::InvalidArgument(
                    "Antigravity CLI (`agy`) is not installed or not in PATH — install it or pick another provider in Settings."
                        .to_string(),
                )
            })?;
            request_harness_cli(
                &bin,
                AiProvider::Antigravity,
                prefs.ai_model.as_deref(),
                prompt,
            )
            .await
        }
        AiProvider::Codex => {
            let bin = which::which("codex").map_err(|_| {
                ChevelleError::InvalidArgument(
                    "Codex CLI (`codex`) is not installed or not in PATH — install it or pick another provider in Settings."
                        .to_string(),
                )
            })?;
            request_harness_cli(&bin, AiProvider::Codex, prefs.ai_model.as_deref(), prompt).await
        }
        AiProvider::ClaudeCode => {
            let bin = which::which("claude").map_err(|_| {
                ChevelleError::InvalidArgument(
                    "Claude Code CLI (`claude`) is not installed or not in PATH — install it or pick another provider in Settings."
                        .to_string(),
                )
            })?;
            request_harness_cli(
                &bin,
                AiProvider::ClaudeCode,
                prefs.ai_model.as_deref(),
                prompt,
            )
            .await
        }
        AiProvider::OpenaiCompatible | AiProvider::Ollama => {
            request_openai_compatible(prefs, prompt).await
        }
        AiProvider::Gemini => request_gemini(prefs, prompt).await,
        AiProvider::Acp => request_acp_stdio(prefs, prompt).await,
    }
}

const DEFAULT_AI_CLI_TIMEOUT: Duration = Duration::from_secs(90);

fn harness_login_hint(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::Opencode => "opencode auth login",
        AiProvider::Antigravity => "agy login",
        AiProvider::Codex => "codex login",
        AiProvider::ClaudeCode => "claude login",
        _ => "your AI provider login command",
    }
}

/// Produce a clear, actionable error when a CLI harness fails or prints an auth/quota notice
/// instead of valid JSON, so the tagging workflow never hangs or shows raw opaque errors.
pub fn classify_harness_cli_error(provider: AiProvider, stderr: &str, stdout: &str) -> String {
    let clean_err = strip_ansi_codes(stderr).trim().to_string();
    let clean_out = strip_ansi_codes(stdout).trim().to_string();
    let combined_lower = format!("{clean_err}\n{clean_out}").to_ascii_lowercase();
    let name = provider.as_str();
    let login_hint = harness_login_hint(provider);

    let auth_terms = [
        "not logged in",
        "please log in",
        "please sign in",
        "login required",
        "authentication required",
        "authenticate",
        "unauthorized",
        "invalid api key",
        "missing api key",
        "api key not found",
        "no credentials",
        "credentials not found",
        "not authenticated",
        "401 ",
        "403 ",
    ];
    if auth_terms.iter().any(|t| combined_lower.contains(t)) {
        return format!(
            "{name} is not logged in or lacks valid credentials — run `{login_hint}` or pick another provider in Settings."
        );
    }

    let quota_terms = ["rate limit", "too many requests", "quota exceeded", "429 "];
    if quota_terms.iter().any(|t| combined_lower.contains(t)) {
        return format!(
            "{name} reached its rate limit or quota — wait a moment or pick another provider/model in Settings."
        );
    }

    let model_terms = [
        "model not found",
        "unknown model",
        "invalid model",
        "model does not exist",
        "unsupported model",
    ];
    if model_terms.iter().any(|t| combined_lower.contains(t)) {
        return format!(
            "{name} rejected the selected model — choose a different model in Settings."
        );
    }

    let detail = if !clean_err.is_empty() {
        clean_err
    } else if !clean_out.is_empty() {
        clean_out
    } else {
        "CLI exited with an error".to_string()
    };
    let truncated: String = detail.chars().take(240).collect();
    format!("{name} failed: {truncated}")
}

/// Run an installed official AI CLI harness (`opencode`, `agy`, `codex`, `claude`) cleanly
/// without requiring manual API keys or custom commands. Enforces a timeout so interactive
/// login prompts can never hang Chevelle.
pub async fn request_harness_cli(
    binary: &Path,
    provider: AiProvider,
    model: Option<&str>,
    prompt: &str,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    request_harness_cli_with_timeout(binary, provider, model, prompt, DEFAULT_AI_CLI_TIMEOUT).await
}

/// Same as `request_harness_cli`, with an explicit timeout (useful for deterministic tests).
pub async fn request_harness_cli_with_timeout(
    binary: &Path,
    provider: AiProvider,
    model: Option<&str>,
    prompt: &str,
    timeout: Duration,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let clean_model = model
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default");

    let mut cmd = Command::new(binary);

    let pipe_stdin = match provider {
        AiProvider::Opencode => {
            cmd.arg("run");
            if let Some(m) = clean_model {
                cmd.args(["--model", m]);
            }
            cmd.arg(prompt);
            false
        }
        AiProvider::Antigravity => {
            cmd.args(["-p", "--output-format", "text"]);
            if let Some(m) = clean_model {
                cmd.args(["--model", m]);
            }
            cmd.arg(prompt);
            false
        }
        AiProvider::Codex => {
            cmd.arg("exec");
            if let Some(m) = clean_model {
                cmd.args(["-m", m]);
            }
            cmd.arg("-");
            true
        }
        AiProvider::ClaudeCode => {
            cmd.args(["-p", "--output-format", "text"]);
            if let Some(m) = clean_model {
                cmd.args(["--model", m]);
            }
            true
        }
        _ => {
            return Err(ChevelleError::InvalidArgument(
                "Unsupported CLI harness provider.".to_string(),
            ));
        }
    };

    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if pipe_stdin {
        cmd.stdin(std::process::Stdio::piped());
    } else {
        cmd.stdin(std::process::Stdio::null());
    }

    let mut child = cmd.spawn().map_err(|e| {
        ChevelleError::InvalidArgument(format!("Failed to launch {} CLI: {e}", provider.as_str()))
    })?;

    if pipe_stdin && let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(prompt.as_bytes()).await?;
        let _ = stdin.shutdown().await;
    }

    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(res) => res?,
        Err(_) => {
            return Err(ChevelleError::InvalidArgument(format!(
                "{} CLI timed out after {}s (it may be waiting for interactive login) — run `{}` or pick another provider in Settings.",
                provider.as_str(),
                timeout.as_secs(),
                harness_login_hint(provider),
            )));
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(ChevelleError::ProcessFailed {
            tool: provider.as_str().to_string(),
            code: output.status.code(),
            message: classify_harness_cli_error(provider, &stderr, &stdout),
        });
    }

    parse_ai_suggestions_json(&stdout).map_err(|_| {
        ChevelleError::InvalidArgument(classify_harness_cli_error(provider, &stderr, &stdout))
    })
}

async fn request_openai_compatible(
    prefs: &Preferences,
    prompt: &str,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let default_base = match prefs.ai_provider {
        AiProvider::Ollama => "http://127.0.0.1:11434/v1",
        _ => "https://api.openai.com/v1",
    };
    let base = prefs
        .ai_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_base)
        .trim_end_matches('/');

    let model = prefs
        .ai_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "AI model is empty — set an AI model name in Settings.".to_string(),
            )
        })?;

    let api_key = prefs
        .ai_api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());

    let is_local_base = base.starts_with("http://127.0.0.1")
        || base.starts_with("http://localhost")
        || base.starts_with("http://[::1]");
    if prefs.ai_provider == AiProvider::OpenaiCompatible && api_key.is_none() && !is_local_base {
        return Err(ChevelleError::InvalidArgument(
            "AI API key is required for OpenAI-compatible provider — configure it in Settings."
                .to_string(),
        ));
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;

    let url = format!("{base}/chat/completions");
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.1,
        "response_format": { "type": "json_object" },
        "messages": [
            { "role": "system", "content": "Return only valid JSON." },
            { "role": "user", "content": prompt }
        ]
    });

    let mut req = client.post(&url).json(&body);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    let resp = req.send().await.map_err(|e| {
        if prefs.ai_provider == AiProvider::Ollama && e.is_connect() {
            ChevelleError::InvalidArgument(format!(
                "Could not connect to Ollama at {base} — start it with `ollama serve` or pick another provider in Settings."
            ))
        } else {
            ChevelleError::InvalidArgument(format!(
                "AI provider request failed: {}",
                e.without_url()
            ))
        }
    })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        ChevelleError::InvalidArgument(format!("AI provider read failed: {}", e.without_url()))
    })?;

    if !status.is_success() {
        let code = status.as_u16();
        let hint = match code {
            401 | 403 => "API key rejected or unauthorized — check your AI API key in Settings.",
            404 => "endpoint or model not found — check Base URL and model in Settings.",
            429 => "rate limit or quota exceeded — wait a moment or switch provider in Settings.",
            _ => "check your endpoint, model, and API key in Settings.",
        };
        return Err(ChevelleError::InvalidArgument(format!(
            "AI provider returned HTTP {code} — {hint}"
        )));
    }

    let val: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        ChevelleError::InvalidArgument("AI provider returned non-JSON response.".to_string())
    })?;
    let content = val
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "AI provider response did not include message content.".to_string(),
            )
        })?;

    parse_ai_suggestions_json(content)
}

async fn request_gemini(
    prefs: &Preferences,
    prompt: &str,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let model = prefs
        .ai_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "AI model is empty — set a Gemini model in Settings (e.g. gemini-2.5-flash)."
                    .to_string(),
            )
        })?;

    let api_key = prefs
        .ai_api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "AI API key is required for Gemini — configure it in Settings.".to_string(),
            )
        })?;

    let base = prefs
        .ai_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("https://generativelanguage.googleapis.com/v1beta")
        .trim_end_matches('/');

    let url = format!("{base}/models/{model}:generateContent");
    let body = serde_json::json!({
        "contents": [{ "parts": [{ "text": prompt }] }],
        "generationConfig": { "responseMimeType": "application/json", "temperature": 0.1 }
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;

    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            ChevelleError::InvalidArgument(format!("Gemini request failed: {}", e.without_url()))
        })?;

    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        ChevelleError::InvalidArgument(format!("Gemini read failed: {}", e.without_url()))
    })?;

    if !status.is_success() {
        let code = status.as_u16();
        let hint = match code {
            401 | 403 => "API key invalid or unauthorized — check your Gemini API key in Settings.",
            404 => "model not found — pick another Gemini model in Settings.",
            429 => "rate limit or quota exceeded — wait a moment or switch provider in Settings.",
            _ => "check your model and API key in Settings.",
        };
        return Err(ChevelleError::InvalidArgument(format!(
            "Gemini API returned HTTP {code} — {hint}"
        )));
    }

    let val: serde_json::Value = serde_json::from_str(&text).map_err(|_| {
        ChevelleError::InvalidArgument("Gemini API returned non-JSON response.".to_string())
    })?;
    let content = val
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .and_then(|a| a.first())
        .and_then(|p| p.get("text"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "Gemini API response did not include text output.".to_string(),
            )
        })?;

    parse_ai_suggestions_json(content)
}

/// Official ACP (Agent Client Protocol) stdio JSON-RPC bridge.
/// Runs the user-configured `ai_acp_command` cleanly over stdin/stdout without scraping or bypassing ToS.
pub async fn request_acp_stdio(
    prefs: &Preferences,
    prompt: &str,
) -> Result<Vec<AiTrackSuggestion>, ChevelleError> {
    let cmd_line = prefs
        .ai_acp_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(
                "ACP command is empty — configure `ai_acp_command` in Settings.".to_string(),
            )
        })?;

    let parts: Vec<&str> = cmd_line.split_whitespace().collect();
    let program = parts[0];
    let args = &parts[1..];

    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            ChevelleError::InvalidArgument(format!("Failed to launch ACP command '{program}': {e}"))
        })?;

    let rpc_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "chevelle/ai_assist",
        "params": {
            "model": prefs.ai_model,
            "prompt": prompt
        }
    });

    if let Some(mut stdin) = child.stdin.take() {
        let mut line = serde_json::to_string(&rpc_req)
            .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;
        line.push('\n');
        stdin.write_all(line.as_bytes()).await?;
        let _ = stdin.shutdown().await;
    }

    let output = match tokio::time::timeout(DEFAULT_AI_CLI_TIMEOUT, child.wait_with_output()).await
    {
        Ok(res) => res?,
        Err(_) => {
            return Err(ChevelleError::InvalidArgument(format!(
                "ACP command '{program}' timed out after {}s.",
                DEFAULT_AI_CLI_TIMEOUT.as_secs()
            )));
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ChevelleError::ProcessFailed {
            tool: program.to_string(),
            code: output.status.code(),
            message: if stderr.is_empty() {
                "ACP command exited with an error".to_string()
            } else {
                stderr
            },
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    // Support JSON-RPC envelope `{"jsonrpc":"2.0","id":1,"result":...}` or direct JSON suggestions
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
            && let Some(result) = val.get("result")
        {
            if let Some(s) = result.as_str() {
                return parse_ai_suggestions_json(s);
            }
            if let Ok(parsed) = parse_ai_suggestions_json(&result.to_string()) {
                return Ok(parsed);
            }
        }
    }

    parse_ai_suggestions_json(&stdout)
}

/// Apply validated AI suggestions in batches of 15, re-querying MusicBrainz / iTunes / Cover Art Archive
/// for each track and returning an `IdentifyReport` whose `file_plans` are marked
/// `matched_by = "ai_suggestion"` for mandatory human review in `Before / After Preview`.
pub async fn run_ai_assist<F>(
    target: &Path,
    prefs: &Preferences,
    only_files: &[PathBuf],
    mut on_progress: F,
) -> Result<IdentifyReport, ChevelleError>
where
    F: FnMut(IdentifyProgressEvent),
{
    let scan = scan_collection(target)?;
    let mut warnings = scan.warnings;

    let selected_tracks: Vec<_> = if only_files.is_empty() {
        scan.tracks
    } else {
        scan.tracks
            .into_iter()
            .filter(|t| only_files.iter().any(|p| p == &t.path))
            .collect()
    };

    if selected_tracks.is_empty() {
        return Ok(IdentifyReport {
            target: target.to_path_buf(),
            fpcalc_available: crate::core::metadata::provider::find_fpcalc().is_some(),
            used_text_fallback: true,
            per_track: true,
            warnings,
            decision: CanonicalDecision::None {
                reason: "No unmatched audio files to inspect with AI.".to_string(),
            },
            plan: None,
        });
    }

    let client = OnlineMetadataClient::new(prefs.acoustid_api_key.clone())?;
    let total = selected_tracks.len();
    let mut file_plans: Vec<FileTagPlan> = Vec::new();
    let mut unmatched_files: Vec<PathBuf> = Vec::new();
    let mut first_cover: Option<String> = None;
    let mut first_cover_source: Option<String> = None;
    let mut processed = 0usize;

    const BATCH_SIZE: usize = 15;
    for chunk in selected_tracks.chunks(BATCH_SIZE) {
        let ai_inputs: Vec<AiTrackInput> = chunk
            .iter()
            .map(|t| AiTrackInput {
                path: t.path.clone(),
                filename: t.filename.clone(),
                duration_seconds: t.duration_seconds,
                current_tags: t.tags.clone(),
                reason: "unmatched".to_string(),
                candidates: Vec::new(),
                proposed_match: None,
            })
            .collect();

        on_progress(IdentifyProgressEvent {
            event: "progress".to_string(),
            current: processed.saturating_add(1).min(total),
            total,
            filename: chunk
                .first()
                .map(|t| t.filename.clone())
                .unwrap_or_default(),
            stage: format!("Querying AI batch ({}/{total})…", processed + chunk.len()),
            matched: file_plans.len(),
        });

        let suggestions = match request_ai_suggestions(prefs, &ai_inputs).await {
            Ok(s) => s,
            Err(e) => {
                if file_plans.is_empty() {
                    return Err(e);
                }
                warnings.push(format!("AI batch failed: {e}"));
                for tr in chunk {
                    unmatched_files.push(tr.path.clone());
                }
                processed += chunk.len();
                continue;
            }
        };

        for tr in chunk {
            processed += 1;
            on_progress(IdentifyProgressEvent {
                event: "progress".to_string(),
                current: processed,
                total,
                filename: tr.filename.clone(),
                stage: "Verifying AI suggestion…".to_string(),
                matched: file_plans.len(),
            });

            let local_input = LocalTrackInput {
                path: tr.path.clone(),
                duration_seconds: tr.duration_seconds,
                current_tags: tr.tags.clone(),
                recording_mbid: tr.tags.recording_mbid.clone(),
            };

            let Some(sug) = suggestions.iter().find(|s| s.filename == tr.filename) else {
                unmatched_files.push(tr.path.clone());
                continue;
            };

            let mut resolved_release = None;

            // Path A: AI selected a MusicBrainz release_mbid -> fetch & verify directly from MusicBrainz
            if let Some(mbid) = sug.release_mbid.as_deref().filter(|s| !s.trim().is_empty())
                && let Ok(Some(rel)) = client.fetch_release_details(mbid, 0.85, false).await
            {
                resolved_release = Some(rel);
            }

            // Path B: AI suggested clean { artist, title, album? } -> re-query MusicBrainz
            let clean_title = sug.title.as_deref().filter(|s| !s.trim().is_empty());
            let clean_artist = sug.artist.as_deref().filter(|s| !s.trim().is_empty());
            let clean_album = sug.album.as_deref().filter(|s| !s.trim().is_empty());

            if resolved_release.is_none()
                && let Some(title) = clean_title
                && let Ok(recs) = client
                    .search_recording_matches_by_text(title, clean_artist, clean_album)
                    .await
                && let Some(best_rec) =
                    select_best_recording_match(&recs, clean_artist, Some(title))
                && let Ok(releases) = client
                    .fetch_releases_for_recording(&best_rec.mbid, 0.85, false)
                    .await
                && let CanonicalDecision::Selected { chosen, .. } =
                    select_canonical_release_for_track_with_title(
                        &releases,
                        DEFAULT_CONFIDENCE_THRESHOLD,
                        clean_artist,
                        Some(title),
                    )
            {
                resolved_release = Some(chosen.candidate);
            }

            if let Some(release) = resolved_release {
                let resolved_cover = client
                    .resolve_validated_cover(
                        &release.release_mbid,
                        &release.release_group_mbid,
                        &[],
                        Some(&release.album_artist),
                        Some(&release.title),
                    )
                    .await;
                let cover = resolved_cover.as_ref().map(|c| c.url.clone());
                let mut match_input = local_input;
                if match_input.current_tags.title.is_none() {
                    match_input.current_tags.title = sug.title.clone();
                }
                if match_input.current_tags.artist.is_none() {
                    match_input.current_tags.artist = sug.artist.clone();
                }
                if let Some(mut fp) = build_single_track_plan(&match_input, &release, cover.clone())
                {
                    fp.before = tr.tags.clone();
                    fp.matched_by = "ai_suggestion".to_string();
                    if let Some(ref rc) = resolved_cover {
                        fp.cover_source = Some(rc.source.clone());
                    }
                    if first_cover.is_none() {
                        first_cover = cover;
                        first_cover_source = fp.cover_source.clone();
                    }
                    file_plans.push(fp);
                    continue;
                }
            }

            // Path C: Fallback verification via Deezer + iTunes Search API when MusicBrainz lacks the clean studio album
            if let Some(title) = clean_title {
                let query = match (clean_artist, clean_album) {
                    (Some(a), Some(al)) => format!("{a} {title} {al}"),
                    (Some(a), None) => format!("{a} {title}"),
                    _ => title.to_string(),
                };
                let (deezer_res, itunes_res) = tokio::join!(
                    client.search_deezer_tracks(&query, clean_artist, Some(title), 8),
                    client.search_itunes_tracks(&query, clean_artist, Some(title), 8),
                );
                let norm_sug_album =
                    clean_album.map(crate::core::metadata::canonical::normalize_title);
                let mut hits = deezer_res.unwrap_or_default();
                hits.extend(itunes_res.unwrap_or_default());
                if let Some(ref sa) = norm_sug_album
                    && !sa.is_empty()
                {
                    for h in &mut hits {
                        let ha = crate::core::metadata::canonical::normalize_title(&h.album);
                        if !ha.is_empty()
                            && (ha == *sa || ha.contains(sa.as_str()) || sa.contains(&ha))
                        {
                            h.canonical_score += 40;
                        }
                    }
                }
                hits.sort_by(|a, b| {
                    b.canonical_score
                        .cmp(&a.canonical_score)
                        .then_with(|| a.year.unwrap_or(u32::MAX).cmp(&b.year.unwrap_or(u32::MAX)))
                });
                if let Some(best) = hits.into_iter().find(|h| h.canonical_score >= 80) {
                    let fp =
                        best.to_file_tag_plan(tr.path.clone(), tr.tags.clone(), "ai_suggestion");
                    if first_cover.is_none() {
                        first_cover = fp.cover_art_url.clone();
                        first_cover_source = fp.cover_source.clone();
                    }
                    file_plans.push(fp);
                    continue;
                }
            }

            unmatched_files.push(tr.path.clone());
        }
    }

    if !file_plans.is_empty() {
        warnings.insert(
            0,
            "AI suggestions verified on MusicBrainz — review Before / After Preview carefully before applying."
                .to_string(),
        );
    }

    let plan = if file_plans.is_empty() {
        None
    } else {
        Some(AlbumTagPlan {
            release_mbid: "per-track".to_string(),
            release_group_mbid: String::new(),
            album_title: format!("AI Assist ({} tracks verified)", file_plans.len()),
            album_artist: "AI suggestion — review before applying".to_string(),
            year: None,
            file_plans,
            unmatched_files,
            missing_tracks: Vec::new(),
            cover_art_url: first_cover,
            cover_source: first_cover_source,
            musicbrainz_url: String::new(),
        })
    };

    let decision = if plan.is_some() {
        CanonicalDecision::None {
            reason: "AI suggestions ready — review before applying.".to_string(),
        }
    } else {
        CanonicalDecision::None {
            reason: "AI Assist could not verify any canonical MusicBrainz matches.".to_string(),
        }
    };

    Ok(IdentifyReport {
        target: target.to_path_buf(),
        fpcalc_available: crate::core::metadata::provider::find_fpcalc().is_some(),
        used_text_fallback: true,
        per_track: true,
        warnings,
        decision,
        plan,
    })
}

/// Audit already-matched tracks in an `AlbumTagPlan` using the configured optional AI provider.
/// Only tracks where the AI flags a wrong/non-canonical match are re-queried on MusicBrainz,
/// Deezer, and iTunes. Returns only the suggested corrections (`matched_by = "ai_suggestion"`).
pub async fn run_ai_verify<F>(
    target: &Path,
    prefs: &Preferences,
    existing_plan: &AlbumTagPlan,
    mut on_progress: F,
) -> Result<IdentifyReport, ChevelleError>
where
    F: FnMut(IdentifyProgressEvent),
{
    let scan = scan_collection(target)?;
    let mut warnings = scan.warnings;

    let scanned_by_path: std::collections::HashMap<PathBuf, _> = scan
        .tracks
        .into_iter()
        .map(|t| (t.path.clone(), t))
        .collect();

    let items: Vec<(FileTagPlan, f64, String)> = existing_plan
        .file_plans
        .iter()
        .map(|fp| {
            let dur = scanned_by_path
                .get(&fp.path)
                .map(|t| t.duration_seconds)
                .unwrap_or(0.0);
            let filename = fp
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (fp.clone(), dur, filename)
        })
        .collect();

    if items.is_empty() {
        return Ok(IdentifyReport {
            target: target.to_path_buf(),
            fpcalc_available: crate::core::metadata::provider::find_fpcalc().is_some(),
            used_text_fallback: true,
            per_track: true,
            warnings,
            decision: CanonicalDecision::None {
                reason: "No matched tracks to verify with AI.".to_string(),
            },
            plan: None,
        });
    }

    let client = OnlineMetadataClient::new(prefs.acoustid_api_key.clone())?;
    let total = items.len();
    let mut corrections: Vec<FileTagPlan> = Vec::new();
    let mut first_cover: Option<String> = None;
    let mut first_cover_source: Option<String> = None;
    let mut processed = 0usize;

    const BATCH_SIZE: usize = 15;
    for chunk in items.chunks(BATCH_SIZE) {
        let ai_inputs: Vec<AiTrackInput> = chunk
            .iter()
            .map(|(fp, dur, filename)| AiTrackInput {
                path: fp.path.clone(),
                filename: filename.clone(),
                duration_seconds: *dur,
                current_tags: fp.before.clone(),
                reason: "verify_match".to_string(),
                candidates: Vec::new(),
                proposed_match: Some(AiProposedMatch {
                    title: fp.after.title.clone(),
                    artist: fp.after.artist.clone(),
                    album: fp.after.album.clone(),
                    year: fp.after.year,
                    matched_by: fp.matched_by.clone(),
                }),
            })
            .collect();

        on_progress(IdentifyProgressEvent {
            event: "progress".to_string(),
            current: processed.saturating_add(1).min(total),
            total,
            filename: chunk.first().map(|(_, _, f)| f.clone()).unwrap_or_default(),
            stage: format!("AI auditing matches ({}/{total})…", processed + chunk.len()),
            matched: corrections.len(),
        });

        let prompt = build_ai_verify_prompt(&ai_inputs);
        let suggestions = match request_ai_suggestions_with_prompt(prefs, &ai_inputs, &prompt).await
        {
            Ok(s) => s,
            Err(e) => {
                if corrections.is_empty() && processed == 0 {
                    return Err(e);
                }
                warnings.push(format!("AI verify batch failed: {e}"));
                processed += chunk.len();
                continue;
            }
        };

        for (fp_orig, dur, filename) in chunk {
            processed += 1;
            let Some(sug) = suggestions.iter().find(|s| s.filename == *filename) else {
                continue;
            };
            let has_fix = sug
                .release_mbid
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || sug.title.as_deref().is_some_and(|s| !s.trim().is_empty())
                || sug.artist.as_deref().is_some_and(|s| !s.trim().is_empty());
            if !has_fix {
                continue;
            }

            on_progress(IdentifyProgressEvent {
                event: "progress".to_string(),
                current: processed,
                total,
                filename: filename.clone(),
                stage: "Verifying AI correction…".to_string(),
                matched: corrections.len(),
            });

            let local_input = LocalTrackInput {
                path: fp_orig.path.clone(),
                duration_seconds: *dur,
                current_tags: fp_orig.before.clone(),
                recording_mbid: None,
            };

            let mut resolved_release = None;

            if let Some(mbid) = sug.release_mbid.as_deref().filter(|s| !s.trim().is_empty())
                && let Ok(Some(rel)) = client.fetch_release_details(mbid, 0.85, false).await
            {
                resolved_release = Some(rel);
            }

            let clean_title = sug
                .title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(fp_orig.after.title.as_deref());
            let clean_artist = sug
                .artist
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(fp_orig.after.artist.as_deref());
            let clean_album = sug.album.as_deref().filter(|s| !s.trim().is_empty());

            if resolved_release.is_none()
                && let Some(title) = clean_title
                && let Ok(recs) = client
                    .search_recording_matches_by_text(title, clean_artist, clean_album)
                    .await
                && let Some(best_rec) =
                    select_best_recording_match(&recs, clean_artist, Some(title))
                && let Ok(releases) = client
                    .fetch_releases_for_recording(&best_rec.mbid, 0.85, false)
                    .await
                && let CanonicalDecision::Selected { chosen, .. } =
                    select_canonical_release_for_track_with_title(
                        &releases,
                        DEFAULT_CONFIDENCE_THRESHOLD,
                        clean_artist,
                        Some(title),
                    )
            {
                resolved_release = Some(chosen.candidate);
            }

            if let Some(release) = resolved_release {
                let resolved_cover = client
                    .resolve_validated_cover(
                        &release.release_mbid,
                        &release.release_group_mbid,
                        &[],
                        Some(&release.album_artist),
                        Some(&release.title),
                    )
                    .await;
                let cover = resolved_cover.as_ref().map(|c| c.url.clone());
                let mut match_input = local_input;
                if match_input.current_tags.title.is_none() {
                    match_input.current_tags.title = sug.title.clone();
                }
                if match_input.current_tags.artist.is_none() {
                    match_input.current_tags.artist = sug.artist.clone();
                }
                if let Some(mut fp) = build_single_track_plan(&match_input, &release, cover.clone())
                {
                    fp.before = fp_orig.before.clone();
                    fp.matched_by = "ai_suggestion".to_string();
                    if let Some(ref rc) = resolved_cover {
                        fp.cover_source = Some(rc.source.clone());
                    }
                    if first_cover.is_none() {
                        first_cover = cover;
                        first_cover_source = fp.cover_source.clone();
                    }
                    corrections.push(fp);
                    continue;
                }
            }

            if let Some(title) = clean_title {
                let query = match (clean_artist, clean_album) {
                    (Some(a), Some(al)) => format!("{a} {title} {al}"),
                    (Some(a), None) => format!("{a} {title}"),
                    _ => title.to_string(),
                };
                let (deezer_res, itunes_res) = tokio::join!(
                    client.search_deezer_tracks(&query, clean_artist, Some(title), 8),
                    client.search_itunes_tracks(&query, clean_artist, Some(title), 8),
                );
                let norm_sug_album =
                    clean_album.map(crate::core::metadata::canonical::normalize_title);
                let mut hits = deezer_res.unwrap_or_default();
                hits.extend(itunes_res.unwrap_or_default());
                if let Some(ref sa) = norm_sug_album
                    && !sa.is_empty()
                {
                    for h in &mut hits {
                        let ha = crate::core::metadata::canonical::normalize_title(&h.album);
                        if !ha.is_empty()
                            && (ha == *sa || ha.contains(sa.as_str()) || sa.contains(&ha))
                        {
                            h.canonical_score += 40;
                        }
                    }
                }
                hits.sort_by(|a, b| {
                    b.canonical_score
                        .cmp(&a.canonical_score)
                        .then_with(|| a.year.unwrap_or(u32::MAX).cmp(&b.year.unwrap_or(u32::MAX)))
                });
                if let Some(best) = hits.into_iter().find(|h| h.canonical_score >= 80) {
                    let fp = best.to_file_tag_plan(
                        fp_orig.path.clone(),
                        fp_orig.before.clone(),
                        "ai_suggestion",
                    );
                    if first_cover.is_none() {
                        first_cover = fp.cover_art_url.clone();
                        first_cover_source = fp.cover_source.clone();
                    }
                    corrections.push(fp);
                }
            }
        }
    }

    let summary_reason = if corrections.is_empty() {
        format!("AI verified {total} track(s): all matched tracks look correct.")
    } else {
        warnings.insert(
            0,
            format!(
                "AI verified {total} track(s) and suggested {} correction(s) — review Before / After Preview before applying.",
                corrections.len()
            ),
        );
        format!(
            "AI suggested {} correction(s) out of {total} verified track(s).",
            corrections.len()
        )
    };

    let plan = if corrections.is_empty() {
        None
    } else {
        Some(AlbumTagPlan {
            release_mbid: "per-track".to_string(),
            release_group_mbid: String::new(),
            album_title: format!("AI Verification ({} corrections)", corrections.len()),
            album_artist: "AI suggestion — review before applying".to_string(),
            year: None,
            file_plans: corrections,
            unmatched_files: Vec::new(),
            missing_tracks: Vec::new(),
            cover_art_url: first_cover,
            cover_source: first_cover_source,
            musicbrainz_url: String::new(),
        })
    };

    Ok(IdentifyReport {
        target: target.to_path_buf(),
        fpcalc_available: crate::core::metadata::provider::find_fpcalc().is_some(),
        used_text_fallback: true,
        per_track: true,
        warnings,
        decision: CanonicalDecision::None {
            reason: summary_reason,
        },
        plan,
    })
}

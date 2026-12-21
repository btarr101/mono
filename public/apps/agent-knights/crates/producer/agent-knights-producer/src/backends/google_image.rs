//! Direct Google Generative Language image-generation client.
//!
//! This is the default external image provider for the manga route. We call
//! the REST endpoint ourselves (no subagent, no OpenRouter) with the key from
//! `GOOGLE_GEMINI_API_KEY` in the environment or a `.env` file. The key travels
//! in the `x-goog-api-key` header so reqwest error URLs never echo it.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use agent_knights_artifacts::sniff_image_mime;
use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};

/// Environment variable (or `.env` key) holding the Google Generative Language API key.
pub const GOOGLE_API_KEY_ENV: &str = "GOOGLE_GEMINI_API_KEY";
/// Default image model used by the Google provider (Nano Banana 2).
pub const DEFAULT_GOOGLE_IMAGE_MODEL: &str = "gemini-3.1-flash-image";
const GOOGLE_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const APP_ENV_RELATIVE_TO_MANIFEST: &str = "../../../.env";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(240);
/// Request 2K outputs from the image model so the high-res raster pages stay sharp.
pub const DEFAULT_IMAGE_SIZE: &str = "2K";
const ERROR_MESSAGE_CHARS: usize = 600;

/// An image passed inline to the model as a conditioning reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAttachment {
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

/// One text + reference-image generation request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRequest {
    pub prompt: String,
    pub aspect_ratio: String,
    pub reference_images: Vec<ImageAttachment>,
    pub seed: Option<u64>,
}

/// A single generated image returned by a model backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedImage {
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub model: String,
}

/// Pluggable text-to-image backend. The Google provider is the default; tests
/// inject a fake so orchestration/caching can run without network calls.
pub trait ImageGenerator: Send + Sync {
    fn provider(&self) -> &str;
    fn model(&self) -> &str;
    fn generate(&self, request: &ImageRequest) -> Result<GeneratedImage>;
}

/// Direct `generativelanguage.googleapis.com` image-generation client.
#[derive(Clone)]
pub struct GoogleImageClient {
    api_key: String,
    model: String,
}

impl GoogleImageClient {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Result<Self> {
        let api_key = api_key.into();
        if api_key.trim().is_empty() {
            bail!("Google image provider needs a non-empty {GOOGLE_API_KEY_ENV}");
        }
        let model = normalize_model_id(&model.into())?;

        Ok(Self {
            api_key: api_key.trim().to_owned(),
            model,
        })
    }

    pub fn endpoint(&self) -> String { format!("{GOOGLE_API_BASE}/{}:generateContent", self.model) }

    async fn generate_async(&self, request: &ImageRequest) -> Result<GeneratedImage> {
        let body = build_request_body(request);
        let http = reqwest::Client::builder()
            .user_agent("AgentKnightsManga/0.1 (+https://agentknights.btarr.xyz)")
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("build Google image HTTP client")?;
        let response = http
            .post(self.endpoint())
            .header("x-goog-api-key", &self.api_key)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .json(&body)
            .send()
            .await
            .context("Google image request failed")?;

        let status = response.status();
        let text = response.text().await.context("read Google image response body")?;
        if !status.is_success() {
            bail!("Google image request failed ({status}): {}", google_error_message(&text));
        }
        parse_response(&text, &self.model)
    }
}

impl ImageGenerator for GoogleImageClient {
    fn provider(&self) -> &str { "google" }

    fn model(&self) -> &str { &self.model }

    fn generate(&self, request: &ImageRequest) -> Result<GeneratedImage> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("build tokio runtime for Google image request")?;
        runtime.block_on(self.generate_async(request))
    }
}

/// Resolve the Google API key: explicit `--env-file` first, then the
/// environment variable, then the Agent Knights app `.env`, then walking up
/// from the current directory to the enclosing git root looking for `.env`.
pub fn resolve_google_api_key(explicit_env_file: Option<&Path>) -> Result<String> {
    let env_value = std::env::var(GOOGLE_API_KEY_ENV).ok();
    let cwd = std::env::current_dir().context("read current directory")?;
    resolve_google_api_key_from(explicit_env_file, env_value.as_deref(), &app_env_file(), &cwd)
}

fn resolve_google_api_key_from(
    explicit_env_file: Option<&Path>,
    env_value: Option<&str>,
    app_env_file: &Path,
    cwd: &Path,
) -> Result<String> {
    if let Some(path) = explicit_env_file {
        return env_file_key(path)?.with_context(|| format!("{GOOGLE_API_KEY_ENV} not found in {}", path.display()));
    }

    if let Some(value) = env_value {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }

    // The app-local `.env` wins over anything higher in the tree (e.g. a stale
    // repo-root `.env`) even when the CLI is invoked from the repo root.
    if app_env_file.is_file()
        && let Some(key) = env_file_key(app_env_file)?
    {
        return Ok(key);
    }

    if let Some(key) = find_key_in_ancestor_env_files(cwd)? {
        return Ok(key);
    }

    bail!(
        "{GOOGLE_API_KEY_ENV} is not set. Export it, add it to the Agent Knights app .env, a .env in cwd ancestors up to the git root, or pass --env-file."
    )
}

fn app_env_file() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join(APP_ENV_RELATIVE_TO_MANIFEST) }

fn find_key_in_ancestor_env_files(start: &Path) -> Result<Option<String>> {
    for dir in start.ancestors() {
        let candidate = dir.join(".env");
        if candidate.is_file()
            && let Some(key) = env_file_key(&candidate)?
        {
            return Ok(Some(key));
        }
        // Don't wander out of the repo and pick up an unrelated $HOME/.env.
        if dir.join(".git").exists() {
            break;
        }
    }
    Ok(None)
}

fn env_file_key(path: &Path) -> Result<Option<String>> {
    let contents = fs::read_to_string(path).with_context(|| format!("read env file {}", path.display()))?;
    Ok(parse_env_contents(&contents, GOOGLE_API_KEY_ENV))
}

fn parse_env_contents(contents: &str, wanted_key: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let (key, value) = line.split_once('=')?;
        if key.trim() != wanted_key {
            return None;
        }
        parse_env_value(value)
    })
}

fn parse_env_value(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix('"') {
        let end = rest.find('"')?;
        let value = &rest[..end];
        return (!value.trim().is_empty()).then(|| value.trim().to_owned());
    }
    if let Some(rest) = raw.strip_prefix('\'') {
        let end = rest.find('\'')?;
        let value = &rest[..end];
        return (!value.trim().is_empty()).then(|| value.trim().to_owned());
    }
    // Bare values may carry an inline `# comment`; keep the part before it.
    let uncommented = match raw.find('#') {
        Some(index) => raw[..index].trim_end(),
        None => raw,
    };
    (!uncommented.is_empty()).then(|| uncommented.to_owned())
}

fn normalize_model_id(model: &str) -> Result<String> {
    let trimmed = model.trim();
    let trimmed = trimmed.strip_prefix("models/").unwrap_or(trimmed);
    if trimmed.is_empty() {
        bail!("Google image model id must not be empty");
    }
    if !trimmed.chars().all(is_model_id_char) {
        bail!("invalid Google image model id `{trimmed}`");
    }
    Ok(trimmed.to_owned())
}

fn is_model_id_char(ch: char) -> bool { ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' }

fn build_request_body(request: &ImageRequest) -> Value {
    let mut parts = Vec::with_capacity(request.reference_images.len() + 1);
    parts.push(json!({ "text": request.prompt }));
    for reference in &request.reference_images {
        parts.push(json!({
            "inlineData": {
                "mimeType": reference.mime_type,
                "data": STANDARD.encode(&reference.bytes),
            }
        }));
    }

    let mut generation_config = json!({
        "responseModalities": ["TEXT", "IMAGE"],
        "imageConfig": {
            "aspectRatio": request.aspect_ratio,
            "imageSize": DEFAULT_IMAGE_SIZE,
        },
    });
    if let Some(seed) = request.seed {
        // Google's GenerationConfig.seed is int32; our hashes are u64.
        generation_config["seed"] = json!((seed & 0x7fff_ffff) as i64);
    }

    json!({
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": generation_config,
    })
}

fn parse_response(body: &str, model: &str) -> Result<GeneratedImage> {
    let response: GenerateContentResponse =
        serde_json::from_str(body).with_context(|| format!("parse Google image response: {}", excerpt(body)))?;

    for candidate in &response.candidates {
        let Some(content) = &candidate.content else {
            continue;
        };
        for part in &content.parts {
            let Some(inline) = &part.inline_data else {
                continue;
            };
            let Some(data) = inline.data.as_deref().map(str::trim).filter(|data| !data.is_empty()) else {
                continue;
            };
            let bytes = STANDARD.decode(data).context("decode Google image base64 payload")?;
            if bytes.is_empty() {
                continue;
            }
            let mime_type = sniff_image_mime(&bytes)
                .map(str::to_owned)
                .or_else(|| inline.mime_type.clone().filter(|mime| mime.starts_with("image/")))
                .unwrap_or_else(|| "image/png".to_owned());
            return Ok(GeneratedImage {
                mime_type,
                bytes,
                model: model.to_owned(),
            });
        }
    }

    let mut notes = Vec::new();
    if let Some(reason) = response
        .candidates
        .iter()
        .find_map(|candidate| candidate.finish_reason.as_deref())
    {
        notes.push(format!("finishReason={reason}"));
    }
    if let Some(reason) = response
        .prompt_feedback
        .as_ref()
        .and_then(|feedback| feedback.block_reason.as_deref())
    {
        notes.push(format!("blockReason={reason}"));
    }
    let text = response
        .candidates
        .iter()
        .filter_map(|candidate| candidate.content.as_ref())
        .flat_map(|content| content.parts.iter())
        .filter_map(|part| part.text.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !text.is_empty() {
        notes.push(format!("text={}", excerpt(&text)));
    }
    let details = if notes.is_empty() {
        "empty response".to_owned()
    } else {
        notes.join(", ")
    };
    bail!("Google image response contained no image ({details})")
}

fn google_error_message(body: &str) -> String {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let message = parsed
        .as_ref()
        .and_then(|value| value.pointer("/error/message").and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_else(|| body.to_owned());
    let status = parsed
        .as_ref()
        .and_then(|value| value.pointer("/error/status").and_then(Value::as_str))
        .map(|status| format!("{status}: "))
        .unwrap_or_default();
    excerpt(&format!("{status}{message}"))
}

fn excerpt(text: &str) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= ERROR_MESSAGE_CHARS {
        return normalized;
    }
    let truncated = normalized.chars().take(ERROR_MESSAGE_CHARS).collect::<String>();
    format!("{truncated}...")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateContentResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
    #[serde(default)]
    prompt_feedback: Option<PromptFeedback>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PromptFeedback {
    #[serde(default)]
    block_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    #[serde(default)]
    content: Option<Content>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    text: Option<String>,
    #[serde(default, rename = "inlineData", alias = "inline_data")]
    inline_data: Option<InlineData>,
}

#[derive(Deserialize)]
struct InlineData {
    #[serde(default, rename = "mimeType", alias = "mime_type")]
    mime_type: Option<String>,
    #[serde(default)]
    data: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_contents_with_export_quotes_and_comments() {
        let contents = "# comment\r\nexport GOOGLE_GEMINI_API_KEY=\"abc123\"\r\nOTHER=1\n";
        assert_eq!(
            parse_env_contents(contents, "GOOGLE_GEMINI_API_KEY").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            parse_env_contents("GOOGLE_GEMINI_API_KEY='xyz'\n", "GOOGLE_GEMINI_API_KEY").as_deref(),
            Some("xyz")
        );
        assert_eq!(
            parse_env_contents(
                "GOOGLE_GEMINI_API_KEY=key-with-comment  # prod key\n",
                "GOOGLE_GEMINI_API_KEY"
            )
            .as_deref(),
            Some("key-with-comment")
        );
        assert_eq!(
            parse_env_contents("GOOGLE_GEMINI_API_KEY=\"quoted\" # comment\n", "GOOGLE_GEMINI_API_KEY").as_deref(),
            Some("quoted")
        );
        assert_eq!(parse_env_contents("GOOGLE_GEMINI_API_KEY=\n", "GOOGLE_GEMINI_API_KEY"), None);
        assert_eq!(parse_env_contents("OTHER=1\n", "GOOGLE_GEMINI_API_KEY"), None);
    }

    #[test]
    fn explicit_env_file_is_used_when_present() {
        let dir = std::env::temp_dir().join(format!("agent-knights-env-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".env");
        fs::write(&path, "GOOGLE_GEMINI_API_KEY=file-key\n").unwrap();
        assert_eq!(env_file_key(&path).unwrap().as_deref(), Some("file-key"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_resolution_prefers_explicit_then_env_then_app_then_ancestors() {
        let root = std::env::temp_dir().join(format!("agent-knights-key-order-{}", std::process::id()));
        let app = root.join("app");
        let cwd = root.join("repo/src");
        fs::create_dir_all(&app).unwrap();
        fs::create_dir_all(root.join("repo/.git")).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        let app_env = app.join(".env");
        let explicit = root.join("explicit.env");
        fs::write(&app_env, "GOOGLE_GEMINI_API_KEY=app-key\n").unwrap();
        fs::write(&explicit, "GOOGLE_GEMINI_API_KEY=explicit-key\n").unwrap();
        fs::write(cwd.join(".env"), "GOOGLE_GEMINI_API_KEY=cwd-key\n").unwrap();

        assert_eq!(
            resolve_google_api_key_from(Some(&explicit), Some("env-key"), &app_env, &cwd).unwrap(),
            "explicit-key"
        );
        assert_eq!(
            resolve_google_api_key_from(None, Some("env-key"), &app_env, &cwd).unwrap(),
            "env-key"
        );
        assert_eq!(resolve_google_api_key_from(None, None, &app_env, &cwd).unwrap(), "app-key");
        fs::remove_file(&app_env).unwrap();
        assert_eq!(resolve_google_api_key_from(None, None, &app_env, &cwd).unwrap(), "cwd-key");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ancestor_env_search_stops_at_git_root() {
        let root = std::env::temp_dir().join(format!("agent-knights-env-walk-{}", std::process::id()));
        let repo = root.join("repo");
        let nested = repo.join("src/nested");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join(".env"), "GOOGLE_GEMINI_API_KEY=outside\n").unwrap();
        fs::write(repo.join(".env"), "GOOGLE_GEMINI_API_KEY=inside\n").unwrap();

        assert_eq!(find_key_in_ancestor_env_files(&nested).unwrap().as_deref(), Some("inside"));
        fs::remove_file(repo.join(".env")).unwrap();
        assert_eq!(find_key_in_ancestor_env_files(&nested).unwrap(), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn model_ids_normalize_and_reject_junk() {
        assert_eq!(
            normalize_model_id(" models/gemini-3.1-flash-image ").unwrap(),
            "gemini-3.1-flash-image"
        );
        assert!(normalize_model_id("").is_err());
        assert!(normalize_model_id("gemini/../../key").is_err());
        assert!(GoogleImageClient::new("", DEFAULT_GOOGLE_IMAGE_MODEL).is_err());
        let client = GoogleImageClient::new("test-key", "models/gemini-3.1-flash-image").unwrap();
        assert_eq!(
            client.endpoint(),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-image:generateContent"
        );
    }

    #[test]
    fn request_body_includes_text_inline_images_aspect_and_seed() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
        let request = ImageRequest {
            prompt: "draw it".to_owned(),
            aspect_ratio: "3:2".to_owned(),
            reference_images: vec![ImageAttachment {
                mime_type: "image/png".to_owned(),
                bytes: png.to_vec(),
            }],
            seed: Some(42),
        };
        let body = build_request_body(&request);
        assert_eq!(body["contents"][0]["parts"][0]["text"], "draw it");
        assert_eq!(body["contents"][0]["parts"][1]["inlineData"]["mimeType"], "image/png");
        assert_eq!(body["contents"][0]["parts"][1]["inlineData"]["data"], STANDARD.encode(png));
        assert_eq!(body["generationConfig"]["imageConfig"]["aspectRatio"], "3:2");
        assert_eq!(body["generationConfig"]["imageConfig"]["imageSize"], "2K");
        assert_eq!(body["generationConfig"]["seed"], 42);
        assert_eq!(body["generationConfig"]["responseModalities"][1], "IMAGE");

        let wide_seed = build_request_body(&ImageRequest {
            prompt: "p".to_owned(),
            aspect_ratio: "1:1".to_owned(),
            reference_images: Vec::new(),
            seed: Some(u64::MAX),
        });
        assert_eq!(wide_seed["generationConfig"]["seed"], i64::from(i32::MAX));
    }

    #[test]
    fn parses_image_response_and_reports_text_only_errors() {
        let encoded = STANDARD.encode([0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 9, 9]);
        let body = format!(
            r#"{{"candidates":[{{"content":{{"parts":[{{"text":"note"}},{{"inlineData":{{"mimeType":"image/png","data":"{encoded}"}}}}]}},"finishReason":"STOP"}}]}}"#
        );
        let image = parse_response(&body, "gemini-3.1-flash-image").unwrap();
        assert_eq!(image.mime_type, "image/png");
        assert_eq!(image.bytes[..8], [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(image.model, "gemini-3.1-flash-image");

        let no_image = r#"{"candidates":[{"content":{"parts":[{"text":"I cannot do that."}]},"finishReason":"STOP"}]}"#;
        let error = parse_response(no_image, "m").unwrap_err().to_string();
        assert!(error.contains("no image"), "{error}");
        assert!(error.contains("I cannot do that."), "{error}");

        let blocked = r#"{"candidates":[],"promptFeedback":{"blockReason":"SAFETY"}}"#;
        let error = parse_response(blocked, "m").unwrap_err().to_string();
        assert!(error.contains("blockReason=SAFETY"), "{error}");
    }

    #[test]
    fn google_error_message_extracts_api_message() {
        let body = r#"{"error":{"code":429,"message":"Quota exceeded for metric foo","status":"RESOURCE_EXHAUSTED"}}"#;
        let message = google_error_message(body);
        assert!(message.starts_with("RESOURCE_EXHAUSTED: "), "{message}");
        assert!(message.contains("Quota exceeded for metric foo"), "{message}");
    }

    #[test]
    fn sniffs_image_mime_and_extension() {
        assert_eq!(
            sniff_image_mime(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
            Some("image/png")
        );
        assert_eq!(sniff_image_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(sniff_image_mime(b"not an image"), None);
        assert_eq!(agent_knights_artifacts::image_extension_for_mime("image/jpeg"), "jpg");
        assert_eq!(agent_knights_artifacts::image_extension_for_mime("image/webp"), "webp");
    }
}

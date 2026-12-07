//! Hex Air: speech-to-text on a server the person configures, beside the
//! local GGUF models. Two protocols cover every model without code per model:
//!
//! - OpenAI compatible: multipart `POST {base}/audio/transcriptions`.
//! - Vercel AI Gateway: JSON `POST /v4/ai/transcription-model`, the gateway's
//!   own endpoint (it has no `/v1/audio/transcriptions`).
//!
//! The clip is sent whole when dictation stops, as 16-bit 16 kHz mono WAV.
//! The API key lives in the Keychain (`key`), never in `settings.json`.

pub(crate) mod key;

use std::borrow::Cow;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use color_eyre::eyre::{Result, eyre};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::definitions::{AUTO_LANGUAGE, ModelDefinition, ModelRef, ModelRuntime};
use super::models::TranscriptionModelId;
use crate::desktop::i18n::en_zh;

/// Only the macOS engine runs remote models; Hex Air ships for macOS.
pub(crate) const AVAILABLE: bool = cfg!(target_os = "macos");

/// Every failure starts with this, so the HUD always explains it
/// (`rune_ui::live_text`) instead of only playing the error tone.
const FAILURE: &str = "Remote transcription: ";

const GATEWAY_URL: &str = "https://ai-gateway.vercel.sh/v1";
const OPENAI_URL: &str = "https://api.openai.com/v1";

/// 5 minutes at 16 kHz: a 9.6 MB WAV, under OpenAI's 25 MB upload limit.
const MAX_CHUNK_SAMPLES: usize = 5 * 60 * 16_000;
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
/// Keeps one TLS connection warm between dictations.
const MAX_IDLE: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Protocol {
    #[serde(rename = "openai")]
    OpenAi,
    #[default]
    #[serde(rename = "vercel_ai_gateway")]
    VercelGateway,
}

impl Protocol {
    pub const fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => OPENAI_URL,
            Self::VercelGateway => GATEWAY_URL,
        }
    }
}

/// `remote_transcription` in settings.json. The language is the dictation
/// language every model shares (`transcription.language`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct RemoteSettings {
    pub protocol: Protocol,
    pub base_url: String,
    pub model: String,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        Self {
            protocol: Protocol::default(),
            base_url: Protocol::default().default_base_url().into(),
            model: "microsoft/mai-transcribe-2.5".into(),
        }
    }
}

impl RemoteSettings {
    /// The URL audio goes to, or what is wrong with the base URL.
    fn endpoint(&self) -> Result<String> {
        let base = self.base_url.trim().trim_end_matches('/');
        let valid = url::Url::parse(base).is_ok_and(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        });
        if !valid {
            let why = en_zh(
                "the base URL must start with https:// or http://",
                "Base URL 必须是 http(s) 地址",
            );
            return Err(eyre!("{FAILURE}{why}"));
        }
        Ok(match self.protocol {
            Protocol::OpenAi if base.ends_with("/audio/transcriptions") => base.into(),
            Protocol::OpenAi => format!("{base}/audio/transcriptions"),
            Protocol::VercelGateway => {
                format!("{}/v4/ai/transcription-model", gateway_root(base))
            }
        })
    }

    /// Whose key this is: a key saved for one server never goes to another.
    pub(crate) fn key_account(&self) -> Option<String> {
        let url = url::Url::parse(self.base_url.trim()).ok()?;
        let host = url.host_str()?;
        Some(match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        })
    }

    /// What still needs filling in before this can transcribe. A compatible
    /// server on your own network may take no key; the gateway always does.
    pub(crate) fn check(&self, has_key: bool) -> Result<()> {
        self.endpoint()?;
        if self.model.trim().is_empty() {
            let why = en_zh("enter a model ID", "请填写模型 ID");
            return Err(eyre!("{FAILURE}{why}"));
        }
        if self.protocol == Protocol::VercelGateway && !has_key {
            let why = en_zh("enter an API key", "请填写 API 密钥");
            return Err(eyre!("{FAILURE}{why}"));
        }
        Ok(())
    }
}

/// `base` without the version path the gateway's documented base URLs end in
/// (`/v1`, `/v3/ai`, `/v4/ai`).
fn gateway_root(base: &str) -> &str {
    let base = base.strip_suffix("/transcription-model").unwrap_or(base);
    let base = base.strip_suffix("/ai").unwrap_or(base);
    match base.rsplit_once("/v") {
        Some((root, version))
            if !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            root
        }
        _ => base,
    }
}

static CURRENT: OnceLock<RwLock<RemoteSettings>> = OnceLock::new();

/// Publishes the saved settings (`AppSettings::apply_runtime_values`).
pub(crate) fn apply(settings: &RemoteSettings) {
    *CURRENT
        .get_or_init(Default::default)
        .write()
        .unwrap_or_else(|error| error.into_inner()) = settings.clone();
}

/// `remote_transcription` in `settings.json`, read without loading the rest.
fn saved() -> RemoteSettings {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        remote_transcription: RemoteSettings,
    }
    crate::app_settings::path()
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|data| serde_json::from_slice::<File>(&data).ok())
        .map(|file| file.remote_transcription)
        .unwrap_or_default()
}

/// What the app published. `hex transcribe` and its embedded service publish
/// nothing, so they read the saved settings on first use.
fn current() -> RemoteSettings {
    CURRENT
        .get_or_init(|| {
            RwLock::new(if cfg!(test) {
                RemoteSettings::default()
            } else {
                saved()
            })
        })
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// Whether the saved settings can transcribe: a remote model's "installed".
pub(crate) fn is_configured() -> bool {
    let settings = current();
    settings.check(key::load(&settings).is_some()).is_ok()
}

/// The one remote model, named after the configured model ID.
pub(crate) fn definition() -> ModelRef {
    let model = current().model.trim().to_owned();
    ModelRef::Custom(Arc::new(ModelDefinition {
        id: TranscriptionModelId::Remote,
        name: if model.is_empty() {
            Cow::Borrowed("Remote model")
        } else {
            Cow::Owned(model)
        },
        realtime: "",
        word_error_rate: None,
        streams: false,
        runtime: ModelRuntime::Remote,
        languages: Cow::Borrowed(&["*"]),
        accepts_language_hint: true,
        supports_language_detection: true,
    }))
}

/// Whether a dictation failed here, which nothing else on screen explains.
pub(crate) fn is_failure(message: &str) -> bool {
    message.contains(FAILURE)
}

/// A failure in this module's own words, for a place that already says it
/// is about the remote model.
pub(crate) fn reason(message: &str) -> &str {
    message.strip_prefix(FAILURE).unwrap_or(message)
}

/// One configured server, with its kept-alive connection.
pub struct RemoteTranscriber {
    settings: RemoteSettings,
    key: Option<Zeroizing<String>>,
    endpoint: String,
    language: String,
    agent: ureq::Agent,
}

impl RemoteTranscriber {
    /// The saved settings, for dictation in `language`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn load(language: &str) -> Result<Self> {
        let settings = current();
        let key = key::load(&settings);
        Self::new(settings, key, language)
    }

    pub(crate) fn new(
        settings: RemoteSettings,
        key: Option<Zeroizing<String>>,
        language: &str,
    ) -> Result<Self> {
        settings.check(key.is_some())?;
        let endpoint = settings.endpoint()?;
        Ok(Self {
            agent: agent(&endpoint),
            settings,
            key,
            endpoint,
            language: language.to_owned(),
        })
    }

    /// Whether this still serves the saved settings, key, and `language`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn is_current(&self, language: &str) -> bool {
        let settings = current();
        self.language == language
            && self.settings == settings
            && self.key.as_deref() == key::load(&settings).as_deref()
    }

    /// Transcribes 16 kHz mono audio, a long clip in pieces cut where it is
    /// quiet.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn transcribe(&mut self, samples: &[f32]) -> Result<String> {
        use super::{cjk_spacing, gguf_session};
        let mut pieces = Vec::new();
        for range in gguf_session::chunk_ranges(samples, MAX_CHUNK_SAMPLES) {
            if gguf_session::job_cancel().is_some_and(|cancel| cancel.is_cancelled()) {
                return Err(eyre!("transcription was cancelled"));
            }
            let text = self.transcribe_piece(&samples[range])?;
            if !text.trim().is_empty() {
                pieces.push(text.trim().to_owned());
            }
        }
        Ok(cjk_spacing::tidy(&cjk_spacing::join_pieces(
            pieces.iter().map(String::as_str),
        )))
    }

    /// Sends a second of silence to prove the address, key, and model work.
    pub(crate) fn test(&mut self) -> Result<()> {
        self.transcribe_piece(&[0.0; 16_000]).map(drop)
    }

    fn transcribe_piece(&mut self, samples: &[f32]) -> Result<String> {
        let wav = wav(samples)?;
        let timeout = Duration::from_secs(30 + samples.len() as u64 / 16_000);
        let mut hint = (self.language != AUTO_LANGUAGE).then(|| self.language.clone());
        let mut retried = false;
        loop {
            let error = match self.send(&wav, hint.as_deref(), timeout) {
                Ok(text) => return Ok(text),
                Err(error) => error,
            };
            match error {
                // A model that refuses the language still detects it.
                SendError::Status { code: 400, .. } if hint.is_some() => hint = None,
                error if error.transient() && !retried => {
                    retried = true;
                    tracing::warn!(error = %error.message(&self.endpoint), "retrying remote transcription");
                    // A fresh connection, through whatever proxy applies now.
                    self.agent = agent(&self.endpoint);
                    std::thread::sleep(Duration::from_millis(300));
                }
                error => return Err(eyre!("{FAILURE}{}", error.message(&self.endpoint))),
            }
        }
    }

    fn send(
        &self,
        wav: &[u8],
        language: Option<&str>,
        timeout: Duration,
    ) -> std::result::Result<String, SendError> {
        let model = self.settings.model.trim();
        let (content_type, body) = match self.settings.protocol {
            Protocol::OpenAi => (
                format!("multipart/form-data; boundary={BOUNDARY}"),
                multipart(wav, model, language),
            ),
            Protocol::VercelGateway => (
                "application/json".to_owned(),
                gateway_body(wav, model, language),
            ),
        };
        let mut request = self
            .agent
            .post(&self.endpoint)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .header("Content-Type", &content_type)
            .header("User-Agent", "hex-air");
        if let Some(key) = &self.key {
            request = request.header("Authorization", &format!("Bearer {}", key.as_str()));
        }
        if self.settings.protocol == Protocol::VercelGateway {
            request = request
                .header("ai-gateway-protocol-version", "0.0.1")
                .header("ai-transcription-model-specification-version", "4")
                .header("ai-model-id", model);
        }
        let mut response = request.send(&body[..]).map_err(SendError::Transport)?;
        let code = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_vec()
            .map_err(SendError::Transport)?;
        if !(200..300).contains(&code) {
            return Err(SendError::Status {
                code,
                detail: error_detail(&body),
            });
        }
        serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|reply| Some(reply.get("text")?.as_str()?.to_owned()))
            .ok_or(SendError::Unreadable)
    }
}

/// Redirects are refused, so audio and the key only go to the configured
/// address.
fn agent(url: &str) -> ureq::Agent {
    crate::net::agent(url, |config| {
        config
            .http_status_as_error(false)
            .max_redirects(0)
            .max_idle_age(MAX_IDLE)
    })
}

enum SendError {
    Transport(ureq::Error),
    Status { code: u16, detail: Option<String> },
    Unreadable,
}

impl SendError {
    fn transient(&self) -> bool {
        match self {
            Self::Transport(_) => true,
            Self::Status { code, .. } => matches!(code, 408 | 429 | 500..=599),
            Self::Unreadable => false,
        }
    }

    fn message(&self, endpoint: &str) -> String {
        match self {
            Self::Transport(error) => crate::net::unreachable(endpoint, error),
            Self::Status {
                code,
                detail: Some(detail),
            } => format!("HTTP {code}: {detail}"),
            Self::Status { code, detail: None } => {
                format!("{} answered HTTP {code}", crate::net::host(endpoint))
            }
            Self::Unreadable => format!(
                "{} sent no transcript (check the protocol and base URL)",
                crate::net::host(endpoint)
            ),
        }
    }
}

/// The server's own reason in one short line: `{"error":{"message"}}`,
/// `{"error":"…"}`, or `{"message"}`.
fn error_detail(body: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(body).ok()?;
    let message = reply
        .pointer("/error/message")
        .or_else(|| reply.get("error"))
        .or_else(|| reply.get("message"))?
        .as_str()?;
    let line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| line.chars().take(200).collect())
}

fn wav(samples: &[f32]) -> Result<Vec<u8>> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut bytes = std::io::Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    let mut writer = hound::WavWriter::new(&mut bytes, spec)?;
    for sample in samples {
        writer.write_sample((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)?;
    }
    writer.finalize()?;
    Ok(bytes.into_inner())
}

const BOUNDARY: &str = "hex-air-7c1f0d5e9b3a4862af10d4c8e6b25973";

fn multipart(wav: &[u8], model: &str, language: Option<&str>) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav.len() + 1024);
    let fields = [
        Some(("model", model)),
        Some(("response_format", "json")),
        language.map(|language| ("language", language)),
    ];
    for (name, value) in fields.into_iter().flatten() {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

fn gateway_body(wav: &[u8], model: &str, language: Option<&str>) -> Vec<u8> {
    let mut body = json!({
        "audio": crate::desktop::opencode_service::base64(wav),
        "mediaType": "audio/wav",
    });
    if let Some(options) = language.and_then(|language| gateway_language(model, language)) {
        body["providerOptions"] = options;
    }
    body.to_string().into_bytes()
}

/// The gateway has no common language field: each provider names its own. A
/// provider not listed here detects the language.
fn gateway_language(model: &str, language: &str) -> Option<Value> {
    Some(match model.split_once('/')?.0 {
        "microsoft" => json!({"azure": {"locales": [language]}}),
        "openai" if model == "openai/gpt-transcribe" => {
            json!({"openai": {"languages": [language]}})
        }
        "openai" => json!({"openai": {"language": language}}),
        "google" => json!({"google": {"languageCodes": [language]}}),
        "elevenlabs" => json!({"elevenlabs": {"languageCode": language}}),
        "mistral" => json!({"mistral": {"language": language}}),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;

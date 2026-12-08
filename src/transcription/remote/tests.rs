//! Both protocols against a local server that records what it was sent.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::JoinHandle;

use super::*;

struct Received {
    head: String,
    body: Vec<u8>,
}

impl Received {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn has_header(&self, line: &str) -> bool {
        self.head
            .lines()
            .any(|header| header.eq_ignore_ascii_case(line))
    }
}

fn receive(stream: &mut TcpStream) -> Received {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
            let length: usize = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().unwrap())
                })
                .expect("a content length");
            if bytes.len() >= end + 4 + length {
                return Received {
                    head,
                    body: bytes[end + 4..].to_vec(),
                };
            }
        }
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "the request ended early");
        bytes.extend_from_slice(&buffer[..read]);
    }
}

/// Answers one connection per reply; its base URL, and every request.
fn serve(replies: Vec<(u16, &'static str)>) -> (String, JoinHandle<Vec<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        replies
            .into_iter()
            .map(|(status, reply)| {
                let (mut stream, _) = listener.accept().unwrap();
                let received = receive(&mut stream);
                write!(
                    stream,
                    "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
                received
            })
            .collect()
    });
    (url, server)
}

fn transcriber(protocol: Protocol, base_url: &str, language: &str) -> RemoteTranscriber {
    RemoteTranscriber::new(
        RemoteSettings {
            protocol,
            base_url: base_url.into(),
            model: match protocol {
                Protocol::OpenAi => "whisper-1",
                Protocol::VercelGateway => "microsoft/mai-transcribe-2.5",
            }
            .into(),
        },
        Some(Zeroizing::new("test-key".into())),
        language,
    )
    .unwrap()
}

#[test]
fn the_gateway_gets_base64_wav_at_its_own_endpoint() {
    let (url, server) = serve(vec![(
        200,
        r#"{"text":"帮我 review 这个 PR","segments":[],"language":"zh"}"#,
    )]);
    let text = transcriber(Protocol::VercelGateway, &url, "auto")
        .transcribe(&[0.25; 1_600])
        .unwrap();
    assert_eq!(text, "帮我 review 这个 PR");
    let request = server.join().unwrap().remove(0);
    assert!(
        request
            .head
            .starts_with("POST /v4/ai/transcription-model HTTP/1.1"),
        "{}",
        request.head
    );
    assert!(request.has_header("authorization: Bearer test-key"));
    assert!(request.has_header("ai-model-id: microsoft/mai-transcribe-2.5"));
    assert!(request.has_header("ai-gateway-protocol-version: 0.0.1"));
    assert!(request.has_header("ai-transcription-model-specification-version: 4"));
    let body = request.json();
    assert_eq!(body["mediaType"], "audio/wav");
    // "RIFF" in base64.
    assert!(body["audio"].as_str().unwrap().starts_with("UklGR"));
    assert!(body.get("providerOptions").is_none(), "auto sends no hint");
}

#[test]
fn an_openai_compatible_server_gets_a_multipart_wav() {
    let (url, server) = serve(vec![(200, r#"{"text":" hello "}"#)]);
    let text = transcriber(Protocol::OpenAi, &url, "en")
        .transcribe(&[0.25; 1_600])
        .unwrap();
    assert_eq!(text, "hello");
    let request = server.join().unwrap().remove(0);
    assert!(
        request
            .head
            .starts_with("POST /v1/audio/transcriptions HTTP/1.1"),
        "{}",
        request.head
    );
    assert!(request.has_header("authorization: Bearer test-key"));
    let body = request.body_text();
    assert!(body.contains("name=\"model\"\r\n\r\nwhisper-1\r\n"));
    assert!(body.contains("name=\"language\"\r\n\r\nen\r\n"));
    assert!(body.contains("filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF"));
    assert!(body.ends_with(&format!("\r\n--{BOUNDARY}--\r\n")));
}

#[test]
fn a_transient_failure_is_retried_once() {
    let (url, server) = serve(vec![(503, "{}"), (200, r#"{"text":"ok"}"#)]);
    let mut model = transcriber(Protocol::OpenAi, &url, "auto");
    assert_eq!(model.transcribe(&[0.25; 1_600]).unwrap(), "ok");
    assert_eq!(server.join().unwrap().len(), 2);
}

#[test]
fn a_refused_language_is_sent_again_without_the_hint() {
    let (url, server) = serve(vec![
        (400, r#"{"error":{"message":"unsupported option"}}"#),
        (200, r#"{"text":"ok"}"#),
    ]);
    let mut model = transcriber(Protocol::VercelGateway, &url, "zh");
    assert_eq!(model.transcribe(&[0.25; 1_600]).unwrap(), "ok");
    let requests = server.join().unwrap();
    assert_eq!(
        requests[0].json()["providerOptions"],
        json!({"azure": {"locales": ["zh"]}})
    );
    assert!(requests[1].json().get("providerOptions").is_none());
}

#[test]
fn a_refused_key_says_why_and_is_not_retried() {
    let (url, server) = serve(vec![(
        401,
        r#"{"error":{"message":"Invalid\nAPI key","type":"authentication_error"}}"#,
    )]);
    let error = transcriber(Protocol::VercelGateway, &url, "auto")
        .test()
        .unwrap_err()
        .to_string();
    assert_eq!(error, "Remote transcription: HTTP 401: Invalid API key");
    assert!(is_failure(&error));
    assert!(!error.contains("test-key"));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn a_redirect_is_refused_rather_than_followed() {
    let (url, server) = serve(vec![(307, "{}")]);
    let error = transcriber(Protocol::OpenAi, &url, "auto")
        .test()
        .unwrap_err();
    assert!(error.to_string().contains("HTTP 307"), "{error}");
    server.join().unwrap();
}

#[test]
fn base_urls_map_to_each_protocols_endpoint() {
    let endpoint = |protocol, base_url: &str| {
        RemoteSettings {
            protocol,
            base_url: base_url.into(),
            model: "m".into(),
        }
        .endpoint()
    };
    for base in [
        "https://ai-gateway.vercel.sh",
        "https://ai-gateway.vercel.sh/v1",
        " https://ai-gateway.vercel.sh/v1/ ",
        "https://ai-gateway.vercel.sh/v3/ai",
        "https://ai-gateway.vercel.sh/v4/ai/transcription-model",
    ] {
        assert_eq!(
            endpoint(Protocol::VercelGateway, base).unwrap(),
            "https://ai-gateway.vercel.sh/v4/ai/transcription-model",
            "{base}"
        );
    }
    for base in [
        "https://api.groq.com/openai/v1",
        "https://api.groq.com/openai/v1/audio/transcriptions",
    ] {
        assert_eq!(
            endpoint(Protocol::OpenAi, base).unwrap(),
            "https://api.groq.com/openai/v1/audio/transcriptions"
        );
    }
    for base in [
        "",
        "api.openai.com/v1",
        "file:///tmp",
        "https://user:secret@example.com",
        "https://example.com/v1?key=secret",
    ] {
        assert!(endpoint(Protocol::OpenAi, base).is_err(), "{base}");
    }
}

#[test]
fn only_the_gateway_requires_a_key() {
    let mut settings = RemoteSettings::default();
    assert!(settings.check(false).is_err());
    assert!(settings.check(true).is_ok());
    settings.protocol = Protocol::OpenAi;
    settings.base_url = "http://127.0.0.1:8000/v1".into();
    assert!(settings.check(false).is_ok());
    settings.model = " ".into();
    assert!(settings.check(true).is_err());
}

#[test]
fn a_key_belongs_to_one_server() {
    let account = |base_url: &str| {
        RemoteSettings {
            base_url: base_url.into(),
            ..Default::default()
        }
        .key_account()
    };
    assert_eq!(
        account("https://api.openai.com/v1").as_deref(),
        Some("api.openai.com")
    );
    assert_ne!(
        account("http://localhost:8000/v1"),
        account("http://localhost:9000/v1")
    );
}

#[test]
fn the_remote_model_supports_auto_and_every_language() {
    let model = crate::transcription::models::definition(TranscriptionModelId::Remote);
    assert!(model.supports_language("auto"));
    assert!(model.supports_language("zh"));
    assert_eq!(model.download_bytes(), None);
    assert_eq!("remote".parse::<TranscriptionModelId>().unwrap(), model.id);
}

#[test]
fn cloud_profile_switch_routes_two_clips_without_retargeting_an_existing_session() {
    use crate::app_settings::{AppSettings, CloudProfileId};
    let (a, server_a) = serve(vec![(200, r#"{"text":"first"}"#)]);
    let (b, server_b) = serve(vec![(200, r#"{"text":"second"}"#)]);
    let config = |url, model: &str| RemoteSettings {
        protocol: Protocol::OpenAi,
        base_url: url,
        model: model.to_owned(),
    };
    let mut settings = AppSettings::default();
    settings.save_cloud_profile(CloudProfileId::Legacy, config(a, "model-a"), "zh");
    let other = settings.new_cloud_profile_id().unwrap();
    settings.save_cloud_profile(other, config(b, "model-b"), "de");
    settings
        .select_cloud_profile(CloudProfileId::Legacy)
        .unwrap();
    let session = |settings: &AppSettings| {
        RemoteTranscriber::new(
            settings.remote_transcription.clone(),
            None,
            &settings.transcription.language,
        )
        .unwrap()
    };
    let mut first = session(&settings);
    settings.select_cloud_profile(other).unwrap();
    let restarted: AppSettings =
        serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
    assert_eq!(
        session(&restarted).transcribe(&[0.0; 320]).unwrap(),
        "second"
    );
    assert_eq!(first.transcribe(&[0.0; 320]).unwrap(), "first");
    for (server, model, lang) in [(server_a, "model-a", "zh"), (server_b, "model-b", "de")] {
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let body = requests[0].body_text();
        assert!(body.contains(&format!("\r\n\r\n{model}\r\n")));
        assert!(body.contains(&format!("\r\n\r\n{lang}\r\n")));
    }
}

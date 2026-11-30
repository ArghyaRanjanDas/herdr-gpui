use super::*;
use crate::voice::Provider;
use secrecy::SecretString;

fn audio() -> Wav {
    Wav::new(16000, vec![0, 16383, -16383, i16::MAX, -i16::MAX])
}

fn account(provider: TranscriptionProvider, key: &str) -> TranscriptionAccount {
    TranscriptionAccount {
        provider,
        model: provider.default_model().into(),
        key: SecretString::from(key).into(),
        address: None,
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.as_str())
}

fn body(request: &Request) -> String {
    String::from_utf8_lossy(&request.body).into_owned()
}

#[test]
fn the_wav_header_describes_its_samples() {
    let audio = audio();
    let data = audio.to_bytes();
    assert_eq!(data.len(), 44 + 10);
    assert_eq!(&data[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(data[4..8].try_into().unwrap()), 36 + 10);
    assert_eq!(&data[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([data[20], data[21]]), 1);
    assert_eq!(u16::from_le_bytes([data[22], data[23]]), 1);
    assert_eq!(u32::from_le_bytes(data[24..28].try_into().unwrap()), 16000);
    assert_eq!(u32::from_le_bytes(data[28..32].try_into().unwrap()), 32000);
    assert_eq!(u16::from_le_bytes([data[34], data[35]]), 16);
    assert_eq!(&data[36..40], b"data");
    assert_eq!(u32::from_le_bytes(data[40..44].try_into().unwrap()), 10);
    assert_eq!(i16::from_le_bytes([data[50], data[51]]), i16::MAX);
    assert!((audio.seconds() - 5. / 16000.).abs() < 1e-9);
}

#[test]
fn openai_style_providers_post_a_form_with_the_model() {
    for (provider, url) in [
        (
            TranscriptionProvider::OpenAI,
            "https://api.openai.com/v1/audio/transcriptions",
        ),
        (
            TranscriptionProvider::Groq,
            "https://api.groq.com/openai/v1/audio/transcriptions",
        ),
        (
            TranscriptionProvider::Mistral,
            "https://api.mistral.ai/v1/audio/transcriptions",
        ),
    ] {
        let request = request(&account(provider, "sk-1"), &audio(), Some("fr"), "b").unwrap();
        assert_eq!(request.url, url);
        assert_eq!(header(&request, "Authorization"), Some("Bearer sk-1"));
        assert_eq!(
            header(&request, "Content-Type"),
            Some("multipart/form-data; boundary=b")
        );
        let body = body(&request);
        let model = provider.default_model();
        assert!(body.contains(&format!("name=\"model\"\r\n\r\n{model}\r\n")));
        assert!(body.contains("name=\"language\"\r\n\r\nfr\r\n"));
        assert!(body.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(body.contains("name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav"));
        assert!(body.ends_with("\r\n--b--\r\n"));
    }
}

#[test]
fn each_provider_authenticates_its_own_way() {
    let eleven = request(
        &account(TranscriptionProvider::ElevenLabs, "k"),
        &audio(),
        Some("en"),
        "b",
    )
    .unwrap();
    assert_eq!(eleven.url, "https://api.elevenlabs.io/v1/speech-to-text");
    assert_eq!(header(&eleven, "xi-api-key"), Some("k"));
    assert!(body(&eleven).contains("name=\"model_id\"\r\n\r\nscribe_v2\r\n"));
    assert!(body(&eleven).contains("name=\"language_code\"\r\n\r\nen\r\n"));

    let deepgram = request(
        &account(TranscriptionProvider::Deepgram, "k"),
        &audio(),
        Some("en"),
        "b",
    )
    .unwrap();
    assert_eq!(
        deepgram.url,
        "https://api.deepgram.com/v1/listen?model=nova-3&smart_format=true&language=en"
    );
    assert_eq!(header(&deepgram, "Authorization"), Some("Token k"));
    assert_eq!(header(&deepgram, "Content-Type"), Some("audio/wav"));
    assert_eq!(deepgram.body, audio().to_bytes());

    let google = request(
        &account(TranscriptionProvider::Google, "k"),
        &audio(),
        None,
        "b",
    )
    .unwrap();
    assert_eq!(
        google.url,
        "https://speech.googleapis.com/v1/speech:recognize"
    );
    assert!(!google.url.contains('?'));
    assert_eq!(header(&google, "X-Goog-Api-Key"), Some("k"));
    let json: Value = serde_json::from_slice(&google.body).unwrap();
    assert_eq!(json["config"]["sampleRateHertz"], 16000);
    assert_eq!(json["config"]["encoding"], "LINEAR16");
    assert_eq!(json["config"]["languageCode"], "en-US");
    assert_eq!(json["config"]["model"], "latest_long");
    assert_eq!(json["config"]["enableAutomaticPunctuation"], true);
    assert_eq!(json["audio"]["content"], STANDARD.encode(audio().pcm()));
}

#[test]
fn a_compatible_service_needs_an_https_address() {
    let mut compatible = account(TranscriptionProvider::Compatible, "k");
    compatible.address = Some("http://box.local/v1".into());
    assert!(matches!(
        request(&compatible, &audio(), None, "b"),
        Err(Error::TranscriptionInvalid)
    ));
    for address in ["https://box.example/v1", "https://box.example/v1/"] {
        compatible.address = Some(address.into());
        let request = request(&compatible, &audio(), None, "b").unwrap();
        assert_eq!(request.url, "https://box.example/v1/audio/transcriptions");
        assert!(!body(&request).contains("name=\"language\""));
    }
}

#[test]
fn invalid_models_and_keys_are_refused() {
    let mut openai = account(TranscriptionProvider::OpenAI, "k");
    openai.model = "a&b".into();
    assert!(matches!(
        request(&openai, &audio(), None, "b"),
        Err(Error::TranscriptionInvalid)
    ));
    assert!(matches!(
        request(
            &account(TranscriptionProvider::OpenAI, ""),
            &audio(),
            None,
            "b"
        ),
        Err(Error::TranscriptionInvalid)
    ));
}

#[test]
fn answers_are_read_per_provider() {
    let openai = TranscriptionProvider::OpenAI;
    assert_eq!(
        text(openai, br#"{"text":" Did CI pass? "}"#).unwrap(),
        "Did CI pass?"
    );
    assert_eq!(
        text(
            TranscriptionProvider::Deepgram,
            br#"{"results":{"channels":[{"alternatives":[{"transcript":"hello"}]}]}}"#
        )
        .unwrap(),
        "hello"
    );
    let google = TranscriptionProvider::Google;
    assert_eq!(
        text(
            google,
            br#"{"results":[{"alternatives":[{"transcript":"one"}]},{"alternatives":[{"transcript":"two"}]}]}"#
        )
        .unwrap(),
        "one two"
    );
    assert_eq!(text(google, b"{}").unwrap(), "");
    assert!(matches!(
        text(openai, b"{}"),
        Err(Error::TranscriptionUnreadable)
    ));
    assert!(matches!(text(openai, b"nope"), Err(Error::Json(_))));
}

#[test]
fn the_speaking_voice_lends_its_key_when_its_provider_transcribes() {
    let speaking = |provider| Account {
        provider,
        voice: provider.default_voice().into(),
        key: SecretString::from("sk-1").into(),
    };
    assert_eq!(
        derived(&speaking(Provider::OpenAI)),
        Some(account(TranscriptionProvider::OpenAI, "sk-1"))
    );
    assert_eq!(
        derived(&speaking(Provider::Deepgram)).map(|account| account.model),
        Some("nova-3".into())
    );
    assert_eq!(derived(&speaking(Provider::OpenRouter)), None);
}

#[test]
fn only_a_key_starting_with_sk_is_taken_for_an_elevenlabs_key() {
    assert!(!crate::voice::looks_like_elevenlabs_id("sk_0123abcd"));
    assert!(!crate::voice::looks_like_elevenlabs_id("  "));
    assert!(crate::voice::looks_like_elevenlabs_id(
        "5f2c0e1a9b7d4c3e8f6a1b2c3d4e5f60"
    ));
}

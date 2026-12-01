use crate::control::voice::*;
use secrecy::SecretString;

fn account(provider: TranscriptionProvider, model: &str, key: &str) -> TranscriptionAccount {
    TranscriptionAccount {
        provider,
        model: model.into(),
        key: SecretString::from(key).into(),
        address: None,
    }
}

#[test]
fn transcription_providers_keep_the_phone_names() {
    let names: Vec<_> = TranscriptionProvider::ALL
        .iter()
        .map(|provider| serde_json::to_value(provider).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "openai",
            "groq",
            "deepgram",
            "elevenlabs",
            "mistral",
            "google",
            "compatible"
        ]
    );
    assert_eq!(TranscriptionProvider::Google.default_model(), "latest_long");
    assert!(TranscriptionProvider::Compatible.needs_address());
    assert!(!TranscriptionProvider::OpenAI.needs_address());
}

#[test]
fn transcription_accounts_check_model_key_and_address() {
    let openai = TranscriptionProvider::OpenAI;
    assert!(account(openai, "gpt-4o-mini-transcribe", "sk-1").valid());
    assert!(!account(openai, "a&b", "sk-1").valid());
    assert!(!account(openai, "a?b", "sk-1").valid());
    assert!(!account(openai, "a b", "sk-1").valid());
    assert!(!account(openai, "", "sk-1").valid());
    assert!(!account(openai, &"m".repeat(129), "sk-1").valid());
    assert!(!account(openai, "whisper-1", "").valid());
    assert!(!account(openai, "whisper-1", "sk 1").valid());

    let mut compatible = account(TranscriptionProvider::Compatible, "whisper-1", "k");
    assert!(!compatible.valid());
    compatible.address = Some("http://box.local/v1".into());
    assert!(!compatible.valid());
    compatible.address = Some(" https://box.example/v1 ".into());
    assert!(compatible.valid());
}

#[test]
fn the_speaking_voice_shares_its_key_when_its_provider_transcribes() {
    assert_eq!(
        TranscriptionProvider::speaking(Provider::OpenAI),
        Some(TranscriptionProvider::OpenAI)
    );
    assert_eq!(
        TranscriptionProvider::speaking(Provider::ElevenLabs),
        Some(TranscriptionProvider::ElevenLabs)
    );
    assert_eq!(
        TranscriptionProvider::speaking(Provider::Deepgram),
        Some(TranscriptionProvider::Deepgram)
    );
    assert_eq!(TranscriptionProvider::speaking(Provider::OpenRouter), None);
    assert_eq!(TranscriptionProvider::speaking(Provider::Gemini), None);
}

#[test]
fn gemini_keeps_the_phone_name_and_a_prebuilt_voice() {
    assert_eq!(serde_json::to_value(Provider::Gemini).unwrap(), "gemini");
    let account = Account {
        provider: Provider::Gemini,
        voice: Provider::Gemini.default_voice().into(),
        key: SecretString::from("AIza-key").into(),
    };
    assert!(account.valid());
}

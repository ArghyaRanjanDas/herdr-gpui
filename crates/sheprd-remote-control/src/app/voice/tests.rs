use super::*;
use crate::control::voice::TranscriptionProvider;

fn account(provider: TranscriptionProvider) -> TranscriptionAccount {
    TranscriptionAccount {
        provider,
        model: provider.default_model().into(),
        key: SecretString::from("sk-1").into(),
        address: None,
    }
}

#[test]
fn a_transcription_account_is_saved_and_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let store = Transcriptions::isolated(dir.path().join("state"));
    assert_eq!(store.load().unwrap(), None);
    let saved = account(TranscriptionProvider::Groq);
    store.save(Some(&saved)).unwrap();
    assert_eq!(store.load().unwrap(), Some(saved));
    store.save(None).unwrap();
    assert_eq!(store.load().unwrap(), None);
}

#[test]
fn an_invalid_transcription_account_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Transcriptions::isolated(dir.path().into());
    let mut compatible = account(TranscriptionProvider::Compatible);
    compatible.address = Some("http://box.local/v1".into());
    assert!(store.save(Some(&compatible)).is_err());
    assert_eq!(store.load().unwrap(), None);
}

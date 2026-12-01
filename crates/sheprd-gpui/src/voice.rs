//! Blocking speech requests and audio playback, run by a background worker.
mod chunks;
pub(crate) mod gemini;
pub(crate) mod listen;
#[cfg(test)]
mod live_tests;
pub(crate) mod reply;
mod stream;
pub(crate) mod transcribe;
mod wav;
pub(crate) use stream::{Kind, Session};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
pub(crate) use sheprd_remote_control::control::voice::{Account, Provider};
use std::{io::Read, time::Duration};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("Set up a speaking voice in Settings → Voice.")]
    Disconnected,
    #[error("Playback stopped.")]
    Stopped,
    #[error("Check the API key and voice ID. Speech requests support up to 8,000 UTF-8 bytes.")]
    Invalid,
    #[error("Could not complete the voice request: {0}")]
    Http(#[from] ureq::Error),
    #[error("The provider returned an invalid response.")]
    Json(#[from] serde_json::Error),
    #[error("Speech download interrupted: {0}")]
    Stream(#[source] std::io::Error),
    #[error("Could not decode the speech audio.")]
    Audio(#[from] rodio::decoder::DecoderError),
    #[error("The voice provider returned no audio Sheprd can play.")]
    NoAudio,
    #[error("Could not open the audio output.")]
    Device(#[from] rodio::DeviceSinkError),
    #[error("Could not start secure sign-in.")]
    Random(#[from] getrandom::Error),
    #[error("Check the transcription provider's API key, model, and address.")]
    TranscriptionInvalid,
    #[error("The transcription provider sent an answer Sheprd cannot read.")]
    TranscriptionUnreadable,
    #[error("The transcription provider returned HTTP {0}. Check the account's key and credits.")]
    TranscriptionStatus(u16),
    #[error(transparent)]
    Account(#[from] sheprd_remote_control::app::voice::Error),
    #[error(transparent)]
    Store(#[from] sheprd_remote_control::app::Error),
}

fn agent() -> ureq::Agent {
    http_agent(30)
}

fn http_agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into()
}

pub(crate) fn accounts() -> Result<sheprd_remote_control::app::voice::Accounts, Error> {
    Ok(sheprd_remote_control::app::voice::Accounts::new(
        crate::remote::state_dir()?,
    ))
}

pub(crate) fn load() -> Result<Option<Account>, Error> {
    Ok(accounts()?.load()?)
}

pub(crate) fn save(account: Option<&Account>) -> Result<(), Error> {
    Ok(accounts()?.save(account, false)?)
}

/// Whether `key` is not a key ElevenLabs issues now, which start with
/// `sk_`: most likely the ID its list of keys shows, which it refuses.
pub(crate) fn looks_like_elevenlabs_id(key: &str) -> bool {
    let key = key.trim();
    !key.is_empty() && !key.starts_with("sk_")
}

pub(crate) const SAMPLE: &str = "Two chats need you. Would you like to open the first?";

pub(crate) fn read_message(words: &str, session: &Session) -> Result<(), Error> {
    let account = load()?.ok_or(Error::Disconnected)?;
    speak(&account, words, session)
}

pub(crate) fn speak(account: &Account, words: &str, session: &Session) -> Result<(), Error> {
    if session.cancelled() {
        return Ok(());
    }
    let audio = request_speech(account, words, session.agent())?;
    stream::play(audio, session)
}

/// Speech as it arrives: MP3, or WAV for the providers sending samples.
type Audio = Box<dyn Read + Send + Sync>;

/// What a provider's answer holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Mp3,
    /// Bare 16-bit mono samples at this rate, which start sooner than MP3.
    Pcm(u32),
    /// Gemini's server-sent events.
    Events,
}

/// Sends a speech request for `words` with the provider's quickest model
/// and returns the audio as it arrives.
fn request_speech(account: &Account, words: &str, agent: &ureq::Agent) -> Result<Audio, Error> {
    if !account.valid() || words.is_empty() || words.len() > 8000 {
        return Err(Error::Invalid);
    }
    let (url, body, answer) = speech_request(account, words);
    let request = agent.post(&url).header("Content-Type", "application/json");
    let key = account.key.expose();
    let request = match account.provider {
        Provider::ElevenLabs => request.header("xi-api-key", key),
        Provider::Deepgram => request.header("Authorization", format!("Token {key}")),
        Provider::Gemini => request.header("x-goog-api-key", key),
        Provider::OpenAI | Provider::OpenRouter => {
            request.header("Authorization", format!("Bearer {key}"))
        }
    };
    let body = request
        .send(serde_json::to_vec(&body)?.as_slice())?
        .into_body()
        .into_with_config();
    Ok(match answer {
        Answer::Mp3 => Box::new(body.limit(stream::LIMIT).reader()),
        Answer::Pcm(rate) => Box::new(
            std::io::Cursor::new(wav::header(rate, 1))
                .chain(body.limit(stream::PCM_LIMIT).reader()),
        ),
        Answer::Events => Box::new(gemini::Stream::new(std::io::BufReader::new(
            body.limit(gemini::LIMIT).reader(),
        ))),
    })
}

fn speech_request(account: &Account, words: &str) -> (String, serde_json::Value, Answer) {
    let voice = &account.voice;
    match account.provider {
        Provider::ElevenLabs => (
            format!("https://api.elevenlabs.io/v1/text-to-speech/{voice}/stream"),
            json!({"text":words,"model_id":"eleven_flash_v2_5"}),
            Answer::Mp3,
        ),
        Provider::OpenAI => (
            "https://api.openai.com/v1/audio/speech".into(),
            json!({"input":words,"voice":voice,"model":"gpt-4o-mini-tts","response_format":"pcm"}),
            Answer::Pcm(24_000),
        ),
        Provider::OpenRouter => (
            "https://openrouter.ai/api/v1/audio/speech".into(),
            json!({"input":words,"voice":voice,"model":"mistralai/voxtral-mini-tts-2603","response_format":"mp3"}),
            Answer::Mp3,
        ),
        Provider::Deepgram => (
            format!(
                "https://api.deepgram.com/v1/speak?encoding=linear16&container=none&sample_rate=24000&model={voice}"
            ),
            json!({"text":words}),
            Answer::Pcm(24_000),
        ),
        Provider::Gemini => {
            let (url, body) = gemini::request(voice, words);
            (url, body, Answer::Events)
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Choice {
    pub voice_id: String,
    pub name: String,
}

pub(crate) fn choices(provider: Provider) -> Vec<Choice> {
    if provider == Provider::Gemini {
        return gemini::VOICES
            .iter()
            .map(|(id, style)| Choice {
                name: format!("{id} · {style}"),
                voice_id: (*id).to_owned(),
            })
            .collect();
    }
    let ids: &[&str] = match provider {
        Provider::OpenAI => &["marin", "cedar", "coral", "alloy", "nova", "sage"],
        Provider::Deepgram => &["aura-2-thalia-en", "aura-2-apollo-en"],
        _ => &[provider.default_voice()],
    };
    ids.iter()
        .map(|id| Choice {
            name: id.to_string(),
            voice_id: id.to_string(),
        })
        .collect()
}

pub(crate) fn elevenlabs_voices(
    key: &sheprd_remote_control::control::github::Token,
) -> Result<Vec<Choice>, Error> {
    #[derive(Deserialize)]
    struct Page {
        voices: Vec<Choice>,
    }
    if !key.valid() {
        return Err(Error::Invalid);
    }
    let bytes = agent()
        .get("https://api.elevenlabs.io/v2/voices?page_size=100")
        .header("xi-api-key", key.expose())
        .call()?
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()?;
    Ok(serde_json::from_slice::<Page>(&bytes)?
        .voices
        .into_iter()
        .take(100)
        .collect())
}

/// OpenRouter's no-callback PKCE grant for native clients. Only the challenge
/// leaves for the browser; the user returns with the short-lived code.
pub(crate) fn sign_in() -> Result<(SecretString, String), Error> {
    let mut random = [0; 32];
    getrandom::fill(&mut random)?;
    let verifier = SecretString::from(URL_SAFE_NO_PAD.encode(random));
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.expose_secret().as_bytes()));
    Ok((
        verifier,
        format!(
            "https://openrouter.ai/auth?code_challenge_method=S256&key_label=Sheprd&code_challenge={challenge}"
        ),
    ))
}

pub(crate) fn exchange(
    verifier: &SecretString,
    code: &str,
) -> Result<sheprd_remote_control::control::github::Token, Error> {
    #[derive(Deserialize)]
    struct Answer {
        key: sheprd_remote_control::control::github::Token,
    }
    let body = json!({"code": code, "code_verifier": verifier.expose_secret(), "code_challenge_method": "S256"});
    let bytes = agent()
        .post("https://openrouter.ai/api/v1/auth/keys")
        .header("Content-Type", "application/json")
        .send(serde_json::to_vec(&body)?.as_slice())?
        .body_mut()
        .with_config()
        .limit(32768)
        .read_to_vec()?;
    let answer: Answer = serde_json::from_slice(&bytes)?;
    Ok(answer.key)
}

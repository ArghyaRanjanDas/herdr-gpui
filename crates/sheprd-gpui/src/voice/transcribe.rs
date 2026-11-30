//! Turning what was said in voice mode into text with a cloud provider, as
//! the phone does. The desktop has no speech recognition of its own.

use super::{Account, Error, http_agent};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
pub(crate) use sheprd_remote_control::control::voice::{
    TranscriptionAccount, TranscriptionProvider,
};

/// The largest answer read from a provider.
const MAX_RESPONSE: u64 = 1024 * 1024;

/// 16-bit mono PCM audio, written out as a WAV file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wav {
    rate: u32,
    samples: Vec<i16>,
}

impl Wav {
    pub(crate) fn new(rate: u32, samples: Vec<i16>) -> Self {
        Self { rate, samples }
    }

    /// Little-endian samples, without a header.
    fn pcm(&self) -> Vec<u8> {
        self.samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    /// A RIFF/WAVE file: PCM, mono, 16 bits.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let pcm = self.pcm();
        let size = u32::try_from(pcm.len()).unwrap_or(u32::MAX);
        let mut data = Vec::with_capacity(44 + pcm.len());
        data.extend_from_slice(b"RIFF");
        data.extend_from_slice(&size.saturating_add(36).to_le_bytes());
        data.extend_from_slice(b"WAVEfmt ");
        data.extend_from_slice(&16u32.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&self.rate.to_le_bytes());
        data.extend_from_slice(&self.rate.saturating_mul(2).to_le_bytes());
        data.extend_from_slice(&2u16.to_le_bytes());
        data.extend_from_slice(&16u16.to_le_bytes());
        data.extend_from_slice(b"data");
        data.extend_from_slice(&size.to_le_bytes());
        data.extend_from_slice(&pcm);
        data
    }

    #[cfg(test)]
    pub(crate) fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate.max(1))
    }
}

fn store() -> Result<sheprd_remote_control::app::voice::Transcriptions, Error> {
    Ok(sheprd_remote_control::app::voice::Transcriptions::new(
        crate::remote::state_dir()?,
    ))
}

/// The account saved in Settings > Voice, if any.
pub(crate) fn saved() -> Result<Option<TranscriptionAccount>, Error> {
    Ok(store()?.load()?)
}

/// Saves the account voice mode transcribes with, or forgets it for `None`.
pub(crate) fn save(account: Option<&TranscriptionAccount>) -> Result<(), Error> {
    Ok(store()?.save(account)?)
}

/// The account the speaking voice's key gives when its provider also
/// transcribes, with that provider's default model.
pub(crate) fn derived(speaking: &Account) -> Option<TranscriptionAccount> {
    let provider = TranscriptionProvider::speaking(speaking.provider)?;
    Some(TranscriptionAccount {
        provider,
        model: provider.default_model().into(),
        key: speaking.key.clone(),
        address: None,
    })
    .filter(TranscriptionAccount::valid)
}

/// The account voice mode transcribes with: the saved one, else the
/// speaking voice's, as the desktop has nothing on the device.
pub(crate) fn account() -> Result<Option<TranscriptionAccount>, Error> {
    if let Some(account) = saved()? {
        return Ok(Some(account));
    }
    Ok(super::load()?.as_ref().and_then(derived))
}

/// The language to name to `provider`: the system's first, as a language
/// code ("en"), or a full BCP 47 tag ("en-US") for Google.
pub(crate) fn language(provider: TranscriptionProvider) -> Option<String> {
    let system = sheprd_i18n::system_languages();
    let first = system.first()?;
    Some(if provider == TranscriptionProvider::Google {
        first.to_string()
    } else {
        first.language.as_str().to_owned()
    })
}

/// A transcription request, always a POST.
pub(crate) struct Request {
    pub(crate) url: String,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
}

/// A `multipart/form-data` body.
struct Multipart<'a> {
    boundary: &'a str,
    body: Vec<u8>,
}

impl<'a> Multipart<'a> {
    fn new(boundary: &'a str) -> Self {
        Self {
            boundary,
            body: Vec::new(),
        }
    }

    fn add(&mut self, name: &str, value: &str) {
        let boundary = self.boundary;
        self.body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }

    fn file(&mut self, name: &str, file: &[u8]) {
        let boundary = self.boundary;
        self.body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
            )
            .as_bytes(),
        );
        self.body.extend_from_slice(file);
        self.body.extend_from_slice(b"\r\n");
    }

    fn post(mut self, url: String, auth: (&'static str, String)) -> Request {
        let boundary = self.boundary;
        self.body
            .extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        Request {
            url,
            headers: vec![
                auth,
                (
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                ),
            ],
            body: self.body,
        }
    }
}

/// The request that transcribes `audio` in `language` (such as "en"), when
/// known, separating form fields with `boundary`.
pub(crate) fn request(
    account: &TranscriptionAccount,
    audio: &Wav,
    language: Option<&str>,
    boundary: &str,
) -> Result<Request, Error> {
    if !account.valid() {
        return Err(Error::TranscriptionInvalid);
    }
    let key = account.key.expose();
    let model = account.model.as_str();
    Ok(match account.provider {
        TranscriptionProvider::OpenAI
        | TranscriptionProvider::Groq
        | TranscriptionProvider::Mistral
        | TranscriptionProvider::Compatible => {
            let url = match account.provider {
                TranscriptionProvider::OpenAI => {
                    "https://api.openai.com/v1/audio/transcriptions".to_owned()
                }
                TranscriptionProvider::Groq => {
                    "https://api.groq.com/openai/v1/audio/transcriptions".to_owned()
                }
                TranscriptionProvider::Mistral => {
                    "https://api.mistral.ai/v1/audio/transcriptions".to_owned()
                }
                _ => {
                    let mut base = account.base().ok_or(Error::TranscriptionInvalid)?;
                    let path =
                        format!("{}/audio/transcriptions", base.path().trim_end_matches('/'));
                    base.set_path(&path);
                    base.to_string()
                }
            };
            let mut form = Multipart::new(boundary);
            form.add("model", model);
            if let Some(language) = language {
                form.add("language", language);
            }
            form.add("response_format", "json");
            form.file("file", &audio.to_bytes());
            form.post(url, ("Authorization", format!("Bearer {key}")))
        }
        TranscriptionProvider::ElevenLabs => {
            let mut form = Multipart::new(boundary);
            form.add("model_id", model);
            if let Some(language) = language {
                form.add("language_code", language);
            }
            form.file("file", &audio.to_bytes());
            form.post(
                "https://api.elevenlabs.io/v1/speech-to-text".into(),
                ("xi-api-key", key.to_owned()),
            )
        }
        TranscriptionProvider::Deepgram => {
            let mut url = url::Url::parse("https://api.deepgram.com/v1/listen")
                .map_err(|_| Error::TranscriptionInvalid)?;
            url.query_pairs_mut()
                .append_pair("model", model)
                .append_pair("smart_format", "true")
                .extend_pairs(language.map(|language| ("language", language)));
            Request {
                url: url.into(),
                headers: vec![
                    ("Authorization", format!("Token {key}")),
                    ("Content-Type", "audio/wav".into()),
                ],
                body: audio.to_bytes(),
            }
        }
        // The key goes in a header, never in the address, which logs keep.
        TranscriptionProvider::Google => Request {
            url: "https://speech.googleapis.com/v1/speech:recognize".into(),
            headers: vec![
                ("X-Goog-Api-Key", key.to_owned()),
                ("Content-Type", "application/json".into()),
            ],
            body: serde_json::to_vec(&json!({
                "config": {
                    "encoding": "LINEAR16",
                    "sampleRateHertz": audio.rate,
                    "languageCode": language.unwrap_or("en-US"),
                    "enableAutomaticPunctuation": true,
                    "model": model,
                },
                "audio": {"content": STANDARD.encode(audio.pcm())},
            }))?,
        },
    })
}

/// The words in a successful answer from `provider`.
pub(crate) fn text(provider: TranscriptionProvider, response: &[u8]) -> Result<String, Error> {
    let json: Value = serde_json::from_slice(response)?;
    let text = match provider {
        TranscriptionProvider::OpenAI
        | TranscriptionProvider::Groq
        | TranscriptionProvider::Mistral
        | TranscriptionProvider::Compatible
        | TranscriptionProvider::ElevenLabs => json["text"].as_str().map(str::to_owned),
        TranscriptionProvider::Deepgram => {
            json["results"]["channels"][0]["alternatives"][0]["transcript"]
                .as_str()
                .map(str::to_owned)
        }
        TranscriptionProvider::Google => Some(
            json["results"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|result| result["alternatives"][0]["transcript"].as_str())
                .collect::<Vec<_>>()
                .join(" "),
        ),
    };
    Ok(text
        .ok_or(Error::TranscriptionUnreadable)?
        .trim()
        .to_owned())
}

/// Transcribes `audio` with `account`, blocking until the provider answers.
pub(crate) fn transcribe(
    account: &TranscriptionAccount,
    audio: &Wav,
    language: Option<&str>,
) -> Result<String, Error> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random)?;
    let boundary = format!(
        "sheprd-{}",
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let request = request(account, audio, language, &boundary)?;
    let mut post = http_agent(30).post(&request.url);
    for (name, value) in &request.headers {
        post = post.header(*name, value);
    }
    let mut response = post
        .send(request.body.as_slice())
        .map_err(|error| match error {
            ureq::Error::StatusCode(status) => Error::TranscriptionStatus(status),
            error => Error::Http(error),
        })?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_to_vec()?;
    text(account.provider, &bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

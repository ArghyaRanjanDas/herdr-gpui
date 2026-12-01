//! Voice pairing over the private desktop control socket.
use super::{changes::AskId, github::Token};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    ElevenLabs,
    OpenAI,
    Deepgram,
    OpenRouter,
    /// Google's Gemini API, with a key from Google AI Studio.
    Gemini,
}

impl Provider {
    pub const ALL: [Self; 5] = [
        Self::ElevenLabs,
        Self::OpenAI,
        Self::Gemini,
        Self::Deepgram,
        Self::OpenRouter,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ElevenLabs => "ElevenLabs",
            Self::OpenAI => "OpenAI",
            Self::Deepgram => "Deepgram",
            Self::OpenRouter => "OpenRouter",
            Self::Gemini => "Gemini",
        }
    }

    pub fn default_voice(self) -> &'static str {
        match self {
            Self::ElevenLabs => "JBFqnCBsd6RMkjVDRZzb",
            Self::OpenAI => "marin",
            Self::Deepgram => "aura-2-thalia-en",
            Self::OpenRouter => "en_paul_neutral",
            Self::Gemini => "Kore",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub provider: Provider,
    pub voice: String,
    pub key: Token,
}

impl Account {
    pub fn valid(&self) -> bool {
        self.key.valid()
            && (1..=96).contains(&self.voice.len())
            && self
                .voice
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub has_account: bool,
    pub account: Option<Account>,
}

impl Offer {
    pub fn valid(&self) -> bool {
        self.account
            .as_ref()
            .is_none_or(|account| self.has_account && account.valid())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub account: Option<Account>,
    pub wants_account: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub id: AskId,
    pub offer: Offer,
}

/// Cloud services that turn speech into text, the ones Moltis offers. The
/// names match the phone's, which keeps its own choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptionProvider {
    OpenAI,
    Groq,
    Deepgram,
    ElevenLabs,
    Mistral,
    Google,
    /// Any service with OpenAI's transcription API at its own address.
    Compatible,
}

impl TranscriptionProvider {
    pub const ALL: [Self; 7] = [
        Self::OpenAI,
        Self::Groq,
        Self::Deepgram,
        Self::ElevenLabs,
        Self::Mistral,
        Self::Google,
        Self::Compatible,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::OpenAI => "OpenAI",
            Self::Groq => "Groq",
            Self::Deepgram => "Deepgram",
            Self::ElevenLabs => "ElevenLabs",
            Self::Mistral => "Mistral",
            Self::Google => "Google Cloud",
            Self::Compatible => "OpenAI-compatible",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAI => "gpt-4o-mini-transcribe",
            Self::Groq => "whisper-large-v3-turbo",
            Self::Deepgram => "nova-3",
            Self::ElevenLabs => "scribe_v2",
            Self::Mistral => "voxtral-mini-latest",
            Self::Google => "latest_long",
            Self::Compatible => "whisper-1",
        }
    }

    /// Whether the account names the service's address.
    pub fn needs_address(self) -> bool {
        self == Self::Compatible
    }

    /// The speaking voice's provider that also transcribes, so its key
    /// serves both.
    pub fn speaking(provider: Provider) -> Option<Self> {
        match provider {
            Provider::OpenAI => Some(Self::OpenAI),
            Provider::ElevenLabs => Some(Self::ElevenLabs),
            Provider::Deepgram => Some(Self::Deepgram),
            Provider::OpenRouter | Provider::Gemini => None,
        }
    }
}

/// A transcription service and the key to it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TranscriptionAccount {
    pub provider: TranscriptionProvider,
    pub model: String,
    pub key: Token,
    /// The API's base, such as `https://example.com/v1`, for
    /// [`TranscriptionProvider::Compatible`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl TranscriptionAccount {
    pub fn valid(&self) -> bool {
        self.key.valid()
            && (1..=128).contains(&self.model.len())
            && self
                .model
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'&' | b'?'))
            && (!self.provider.needs_address() || self.base().is_some())
    }

    /// The compatible service's base, only over HTTPS, as the key goes with
    /// every request.
    pub fn base(&self) -> Option<url::Url> {
        let url = url::Url::parse(self.address.as_deref()?.trim()).ok()?;
        (url.scheme() == "https" && url.host_str().is_some_and(|host| !host.is_empty()))
            .then_some(url)
    }
}

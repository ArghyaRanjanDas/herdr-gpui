//! Gemini's speech generation, streamed: server-sent events whose JSON
//! carries base64 pieces of 24 kHz 16-bit mono PCM. [`Stream`] turns them
//! into a WAV file the player starts on as soon as the first piece lands.
use super::wav;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, BufRead, Read};

/// The prebuilt voices and the style Google gives each.
pub(crate) const VOICES: [(&str, &str); 30] = [
    ("Kore", "Firm"),
    ("Puck", "Upbeat"),
    ("Charon", "Informative"),
    ("Zephyr", "Bright"),
    ("Fenrir", "Excitable"),
    ("Leda", "Youthful"),
    ("Orus", "Firm"),
    ("Aoede", "Breezy"),
    ("Callirrhoe", "Easy-going"),
    ("Autonoe", "Bright"),
    ("Enceladus", "Breathy"),
    ("Iapetus", "Clear"),
    ("Umbriel", "Easy-going"),
    ("Algieba", "Smooth"),
    ("Despina", "Smooth"),
    ("Erinome", "Clear"),
    ("Algenib", "Gravelly"),
    ("Rasalgethi", "Informative"),
    ("Laomedeia", "Upbeat"),
    ("Achernar", "Soft"),
    ("Alnilam", "Firm"),
    ("Schedar", "Even"),
    ("Gacrux", "Mature"),
    ("Pulcherrima", "Forward"),
    ("Achird", "Friendly"),
    ("Zubenelgenubi", "Casual"),
    ("Vindemiatrix", "Gentle"),
    ("Sadachbia", "Lively"),
    ("Sadaltager", "Knowledgeable"),
    ("Sulafat", "Warm"),
];

/// The most a response may hold: base64 makes it a third larger than the
/// audio, about 12 minutes of it, enough for the longest message read.
pub(super) const LIMIT: u64 = 48 * 1024 * 1024;

/// The rate of samples whose MIME type does not name one.
const RATE: u32 = 24_000;

/// Flash-Lite, Google's quickest speech model, streamed.
pub(super) fn request(voice: &str, words: &str) -> (String, serde_json::Value) {
    (
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash-lite-tts:streamGenerateContent?alt=sse".into(),
        json!({
            "contents": [{"role": "user", "parts": [{"text": words}]}],
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": voice}}},
            },
        }),
    )
}

/// Reads Gemini's events as a WAV file, one event at a time. It ends empty
/// when no event held audio.
pub(super) struct Stream<R> {
    events: R,
    pending: Vec<u8>,
    at: usize,
    started: bool,
}

impl<R: BufRead> Stream<R> {
    pub(super) fn new(events: R) -> Self {
        Self {
            events,
            pending: Vec::new(),
            at: 0,
            started: false,
        }
    }

    /// Reads events until one holds audio; false at the end.
    fn next(&mut self) -> io::Result<bool> {
        self.pending.clear();
        self.at = 0;
        let mut line = String::new();
        while self.pending.is_empty() {
            line.clear();
            if self.events.read_line(&mut line)? == 0 {
                return Ok(false);
            }
            if let Some(data) = line.trim_end().strip_prefix("data:") {
                self.add(data.trim_start())?;
            }
        }
        Ok(true)
    }

    fn add(&mut self, event: &str) -> io::Result<()> {
        #[derive(Deserialize)]
        struct Event {
            #[serde(default)]
            candidates: Vec<Candidate>,
            error: Option<Problem>,
        }
        #[derive(Deserialize)]
        struct Problem {
            message: String,
        }
        #[derive(Deserialize)]
        struct Candidate {
            content: Option<Content>,
        }
        #[derive(Deserialize)]
        struct Content {
            #[serde(default)]
            parts: Vec<Part>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Part {
            inline_data: Option<Blob>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Blob {
            #[serde(default)]
            mime_type: String,
            data: String,
        }
        let event: Event = serde_json::from_str(event).map_err(io::Error::other)?;
        if let Some(problem) = event.error {
            return Err(io::Error::other(problem.message));
        }
        let blobs = event
            .candidates
            .into_iter()
            .filter_map(|c| c.content)
            .flat_map(|c| c.parts)
            .filter_map(|p| p.inline_data);
        for blob in blobs {
            let audio = STANDARD
                .decode(blob.data.as_bytes())
                .map_err(io::Error::other)?;
            if audio.is_empty() {
                continue;
            }
            if !self.started {
                self.started = true;
                if !wav::is_wav(&audio) {
                    self.pending.extend(wav::header(rate(&blob.mime_type), 1));
                }
            }
            self.pending.extend(audio);
        }
        Ok(())
    }
}

impl<R: BufRead> Read for Stream<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.pending.len() && !self.next()? {
            return Ok(0);
        }
        let read = buffer.len().min(self.pending.len() - self.at);
        buffer[..read].copy_from_slice(&self.pending[self.at..self.at + read]);
        self.at += read;
        Ok(read)
    }
}

/// The rate in a MIME type such as `audio/L16;codec=pcm;rate=24000`.
fn rate(mime: &str) -> u32 {
    mime.split(';')
        .filter_map(|p| p.trim().strip_prefix("rate="))
        .find_map(|r| r.parse().ok())
        .filter(|r| (8_000..=192_000).contains(r))
        .unwrap_or(RATE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn event(mime: &str, audio: &[u8]) -> String {
        let event = json!({"candidates": [{"content": {"parts": [
            {"inlineData": {"mimeType": mime, "data": STANDARD.encode(audio)}}
        ]}}]});
        format!("data: {event}\r\n\r\n")
    }

    fn read(events: &str) -> io::Result<Vec<u8>> {
        let mut all = Vec::new();
        Stream::new(io::Cursor::new(events.to_owned())).read_to_end(&mut all)?;
        Ok(all)
    }

    #[test]
    fn asks_for_a_stream_in_the_chosen_voice() {
        let (url, body) = request("Puck", "Hi.");
        assert!(url.ends_with("/models/gemini-3.8-flash-lite-tts:streamGenerateContent?alt=sse"));
        assert_eq!(body["contents"][0]["parts"][0]["text"], "Hi.");
        let config = &body["generationConfig"];
        assert_eq!(config["responseModalities"][0], "AUDIO");
        assert_eq!(
            config["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Puck"
        );
    }

    #[test]
    fn events_become_one_wav_file_at_their_rate() {
        let mime = "audio/L16;codec=pcm;rate=16000";
        let events = event(mime, &[1, 0]) + ": keep-alive\n\n" + &event(mime, &[2, 0]);
        let file = read(&events).unwrap();
        let mut expected = wav::header(16_000, 1);
        expected.extend([1, 0, 2, 0]);
        assert_eq!(file, expected);
        let plain = read(&event("audio/pcm", &[0, 0])).unwrap();
        assert_eq!(plain[..44], wav::header(RATE, 1)[..]);
    }

    #[test]
    fn a_wav_piece_keeps_its_own_header() {
        let mut file = wav::header(24_000, 1);
        file.extend([5, 0]);
        assert_eq!(read(&event("audio/wav", &file)).unwrap(), file);
    }

    #[test]
    fn an_error_event_fails_and_no_audio_reads_empty() {
        let error = "data: {\"error\":{\"code\":400,\"message\":\"API key not valid.\"}}\n\n";
        assert_eq!(read(error).unwrap_err().to_string(), "API key not valid.");
        let blocked = "data: {\"promptFeedback\":{\"blockReason\":\"OTHER\"}}\n\n";
        assert!(read(blocked).unwrap().is_empty());
        assert!(read("data: {\"candidates\":[{\"content\":{\"parts\":[{\"inlineData\":{\"data\":\"*\"}}]}}]}\n").is_err());
    }
}

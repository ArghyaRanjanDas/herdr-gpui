//! Microphone capture for voice mode: listens on the default input until
//! the person pauses, then hands over what they said as 16 kHz mono.
//!
//! The device callback only downmixes and passes samples on over a bounded
//! channel, dropping them when the worker falls behind, so it never waits.
//! The worker owns the stream, resamples, measures each 20 ms frame against
//! an adaptive noise floor, and reports levels and finished utterances.
use super::transcribe::Wav;
use rodio::cpal::{
    self, FromSample, Sample, SampleFormat, SizedSample, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    time::Duration,
};

/// The rate transcription receives.
pub(crate) const RATE: u32 = 16_000;
const FRAME: usize = RATE as usize / 50;
/// Frames, of 20 ms each, for the times below.
const PREROLL_FRAMES: usize = 15;
const MIN_SPEECH_FRAMES: usize = 15;
const PAUSE_FRAMES: usize = 65;
/// How long a start that never reached speech may stay quiet before it is
/// taken for a click or a cough and forgotten.
const FALSE_START_FRAMES: usize = 25;
const TAIL_FRAMES: usize = 15;
const MAX_FRAMES: usize = 120 * 50;
/// A level report every other frame: 25 a second.
const LEVEL_EVERY: usize = 2;
/// How far above the noise floor a frame counts as speech, and the quietest
/// level that ever does.
const OVER_FLOOR: f32 = 3.0;
const MIN_SPEECH_LEVEL: f32 = 0.004;
/// Device callbacks waiting for the worker; about two seconds at 10 ms.
const BACKLOG: usize = 200;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("No microphone is available.")]
    NoDevice,
    #[error("Could not read the microphone's settings: {0}")]
    Config(#[from] cpal::DefaultStreamConfigError),
    #[error("The microphone uses an unsupported sample format ({0}).")]
    Format(SampleFormat),
    #[error("Could not open the microphone: {0}")]
    Build(#[from] cpal::BuildStreamError),
    #[error("Could not start the microphone: {0}")]
    Play(#[from] cpal::PlayStreamError),
    #[error("The microphone stopped: {0}")]
    Stream(cpal::StreamError),
}

/// What the listener heard.
#[derive(Debug)]
pub(crate) enum Heard {
    /// The input level, from 0 (silence) to 1, about 25 times a second.
    Level(f32),
    /// Speech started: an utterance is under way.
    Speaking,
    /// The person paused, or `send_now` was called, after speaking.
    Utterance(Wav),
    /// The microphone could not be opened or stopped working; the listener
    /// has ended.
    Failed(String),
}

struct Control {
    stop: AtomicBool,
    send_now: AtomicBool,
}

/// Listens until dropped or stopped. The stream closes on the worker
/// shortly after, and no event is reported once `stop` returns.
pub(crate) struct Listener {
    control: Arc<Control>,
}

impl Listener {
    /// Starts listening on the default microphone. Opening the device runs
    /// on the worker, so a missing device or a refused permission arrives
    /// as `Heard::Failed` rather than here.
    pub(crate) fn start(events: impl Fn(Heard) + Send + 'static) -> Result<Self, std::io::Error> {
        let control = Arc::new(Control {
            stop: AtomicBool::new(false),
            send_now: AtomicBool::new(false),
        });
        let worker = control.clone();
        std::thread::Builder::new()
            .name("voice-listen".into())
            .spawn(move || {
                let report = |heard: Heard| {
                    if !worker.stop.load(Ordering::Acquire) {
                        events(heard);
                    }
                };
                if let Err(err) = listen(&worker, &report) {
                    report(Heard::Failed(err.to_string()));
                }
            })?;
        Ok(Self { control })
    }

    /// Ends the current utterance now, without waiting for a pause.
    pub(crate) fn send_now(&self) {
        self.control.send_now.store(true, Ordering::Release);
    }

    pub(crate) fn stop(&self) {
        self.control.stop.store(true, Ordering::Release);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

enum Input {
    Samples(Vec<f32>),
    Failed(cpal::StreamError),
}

fn listen(control: &Control, report: &dyn Fn(Heard)) -> Result<(), Error> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(Error::NoDevice)?;
    let supported = device.default_input_config()?;
    let config = supported.config();
    let (sender, input) = sync_channel(BACKLOG);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => open::<f32>(&device, &config, sender)?,
        SampleFormat::F64 => open::<f64>(&device, &config, sender)?,
        SampleFormat::I16 => open::<i16>(&device, &config, sender)?,
        SampleFormat::I32 => open::<i32>(&device, &config, sender)?,
        SampleFormat::I8 => open::<i8>(&device, &config, sender)?,
        SampleFormat::U16 => open::<u16>(&device, &config, sender)?,
        SampleFormat::U32 => open::<u32>(&device, &config, sender)?,
        SampleFormat::U8 => open::<u8>(&device, &config, sender)?,
        other => return Err(Error::Format(other)),
    };
    stream.play()?;
    let result = run(control, &input, config.sample_rate, report);
    drop(stream);
    result
}

fn open<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    sender: SyncSender<Input>,
) -> Result<cpal::Stream, Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let failures = sender.clone();
    let data = move |data: &[T], _: &cpal::InputCallbackInfo| {
        // A full channel means the worker is behind: drop this block rather
        // than wait on the audio thread.
        if let Err(TrySendError::Full(_)) = sender.try_send(Input::Samples(downmix(data, channels)))
        {
            tracing::trace!("voice listener dropped an input block");
        }
    };
    let error = move |err: cpal::StreamError| {
        if !matches!(err, cpal::StreamError::BufferUnderrun) {
            let _ = failures.try_send(Input::Failed(err));
        }
    };
    Ok(device.build_input_stream(config, data, error, None)?)
}

fn downmix<T>(data: &[T], channels: usize) -> Vec<f32>
where
    T: Sample,
    f32: FromSample<T>,
{
    data.chunks(channels)
        .map(|frame| frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / frame.len() as f32)
        .collect()
}

fn run(
    control: &Control,
    input: &Receiver<Input>,
    rate: u32,
    report: &dyn Fn(Heard),
) -> Result<(), Error> {
    let mut resampler = Resampler::new(rate, RATE);
    let mut vad = Vad::default();
    let mut pending: Vec<f32> = Vec::new();
    let mut frames = 0usize;
    let mut level = 0f32;
    let send = |samples: Vec<f32>| report(Heard::Utterance(Wav::new(RATE, to_i16(&samples))));
    while !control.stop.load(Ordering::Acquire) {
        if control.send_now.swap(false, Ordering::AcqRel)
            && let Some(samples) = vad.end_now()
        {
            send(samples);
        }
        let samples = match input.recv_timeout(Duration::from_millis(50)) {
            Ok(Input::Samples(samples)) => samples,
            Ok(Input::Failed(err)) => return Err(Error::Stream(err)),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        resampler.push(&samples, &mut pending);
        let whole = pending.len() / FRAME * FRAME;
        for frame in pending[..whole].as_chunks::<FRAME>().0 {
            let rms = rms(frame);
            level = level.max(rms);
            frames += 1;
            if frames.is_multiple_of(LEVEL_EVERY) {
                report(Heard::Level(loudness(level)));
                level = 0.0;
            }
            match vad.frame(frame, rms) {
                Some(Step::Speaking) => report(Heard::Speaking),
                Some(Step::Ended(samples)) => send(samples),
                None => {}
            }
        }
        pending.drain(..whole);
    }
    Ok(())
}

fn rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt()
}

/// An RMS level on a 60 dB scale: -60 dBFS and below is 0, full scale is 1.
fn loudness(rms: f32) -> f32 {
    if rms <= 0.0 {
        return 0.0;
    }
    ((20.0 * rms.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

fn to_i16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect()
}

/// A streaming linear resampler. When it lowers the rate it first averages
/// over one output period, so speech above the new Nyquist rate folds back
/// much less.
struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Where the next output falls, counted in input samples.
    next: f64,
    /// Input samples filtered so far.
    count: f64,
    previous: f32,
    window: VecDeque<f32>,
    taps: usize,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        let step = f64::from(from.max(1)) / f64::from(to.max(1));
        Self {
            step,
            next: 0.0,
            count: 0.0,
            previous: 0.0,
            window: VecDeque::new(),
            taps: (step.round() as usize).max(1),
        }
    }

    fn push(&mut self, input: &[f32], output: &mut Vec<f32>) {
        for &sample in input {
            if self.window.len() == self.taps {
                self.window.pop_front();
            }
            self.window.push_back(sample);
            let filtered = self.window.iter().sum::<f32>() / self.window.len() as f32;
            while self.next <= self.count {
                let between = (self.next - (self.count - 1.0)) as f32;
                output.push(self.previous + (filtered - self.previous) * between);
                self.next += self.step;
            }
            self.previous = filtered;
            self.count += 1.0;
            // Keep both counters small so they stay exact over hours.
            if self.count >= 1_048_576.0 {
                self.count -= 1_048_576.0;
                self.next -= 1_048_576.0;
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Speaking,
    Ended(Vec<f32>),
}

/// Finds utterances in a run of 20 ms frames: speech is a frame well above
/// the noise floor, which follows the room while nobody speaks.
#[derive(Default)]
struct Vad {
    floor: Option<f32>,
    /// The last moments before speech, so its first syllable is kept.
    preroll: VecDeque<f32>,
    utterance: Vec<f32>,
    /// Whether an utterance has started, and whether it reached speech.
    started: bool,
    speaking: bool,
    voiced: usize,
    quiet: usize,
    /// Where the last speech frame ended in `utterance`.
    voiced_end: usize,
}

impl Vad {
    fn frame(&mut self, frame: &[f32], rms: f32) -> Option<Step> {
        let floor = *self.floor.get_or_insert(rms);
        let loud = rms > (floor * OVER_FLOOR).max(MIN_SPEECH_LEVEL);
        // Fall quickly when the room gets quieter and rise slowly with it;
        // during speech rise slower still, so the pauses between words keep
        // the floor down while a new steady hum stops counting in seconds.
        let weight = match (rms < floor, loud) {
            (true, _) => 0.1,
            (false, false) => 0.005,
            (false, true) => 0.001,
        };
        self.floor = Some((floor + (rms - floor) * weight).max(1e-5));
        if !self.started {
            if loud {
                self.started = true;
                self.utterance.extend(self.preroll.drain(..));
            } else {
                self.preroll.extend(frame);
                let excess = self.preroll.len().saturating_sub(PREROLL_FRAMES * FRAME);
                self.preroll.drain(..excess);
                return None;
            }
        }
        self.utterance.extend_from_slice(frame);
        if loud {
            self.voiced += 1;
            self.quiet = 0;
            self.voiced_end = self.utterance.len();
        } else {
            self.quiet += 1;
        }
        if !self.speaking {
            if self.voiced >= MIN_SPEECH_FRAMES {
                self.speaking = true;
                return Some(Step::Speaking);
            }
            if self.quiet >= FALSE_START_FRAMES {
                self.reset();
            }
            return None;
        }
        if self.quiet >= PAUSE_FRAMES || self.utterance.len() >= MAX_FRAMES * FRAME {
            return self.end_now().map(Step::Ended);
        }
        None
    }

    /// The utterance so far, if any of it was speech, with the pause after
    /// it cut short.
    fn end_now(&mut self) -> Option<Vec<f32>> {
        if self.voiced == 0 {
            return None;
        }
        let mut samples = std::mem::take(&mut self.utterance);
        samples.truncate(self.voiced_end + TAIL_FRAMES * FRAME);
        self.reset();
        Some(samples)
    }

    fn reset(&mut self) {
        self.utterance.clear();
        self.started = false;
        self.speaking = false;
        self.voiced = 0;
        self.quiet = 0;
        self.voiced_end = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: usize = RATE as usize;

    fn tone(amplitude: f32, hertz: f32, rate: usize, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| amplitude * (std::f32::consts::TAU * hertz * i as f32 / rate as f32).sin())
            .collect()
    }

    /// Runs 16 kHz samples through the detector as the worker does.
    fn steps(vad: &mut Vad, samples: &[f32]) -> Vec<Step> {
        samples
            .as_chunks::<FRAME>()
            .0
            .iter()
            .filter_map(|frame| vad.frame(frame, rms(frame)))
            .collect()
    }

    #[test]
    fn resampling_keeps_length_and_level() {
        for (from, input) in [
            (48_000, 48_000),
            (44_100, 44_100),
            (16_000, 16_000),
            (8_000, 8_000),
        ] {
            let mut out = Vec::new();
            Resampler::new(from, RATE).push(&vec![0.5; input], &mut out);
            let expected = input as f64 * f64::from(RATE) / f64::from(from);
            assert!(
                (out.len() as f64 - expected).abs() <= 1.0,
                "{from}: {}",
                out.len()
            );
            assert!(out[10..].iter().all(|s| (s - 0.5).abs() < 1e-4));
        }
    }

    #[test]
    fn resampling_in_blocks_matches_one_pass() {
        let input = tone(0.5, 440.0, 48_000, 4_800);
        let mut whole = Vec::new();
        Resampler::new(48_000, RATE).push(&input, &mut whole);
        let mut blocks = Vec::new();
        let mut resampler = Resampler::new(48_000, RATE);
        for block in input.chunks(437) {
            resampler.push(block, &mut blocks);
        }
        assert_eq!(whole, blocks);
    }

    #[test]
    fn resampling_keeps_speech_and_softens_what_cannot_be_kept() {
        let mut speech = Vec::new();
        Resampler::new(48_000, RATE).push(&tone(0.5, 440.0, 48_000, 48_000), &mut speech);
        let peak = speech.iter().fold(0f32, |a, s| a.max(s.abs()));
        assert!(peak > 0.45, "{peak}");
        // 15 kHz cannot exist at 16 kHz; averaging keeps most of it out.
        let mut high = Vec::new();
        Resampler::new(48_000, RATE).push(&tone(0.5, 15_000.0, 48_000, 48_000), &mut high);
        assert!(rms(&high[100..]) < 0.2, "{}", rms(&high[100..]));
    }

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0f32, 0.0, -0.5, -0.5], 2), [0.5, -0.5]);
        assert_eq!(downmix(&[i16::MAX, i16::MAX], 1).len(), 2);
    }

    #[test]
    fn levels_and_samples_convert() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        assert!((loudness(0.001) - 0.0).abs() < 1e-4);
        assert!((loudness(0.0316) - 0.5).abs() < 0.01);
        assert_eq!(to_i16(&[2.0, -2.0, 0.0]), [i16::MAX, -i16::MAX, 0]);
    }

    #[test]
    fn a_pause_after_speech_ends_the_utterance_with_its_preroll() {
        let mut vad = Vad::default();
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        audio.extend(tone(0.2, 300.0, SECOND, SECOND));
        audio.extend(tone(0.001, 100.0, SECOND, SECOND * 2));
        let steps = steps(&mut vad, &audio);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], Step::Speaking);
        let Step::Ended(samples) = &steps[1] else {
            panic!("no utterance: {steps:?}");
        };
        // 300 ms before, the second of speech, and 300 ms after it.
        assert_eq!(samples.len(), (PREROLL_FRAMES + 50 + TAIL_FRAMES) * FRAME);
        assert!(rms(&samples[..PREROLL_FRAMES * FRAME]) < 0.01);
    }

    #[test]
    fn a_shorter_pause_does_not_end_it() {
        let mut vad = Vad::default();
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        audio.extend(tone(0.2, 300.0, SECOND, SECOND));
        audio.extend(tone(0.001, 100.0, SECOND, SECOND));
        audio.extend(tone(0.2, 300.0, SECOND, SECOND / 2));
        assert_eq!(steps(&mut vad, &audio), [Step::Speaking]);
        let samples = vad.end_now().unwrap_or_default();
        assert!(samples.len() > SECOND * 2);
        assert_eq!(vad.end_now(), None);
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut vad = Vad::default();
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        audio.extend(tone(0.5, 300.0, SECOND, SECOND / 10));
        audio.extend(tone(0.001, 100.0, SECOND, SECOND * 2));
        assert!(steps(&mut vad, &audio).is_empty());
        assert_eq!(vad.end_now(), None);
    }

    #[test]
    fn sending_now_takes_even_a_short_word() {
        let mut vad = Vad::default();
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        audio.extend(tone(0.2, 300.0, SECOND, SECOND / 10));
        assert!(steps(&mut vad, &audio).is_empty());
        assert!(vad.end_now().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn an_utterance_stops_at_two_minutes() {
        let mut vad = Vad::default();
        // Words of 400 ms with 200 ms between them, after a quiet second.
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        for _ in 0..250 {
            audio.extend(tone(0.2, 300.0, SECOND, SECOND * 2 / 5));
            audio.extend(tone(0.001, 100.0, SECOND, SECOND / 5));
        }
        let steps = steps(&mut vad, &audio);
        assert_eq!(steps.first(), Some(&Step::Speaking));
        let Some(Step::Ended(samples)) = steps.get(1) else {
            panic!("no utterance: {}", steps.len());
        };
        assert!(samples.len() <= MAX_FRAMES * FRAME);
        assert!(samples.len() >= (MAX_FRAMES - 30) * FRAME);
    }

    #[test]
    fn a_steady_hum_stops_counting_as_speech() {
        let mut vad = Vad::default();
        let mut audio = tone(0.001, 100.0, SECOND, SECOND);
        audio.extend(tone(0.02, 120.0, SECOND, SECOND * 30));
        let steps = steps(&mut vad, &audio);
        assert!(steps.len() <= 2, "{}", steps.len());
        assert!(matches!(steps.last(), None | Some(Step::Ended(_))));
    }
}

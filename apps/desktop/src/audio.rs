//! Records the default microphone as 16 kHz mono frames. Nothing is written to disk.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Error, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use sona_core::{FRAME_SAMPLES, SAMPLE_RATE};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

enum Input {
    Samples(Vec<f32>),
    Failed(Error),
    Stop,
}

type Frame = Result<Vec<i16>, Error>;

/// The device opens on a thread of its own, because that blocks. Dropping closes it.
pub struct Microphone {
    input: mpsc::Sender<Input>,
    frames: UnboundedReceiver<Frame>,
}

impl Microphone {
    pub fn open() -> Self {
        // For tests without speaking. A release build always records the microphone.
        let file = cfg!(debug_assertions)
            .then(|| std::env::var_os("SONA_AUDIO_FILE"))
            .flatten();
        Self::start(file.map(PathBuf::from))
    }

    /// Plays the WAV file instead of recording, if there is one.
    fn start(file: Option<PathBuf>) -> Self {
        let (input, received) = mpsc::channel();
        let (sender, frames) = unbounded_channel();
        let callback = input.clone();
        std::thread::spawn(move || {
            let result = capture(file, callback, received, |frame| {
                let _ = sender.send(Ok(frame));
            });
            if let Err(e) = result {
                let _ = sender.send(Err(e));
            }
        });
        Self { input, frames }
    }

    /// None after `stop`, once everything recorded until then was delivered.
    pub async fn next(&mut self) -> Option<Frame> {
        self.frames.recv().await
    }

    pub fn stop(&self) {
        let _ = self.input.send(Input::Stop);
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture(
    file: Option<PathBuf>,
    input: mpsc::Sender<Input>,
    received: mpsc::Receiver<Input>,
    mut emit: impl FnMut(Vec<i16>),
) -> Result<(), Error> {
    let (mut converter, stream) = match file {
        Some(path) => (play(&path, input)?, None),
        None => {
            let (converter, stream) = listen(input)?;
            (converter, Some(stream))
        }
    };
    while let Ok(message) = received.recv() {
        match message {
            Input::Samples(samples) => converter.push(&samples, &mut emit),
            Input::Failed(e) => return Err(e),
            Input::Stop => break,
        }
    }
    drop(stream);
    for message in received.try_iter() {
        if let Input::Samples(samples) = message {
            converter.push(&samples, &mut emit);
        }
    }
    converter.finish(&mut emit);
    Ok(())
}

fn listen(input: mpsc::Sender<Input>) -> Result<(Converter, cpal::Stream), Error> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(ErrorKind::DeviceNotAvailable)?;
    // Windows records only in the format of the device, usually 48 kHz.
    let supported = device.default_input_config()?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let converter = Converter::new(config.sample_rate, config.channels);
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, input),
        SampleFormat::I16 => build::<i16>(&device, config, input),
        SampleFormat::I32 => build::<i32>(&device, config, input),
        SampleFormat::U8 => build::<u8>(&device, config, input),
        _ => Err(ErrorKind::UnsupportedConfig.into()),
    }?;
    stream.play()?;
    Ok((converter, stream))
}

/// Delivers the file as fast as someone would speak it, then stops the recording.
fn play(path: &Path, input: mpsc::Sender<Input>) -> Result<Converter, Error> {
    let (spec, samples) = read(path).map_err(|e| {
        let message = format!("SONA_AUDIO_FILE {}: {e}", path.display());
        Error::with_message(ErrorKind::InvalidInput, message)
    })?;
    let channels = usize::from(spec.channels);
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut played = 0;
        for block in samples.chunks((spec.sample_rate as usize / 50).max(1) * channels) {
            played += block.len() / channels;
            let due = Duration::from_secs_f64(played as f64 / f64::from(spec.sample_rate));
            std::thread::sleep(due.saturating_sub(start.elapsed()));
            // Fails once the recording was stopped.
            if input.send(Input::Samples(block.to_vec())).is_err() {
                return;
            }
        }
        let _ = input.send(Input::Stop);
    });
    Ok(Converter::new(spec.sample_rate, spec.channels))
}

fn read(path: &Path) -> hound::Result<(hound::WavSpec, Vec<f32>)> {
    let reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader.into_samples().collect::<hound::Result<_>>()?,
        hound::SampleFormat::Int => {
            let full = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
            let samples = reader.into_samples::<i32>();
            samples
                .map(|s| s.map(|s| s as f32 / full))
                .collect::<hound::Result<_>>()?
        }
    };
    Ok((spec, samples))
}

fn build<T: SizedSample>(
    device: &cpal::Device,
    config: StreamConfig,
    input: mpsc::Sender<Input>,
) -> Result<cpal::Stream, Error>
where
    f32: FromSample<T>,
{
    let errors = input.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let samples = data.iter().map(|s| f32::from_sample(*s)).collect();
            let _ = input.send(Input::Samples(samples));
        },
        move |e| {
            // The stream keeps running after these.
            if !matches!(
                e.kind(),
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied | ErrorKind::Xrun
            ) {
                let _ = errors.send(Input::Failed(e));
            }
        },
        None,
    )
}

/// Loudness from 0 to 1. Speech without gain control lies roughly between -55 and -15 dBFS.
pub fn level(samples: &[i16]) -> f32 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
    let rms = (sum / samples.len().max(1) as f64).sqrt() / 32768.0;
    ((20.0 * rms.log10() + 55.0) / 40.0).clamp(0.0, 1.0) as f32
}

/// Room noise stays below this level.
const VOICE: f32 = 0.15;

/// Measures how long nobody has spoken, in recorded samples.
#[derive(Default)]
pub struct Silence(usize);

impl Silence {
    pub const LIMIT_SECONDS: usize = 60;

    /// True if the frames contain speech.
    pub fn push(&mut self, level: f32, samples: usize) -> bool {
        let voice = level > VOICE;
        self.0 = if voice { 0 } else { self.0 + samples };
        voice
    }

    /// Recognized words count as speech, however quiet they were.
    pub fn reset(&mut self) {
        self.0 = 0;
    }

    pub fn too_long(&self) -> bool {
        self.0 >= Self::LIMIT_SECONDS * SAMPLE_RATE
    }
}

/// Zero crossings of the filter on each side. More means a steeper edge.
const CROSSINGS: f64 = 16.0;

/// Mixes the channels and resamples with a windowed sinc low-pass filter.
struct Converter {
    channels: usize,
    /// Output and input rate without their common divisor.
    up: usize,
    down: usize,
    /// One filter of `width` taps for each position between two input samples.
    filters: Vec<Vec<f32>>,
    width: usize,
    samples: Vec<f32>,
    phase: usize,
    frame: Vec<i16>,
}

impl Converter {
    fn new(rate: u32, channels: u16) -> Self {
        let rate = rate as usize;
        let (mut divisor, mut rest) = (rate, SAMPLE_RATE);
        while rest != 0 {
            (divisor, rest) = (rest, divisor % rest);
        }
        let (up, down) = (SAMPLE_RATE / divisor, rate / divisor);
        // Twice the cutoff frequency, relative to the input rate.
        let cutoff = 0.9 * (SAMPLE_RATE as f64 / rate as f64).min(1.0);
        let half = (CROSSINGS / cutoff).ceil() as usize;
        let filters = (0..up)
            .map(|phase| {
                let position = (half - 1) as f64 + phase as f64 / up as f64;
                let taps: Vec<f64> = (0..2 * half)
                    .map(|i| tap(i as f64 - position, cutoff, half as f64))
                    .collect();
                let sum: f64 = taps.iter().sum();
                taps.iter().map(|t| (t / sum) as f32).collect()
            })
            .collect();
        Self {
            channels: channels.into(),
            up,
            down,
            filters,
            width: 2 * half,
            samples: vec![0.0; half - 1],
            phase: 0,
            frame: Vec::with_capacity(FRAME_SAMPLES),
        }
    }

    fn push(&mut self, interleaved: &[f32], emit: &mut impl FnMut(Vec<i16>)) {
        let mono = interleaved
            .chunks_exact(self.channels)
            .map(|c| c.iter().sum::<f32>() / self.channels as f32);
        self.samples.extend(mono);
        let mut start = 0;
        while let Some(window) = self.samples.get(start..start + self.width) {
            let filter = &self.filters[self.phase];
            let sample: f32 = window.iter().zip(filter).map(|(s, t)| s * t).sum();
            self.frame.push(i16::from_sample(sample.clamp(-1.0, 1.0)));
            if self.frame.len() == FRAME_SAMPLES {
                emit(std::mem::replace(
                    &mut self.frame,
                    Vec::with_capacity(FRAME_SAMPLES),
                ));
            }
            self.phase += self.down;
            start += self.phase / self.up;
            self.phase %= self.up;
        }
        self.samples.drain(..start);
    }

    /// Delivers what the filter still holds, with a shorter last frame.
    fn finish(mut self, emit: &mut impl FnMut(Vec<i16>)) {
        let silence = vec![0.0; self.width / 2 * self.channels];
        self.push(&silence, emit);
        if !self.frame.is_empty() {
            emit(self.frame);
        }
    }
}

fn tap(distance: f64, cutoff: f64, half: f64) -> f64 {
    use std::f64::consts::PI;
    if distance.abs() >= half {
        return 0.0;
    }
    let x = PI * distance * cutoff;
    let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
    sinc * (0.5 + 0.5 * (PI * distance / half).cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second of a tone on all channels, delivered in uneven blocks.
    fn convert(rate: u32, channels: u16, hertz: f64) -> Vec<Vec<i16>> {
        let input: Vec<f32> = (0..rate)
            .flat_map(|i| {
                let t = f64::from(i) / f64::from(rate);
                let s = (std::f64::consts::TAU * hertz * t).sin() as f32 / 2.0;
                std::iter::repeat_n(s, channels.into())
            })
            .collect();
        let mut frames = Vec::new();
        let mut converter = Converter::new(rate, channels);
        for block in input.chunks(441 * usize::from(channels)) {
            converter.push(block, &mut |f| frames.push(f));
        }
        converter.finish(&mut |f| frames.push(f));
        frames
    }

    fn loudness(frames: &[Vec<i16>]) -> f64 {
        let all = frames.concat();
        let sum: f64 = all.iter().map(|s| f64::from(*s).powi(2)).sum();
        (sum / all.len() as f64).sqrt() / 32768.0
    }

    #[test]
    fn speech_keeps_its_length_and_level() {
        for (rate, channels) in [
            (48_000, 2),
            (44_100, 1),
            (44_100, 2),
            (16_000, 1),
            (8_000, 1),
        ] {
            let frames = convert(rate, channels, 1000.0);
            assert_eq!(frames.concat().len(), SAMPLE_RATE, "{rate} Hz");
            let level = loudness(&frames);
            assert!((level - 0.3535).abs() < 0.005, "{rate} Hz: {level}");
        }
    }

    #[test]
    fn a_tone_keeps_its_pitch() {
        for rate in [48_000, 44_100] {
            let all = convert(rate, 2, 1000.0).concat();
            for (i, s) in all.iter().enumerate().skip(100).take(15_800) {
                let t = i as f64 / SAMPLE_RATE as f64;
                let expected = (std::f64::consts::TAU * 1000.0 * t).sin() * 16384.0;
                assert!((f64::from(*s) - expected).abs() < 60.0, "{rate} Hz at {i}");
            }
        }
    }

    #[test]
    fn tones_above_the_new_range_do_not_fold_back() {
        for hertz in [9_000.0, 12_000.0, 15_000.0] {
            let level = loudness(&convert(48_000, 2, hertz));
            assert!(level < 0.004, "{hertz} Hz: {level}");
        }
    }

    #[test]
    fn frames_are_full_except_the_last() {
        let mut frames = Vec::new();
        let mut converter = Converter::new(48_000, 1);
        converter.push(&vec![0.1; 48 * 50], &mut |f| frames.push(f));
        converter.finish(&mut |f| frames.push(f));
        let sizes: Vec<_> = frames.iter().map(Vec::len).collect();
        assert_eq!(sizes, [320, 320, 160]);
    }

    #[test]
    fn level_spans_silence_to_loud_speech() {
        assert_eq!(level(&[]), 0.0);
        assert_eq!(level(&[0; FRAME_SAMPLES]), 0.0);
        assert!((level(&[583; FRAME_SAMPLES]) - 0.5).abs() < 0.01); // -35 dBFS
        assert_eq!(level(&[i16::MIN; FRAME_SAMPLES]), 1.0);
    }

    #[test]
    fn silence_counts_only_without_speech() {
        let mut silence = Silence::default();
        let almost = Silence::LIMIT_SECONDS * SAMPLE_RATE - 1;
        assert!(!silence.push(0.1, almost));
        assert!(!silence.too_long());
        assert!(silence.push(0.5, 1), "speech starts over");
        silence.push(0.0, almost);
        silence.reset();
        silence.push(0.0, almost);
        assert!(!silence.too_long());
        silence.push(0.0, 1);
        assert!(silence.too_long());
    }

    /// One second of a constant level in stereo.
    fn wav(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("sona-{}-{name}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..2 * spec.sample_rate {
            writer.write_sample(8192_i16).unwrap();
        }
        writer.finalize().unwrap();
        path
    }

    #[tokio::test]
    async fn a_file_plays_in_real_time_and_stops_by_itself() {
        let path = wav("whole");
        let start = Instant::now();
        let mut microphone = Microphone::start(Some(path.clone()));
        let mut all = Vec::new();
        while let Some(frame) = microphone.next().await {
            all.extend(frame.unwrap());
        }
        std::fs::remove_file(path).unwrap();
        assert!(start.elapsed() >= Duration::from_secs(1));
        assert_eq!(all.len(), SAMPLE_RATE);
        assert!((i32::from(all[SAMPLE_RATE / 2]) - 8192).abs() < 10);
    }

    #[tokio::test]
    async fn stop_ends_a_file_early() {
        let path = wav("stopped");
        let mut microphone = Microphone::start(Some(path.clone()));
        let mut length = microphone.next().await.unwrap().unwrap().len();
        microphone.stop();
        while let Some(frame) = microphone.next().await {
            length += frame.unwrap().len();
        }
        std::fs::remove_file(path).unwrap();
        assert!(length < SAMPLE_RATE);
    }

    #[tokio::test]
    async fn a_missing_file_does_not_fall_back_to_the_microphone() {
        let mut microphone = Microphone::start(Some("missing.wav".into()));
        assert!(microphone.next().await.unwrap().is_err());
        assert!(microphone.next().await.is_none());
    }

    #[test]
    fn no_audio_gives_no_frame() {
        Converter::new(48_000, 2).finish(&mut |_| panic!("unexpected frame"));
    }
}

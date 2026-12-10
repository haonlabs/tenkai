//! The UI click: the same short sine blip the React app synthesised in
//! `src/sound.ts`, rendered once per output format and replayed on demand.
//!
//! No asset and no mixer: one mono buffer, a cursor and a flag. The output
//! stream is opened on the first press and kept for the life of the process.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

/// Same gain as the WebAudio version: present but quiet.
const PEAK: f32 = 0.07;
const START_HZ: f32 = 1600.0;
const END_HZ: f32 = 900.0;
const GLIDE_S: f32 = 0.035;
const DURATION_S: f32 = 0.070;

static ENABLED: AtomicBool = AtomicBool::new(true);

thread_local! {
    static CLICK: RefCell<Option<Result<Click, String>>> = const { RefCell::new(None) };
}

/// Mirrors `setSoundOn` / `soundOn`; the toggle in the title bar will own this.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Play the blip. Silent when turned off or when no output device is usable,
/// because a missing click must never break a button.
pub fn tick() {
    if !enabled() {
        return;
    }
    CLICK.with(|slot| {
        let mut slot = slot.borrow_mut();
        let click = slot.get_or_insert_with(|| {
            let started = start();
            if let Err(e) = &started {
                log::warn!("click sound unavailable: {e}");
            }
            started
        });
        if let Ok(click) = click {
            click.play();
        }
    });
}

struct Click {
    _stream: cpal::Stream,
    voice: Arc<Voice>,
}

impl Click {
    fn play(&self) {
        self.voice.restart();
    }
}

/// Atomics keep the audio callback lock-free: it only reads the cursor.
struct Voice {
    samples: Vec<f32>,
    cursor: AtomicUsize,
    playing: AtomicBool,
    channels: usize,
}

impl Voice {
    fn new(sample_rate: u32, channels: usize) -> Self {
        Self {
            samples: click_buffer(sample_rate),
            cursor: AtomicUsize::new(0),
            playing: AtomicBool::new(false),
            channels,
        }
    }

    fn restart(&self) {
        self.cursor.store(0, Ordering::Relaxed);
        self.playing.store(true, Ordering::Release);
    }

    fn fill<T>(&self, out: &mut [T])
    where
        T: Sample + FromSample<f32>,
    {
        if !self.playing.load(Ordering::Acquire) {
            for sample in out {
                *sample = T::from_sample(0.0);
            }
            return;
        }
        let channels = self.channels.max(1);
        let mut cursor = self.cursor.load(Ordering::Relaxed);
        for frame in out.chunks_mut(channels) {
            let level = self.samples.get(cursor).copied().unwrap_or(0.0);
            if cursor < self.samples.len() {
                cursor += 1;
            } else {
                self.playing.store(false, Ordering::Release);
            }
            for sample in frame {
                *sample = T::from_sample(level);
            }
        }
        self.cursor.store(cursor, Ordering::Relaxed);
    }
}

/// The mono click at a given sample rate. Public so the shape can be tested
/// without touching an audio device.
pub fn click_buffer(sample_rate: u32) -> Vec<f32> {
    let rate = sample_rate.max(8_000) as f32;
    let len = (rate * DURATION_S).ceil() as usize;
    let mut samples = Vec::with_capacity(len);
    let mut phase = 0.0f64;
    for i in 0..len {
        let t = i as f32 / rate;
        let hz = if t < GLIDE_S {
            START_HZ * (END_HZ / START_HZ).powf(t / GLIDE_S)
        } else {
            END_HZ
        };
        let envelope = if t < 0.003 {
            // 0.0001 → peak over 3 ms
            0.0001 * (PEAK / 0.0001).powf(t / 0.003)
        } else if t < 0.060 {
            // peak → 0.0001 over 57 ms
            PEAK * (0.0001 / PEAK).powf((t - 0.003) / 0.057)
        } else {
            // final 1 ms of cosine-free fade so the stream never ends on a step
            0.0001 * (1.0 - (t - 0.060) / 0.010).max(0.0)
        };
        phase += std::f64::consts::TAU * hz as f64 / rate as f64;
        samples.push(phase.sin() as f32 * envelope);
    }
    samples
}

fn start() -> Result<Click, String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default output device".to_string())?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("no default output config: {e}"))?;
    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.config();
    let voice = Arc::new(Voice::new(config.sample_rate, config.channels as usize));

    let stream = match sample_format {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, voice.clone()),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, voice.clone()),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, voice.clone()),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, voice.clone()),
        other => Err(format!("unsupported output sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Click {
        _stream: stream,
        voice,
    })
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    voice: Arc<Voice>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            *config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| voice.fill(out),
            |e| log::warn!("click sound stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blip_is_quiet_short_and_fades_out() {
        let samples = click_buffer(48_000);
        assert!((samples.len() as f32 - 48_000.0 * DURATION_S).abs() <= 1.0);
        assert!(samples.iter().all(|s| s.is_finite()));
        let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.05 && peak <= PEAK + 0.001, "peak {peak}");
        assert!(samples[0].abs() < 0.001);
        assert!(samples[samples.len() - 1].abs() < 0.001);
    }

    #[test]
    fn every_common_rate_gets_the_same_duration() {
        for rate in [8_000, 44_100, 48_000, 96_000] {
            let len = click_buffer(rate).len();
            let expected = (rate as f32 * DURATION_S).ceil() as usize;
            assert_eq!(len, expected, "{rate} Hz");
        }
    }
}

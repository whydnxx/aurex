//! Listens to what the computer is playing, for the sound effect. Only loudness per band leaves
//! this file; the sound itself is never kept.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result};
use aurex_core::effect::BANDS;
use cpal::ErrorKind;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const WINDOW: usize = 2048;

struct Ring {
    samples: Vec<f32>,
    at: usize,
}

pub struct Listener {
    _stream: cpal::Stream,
    ring: Arc<Mutex<Ring>>,
    failed: Arc<AtomicBool>,
    rate: f32,
    level: [f32; BANDS],
    /// The recent peak of each band.
    peaks: [f32; BANDS],
}

/// Whether the stream is over. A skipped moment of sound is reported too, but it plays on.
fn serious(e: ErrorKind) -> bool {
    !matches!(e, ErrorKind::Xrun | ErrorKind::RealtimeDenied)
}

/// How strong each band is compared to its own recent peak, so high notes, which are always
/// quieter, move their lights as much as the bass does. Silence stays dark.
fn balance(now: &[f32; BANDS], peaks: &mut [f32; BANDS]) -> [f32; BANDS] {
    for (p, n) in peaks.iter_mut().zip(now) {
        *p = (*p * 0.995).max(*n);
    }
    // A band that is nearly empty must not blow its noise up to full height.
    let least = (peaks.iter().copied().fold(0.0, f32::max) * 0.06).max(0.002);
    std::array::from_fn(|i| (now[i] / peaks[i].max(least)).powf(0.8))
}

impl Listener {
    pub fn start() -> Result<Listener> {
        let device = cpal::default_host().default_output_device().context("there is no sound output")?;
        let config = device.default_output_config()?;
        let (channels, rate) = (config.channels() as usize, config.sample_rate() as f32);
        let ring = Arc::new(Mutex::new(Ring { samples: vec![0.0; WINDOW], at: 0 }));
        let failed = Arc::new(AtomicBool::new(false));
        let (r, f) = (ring.clone(), failed.clone());
        // On Windows, recording from an output device returns what it is playing.
        let stream = device.build_input_stream(
            config.config(),
            move |data: &[f32], _: &_| {
                let Ok(mut r) = r.lock() else { return };
                for frame in data.chunks(channels) {
                    let at = r.at;
                    r.samples[at] = frame.iter().sum::<f32>() / channels as f32;
                    r.at = (at + 1) % WINDOW;
                }
            },
            move |e| {
                if serious(e.kind()) {
                    log::warn!("sound stopped: {e}");
                    f.store(true, Ordering::Relaxed);
                }
            },
            None,
        )?;
        stream.play()?;
        Ok(Listener { _stream: stream, ring, failed, rate, level: [0.0; BANDS], peaks: [0.01; BANDS] })
    }

    /// True once the output went away, for example when headphones were plugged in.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Call about 30 times a second.
    pub fn bands(&mut self) -> [f32; BANDS] {
        let samples: Vec<f32> = {
            let r = self.ring.lock().unwrap_or_else(|e| e.into_inner());
            r.samples[r.at..].iter().chain(&r.samples[..r.at]).copied().collect()
        };
        let now = measure(&samples, self.rate);
        for (l, n) in self.level.iter_mut().zip(balance(&now, &mut self.peaks)) {
            *l = if n > *l { *l + (n - *l) * 0.7 } else { *l + (n - *l) * 0.22 };
        }
        self.level
    }
}

/// Strength of each band, low to high, evenly spaced by ear from 50 Hz to 12 kHz.
fn measure(samples: &[f32], rate: f32) -> [f32; BANDS] {
    std::array::from_fn(|b| {
        let f = 50.0 * (12000.0f32 / 50.0).powf(b as f32 / (BANDS - 1) as f32);
        // Goertzel: one frequency at a time is cheaper than a full transform for this few. Short
        // windows for high notes keep each band as wide as its spacing.
        let len = ((rate / f * 6.0) as usize).clamp(128, samples.len());
        let part = &samples[samples.len() - len..];
        let w = std::f32::consts::TAU * f / rate;
        let k = 2.0 * w.cos();
        let (mut a, mut b1) = (0.0f32, 0.0f32);
        for (i, s) in part.iter().enumerate() {
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
            (a, b1) = (s * hann + k * a - b1, a);
        }
        let power = (a * a + b1 * b1 - k * a * b1).max(0.0).sqrt() / len as f32 * 4.0;
        // Music has less energy up high; lift it so the right side of the desk moves too.
        power * (1.0 + 2.5 * f / 12000.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lands_in_its_band() {
        for (hz, near) in [(50.0, 0), (775.0, 11), (12000.0, 23)] {
            let s: Vec<f32> = (0..WINDOW).map(|i| (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin()).collect();
            let m = measure(&s, 48000.0);
            let top = (0..BANDS).max_by(|&a, &b| m[a].total_cmp(&m[b])).unwrap();
            assert!((top as i32 - near).abs() <= 1, "{hz} Hz landed in band {top}");
        }
        assert!(measure(&[0.0; WINDOW], 48000.0).iter().all(|&x| x == 0.0));
    }

    #[test]
    fn a_skipped_moment_does_not_end_the_listening() {
        assert!(!serious(ErrorKind::Xrun));
        assert!(serious(ErrorKind::DeviceNotAvailable) && serious(ErrorKind::DeviceChanged));
    }

    #[test]
    fn quiet_high_notes_count_as_much_as_bass() {
        let mut peaks = [0.0; BANDS];
        let mut now = [0.0; BANDS];
        (now[2], now[20]) = (0.5, 0.04);
        let b = balance(&now, &mut peaks);
        assert!(b[2] > 0.99 && b[20] > 0.99 && b[10] == 0.0);
        now[20] = 0.01;
        assert!(balance(&now, &mut peaks)[20] < 0.5);
        assert!(balance(&[0.0001; BANDS], &mut [0.0; BANDS]).iter().all(|&x| x < 0.12));
    }

    /// Prints what is heard for a few seconds. Only levels, never the sound.
    #[test]
    #[ignore = "needs sound playing on this computer"]
    fn hears_the_computer() {
        let d = cpal::default_host().default_output_device().unwrap();
        println!("output: {d}, {:?}", d.default_output_config());
        let mut l = Listener::start().unwrap();
        for i in 0..150 {
            std::thread::sleep(std::time::Duration::from_millis(33));
            let b = l.bands();
            assert!(!l.failed());
            if i % 10 == 0 {
                let peak = l.ring.lock().unwrap().samples.iter().fold(0.0f32, |a, x| a.max(x.abs()));
                println!("peak {peak:.4} failed {} {}", l.failed(), b.map(|x| format!("{:1.0}", x * 9.0)).join(" "));
            }
        }
    }
}

//! Tap health metrics, alignment and WAV writing for `bench-tap`.

use std::fs::File;
use std::io::{BufWriter, Write as _};
use std::path::Path;

const ACTIVE_FRAME: usize = 480;

#[derive(Debug)]
pub struct TapStats {
    frames: usize,
    peak: f32,
    clipped: usize,
    zero_runs: usize,
    longest_zero: usize,
    rms: f32,
}

impl std::fmt::Display for TapStats {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "frames={} peak={:.5} rms={:.5} clipped={} zero_runs(active)={} longest_zero={}",
            self.frames, self.peak, self.rms, self.clipped, self.zero_runs, self.longest_zero
        )
    }
}

pub fn analyze(samples: &[f32]) -> TapStats {
    let mut peak = 0.0f32;
    let mut sum = 0.0f64;
    let mut clipped = 0usize;
    let mut zero_runs = 0usize;
    let mut longest_zero = 0usize;
    let mut run = 0usize;
    let mut voiced = false;

    for (index, &sample) in samples.iter().enumerate() {
        let magnitude = sample.abs();
        peak = peak.max(magnitude);
        sum += (sample as f64) * (sample as f64);
        if magnitude >= 0.99 {
            clipped += 1;
        }
        if index % ACTIVE_FRAME == 0 {
            voiced = frame_rms(&samples[index..(index + ACTIVE_FRAME).min(samples.len())]) > 0.01;
        }
        if magnitude <= 1.0e-6 {
            run += 1;
            longest_zero = longest_zero.max(run);
            if voiced && run == 8 {
                zero_runs += 1;
            }
        } else {
            run = 0;
        }
    }

    let rms = if samples.is_empty() {
        0.0
    } else {
        (sum / samples.len() as f64).sqrt() as f32
    };
    TapStats {
        frames: samples.len(),
        peak,
        clipped,
        zero_runs,
        longest_zero,
        rms,
    }
}

fn frame_rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame
        .iter()
        .map(|&value| (value as f64) * (value as f64))
        .sum();
    (sum / frame.len() as f64).sqrt() as f32
}

pub fn difference(left: &[f32], right: &[f32]) -> (f32, f32) {
    let mut max_abs = 0.0f32;
    let mut sum = 0.0f64;
    for (&a, &b) in left.iter().zip(right.iter()) {
        let diff = (a - b).abs();
        max_abs = max_abs.max(diff);
        sum += (diff as f64) * (diff as f64);
    }
    let rms = if left.is_empty() {
        0.0
    } else {
        (sum / left.len() as f64).sqrt() as f32
    };
    (max_abs, rms)
}

pub fn align(
    reference: &[f32],
    observed: &[f32],
    max_lag: isize,
    window: usize,
) -> Option<(isize, f32)> {
    if reference.len() < window + max_lag as usize || observed.len() < window {
        return None;
    }
    let start = reference.len() / 4;
    let mut best = (0isize, f32::MIN);
    for lag in -max_lag..=max_lag {
        let observed_start = start as isize + lag;
        if observed_start < 0 || observed_start as usize + window > observed.len() {
            continue;
        }
        let mut dot = 0.0f64;
        let mut na = 0.0f64;
        let mut nb = 0.0f64;
        for index in 0..window {
            let a = reference[start + index] as f64;
            let b = observed[observed_start as usize + index] as f64;
            dot += a * b;
            na += a * a;
            nb += b * b;
        }
        if na <= 0.0 || nb <= 0.0 {
            continue;
        }
        let corr = (dot / (na.sqrt() * nb.sqrt())) as f32;
        if corr > best.1 {
            best = (lag, corr);
        }
    }
    Some(best)
}

pub fn residual_db(reference: &[f32], observed: &[f32], lag: isize, window: usize) -> f32 {
    let start = reference.len() / 4;
    let observed_start = start as isize + lag;
    if observed_start < 0 || observed_start as usize + window > observed.len() {
        return 0.0;
    }
    let mut error = 0.0f64;
    let mut signal = 0.0f64;
    for index in 0..window {
        let a = reference[start + index] as f64;
        let b = observed[observed_start as usize + index] as f64;
        error += (a - b) * (a - b);
        signal += a * a;
    }
    if signal <= 0.0 {
        return -120.0;
    }
    let ratio = (error / signal).max(1.0e-12);
    (10.0 * ratio.log10()) as f32
}

pub fn write_wav(path: &Path, rate: u32, samples: &[f32]) -> std::io::Result<()> {
    let data_len = samples.len().saturating_mul(2) as u32;
    let mut writer = BufWriter::new(File::create(path)?);
    writer.write_all(b"RIFF")?;
    writer.write_all(&(36 + data_len).to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16u32.to_le_bytes())?;
    writer.write_all(&1u16.to_le_bytes())?;
    writer.write_all(&1u16.to_le_bytes())?;
    writer.write_all(&rate.to_le_bytes())?;
    writer.write_all(&(rate.saturating_mul(2)).to_le_bytes())?;
    writer.write_all(&2u16.to_le_bytes())?;
    writer.write_all(&16u16.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&data_len.to_le_bytes())?;

    let mut bytes: Vec<u8> = Vec::with_capacity(8_192);
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
        if bytes.len() >= 8_192 {
            writer.write_all(&bytes)?;
            bytes.clear();
        }
    }
    writer.write_all(&bytes)?;
    writer.flush()
}

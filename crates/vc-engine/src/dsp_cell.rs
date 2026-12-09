//! Lock-free runtime DSP configuration shared with the processing thread.
//!
//! `DspConfig` carries floats and booleans; the control thread publishes each
//! field through its own relaxed atomic so the audio thread never takes a
//! mutex, allocates, or blocks.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use vc_protocol::dsp::DspConfig;

pub struct DspConfigCell {
    input_gain_bits: AtomicU32,
    output_gain_bits: AtomicU32,
    denoise: AtomicBool,
    walkie: AtomicBool,
    vad: AtomicBool,
    threshold_bits: AtomicU32,
    hangover_ms: AtomicU32,
    preroll_ms: AtomicU32,
}

impl DspConfigCell {
    pub fn new(config: DspConfig) -> Self {
        Self {
            input_gain_bits: AtomicU32::new(config.input_gain_db.to_bits()),
            output_gain_bits: AtomicU32::new(config.output_gain_db.to_bits()),
            denoise: AtomicBool::new(config.denoise_enabled),
            walkie: AtomicBool::new(config.walkie_talkie_enabled),
            vad: AtomicBool::new(config.vad_enabled),
            threshold_bits: AtomicU32::new(config.vad_prob_threshold.to_bits()),
            hangover_ms: AtomicU32::new(config.vad_hangover_ms),
            preroll_ms: AtomicU32::new(config.preroll_ms),
        }
    }

    pub fn store(&self, config: DspConfig) {
        self.input_gain_bits
            .store(config.input_gain_db.to_bits(), Ordering::Relaxed);
        self.output_gain_bits
            .store(config.output_gain_db.to_bits(), Ordering::Relaxed);
        self.denoise
            .store(config.denoise_enabled, Ordering::Relaxed);
        self.walkie
            .store(config.walkie_talkie_enabled, Ordering::Relaxed);
        self.vad.store(config.vad_enabled, Ordering::Relaxed);
        self.threshold_bits
            .store(config.vad_prob_threshold.to_bits(), Ordering::Relaxed);
        self.hangover_ms
            .store(config.vad_hangover_ms, Ordering::Relaxed);
        self.preroll_ms.store(config.preroll_ms, Ordering::Relaxed);
    }

    pub fn load(&self) -> DspConfig {
        DspConfig {
            input_gain_db: f32::from_bits(self.input_gain_bits.load(Ordering::Relaxed)),
            output_gain_db: f32::from_bits(self.output_gain_bits.load(Ordering::Relaxed)),
            denoise_enabled: self.denoise.load(Ordering::Relaxed),
            walkie_talkie_enabled: self.walkie.load(Ordering::Relaxed),
            vad_enabled: self.vad.load(Ordering::Relaxed),
            vad_prob_threshold: f32::from_bits(self.threshold_bits.load(Ordering::Relaxed)),
            vad_hangover_ms: self.hangover_ms.load(Ordering::Relaxed),
            preroll_ms: self.preroll_ms.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vc_protocol::dsp::DspConfig;

    #[test]
    fn round_trips_every_field() {
        let cell = DspConfigCell::new(DspConfig::default());
        let config = DspConfig {
            input_gain_db: -3.5,
            output_gain_db: 2.25,
            denoise_enabled: false,
            walkie_talkie_enabled: true,
            vad_enabled: false,
            vad_prob_threshold: 0.62,
            vad_hangover_ms: 350,
            preroll_ms: 60,
        };
        cell.store(config);
        assert_eq!(cell.load(), config);
    }
}

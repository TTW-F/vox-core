//! Preallocated 48 kHz <-> 16 kHz resampling wrapper for the inference lane.
//!
//! This module lives outside the marked real-time set: the rubato resampler
//! allocates its FFT scratch and overlap buffers at construction. The
//! constructed state is then reused per frame without any further allocation,
//! and the wrapper exposes fixed-size stack buffers only.

use crate::contract::{DSP_FRAME_SAMPLES, INFER_SAMPLE_RATE, INTERNAL_SAMPLE_RATE};
use crate::error::DspError;
use rubato::audioadapter_buffers::direct::SequentialSlice;
use rubato::{Fft, FixedSync, Resampler};

/// Samples produced by downsampling one 10 ms 48 kHz frame to 16 kHz.
pub const DOWN_FRAME_SAMPLES: usize =
    DSP_FRAME_SAMPLES * INFER_SAMPLE_RATE as usize / INTERNAL_SAMPLE_RATE as usize;

const CHANNELS: usize = 1;

/// Holds one 48->16 kHz and one 16->48 kHz rubato resampler, both sized for
/// mono frame-level chunks.
pub struct RateConverter {
    down: Fft<f32>,
    up: Fft<f32>,
}

impl RateConverter {
    /// Creates both resamplers with fixed chunk sizes:
    /// 480 samples @48 kHz <-> 160 samples @16 kHz.
    pub fn new() -> Result<Self, DspError> {
        let down = Fft::<f32>::new(
            INTERNAL_SAMPLE_RATE as usize,
            INFER_SAMPLE_RATE as usize,
            DSP_FRAME_SAMPLES,
            CHANNELS,
            FixedSync::Both,
        )?;
        let up = Fft::<f32>::new(
            INFER_SAMPLE_RATE as usize,
            INTERNAL_SAMPLE_RATE as usize,
            DOWN_FRAME_SAMPLES,
            CHANNELS,
            FixedSync::Both,
        )?;
        Ok(Self { down, up })
    }

    /// Downsamples one 48 kHz frame to a 16 kHz frame (160 samples).
    pub fn downsample_frame(
        &mut self,
        input: &[f32; DSP_FRAME_SAMPLES],
        output: &mut [f32; DOWN_FRAME_SAMPLES],
    ) -> Result<(), DspError> {
        let input_ad = SequentialSlice::new(input, CHANNELS, DSP_FRAME_SAMPLES)?;
        let mut output_ad = SequentialSlice::new_mut(output, CHANNELS, DOWN_FRAME_SAMPLES)?;
        let (_, written) = self
            .down
            .process_into_buffer(&input_ad, &mut output_ad, None)?;
        if written != DOWN_FRAME_SAMPLES {
            return Err(DspError::FrameCount {
                expected: DOWN_FRAME_SAMPLES,
                actual: written,
            });
        }
        Ok(())
    }

    /// Upsamples one 16 kHz frame (160 samples) back to 48 kHz (480 samples).
    pub fn upsample_frame(
        &mut self,
        input: &[f32; DOWN_FRAME_SAMPLES],
        output: &mut [f32; DSP_FRAME_SAMPLES],
    ) -> Result<(), DspError> {
        let input_ad = SequentialSlice::new(input, CHANNELS, DOWN_FRAME_SAMPLES)?;
        let mut output_ad = SequentialSlice::new_mut(output, CHANNELS, DSP_FRAME_SAMPLES)?;
        let (_, written) = self
            .up
            .process_into_buffer(&input_ad, &mut output_ad, None)?;
        if written != DSP_FRAME_SAMPLES {
            return Err(DspError::FrameCount {
                expected: DSP_FRAME_SAMPLES,
                actual: written,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{RateConverter, DOWN_FRAME_SAMPLES};
    use crate::contract::DSP_FRAME_SAMPLES;

    #[test]
    fn roundtrip_preserves_frame_length() {
        let mut converter = RateConverter::new().expect("resampler construction");
        let input: [f32; DSP_FRAME_SAMPLES] =
            core::array::from_fn(|i| (i as f32 * 0.001).sin() * 0.2);
        let mut low = [0.0; DOWN_FRAME_SAMPLES];
        let mut back = [0.0; DSP_FRAME_SAMPLES];
        converter
            .downsample_frame(&input, &mut low)
            .expect("downsample");
        assert_eq!(low.len(), 160);
        converter.upsample_frame(&low, &mut back).expect("upsample");
        assert_eq!(back.len(), DSP_FRAME_SAMPLES);
    }

    #[test]
    fn silence_roundtrips_to_near_zero() {
        let mut converter = RateConverter::new().expect("resampler construction");
        let mut low = [0.0; DOWN_FRAME_SAMPLES];
        let mut back = [0.0; DSP_FRAME_SAMPLES];
        converter
            .downsample_frame(&[0.0; DSP_FRAME_SAMPLES], &mut low)
            .expect("downsample");
        converter.upsample_frame(&low, &mut back).expect("upsample");
        let peak = back.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
        assert!(peak < 1e-4, "resampler silence leakage: {peak}");
    }
}

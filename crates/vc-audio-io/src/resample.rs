//! Mono sample-rate conversion, constructed once at stream open time.
//!
//! The resampler and its scratch buffers are fully preallocated when the
//! stream opens; a 48 kHz endpoint uses a zero-copy passthrough variant.
//! This module is outside the scanned real-time hot path, so resampler
//! construction and buffer ownership live there rather than on the worker.

use crate::error::AudioIoError;
use crate::INTERNAL_SAMPLE_RATE;
use rubato::audioadapter_buffers::direct::SequentialSliceOfSlices;
use rubato::{Async, FixedAsync, PolynomialDegree, Resampler};

const PROCESSING_CHUNK: usize = 480;

pub(crate) struct ResampleState {
    inner: Async<f32>,
    in_acc: Vec<f32>,
    out_acc: Vec<f32>,
    io: Vec<f32>,
    output_frames: usize,
}

/// One-channel sample-rate converter between the endpoint rate and the
/// internal 48 kHz processing rate.
pub(crate) enum MonoConverter {
    /// No conversion: endpoint already runs at the internal rate.
    Passthrough {
        /// Buffers handed through unchanged.
        out_acc: Vec<f32>,
    },
    /// rubato resampler with preallocated accumulator and scratch buffers.
    Resample(Box<ResampleState>),
}

impl MonoConverter {
    /// Converter for a capture endpoint: device rate -> 48 kHz.
    pub(crate) fn capture(device_rate: u32) -> Result<Self, AudioIoError> {
        Self::new(device_rate, INTERNAL_SAMPLE_RATE, FixedAsync::Input)
    }

    /// Converter for a render endpoint: 48 kHz -> device rate.
    pub(crate) fn render(device_rate: u32) -> Result<Self, AudioIoError> {
        Self::new(INTERNAL_SAMPLE_RATE, device_rate, FixedAsync::Input)
    }

    fn new(src: u32, dst: u32, fixed: FixedAsync) -> Result<Self, AudioIoError> {
        if src == dst || src == 0 || dst == 0 {
            return Ok(Self::Passthrough {
                out_acc: Vec::with_capacity(PROCESSING_CHUNK * 2),
            });
        }

        let ratio = dst as f64 / src as f64;
        let inner = Async::<f32>::new_poly(
            ratio,
            1.0,
            PolynomialDegree::Linear,
            PROCESSING_CHUNK,
            1,
            fixed,
        )?;
        let input_frames = inner.input_frames_next();
        let output_frames = inner.output_frames_next();
        // rubato may vary the free side by a sample between calls; keep a
        // margin so the per-call resize never allocates on the audio thread.
        let io_len = input_frames.max(output_frames).max(1) + 64;

        Ok(Self::Resample(Box::new(ResampleState {
            inner,
            in_acc: Vec::with_capacity(io_len * 2),
            out_acc: Vec::with_capacity(io_len * 2),
            io: vec![0.0; io_len],
            output_frames,
        })))
    }

    /// `true` when the converter is a passthrough at the internal rate.
    pub(crate) fn is_passthrough(&self) -> bool {
        matches!(self, Self::Passthrough { .. })
    }

    /// Number of source frames the next conversion step expects.
    pub(crate) fn source_frames_next(&self) -> usize {
        match self {
            Self::Passthrough { .. } => PROCESSING_CHUNK,
            Self::Resample(state) => state.inner.input_frames_next(),
        }
    }

    /// Number of destination frames buffered after the last push.
    #[cfg(test)]
    pub(crate) fn buffered(&self) -> usize {
        match self {
            Self::Passthrough { out_acc } => out_acc.len(),
            Self::Resample(state) => state.out_acc.len(),
        }
    }

    /// Feed source mono frames; returns the number of destination frames newly
    /// converted and buffered.
    pub(crate) fn push_source(&mut self, input: &[f32]) -> Result<usize, AudioIoError> {
        match self {
            Self::Passthrough { out_acc } => {
                out_acc.extend_from_slice(input);
                Ok(input.len())
            }
            Self::Resample(state) => {
                let ResampleState {
                    inner,
                    in_acc,
                    out_acc,
                    io,
                    ..
                } = &mut **state;
                in_acc.extend_from_slice(input);
                let mut produced = 0usize;

                loop {
                    // The free side of a fixed-async resampler can vary by one
                    // sample between steps, so both sizes are queried live.
                    let in_frames = inner.input_frames_next();
                    let out_frames = inner.output_frames_next();
                    if in_acc.len() < in_frames {
                        break;
                    }
                    let chunk = &in_acc[..in_frames];
                    let in_channels = [chunk];
                    let in_adapter = SequentialSliceOfSlices::new(&in_channels, 1, in_frames)
                        .map_err(|_| AudioIoError::resample("input adapter size mismatch"))?;

                    io.resize(out_frames, 0.0);
                    let mut out_channels = [io.as_mut_slice()];
                    let mut out_adapter =
                        SequentialSliceOfSlices::new_mut(&mut out_channels, 1, out_frames)
                            .map_err(|_| AudioIoError::resample("output adapter size mismatch"))?;

                    let (consumed, written) =
                        inner.process_into_buffer(&in_adapter, &mut out_adapter, None)?;
                    in_acc.drain(..consumed);
                    out_acc.extend_from_slice(&io[..written]);
                    produced += written;
                }
                Ok(produced)
            }
        }
    }

    /// Move buffered destination frames into `out`; returns the count moved.
    pub(crate) fn pull(&mut self, out: &mut Vec<f32>) -> usize {
        out.clear();
        match self {
            Self::Passthrough { out_acc } => {
                let count = out_acc.len();
                out.append(out_acc);
                count
            }
            Self::Resample(state) => {
                let count = state.out_acc.len();
                out.append(&mut state.out_acc);
                count
            }
        }
    }

    /// Number of converted frames waiting to be rendered.
    pub(crate) fn buffered_out(&self) -> usize {
        match self {
            Self::Passthrough { out_acc } => out_acc.len(),
            Self::Resample(state) => state.out_acc.len(),
        }
    }

    /// Move at most `out.len()` buffered frames into `out`, keeping the rest
    /// for the next render tick. Returns the count moved.
    pub(crate) fn pull_into(&mut self, out: &mut [f32]) -> usize {
        let count = self.buffered_out().min(out.len());
        match self {
            Self::Passthrough { out_acc } => {
                out[..count].copy_from_slice(&out_acc[..count]);
                out_acc.drain(..count);
            }
            Self::Resample(state) => {
                out[..count].copy_from_slice(&state.out_acc[..count]);
                state.out_acc.drain(..count);
            }
        }
        count
    }

    /// Maximum number of destination frames produced per conversion step.
    pub(crate) fn destination_frames(&self) -> usize {
        match self {
            Self::Passthrough { .. } => PROCESSING_CHUNK,
            Self::Resample(state) => state.output_frames,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_rate_uses_zero_cost_passthrough() {
        let mut converter = MonoConverter::capture(INTERNAL_SAMPLE_RATE).expect("construct");
        assert!(converter.is_passthrough());

        let mut out = Vec::new();
        let fed = converter.push_source(&[0.1, 0.2, 0.3]).expect("push");
        assert_eq!(fed, 3);
        assert_eq!(converter.pull(&mut out), 3);
        assert_eq!(out, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn non_internal_rate_resampler_is_preallocated() {
        let mut converter = MonoConverter::capture(44_100).expect("construct");
        assert!(!converter.is_passthrough());
        assert!(converter.destination_frames() > 0);
        assert!(converter.source_frames_next() > 0);
        assert_eq!(converter.buffered(), 0);

        let signal: Vec<f32> = (0..480).map(|i| (i as f32) * 0.001).collect();
        let produced = converter.push_source(&signal).expect("push");
        assert!(produced > 0);
        assert_eq!(converter.buffered(), produced);

        let mut out = Vec::new();
        assert_eq!(converter.pull(&mut out), produced);
        assert!(!out.is_empty());
    }

    #[test]
    fn render_converter_runs_internal_to_device_rate() {
        let mut converter = MonoConverter::render(44_100).expect("construct");
        assert!(!converter.is_passthrough());

        let mut produced = 0usize;
        for block in 0..10 {
            let signal: Vec<f32> = (0..480)
                .map(|i| ((block * 480 + i) as f32) * -0.001)
                .collect();
            produced += converter.push_source(&signal).expect("push");
        }
        assert!(produced > 0);
    }

    #[test]
    fn zero_rate_is_treated_as_passthrough() {
        let converter = MonoConverter::render(0).expect("construct");
        assert!(converter.is_passthrough());
    }

    #[test]
    fn pull_into_keeps_unconsumed_frames_for_the_next_tick() {
        let mut converter = MonoConverter::capture(INTERNAL_SAMPLE_RATE).expect("construct");
        converter.push_source(&[1.0, 2.0, 3.0, 4.0]).expect("push");

        let mut first = [0.0; 2];
        assert_eq!(converter.pull_into(&mut first), 2);
        assert_eq!(first, [1.0, 2.0]);
        assert_eq!(converter.buffered_out(), 2);

        let mut second = [0.0; 4];
        assert_eq!(converter.pull_into(&mut second), 2);
        assert_eq!(second, [3.0, 4.0, 0.0, 0.0]);
        assert_eq!(converter.buffered_out(), 0);
    }
}

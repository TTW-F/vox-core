//! Per-callback sample conversion and render-ring servicing.
//!
//! cpal hands the callback a dynamically typed `Data` buffer. These helpers
//! convert it to / from mono f32 without allocating, then reuse the established
//! resampler FIFO so a short device block never discards surplus frames.

use super::super::resample::MonoConverter;
use crate::rt_loop::{self, RtCounters};
use cpal::{Data, Sample, SampleFormat};
use rtrb::Consumer;

/// Pull at most `out.len()` mono frames from the render ring, resampling only
/// when the source FIFO really holds a full conversion chunk. Any shortfall is
/// zero-filled and counted as an underrun.
pub(super) fn fill_render_mono(
    converter: &mut MonoConverter,
    consumer: &mut Consumer<f32>,
    scratch: &mut [f32],
    out: &mut [f32],
    counters: &RtCounters,
) -> usize {
    out.fill(0.0);
    if out.is_empty() {
        return 0;
    }

    if converter.is_passthrough() {
        let gathered = rt_loop::pull_mono(consumer, out);
        if gathered < out.len() {
            counters.add_underruns((out.len() - gathered) as u64);
        }
        return gathered;
    }

    while converter.buffered_out() < out.len() {
        let needed = converter.source_frames_next();
        if needed == 0 || needed > scratch.len() || consumer.slots() < needed {
            break;
        }
        let gathered = rt_loop::pull_mono(consumer, &mut scratch[..needed]);
        if gathered != needed || converter.push_source(&scratch[..needed]).is_err() {
            break;
        }
    }

    let gathered = converter.pull_into(out);
    if gathered < out.len() {
        counters.add_underruns((out.len() - gathered) as u64);
    }
    gathered
}

/// Mix an interleaved device packet down to mono f32. Returns the number of
/// frames written. Unsupported sample formats yield zero frames.
pub(super) fn capture_to_mono(data: &Data, channels: usize, mono: &mut [f32]) -> usize {
    let channels = channels.max(1);
    let frames = (data.len() / channels).min(mono.len());
    match data.sample_format() {
        SampleFormat::F32 => {
            let packet = data.as_slice::<f32>().unwrap_or(&[]);
            rt_loop::mix_to_mono(packet, channels, mono)
        }
        SampleFormat::I16 => {
            let packet = data.as_slice::<i16>().unwrap_or(&[]);
            mono_from_i16(packet, channels, frames, mono)
        }
        SampleFormat::U16 => {
            let packet = data.as_slice::<u16>().unwrap_or(&[]);
            mono_from_u16(packet, channels, frames, mono)
        }
        _ => 0,
    }
}

fn mono_from_i16(packet: &[i16], channels: usize, frames: usize, mono: &mut [f32]) -> usize {
    for frame in 0..frames {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            sum += f32::from_sample(packet[frame * channels + channel]);
        }
        mono[frame] = sum / channels as f32;
    }
    frames
}

fn mono_from_u16(packet: &[u16], channels: usize, frames: usize, mono: &mut [f32]) -> usize {
    for frame in 0..frames {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            sum += f32::from_sample(packet[frame * channels + channel]);
        }
        mono[frame] = sum / channels as f32;
    }
    frames
}

/// Write mono f32 frames into an interleaved device packet. Missing frames are
/// rendered as digital silence. Returns the number of frames written.
pub(super) fn write_output(data: &mut Data, channels: usize, mono: &[f32]) -> usize {
    let channels = channels.max(1);
    let frames = (data.len() / channels).min(mono.len());
    match data.sample_format() {
        SampleFormat::F32 => {
            if let Some(packet) = data.as_slice_mut::<f32>() {
                packet.fill(0.0);
                return rt_loop::expand_mono(mono, channels, packet);
            }
            0
        }
        SampleFormat::I16 => {
            if let Some(packet) = data.as_slice_mut::<i16>() {
                write_i16(packet, channels, frames, mono)
            } else {
                0
            }
        }
        SampleFormat::U16 => {
            if let Some(packet) = data.as_slice_mut::<u16>() {
                write_u16(packet, channels, frames, mono)
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn write_i16(packet: &mut [i16], channels: usize, frames: usize, mono: &[f32]) -> usize {
    let total = packet.len() / channels;
    for frame in 0..total {
        let value = mono.get(frame).copied().unwrap_or(0.0);
        let sample = i16::from_sample(value);
        for channel in 0..channels {
            packet[frame * channels + channel] = sample;
        }
    }
    frames.min(total)
}

fn write_u16(packet: &mut [u16], channels: usize, frames: usize, mono: &[f32]) -> usize {
    let total = packet.len() / channels;
    for frame in 0..total {
        let value = mono.get(frame).copied().unwrap_or(0.0);
        let sample = u16::from_sample(value);
        for channel in 0..channels {
            packet[frame * channels + channel] = sample;
        }
    }
    frames.min(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    #[test]
    fn passthrough_render_keeps_every_sample_across_short_ticks() {
        let mut converter = MonoConverter::render(48_000).expect("converter");
        let counters = RtCounters::new();
        let (mut tx, mut rx) = RingBuffer::<f32>::new(4_800);
        let mut scratch = vec![0.0; converter.source_frames_next()];
        let mut out = [0.0; 128];

        let mut produced = 0usize;
        let mut consumed = 0usize;
        for _ in 0..2_000 {
            let target_lead = consumed + 960;
            while produced < target_lead {
                tx.push(produced as f32).expect("fill render ring");
                produced += 1;
            }
            let gathered =
                fill_render_mono(&mut converter, &mut rx, &mut scratch, &mut out, &counters);
            assert_eq!(gathered, out.len());
            for &sample in out.iter() {
                assert_eq!(sample, consumed as f32);
                consumed += 1;
            }
        }
        assert_eq!(counters.underruns(), 0);
    }

    #[test]
    fn resampler_render_holds_surplus_instead_of_dropping_it() {
        let mut converter = MonoConverter::render(44_100).expect("converter");
        let counters = RtCounters::new();
        let (mut tx, mut rx) = RingBuffer::<f32>::new(4_800);
        let needed = converter.source_frames_next();
        let mut scratch = vec![0.0; needed];
        let mut out = [0.0; 128];

        for tick in 0..2_000 {
            while tx.slots() >= needed {
                for _ in 0..needed {
                    tx.push(0.4).expect("fill render ring");
                }
            }
            fill_render_mono(&mut converter, &mut rx, &mut scratch, &mut out, &counters);
            if tick > 40 {
                for &sample in out.iter() {
                    assert!(
                        (sample - 0.4).abs() < 0.01,
                        "tick {tick} contains a gap or transient: {sample}"
                    );
                }
            }
        }
        assert_eq!(counters.underruns(), 0);
    }

    #[test]
    fn empty_render_ring_is_counted_as_underrun() {
        let mut converter = MonoConverter::render(48_000).expect("converter");
        let counters = RtCounters::new();
        let (_tx, mut rx) = RingBuffer::<f32>::new(64);
        let mut scratch = vec![0.0; converter.source_frames_next()];
        let mut out = [0.0; 32];

        assert_eq!(
            fill_render_mono(&mut converter, &mut rx, &mut scratch, &mut out, &counters),
            0
        );
        assert_eq!(counters.underruns(), 32);
        assert!(out.iter().all(|sample| *sample == 0.0));
    }
}

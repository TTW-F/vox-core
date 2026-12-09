//! Per-event WASAPI capture/render servicing.

use super::{Prepared, WorkerHalf};
use crate::resample::MonoConverter;
use crate::rt_loop::{self, RtCounters};
use crate::AudioIoError;
use rtrb::Consumer;
use std::ptr::null_mut;

pub(super) fn stream_tick(prepared: &mut Prepared) -> Result<(), AudioIoError> {
    if let Some(capture) = &prepared.capture {
        loop {
            let packet_frames = unsafe { capture.GetNextPacketSize()? };
            if packet_frames == 0 {
                break;
            }
            let mut data: *mut u8 = null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)? };

            let samples = frames as usize * prepared.channels;
            // SAFETY: GetBuffer owns `frames * channels` f32 samples until ReleaseBuffer.
            let packet = unsafe { std::slice::from_raw_parts(data as *const f32, samples) };
            let used = rt_loop::mix_to_mono(packet, prepared.channels, &mut prepared.mono_scratch);
            prepared
                .converter
                .push_source(&prepared.mono_scratch[..used])?;
            let converted = prepared.converter.pull(&mut prepared.queue_buf);

            if let WorkerHalf::Capture(producer) = &mut prepared.half {
                rt_loop::push_mono(
                    producer,
                    &prepared.queue_buf[..converted],
                    prepared.counters.as_ref(),
                );
            }
            unsafe { capture.ReleaseBuffer(frames)? };
        }
    } else if let Some(render) = &prepared.render {
        let padding = unsafe { prepared.client.GetCurrentPadding()? };
        // Keep a real cushion instead of filling every tick: the DSP thread
        // produces 480-sample bursts every 10 ms while a virtual device such as
        // Voicemeeter consumes 128-sample periods every 2.667 ms. Without this
        // cushion the ring is drained faster than it is filled and the render
        // path inserts periodic silence.
        let target_frames =
            (prepared.period_frames.saturating_mul(15) / 4).max(prepared.cushion_frames);
        if padding as usize >= target_frames {
            return Ok(());
        }
        let free = prepared.buffer_frames.saturating_sub(padding) as usize;
        let want = free.min(target_frames - padding as usize);
        if want == 0 {
            return Ok(());
        }

        if let WorkerHalf::Render(consumer) = &mut prepared.half {
            fill_render_mono(
                &mut prepared.converter,
                consumer,
                &mut prepared.render_src,
                &mut prepared.queue_buf[..want],
                prepared.counters.as_ref(),
            );
        }

        let out_samples = want * prepared.channels;
        let out_ptr = unsafe { render.GetBuffer(want as u32)? };
        // SAFETY: GetBuffer owns `want` frames of interleaved f32 output.
        let out = unsafe { std::slice::from_raw_parts_mut(out_ptr as *mut f32, out_samples) };
        out.fill(0.0);
        rt_loop::expand_mono(&prepared.queue_buf[..want], prepared.channels, out);
        unsafe { render.ReleaseBuffer(want as u32, 0)? };
    }
    Ok(())
}

/// Fills `out` with exactly `out.len()` mono frames from the render source.
///
/// Samples are consumed only as fast as this render tick needs them, and any
/// surplus already converted by a resampler stays in its FIFO for the next
/// tick. This is the guarantee that stops the old behaviour of pulling a full
/// 480-sample DSP frame, writing a shorter device block, and discarding the
/// rest.
fn fill_render_mono(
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
        if gathered == 0 {
            counters.add_underruns(out.len() as u64);
        }
        return gathered;
    }

    // A resampler consumes a fixed source chunk. Only pull when the ring really
    // holds that many frames, otherwise leave the remainder in place and let
    // this tick play silence instead of splicing zeros into the waveform.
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
}

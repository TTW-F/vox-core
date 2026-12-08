//! Per-event WASAPI capture/render servicing.

use super::{Prepared, WorkerHalf};
use crate::rt_loop;
use crate::AudioIoError;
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
        let free = prepared.buffer_frames.saturating_sub(padding) as usize;
        // Drain one engine period per event instead of the entire free WASAPI
        // buffer; filling 100 ms of buffer in one tick would add that much latency.
        let frames = free.min(prepared.period_frames);
        if frames == 0 {
            return Ok(());
        }

        let needed = if prepared.converter.is_passthrough() {
            frames.min(prepared.render_src.len())
        } else {
            prepared.converter.source_frames_next()
        };
        let source_len = needed.min(prepared.render_src.len());
        let gathered = if let WorkerHalf::Render(consumer) = &mut prepared.half {
            rt_loop::pull_mono(consumer, &mut prepared.render_src[..source_len])
        } else {
            0
        };
        if gathered < needed {
            prepared
                .counters
                .as_ref()
                .add_underruns((needed - gathered) as u64);
            for sample in &mut prepared.render_src[gathered..needed] {
                *sample = 0.0;
            }
        }
        prepared
            .converter
            .push_source(&prepared.render_src[..needed])?;
        let converted = prepared.converter.pull(&mut prepared.queue_buf);

        let out_samples = frames * prepared.channels;
        let out_ptr = unsafe { render.GetBuffer(frames as u32)? };
        // SAFETY: GetBuffer owns `frames` frames of interleaved f32 output.
        let out = unsafe { std::slice::from_raw_parts_mut(out_ptr as *mut f32, out_samples) };
        out.fill(0.0);
        let mono_frames = converted.min(frames);
        rt_loop::expand_mono(&prepared.queue_buf[..mono_frames], prepared.channels, out);
        unsafe { render.ReleaseBuffer(frames as u32, 0)? };
    }
    Ok(())
}

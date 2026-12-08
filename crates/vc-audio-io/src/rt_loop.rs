// @rt-hot-path
//! Lock-free capture / render helpers operating on preallocated ring halves.
//!
//! Scanned by `scripts/gate.ps1`: the region above the test module must contain
//! no heap construction, locking, printing or formatting. All scratch buffers
//! are owned by the stream and passed in as slices.

use rtrb::{Consumer, Producer};
use std::sync::atomic::{AtomicU64, Ordering};

/// Frame counters updated with relaxed atomics; no locking, no blocking.
#[derive(Debug, Default)]
pub struct RtCounters {
    overruns: AtomicU64,
    underruns: AtomicU64,
}

impl RtCounters {
    /// Zeroed counters for a freshly opened stream.
    pub const fn new() -> Self {
        Self {
            overruns: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
        }
    }

    /// Add `n` frames dropped because the capture ring was full.
    #[inline]
    pub fn add_overruns(&self, n: u64) {
        self.overruns.fetch_add(n, Ordering::Relaxed);
    }

    /// Add `n` frames padded with silence because the render ring was empty.
    #[inline]
    pub fn add_underruns(&self, n: u64) {
        self.underruns.fetch_add(n, Ordering::Relaxed);
    }

    /// Frames dropped on the capture side so far.
    #[inline]
    pub fn overruns(&self) -> u64 {
        self.overruns.load(Ordering::Relaxed)
    }

    /// Frames padded with silence on the render side so far.
    #[inline]
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    /// Clears both counters after an explicit warm-up window.
    #[inline]
    pub fn reset(&self) {
        self.overruns.store(0, Ordering::Relaxed);
        self.underruns.store(0, Ordering::Relaxed);
    }
}

/// Mix an interleaved `channels`-channel packet down to mono.
///
/// Returns the number of mono frames written into `mono`. The caller guarantees
/// `mono` outlives the call; no allocation or locking happens here.
#[inline]
pub fn mix_to_mono(packet: &[f32], channels: usize, mono: &mut [f32]) -> usize {
    let channels = channels.max(1);
    let frames = (packet.len() / channels).min(mono.len());

    for frame in 0..frames {
        let mut sum = 0.0;
        for channel in 0..channels {
            sum += packet[frame * channels + channel];
        }
        mono[frame] = sum / channels as f32;
    }
    frames
}

/// Push mono frames into the producer. Frames that do not fit are dropped and
/// counted as overruns; the producer is never blocked on.
pub fn push_mono(producer: &mut Producer<f32>, mono: &[f32], counters: &RtCounters) {
    let mut dropped = 0u64;
    for &sample in mono {
        if producer.push(sample).is_err() {
            dropped += 1;
        }
    }
    if dropped > 0 {
        counters.add_overruns(dropped);
    }
}

/// Pop up to `dst.len()` mono frames from the consumer. Returns the number of
/// frames actually popped; the caller zero-fills the remainder and counts the
/// missing frames as underruns.
#[inline]
pub fn pull_mono(consumer: &mut Consumer<f32>, dst: &mut [f32]) -> usize {
    let mut popped = 0usize;
    for slot in dst.iter_mut() {
        match consumer.pop() {
            Ok(sample) => {
                *slot = sample;
                popped += 1;
            }
            Err(_) => break,
        }
    }
    popped
}

/// Expand mono frames into an interleaved `channels`-channel output buffer.
/// Returns the number of mono frames expanded.
#[inline]
pub fn expand_mono(mono: &[f32], channels: usize, out: &mut [f32]) -> usize {
    let channels = channels.max(1);
    let frames = (mono.len()).min(out.len() / channels);

    for frame in 0..frames {
        for channel in 0..channels {
            out[frame * channels + channel] = mono[frame];
        }
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_stereo_to_mono_averages_channels() {
        let packet = [1.0_f32, 3.0, 2.0, 4.0];
        let mut mono = [0.0; 2];
        let frames = mix_to_mono(&packet, 2, &mut mono);
        assert_eq!(frames, 2);
        assert_eq!(mono, [2.0, 3.0]);
    }

    #[test]
    fn mix_mono_is_identity_and_respects_scratch_length() {
        let packet = [0.25, 0.5, 0.75];
        let mut mono = [0.0; 2];
        let frames = mix_to_mono(&packet, 1, &mut mono);
        assert_eq!(frames, 2);
        assert_eq!(mono, [0.25, 0.5]);
    }

    #[test]
    fn push_full_queue_counts_overruns_without_blocking() {
        let counters = RtCounters::new();
        let (mut producer, _consumer) = rtrb::RingBuffer::<f32>::new(2);

        push_mono(&mut producer, &[1.0, 2.0, 3.0, 4.0], &counters);

        assert_eq!(counters.overruns(), 2);
        assert!(!producer.is_abandoned());
    }

    #[test]
    fn pull_empty_consumer_returns_zero() {
        let (_producer, mut consumer) = rtrb::RingBuffer::<f32>::new(4);
        let mut dst = [0.0; 4];
        assert_eq!(pull_mono(&mut consumer, &mut dst), 0);
    }

    #[test]
    fn expand_duplicates_mono_across_channels() {
        let mono = [0.5, -0.25];
        let mut out = vec![0.0; 6];
        let frames = expand_mono(&mono, 3, &mut out);
        assert_eq!(frames, 2);
        assert_eq!(out, [0.5, 0.5, 0.5, -0.25, -0.25, -0.25]);
    }

    #[test]
    fn counters_accumulate_across_calls() {
        let counters = RtCounters::new();
        counters.add_overruns(3);
        counters.add_underruns(5);
        counters.add_overruns(2);
        assert_eq!(counters.overruns(), 5);
        assert_eq!(counters.underruns(), 5);
    }
}

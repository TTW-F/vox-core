// @rt-hot-path
//! VAD gate: RNNoise probability + energy decision, hangover state machine,
//! and the preallocated 40 ms pre-roll ring buffer that prevents word-start
//! clipping.

use crate::{VadState, DSP_FRAME_SAMPLES, PREROLL_FRAMES_48K};

/// Pre-roll window: 40 ms at 48 kHz = 4 frames × 480 samples.
pub const PREROLL_SAMPLES: usize = PREROLL_FRAMES_48K * DSP_FRAME_SAMPLES;

/// Energy floor below which quiet noise cannot trigger speech on its own.
const ENERGY_THRESHOLD: f32 = 0.012;

/// Frame duration in milliseconds, used to size the hangover counter.
const FRAME_MS: u32 = 10;

/// Outcome of one gate decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateOutput {
    /// Current VAD state.
    pub state: VadState,
    /// The inference path may sleep while this is set.
    pub sleeping: bool,
    /// This frame is the first speech frame after a silent period; the
    /// buffered pre-roll must be drained before this frame is sent onward.
    pub onset: bool,
}

/// Preallocated VAD state machine and pre-roll ring.
#[derive(Debug)]
pub struct VadGate {
    ring: [f32; PREROLL_SAMPLES],
    head: usize,
    count: usize,
    snapshot: [f32; PREROLL_SAMPLES],
    snapshot_len: usize,
    snapshot_ready: bool,
    state: VadState,
    silence_frames: u32,
    hangover_frames: u32,
    prob_threshold: f32,
}

impl VadGate {
    /// Gate starts in `Silence` with a 200 ms hangover (20 frames).
    pub const fn new() -> Self {
        Self {
            ring: [0.0; PREROLL_SAMPLES],
            head: 0,
            count: 0,
            snapshot: [0.0; PREROLL_SAMPLES],
            snapshot_len: 0,
            snapshot_ready: false,
            state: VadState::Silence,
            silence_frames: 0,
            hangover_frames: 20,
            prob_threshold: 0.45,
        }
    }

    /// Updates the RNNoise speech-probability threshold from the config.
    pub fn set_prob_threshold(&mut self, threshold: f32) {
        self.prob_threshold = threshold.clamp(0.0, 1.0);
    }

    /// Updates the hangover length from the runtime configuration.
    pub fn set_hangover_ms(&mut self, hangover_ms: u32) {
        let frames = hangover_ms / FRAME_MS;
        self.hangover_frames = frames.max(1);
    }

    /// Runs the decision for one frame.
    ///
    /// `speech_prob` is RNNoise's probability; `enabled` follows the VAD
    /// toggle. When VAD is disabled the gate reports continuous speech and
    /// never sleeps.
    pub fn process(
        &mut self,
        frame: &[f32; DSP_FRAME_SAMPLES],
        speech_prob: f32,
        enabled: bool,
    ) -> GateOutput {
        if !enabled {
            self.state = VadState::Speech;
            self.silence_frames = 0;
            self.record(frame);
            return GateOutput {
                state: VadState::Speech,
                sleeping: false,
                onset: false,
            };
        }

        let energy = frame_rms(frame);
        let active = speech_prob >= self.prob_threshold || energy >= ENERGY_THRESHOLD;
        let mut onset = false;
        let mut sleeping = false;

        match self.state {
            VadState::Silence => {
                if active {
                    // Freeze the pre-roll snapshot before the onset frame is
                    // committed to the ring, so the snapshot excludes it.
                    self.freeze_snapshot();
                    self.state = VadState::Speech;
                    onset = true;
                } else {
                    sleeping = true;
                }
            }
            VadState::Speech => {
                if !active {
                    self.state = VadState::Hangover;
                    self.silence_frames = 1;
                }
            }
            VadState::Hangover => {
                if active {
                    self.state = VadState::Speech;
                    self.silence_frames = 0;
                } else {
                    self.silence_frames += 1;
                    if self.silence_frames >= self.hangover_frames {
                        self.state = VadState::Silence;
                        sleeping = true;
                    }
                }
            }
        }

        // Record after the decision so the pre-roll holds only audio that
        // preceded the onset frame.
        self.record(frame);

        GateOutput {
            state: self.state,
            sleeping,
            onset,
        }
    }

    /// Copies the buffered pre-roll window in chronological order.
    /// Returns the number of valid samples written.
    pub fn drain_preroll(&mut self, out: &mut [f32; PREROLL_SAMPLES]) -> usize {
        if !self.snapshot_ready {
            return 0;
        }
        let len = self.snapshot_len;
        out[..len].copy_from_slice(&self.snapshot[..len]);
        self.snapshot_ready = false;
        len
    }

    /// Current VAD state.
    pub fn state(&self) -> VadState {
        self.state
    }

    /// True once the chain has returned to `Silence` after the hangover.
    pub fn is_sleeping(&self) -> bool {
        self.state == VadState::Silence
    }

    fn freeze_snapshot(&mut self) {
        let count = self.count;
        if count == 0 {
            self.snapshot_len = 0;
            self.snapshot_ready = true;
            return;
        }
        let oldest = if self.count < PREROLL_SAMPLES {
            0
        } else {
            self.head
        };
        for i in 0..count {
            self.snapshot[i] = self.ring[(oldest + i) % PREROLL_SAMPLES];
        }
        self.snapshot_len = count;
        self.snapshot_ready = true;
    }

    fn record(&mut self, frame: &[f32; DSP_FRAME_SAMPLES]) {
        for &sample in frame {
            self.ring[self.head] = sample;
            self.head = (self.head + 1) % PREROLL_SAMPLES;
            if self.count < PREROLL_SAMPLES {
                self.count += 1;
            }
        }
    }
}

impl Default for VadGate {
    fn default() -> Self {
        Self::new()
    }
}

fn frame_rms(frame: &[f32; DSP_FRAME_SAMPLES]) -> f32 {
    let mut sum = 0.0;
    for &sample in frame {
        sum += sample * sample;
    }
    (sum / frame.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::{VadGate, PREROLL_SAMPLES};
    use crate::{VadState, DSP_FRAME_SAMPLES};

    fn silent_frame() -> [f32; DSP_FRAME_SAMPLES] {
        [0.0; DSP_FRAME_SAMPLES]
    }

    fn tone_frame(level: f32) -> [f32; DSP_FRAME_SAMPLES] {
        [level; DSP_FRAME_SAMPLES]
    }

    #[test]
    fn silent_period_enters_sleeping_silence() {
        let mut gate = VadGate::new();
        let frame = silent_frame();
        let first = gate.process(&frame, 0.0, true);
        assert_eq!(first.state, VadState::Silence);
        assert!(first.sleeping);
        assert!(!first.onset);
        for _ in 0..5 {
            let out = gate.process(&frame, 0.0, true);
            assert_eq!(out.state, VadState::Silence);
            assert!(out.sleeping);
        }
    }

    #[test]
    fn onset_replays_preroll_without_the_onset_frame() {
        let mut gate = VadGate::new();
        // Below the energy floor so the gate stays silent despite the level.
        let quiet = tone_frame(0.005);
        // Five quiet frames fill the 1920-sample (four-frame) pre-roll.
        for _ in 0..5 {
            gate.process(&quiet, 0.0, true);
        }
        let speech = tone_frame(0.9);
        let out = gate.process(&speech, 0.95, true);
        assert_eq!(out.state, VadState::Speech);
        assert!(out.onset);

        let mut preroll = [0.0; PREROLL_SAMPLES];
        let written = gate.drain_preroll(&mut preroll);
        assert_eq!(written, PREROLL_SAMPLES);
        for &sample in &preroll {
            assert!(
                (sample - 0.005).abs() < 1e-6,
                "pre-roll must hold quiet audio"
            );
        }
    }

    #[test]
    fn silence_after_sleep_takes_hangover_then_sleeps() {
        let mut gate = VadGate::new();
        let speech = tone_frame(0.9);
        gate.process(&speech, 0.95, true);
        let silent = silent_frame();
        let mut last = gate.process(&silent, 0.0, true);
        assert_eq!(last.state, VadState::Hangover);
        let mut silent_frames = 1;
        while last.state != VadState::Silence {
            last = gate.process(&silent, 0.0, true);
            silent_frames += 1;
            assert!(silent_frames <= 21);
        }
        // 200 ms hangover at 10 ms per frame = 20 silent frames.
        assert_eq!(silent_frames, 20);
        assert!(last.sleeping);
    }

    #[test]
    fn disabled_gate_never_sleeps() {
        let mut gate = VadGate::new();
        let silent = silent_frame();
        for _ in 0..30 {
            let out = gate.process(&silent, 0.0, false);
            assert_eq!(out.state, VadState::Speech);
            assert!(!out.sleeping);
            assert!(!out.onset);
        }
    }

    #[test]
    fn early_onset_preroll_returns_only_buffered_samples() {
        let mut gate = VadGate::new();
        let quiet = tone_frame(0.004);
        gate.process(&quiet, 0.0, true);
        gate.process(&quiet, 0.0, true);
        let speech = tone_frame(0.8);
        let out = gate.process(&speech, 0.9, true);
        assert!(out.onset);
        let mut preroll = [1.0; PREROLL_SAMPLES];
        let written = gate.drain_preroll(&mut preroll);
        assert_eq!(written, 2 * DSP_FRAME_SAMPLES);
        for &sample in &preroll[..written] {
            assert!((sample - 0.004).abs() < 1e-6);
        }
        for &sample in &preroll[written..] {
            assert_eq!(sample, 1.0);
        }
    }
}

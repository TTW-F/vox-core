// @rt-hot-path
//! Allocation-free gain ramp applied per sample block.
//!
//! Reference shape for click-free level changes on the real-time path: no heap
//! allocation, no locking, no logging. Scanned by `scripts/gate.ps1`.

/// Linear gain ramp keeping block transitions click-free.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RtGainRamp {
    current: f32,
    target: f32,
    step: f32,
}

impl RtGainRamp {
    /// Ramp pinned at `gain` until retargeted.
    pub const fn from_gain(gain: f32) -> Self {
        Self {
            current: gain,
            target: gain,
            step: 0.0,
        }
    }

    /// Retargets so the move completes in `frames` samples without jumps.
    pub fn retarget(&mut self, target: f32, frames: usize) {
        self.target = target;
        if frames == 0 {
            self.current = target;
            self.step = 0.0;
            return;
        }
        self.step = (target - self.current) / frames as f32;
    }

    /// Advances one sample and returns the gain to apply to it.
    pub fn next_gain(&mut self) -> f32 {
        if self.step == 0.0 {
            self.current = self.target;
            return self.current;
        }
        self.current += self.step;
        if (self.target - self.current).abs() <= self.step.abs() {
            self.current = self.target;
            self.step = 0.0;
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::RtGainRamp;

    #[test]
    fn ramp_reaches_target_without_overshoot() {
        let mut ramp = RtGainRamp::from_gain(0.0);
        ramp.retarget(1.0, 4);
        let a = ramp.next_gain();
        let b = ramp.next_gain();
        assert!(a > 0.0 && a < 0.5);
        assert!(b > a);
        ramp.next_gain();
        let last = ramp.next_gain();
        assert!((last - 1.0).abs() < 1e-6);
    }

    #[test]
    fn zero_frame_retarget_jumps_immediately() {
        let mut ramp = RtGainRamp::from_gain(0.0);
        ramp.retarget(0.75, 0);
        assert!((ramp.next_gain() - 0.75).abs() < 1e-6);
    }
}

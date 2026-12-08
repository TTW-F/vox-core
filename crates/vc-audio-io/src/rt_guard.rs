// @rt-hot-path
//! Allocation-free cursor over a caller-owned SPSC ring buffer.
//!
//! This module is the reference shape every real-time path must follow: no heap
//! allocation, no locking, no logging. `scripts/gate.ps1` scans it statically,
//! and only the block above the test module is in scope of that scan.

/// Frame-index cursor over a preallocated single-producer / single-consumer ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtFrameCursor {
    capacity: usize,
    read: usize,
    write: usize,
}

impl RtFrameCursor {
    /// Builds a cursor over a caller-preallocated buffer of `capacity` frames.
    pub const fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            read: 0,
            write: 0,
        }
    }

    /// Number of frames the consumer may currently read.
    pub const fn available(&self) -> usize {
        self.write.wrapping_sub(self.read)
    }

    /// Number of frames the producer may still publish.
    pub const fn free(&self) -> usize {
        self.capacity.saturating_sub(self.available())
    }

    /// Publishes `frames` produced frames; returns `false` when the ring is full.
    pub fn push(&mut self, frames: usize) -> bool {
        if self.free() < frames {
            return false;
        }
        self.write = self.write.wrapping_add(frames);
        true
    }

    /// Consumes `frames` readable frames; returns `false` on underflow.
    pub fn pop(&mut self, frames: usize) -> bool {
        if self.available() < frames {
            return false;
        }
        self.read = self.read.wrapping_add(frames);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::RtFrameCursor;

    #[test]
    fn cursor_respects_capacity() {
        let mut cursor = RtFrameCursor::with_capacity(64);
        assert_eq!(cursor.free(), 64);
        assert!(cursor.push(32));
        assert_eq!(cursor.available(), 32);
        assert!(!cursor.push(64));
        assert_eq!(cursor.free(), 32);
        assert!(cursor.pop(32));
        assert_eq!(cursor.available(), 0);
        assert!(!cursor.pop(1));
    }
}

//! CPU affinity isolation for the inference worker thread.
//!
//! ## Structural constraint (Wave 1 dependency freeze)
//!
//! True efficiency-core detection requires `GetLogicalProcessorInformationEx` /
//! `PROCESSOR_RELATIONSHIP.EfficiencyClass` / `GetSystemCpuSetInformation`, all of
//! which live behind the `Win32_System_SystemInformation` windows feature. That
//! feature is **not** enabled in the Wave 1 locked dependency set (see root
//! `Cargo.toml`); only `Win32_System_Threading` is available, exposing
//! `GetProcessAffinityMask`, `GetActiveProcessorCount`, `SetThreadAffinityMask`,
//! `GetCurrentThread` and `GetCurrentProcess`.
//!
//! Because the dependency set must not be modified in this wave, this module
//! implements a real, runnable **heuristic**: on a hybrid CPU the last `N` logical
//! processors of the process affinity mask are treated as the efficiency-core
//! candidates. The heuristic is named and reported as such in
//! [`AffinityDiagnostics`]; it is never presented as hardware-level E-class
//! detection. True E-Core detection is tracked in the structured blocker report
//! delivered with the W1-C receipt.
//!
//! This module is initialization-only: affinity is pinned once when the converter
//! is constructed. It is not marked `@rt-hot-path`; no inference callback lives here.

use std::num::NonZeroUsize;

use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask,
    SetThreadAffinityMask,
};

use crate::error::InferenceError;

/// Auditable record of an affinity pinning attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffinityDiagnostics {
    /// Logical processors visible to the process (from `GetActiveProcessorCount`).
    pub logical_processors: usize,
    /// Affinity mask the process was allowed to run on before pinning.
    pub process_mask: usize,
    /// System-wide affinity mask reported by the OS.
    pub system_mask: usize,
    /// Logical processor indices selected for the inference thread.
    pub pinned_indices: Vec<usize>,
    /// Affinity mask actually applied to the calling thread.
    pub affinity_mask: usize,
    /// Thread affinity mask in force before this pinning attempt.
    pub previous_mask: usize,
    /// `true` when the OS accepted the requested mask and a round-trip read-back
    /// confirmed the thread now runs on the selected processors.
    pub applied: bool,
    /// `true`: selection is the last-`N`-logical-core heuristic; `false` would mean
    /// hardware `EfficiencyClass` detection (not available in this wave).
    pub heuristic: bool,
    /// Human-readable note describing the detection path and its limitation.
    pub note: String,
}

fn set_bits(mask: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for i in 0..usize::BITS {
        if mask & (1usize << i) != 0 {
            out.push(i as usize);
        }
    }
    out
}

/// Pins the calling thread to at most `max_threads` efficiency-core candidates.
///
/// The pinning applies to the current thread (the inference worker that owns the
/// converter). ORT's own intra-op pool threads are not pinned by this call; that
/// requires a custom ORT thread manager and is deferred to Wave 2.
pub fn pin_inference_thread(max_threads: usize) -> Result<AffinityDiagnostics, InferenceError> {
    let max_threads = max_threads.clamp(1, 64);

    // SAFETY: these are kernel32 thread/process handle and affinity calls; the
    // handles returned by GetCurrentThread/GetCurrentProcess are pseudo-handles
    // that do not need closing, and the masks are written through valid out-pointers.
    let process = unsafe { GetCurrentProcess() };
    let thread = unsafe { GetCurrentThread() };

    let mut process_mask: usize = 0;
    let mut system_mask: usize = 0;
    unsafe { GetProcessAffinityMask(process, &mut process_mask, &mut system_mask) }
        .map_err(|e| InferenceError::Affinity(e.to_string()))?;

    let logical_processors = unsafe { GetActiveProcessorCount(0) } as usize;
    let visible = if process_mask != 0 {
        process_mask
    } else {
        system_mask
    };
    let mut candidates = set_bits(visible);
    candidates.sort_unstable();

    let take = max_threads.min(candidates.len());
    let pinned_indices: Vec<usize> = candidates[candidates.len() - take..].to_vec();
    let affinity_mask = pinned_indices
        .iter()
        .fold(0usize, |acc, idx| acc | (1usize << idx));

    // Apply the mask, then round-trip through the OS: a second SetThreadAffinityMask
    // returns the mask currently in force, which must equal the requested mask if
    // the pinning took effect.
    let previous_mask = unsafe { SetThreadAffinityMask(thread, affinity_mask) };
    if previous_mask == 0 {
        return Err(InferenceError::Affinity(
            "SetThreadAffinityMask rejected the requested affinity mask".to_string(),
        ));
    }
    let confirmed = unsafe { SetThreadAffinityMask(thread, affinity_mask) };
    let applied = confirmed == affinity_mask;

    Ok(AffinityDiagnostics {
        logical_processors,
        process_mask,
        system_mask,
        pinned_indices,
        affinity_mask,
        previous_mask,
        applied,
        heuristic: true,
        note: "Last-N-logical-core heuristic: Win32_System_SystemInformation (EfficiencyClass) \
               is not enabled in the Wave 1 locked windows feature set; true E-Core detection \
               is blocked on a workspace dependency decision."
            .to_string(),
    })
}

/// Returns the number of logical processors visible to this process without
/// changing any affinity state.
pub fn visible_logical_processors() -> Result<NonZeroUsize, InferenceError> {
    let process = unsafe { GetCurrentProcess() };
    let mut process_mask: usize = 0;
    let mut system_mask: usize = 0;
    unsafe { GetProcessAffinityMask(process, &mut process_mask, &mut system_mask) }
        .map_err(|e| InferenceError::Affinity(e.to_string()))?;
    let visible = if process_mask != 0 {
        process_mask
    } else {
        system_mask
    };
    let count = set_bits(visible).len();
    NonZeroUsize::new(count)
        .ok_or_else(|| InferenceError::Affinity("no logical processors visible".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_reports_auditable_heuristic_diagnostics() {
        let diag = pin_inference_thread(2).expect("affinity pinning must succeed on Windows");
        assert!(diag.applied, "round-trip read-back must confirm the mask");
        assert_ne!(diag.affinity_mask, 0, "a non-empty mask must be applied");
        assert_eq!(diag.pinned_indices.len(), 2);
        assert!(diag.heuristic, "Wave 1 path is the documented heuristic");
        println!(
            "[affinity] logical={} process_mask=0x{:x} system_mask=0x{:x} pinned={:?} mask=0x{:x} previous=0x{:x} applied={} heuristic={}",
            diag.logical_processors,
            diag.process_mask,
            diag.system_mask,
            diag.pinned_indices,
            diag.affinity_mask,
            diag.previous_mask,
            diag.applied,
            diag.heuristic
        );
    }

    #[test]
    fn bit_extraction_matches_mask() {
        let mask = 0b101001_usize;
        assert_eq!(set_bits(mask), vec![0, 3, 5]);
        assert!(visible_logical_processors().is_ok());
    }
}

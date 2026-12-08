//! CPU affinity isolation for the inference worker thread.
//!
//! Hybrid-core detection uses Win32
//! `GetLogicalProcessorInformationEx(RelationProcessorCore)` to read each core's
//! `EfficiencyClass` and `GroupMask`. On a mixed-core CPU the inference thread is
//! pinned to the lowest `EfficiencyClass` (E-Core) logical processors; when every
//! core reports the same class the code falls back to the last-N-logical-core
//! heuristic and marks `heuristic = true`.
//!
//! This module is initialization-only: affinity is pinned once when the converter
//! is constructed. It is not marked `@rt-hot-path`; no inference callback lives here.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationProcessorCore,
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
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
    /// `true`: selection is the last-N-logical-core heuristic; `false` means at
    /// least two `EfficiencyClass` values were detected and the lowest class was
    /// used (hardware E-Core detection).
    pub heuristic: bool,
    /// Distinct `EfficiencyClass` values reported by the processor cores.
    pub efficiency_classes: Vec<u8>,
    /// `EfficiencyClass` selected for pinning (lowest detected class).
    pub selected_efficiency_class: u8,
    /// Human-readable note describing the detection path and its limitation.
    pub note: String,
}

/// One physical core's processor relationship entry.
#[derive(Debug, Clone, Copy)]
struct CoreRecord {
    efficiency: u8,
    mask: usize,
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

/// Reads every `RelationProcessorCore` entry and extracts EfficiencyClass + group mask.
fn read_core_records() -> Result<Vec<CoreRecord>, InferenceError> {
    let mut length = 0u32;
    // First call is expected to fail with ERROR_INSUFFICIENT_BUFFER; the required
    // byte count is still returned in `length`.
    let first =
        unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut length) };
    if first.is_ok() && length == 0 {
        return Ok(Vec::new());
    }
    if length == 0 {
        return Err(InferenceError::Affinity(
            "GetLogicalProcessorInformationEx returned a zero buffer length".to_string(),
        ));
    }

    let words = (length as usize).div_ceil(core::mem::size_of::<u32>());
    let mut buffer = vec![0u32; words];
    let mut written = length;
    unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buffer.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut written,
        )
    }
    .map_err(|error| InferenceError::Affinity(error.to_string()))?;

    let total = (written as usize).min(buffer.len() * core::mem::size_of::<u32>());
    let bytes = buffer.as_ptr() as *const u8;
    let mut records = Vec::new();
    let mut offset = 0usize;
    while offset + core::mem::size_of::<u32>() * 2 <= total {
        // SAFETY: `buffer` is a 4-byte-aligned u32 allocation returned by the OS,
        // and each entry starts at the offset declared by its predecessor's `Size`.
        let entry =
            unsafe { &*(bytes.add(offset) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX) };
        let size = entry.Size as usize;
        if size == 0 || offset + size > total {
            break;
        }
        if entry.Relationship.0 == RelationProcessorCore.0 {
            // SAFETY: for `RelationProcessorCore`, the union's `Processor` member is
            // active and its `GroupMask` array holds `GroupCount` entries inside the
            // declared `Size` of this record.
            let processor = unsafe { entry.Anonymous.Processor };
            let groups = unsafe {
                std::slice::from_raw_parts(
                    processor.GroupMask.as_ptr(),
                    processor.GroupCount as usize,
                )
            };
            for group in groups {
                // This build targets the single processor group exposed by this
                // 20-logical-processor test platform; higher groups are ignored.
                if group.Group == 0 && group.Mask != 0 {
                    records.push(CoreRecord {
                        efficiency: processor.EfficiencyClass,
                        mask: group.Mask,
                    });
                }
            }
        }
        offset += size;
    }
    Ok(records)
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
        .map_err(|error| InferenceError::Affinity(error.to_string()))?;

    let logical_processors = unsafe { GetActiveProcessorCount(0) } as usize;
    let visible = if process_mask != 0 {
        process_mask
    } else {
        system_mask
    };

    let records = read_core_records()?;
    let classes: BTreeSet<u8> = records.iter().map(|record| record.efficiency).collect();
    let efficiency_classes: Vec<u8> = classes.iter().copied().collect();
    let mixed = efficiency_classes.len() > 1;

    let mut candidates: Vec<usize> = if mixed {
        let target = *classes.iter().next().ok_or_else(|| {
            InferenceError::Affinity("no processor core relationships returned".to_string())
        })?;
        let mask = records
            .iter()
            .filter(|record| record.efficiency == target)
            .fold(0usize, |acc, record| acc | record.mask);
        set_bits(mask)
    } else {
        set_bits(visible)
    };
    candidates.retain(|index| visible & (1usize << index) != 0);
    candidates.sort_unstable();
    candidates.dedup();

    let fallback = if candidates.is_empty() {
        // Detection succeeded but the visible process mask excludes the selected
        // class (or no core relationship was returned): use the last-N heuristic.
        set_bits(visible)
    } else {
        candidates.clone()
    };
    let take = max_threads.min(fallback.len());
    let pinned_indices: Vec<usize> = fallback[fallback.len() - take..].to_vec();
    let affinity_mask = pinned_indices
        .iter()
        .fold(0usize, |acc, index| acc | (1usize << index));
    let selected_efficiency_class = if mixed {
        *classes.iter().next().unwrap_or(&0)
    } else {
        *efficiency_classes.first().unwrap_or(&0)
    };
    let heuristic = !mixed || candidates.is_empty();

    // Apply the mask, then round-trip through the OS: a second
    // SetThreadAffinityMask returns the mask currently in force, which must equal
    // the requested mask if the pinning took effect.
    let previous_mask = unsafe { SetThreadAffinityMask(thread, affinity_mask) };
    if previous_mask == 0 {
        return Err(InferenceError::Affinity(
            "SetThreadAffinityMask rejected the requested affinity mask".to_string(),
        ));
    }
    let confirmed = unsafe { SetThreadAffinityMask(thread, affinity_mask) };
    let applied = confirmed == affinity_mask;

    let note = if heuristic {
        "Single EfficiencyClass or unavailable core relationships: last-N-logical-core heuristic"
            .to_string()
    } else {
        "GetLogicalProcessorInformationEx(RelationProcessorCore) detected mixed EfficiencyClass; \
         lowest class pinned to E-Core candidates"
            .to_string()
    };

    Ok(AffinityDiagnostics {
        logical_processors,
        process_mask,
        system_mask,
        pinned_indices,
        affinity_mask,
        previous_mask,
        applied,
        heuristic,
        efficiency_classes,
        selected_efficiency_class,
        note,
    })
}

/// Returns the number of logical processors visible to this process without
/// changing any affinity state.
pub fn visible_logical_processors() -> Result<NonZeroUsize, InferenceError> {
    let process = unsafe { GetCurrentProcess() };
    let mut process_mask: usize = 0;
    let mut system_mask: usize = 0;
    unsafe { GetProcessAffinityMask(process, &mut process_mask, &mut system_mask) }
        .map_err(|error| InferenceError::Affinity(error.to_string()))?;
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
    fn pin_reports_auditable_diagnostics() {
        let diag = pin_inference_thread(2).expect("affinity pinning must succeed on Windows");
        assert!(diag.applied, "round-trip read-back must confirm the mask");
        assert_ne!(diag.affinity_mask, 0, "a non-empty mask must be applied");
        assert_eq!(diag.pinned_indices.len(), 2);
        if diag.efficiency_classes.len() > 1 {
            assert!(
                !diag.heuristic,
                "mixed EfficiencyClass must use real detection"
            );
        } else {
            assert!(diag.heuristic, "uniform classes must use the fallback");
        }
        println!(
            "[affinity] logical={} process_mask=0x{:x} system_mask=0x{:x} classes={:?} selected={} pinned={:?} mask=0x{:x} previous=0x{:x} applied={} heuristic={}",
            diag.logical_processors,
            diag.process_mask,
            diag.system_mask,
            diag.efficiency_classes,
            diag.selected_efficiency_class,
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

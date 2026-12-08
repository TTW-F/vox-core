//! Shared percentile helper for the HIL benchmarks.

pub(super) fn percentile(sorted: &[f64], rank: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let position = (sorted.len() as f64 * rank / 100.0).ceil() as usize;
    let position = position.max(1).min(sorted.len());
    sorted[position - 1]
}

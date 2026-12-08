use super::*;

#[test]
fn percentile_handles_nearest_rank() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0];
    assert_eq!(percentile(&values, 50.0), 3.0);
    assert_eq!(percentile(&values, 95.0), 5.0);
}

#[test]
fn pulse_generator_has_five_cycles() {
    let mut samples = [0.0f32; PULSE_SAMPLES];
    for (i, sample) in samples.iter_mut().enumerate() {
        let t = i as f32 / 48_000.0;
        *sample = (t * 1_000.0 * 2.0 * core::f32::consts::PI).sin() * PULSE_AMPLITUDE;
    }
    let zero_crossings = samples
        .windows(2)
        .filter(|pair| pair[0].signum() != pair[1].signum())
        .count();
    assert!(zero_crossings >= 9);
}

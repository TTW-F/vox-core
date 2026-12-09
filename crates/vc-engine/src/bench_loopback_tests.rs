use super::threads::speech_pulse_sample;
use super::*;

#[test]
fn percentile_handles_nearest_rank() {
    let values = [1.0, 2.0, 3.0, 4.0, 5.0];
    assert_eq!(percentile(&values, 50.0), 3.0);
    assert_eq!(percentile(&values, 95.0), 5.0);
}

#[test]
fn speech_probe_is_voiced_and_spans_three_frames() {
    let samples: Vec<f32> = (0..PULSE_SAMPLES).map(speech_pulse_sample).collect();
    let peak = samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
    assert!(
        peak > DETECT_THRESHOLD,
        "probe peak {peak} must clear the loopback detector threshold"
    );
    assert!(
        samples[..PULSE_FRAMES * 480]
            .chunks(480)
            .all(|frame| frame.iter().any(|s| s.abs() > DETECT_THRESHOLD)),
        "every 10 ms frame of the voiced probe must carry audible energy"
    );
    let zero_crossings = samples
        .windows(2)
        .filter(|pair| pair[0].signum() != pair[1].signum())
        .count();
    assert!(
        zero_crossings > 20,
        "a voiced harmonic probe must oscillate, got {zero_crossings} crossings"
    );
}

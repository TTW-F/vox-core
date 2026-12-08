use crate::device;
use crate::resample::MonoConverter;
use crate::stream::open;
use crate::EndpointFlow;

#[test]
fn passthrough_converter_is_used_for_internal_rate() {
    let converter = MonoConverter::capture(crate::INTERNAL_SAMPLE_RATE).expect("construct");
    assert!(converter.is_passthrough());
}

#[test]
#[ignore = "opens real WASAPI endpoints; run with --ignored --nocapture"]
fn smoke_enumerate_and_open_streams() {
    let endpoints = device::enumerate_active().expect("enumerate active endpoints");
    println!("active endpoints: {}", endpoints.len());
    for endpoint in &endpoints {
        println!(
            "endpoint id={} name={:?} flow={:?} rate={} channels={} default={}",
            endpoint.id,
            endpoint.name,
            endpoint.flow,
            endpoint.sample_rate,
            endpoint.channels,
            endpoint.is_default
        );
    }

    if let Some(capture) = endpoints
        .iter()
        .find(|item| item.flow == EndpointFlow::Capture)
        .cloned()
    {
        let mut handle = open(capture).expect("open capture stream");
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(300) {
            if let Some(rx) = handle.capture_rx() {
                while rx.pop().is_ok() {}
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let metrics = handle.stop();
        println!(
            "capture metrics: period={:.3}ms rate={} channels={} overruns={} underruns={}",
            metrics.negotiated_period_ms,
            metrics.sample_rate,
            metrics.channels,
            metrics.overruns,
            metrics.underruns
        );
    }

    if let Some(render) = endpoints
        .iter()
        .find(|item| item.flow == EndpointFlow::Render)
        .cloned()
    {
        let mut loopback = render;
        loopback.flow = EndpointFlow::Loopback;
        let mut handle = open(loopback).expect("open loopback stream");
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(300) {
            if let Some(rx) = handle.capture_rx() {
                while rx.pop().is_ok() {}
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let metrics = handle.stop();
        println!(
            "loopback metrics: period={:.3}ms rate={} channels={} overruns={} underruns={}",
            metrics.negotiated_period_ms,
            metrics.sample_rate,
            metrics.channels,
            metrics.overruns,
            metrics.underruns
        );
    }
}

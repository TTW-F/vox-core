//! cpal-backed capture / render / loopback streams.
//!
//! cpal owns the WASAPI event thread and the shared-mode stream lifecycle; this
//! module only translates callbacks into the engine's mono 48 kHz SPSC rings.
//! Streams are built on a worker thread so the backend handle never crosses
//! threads while it is live.

use crate::device;
use crate::error::AudioIoError;
use crate::resample::MonoConverter;
use crate::rt_loop::{self, RtCounters};
use crate::{AudioEndpointInfo, EndpointFlow, StreamMetrics};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{BufferSize, SampleFormat, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

mod tick;
use tick::{capture_to_mono, fill_render_mono, write_output};

/// Capture ring capacity: 100 ms at 48 kHz, frozen by `docs/CONTRACTS.md`.
const CAPTURE_QUEUE_CAPACITY: usize = crate::RB_CAP_TO_DSP_SAMPLES;
/// Render ring capacity: 200 ms at 48 kHz. The frozen contract names a 100 ms
/// floor, but the 120 ms MeanVC 2 burst and the render cushion need headroom.
const RENDER_QUEUE_CAPACITY: usize = crate::RB_INFER_TO_OUT_SAMPLES * 2;

/// Scratch ceiling for one callback. WASAPI shared-mode blocks are far smaller;
/// this only bounds pathological virtual devices without allocating per tick.
const MAX_CALLBACK_FRAMES: usize = 32_768;

/// Render cushion kept ahead of the device cursor, in milliseconds.
pub const RENDER_CUSHION_MS: u32 = 30;

/// Initial render-ring fill applied at stream open, in milliseconds.
pub const RENDER_PRIME_MS: u32 = 30;

/// Queue half owned by the streaming callback.
enum WorkerHalf {
    Capture(Producer<f32>),
    Render(Consumer<f32>),
}

/// Setup result handed back from the worker to the opening thread.
struct SharedSetup {
    slot: Mutex<Option<Result<StreamMetrics, AudioIoError>>>,
    signal: Condvar,
}

/// Handle returned to the engine control side.
pub struct StreamHandle {
    metrics: StreamMetrics,
    counters: Arc<RtCounters>,
    capture_rx: Option<Consumer<f32>>,
    render_tx: Option<Producer<f32>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl StreamHandle {
    /// Snapshot the negotiated period, format and current xrun counters.
    pub fn metrics(&self) -> StreamMetrics {
        StreamMetrics {
            overruns: self.counters.overruns(),
            underruns: self.counters.underruns(),
            ..self.metrics
        }
    }

    /// Signal the worker to stop, join it, and return the final metrics.
    pub fn stop(mut self) -> StreamMetrics {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.metrics()
    }

    /// Capture-side consumer (present for capture and loopback streams).
    pub fn capture_rx(&mut self) -> Option<&mut Consumer<f32>> {
        self.capture_rx.as_mut()
    }

    /// Takes ownership of the capture consumer so a dedicated DSP thread can drain it.
    pub fn take_capture_rx(&mut self) -> Option<Consumer<f32>> {
        self.capture_rx.take()
    }

    /// Render-side producer (present for render streams).
    pub fn render_tx(&mut self) -> Option<&mut Producer<f32>> {
        self.render_tx.as_mut()
    }

    /// Takes ownership of the render producer so a post-DSP thread can fill it.
    pub fn take_render_tx(&mut self) -> Option<Producer<f32>> {
        self.render_tx.take()
    }

    /// Clears stream xrun counters after an explicit warm-up window.
    pub fn reset_counters(&self) {
        self.counters.reset();
    }
}

/// Open a shared-mode stream for the given endpoint.
pub fn open(endpoint: AudioEndpointInfo) -> Result<StreamHandle, AudioIoError> {
    let (capture_producer, capture_consumer) = RingBuffer::<f32>::new(CAPTURE_QUEUE_CAPACITY);
    let (mut render_producer, render_consumer) = RingBuffer::<f32>::new(RENDER_QUEUE_CAPACITY);
    if endpoint.flow == EndpointFlow::Render {
        let rate = if endpoint.sample_rate == 0 {
            crate::INTERNAL_SAMPLE_RATE
        } else {
            endpoint.sample_rate
        };
        let prime =
            ((rate as u64 * RENDER_PRIME_MS as u64 / 1000) as usize).min(RENDER_QUEUE_CAPACITY);
        for _ in 0..prime {
            let _ = render_producer.push(0.0);
        }
    }

    let (half, capture_rx, render_tx) = match endpoint.flow {
        EndpointFlow::Capture | EndpointFlow::Loopback => (
            WorkerHalf::Capture(capture_producer),
            Some(capture_consumer),
            None,
        ),
        EndpointFlow::Render => (
            WorkerHalf::Render(render_consumer),
            None,
            Some(render_producer),
        ),
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let counters = Arc::new(RtCounters::new());
    let shared = Arc::new(SharedSetup {
        slot: Mutex::new(None),
        signal: Condvar::new(),
    });

    let worker_stop = stop_flag.clone();
    let worker_counters = counters.clone();
    let worker_shared = shared.clone();
    let worker_endpoint = endpoint.clone();

    let worker = thread::Builder::new()
        .name("vox-audio-io".to_string())
        .spawn(move || {
            run_worker(
                &worker_endpoint,
                &worker_stop,
                &worker_counters,
                half,
                &worker_shared,
            );
        })?;

    let guard = shared
        .slot
        .lock()
        .map_err(|_| AudioIoError::stream("stream setup lock poisoned"))?;
    let mut guard = shared
        .signal
        .wait_while(guard, |entry| entry.is_none())
        .map_err(|_| AudioIoError::stream("stream setup wait poisoned"))?;
    let metrics = guard
        .take()
        .ok_or_else(|| AudioIoError::stream("stream thread exited without reporting"))??;

    Ok(StreamHandle {
        metrics,
        counters,
        capture_rx,
        render_tx,
        stop_flag,
        worker: Some(worker),
    })
}

fn run_worker(
    endpoint: &AudioEndpointInfo,
    stop: &AtomicBool,
    counters: &Arc<RtCounters>,
    half: WorkerHalf,
    shared: &SharedSetup,
) {
    match build_stream(endpoint, counters, half) {
        Ok((metrics, stream)) => {
            report(shared, Ok(metrics));
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
            drop(stream);
        }
        Err(error) => report(shared, Err(error)),
    }
}

fn report(shared: &SharedSetup, outcome: Result<StreamMetrics, AudioIoError>) {
    if let Ok(mut entry) = shared.slot.lock() {
        *entry = Some(outcome);
    }
    shared.signal.notify_one();
}

fn build_stream(
    endpoint: &AudioEndpointInfo,
    counters: &Arc<RtCounters>,
    half: WorkerHalf,
) -> Result<(StreamMetrics, cpal::Stream), AudioIoError> {
    let device = device::find_by_device_id(&endpoint.id)?;
    let supported = device::supported_config(&device, endpoint.flow)?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    if rate == 0 || channels == 0 {
        return Err(AudioIoError::format("degenerate device format"));
    }
    let sample_format = supported.sample_format();
    if !matches!(
        sample_format,
        SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
    ) {
        return Err(AudioIoError::format(format!(
            "unsupported sample format {sample_format}"
        )));
    }

    let converter = match endpoint.flow {
        EndpointFlow::Render => MonoConverter::render(rate)?,
        _ => MonoConverter::capture(rate)?,
    };
    // Request one 10 ms block; WASAPI still schedules callbacks at its own
    // period, but the internal ring gives the callback a stable block size.
    let mut config: StreamConfig = supported.config();
    config.buffer_size = BufferSize::Fixed(rate / 100);
    let period_ms = match config.buffer_size {
        BufferSize::Fixed(frames) => frames as f32 * 1000.0 / rate as f32,
        BufferSize::Default => 10.0,
    };

    let metrics = StreamMetrics {
        negotiated_period_ms: period_ms,
        sample_rate: rate,
        channels: channels as u16,
        overruns: 0,
        underruns: 0,
    };

    let stream = match endpoint.flow {
        EndpointFlow::Capture | EndpointFlow::Loopback => build_input(
            &device,
            config,
            sample_format,
            channels,
            converter,
            half,
            counters.clone(),
        )?,
        EndpointFlow::Render => build_output(
            &device,
            config,
            sample_format,
            channels,
            converter,
            half,
            counters.clone(),
        )?,
    };
    stream.play()?;
    Ok((metrics, stream))
}

fn build_input(
    device: &cpal::Device,
    config: StreamConfig,
    sample_format: SampleFormat,
    channels: usize,
    mut converter: MonoConverter,
    half: WorkerHalf,
    counters: Arc<RtCounters>,
) -> Result<cpal::Stream, AudioIoError> {
    let mut producer = match half {
        WorkerHalf::Capture(producer) => producer,
        WorkerHalf::Render(_) => {
            return Err(AudioIoError::stream("input stream received a render ring"));
        }
    };
    let mut mono = vec![0.0f32; MAX_CALLBACK_FRAMES];
    let mut queue_buf = vec![0.0f32; MAX_CALLBACK_FRAMES];
    let worker_counters = counters.clone();

    Ok(device.build_input_stream_raw(
        config,
        sample_format,
        move |data, _info| {
            let frames = data.len() / channels;
            let used = capture_to_mono(data, channels, &mut mono);
            if frames > mono.len() {
                worker_counters.add_overruns((frames - mono.len()) as u64);
            }
            if used == 0 || converter.push_source(&mono[..used]).is_err() {
                return;
            }
            let converted = converter.pull(&mut queue_buf);
            if converted > 0 {
                rt_loop::push_mono(&mut producer, &queue_buf[..converted], &worker_counters);
            }
        },
        |_error| {},
        None,
    )?)
}

fn build_output(
    device: &cpal::Device,
    config: StreamConfig,
    sample_format: SampleFormat,
    channels: usize,
    mut converter: MonoConverter,
    half: WorkerHalf,
    counters: Arc<RtCounters>,
) -> Result<cpal::Stream, AudioIoError> {
    let mut consumer = match half {
        WorkerHalf::Render(consumer) => consumer,
        WorkerHalf::Capture(_) => {
            return Err(AudioIoError::stream(
                "output stream received a capture ring",
            ));
        }
    };
    let source_frames = converter
        .source_frames_next()
        .max(converter.destination_frames())
        .max(1)
        + 64;
    let mut scratch = vec![0.0f32; source_frames];
    let mut mono = vec![0.0f32; MAX_CALLBACK_FRAMES];
    let worker_counters = counters.clone();

    Ok(device.build_output_stream_raw(
        config,
        sample_format,
        move |data, _info| {
            let frames = data.len() / channels;
            if frames == 0 {
                return;
            }
            let usable = frames.min(mono.len());
            if frames > mono.len() {
                worker_counters.add_underruns((frames - mono.len()) as u64);
            }
            fill_render_mono(
                &mut converter,
                &mut consumer,
                &mut scratch,
                &mut mono[..usable],
                &worker_counters,
            );
            write_output(data, channels, &mono[..usable]);
        },
        |_error| {},
        None,
    )?)
}

#[cfg(test)]
mod stream_tests;

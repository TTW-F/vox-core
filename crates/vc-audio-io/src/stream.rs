//! Shared-mode, event-driven WASAPI capture / render / loopback streams.
//!
//! COM/MMCSS and resampler preallocation live on the worker thread; the control
//! side only touches the SPSC halves and atomic counters exposed by [`StreamHandle`].

#![allow(unsafe_code)]

use crate::device;
use crate::error::AudioIoError;
use crate::resample::MonoConverter;
use crate::rt_loop::RtCounters;
use crate::{AudioEndpointInfo, EndpointFlow, StreamMetrics};
use std::ffi::c_void;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use rtrb::{Consumer, Producer, RingBuffer};

mod tick;
use tick::stream_tick;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    IAudioCaptureClient, IAudioClient, IAudioClient3, IAudioRenderClient, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, WaitForSingleObject,
};

// `CreateEventW` is gated behind the locked-off `Win32_Security` feature in
// the windows crate; the raw kernel32 symbol needs no extra dependency.
#[link(name = "kernel32")]
extern "system" {
    fn CreateEventW(
        lpeventattributes: *const core::ffi::c_void,
        bmanualreset: i32,
        binitialstate: i32,
        lpname: *const u16,
    ) -> HANDLE;
}

/// Capture ring capacity: 100 ms at 48 kHz, frozen by `docs/CONTRACTS.md`.
const CAPTURE_QUEUE_CAPACITY: usize = crate::RB_CAP_TO_DSP_SAMPLES;
/// Render ring capacity: 200 ms at 48 kHz. The frozen contract names a 100 ms
/// floor, but the 120 ms MeanVC 2 burst and the render cushion need headroom.
const RENDER_QUEUE_CAPACITY: usize = crate::RB_INFER_TO_OUT_SAMPLES * 2;
const WAIT_PERIOD_MS: u32 = 200;

/// Render cushion kept ahead of the WASAPI device cursor, in milliseconds.
///
/// A shared-mode virtual device such as Voicemeeter services a 128-frame
/// (2.667 ms) period while the DSP thread produces 480-frame (10 ms) bursts.
/// Keeping only one period of cushion makes every burst boundary a coin flip;
/// 20 ms absorbs both the cadence mismatch and thread-scheduling jitter.
pub const RENDER_CUSHION_MS: u32 = 20;

/// Initial render-ring fill applied at stream open, in milliseconds.
///
/// The render worker starts inside [`open`] before the DSP thread exists, so
/// the ring must already hold enough silence to survive endpoint setup.
pub const RENDER_PRIME_MS: u32 = 25;

/// Queue half owned by the streaming worker.
enum WorkerHalf {
    Capture(Producer<f32>),
    Render(Consumer<f32>),
}

/// Setup result handed back from the worker to the opening thread.
struct SharedSetup {
    slot: Mutex<Option<Result<StreamMetrics, AudioIoError>>>,
    signal: Condvar,
}

/// Live stream resources retained by the worker thread until stop.
struct Prepared {
    metrics: StreamMetrics,
    buffer_frames: u32,
    period_frames: usize,
    cushion_frames: usize,
    channels: usize,
    client: IAudioClient,
    capture: Option<IAudioCaptureClient>,
    render: Option<IAudioRenderClient>,
    event: HANDLE,
    converter: MonoConverter,
    mono_scratch: Vec<f32>,
    render_src: Vec<f32>,
    queue_buf: Vec<f32>,
    half: WorkerHalf,
    counters: Arc<RtCounters>,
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

/// Open a shared-mode event-driven stream for the given endpoint.
pub fn open(endpoint: AudioEndpointInfo) -> Result<StreamHandle, AudioIoError> {
    let (capture_producer, capture_consumer) = RingBuffer::<f32>::new(CAPTURE_QUEUE_CAPACITY);
    let (mut render_producer, render_consumer) = RingBuffer::<f32>::new(RENDER_QUEUE_CAPACITY);
    // Prime the render ring with a real cushion so the WASAPI worker's first
    // events do not count startup underruns before the DSP thread is up.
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
    let _hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

    let mut task_index = 0u32;
    let mut task_name: Vec<u16> = "Pro Audio".encode_utf16().collect();
    task_name.push(0);
    let mmcss =
        unsafe { AvSetMmThreadCharacteristicsW(PCWSTR(task_name.as_ptr()), &mut task_index) };

    let outcome = run_stream(endpoint, stop, counters, half, shared);

    if let Ok(handle) = mmcss {
        let _ = unsafe { AvRevertMmThreadCharacteristics(handle) };
    }
    unsafe { CoUninitialize() };

    if outcome.is_err() {
        if let Ok(mut entry) = shared.slot.lock() {
            if entry.is_none() {
                *entry = Some(outcome);
            }
        }
        shared.signal.notify_one();
    }
}

fn run_stream(
    endpoint: &AudioEndpointInfo,
    stop: &AtomicBool,
    counters: &Arc<RtCounters>,
    half: WorkerHalf,
    shared: &SharedSetup,
) -> Result<StreamMetrics, AudioIoError> {
    let prepared = setup(endpoint, counters, half)?;
    let metrics = prepared.metrics;

    {
        let mut entry = shared
            .slot
            .lock()
            .map_err(|_| AudioIoError::stream("stream setup lock poisoned"))?;
        *entry = Some(Ok(metrics));
    }
    shared.signal.notify_one();

    stream_loop(prepared, stop);
    Ok(metrics)
}

fn setup(
    endpoint: &AudioEndpointInfo,
    counters: &Arc<RtCounters>,
    half: WorkerHalf,
) -> Result<Prepared, AudioIoError> {
    let device = device::find_by_device_id(&endpoint.id)?;
    let client: IAudioClient = unsafe { device::activate(&device)? };

    let format_ptr = unsafe { client.GetMixFormat() }?;
    if format_ptr.is_null() {
        return Err(AudioIoError::format("null mix format"));
    }
    // SAFETY: the mix format stays valid until the client is released.
    let format = unsafe { &*format_ptr };
    let rate = format.nSamplesPerSec;
    let channels = format.nChannels as usize;
    if rate == 0 || channels == 0 {
        return Err(AudioIoError::format("degenerate mix format"));
    }

    let event = unsafe { CreateEventW(null(), 0, 0, null()) };
    if event.0.is_null() {
        return Err(AudioIoError::stream("CreateEventW returned a null handle"));
    }
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
        | if endpoint.flow == EndpointFlow::Loopback {
            AUDCLNT_STREAMFLAGS_LOOPBACK
        } else {
            0
        };

    let period_ms = if endpoint.flow == EndpointFlow::Loopback {
        // WASAPI loopback historically rejects IAudioClient3's low-latency
        // initializer (0x88890021 on this platform). Probe a 10 ms shared-mode
        // buffer explicitly; if the driver refuses, fall back to the default
        // engine period and report the negotiated value unchanged.
        let requested_100ns = 100_000i64; // 10 ms
        if unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                requested_100ns,
                0,
                format_ptr,
                None,
            )
        }
        .is_err()
        {
            unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, format_ptr, None)? };
        }
        let buffer_frames = unsafe { client.GetBufferSize()? };
        buffer_frames as f32 * 1000.0 / rate as f32
    } else {
        match client.cast::<IAudioClient3>() {
            Ok(client3) => {
                let mut default_period = 0u32;
                let mut fundamental = 0u32;
                let mut min_period = 0u32;
                let mut max_period = 0u32;
                unsafe {
                    client3.GetSharedModeEnginePeriod(
                        format_ptr,
                        &mut default_period,
                        &mut fundamental,
                        &mut min_period,
                        &mut max_period,
                    )?;
                    client3.InitializeSharedAudioStream(flags, min_period, format_ptr, None)?;
                }
                let period_frames = if min_period == 0 {
                    default_period
                } else {
                    min_period
                };
                period_frames as f32 * 1000.0 / rate as f32
            }
            Err(_) => {
                unsafe {
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, format_ptr, None)?
                };
                let buffer_frames = unsafe { client.GetBufferSize()? };
                buffer_frames as f32 * 1000.0 / rate as f32
            }
        }
    };

    unsafe { client.SetEventHandle(event)? };
    let buffer_frames = unsafe { client.GetBufferSize()? };
    let period_frames = (((period_ms * rate as f32) / 1000.0).round() as usize).max(1);
    unsafe { CoTaskMemFree(Some(format_ptr as *const c_void)) };

    let (capture, render) = match endpoint.flow {
        EndpointFlow::Capture | EndpointFlow::Loopback => {
            let capture: IAudioCaptureClient = unsafe { client.GetService()? };
            (Some(capture), None)
        }
        EndpointFlow::Render => {
            let render: IAudioRenderClient = unsafe { client.GetService()? };
            (None, Some(render))
        }
    };

    let converter = match endpoint.flow {
        EndpointFlow::Render => MonoConverter::render(rate)?,
        _ => MonoConverter::capture(rate)?,
    };

    let mono_scratch = vec![0.0f32; buffer_frames as usize];
    let render_src = vec![0.0f32; converter.source_frames_next()];
    let queue_frames = buffer_frames
        .max(converter.destination_frames() as u32)
        .saturating_mul(2) as usize;
    let queue_buf = vec![0.0f32; queue_frames];

    let metrics = StreamMetrics {
        negotiated_period_ms: period_ms,
        sample_rate: rate,
        channels: channels as u16,
        overruns: 0,
        underruns: 0,
    };
    let cushion_frames = ((rate as u64 * RENDER_CUSHION_MS as u64 / 1000) as usize).max(1);

    unsafe { client.Start()? };

    Ok(Prepared {
        metrics,
        buffer_frames,
        period_frames,
        cushion_frames,
        channels,
        client,
        capture,
        render,
        event,
        converter,
        mono_scratch,
        render_src,
        queue_buf,
        half,
        counters: counters.clone(),
    })
}

fn stream_loop(mut prepared: Prepared, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let _ = unsafe { WaitForSingleObject(prepared.event, WAIT_PERIOD_MS) };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if stream_tick(&mut prepared).is_err() {
            break;
        }
    }
    let _ = unsafe { prepared.client.Stop() };
    let _ = unsafe { CloseHandle(prepared.event) };
}

#[cfg(test)]
mod stream_tests;

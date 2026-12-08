//! Shared-mode, event-driven WASAPI capture / render / loopback streams.
//!
//! COM/MMCSS and resampler preallocation live on the worker thread; the control
//! side only touches the SPSC halves and atomic counters exposed by [`StreamHandle`].

#![allow(unsafe_code)]

use crate::device;
use crate::error::AudioIoError;
use crate::resample::MonoConverter;
use crate::rt_loop::{self, RtCounters};
use crate::{AudioEndpointInfo, EndpointFlow, StreamMetrics};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use rtrb::{Consumer, Producer, RingBuffer};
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

/// Ring capacity: four 10 ms DSP frames; worker wake-up period in milliseconds.
const QUEUE_CAPACITY: usize = 480 * 4;
const WAIT_PERIOD_MS: u32 = 200;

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

    /// Render-side producer (present for render streams).
    pub fn render_tx(&mut self) -> Option<&mut Producer<f32>> {
        self.render_tx.as_mut()
    }
}

/// Open a shared-mode event-driven stream for the given endpoint.
pub fn open(endpoint: AudioEndpointInfo) -> Result<StreamHandle, AudioIoError> {
    let (capture_producer, capture_consumer) = RingBuffer::<f32>::new(QUEUE_CAPACITY);
    let (render_producer, render_consumer) = RingBuffer::<f32>::new(QUEUE_CAPACITY);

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
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, format_ptr, None)? };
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

    unsafe { client.Start()? };

    Ok(Prepared {
        metrics,
        buffer_frames,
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

fn stream_tick(prepared: &mut Prepared) -> Result<(), AudioIoError> {
    if let Some(capture) = &prepared.capture {
        loop {
            let packet_frames = unsafe { capture.GetNextPacketSize()? };
            if packet_frames == 0 {
                break;
            }
            let mut data: *mut u8 = null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)? };

            let samples = frames as usize * prepared.channels;
            // SAFETY: GetBuffer owns `frames * channels` f32 samples until ReleaseBuffer.
            let packet = unsafe { std::slice::from_raw_parts(data as *const f32, samples) };
            let used = rt_loop::mix_to_mono(packet, prepared.channels, &mut prepared.mono_scratch);
            prepared
                .converter
                .push_source(&prepared.mono_scratch[..used])?;
            let converted = prepared.converter.pull(&mut prepared.queue_buf);

            if let WorkerHalf::Capture(producer) = &mut prepared.half {
                rt_loop::push_mono(
                    producer,
                    &prepared.queue_buf[..converted],
                    prepared.counters.as_ref(),
                );
            }
            unsafe { capture.ReleaseBuffer(frames)? };
        }
    } else if let Some(render) = &prepared.render {
        let padding = unsafe { prepared.client.GetCurrentPadding()? };
        let frames = prepared.buffer_frames.saturating_sub(padding) as usize;
        if frames == 0 {
            return Ok(());
        }

        let needed = prepared.converter.source_frames_next();
        let source_len = needed.min(prepared.render_src.len());
        let gathered = if let WorkerHalf::Render(consumer) = &mut prepared.half {
            rt_loop::pull_mono(consumer, &mut prepared.render_src[..source_len])
        } else {
            0
        };
        if gathered < needed {
            prepared
                .counters
                .as_ref()
                .add_underruns((needed - gathered) as u64);
            for sample in &mut prepared.render_src[gathered..needed] {
                *sample = 0.0;
            }
        }
        prepared
            .converter
            .push_source(&prepared.render_src[..needed])?;
        let converted = prepared.converter.pull(&mut prepared.queue_buf);

        let out_samples = frames * prepared.channels;
        let out_ptr = unsafe { render.GetBuffer(frames as u32)? };
        // SAFETY: GetBuffer owns `frames` frames of interleaved f32 output.
        let out = unsafe { std::slice::from_raw_parts_mut(out_ptr as *mut f32, out_samples) };
        out.fill(0.0);
        let mono_frames = converted.min(frames);
        rt_loop::expand_mono(&prepared.queue_buf[..mono_frames], prepared.channels, out);
        unsafe { render.ReleaseBuffer(frames as u32, 0)? };
    }
    Ok(())
}

#[cfg(test)]
mod stream_tests;

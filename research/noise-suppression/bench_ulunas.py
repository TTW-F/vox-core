"""Benchmark UL-UNAS streaming ONNX (16 kHz, zero-lookahead frame model)."""

from __future__ import annotations

import json
import os
import time

import numpy as np
import onnxruntime as ort
import soundfile as sf
from scipy.signal import resample_poly
from speechmos import dnsmos

ROOT = r"C:\Users\TTW\Documents\录音"
OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
MODEL = r"D:\AAA-BianShen\research\noise-suppression\tools\ulunas_stream_simple.onnx"
FILES = {
    "speech_env": os.path.join(ROOT, "人声+环境声", "人声+环境声.wav"),
    "noise_only": os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav"),
    "noise_speech_env": os.path.join(ROOT, "噪音+人声+环境声", "噪音+人声+环境声.wav"),
}

N_FFT = 512
HOP = 256
SR = 16000


def load_mono(path: str) -> tuple[np.ndarray, int]:
    audio, sr = sf.read(path, dtype="float32", always_2d=False)
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    return audio.astype(np.float32), sr


def dnsmos_scores(audio: np.ndarray, sr: int) -> dict:
    if sr != 16000:
        audio = resample_poly(audio, 16000, sr).astype(np.float32)
    result = dnsmos.run(audio, sr=16000)
    return {k: round(float(v), 3) for k, v in result.items() if k.endswith("_mos")}


def band_db(audio: np.ndarray, sr: int, lo: float, hi: float) -> float:
    spectrum = np.fft.rfft(audio)
    freqs = np.fft.rfftfreq(len(audio), 1.0 / sr)
    mask = (freqs >= lo) & (freqs < hi)
    power = float(np.sum(np.abs(spectrum[mask]) ** 2)) + 1e-12
    return 10 * np.log10(power)


def frame_rms_db(audio: np.ndarray, sr: int, frame_ms: float = 20.0) -> np.ndarray:
    hop = int(sr * frame_ms / 1000)
    n = len(audio) // hop
    frames = audio[: n * hop].reshape(n, hop)
    return 10 * np.log10(np.mean(frames ** 2, axis=1) + 1e-12)


def active_attenuation(inp: np.ndarray, out: np.ndarray, sr: int) -> dict:
    fi = frame_rms_db(inp, sr)
    fo = frame_rms_db(out[: len(inp)], sr)
    n = min(len(fi), len(fo))
    fi, fo = fi[:n], fo[:n]
    active = fi > np.percentile(fi, 40)
    speech = fi > np.percentile(fi, 75)
    delta = fo - fi
    return {
        "overall_delta_db": round(float(np.mean(delta)), 2),
        "active_delta_db": round(float(np.mean(delta[active])), 2),
        "loud_delta_db": round(float(np.mean(delta[speech])), 2),
        "keyboard_band_delta_db": round(
            band_db(out[: len(inp)], sr, 1000, 4000) - band_db(inp, sr, 1000, 4000), 2
        ),
    }


def stft_center(x: np.ndarray) -> np.ndarray:
    pad = N_FFT // 2
    xp = np.pad(x, (pad, pad), mode="reflect")
    n_frames = 1 + len(x) // HOP
    window = 0.5 - 0.5 * np.cos(2 * np.pi * np.arange(N_FFT) / N_FFT)
    frames = np.empty((n_frames, N_FFT // 2 + 1, 2), dtype=np.float32)
    for t in range(n_frames):
        seg = xp[t * HOP: t * HOP + N_FFT] * window
        spec = np.fft.rfft(seg)
        frames[t, :, 0] = spec.real
        frames[t, :, 1] = spec.imag
    return frames


def istft_center(frames: np.ndarray, length: int) -> np.ndarray:
    pad = N_FFT // 2
    window = 0.5 - 0.5 * np.cos(2 * np.pi * np.arange(N_FFT) / N_FFT)
    out = np.zeros(length + N_FFT, dtype=np.float64)
    env = np.zeros(length + N_FFT, dtype=np.float64)
    for t in range(frames.shape[0]):
        spec = frames[t, :, 0] + 1j * frames[t, :, 1]
        seg = np.fft.irfft(spec, n=N_FFT) * window
        start = t * HOP
        out[start:start + N_FFT] += seg
        env[start:start + N_FFT] += window ** 2
    out = out[pad:pad + length]
    env = env[pad:pad + length]
    return (out / np.maximum(env, 1e-8)).astype(np.float32)


def run_ulunas(audio: np.ndarray, sr: int) -> tuple[np.ndarray, dict]:
    x16 = resample_poly(audio, 16000, sr).astype(np.float32)
    session = ort.InferenceSession(MODEL, providers=["CPUExecutionProvider"])
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 1
    opts.inter_op_num_threads = 1
    session = ort.InferenceSession(MODEL, sess_options=opts, providers=["CPUExecutionProvider"])
    conv = np.zeros((1, 5358), dtype=np.float32)
    tfa = np.zeros((1, 402), dtype=np.float32)
    inter = np.zeros((1, 1056), dtype=np.float32)
    frames = stft_center(x16)
    out_frames = np.empty_like(frames)
    times = []
    for t in range(frames.shape[0]):
        mix = frames[t][None, :, None, :]
        t0 = time.perf_counter()
        enh, conv, tfa, inter = session.run(
            ["enh", "conv_cache_out", "tfa_cache_out", "inter_cache_out"],
            {"mix": mix, "conv_cache": conv, "tfa_cache": tfa, "inter_cache": inter},
        )
        times.append((time.perf_counter() - t0) * 1000.0)
        out_frames[t] = enh[0, :, 0, :]
    enhanced = istft_center(out_frames, len(x16))
    times = np.array(times[2:])
    timing = {
        "frame_ms": HOP / SR * 1000.0,
        "frames": int(len(times)),
        "mean_ms": round(float(np.mean(times)), 4),
        "p95_ms": round(float(np.percentile(times, 95)), 4),
        "p99_ms": round(float(np.percentile(times, 99)), 4),
        "max_ms": round(float(np.max(times)), 4),
        "rtf": round(float(np.mean(times) / (HOP / SR * 1000.0)), 4),
        "audio_s": round(float(len(x16) / SR), 3),
    }
    return enhanced, timing


def main() -> None:
    os.makedirs(OUT, exist_ok=True)
    results = {}
    for key, path in FILES.items():
        print(f"\n=== {key} ===", flush=True)
        audio, sr = load_mono(path)
        input_scores = dnsmos_scores(audio, sr)
        print("input DNSMOS", input_scores, flush=True)

        enhanced, timing = run_ulunas(audio, sr)
        sf.write(os.path.join(OUT, f"{key}_ulunas.wav"), enhanced, 16000, subtype="PCM_16")
        out48 = resample_poly(enhanced, 48000, 16000).astype(np.float32)
        print("timing", timing, flush=True)
        out_scores = dnsmos_scores(enhanced, 16000)
        print("output DNSMOS", out_scores, flush=True)
        atten = active_attenuation(audio, out48, 48000)
        print("attenuation", atten, flush=True)
        results[key] = {
            "input_dnsmos": input_scores,
            "output_dnsmos": out_scores,
            "timing": timing,
            "attenuation": atten,
            "out_duration_s": round(float(len(enhanced) / 16000), 3),
        }

    with open(os.path.join(OUT, "ulunas_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("\nSaved", os.path.join(OUT, "ulunas_results.json"))


if __name__ == "__main__":
    main()

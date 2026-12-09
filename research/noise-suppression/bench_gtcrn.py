"""Benchmark GTCRN (sherpa-onnx, 16 kHz) on the user's recordings."""

from __future__ import annotations

import json
import os
import time

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly
from speechmos import dnsmos

import sherpa_onnx

ROOT = r"C:\Users\TTW\Documents\录音"
OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
MODEL = os.path.expandvars(r"%TEMP%\gtcrn_simple.onnx")
FILES = {
    "speech_env": os.path.join(ROOT, "人声+环境声", "人声+环境声.wav"),
    "noise_only": os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav"),
    "noise_speech_env": os.path.join(ROOT, "噪音+人声+环境声", "噪音+人声+环境声.wav"),
}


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


def run_gtcrn(audio: np.ndarray, sr: int, block_ms: float = 10.0) -> tuple[np.ndarray, int, dict]:
    model_cfg = sherpa_onnx.OfflineSpeechDenoiserModelConfig(
        gtcrn=sherpa_onnx.OfflineSpeechDenoiserGtcrnModelConfig(model=MODEL),
        num_threads=1,
        debug=False,
        provider="cpu",
    )
    denoiser = sherpa_onnx.OnlineSpeechDenoiser(sherpa_onnx.OnlineSpeechDenoiserConfig(model=model_cfg))
    block = int(sr * block_ms / 1000)
    outputs = []
    times = []
    out_sr = None
    for start in range(0, len(audio), block):
        chunk = audio[start:start + block]
        t0 = time.perf_counter()
        result = denoiser(np.asarray(chunk, dtype=np.float32), sample_rate=sr)
        times.append((time.perf_counter() - t0) * 1000.0)
        out_sr = result.sample_rate
        if len(result.samples):
            outputs.append(np.asarray(result.samples, dtype=np.float32))
    tail = denoiser.flush()
    if len(tail.samples):
        outputs.append(np.asarray(tail.samples, dtype=np.float32))
        out_sr = tail.sample_rate
    enhanced = np.concatenate(outputs) if outputs else np.zeros(0, dtype=np.float32)
    times = np.array(times[2:])
    timing = {
        "blocks": int(len(times)),
        "mean_ms": round(float(np.mean(times)), 3),
        "p95_ms": round(float(np.percentile(times, 95)), 3),
        "p99_ms": round(float(np.percentile(times, 99)), 3),
        "max_ms": round(float(np.max(times)), 3),
        "rtf": round(float(np.mean(times) / block_ms), 4),
        "audio_s": round(float(len(audio) / sr), 3),
        "out_sr": int(out_sr or 0),
        "out_s": round(float(len(enhanced) / (out_sr or 1)), 3),
    }
    return enhanced, int(out_sr or 16000), timing


def main() -> None:
    os.makedirs(OUT, exist_ok=True)
    results = {}
    for key, path in FILES.items():
        print(f"\n=== {key} ===", flush=True)
        audio, sr = load_mono(path)
        input_scores = dnsmos_scores(audio, sr)
        print("input DNSMOS", input_scores, flush=True)

        enhanced, out_sr, timing = run_gtcrn(audio, sr)
        out48 = resample_poly(enhanced, 48000, out_sr).astype(np.float32)
        sf.write(os.path.join(OUT, f"{key}_gtcrn.wav"), out48, 48000, subtype="PCM_16")
        print("timing", timing, flush=True)
        out_scores = dnsmos_scores(enhanced, out_sr)
        print("output DNSMOS", out_scores, flush=True)
        atten = active_attenuation(audio, out48, 48000)
        print("attenuation", atten, flush=True)
        results[key] = {
            "input_dnsmos": input_scores,
            "output_dnsmos": out_scores,
            "timing": timing,
            "attenuation": atten,
        }

    with open(os.path.join(OUT, "gtcrn_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("\nSaved", os.path.join(OUT, "gtcrn_results.json"))


if __name__ == "__main__":
    main()

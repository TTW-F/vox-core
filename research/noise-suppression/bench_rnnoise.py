"""Benchmark RNNoise (official C implementation) on the user's recordings.

Matches the project's 48 kHz / 480-sample framing and reports the same
DNSMOS and attenuation metrics as the DPDFNet benchmark.
"""

from __future__ import annotations

import json
import os
import time

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly

from pyrnnoise.rnnoise import FRAME_SIZE, create, destroy, process_frame
from speechmos import dnsmos

ROOT = r"C:\Users\TTW\Documents\录音"
OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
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


def run_rnnoise(audio: np.ndarray, sr: int, frame_ms: float = 10.0) -> tuple[np.ndarray, dict]:
    assert sr == 48000, "RNNoise benchmark expects 48 kHz"
    frame = int(sr * frame_ms / 1000)
    assert frame == FRAME_SIZE
    states = [create()]
    outputs = []
    times = []
    for start in range(0, len(audio), frame):
        chunk = audio[start:start + frame]
        if len(chunk) < frame:
            chunk = np.pad(chunk, (0, frame - len(chunk)))
        pcm = np.clip(chunk * 32768.0, -32768.0, 32767.0).astype(np.int16).reshape(1, frame)
        t0 = time.perf_counter()
        denoised, _ = process_frame(states, pcm)
        times.append((time.perf_counter() - t0) * 1000.0)
        outputs.append(np.asarray(denoised).reshape(-1).astype(np.float32) / 32768.0)
    destroy(states[0])
    enhanced = np.concatenate(outputs)[: len(audio)]
    times = np.array(times[2:])
    return enhanced, {
        "blocks": int(len(times)),
        "mean_ms": round(float(np.mean(times)), 4),
        "p95_ms": round(float(np.percentile(times, 95)), 4),
        "p99_ms": round(float(np.percentile(times, 99)), 4),
        "max_ms": round(float(np.max(times)), 4),
        "rtf": round(float(np.mean(times) / frame_ms), 4),
        "total_wall_s": round(float(np.sum(times) / 1000.0), 3),
        "audio_s": round(float(len(audio) / sr), 3),
        "speedup": round(float((len(audio) / sr) / (np.sum(times) / 1000.0)), 1),
    }


def main() -> None:
    os.makedirs(OUT, exist_ok=True)
    results = {}
    for key, path in FILES.items():
        print(f"\n=== {key} ===", flush=True)
        audio, sr = load_mono(path)
        input_scores = dnsmos_scores(audio, sr)
        print("input DNSMOS", input_scores, flush=True)

        enhanced, timing = run_rnnoise(audio, sr)
        sf.write(os.path.join(OUT, f"{key}_rnnoise.wav"), enhanced, sr, subtype="PCM_16")
        print("timing", timing, flush=True)
        out_scores = dnsmos_scores(enhanced, sr)
        print("output DNSMOS", out_scores, flush=True)
        atten = active_attenuation(audio, enhanced, sr)
        print("attenuation", atten, flush=True)
        results[key] = {
            "input_dnsmos": input_scores,
            "output_dnsmos": out_scores,
            "timing": timing,
            "attenuation": atten,
        }

    with open(os.path.join(OUT, "rnnoise_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("\nSaved", os.path.join(OUT, "rnnoise_results.json"))


if __name__ == "__main__":
    main()

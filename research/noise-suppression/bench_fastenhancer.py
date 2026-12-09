"""Benchmark FastEnhancer (ICASSP 2026) wav2wav ONNX on the user's recordings.

Model: 48 kHz, 512-sample hop (10.67 ms), built-in STFT/iSTFT + streaming caches.
Algorithmic delay: 512 samples (10.67 ms) via input/output cache.
"""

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
TOOLS = r"D:\AAA-BianShen\research\noise-suppression\tools"
FILES = {
    "speech_env": os.path.join(ROOT, "人声+环境声", "人声+环境声.wav"),
    "noise_only": os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav"),
    "noise_speech_env": os.path.join(ROOT, "噪音+人声+环境声", "噪音+人声+环境声.wav"),
}
MODELS = {"tiny": "fastenhancer_t.onnx", "base": "fastenhancer_b.onnx", "small": "fastenhancer_s.onnx"}
HOP = 512
SR = 48000


def load_mono(path: str) -> np.ndarray:
    audio, sr = sf.read(path, dtype="float32", always_2d=False)
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    assert sr == SR, (path, sr)
    return audio.astype(np.float32)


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


def active_attenuation(inp: np.ndarray, out: np.ndarray, sr: int) -> dict:
    hop = int(sr * 0.020)
    n = min(len(inp), len(out)) // hop
    fi = 10 * np.log10(np.mean(inp[: n * hop].reshape(n, hop) ** 2, axis=1) + 1e-12)
    fo = 10 * np.log10(np.mean(out[: n * hop].reshape(n, hop) ** 2, axis=1) + 1e-12)
    active = fi > np.percentile(fi, 40)
    loud = fi > np.percentile(fi, 75)
    delta = fo - fi
    return {
        "overall_delta_db": round(float(np.mean(delta)), 2),
        "active_delta_db": round(float(np.mean(delta[active])), 2),
        "loud_delta_db": round(float(np.mean(delta[loud])), 2),
        "keyboard_band_delta_db": round(
            band_db(out, sr, 1000, 4000) - band_db(inp, sr, 1000, 4000), 2
        ),
    }


def run_model(audio: np.ndarray, model_path: str) -> tuple[np.ndarray, dict]:
    so = ort.SessionOptions()
    so.intra_op_num_threads = 1
    so.inter_op_num_threads = 1
    so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    sess = ort.InferenceSession(model_path, sess_options=so, providers=["CPUExecutionProvider"])
    inputs = sess.get_inputs()
    caches = {
        i.name: np.zeros(i.shape, dtype=np.float32)
        for i in inputs
        if i.name.startswith("cache_in_")
    }
    names_in = [i.name for i in inputs]
    names_out = [o.name for o in sess.get_outputs()]
    cache_out_names = [n for n in names_out if n.startswith("cache_out_")]

    n_frames = int(np.ceil(len(audio) / HOP))
    padded = np.zeros((n_frames + 1) * HOP, dtype=np.float32)
    padded[: len(audio)] = audio
    out = np.zeros_like(padded)
    times = []
    for i in range(n_frames + 1):
        chunk = padded[i * HOP : (i + 1) * HOP].reshape(1, HOP)
        feed = {"wav_in": chunk, **caches}
        t0 = time.perf_counter()
        results = sess.run(None, feed)
        times.append((time.perf_counter() - t0) * 1000.0)
        res = dict(zip(names_out, results))
        out[i * HOP : (i + 1) * HOP] = res["wav_out"].reshape(-1)
        for n in cache_out_names:
            caches[n.replace("cache_out_", "cache_in_")] = res[n]
    times = np.array(times[2:])  # discard warmup
    # model output is delayed by HOP samples; align back to input
    aligned = out[HOP : HOP + len(audio)]
    timing = {
        "frames": int(len(times)),
        "frame_ms": round(HOP / SR * 1000, 3),
        "mean_ms": round(float(np.mean(times)), 3),
        "p95_ms": round(float(np.percentile(times, 95)), 3),
        "p99_ms": round(float(np.percentile(times, 99)), 3),
        "max_ms": round(float(np.max(times)), 3),
        "rtf": round(float(np.mean(times) / (HOP / SR * 1000)), 4),
        "algorithmic_delay_ms": round(HOP / SR * 1000, 2),
    }
    return aligned.astype(np.float32), timing


def main() -> None:
    os.makedirs(OUT, exist_ok=True)
    results = {}
    for size, fname in MODELS.items():
        model_path = os.path.join(TOOLS, fname)
        print(f"\n######## {size} ########", flush=True)
        for key, path in FILES.items():
            print(f"\n=== {key} / {size} ===", flush=True)
            audio = load_mono(path)
            inp_scores = dnsmos_scores(audio, SR)
            enhanced, timing = run_model(audio, model_path)
            sf.write(os.path.join(OUT, f"{key}_fastenhancer_{size}.wav"), enhanced, SR, subtype="PCM_16")
            out_scores = dnsmos_scores(enhanced, SR)
            atten = active_attenuation(audio, enhanced, SR)
            print("input DNSMOS", inp_scores, flush=True)
            print("timing", timing, flush=True)
            print("output DNSMOS", out_scores, flush=True)
            print("attenuation", atten, flush=True)
            results[f"{key}_{size}"] = {
                "input_dnsmos": inp_scores,
                "output_dnsmos": out_scores,
                "timing": timing,
                "attenuation": atten,
            }
    with open(os.path.join(OUT, "fastenhancer_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)
    print("\nSaved", os.path.join(OUT, "fastenhancer_results.json"))


if __name__ == "__main__":
    main()

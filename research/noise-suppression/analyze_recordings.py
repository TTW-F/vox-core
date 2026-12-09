"""Analyze the three user-provided WAV recordings with numpy only.

Prints a compact acoustic profile per file:
- format, per-channel RMS / peak / crest
- 10 ms frame-energy distribution and silence ratio
- band-energy split for quiet vs loud frames
- stereo similarity, and cross-file correlation for speech alignment
"""

from __future__ import annotations

import json
import os
import wave

import numpy as np

ROOT = r"C:\Users\TTW\Documents\录音"
FILES = {
    "speech_env": os.path.join(ROOT, "人声+环境声", "人声+环境声.wav"),
    "noise_only": os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav"),
    "noise_speech_env": os.path.join(ROOT, "噪音+人声+环境声", "噪音+人声+环境声.wav"),
}


def load(path: str) -> tuple[np.ndarray, int]:
    with wave.open(path, "rb") as w:
        sr = w.getframerate()
        channels = w.getnchannels()
        width = w.getsampwidth()
        raw = w.readframes(w.getnframes())
    if width != 2:
        raise ValueError(f"{path}: unsupported sampwidth {width}")
    data = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    if channels > 1:
        data = data.reshape(-1, channels)
    return data, sr


def db(x: float) -> float:
    return 20.0 * np.log10(max(float(x), 1e-12))


def frame_db(signal: np.ndarray, sr: int, frame_ms: float = 10.0) -> np.ndarray:
    hop = int(sr * frame_ms / 1000)
    n = signal.shape[0] // hop
    frames = signal[: n * hop].reshape(n, hop)
    rms = np.sqrt(np.mean(frames ** 2, axis=1) + 1e-12)
    return 20.0 * np.log10(rms + 1e-12)


def band_energy(signal: np.ndarray, sr: int, bands: list[tuple[float, float]]) -> list[float]:
    spectrum = np.abs(np.fft.rfft(signal * np.hanning(signal.shape[0])))
    freqs = np.fft.rfftfreq(signal.shape[0], 1.0 / sr)
    total = float(np.sum(spectrum ** 2)) + 1e-12
    out = []
    for lo, hi in bands:
        mask = (freqs >= lo) & (freqs < hi)
        out.append(float(np.sum(spectrum[mask] ** 2)) / total)
    return out


def profile(name: str, data: np.ndarray, sr: int) -> dict:
    mono = data.mean(axis=1) if data.ndim > 1 else data
    result: dict = {
        "name": name,
        "sr": sr,
        "duration_s": round(mono.shape[0] / sr, 3),
        "channels": int(data.shape[1]) if data.ndim > 1 else 1,
        "rms_dbfs": round(db(np.sqrt(np.mean(mono ** 2))), 2),
        "peak_dbfs": round(db(np.max(np.abs(mono))), 2),
        "crest_db": round(db(np.max(np.abs(mono))) - db(np.sqrt(np.mean(mono ** 2))), 2),
    }
    if data.ndim > 1 and data.shape[1] > 1:
        corr = float(np.corrcoef(data[:, 0], data[:, 1])[0, 1])
        result["stereo_corr"] = round(corr, 4)
        result["channel_rms_db"] = [round(db(np.sqrt(np.mean(data[:, c] ** 2))), 2) for c in range(data.shape[1])]

    fdb = frame_db(mono, sr)
    q = np.percentile(fdb, [5, 10, 25, 50, 75, 90, 95, 99])
    result["frame_db_percentiles"] = [round(float(x), 2) for x in q]
    result["silence_ratio_below_-45db"] = round(float(np.mean(fdb < -45.0)), 3)
    result["active_ratio_above_-35db"] = round(float(np.mean(fdb > -35.0)), 3)

    # quiet vs loud frames for spectral band split
    quiet_idx = np.where(fdb <= np.percentile(fdb, 20))[0]
    loud_idx = np.where(fdb >= np.percentile(fdb, 80))[0]
    hop = int(sr * 0.01)
    quiet = np.concatenate([mono[i * hop:(i + 1) * hop] for i in quiet_idx[:400]])
    loud = np.concatenate([mono[i * hop:(i + 1) * hop] for i in loud_idx[:400]])
    bands = [(0, 200), (200, 500), (500, 1000), (1000, 2000), (2000, 4000), (4000, 8000), (8000, 16000), (16000, 24000)]
    labels = [f"{lo}-{hi}" for lo, hi in bands]
    result["quiet_band_ratio"] = dict(zip(labels, [round(x, 4) for x in band_energy(quiet, sr, bands)]))
    result["loud_band_ratio"] = dict(zip(labels, [round(x, 4) for x in band_energy(loud, sr, bands)]))

    # transient density: frames whose energy jumps > 12 dB vs previous 3-frame median
    env = fdb
    baseline = np.array([np.median(env[max(0, i - 3):i + 1]) for i in range(len(env))])
    result["transient_frames"] = int(np.sum(env - baseline > 12.0))
    return result


def main() -> None:
    profiles = {}
    audio = {}
    for key, path in FILES.items():
        data, sr = load(path)
        audio[key] = data.mean(axis=1) if data.ndim > 1 else data
        profiles[key] = profile(key, data, sr)

    # cross-correlate speech_env against noise_speech_env to check shared speech take
    a = audio["speech_env"]
    b = audio["noise_speech_env"]
    n = min(len(a), len(b))
    # coarse alignment over +/- 10 s using FFT correlation
    max_lag = int(10 * profiles["speech_env"]["sr"])
    a_pad = np.zeros(len(b) + 2 * max_lag, dtype=np.float32)
    a_pad[max_lag:max_lag + len(a)] = a[:n]
    nfft = 1 << int(np.ceil(np.log2(len(b) + 2 * max_lag + len(a))))
    A = np.fft.rfft(a_pad, nfft)
    B = np.fft.rfft(b, nfft)
    cc = np.fft.irfft(B * np.conj(A), nfft)[: len(b) + max_lag]
    lag = int(np.argmax(np.abs(cc)) - max_lag)
    profiles["alignment"] = {
        "best_lag_samples": lag,
        "best_lag_ms": round(lag / 48.0, 2),
        "peak_corr": round(float(np.max(np.abs(cc)) / (np.linalg.norm(a_pad) * np.linalg.norm(b) + 1e-9)), 4),
    }

    print(json.dumps(profiles, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()

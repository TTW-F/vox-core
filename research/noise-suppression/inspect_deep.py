"""Deeper acoustic inspection: LTAS, modulation, pitch, envelope alignment."""

from __future__ import annotations

import os
import wave

import numpy as np

ROOT = r"C:\Users\TTW\Documents\录音"
FILES = {
    "speech_env": os.path.join(ROOT, "人声+环境声", "人声+环境声.wav"),
    "noise_only": os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav"),
    "noise_speech_env": os.path.join(ROOT, "噪音+人声+环境声", "噪音+人声+环境声.wav"),
}


def load_mono(path: str) -> tuple[np.ndarray, int]:
    with wave.open(path, "rb") as w:
        sr = w.getframerate()
        raw = w.readframes(w.getnframes())
    x = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    if w.getnchannels() > 1:
        x = x.reshape(-1, w.getnchannels()).mean(axis=1)
    return x, sr


def envelope(x: np.ndarray, sr: int, win_ms: float = 10.0) -> np.ndarray:
    hop = int(sr * win_ms / 1000)
    n = len(x) // hop
    frames = x[: n * hop].reshape(n, hop)
    return np.sqrt(np.mean(frames ** 2, axis=1) + 1e-12)


def ltas(x: np.ndarray, sr: int) -> tuple[np.ndarray, np.ndarray]:
    nfft = 4096
    hop = 2048
    n = 1 + (len(x) - nfft) // hop
    window = np.hanning(nfft)
    acc = np.zeros(nfft // 2 + 1)
    for i in range(n):
        seg = x[i * hop: i * hop + nfft] * window
        acc += np.abs(np.fft.rfft(seg)) ** 2
    acc /= max(n, 1)
    freqs = np.fft.rfftfreq(nfft, 1.0 / sr)
    return freqs, 10 * np.log10(acc + 1e-12)


def band_ratio(freqs: np.ndarray, spec_db: np.ndarray, lo: float, hi: float, total: float) -> float:
    mask = (freqs >= lo) & (freqs < hi)
    power = np.sum(10 ** (spec_db[mask] / 10))
    return float(power / total)


def spectral_peaks(freqs: np.ndarray, spec_db: np.ndarray, lo: float = 20, hi: float = 2000, k: int = 6) -> list[tuple[float, float]]:
    mask = (freqs >= lo) & (freqs <= hi)
    f = freqs[mask]
    s = spec_db[mask]
    idx = np.argsort(s)[-k:][::-1]
    return [(round(float(f[i]), 1), round(float(s[i]), 1)) for i in idx]


def pitch_track(x: np.ndarray, sr: int) -> dict:
    """Autocorrelation F0 on 40 ms frames, only for loud frames."""
    flen = int(0.04 * sr)
    hop = int(0.01 * sr)
    f0s = []
    energies = []
    for start in range(0, len(x) - flen, hop):
        seg = x[start:start + flen]
        energy = np.sqrt(np.mean(seg ** 2))
        if energy < 0.005:
            continue
        seg = seg - seg.mean()
        ac = np.correlate(seg, seg, mode="full")[flen - 1:]
        ac /= ac[0] + 1e-9
        lo, hi = int(sr / 400), int(sr / 60)
        if hi >= len(ac):
            continue
        lag = lo + int(np.argmax(ac[lo:hi]))
        if ac[lag] > 0.45:
            f0s.append(sr / lag)
        energies.append(energy)
    if not f0s:
        return {"voiced_frames": 0}
    f0 = np.array(f0s)
    return {
        "voiced_frames": len(f0s),
        "f0_median": round(float(np.median(f0)), 1),
        "f0_p10": round(float(np.percentile(f0, 10)), 1),
        "f0_p90": round(float(np.percentile(f0, 90)), 1),
    }


def modulation_depth(x: np.ndarray, sr: int) -> dict:
    """Envelope modulation spectrum in speech band 300-3000 Hz, 2-8 Hz."""
    from numpy.fft import rfft, rfftfreq  # local import for clarity

    # band-pass via FFT filtering
    n = len(x)
    spec = rfft(x)
    freqs = rfftfreq(n, 1.0 / sr)
    band = np.zeros_like(spec)
    mask = (freqs >= 300) & (freqs <= 3000)
    band[mask] = spec[mask]
    y = np.fft.irfft(band, n)
    env = np.abs(y)
    # smooth envelope at 100 Hz then analyze
    win = int(sr / 100)
    env = np.convolve(env, np.ones(win) / win, mode="same")
    env = env - env.mean()
    es = np.abs(rfft(env))
    ef = rfftfreq(len(env), 1.0 / sr)
    m = (ef >= 2) & (ef <= 8)
    if np.sum(es[m]) == 0:
        return {"mod_2_8_ratio": 0.0, "peak_hz": 0.0}
    peak = ef[m][int(np.argmax(es[m]))]
    return {
        "mod_2_8_ratio": round(float(np.sum(es[m]) / (np.sum(es) + 1e-9)), 3),
        "peak_hz": round(float(peak), 2),
    }


def envelope_alignment(a: np.ndarray, sr: int, b: np.ndarray) -> dict:
    ea = envelope(a, sr, 10)
    eb = envelope(b, sr, 10)
    ea = (ea - ea.mean()) / (ea.std() + 1e-9)
    eb = (eb - eb.mean()) / (eb.std() + 1e-9)
    # FFT cross-correlation, search up to 10 s
    n = 1 << int(np.ceil(np.log2(len(ea) + len(eb))))
    cc = np.fft.irfft(np.fft.rfft(eb, n) * np.conj(np.fft.rfft(ea, n)), n)
    max_lag_frames = int(10 * 100)
    lags = np.concatenate([cc[-max_lag_frames:], cc[:max_lag_frames + 1]])
    lag_idx = int(np.argmax(lags))
    lag = lag_idx - max_lag_frames
    return {
        "best_lag_ms": round(lag * 10.0, 1),
        "peak_corr": round(float(np.max(lags) / len(ea)), 3),
    }


def main() -> None:
    data = {}
    sr = None
    for key, path in FILES.items():
        x, sr = load_mono(path)
        data[key] = x
        freqs, spec = ltas(x, sr)
        total = float(np.sum(10 ** (spec / 10)))
        print(f"\n=== {key} ({len(x)/sr:.2f}s) ===")
        print("spectral peaks 20-2000Hz (Hz, dB):", spectral_peaks(freqs, spec))
        print("band ratios:", {
            "0-200": round(band_ratio(freqs, spec, 0, 200, total), 3),
            "200-500": round(band_ratio(freqs, spec, 200, 500, total), 3),
            "500-1000": round(band_ratio(freqs, spec, 500, 1000, total), 3),
            "1000-3000": round(band_ratio(freqs, spec, 1000, 3000, total), 3),
            "3000-8000": round(band_ratio(freqs, spec, 3000, 8000, total), 3),
            "8000-16000": round(band_ratio(freqs, spec, 8000, 16000, total), 3),
        })
        print("pitch:", pitch_track(x, sr))
        print("modulation:", modulation_depth(x, sr))

    assert sr is not None
    print("\n=== envelope alignment speech_env vs noise_speech_env ===")
    print(envelope_alignment(data["speech_env"], sr, data["noise_speech_env"]))
    print("=== envelope alignment noise_only vs noise_speech_env ===")
    print(envelope_alignment(data["noise_only"], sr, data["noise_speech_env"]))


if __name__ == "__main__":
    main()

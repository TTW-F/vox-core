from __future__ import annotations

import json
import os
import sys

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly
from speechmos import dnsmos

ROOT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
INPUT = os.path.join(ROOT, "mix_mono.wav")


def load(path: str) -> np.ndarray:
    audio, sr = sf.read(path, dtype="float32", always_2d=False)
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    assert sr == 48000, (path, sr)
    return audio.astype(np.float32)


def dnsmos_scores(audio: np.ndarray) -> dict:
    if len(audio) == 0:
        return {}
    resampled = resample_poly(audio, 16000, 48000).astype(np.float32)
    result = dnsmos.run(resampled, sr=16000)
    return {k: round(float(v), 3) for k, v in result.items() if k.endswith("_mos")}


def band_db(audio: np.ndarray, lo: float, hi: float) -> float:
    spectrum = np.fft.rfft(audio)
    freqs = np.fft.rfftfreq(len(audio), 1.0 / 48000.0)
    mask = (freqs >= lo) & (freqs < hi)
    power = float(np.sum(np.abs(spectrum[mask]) ** 2)) + 1e-12
    return 10 * np.log10(power)


def frame_rms_db(audio: np.ndarray, frame_ms: float = 20.0) -> np.ndarray:
    hop = int(48000 * frame_ms / 1000)
    n = len(audio) // hop
    frames = audio[: n * hop].reshape(n, hop)
    return 10 * np.log10(np.mean(frames ** 2, axis=1) + 1e-12)


def active_attenuation(inp: np.ndarray, out: np.ndarray) -> dict:
    fi = frame_rms_db(inp)
    fo = frame_rms_db(out[: len(inp)])
    n = min(len(fi), len(fo))
    fi, fo = fi[:n], fo[:n]
    active = fi > np.percentile(fi, 40)
    loud = fi > np.percentile(fi, 75)
    delta = fo - fi
    return {
        "overall_delta_db": round(float(np.mean(delta)), 2),
        "active_delta_db": round(float(np.mean(delta[active])), 2),
        "loud_delta_db": round(float(np.mean(delta[loud])), 2),
        "keyboard_band_delta_db": round(band_db(out[: len(inp)], 1000, 4000) - band_db(inp, 1000, 4000), 2),
    }


def main() -> None:
    inp = load(INPUT)
    results = {"input": {"dnsmos": dnsmos_scores(inp), "duration_s": round(len(inp) / 48000, 3)}}
    for name in sys.argv[1:]:
        out = load(os.path.join(ROOT, name))
        n = min(len(inp), len(out))
        results[name] = {
            "dnsmos": dnsmos_scores(out),
            "attenuation": active_attenuation(inp[:n], out[:n]),
        }
    print(json.dumps(results, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()

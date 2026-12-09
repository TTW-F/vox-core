"""FastEnhancer (Small) on controlled synthetic mixtures, same protocol as bench_synthetic."""

from __future__ import annotations

import json
import os

import numpy as np
import soundfile as sf
from pystoi import stoi

from bench_fastenhancer import dnsmos_scores, run_model
from bench_synthetic import align

OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
MODEL = r"D:\AAA-BianShen\research\noise-suppression\tools\fastenhancer_s.onnx"


def si_sdr(ref: np.ndarray, est: np.ndarray) -> float:
    ref = ref - ref.mean()
    est = est - est.mean()
    alpha = np.dot(est, ref) / (np.dot(ref, ref) + 1e-12)
    target = alpha * ref
    noise = est - target
    return float(10 * np.log10(np.sum(target ** 2) / (np.sum(noise ** 2) + 1e-12)))


def main() -> None:
    results = {}
    for snr in (0, 5, 10):
        path = os.path.join(OUT, f"synthetic_{snr}db.wav")
        audio, sr = sf.read(path, dtype="float32")
        if audio.ndim > 1:
            audio = audio.mean(axis=1)
        ref, _ = sf.read(os.path.join(r"C:\Users\TTW\Documents\录音", "人声+环境声", "人声+环境声.wav"), dtype="float32")
        if ref.ndim > 1:
            ref = ref.mean(axis=1)
        # mixture is built from ref repeated; truncate ref to mixture length
        ref = ref[: len(audio)]
        enhanced, timing = run_model(audio.astype(np.float32), MODEL)
        est, lag = align(ref, enhanced, sr)
        n = min(len(ref), len(est))
        ref2, est2 = ref[:n], est[:n]
        st = stoi(ref2, est2, sr, extended=False)
        sdr = si_sdr(ref2, est2)
        mos = dnsmos_scores(est2, sr)
        sf.write(os.path.join(OUT, f"synthetic_{snr}db_fastenhancer_small.wav"), enhanced, sr, subtype="PCM_16")
        print(snr, "STOI", round(st, 4), "SI-SDR", round(sdr, 2), "DNSMOS", mos, "timing", timing, "lag", lag, flush=True)
        results[str(snr)] = {"stoi": round(st, 4), "si_sdr": round(sdr, 2), "dnsmos": mos, "timing": timing, "lag": int(lag)}
    with open(os.path.join(OUT, "fastenhancer_synth_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)


if __name__ == "__main__":
    main()

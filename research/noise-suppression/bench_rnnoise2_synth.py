"""RNNoise 0.2 (AVX2 release via rnnoise2) on controlled synthetic mixtures."""

from __future__ import annotations

import json
import os
import subprocess

import numpy as np
import soundfile as sf
from pystoi import stoi

from bench_fastenhancer import dnsmos_scores
from bench_synthetic import align, si_sdr

OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
EXE = r"D:\AAA-BianShen\research\noise-suppression\rnnoise2-probe\target\release\rnnoise2-probe.exe"
REF = os.path.join(r"C:\Users\TTW\Documents\录音", "人声+环境声", "人声+环境声.wav")


def main() -> None:
    ref, sr = sf.read(REF, dtype="float32")
    if ref.ndim > 1:
        ref = ref.mean(axis=1)
    results = {}
    for snr in (0, 5, 10):
        inp = os.path.join(OUT, f"synthetic_{snr}db.wav")
        raw = os.path.join(OUT, f"synthetic_{snr}db_rnnoise2_raw.wav")
        subprocess.run([EXE, inp, raw], check=True)
        audio, _ = sf.read(inp, dtype="float32")
        if audio.ndim > 1:
            audio = audio.mean(axis=1)
        y, _ = sf.read(raw, dtype="float32")
        est, lag = align(ref[: len(audio)], y, sr)
        n = min(len(est), len(audio))
        st = stoi(ref[:n], est[:n], sr, extended=False)
        sdr = si_sdr(ref[:n], est[:n])
        mos = dnsmos_scores(est[:n], sr)
        aligned = os.path.join(OUT, f"synthetic_{snr}db_rnnoise2.wav")
        sf.write(aligned, est[:n], sr, subtype="PCM_16")
        print(snr, "STOI", round(st, 4), "SI-SDR", round(sdr, 2), "DNSMOS", mos, "lag_ms", round(lag / 48, 2), flush=True)
        results[str(snr)] = {"stoi": round(st, 4), "si_sdr": round(sdr, 2), "dnsmos": mos, "lag_ms": round(lag / 48, 2)}
    with open(os.path.join(OUT, "rnnoise2_synth_results.json"), "w", encoding="utf-8") as f:
        json.dump(results, f, ensure_ascii=False, indent=2)


if __name__ == "__main__":
    main()

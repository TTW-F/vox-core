"""Controlled synthetic mixtures (speech + real keyboard noise) for intrusive metrics.

Speech reference: 人声+环境声.wav (treated as the target, includes its own low
ambient floor). Noise: 键盘和鼠标点击噪音.wav. Mix at 0/5/10 dB SNR, process
with each candidate, align, and report STOI / SI-SDR / DNSMOS.
"""

from __future__ import annotations

import json
import os
import subprocess
import tempfile

import numpy as np
import soundfile as sf
from scipy.signal import butter, resample_poly, sosfilt
from speechmos import dnsmos
from pystoi import stoi

import sherpa_onnx
import onnxruntime as ort

ROOT = r"C:\Users\TTW\Documents\录音"
OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
GTCRN = os.path.expandvars(r"%TEMP%\gtcrn_simple.onnx")
ULUNAS = r"D:\AAA-BianShen\research\noise-suppression\tools\ulunas_stream_simple.onnx"
RNNOISE_EXE = r"D:\AAA-BianShen\research\noise-suppression\rnnoise-probe\target\release\rnnoise-probe.exe"
DPDFNET = os.path.join(os.path.expandvars(r"%LOCALAPPDATA%"), "dpdfnet", "models", "dpdfnet2_48khz_hr.onnx")

REF_PATH = os.path.join(ROOT, "人声+环境声", "人声+环境声.wav")
NOISE_PATH = os.path.join(ROOT, "噪音", "键盘和鼠标点击噪音.wav")


def load_mono(path: str) -> tuple[np.ndarray, int]:
    audio, sr = sf.read(path, dtype="float32", always_2d=False)
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    return audio.astype(np.float32), sr


def frame_rms(audio: np.ndarray, sr: int, ms: float = 20.0) -> np.ndarray:
    hop = int(sr * ms / 1000)
    n = len(audio) // hop
    return np.sqrt(np.mean(audio[: n * hop].reshape(n, hop) ** 2, axis=1) + 1e-12)


def active_rms(audio: np.ndarray, sr: int) -> float:
    r = frame_rms(audio, sr)
    active = r[r > np.percentile(r, 50)]
    return float(np.sqrt(np.mean(active ** 2)))


def dnsmos_scores(audio: np.ndarray, sr: int) -> dict:
    if sr != 16000:
        audio = resample_poly(audio, 16000, sr).astype(np.float32)
    audio = np.clip(audio, -1.0, 1.0)
    result = dnsmos.run(audio, sr=16000)
    return {k: round(float(v), 3) for k, v in result.items() if k.endswith("_mos")}


def align(ref: np.ndarray, out: np.ndarray, sr: int, max_lag_ms: float = 80.0) -> tuple[np.ndarray, int]:
    """Coarse envelope alignment + fine waveform refinement."""
    hop = int(sr * 0.005)
    def env(a):
        n = len(a) // hop
        return np.sqrt(np.mean(a[: n * hop].reshape(n, hop) ** 2, axis=1) + 1e-12)
    er, eo = env(ref), env(out)
    er = (er - er.mean()) / (er.std() + 1e-9)
    eo = (eo - eo.mean()) / (eo.std() + 1e-9)
    n = min(len(er), len(eo))
    er, eo = er[:n], eo[:n]
    c = np.correlate(eo, er, mode="full")
    lags = np.arange(-len(er) + 1, len(eo))
    mask = np.abs(lags) <= int(max_lag_ms / 5)
    c, lags = c[mask], lags[mask]
    coarse = int(lags[np.argmax(c)] * hop)
    # fine search around coarse lag using band-limited waveform
    sos = butter(4, [300, 3000], btype="band", fs=sr, output="sos")
    rb = sosfilt(sos, ref)
    ob = sosfilt(sos, out)
    radius = hop
    best_lag, best_val = coarse, -1.0
    for lag in range(coarse - radius, coarse + radius + 1):
        if lag >= 0:
            a = rb[: len(rb) - lag]
            b = ob[lag:]
        else:
            a = rb[-lag:]
            b = ob[: len(ob) + lag]
        m = min(len(a), len(b))
        if m < sr // 2:
            continue
        val = float(np.dot(a[:m], b[:m]) / (np.linalg.norm(a[:m]) * np.linalg.norm(b[:m]) + 1e-9))
        if val > best_val:
            best_val, best_lag = val, lag
    shifted = np.zeros_like(ref)
    if best_lag >= 0:
        # out is delayed by best_lag: advance it
        shifted[: len(out) - best_lag] = out[best_lag:]
    else:
        # out is early: delay it
        shifted[-best_lag:] = out[: len(out) + best_lag]
    return shifted, best_lag


def si_sdr(ref: np.ndarray, est: np.ndarray) -> float:
    m = min(len(ref), len(est))
    r, e = ref[:m].astype(np.float64), est[:m].astype(np.float64)
    r = r - r.mean(); e = e - e.mean()
    alpha = np.dot(e, r) / (np.dot(r, r) + 1e-12)
    target = alpha * r
    noise = e - target
    return float(10 * np.log10((np.dot(target, target) + 1e-12) / (np.dot(noise, noise) + 1e-12)))


def stoi_score(ref: np.ndarray, est: np.ndarray, sr: int) -> float:
    if sr != 16000:
        ref = resample_poly(ref, 16000, sr).astype(np.float32)
        est = resample_poly(est, 16000, sr).astype(np.float32)
    m = min(len(ref), len(est))
    return float(stoi(ref[:m], est[:m], 16000, extended=False))


def lsd(ref: np.ndarray, est: np.ndarray, sr: int) -> float:
    """Log-spectral distance over speech-active frames (300-3400 Hz band)."""
    n_fft, hop = 512, 256
    if sr != 16000:
        ref = resample_poly(ref, 16000, sr).astype(np.float32)
        est = resample_poly(est, 16000, sr).astype(np.float32)
        sr = 16000
    m = min(len(ref), len(est))
    ref, est = ref[:m], est[:m]
    n = 1 + (m - n_fft) // hop
    win = np.hanning(n_fft)
    freqs = np.fft.rfftfreq(n_fft, 1 / sr)
    band = (freqs >= 300) & (freqs <= 3400)
    vals = []
    for i in range(n):
        r = np.abs(np.fft.rfft(ref[i * hop:i * hop + n_fft] * win))[band]
        e = np.abs(np.fft.rfft(est[i * hop:i * hop + n_fft] * win))[band]
        if np.sqrt(np.mean(r ** 2)) < 0.005:
            continue
        vals.append(np.mean((20 * np.log10(r + 1e-6) - 20 * np.log10(e + 1e-6)) ** 2))
    return float(np.sqrt(np.mean(vals))) if vals else float("nan")


def process_rnnoise(x: np.ndarray, sr: int) -> np.ndarray:
    """Use the exact nnnoiseless 0.5.2 build that vc-dsp links."""
    assert sr == 48000
    with tempfile.TemporaryDirectory() as tmp:
        src = os.path.join(tmp, "in.wav")
        dst = os.path.join(tmp, "out.wav")
        sf.write(src, np.stack([x, x], axis=1), sr, subtype="PCM_16")
        subprocess.run([RNNOISE_EXE, src, dst], check=True, capture_output=True)
        y, _ = sf.read(dst, dtype="float32", always_2d=False)
    if y.ndim > 1:
        y = y.mean(axis=1)
    return y.astype(np.float32)


def process_dpdfnet(x: np.ndarray, sr: int) -> tuple[np.ndarray, int]:
    cfg = sherpa_onnx.OfflineSpeechDenoiserModelConfig(
        dpdfnet=sherpa_onnx.OfflineSpeechDenoiserDpdfNetModelConfig(model=DPDFNET, attenuation_limit_db=0.0),
        num_threads=1, debug=False, provider="cpu",
    )
    d = sherpa_onnx.OnlineSpeechDenoiser(sherpa_onnx.OnlineSpeechDenoiserConfig(model=cfg))
    out = []
    for i in range(0, len(x), 480):
        r = d(np.asarray(x[i:i + 480], dtype=np.float32), sample_rate=sr)
        if len(r.samples):
            out.append(np.asarray(r.samples, dtype=np.float32))
    r = d.flush()
    if len(r.samples):
        out.append(np.asarray(r.samples, dtype=np.float32))
    return np.concatenate(out).astype(np.float32), 48000


def process_gtcrn(x: np.ndarray, sr: int) -> tuple[np.ndarray, int]:
    cfg = sherpa_onnx.OfflineSpeechDenoiserModelConfig(
        gtcrn=sherpa_onnx.OfflineSpeechDenoiserGtcrnModelConfig(model=GTCRN),
        num_threads=1, debug=False, provider="cpu",
    )
    d = sherpa_onnx.OnlineSpeechDenoiser(sherpa_onnx.OnlineSpeechDenoiserConfig(model=cfg))
    out = []
    for i in range(0, len(x), 480):
        r = d(np.asarray(x[i:i + 480], dtype=np.float32), sample_rate=sr)
        if len(r.samples):
            out.append(np.asarray(r.samples, dtype=np.float32))
    r = d.flush()
    if len(r.samples):
        out.append(np.asarray(r.samples, dtype=np.float32))
    return np.concatenate(out).astype(np.float32), 16000


def process_ulunas(x: np.ndarray, sr: int) -> tuple[np.ndarray, int]:
    from bench_ulunas import istft_center, stft_center
    x16 = resample_poly(x, 16000, sr).astype(np.float32)
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 1
    opts.inter_op_num_threads = 1
    session = ort.InferenceSession(ULUNAS, sess_options=opts, providers=["CPUExecutionProvider"])
    conv = np.zeros((1, 5358), dtype=np.float32)
    tfa = np.zeros((1, 402), dtype=np.float32)
    inter = np.zeros((1, 1056), dtype=np.float32)
    frames = stft_center(x16)
    out_frames = np.empty_like(frames)
    for t in range(frames.shape[0]):
        enh, conv, tfa, inter = session.run(
            ["enh", "conv_cache_out", "tfa_cache_out", "inter_cache_out"],
            {"mix": frames[t][None, :, None, :], "conv_cache": conv, "tfa_cache": tfa, "inter_cache": inter},
        )
        out_frames[t] = enh[0, :, 0, :]
    return istft_center(out_frames, len(x16)), 16000


def main() -> None:
    os.makedirs(OUT, exist_ok=True)
    ref, sr = load_mono(REF_PATH)
    noise, _ = load_mono(NOISE_PATH)
    # use a noise segment matching the reference length, starting at a dense-click region
    start = int(1.0 * sr)
    noise = noise[start:start + len(ref)]
    if len(noise) < len(ref):
        noise = np.pad(noise, (0, len(ref) - len(noise)))
    src_rms = active_rms(ref, sr)
    noise_rms = float(np.sqrt(np.mean(noise ** 2)) + 1e-12)

    rows = []
    for snr_db in [0, 5, 10]:
        gain = src_rms / noise_rms * (10 ** (-snr_db / 20))
        mix = (ref + noise * gain).astype(np.float32)
        sf.write(os.path.join(OUT, f"synthetic_{snr_db}db.wav"), mix, sr, subtype="PCM_16")
        methods = {
            "noisy": (mix, sr),
            "rnnoise": (process_rnnoise(mix, sr), sr),
            "dpdfnet2_48k": process_dpdfnet(mix, sr),
            "gtcrn": process_gtcrn(mix, sr),
            "ulunas": process_ulunas(mix, sr),
        }
        for name, (out, osr) in methods.items():
            if osr != sr:
                out = resample_poly(out, sr, osr).astype(np.float32)
            aligned, lag = align(ref, out, sr)
            sf.write(os.path.join(OUT, f"synthetic_{snr_db}db_{name}.wav"), aligned, sr, subtype="PCM_16")
            row = {
                "snr_db": snr_db,
                "method": name,
                "lag_ms": round(lag / sr * 1000, 2),
                "stoi": round(stoi_score(ref, aligned, sr), 4),
                "si_sdr_db": round(si_sdr(ref, aligned), 2),
                "lsd_db": round(lsd(ref, aligned, sr), 2),
                "dnsmos": dnsmos_scores(aligned, sr),
            }
            print(row, flush=True)
            rows.append(row)

    with open(os.path.join(OUT, "synthetic_results.json"), "w", encoding="utf-8") as f:
        json.dump(rows, f, ensure_ascii=False, indent=2)
    print("Saved synthetic_results.json")


if __name__ == "__main__":
    main()

"""Generate charts for the noise-suppression research report."""

from __future__ import annotations

import json
import os

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
import soundfile as sf
from matplotlib import font_manager
from scipy.signal import spectrogram

OUT = r"D:\AAA-BianShen\research\noise-suppression\outputs"
CHART = r"D:\AAA-BianShen\research\noise-suppression\charts"
os.makedirs(CHART, exist_ok=True)

FONT = r"C:\Windows\Fonts\msyh.ttc"
if os.path.exists(FONT):
    font_manager.fontManager.addfont(FONT)
    plt.rcParams["font.family"] = "Microsoft YaHei"
plt.rcParams["axes.unicode_minus"] = False
plt.rcParams["figure.dpi"] = 150
plt.rcParams["savefig.bbox"] = "tight"

C48 = "#2E86AB"
C16 = "#E07A5F"
CGRAY = "#8D99AE"
CACC = "#F2A541"

METHODS = [
    ("输入", 1.282, 1.802, 1.580, CGRAY),
    ("nnnoiseless\n(项目现状)", 1.731, 2.536, 2.178, CGRAY),
    ("RNNoise 0.2", 2.580, 2.808, 4.036, C48),
    ("GTCRN", 2.194, 2.451, 3.777, C16),
    ("UL-UNAS", 2.158, 2.408, 3.768, C16),
    ("FastEnhancer-S", 2.077, 2.282, 3.839, C48),
    ("DPDFNet2-48k", 2.548, 2.818, 3.901, C48),
    ("DeepFilterNet3", 2.646, 2.933, 3.964, C48),
]


def chart_quality() -> None:
    fig, ax = plt.subplots(figsize=(13.2, 5.4))
    x = np.arange(len(METHODS))
    w = 0.26
    for i, (name, ovrl, sig, bak, color) in enumerate(METHODS):
        ax.bar(i - w, ovrl, w, color=color, alpha=0.95, label="OVRL" if i == 0 else None)
        ax.bar(i, sig, w, color=color, alpha=0.65, hatch="//", edgecolor="white", label="SIG" if i == 0 else None)
        ax.bar(i + w, bak, w, color=color, alpha=0.35, hatch="..", edgecolor="white", label="BAK" if i == 0 else None)
        ax.text(i, 1.02, f"{ovrl:.2f}", ha="center", va="bottom", fontsize=7.5, color="#333333")
    ax.set_xticks(x)
    ax.set_xticklabels([m[0] for m in METHODS], fontsize=8.5)
    ax.set_ylim(1.0, 4.35)
    ax.set_ylabel("DNSMOS P.835 分数")
    ax.set_title("真实混合素材（噪音+人声+环境声，7.34 s）降噪质量对比", fontsize=12)
    ax.grid(axis="y", alpha=0.25)
    ax.legend(loc="upper left", ncol=3, frameon=False, fontsize=8)
    fig.savefig(os.path.join(CHART, "quality_real_mixed.png"))
    plt.close(fig)


def chart_tradeoff() -> None:
    points = [
        ("nnnoiseless", 9.85, 0.003, 1.731, CGRAY, "o"),
        ("RNNoise 0.2", 20.0, 0.0297, 2.580, C48, "s"),
        ("GTCRN", 16.0, 0.069, 2.194, C16, "^"),
        ("UL-UNAS", 16.0, 0.092, 2.158, C16, "v"),
        ("FastEnhancer-T", 10.67, 0.040, 1.889, C48, "o"),
        ("FastEnhancer-B", 10.67, 0.075, 1.785, C48, "o"),
        ("FastEnhancer-S", 10.67, 0.102, 2.077, C48, "o"),
        ("DPDFNet2-48k", 40.0, 0.287, 2.548, C48, "D"),
        ("DeepFilterNet3", 30.0, 0.080, 2.646, C48, "*"),
    ]
    fig, ax = plt.subplots(figsize=(9.6, 5.8))
    offsets = {
        "nnnoiseless": (34, -2),
        "RNNoise 0.2": (22, -14),
        "GTCRN": (-30, -12),
        "UL-UNAS": (12, 10),
        "FastEnhancer-T": (-38, 2),
        "FastEnhancer-B": (-38, 2),
        "FastEnhancer-S": (0, 12),
        "DPDFNet2-48k": (-8, -16),
        "DeepFilterNet3": (0, -16),
    }
    for name, delay, rtf, ovrl, color, marker in points:
        size = 180 + (ovrl - 1.6) * 520
        ax.scatter(delay, rtf, s=size, color=color, alpha=0.82, edgecolor="white", linewidth=1.0, marker=marker, zorder=3)
        dx, dy = offsets.get(name, (0, 8))
        ax.annotate(name, (delay, rtf), xytext=(dx, dy), textcoords="offset points",
                    ha="center", fontsize=8, color="#222222")
    ax.set_xlim(-1, 44)
    ax.set_ylim(0, 0.33)
    ax.set_xlabel("算法时延（ms，含 STFT/帧缓存）")
    ax.set_ylabel("单核 RTF（越小越好）")
    ax.set_title("时延—算力—质量权衡（气泡越大 = DNSMOS OVRL 越高；RTF 红线 0.65 远高于图内所有方案）", fontsize=11)
    ax.grid(alpha=0.25)
    note = "* RNNoise 0.2 为 AVX2 release 构建（rnnoise2 0.1.2，480 帧/20 ms）。"
    fig.text(0.5, 0.01, note, ha="center", fontsize=7.5, color="#666666")
    fig.savefig(os.path.join(CHART, "latency_cpu_tradeoff.png"))
    plt.close(fig)


def chart_synth() -> None:
    # values from the consolidated benchmark JSONs
    snr = [0, 5, 10]
    series = {
        "nnnoiseless": ([0.578, 0.6447, 0.7241], [5.78, 8.24, 9.39], CGRAY),
        "FastEnhancer-S": ([0.6836, 0.7392, 0.7879], [10.47, 14.54, 17.65], C48),
        "RNNoise 0.2": ([0.7049, 0.753, 0.7853], [7.5, 8.64, 9.12], "#7B5EA7"),
        "GTCRN": ([0.6784, 0.7278, 0.7738], [10.85, 14.16, 16.94], C16),
        "UL-UNAS": ([0.7246, 0.7731, 0.8296], [12.9, 15.53, 17.98], C16),
        "DPDFNet2-48k": ([0.7362, 0.7974, 0.8504], [14.04, 16.58, 19.05], C48),
        "DeepFilterNet3": ([0.72, 0.768, 0.816], [12.44, 14.72, 16.23], CACC),
    }
    fig, axes = plt.subplots(1, 2, figsize=(13.0, 4.8))
    for ax, idx, ylabel, title in [
        (axes[0], 0, "STOI", "STOI（越高越好）"),
        (axes[1], 1, "SI-SDR (dB)", "SI-SDR（越高越好）"),
    ]:
        for name, (stoi_v, sdr_v, color) in series.items():
            vals = stoi_v if idx == 0 else sdr_v
            ax.plot(snr, vals, marker="o", linewidth=2.0, color=color, label=name, alpha=0.9)
        ax.set_xlabel("输入 SNR（dB）")
        ax.set_ylabel(ylabel)
        ax.set_title(title, fontsize=11)
        ax.grid(alpha=0.25)
        ax.set_xticks(snr)
    axes[0].legend(frameon=False, fontsize=8, loc="lower right")
    fig.suptitle("合成混合（人声+环境声 ⊕ 键盘噪声）侵入式指标", fontsize=12)
    fig.savefig(os.path.join(CHART, "synthetic_metrics.png"))
    plt.close(fig)


def load(path: str) -> np.ndarray:
    a, sr = sf.read(path, dtype="float32")
    if a.ndim > 1:
        a = a.mean(axis=1)
    assert sr == 48000
    return a


def chart_spec() -> None:
    items = [
        ("输入", os.path.join(OUT, "mix_mono.wav")),
        ("nnnoiseless（项目现状）", os.path.join(OUT, "noise_speech_env_rnnoise_rust.wav")),
        ("FastEnhancer-Small", os.path.join(OUT, "noise_speech_env_fastenhancer_small.wav")),
        ("DeepFilterNet3", os.path.join(OUT, "dfn_out", "噪音+人声+环境声.wav")),
    ]
    fig, axes = plt.subplots(2, 2, figsize=(13.2, 6.8), sharex=True, sharey=True)
    for ax, (title, path) in zip(axes.flat, items):
        a = load(path)
        n = int(5.0 * 48000)
        seg = a[:n]
        f, t, S = spectrogram(seg, 48000, nperseg=1024, noverlap=768, window="hann", scaling="spectrum")
        db = 10 * np.log10(np.abs(S) ** 2 + 1e-12)
        ax.pcolormesh(t, f / 1000, db, shading="gouraud", cmap="magma", vmin=-110, vmax=np.max(db) - 5)
        ax.set_ylim(0, 8)
        ax.set_xlim(0, 5)
        ax.set_title(title, fontsize=10)
        ax.set_ylabel("频率 (kHz)")
        ax.set_xlabel("时间 (s)")
    fig.suptitle("0–5 s 语谱图对比（0–8 kHz，dB）", fontsize=12)
    fig.tight_layout()
    fig.savefig(os.path.join(CHART, "spectrogram_compare.png"))
    plt.close(fig)


if __name__ == "__main__":
    chart_quality()
    chart_tradeoff()
    chart_synth()
    chart_spec()
    print("saved", os.listdir(CHART))


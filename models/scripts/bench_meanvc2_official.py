#!/usr/bin/env python3
r"""Benchmark the official MeanVC2 PyTorch runtime on a fixed CPU affinity.

This loads the official `runtime/run_rt.py` from a cloned ASLP-lab/MeanVC2
repository and measures the 40 ms or 120 ms streaming configuration. The
speaker encoder is replaced with a deterministic zero proxy so the benchmark
does not depend on the 1.3 GB WavLM/ECAPA checkpoint or s3prl; the resulting
RTF measures ASR + DiT decoder + Vocos cost, not voice-conversion quality.

Example:
  python models/scripts/bench_meanvc2_official.py \
    --repo D:\AAA-BianShen-wt\MeanVC2-upstream \
    --model 40ms --runs 3 --affinity 16,17
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

import numpy as np
import psutil
import soundfile as sf
import torch


def pct(values: list[float], rank: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    index = max(0, min(len(ordered) - 1, int(np.ceil(len(ordered) * rank / 100.0) - 1)))
    return ordered[index]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", required=True, help="Path to the ASLP-lab/MeanVC2 clone")
    parser.add_argument("--model", choices=["40ms", "120ms"], default="40ms")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--warmup", type=int, default=1)
    parser.add_argument("--seconds", type=float, default=10.0)
    parser.add_argument("--affinity", default="", help="Comma-separated logical CPU ids, e.g. 16,17")
    parser.add_argument("--report", default="bench/reports/meanvc2_official_bench.json")
    args = parser.parse_args()

    repo = Path(args.repo).resolve()
    runtime = repo / "runtime"
    if not runtime.is_dir():
        raise SystemExit(f"runtime/ not found under {repo}")

    if args.affinity:
        ids = [int(x) for x in args.affinity.split(",") if x.strip()]
        psutil.Process().cpu_affinity(ids)
    torch.set_num_threads(1)

    sys.path.insert(0, str(runtime))
    import run_rt  # noqa: E402

    run_rt.init_speaker_model = lambda *a, **k: None
    run_rt.extract_embedding = lambda *a, **k: torch.zeros(1, 256, dtype=torch.float32)

    sr = 16000
    n = int(sr * args.seconds)
    t = np.arange(n, dtype=np.float32) / sr
    wav = (0.30 * np.sin(2 * np.pi * (180 + 40 * t) * t)
           * (0.6 + 0.4 * np.sin(2 * np.pi * 3 * t))).astype(np.float32)
    work = Path(os.environ.get("TEMP", ".")) / "vox_meanvc2_bench"
    work.mkdir(parents=True, exist_ok=True)
    input_wav = work / "input.wav"
    sf.write(input_wav, wav, sr)

    vc = run_rt.VCRunner(target_wav=None, device="cpu", model=args.model)
    chunk_times: list[float] = []
    original_chunk = vc.process_chunk

    def timed_chunk(samples):
        start = time.perf_counter()
        out = original_chunk(samples)
        chunk_times.append(time.perf_counter() - start)
        return out

    vc.process_chunk = timed_chunk
    for i in range(args.warmup):
        vc._init_cache()
        torch.manual_seed(100 + i)
        vc.process_file(str(input_wav), str(work / f"warmup_{i}.wav"), seed=100 + i)
    chunk_times.clear()

    runs: list[float] = []
    for i in range(args.runs):
        vc._init_cache()
        torch.manual_seed(42 + i)
        start = time.perf_counter()
        vc.process_file(str(input_wav), str(work / f"out_{i}.wav"), seed=42 + i)
        runs.append(time.perf_counter() - start)

    report = {
        "model": args.model,
        "checkpoint": str(repo / "ckpts/pretrained_models" / f"meanvc2_{args.model}_40ms.safetensors"),
        "speaker": "zero-proxy (quality not validated)",
        "device": "cpu",
        "torch_version": torch.__version__,
        "affinity": psutil.Process().cpu_affinity(),
        "threads": torch.get_num_threads(),
        "audio_seconds": args.seconds,
        "runs_seconds": [round(x, 4) for x in runs],
        "rtf": [round(x / args.seconds, 4) for x in runs],
        "chunks": len(chunk_times),
        "chunk_ms_p50": round(pct(chunk_times, 50) * 1000, 2),
        "chunk_ms_p95": round(pct(chunk_times, 95) * 1000, 2),
        "chunk_ms_p99": round(pct(chunk_times, 99) * 1000, 2),
        "chunk_ms_max": round(max(chunk_times) * 1000, 2),
    }
    out = Path(args.report)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(report, indent=2, ensure_ascii=False))
    print(f"[bench] wrote {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

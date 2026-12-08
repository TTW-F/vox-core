#!/usr/bin/env python3
"""CPU-only export/benchmark probe for MeanVC 2 and LLVC streaming graphs.

This script never touches a dGPU: when ONNX Runtime is available it creates the
session with `CPUExecutionProvider` only, mirrors the W1-C Rust runtime's thread
caps (intra-op 1 or 2, inter-op 1), and measures a 40 ms / 640-sample chunk on
the local Intel Ultra 7 265K.

Measurement policy (hard rule for this lane):
  * Every number in the report comes from a local, raw run in this process.
  * If `onnxruntime`/`numpy` are missing, or no upstream weight file is present,
    the corresponding row is marked `UNTESTED` with the precise upstream source
    link and checksum steps. No RTF, latency or quality number is invented.

Weight lookup (gitignored; never committed):
  models/weights/meanvc2-int8.onnx
  models/weights/llvc-fp16.onnx

Reports land in `bench/reports/` (gitignored).
"""

from __future__ import annotations

import json
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Dict, List, Optional

REPO_ROOT = Path(__file__).resolve().parents[2]
REPORTS_DIR = REPO_ROOT / "bench" / "reports"
WEIGHTS_DIR = REPO_ROOT / "models" / "weights"

CHUNK_SAMPLES = 640
CHUNK_MS = 40.0
WARMUP_RUNS = 10
MEASURED_RUNS = 200
THREAD_COUNTS = [1, 2]

UPSTREAM: Dict[str, Dict[str, Any]] = {
    "MeanVc2": {
        "status": "UNTESTED",
        "paper": "https://arxiv.org/abs/2606.09050",
        "demo": "https://aslp-lab.github.io/MeanVC2/",
        "v1_demo": "https://aslp-lab.github.io/MeanVC/",
        "weights_release_status": (
            "Official PyTorch checkpoints are publicly released on Hugging Face "
            "ASLP-lab/MeanVC2 (Apache-2.0): meanvc2_120ms_40ms.safetensors, vocos.pt, "
            "and fastu2pp_80ms.pt were downloaded on 2026-12-09 and SHA-256 verified. "
            "ONNX export is still required before this ONNX-only bench can measure them."
        ),
        "expected_weight": "models/weights/meanvc2-int8.onnx",
        "export_and_quantize_procedure": [
            "Clone the verified upstream MeanVC 2 repository pinned to the release tag used.",
            "Load the released checkpoint in the upstream Python environment; do not convert training checkpoints found on third-party mirrors.",
            "Export the streaming decoder + timbre encoder to ONNX with fixed batch 1 and chunk length 640 (16 kHz, 40 ms), keeping the speaker embedding and hidden-state I/O as graph inputs/outputs.",
            "Quantize with the ONNX Runtime quantization tool (dynamic INT8 for weights, static INT8 only after a representative 16 kHz calibration corpus); record calibration corpus size and quantization level in the report.",
            "Verify the exported ONNX against the upstream float32 graph on held-out utterances before treating INT8 RTF as comparable.",
        ],
        "checksum_steps": [
            "Record `Get-FileHash <weight> -Algorithm SHA256` and paste it into the report.",
            "Compare the digest with the upstream release manifest or model-card hash; reject any mismatch.",
            "Keep weights under models/weights/; the directory is gitignored and must never be committed.",
        ],
    },
    "Llvc": {
        "status": "UNTESTED",
        "repo": "https://github.com/KoeAI/LLVC",
        "paper": "https://arxiv.org/abs/2311.00873",
        "weights_release_status": (
            "LLVC is an any-to-one distilled Waveformer; the released checkpoint targets "
            "the single upstream target speaker. Any zero-shot speaker embedding path in "
            "vox-core is a future extension; W1-C only records the repo and paper links."
        ),
        "expected_weight": "models/weights/llvc-fp16.onnx",
        "export_and_quantize_procedure": [
            "Pin the KoeAI/LLVC commit used; record it in the report.",
            "Export the streaming Waveformer to ONNX with the upstream pre/post-processing retained outside the graph unless the upstream repo documents a frozen ONNX front end.",
            "FP16 is recorded as `llvc-fp16` in the slot stem; measure FP32 and FP16 separately because CPU EP FP16 may fall back to FP32 internally.",
            "Do not claim INT8 for LLVC in this lane unless a separate quantization and quality check is performed.",
        ],
        "checksum_steps": [
            "Record `Get-FileHash <weight> -Algorithm SHA256` and paste it into the report.",
            "Compare against the digest published in the KoeAI/LLVC release notes or Hugging Face model card.",
            "Keep weights under models/weights/; the directory is gitignored.",
        ],
    },
}


def probe_runtime() -> Dict[str, Any]:
    info: Dict[str, Any] = {"onnxruntime": None, "numpy": None, "available": False}
    try:
        import onnxruntime as ort  # type: ignore

        info["onnxruntime"] = ort.__version__
        info["providers"] = ort.get_available_providers()
    except Exception as exc:  # noqa: BLE001
        info["onnxruntime_error"] = repr(exc)
    try:
        import numpy as np  # type: ignore

        info["numpy"] = np.__version__
    except Exception as exc:  # noqa: BLE001
        info["numpy_error"] = repr(exc)
    info["available"] = info["onnxruntime"] is not None and info["numpy"] is not None
    return info


def bench_model(name: str, weight: Path, runtime: Dict[str, Any]) -> Dict[str, Any]:
    import numpy as np  # type: ignore
    import onnxruntime as ort  # type: ignore

    if not weight.exists():
        return {"model": name, "status": "UNTESTED", "reason": f"weight absent: {weight}"}

    results: Dict[str, Any] = {"model": name, "status": "MEASURED", "weight": str(weight)}
    sessions: List[Dict[str, Any]] = []
    for threads in THREAD_COUNTS:
        sess = ort.InferenceSession(
            weight.as_posix(),
            providers=["CPUExecutionProvider"],
            intra_op_num_threads=threads,
            inter_op_num_threads=1,
        )
        feeds: Dict[str, Any] = {}
        for inp in sess.get_inputs():
            shape = [dim if isinstance(dim, int) else 1 for dim in inp.shape]
            if not shape or shape[0] is None:
                shape = [1]
            arr = np.zeros(shape, dtype=np.float32)
            feeds[inp.name] = arr

        for _ in range(WARMUP_RUNS):
            sess.run(None, feeds)

        times: List[float] = []
        for _ in range(MEASURED_RUNS):
            start = time.perf_counter()
            sess.run(None, feeds)
            times.append((time.perf_counter() - start) * 1000.0)

        times.sort()
        mean_ms = sum(times) / len(times)
        p99_ms = times[min(len(times) - 1, int(len(times) * 0.99))]
        sessions.append(
            {
                "threads": threads,
                "runs": len(times),
                "mean_ms": round(mean_ms, 4),
                "p99_ms": round(p99_ms, 4),
                "rtf": round(mean_ms / CHUNK_MS, 4),
                "providers": sess.get_providers(),
            }
        )
    results["sessions"] = sessions
    return results


def main() -> int:
    REPORTS_DIR.mkdir(parents=True, exist_ok=True)
    runtime = probe_runtime()
    report: Dict[str, Any] = {
        "machine": {
            "platform": platform.platform(),
            "processor": platform.processor(),
            "python": sys.version,
            "note": "CPU-only measurement; no CUDA / DirectML provider is requested.",
        },
        "runtime": runtime,
        "models": {},
    }

    for name, meta in UPSTREAM.items():
        weight = REPO_ROOT / meta["expected_weight"]
        if runtime["available"] and weight.exists():
            report["models"][name] = bench_model(name, weight, runtime)
        else:
            row = dict(meta)
            row["status"] = "UNTESTED"
            if not runtime["available"]:
                row["reason"] = (
                    f"onnxruntime/numpy unavailable: ort={runtime['onnxruntime']!r}, "
                    f"numpy={runtime['numpy']!r}"
                )
            elif not weight.exists():
                row["reason"] = f"weight absent: {weight}"
            report["models"][name] = row

    json_path = REPORTS_DIR / "meanvc2_llvc_cpu_bench.json"
    json_path.write_text(json.dumps(report, indent=2), encoding="utf-8")

    lines: List[str] = [
        "# W1-C MeanVC 2 / LLVC CPU bench probe",
        "",
        f"- Machine: {report['machine']['processor']} / {report['machine']['platform']}",
        f"- Python: {report['machine']['python']}",
        f"- Runtime: onnxruntime={runtime['onnxruntime']!r} numpy={runtime['numpy']!r}",
        "- Providers requested: `CPUExecutionProvider` only; dGPU stays idle.",
        "",
    ]
    for name, row in report["models"].items():
        lines.append(f"## {name} — {row['status']}")
        for key in ("paper", "repo", "demo", "v1_demo", "reason", "weights_release_status"):
            if key in row:
                lines.append(f"- {key}: {row[key]}")
        if row["status"] == "MEASURED":
            for sess in row.get("sessions", []):
                lines.append(
                    f"- threads={sess['threads']} mean={sess['mean_ms']} ms "
                    f"p99={sess['p99_ms']} ms RTF={sess['rtf']} providers={sess['providers']}"
                )
        else:
            lines.append("- Export/quantize procedure:")
            for step in row.get("export_and_quantize_procedure", []):
                lines.append(f"  1. {step}")
            lines.append("- Checksum steps:")
            for step in row.get("checksum_steps", []):
                lines.append(f"  1. {step}")
        lines.append("")

    md_path = REPORTS_DIR / "meanvc2_llvc_cpu_bench.md"
    md_path.write_text("\n".join(lines), encoding="utf-8")
    print(f"[bench] wrote {json_path}")
    print(f"[bench] wrote {md_path}")
    for name, row in report["models"].items():
        print(f"[bench] {name}: {row['status']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

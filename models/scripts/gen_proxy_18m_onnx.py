#!/usr/bin/env python3
"""Generate an ~18M-parameter streaming ONNX proxy for the W1-INT HIL report.

This is *not* MeanVC 2 and *not* the real LLVC graph. The official MeanVC 2
checkpoints are now public on Hugging Face (`ASLP-lab/MeanVC2`); this proxy
remains only as a calibrated 18M-parameter CPU compute anchor for Wave 2
capacity planning, because the official PyTorch checkpoint has not yet been
exported to ONNX.

Graph (I/O contract identical to `gen_synthetic_stream_onnx.py`):
    audio     [1, 640]  f32
    spk       [1,  64]  f32
    state_in  [1, 128]  f32
    W         [640, 28125] f32 initializer  -> 18,000,000 parameters
    proj      = MatMul(audio, W)            [1, 28125]
    gain      = ReduceMean(proj, axes=[1]) + ReduceMean(spk, axes=[1])
    audio_out = audio * gain                [1, 640]
    state_out = Identity(state_in)          [1, 128]

The graph is deliberately a single large MatMul so the model file carries 18M
weights while per-chunk compute stays near 18M MACs. It is labelled
`18M-Causal-Proxy` in the report and must never be presented as real weights.
"""

from __future__ import annotations

from pathlib import Path

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_PATH = REPO_ROOT / "bench" / "reports" / "proxy_18m_causal.onnx"

CHUNK = 640
EMB = 64
STATE = 128
PARAMS = 18_000_000
WIDTH = PARAMS // CHUNK


def build() -> onnx.ModelProto:
    rng = np.random.default_rng(20261209)
    weights = (rng.standard_normal((CHUNK, WIDTH), dtype=np.float32) * 0.01).astype(np.float32)

    nodes = [
        helper.make_node("MatMul", ["audio", "W"], ["proj"], name="matmul_proj"),
        helper.make_node("ReduceMean", ["proj"], ["proj_mean"], axes=[1], keepdims=1, name="mean_proj"),
        helper.make_node("ReduceMean", ["spk"], ["spk_mean"], axes=[1], keepdims=1, name="mean_spk"),
        helper.make_node("Add", ["proj_mean", "spk_mean"], ["gain"], name="add_gain"),
        helper.make_node("Mul", ["audio", "gain"], ["audio_out"], name="scale_audio"),
        helper.make_node("Identity", ["state_in"], ["state_out"], name="state_roundtrip"),
    ]
    graph = helper.make_graph(
        nodes,
        "vox_core_18m_causal_proxy",
        [
            helper.make_tensor_value_info("audio", TensorProto.FLOAT, [1, CHUNK]),
            helper.make_tensor_value_info("spk", TensorProto.FLOAT, [1, EMB]),
            helper.make_tensor_value_info("state_in", TensorProto.FLOAT, [1, STATE]),
        ],
        [
            helper.make_tensor_value_info("audio_out", TensorProto.FLOAT, [1, CHUNK]),
            helper.make_tensor_value_info("state_out", TensorProto.FLOAT, [1, STATE]),
        ],
        [numpy_helper.from_array(weights, name="W")],
    )
    model = helper.make_model(
        graph,
        producer_name="vox-core-w1int-proxy",
        opset_imports=[helper.make_opsetid("", 13)],
    )
    model.ir_version = 8
    onnx.checker.check_model(model)
    return model


def main() -> int:
    OUT_PATH.parent.mkdir(parents=True, exist_ok=True)
    model = build()
    onnx.save(model, OUT_PATH)
    size_mb = OUT_PATH.stat().st_size / (1024 * 1024)
    print(
        f"[proxy] wrote {OUT_PATH} ({size_mb:.1f} MiB); "
        f"params={CHUNK * WIDTH}; label=18M-Causal-Proxy"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

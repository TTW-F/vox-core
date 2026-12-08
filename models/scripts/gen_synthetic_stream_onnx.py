#!/usr/bin/env python3
"""Generate a miniature runnable streaming ONNX model for the W1-C Rust test.

The generated model exercises the full ORT streaming path used by
`vc_inference::onnx_engine::OnnxStreamingConverter`:

    inputs:  audio     [1, 640] f32   (40 ms @ 16 kHz)
             spk       [1,  64] f32   (speaker embedding, hot-swappable)
             state_in  [1, 128] f32   (streaming hidden state, looped back)
    outputs: audio_out [1, 640] f32
             state_out [1, 128] f32

Graph:
    spk_mean  = ReduceMean(spk, axes=[1], keepdims=1)   # [1, 1]
    audio_out = Mul(audio, spk_mean)                     # broadcast scale
    state_out = Identity(state_in)                      # hidden-state round trip

Outputs are written to `bench/reports/` (gitignored). Nothing here is committed
to the repository.

Generation order:
  1. Use the installed `onnx` package when importable.
  2. Otherwise try `pip install onnx` (network dependent).
  3. If both fail, encode a minimal ONNX ModelProto by hand with raw protobuf
     wire bytes. The fallback model is intentionally the smallest graph ORT will
     accept; it is not a neural network and carries no weights.

If every path fails the script exits non-zero and writes no model; the Rust
integration test then skips rather than faking results.
"""

from __future__ import annotations

import json
import struct
import subprocess
import sys
from pathlib import Path
from typing import List, Tuple

REPO_ROOT = Path(__file__).resolve().parents[2]
REPORTS_DIR = REPO_ROOT / "bench" / "reports"
MODEL_PATH = REPORTS_DIR / "synthetic_stream.onnx"
SIDECAR_PATH = REPORTS_DIR / "synthetic_stream_contract.json"

CHUNK_SAMPLES = 640
EMB_DIM = 64
STATE_LEN = 128
OPSET = 13


# --------------------------------------------------------------------------- #
# Raw protobuf wire encoding (fallback path, no third-party dependency).
# --------------------------------------------------------------------------- #


def _varint(value: int) -> bytes:
    out = bytearray()
    n = value
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            break
    return bytes(out)


def _tag(field: int, wire: int) -> bytes:
    return _varint((field << 3) | wire)


def _field_varint(field: int, value: int) -> bytes:
    return _tag(field, 0) + _varint(value)


def _field_bytes(field: int, payload: bytes) -> bytes:
    return _tag(field, 2) + _varint(len(payload)) + payload


def _field_str(field: int, text: str) -> bytes:
    return _field_bytes(field, text.encode("utf-8"))


def _repeated_str(field: int, items: List[str]) -> bytes:
    return b"".join(_field_str(field, item) for item in items)


def _attr_int(name: str, value: int) -> bytes:
    payload = _field_str(1, name) + _field_varint(5, 2) + _field_varint(2, value)
    return _field_bytes(5, payload)


def _attr_ints(name: str, values: List[int]) -> bytes:
    packed = b"".join(_varint(v) for v in values)
    payload = _field_str(1, name) + _field_varint(5, 4) + _field_bytes(7, packed)
    return _field_bytes(5, payload)


def _value_info(name: str, dims: List[int]) -> bytes:
    dim_bytes = b"".join(_field_varint(1, d) for d in dims)
    shape = _field_bytes(1, dim_bytes)
    tensor_type = _field_varint(1, 1) + _field_bytes(2, shape)  # elem_type 1 = FLOAT
    type_proto = _field_bytes(1, tensor_type)
    return _field_bytes(2, _field_str(1, name) + _field_bytes(2, type_proto))


def _node(name: str, op_type: str, inputs: List[str], outputs: List[str],
          attrs: List[bytes]) -> bytes:
    payload = (
        _repeated_str(1, inputs)
        + _repeated_str(2, outputs)
        + _field_str(3, name)
        + _field_str(4, op_type)
        + b"".join(attrs)
    )
    return _field_bytes(1, payload)


def build_fallback_model() -> bytes:
    inputs = [
        _value_info("audio", [1, CHUNK_SAMPLES]),
        _value_info("spk", [1, EMB_DIM]),
        _value_info("state_in", [1, STATE_LEN]),
    ]
    outputs = [
        _value_info("audio_out", [1, CHUNK_SAMPLES]),
        _value_info("state_out", [1, STATE_LEN]),
    ]

    reduce_mean = _node(
        "spk_mean",
        "ReduceMean",
        ["spk"],
        ["spk_mean"],
        [_attr_ints("axes", [1]), _attr_int("keepdims", 1)],
    )
    mul = _node("scale", "Mul", ["audio", "spk_mean"], ["audio_out"], [])
    identity = _node("state_loop", "Identity", ["state_in"], ["state_out"], [])

    graph = (
        _field_str(1, "synthetic_stream")
        + _field_bytes(1, reduce_mean)
        + _field_bytes(1, mul)
        + _field_bytes(1, identity)
        + b"".join(_field_bytes(11, v) for v in inputs)
        + b"".join(_field_bytes(12, v) for v in outputs)
    )

    opset = _field_varint(1, OPSET)
    model = (
        _field_varint(1, 8)  # ir_version
        + _field_bytes(2, graph)
        + _field_str(3, "vox-core-w1c")
        + _field_bytes(8, opset)
    )
    return model


# --------------------------------------------------------------------------- #
# onnx package path.
# --------------------------------------------------------------------------- #


def build_with_onnx_package() -> None:
    from onnx import TensorProto, checker, helper, save  # type: ignore

    audio = helper.make_tensor_value_info("audio", TensorProto.FLOAT, [1, CHUNK_SAMPLES])
    spk = helper.make_tensor_value_info("spk", TensorProto.FLOAT, [1, EMB_DIM])
    state_in = helper.make_tensor_value_info("state_in", TensorProto.FLOAT, [1, STATE_LEN])
    audio_out = helper.make_tensor_value_info("audio_out", TensorProto.FLOAT, [1, CHUNK_SAMPLES])
    state_out = helper.make_tensor_value_info("state_out", TensorProto.FLOAT, [1, STATE_LEN])

    reduce_mean = helper.make_node(
        "ReduceMean", ["spk"], ["spk_mean"], axes=[1], keepdims=1, name="spk_mean"
    )
    mul = helper.make_node("Mul", ["audio", "spk_mean"], ["audio_out"], name="scale")
    identity = helper.make_node("Identity", ["state_in"], ["state_out"], name="state_loop")

    graph = helper.make_graph(
        [reduce_mean, mul, identity],
        "synthetic_stream",
        [audio, spk, state_in],
        [audio_out, state_out],
    )
    model = helper.make_model(
        graph,
        opset_imports=[helper.make_opsetid("", OPSET)],
        producer_name="vox-core-w1c",
    )
    # ORT 1.31 bundled by ort rc.15 rejects IR version 14 here; pin to the IR
    # version matching opset 13 so the synthetic graph loads on this runtime.
    model.ir_version = 8
    checker.check_model(model)
    save(model, MODEL_PATH.as_posix())


def main() -> int:
    REPORTS_DIR.mkdir(parents=True, exist_ok=True)
    onnx_lib_used = False
    note = ""

    try:
        build_with_onnx_package()
        onnx_lib_used = True
        note = "model built with the installed onnx package and onnx.checker"
    except ImportError:
        print("[gen] `onnx` package not installed; attempting pip install (network dependent)")
        try:
            subprocess.check_call(
                [sys.executable, "-m", "pip", "install", "--quiet", "onnx"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            build_with_onnx_package()
            onnx_lib_used = True
            note = "model built after pip-installing onnx"
        except (subprocess.CalledProcessError, ImportError, OSError) as exc:
            print(f"[gen] onnx package unavailable ({exc!r}); falling back to raw protobuf encoding")
            MODEL_PATH.write_bytes(build_fallback_model())
            note = "model encoded by hand as minimal ONNX protobuf; onnx package unavailable"
    except Exception as exc:  # noqa: BLE001 - report any generator failure honestly
        print(f"[gen] onnx package path failed: {exc!r}; falling back to raw protobuf encoding")
        MODEL_PATH.write_bytes(build_fallback_model())
        note = f"onnx package path raised {exc!r}; model encoded by hand"

    if not MODEL_PATH.exists():
        print("[gen] ERROR: neither the onnx package path nor the protobuf fallback produced a model")
        return 2

    sidecar = {
        "model": MODEL_PATH.name,
        "contract": {
            "inputs": {
                "audio": {"shape": [1, CHUNK_SAMPLES], "dtype": "float32"},
                "spk": {"shape": [1, EMB_DIM], "dtype": "float32"},
                "state_in": {"shape": [1, STATE_LEN], "dtype": "float32"},
            },
            "outputs": {
                "audio_out": {"shape": [1, CHUNK_SAMPLES], "dtype": "float32"},
                "state_out": {"shape": [1, STATE_LEN], "dtype": "float32"},
            },
        },
        "opset": OPSET,
        "onnx_package_used": onnx_lib_used,
        "note": note,
        "sample_rate_hz": 16000,
        "chunk_ms": 40,
    }
    SIDECAR_PATH.write_text(json.dumps(sidecar, indent=2), encoding="utf-8")
    size = MODEL_PATH.stat().st_size
    print(f"[gen] wrote {MODEL_PATH} ({size} bytes); contract sidecar: {SIDECAR_PATH.name}")
    print(f"[gen] onnx_package_used={onnx_lib_used}; {note}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

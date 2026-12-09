#!/usr/bin/env python3
"""Export MeanVC 2 streaming graphs to ONNX without PyTorch at runtime.

Graphs per model:
  fastu2pp_{40,120}.onnx   JIT FastU2++ with explicit att/cnn cache I/O
  dit_{40,120}_first.onnx   first chunk, no past KV, 4-layer cache output
  dit_{40,120}_stream.onnx  steady state, explicit per-layer past/present KV
  vocos_head.onnx           Vocos backbone + head to real/imag, no ISTFT

The stream DiT graph keeps the official per-layer sliding window (t_p from
the config) inside Rust; the exported graph itself takes a fixed past cache
length per layer and returns the same fixed length.
"""
from __future__ import annotations

import argparse
import json
import os
import sys

import numpy as np
import torch
from safetensors.torch import load_file


def _load_dit(upstream: str, model_name: str):
    runtime_dir = os.path.join(upstream, "runtime")
    if runtime_dir not in sys.path:
        sys.path.insert(0, runtime_dir)
    import run_rt  # type: ignore

    cfg_path = os.path.join(upstream, "src", "config", f"config_{model_name}_40ms.json")
    with open(cfg_path, "r", encoding="utf-8") as handle:
        cfg = json.load(handle)["model"]
    dit = run_rt.DiT(**cfg)
    weights = os.path.join(
        upstream, "ckpts", "pretrained_models", f"meanvc2_{model_name}_40ms.safetensors"
    )
    dit.load_state_dict(load_file(weights), strict=False)
    return dit.float().eval(), cfg


def _layer_cache_limits(cfg: dict) -> list[int]:
    chunk = int(cfg["chunk_size"])
    # DiT defaults from runtime/src/dit.py: t_p_num = [2, 2, 1, 1].
    return [(2 + 1) * chunk, (2 + 1) * chunk, (1 + 1) * chunk, (1 + 1) * chunk]


class _DiTGraph(torch.nn.Module):
    """One official streaming DiT step with explicit per-layer KV inputs."""

    def __init__(self, model: torch.nn.Module, limits: list[int], with_past: bool) -> None:
        super().__init__()
        self.model = model
        self.limits = limits
        self.with_past = with_past

    def forward(self, x, t, r, cond, spks, offset, *past):
        m = self.model
        t_emb = m.t_time_embed(t) + m.r_time_embed(r)
        k_mem, v_mem = m.gtm(spks)
        timbre_cond = m.temporal_timbre(cond, k_mem, v_mem)
        spks_expanded = spks.unsqueeze(1).expand(-1, cond.shape[1], -1)
        x = m.input_embed(x, timbre_cond, spks_expanded)

        seq_len = x.shape[1]
        off = offset.reshape(-1)[0]

        residual = x if m.long_skip_connection is not None else None
        new_cache = []
        for idx, block in enumerate(m.transformer_blocks):
            block_cache = None
            cache_len = 0
            if self.with_past:
                block_cache = (past[2 * idx], past[2 * idx + 1])
                cache_len = int(block_cache[0].shape[2])
            key_len = cache_len + seq_len
            start = off - cache_len
            positions = torch.arange(key_len, device=x.device, dtype=torch.int64) + start
            freqs, scale = m.rotary_embed.forward(positions)
            x, block_new = block(
                x, t_emb, mask=None, rope=(freqs, scale), is_inference=True,
                kv_cache=block_cache,
            )
            limit = self.limits[idx]
            new_cache.append(
                (block_new[0][:, :, -limit:, :], block_new[1][:, :, -limit:, :])
            )
        if m.long_skip_connection is not None:
            x = m.long_skip_connection(torch.cat((x, residual), dim=-1))
        out = m.proj_out(m.norm_out(x, t_emb))
        flat = []
        for k, v in new_cache:
            flat.extend((k, v))
        return (out, *flat)


class _VocosHead(torch.nn.Module):
    def __init__(self, vocos: torch.nn.Module) -> None:
        super().__init__()
        self.backbone = vocos.backbone
        self.out = vocos.head.out

    def forward(self, mel):
        x = self.backbone(mel, None)
        x = torch.transpose(self.out(x), 1, 2)
        mag, phase = torch.chunk(x, 2, dim=1)
        magnitude = torch.clamp(torch.exp(mag), max=100.0)
        return magnitude * torch.cos(phase), magnitude * torch.sin(phase)


def _export_dit(upstream: str, model_name: str, out_dir: str) -> dict:
    dit, cfg = _load_dit(upstream, model_name)
    chunk = int(cfg["chunk_size"])
    block = int(cfg["block_size"])
    frames = chunk + block
    limits = _layer_cache_limits(cfg)
    print(f"[dit] model={model_name} frames={frames} limits={limits}")

    torch.manual_seed(1234)
    x = torch.randn(1, frames, 80)
    t = torch.tensor([1.0])
    r = torch.tensor([0.0])
    cond = torch.randn(1, frames, 256)
    spks = torch.randn(1, 256) * 0.1
    offset = torch.tensor([0], dtype=torch.int64)

    first = _DiTGraph(dit, limits, with_past=False).eval()
    ref_first = dit(
        x, t, r, cond=cond, spks=spks, offset=0, is_inference=True, kv_cache=None
    )
    got_first = first(x, t, r, cond, spks, offset)
    ref_flat = [item for pair in ref_first[1] for item in pair]
    diff_first = max(float((a - b).abs().max()) for a, b in zip(got_first[1:], ref_flat))
    print(f"[dit] first cache diff={diff_first:.6e}")
    assert diff_first < 1e-5

    first_path = os.path.join(out_dir, f"dit_{model_name}_first.onnx")
    torch.onnx.export(
        first,
        (x, t, r, cond, spks, offset),
        first_path,
        opset_version=20,
        input_names=["x", "t", "r", "cond", "spks", "offset"],
        output_names=["mel"]
        + [f"present_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
        do_constant_folding=True,
        dynamo=True,
    )
    print(f"[dit] exported {first_path}")

    cache = [(got_first[1 + 2 * i], got_first[2 + 2 * i]) for i in range(4)]
    stages = []
    for stage in range(4):
        past_flat = []
        for i in range(4):
            past_flat.extend((cache[i][0], cache[i][1]))
        shapes = [int(k.shape[2]) for k, _ in cache]
        offset2 = torch.tensor([chunk * (stage + 1)], dtype=torch.int64)
        ref_stream = dit(
            x, t, r, cond=cond, spks=spks, offset=chunk * (stage + 1),
            is_inference=True, kv_cache=cache,
        )
        stream = _DiTGraph(dit, limits, with_past=True).eval()
        got_stream = stream(x, t, r, cond, spks, offset2, *past_flat)
        ref_stream_flat = [item for pair in ref_stream[1] for item in pair]
        diff_stream = max(
            float((a - b).abs().max())
            for a, b in zip(got_stream[1:], ref_stream_flat)
        )
        print(f"[dit] stage={stage} past={shapes} diff={diff_stream:.6e}")
        assert diff_stream < 1e-5
        stream_path = os.path.join(out_dir, f"dit_{model_name}_stream_s{stage}.onnx")
        torch.onnx.export(
            stream,
            (x, t, r, cond, spks, offset2, *past_flat),
            stream_path,
            opset_version=20,
            input_names=["x", "t", "r", "cond", "spks", "offset"]
            + [f"past_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
            output_names=["mel"]
            + [f"present_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
            do_constant_folding=True,
            dynamo=True,
        )
        out_cache = [(got_stream[1 + 2 * i], got_stream[2 + 2 * i]) for i in range(4)]
        out_shapes = [int(k.shape[2]) for k, _ in out_cache]
        stages.append({"path": stream_path, "past": shapes, "present": out_shapes,
                       "offset": int(offset2.item()), "diff": diff_stream})
        if out_shapes == shapes:
            break
        cache = out_cache

    return {
        "model": model_name,
        "frames": frames,
        "limits": limits,
        "first_diff": diff_first,
        "stages": stages,
    }


class _AsrWrapper(torch.nn.Module):
    """Scripted wrapper so legacy ONNX tracing sees a root ScriptModule."""

    def __init__(self, inner):
        super().__init__()
        self.inner = inner

    def forward(self, fbank, offset, required_cache_size, att_cache, cnn_cache):
        return self.inner(fbank, offset, required_cache_size, att_cache, cnn_cache)


def _export_asr(upstream: str, model_name: str, out_dir: str) -> dict:
    if model_name == "40ms":
        jit_path = os.path.join(upstream, "preprocess", "ckpts", "fastu2pp_80ms.pt")
        win, rcs = 11, 4
    else:
        jit_path = os.path.join(upstream, "preprocess", "ckpts", "fastu2pp_160ms.pt")
        win, rcs = 19, 8
    asr = torch.jit.load(jit_path, map_location="cpu").eval()
    print(f"[asr] model={model_name} win={win} rcs={rcs}")

    torch.manual_seed(7)
    fb = torch.randn(1, win, 80)
    off = torch.tensor([8], dtype=torch.int64)
    rcs_t = torch.tensor([rcs], dtype=torch.int64)
    att = torch.zeros(6, 4, rcs, 128)
    cnn = torch.zeros(6, 1, 256, 8)
    ref = asr(fb, off, rcs_t, att, cnn)
    print("[asr] ref shapes", [tuple(v.shape) for v in ref])

    path = os.path.join(out_dir, f"fastu2pp_{model_name}.onnx")
    wrapper = torch.jit.script(_AsrWrapper(asr))
    torch.onnx.export(
        wrapper,
        (fb, off, rcs_t, att, cnn),
        path,
        opset_version=18,
        input_names=["fbank", "offset", "required_cache_size", "att_cache", "cnn_cache"],
        output_names=["bn", "att_cache_out", "cnn_cache_out"],
        do_constant_folding=True,
        dynamo=False,
    )
    print("[asr] exported", path)
    return {"model": model_name, "win": win, "rcs": rcs}


def _export_vocos(upstream: str, out_dir: str) -> dict:
    vocos = torch.jit.load(
        os.path.join(upstream, "ckpts", "vocos", "vocos.pt"), map_location="cpu"
    ).eval()
    wrapper = torch.jit.script(_VocosHead(vocos).eval())
    paths = {}
    for name, frames in (("40ms", 6), ("120ms", 14)):
        torch.manual_seed(9)
        mel = torch.randn(1, 80, frames)
        real, imag = wrapper(mel)
        print(f"[vocos] {name} head shapes", tuple(real.shape), tuple(imag.shape))
        path = os.path.join(out_dir, f"vocos_head_{name}.onnx")
        torch.onnx.export(
            wrapper,
            (mel,),
            path,
            opset_version=18,
            input_names=["mel"],
            output_names=["real", "imag"],
            do_constant_folding=True,
            dynamo=False,
        )
        paths[name] = path
        print(f"[vocos] exported {path}")
    return {
        "paths": paths,
        "n_fft": int(vocos.head.istft.n_fft),
        "hop": int(vocos.head.istft.hop_length),
        "win": int(vocos.head.istft.win_length),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", default=r"D:\AAA-BianShen-wt\MeanVC2-upstream")
    parser.add_argument("--out-dir", default=r"D:\AAA-BianShen-wt\W1-D\bench\reports\meanvc2_onnx")
    parser.add_argument("--models", default="40ms,120ms")
    args = parser.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    report = {"dit": [], "asr": [], "vocos": None}
    for model_name in [m.strip() for m in args.models.split(",") if m.strip()]:
        report["dit"].append(_export_dit(args.upstream, model_name, args.out_dir))
        report["asr"].append(_export_asr(args.upstream, model_name, args.out_dir))
    report["vocos"] = _export_vocos(args.upstream, args.out_dir)
    with open(os.path.join(args.out_dir, "export_report.json"), "w", encoding="utf-8") as fh:
        json.dump(report, fh, indent=2)
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

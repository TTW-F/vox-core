#!/usr/bin/env python3
"""Export the official MeanVC 2 DiT decoder to ONNX.

This exports one stateless decoder step. For the 40 ms model the shapes are
x=[1,8,80], cond=[1,8,256], spks=[1,256] -> mel=[1,8,80]; the 120 ms model
uses 16 frames. It deliberately does not export the runtime's KV-cache list;
that is a separate streaming contract and is not wired into `vc-engine` yet.

Requires the qwen3-asr environment:
  F:\\Python\\envs\\qwen3-asr\\Scripts\\python.exe
and onnx/onnxscript installed there.
"""
from __future__ import annotations

import argparse
import json
import os
import sys

import numpy as np
import torch
from safetensors.torch import load_file


class _DiTStep(torch.nn.Module):
    def __init__(self, model: torch.nn.Module) -> None:
        super().__init__()
        self.model = model

    def forward(self, x: torch.Tensor, t: torch.Tensor, r: torch.Tensor,
                cond: torch.Tensor, spks: torch.Tensor) -> torch.Tensor:
        out, _cache = self.model(
            x, t, r, cond=cond, spks=spks, offset=0, is_inference=False
        )
        return out


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--upstream", default=r"D:\AAA-BianShen-wt\MeanVC2-upstream")
    parser.add_argument("--model", choices=["40ms", "120ms"], default="40ms")
    parser.add_argument("--output", default="meanvc2_dit_40ms.onnx")
    parser.add_argument("--opset", type=int, default=20)
    parser.add_argument("--save-reference", action="store_true")
    args = parser.parse_args()

    runtime_dir = os.path.join(args.upstream, "runtime")
    if runtime_dir not in sys.path:
        sys.path.insert(0, runtime_dir)
    import run_rt  # type: ignore

    cfg_path = os.path.join(
        args.upstream, "src", "config", f"config_{args.model}_40ms.json"
    )
    with open(cfg_path, "r", encoding="utf-8") as handle:
        cfg = json.load(handle)["model"]

    model = run_rt.DiT(**cfg)
    weights = os.path.join(
        args.upstream, "ckpts", "pretrained_models",
        f"meanvc2_{args.model}_40ms.safetensors",
    )
    model.load_state_dict(load_file(weights), strict=False)
    model.float().eval()

    wrapper = _DiTStep(model).eval()
    torch.manual_seed(0)
    frames = int(cfg["chunk_size"]) + int(cfg["block_size"])
    x = torch.randn(1, frames, 80)
    t = torch.tensor([1.0])
    r = torch.tensor([0.0])
    cond = torch.randn(1, frames, 256)
    spks = torch.zeros(1, 256)

    with torch.no_grad():
        reference = wrapper(x, t, r, cond, spks)
    print("torch_out", tuple(reference.shape), float(reference.abs().mean()))

    if args.save_reference:
        stem = os.path.splitext(args.output)[0]
        np.savez(
            stem + "_inputs.npz",
            x=x.numpy(), t=t.numpy(), r=r.numpy(), cond=cond.numpy(),
            spks=spks.numpy(),
        )
        np.save(stem + "_reference.npy", reference.numpy())

    torch.onnx.export(
        wrapper,
        (x, t, r, cond, spks),
        args.output,
        opset_version=args.opset,
        input_names=["x", "t", "r", "cond", "spks"],
        output_names=["mel"],
        do_constant_folding=True,
        dynamo=True,
    )
    print("exported", args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

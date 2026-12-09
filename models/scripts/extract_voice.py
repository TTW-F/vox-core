"""One-shot speaker embedding extractor for the desktop clone flow.

This process is deliberately outside the realtime engine: it loads WavLM Large
+ ECAPA-TDNN, extracts a 256-dim embedding from a short reference clip, writes
a raw little-endian f32 file, and exits. The resident engine only ever sees the
few-KB embedding.
"""

import argparse
import os
import sys

import numpy as np


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument(
        "--upstream",
        default=os.environ.get(
            "VOX_MEANVC2_UPSTREAM", r"D:\AAA-BianShen-wt\MeanVC2-upstream"
        ),
    )
    parser.add_argument(
        "--ckpt",
        default=None,
        help="wavlm_large_finetune.pth; defaults to the upstream preprocess ckpt",
    )
    parser.add_argument("--config", default=None)
    args = parser.parse_args()

    upstream = os.path.abspath(args.upstream)
    runtime = os.path.join(upstream, "runtime")
    if runtime not in sys.path:
        sys.path.insert(0, runtime)

    from src.speaker import extract_embedding, init_speaker_model

    ckpt = args.ckpt or os.path.join(upstream, "preprocess", "ckpts", "wavlm_large_finetune.pth")
    config = args.config or os.path.join(upstream, "preprocess", "ckpts", "wavlm_large_cfg.pt")
    if not os.path.isfile(ckpt):
        raise SystemExit(f"speaker checkpoint not found: {ckpt}")
    if not os.path.isfile(config):
        raise SystemExit(f"WavLM config not found: {config}")

    model = init_speaker_model(ckpt, device="cpu", wavlm_config=config)
    embedding = extract_embedding(model, args.source, sample_rate=16000, device="cpu")
    flat = embedding.detach().cpu().numpy().astype("<f4").reshape(-1)
    if flat.size != 256:
        raise SystemExit(f"expected 256-dim embedding, got {flat.size}")

    out = os.path.abspath(args.out)
    os.makedirs(os.path.dirname(out), exist_ok=True)
    flat.tofile(out)
    print(out)
    print(f"norm={float(np.linalg.norm(flat)):.6f}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

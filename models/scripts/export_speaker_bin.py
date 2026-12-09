import os
import sys

import numpy as np
import torch

upstream = r"D:\AAA-BianShen-wt\MeanVC2-upstream"
sys.path.insert(0, os.path.join(upstream, "runtime"))
from src.speaker import extract_embedding, init_speaker_model  # noqa: E402

model = init_speaker_model(
    os.path.join(upstream, "preprocess", "ckpts", "wavlm_large_finetune.pth"),
    device="cpu",
    wavlm_config=os.path.join(upstream, "preprocess", "ckpts", "wavlm_large_cfg.pt"),
)
root = r"D:\AAA-BianShen-wt\W1-D\bench\reports\meanvc2_demo"
out = os.path.join(root, "speaker_bins")
os.makedirs(out, exist_ok=True)
for name in sorted(os.listdir(root)):
    if not name.startswith("Spk__"):
        continue
    path = os.path.join(root, name)
    emb = extract_embedding(model, path, sample_rate=16000, device="cpu")
    flat = emb.detach().cpu().numpy().astype("<f4").reshape(-1)
    assert flat.size == 256, flat.size
    target = os.path.join(out, name.replace("Spk__", "").replace(".wav", ".f32bin"))
    flat.tofile(target)
    print(target, float(np.linalg.norm(flat)))

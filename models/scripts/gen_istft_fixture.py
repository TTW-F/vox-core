import os
import sys
import numpy as np
import torch

sys.path.insert(0, r"D:\AAA-BianShen-wt\W1-D\models\scripts")
from export_meanvc2_stream_onnx import _VocosHead  # noqa: E402

vocos = torch.jit.load(
    r"D:\AAA-BianShen-wt\MeanVC2-upstream\ckpts\vocos\vocos.pt", map_location="cpu"
).eval()
head = _VocosHead(vocos).eval()
torch.manual_seed(2024)
mel = torch.randn(1, 80, 6)
with torch.no_grad():
    real, imag = head(mel)
    wav = vocos.decode(mel)
print("real", tuple(real.shape), "imag", tuple(imag.shape), "wav", tuple(wav.shape))
out = r"D:\AAA-BianShen-wt\W1-D\crates\vc-inference\tests\fixtures"
os.makedirs(out, exist_ok=True)
np.ascontiguousarray(real.numpy(), dtype=np.float32).tofile(os.path.join(out, "istft_real.f32"))
np.ascontiguousarray(imag.numpy(), dtype=np.float32).tofile(os.path.join(out, "istft_imag.f32"))
np.ascontiguousarray(wav.squeeze(0).numpy(), dtype=np.float32).tofile(os.path.join(out, "istft_ref_wav.f32"))
window = vocos.head.istft.window.numpy().astype(np.float32)
window.tofile(os.path.join(out, "istft_window.f32"))
print("window first/last", window[:4], window[-4:], "len", len(window))

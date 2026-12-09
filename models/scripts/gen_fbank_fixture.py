import numpy as np
import torch
import torchaudio.compliance.kaldi as kaldi

torch.manual_seed(2025)
samples = (torch.randn(2560) * 0.08).float()
fb = kaldi.fbank(
    (samples * (1 << 15)).unsqueeze(0),
    frame_length=25, frame_shift=10, snip_edges=True,
    num_mel_bins=80, energy_floor=0.0, dither=0.0, sample_frequency=16000,
)
print("fb", tuple(fb.shape), fb.min().item(), fb.max().item())
out = r"D:\AAA-BianShen-wt\W1-D\crates\vc-inference\tests\fixtures"
np.ascontiguousarray(samples.numpy(), dtype=np.float32).tofile(out + r"\fbank_samples.f32")
np.ascontiguousarray(fb.numpy(), dtype=np.float32).tofile(out + r"\fbank_ref.f32")

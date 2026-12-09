import os

import numpy as np
import onnxruntime as ort

base = r"D:\AAA-BianShen-wt\W1-D\bench\reports\meanvc2_onnx"
refs = os.path.join(base, "refs")


def run(name, inputs, outputs, ref_name=None):
    sess = ort.InferenceSession(os.path.join(base, name), providers=["CPUExecutionProvider"])
    data = np.load(os.path.join(refs, (ref_name or name).replace(".onnx", ".npz")))
    feeds = {key: data[key] for key in inputs}
    got = sess.run(outputs, feeds)
    print(f"\n{name}")
    for key, value in zip(outputs, got):
        ref = data[key]
        print(f"  {key}: shape={value.shape} ref={ref.shape} max={float(np.abs(value - ref).max()):.3e}")


for model in ("40ms", "120ms"):
    run(
        f"fastu2pp_{model}.onnx",
        ["fbank", "offset", "required_cache_size", "att_cache", "cnn_cache"],
        ["bn", "att_cache_out", "cnn_cache_out"],
        f"asr_{model}.npz",
    )
    run(
        f"dit_{model}_first.onnx",
        ["x", "t", "r", "cond", "spks", "offset"],
        ["mel"] + [f"present_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
    )
    run(
        f"dit_{model}_stream_s0.onnx",
        ["x", "t", "r", "cond", "spks", "offset"]
        + [f"past_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
        ["mel"] + [f"present_{kind}_{i}" for i in range(4) for kind in ("k", "v")],
        f"dit_{model}_stream0.npz",
    )
    run(f"vocos_head_{model}.onnx", ["mel"], ["real", "imag"], f"vocos_{model}.npz")

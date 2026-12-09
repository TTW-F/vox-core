import numpy as np, onnxruntime as ort, time, psutil
proc=psutil.Process(); proc.cpu_affinity([16,17])
so=ort.SessionOptions(); so.intra_op_num_threads=1; so.inter_op_num_threads=1
sess=ort.InferenceSession(r"bench/reports/meanvc2_onnx/meanvc2_dit_120ms.onnx", sess_options=so, providers=["CPUExecutionProvider"])
z=np.load(r"bench/reports/meanvc2_onnx/meanvc2_dit_120ms_inputs.npz")
ref=np.load(r"bench/reports/meanvc2_onnx/meanvc2_dit_120ms_reference.npy")
feed={k:z[k] for k in ["x","t","r","cond","spks"]}
out=sess.run(None, feed)[0]
print("onnx out", out.shape, "max_abs_diff", float(np.max(np.abs(out-ref))), "mean_abs_diff", float(np.mean(np.abs(out-ref))))
for _ in range(5): sess.run(None, feed)
ts=[]
for _ in range(50):
    t0=time.perf_counter(); sess.run(None, feed); ts.append((time.perf_counter()-t0)*1000)
ts=np.array(ts)
print("onnx_ms_mean", round(float(ts.mean()),3), "p50", round(float(np.percentile(ts,50)),3), "p99", round(float(np.percentile(ts,99)),3), "min", round(float(ts.min()),3), "max", round(float(ts.max()),3))

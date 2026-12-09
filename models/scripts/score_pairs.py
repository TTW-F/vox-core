import json
import numpy as np
import soundfile as sf
from resemblyzer import VoiceEncoder, preprocess_wav

base = r"D:\AAA-BianShen-wt\W1-D\bench\reports"
pairs = [
    ("400006->00019809", "Source__400006", "00019809_00000001"),
    ("VCF1->00020170", "Source__VCF1_070005", "00020170_00000001"),
    ("MF6_MAN->040_001", "Source__MF6_MAN_0078_0", "040_001"),
    ("VCM1->M06_03", "Source__VCM1_070005", "M06_03"),
    ("M06_03->MM2_MAN", "Source__M06_03", "MM2_MAN_0001_0"),
]
enc = VoiceEncoder("cpu")
rows = []
for name, src, tgt in pairs:
    srcw = preprocess_wav(base + rf"\meanvc2_demo\{src}.wav")
    tgtw = preprocess_wav(base + rf"\meanvc2_demo\Spk__{tgt}.wav")
    out = np.fromfile(base + rf"\meanvc2_audio\rust40_{tgt}.f32", dtype="<f4")
    outw = preprocess_wav(out.astype(np.float32), source_sr=16000)
    sf.write(base + rf"\meanvc2_audio\rust40_{tgt}.wav", out, 16000)
    es = enc.embed_utterance(srcw)
    et = enc.embed_utterance(tgtw)
    eo = enc.embed_utterance(outw)
    cos = lambda a, b: float(np.dot(a / np.linalg.norm(a), b / np.linalg.norm(b)))
    rows.append({"pair": name, "source": round(cos(es, et), 4), "rust40": round(cos(eo, et), 4),
                 "rust_vs_source": round(cos(eo, es), 4), "samples": int(out.shape[0]),
                 "rms": round(float(np.sqrt((out * out).mean())), 4)})
print(json.dumps(rows, ensure_ascii=False, indent=2))

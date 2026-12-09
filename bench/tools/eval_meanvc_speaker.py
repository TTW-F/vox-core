import numpy as np, soundfile as sf, torch, psutil
from resemblyzer import VoiceEncoder, preprocess_wav
psutil.Process().cpu_affinity([16,17]); torch.set_num_threads(1)
enc = VoiceEncoder("cpu")
paths = {
    "target": r"bench/reports/meanvc2_audio/target_00019809.wav",
    "source": r"bench/reports/meanvc2_audio/source_400006.wav",
    "ours_40ms": r"bench/reports/meanvc2_audio/ours_40ms_400006_to_00019809.wav",
    "ours_120ms": r"bench/reports/meanvc2_audio/ours_120ms_400006_to_00019809.wav",
    "official_meanvc2": r"bench/reports/meanvc2_audio/official_meanvc2_00019809-400006.wav",
}
embs={}
for name,p in paths.items():
    wav=preprocess_wav(p)
    e=enc.embed_utterance(wav)
    embs[name]=e
    print(name, "emb_norm", round(float(np.linalg.norm(e)),4))
def cos(a,b): return float(np.dot(a/np.linalg.norm(a), b/np.linalg.norm(b)))
print("--- cosine to target")
for name in ["source","ours_40ms","ours_120ms","official_meanvc2"]:
    print(name, round(cos(embs[name], embs["target"]),4))
print("--- ours vs official")
print("40ms", round(cos(embs["ours_40ms"], embs["official_meanvc2"]),4))
print("120ms", round(cos(embs["ours_120ms"], embs["official_meanvc2"]),4))

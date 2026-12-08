# W1-C offline scripts: synthetic ONNX model and CPU bench probe

This directory is the only Python-allowed location in `vox-core`. Python must never
appear under `crates/` or `apps/` (gate check 3).

## Files

| Script | Purpose |
| --- | --- |
| `gen_synthetic_stream_onnx.py` | Generates `bench/reports/synthetic_stream.onnx`, a miniature streaming graph used by the Rust `OnnxStreamingConverter` integration test to exercise a real ORT end-to-end path in any offline environment. |
| `bench_meanvc2_cpu.py` | Probes MeanVC 2 / LLVC ONNX availability and, when a weight is present, measures 40 ms chunk mean / p99 / RTF on CPU only. Missing weights or runtime produce an `UNTESTED` row with upstream links and checksum steps; no number is invented. |
| `bench_meanvc2_official.py` | Runs the official PyTorch `runtime/run_rt.py` from a cloned ASLP-lab/MeanVC2 repo on a fixed CPU affinity; uses a zero speaker proxy and writes `bench/reports/meanvc2_official_bench.json`. Measures ASR + DiT + Vocos cost, not voice quality. |
| `export_meanvc2_dit_onnx.py` | Exports the official 40 ms DiT decoder to a stateless ONNX step (`x=[1,8,80]`, `cond=[1,8,256]`, `spks=[1,256]` -> `mel=[1,8,80]`). Uses the torch 2.9 dynamo exporter and opset 20; no KV cache, not a full streaming graph. |

## Frozen synthetic model contract

The Rust side and this generator must agree on names, shapes and dtype:

| Direction | Name | Shape | Dtype |
| --- | --- | --- | --- |
| Input | `audio` | `[1, 640]` | float32 |
| Input | `spk` | `[1, 64]` | float32 |
| Input | `state_in` | `[1, 128]` | float32 |
| Output | `audio_out` | `[1, 640]` | float32 |
| Output | `state_out` | `[1, 128]` | float32 |

Chunk is 40 ms at 16 kHz (`INFER_CHUNK_SAMPLES = 640`, `INFER_SAMPLE_RATE = 16000`).

Graph: `spk_mean = ReduceMean(spk, axes=[1], keepdims=1)`;
`audio_out = Mul(audio, spk_mean)`; `state_out = Identity(state_in)`.

## Reproduce

```powershell
python models/scripts/gen_synthetic_stream_onnx.py
python models/scripts/bench_meanvc2_cpu.py
```

Outputs land in `bench/reports/` (gitignored): the synthetic `.onnx`, its contract
sidecar JSON, the bench JSON/Markdown, and raw Rust/Python logs. Weight files belong
under `models/weights/` (gitignored) and are never committed.

## Upstream status (updated 2026-12-09)

| Model | Status | Source |
| --- | --- | --- |
| MeanVC 2 | Local official checkpoints downloaded and SHA-256 verified: `models/weights/meanvc2/meanvc2_120ms_40ms.safetensors` (70,839,448 B), `meanvc2_40ms_40ms.safetensors` (70,839,448 B), `vocos.pt` (33,223,674 B), `fastu2pp_80ms.pt` (246,292,087 B), `fastu2pp_160ms.pt` (246,275,643 B), `wavlm_large_finetune.pth` (1,301,926,579 B, SHA-256 `51f07e3b...f7f94b`), plus generated `wavlm_large_cfg.pt` (2,333 B). Official runtime measured on 265K E-Core `[16,17]`, 1 thread: 40 ms RTF 0.75–0.786, 120 ms RTF 0.287–0.308 on 10 s audio with zero speaker proxy; real-speaker file mode on the official demo pair gives 40 ms RTF 0.838, 120 ms RTF 0.351 on 3.8 s. Real-speaker cosine to target: WavLM 0.856/0.828 (source 0.399), Resemblyzer 0.742/0.715 (source 0.589), official demo 0.801/0.799. Single sample, no MOS/ABX. Both DiT decoders are exported to ONNX (opset 20, max abs diff ≤3.1e-6): 40 ms 4.0 ms/step vs 8.8 ms PyTorch, 120 ms 5.6 ms/step vs 10.7 ms PyTorch, no KV cache. Vocos remains TorchScript because `aten::complex` / `aten::istft` block export; Rust integration pending. | HF <https://huggingface.co/ASLP-lab/MeanVC2> (Apache-2.0); paper <https://arxiv.org/abs/2606.09050>; demo <https://aslp-lab.github.io/MeanVC2/>; repo <https://github.com/ASLP-lab/MeanVC2> |
| LLVC | UNTESTED: upstream any-to-one distilled Waveformer; no local weight loaded. | Repo <https://github.com/KoeAI/LLVC>; paper <https://arxiv.org/abs/2311.00873> |

## Structured blocker: E-Core detection requires a locked-out Win32 feature

- **Symptom.** True efficiency-core detection needs `GetLogicalProcessorInformationEx`,
  `PROCESSOR_RELATIONSHIP.EfficiencyClass`, or `GetSystemCpuSetInformation`. These live
  behind the windows `Win32_System_SystemInformation` feature.
- **Reproduction / evidence.** Root `Cargo.toml` Wave 1 dependency freeze enables only
  `Win32_System_Threading` (`GetProcessAffinityMask`, `GetActiveProcessorCount`,
  `SetThreadAffinityMask`, `GetCurrentThread`, `GetCurrentProcess`). The `vc-inference`
  affinity module therefore selects the last `N` visible logical processors as an explicit
  heuristic; `AffinityDiagnostics.heuristic = true` and the note names the limitation.
  No code path claims hardware E-class detection.
- **Candidate solutions.**
  1. Architecture-approved addition of `Win32_System_SystemInformation` to the workspace
     `windows` feature set, then replacing the heuristic with `EfficiencyClass`-based
     E-Core discovery.
  2. Keep the last-`N`-logical-core heuristic as the permanent Wave 1 baseline, accepting
     that on hybrid CPUs the selected cores are a proxy rather than measured E-cores.
  3. Wave 2 introduces an independent topology-query layer (its own crate or sys wrapper)
     so the inference lane does not depend on the windows feature surface directly.
- **Impact.** The heuristic still pins the inference thread to a fixed, auditable core set
  on the 265K; it does not prove those cores are E-cores. ORT intra-op pool threads are not
  pinned by the Wave 1 implementation; that needs a custom ORT `ThreadManager`.
- **Question for the architect.** Which candidate is approved, and may the workspace
  `windows` dependency gain `Win32_System_SystemInformation` in a later wave?

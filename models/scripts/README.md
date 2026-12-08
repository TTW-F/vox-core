# W1-C offline scripts: synthetic ONNX model and CPU bench probe

This directory is the only Python-allowed location in `vox-core`. Python must never
appear under `crates/` or `apps/` (gate check 3).

## Files

| Script | Purpose |
| --- | --- |
| `gen_synthetic_stream_onnx.py` | Generates `bench/reports/synthetic_stream.onnx`, a miniature streaming graph used by the Rust `OnnxStreamingConverter` integration test to exercise a real ORT end-to-end path in any offline environment. |
| `bench_meanvc2_cpu.py` | Probes MeanVC 2 / LLVC ONNX availability and, when a weight is present, measures 40 ms chunk mean / p99 / RTF on CPU only. Missing weights or runtime produce an `UNTESTED` row with upstream links and checksum steps; no number is invented. |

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

## Upstream status (W1-C snapshot 2026-12-08)

| Model | Status | Source |
| --- | --- | --- |
| MeanVC 2 | UNTESTED: released checkpoint / ONNX export not verified in this lane. | Paper <https://arxiv.org/abs/2606.09050>; demo <https://aslp-lab.github.io/MeanVC2/>; MeanVC v1 demo <https://aslp-lab.github.io/MeanVC/> |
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

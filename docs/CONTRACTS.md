# CONTRACTS.md — 冻结契约索引（Wave 1）

> 契约的单一真相源是 `crates/vc-protocol/src/`；本文件只做索引与变更流程说明。
> 二者冲突时，以源码 + 本波次 `W*-00` 任务单为准。

## 1. Wave 1 契约清单

| 模块 | 文件 | 冻结内容 |
| --- | --- | --- |
| 音频 | `crates/vc-protocol/src/audio.rs` | `INTERNAL_SAMPLE_RATE = 48_000`、`DSP_FRAME_SAMPLES = 480`、`INFER_SAMPLE_RATE = 16_000`、`INFER_CHUNK_SAMPLES = 640`；`EndpointFlow`、`AudioEndpointInfo`、`StreamMetrics` |
| DSP | `crates/vc-protocol/src/dsp.rs` | `VadState`、`DspConfig`（默认降噪/VAD 开启、hangover 200ms、preroll 40ms）、`DspTelemetry` |
| 推理 | `crates/vc-protocol/src/inference.rs` | `InferenceBackend`（默认 `CpuOnly`）、`ModelKind`、`InferenceConfig`（默认 2 线程 / 40ms / 锁 E-Core）、`InferenceMetrics`、`trait VoiceConverter: Send` |
| 控制面 | `crates/vc-protocol/src/lib.rs` | `EngineCommand`、`EngineInfo`（Named Pipe 传输在 Wave 2 扩契约） |

## 2. 依赖锁定

根 `Cargo.toml` 的 `[workspace.dependencies]` 为唯一依赖来源：`thiserror 2.0.21`、`rtrb 0.4.1`、`nnnoiseless 0.5.2`（默认 features 关闭）、`rubato 5.1.0`、`windows 0.101.0`（指定 Win32 features）、`ort 2.0.0-rc.15`。

并行 Worker **不得**新增依赖、不得修改根 `Cargo.toml` 或 `Cargo.lock`；契约缺口走阻塞报告。

## 3. 变更流程

1. 任一契约变更必须新开 `W*-00-R` 冻结批次，由架构师批准后在 `main` 落盘。
2. 变更必须同步更新本文件与对应契约测试。
3. 并行期内的契约修改一律视为阻塞，不得在 lane 分支上私自扩契约。

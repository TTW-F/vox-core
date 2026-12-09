# vox-core

Windows 游戏开黑实时变声器：无界面后台守护进程 `vc-engine` + Tauri v2 极简浅色控制端。
纯 CPU 流式推理，独显恒定 0% 占用；4 线程无锁环形缓冲，端到端延迟硬红线 ≤ 300ms（均衡默认挡 220–260ms，竞技极速挡 150–180ms）。

## 仓库结构

| 路径 | 职责 |
| --- | --- |
| `crates/vc-protocol` | 跨模块冻结契约（音频 / DSP / 推理 / 控制面） |
| `crates/vc-audio-io` | cpal WASAPI 采集、输出、环回与重采样 |
| `crates/vc-dsp` | RNNoise、VAD 休眠门控、SOLA、特效链 |
| `crates/vc-inference` | CPU-only ONNX Runtime 流式推理与 E-Core 亲和 |
| `crates/vc-engine` | 守护进程入口与线程编排 |
| `apps/` | Tauri v2 控制端（Wave 2） |
| `models/scripts/` | 模型导出/量化脚本（非运行时） |
| `bench/` | 压测脚本与报告（`bench/reports/` 不入库） |

## 常用命令

```powershell
cargo build --workspace
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# 机械门禁（提交前必须全绿，退出码 0）
powershell -ExecutionPolicy Bypass -File scripts\gate.ps1
```

## 治理文档

`AGENTS.md`（行为宪法）、`MASTER_TASK_BOARD.md`（波次看板）、`docs/INVARIANTS.md`（工程铁律）、`docs/ARCHITECTURE.md`（架构定案）、`docs/CONTRACTS.md`（冻结契约）、`docs/UI_DESIGN.md`（前端设计系统）、`docs/GATES.md`（门禁规范）、`docs/ADR.md`（架构决策）、`docs/ENV_BASELINE.md`（环境基线）。

## License

Apache-2.0，见 `LICENSE`。

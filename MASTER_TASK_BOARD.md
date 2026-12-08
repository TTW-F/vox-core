# MASTER_TASK_BOARD.md — 单真相源任务看板

> 状态流转权归首席架构师。Agent 只能把批次推进到 `IN_PROGRESS` 并提交验收证据；
> **`DONE` 必须由架构师验收后书面指示**，Agent 不得自行改写。

## 1. 阶段总览

| 阶段 | 名称 | 核心交付 | 状态 |
| --- | --- | --- | --- |
| P0 | 开发基座与门禁 | 环境基线、Rust Workspace 骨架、治理文档、`scripts/gate.ps1` 机械门禁 | IN_PROGRESS |
| M1 | 算法基线与低延迟裸音频管线 | 4 线程无锁环形缓冲、WASAPI 采集/播放、RNNoise + Silero VAD v5、40ms Pre-Roll、200ms 静音休眠 | LOCKED |
| M2 | MeanVC 2 流式推理合入与硬件隔离 | ONNX 量化流式推理、LLVC 兜底、CPU 单核 RTF 达标、独显零占用验证 | LOCKED |
| M3 | Tauri v2 极简浅色顶栏控制端 | 浅色顶栏 UI、Named Pipe 控制面、退托盘销毁 WebView、切音色 < 100ms | LOCKED |
| M4 | 自研 SYSVAD 驱动与 WHQL 商业加固 | 虚拟声卡驱动、签名与 WHQL、安装/卸载/回滚、商业分发加固 | LOCKED |

## 2. 批次登记

| 批次 | 标题 | 归属阶段 | 状态 | 备注 |
| --- | --- | --- | --- | --- |
| P0-00 | 环境探针 + 开发基座与机械门禁初始化 | P0 | IN_PROGRESS | 仓库根目录：`D:\AAA-BianShen`（按项目工作区约定，任务单原路径 `D:\Projects\vox-core` 未采用） |
| P0-01 | 待架构师下发 | P0 | LOCKED | — |
| M1-00 | 待架构师下发 | M1 | LOCKED | — |
| M2-00 | 待架构师下发 | M2 | LOCKED | — |
| M3-00 | 待架构师下发 | M3 | LOCKED | — |
| M4-00 | 待架构师下发 | M4 | LOCKED | — |

## 3. 当前批次验收清单（P0-00）

- [x] `docs/ENV_BASELINE.md` 由真实命令采集生成，无虚构项。
- [x] 5 个 crate 最小骨架可编译、可测试；`vc-engine --version` 退出码 0。
- [x] 5 份治理文档落地，`// @rt-hot-path` 示范文件就位。
- [x] `scripts/gate.ps1` 6 项检查全绿，且有反证记录。
- [ ] 架构师验收 → 流转 `DONE`（等待指示）。

## 4. 变更规则

1. 新增批次必须由架构师在看板登记后，方可开工。
2. 任何状态变更需附证据链接或原文输出；无证据不得改状态。
3. 看板与实际仓库不一致时，以看板为准，先修仓库再施工。

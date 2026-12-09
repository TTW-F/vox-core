# MASTER_TASK_BOARD.md — 单真相源任务看板

> 本看板是唯一真相源。状态只能由架构师指示或由任务单明确授权的 Agent 流转；
> 并行 Worker 严禁修改本文件。

## 1. 波次总图

| 波次 | 阶段目标 | 契约冻结 `W*-00` | 并行施工泳道 | 合流封箱 `W*-INT` |
| --- | --- | --- | --- | --- |
| Wave 1 | 核心引擎闭环与硬件基线（M1 + M2 底座一次性打通） | 锁死全部 M1/M2 Rust 依赖与 `vc-protocol` 音频/DSP/推理契约；建 3 个 Worktree | Lane A `w1/audio-io`：WASAPI 采集/输出/环回 + 重采样；Lane B `w1/dsp-core`：480 帧拼装 + RNNoise + VAD 休眠/预缓冲 + SOLA + 对讲机/限幅；Lane C `w1/infer-core`：ort 流式推理封装 + 265K E-Core 亲和性 + MeanVC 2 导出与压测脚本 | 合流 3 分支 → 总装 `vc-engine` 4 线程无锁引擎 → 真机延迟/CPU/0% 独显压测 → 清理 Worktree |
| Wave 2 | 完整产品形态（后台常驻服务 + Tauri 极简控制端 + 音色管线） | 锁死 Named Pipe IPC 协议、全局热键契约与音色资产清单 Schema；建 3 个 Worktree | Lane A `w2/engine-daemon`：Named Pipe 服务 + 全局热键 + 托盘看门狗 + 设备热插拔恢复；Lane B `w2/desktop-ui`：Tauri v2 浅色顶栏 UI + 关窗销毁 WebView + 30Hz 电平表；Lane C `w2/voice-assets`：零样本参考音频特征提取器 + 内置音色库 + 自动回归压测套件 | 合流 3 分支 → 端到端游戏实测（CS2/瓦罗兰特/KOOK）→ 产出 Alpha 安装包 |
| Wave 3 | 商业加固与自有虚拟声卡（M4） | 锁死驱动接口与安装包清单；建 2 个 Worktree | Lane A `w3/sysvad-driver`：自研 SYSVAD 虚拟麦克风驱动与 INF；Lane B `w3/installer-ops`：静默安装卸载器、日志脱敏与崩溃转储 | 签名/WHQL 验证 + 反作弊兼容性回归 + 正式版封箱 |

## 2. 批次登记

| 批次 | 标题 | 归属 | 状态 | 备注 |
| --- | --- | --- | --- | --- |
| P0-00 | 环境探针 + 开发基座与机械门禁初始化 | P0 | DONE | commit `eb720a0`，gate 6/6 全绿 |
| W1-00 | Wave 1 契约冻结、依赖锁死与 Worktree 预置 | Wave 1 | DONE | 仓库根 `D:\AAA-BianShen`；worktree 根 `D:\AAA-BianShen-wt\`；本批次按首席架构师 6 份定稿原样落盘，gate Check 1 覆盖 9 份权威文档，`vc-protocol` 按 `docs/CONTRACTS.md` §1–2 冻结 |
| W1-A | WASAPI 低延迟音频 I/O 引擎 | Wave 1 Lane A | DONE | 分支 `w1/audio-io`，commit `f1014e5`；已合入 `main`（merge `db28aee`） |
| W1-B | 零分配 DSP 链 + RNNoise + VAD 休眠防吞字 + SOLA | Wave 1 Lane B | DONE | 分支 `w1/dsp-core`，commit `5384e5b`；已合入 `main`（merge `acaa003`） |
| W1-C | ONNX 流式推理 + 265K E-Core 隔离 + MeanVC 2 压测 | Wave 1 Lane C | DONE | 分支 `w1/infer-core`，commit `25130cc`；已合入 `main`（merge `f67edd0`）；MeanVC 2 官方权重已下载并 SHA-256 校验通过（`models/weights/meanvc2/`，本地 gitignore）；官方 speaker WavLM/ECAPA 已补齐，40ms RTF 0.75–0.786、120ms RTF 0.287–0.308（E-Core `[16,17]` 单线程，zero-proxy 计算口径）；真实音色单样本 A/B 通过（WavLM 余弦 0.856/0.828 vs target，source 0.399；Resemblyzer 0.742/0.715，source 0.589）；40ms/120ms DiT 均导出单步 ONNX（无 KV cache，分别 4.0/5.6 ms/step），Vocos 仍为 TorchScript，Rust 集成待做 |
| W1-INT | Wave 1 合流、总装与真机压测封箱 | Wave 1 | DONE_WITH_KNOWN_LIMITATION | 本批次总装提交见 `git log -1`；gate 7/7（11/11 文档、Check 7 `[SKIP]`）；`bench-dsp` mean 35.46µs / P99 45µs / RTF 0.0035 PASS；`bench-infer` `heuristic=false`、`pinned=[16,17]`、EP=0、18M Proxy RTF 0.0403 PASS；`bench-loopback` RNNoise ON 下扬声器 net median 43.4ms、`render_underruns=23040`，未达 35ms/0 xrun 红线，已落盘为 HIL 已知限制；三类契约镜像已清零；Worktree 已清理；MeanVC 2 官方权重与 speaker 已补齐，40ms/120ms RTF 0.75–0.786 / 0.287–0.308，真实音色单样本 A/B 通过，两个 DiT 单步 ONNX 已导出，Vocos/Rust 集成未完成 |
| W1-C-MVC2 | MeanVC2 官方权重补全、speaker 接入与真实音色 A/B | Wave 1 Lane C 收尾补测 | DONE | 2026-12-09；官方 5 个 MeanVC2 权重 + `wavlm_large_finetune.pth`（1,301,926,579 B，SHA-256 `51f07e3b...f7f94b`）全部校验；WavLM config `missing=0`；真实 target 单样本 40ms RTF 0.838、120ms RTF 0.351（3.8s 音频）；WavLM 余弦 0.856/0.828 vs target（source 0.399），Resemblyzer 0.742/0.715（source 0.589），官方 demo 0.801/0.799；40ms/120ms DiT ONNX 已导出（无 KV cache，4.0/5.6 ms/step）；Vocos/Rust 集成仍待做；证据 `bench/reports/meanvc2_speaker_eval.json`、`bench/reports/w1_int_hil_report.md`；代码提交 `daaf582`、`f2d9734`、`8a821a2`、`c085f3f` |
| W2-00 | Wave 2 契约冻结（Named Pipe IPC / 热键 / 音色 Schema） | Wave 2 | READY_FOR_W2_00 | 待架构师下发；UI 脚手架 `apps/desktop-ui` 为未跟踪 WIP，不纳入 W1-INT 提交 |
| W2-00-R1 | 真实前后端接线抢修（Named Pipe + WASAPI 运行时 + 前端去 mock） | Wave 2 前置（架构师直属） | DONE_UNCOMMITTED | 2026-12-09；基于 `aa3d5dd`。引擎新增 `wire/dsp_cell/runtime/daemon/daemon_view/daemon_run/pipe`：真实 WASAPI 采集→DSP→渲染、`\\.\pipe\vox-core-engine-v1` 单连接严格一问一答、`GetSnapshot`/`GetTelemetry`、卡死看门狗；Tauri `engine_request` 异步化并新增 `start_engine`；前端删除 `mock-engine.ts` 与全部 simulated 分支，空态/能力位/断线恢复真实化。真机实测：`SteelSeries Sonar - Microphone`→`Voicemeeter Input`、28 个真实端点、缓冲延迟 33ms、引擎 CPU 4.9–5.2%、frames 5767；离线点击启动引擎、杀掉引擎触发 `IPC_LOST` 后自动重连均通过。`scripts/gate.ps1` 7/7、29 assertions；前端 18 tests、typecheck、build 通过；Tauri 严格 clippy 通过。工作区未提交，待 W2-00 正式归档；AI 变声/音色资产/全局热键仍按能力位显示未接入 |
| W2-00-LATENCY-300 | 全项目端到端延迟硬红线由 140 ms 修订为 300 ms，并建立均衡/极速双挡位 | Wave 2 前置（架构师直属） | DONE | 2026-12-09；commit `2773dc1`。PRD §1.2、INVARIANTS PERF-04、ARCHITECTURE §3 双挡位预算表、GATES §3.2 四挡验收线、ADR-010 全部落盘（ADR-009 加历史修订注记）；`bench-loopback` 判定改为无降噪 45 ms / RNNoise 0.2 65 ms / AI 300 ms，新增 `--no-denoise`，并把脉冲注入与包络检测线程拆至 `bench_loopback_threads.rs` 守住 450 行红线；前端性能条文案改“红线 ≤ 300 ms”、状态灯改 `> 260 ms` 黄 / `> 300 ms` 红（该两文件仍属 W2-00-R1 未提交工作区，待 W2-00 正式归档）；RNNoise vendor 训练脚本移出 `crates/vc-dsp/third_party` 至 `models/scripts/rnnoise_upstream/` 以守住零 `.py` 运行时边界；`scripts/gate.ps1` 7/7、29 assertions，前端 `tsc --noEmit` 通过 |
| R-01 | 降噪方案调研（nnnoiseless / RNNoise 0.2 / DFN3 / DPDFNet2 / FastEnhancer） | 架构师直属（非 Wave） | DONE | 2026-12-09；报告 `research/noise-suppression/降噪方案调研报告.md`，图表 `research/noise-suppression/charts/`，原始结果 `research/noise-suppression/outputs/*.json`；三段真实素材 + 0/5/10 dB 合成实测；未改运行时，依赖/预算变更待 W*-00 决策；工作区未提交 |
| W2-00-DENOISE | 冻结降噪后端契约、升级 RNNoise 0.2（AVX2）与 HIL 延迟重测 | Wave 2 前置（架构师直属） | PAUSED_AS_FALLBACK | 2026-12-09；`DspConfig`/`vc-engine` 零变更；已完成 vendored C 引擎 + 手写 FFI + `cc` 强制 AVX2，`cargo test -p vc-dsp` 26/26、`bench-dsp` mean 104.18µs/P99 209µs/RTF 0.0104；因 DFN3 质量验证通过，本后端保留为 `rnnoise-fallback`，不再作为默认；工作区未提交 |
| W2-00-DFN3 | 验证并接入官方 DeepFilterNet3、300 ms 账本与 MeanVC 2 120 ms 默认 | Wave 2 前置（架构师直属） | DONE_STAGE1 | 2026-12-09；Stage 0 报告 `bench/reports/w2_dfn3_stage0_report.md`；官方 `v0.5.6` commit `978576a`、模型 SHA-256 `C94D91F7...B63616`，真实素材 OVRL 2.646/SIG 2.933/BAK 3.964、键盘带 -30.71 dB、30 ms、60k 帧 P99 1.736 ms/RTF 0.0626；`deep-filter-rt 0.2.0`（OVRL 1.834）与 `dfn3_rs 0.1.2`（1.848）均淘汰；Stage 1 已把默认切到 DFN3、RNNoise 0.2 自动 fallback，模型走 gitignored 目录 + SHA-256 拉取脚本，ARCHITECTURE/GATES/INVARIANTS 校准 30 ms/75 ms/P95 85 ms；HIL `render_underruns` 仍为 KNOWN_LIMITATION |
| W2-00-MEANVC120 | MeanVC 2 120 ms 扶正（Stage 2，与 DFN3 解耦） | Wave 2 前置（架构师直属） | READY | Stage 1 已交付；当前 `vc-inference` 仍按 640 samples / 40 ms 硬编码，120 ms 需要 1920 samples @16 kHz 的新 ONNX 图、缓冲/切块逻辑；40 ms 保留“竞技极速挡”，LLVC 继续做老旧 CPU 兜底；不阻塞 Stage 1 |
| W2-00-UNBLOCK-GPU | 解除 GPU 绝对禁令、开放 DirectML 加速选项与前端渲染松绑 | Wave 2 前置（架构师直属） | DONE | 2026-12-09；commit `11b46dc`。PRD §1.2/§4、INVARIANTS PERF-01/§5、UI_DESIGN §4、ARCHITECTURE §1/§2/§5、ADR-012、CONTRACTS §2.3/§2.3.1 全部落盘：默认 `CpuOnly` 不变，新增 `GpuPreferred`（DirectML 核显/独显统一，初始化失败静默回退 CPU），`AutoIgpu` 保留为兼容别名；删除 `--disable-gpu` 强制检查与 `backdrop-blur` / `backdrop-filter` 扫描（`dark:`、Radix、重型库与交互校验保留）；退托盘改为 1 秒内 `destroy()` WebView2。`scripts/gate.ps1` 7/7、28 assertions、exit 0；`vc-protocol` 13/13；前端 typecheck + 18 tests；Tauri `cargo check` 通过。`apps/desktop-ui` 与 `vc-engine` daemon 接线仍属 W2-00-R1 未提交工作区 |
| W2-IO-UNDERRUN | `bench-loopback` 脉冲喂入/渲染缓冲欠载根因专项排查（P1） | Wave 2 前置（I/O 专项） | DONE_WITH_HIL_VARIANCE | 2026-12-09；根因为 500 ms 检测尾期空环补零 + 启动 250 ms 预热前喂入 + 10 ms 生产块与 2.667 ms 渲染 tick 的局部缺口被按帧计成 23k 次欠载。`vc-audio-io` 仅在渲染环完全为空时计真实饥饿；`bench-loopback` 改为活跃窗口快照并单独输出 `render_tail_underruns`。语音探针换为 200 ms 真实语音片段，DFN3 检出 20–27/20，ON median 62–79 ms（<=80 PASS），活跃 `render_underruns=0`；Bypass median 59–126 ms，最好 59.2 ms，未稳定压到 50 ms，受 Voicemeeter 2.667 ms 共享引擎周期限制，保留为 HIL 驱动限制。证据 `bench/reports/w2_unblock_gpu_report.md`、`w2_unblock_gpu_loopback_on.txt` / `_off.txt` |

## 3. 变更规则

1. 新增波次必须由架构师登记后，方可进入 `W*-00`。
2. 任何状态变更需附证据（commit hash / gate 输出 / 压测报告），无证据不得改状态。
3. 并行 Worker 只读本文件；发现状态与实际不符，报告架构师，不得自行修正。

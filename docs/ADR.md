# ADR.md — 架构决策记录（Architecture Decision Records）

- **文档状态**：ACTIVE（由首席架构师维护）

---

## ADR-001：核心引擎采用纯 Rust 独立守护进程 + Tauri v2 前端双进程架构

- **背景**：实时音频流对 GC 停顿极度敏感；Electron 整包常驻内存高且易吃显存；Python 打包体积大且受 GIL 限制。
- **决策**：核心音频与推理层用 Rust 编译为无界面独立进程 `vc-engine.exe`；界面层采用 Tauri v2（禁用 GPU 加速，退托盘销毁 WebView），两者通过 Windows Named Pipe 通信。
- **后果**：UI 崩溃或关闭完全不影响游戏开黑语音；后台常驻内存可稳定压进 300MB 以内；代价是需要维护一套清晰的 IPC 协议（已在 `docs/CONTRACTS.md` 冻结）。

## ADR-002：WASAPI 强制默认 Shared Mode + 事件驱动（`IAudioClient3`）

- **背景**：探针发现测试机并存 22 个 Render 与 17 个 Capture 端点（Voicemeeter、Sonar、YY、网易等）。WASAPI Exclusive Mode 虽然延迟略低，但会锁死设备导致游戏或语音软件报错无声。
- **决策**：默认采用 Shared Mode + `AUDCLNT_STREAMFLAGS_EVENTCALLBACK`，优先通过 `IAudioClient3::GetSharedModeEnginePeriod` 申请最小允许硬件周期，不支持时自动降级至 `IAudioClient::Initialize`。
- **后果**：100% 兼容多软件并发开黑，且在现代 Windows 11 音频栈上可实现 2.67ms–10ms 的极低引擎周期。

## ADR-003：虚拟麦克风采用端点无关抽象，不硬编码依赖 VB-Cable

- **背景**：用户机器普遍已安装 Voicemeeter、Sonar 或其他虚拟声卡，强依赖 VB-Cable 会导致安装冲突与探针阻塞（本机即未安装 VB-Cable）。
- **决策**：`vc-audio-io` 将虚拟输出抽象为任意 `DEVICE_STATE_ACTIVE` 的 WASAPI Render 端点。Wave 1–2 使用本机 Voicemeeter VAIO 验证实声，自动化延迟压测采用 WASAPI Loopback；Wave 3 交付自有品牌 WHQL 签名 SYSVAD 驱动。
- **后果**：彻底消除前期驱动阻塞，Wave 3 无缝替换默认输出设备而无需重构上层管线。

## ADR-004：AI 主引擎选择 MeanVC 2 (ONNX 纯 CPU) + LLVC 兜底，放弃 RVC 主路线

- **背景**：RVC 为非流式架构，需单人训练、滑窗硬切延迟高且强依赖独显，直接冲突“开黑不抢显卡、零样本秒切音色”的产品定位。
- **决策**：采用 18M 参数原生因果流式架构 MeanVC 2 作为主引擎，导出 ONNX INT8/FP16 量化模型在 ONNX Runtime CPU Provider 上运行，并利用 Win32 `EfficiencyClass` API 将推理线程钉死在 Intel 265K 等混合 CPU 的 E-Core 上；LLVC 作为老旧 CPU 兜底。
- **后果**：实现独显 0% 占用与 100–130ms 级端到端延迟；代价是离线导出与流式隐状态缓存封装工程复杂度更高（集中在 `vc-inference` 与 `models/scripts/` 攻坚）。

## ADR-005：采用 RNNoise 一级 VAD + 40ms 循环 Pre-Roll + 200ms 休眠门控

- **背景**：游戏开黑实际说话时间占比不足 20%，且机械键盘敲击极易误触发普通能量门控；若不做预缓冲，VAD 触发延迟会切掉开口第一个辅音。
- **决策**：复用 RNNoise 内置神经网络语音概率与能量双判；静音期维护 4 帧（40ms）循环历史缓冲，人声触发瞬间将历史帧作为首包送入空 AI 队列，静音持续 200ms 后挂起 AI 推理线程。
- **后果**：键盘声误触发率极低、闭麦 CPU 占用降至 0.5% 以下、开口零吞字且不增加稳态延迟。

## ADR-006：多 Agent 并行研发采用“波次制 + 契约冻结 + Worktree 物理隔离”

- **背景**：单任务串行派单导致研发吞吐低、跨模块契约事后修补返工严重。
- **决策**：每个波次分为 `W*-00`（契约落盘与 Worktree 建好）→ 多泳道并行（严格互斥 Write Allowlist，禁碰根 `Cargo.toml` 与 `vc-protocol`）→ `W*-INT`（合流总装、真机压测、清理 Worktree）。
- **后果**：3 倍并行吞吐，合并冲突趋近于零，架构师牢牢掌控全局契约与质量验收。

---

## ADR-007：桌面前端强制采用 Radix UI Primitives + Tailwind 浅色克制体系，禁用重型组件库与 CSS 模糊特效

- **背景**：桌面控制端为保护游戏独显强制关闭 WebView2 GPU 硬件加速（纯 CPU 软件渲染）；若允许 Agent 自由选型，极易出现手写残缺控件、或引入 AntD/MUI/Framer Motion 及 `backdrop-blur` 导致后台与开窗 CPU 飙升、风格跑偏。
- **决策**：前端交互层强制统一使用独立按需安装的 `@radix-ui/react-*` 无样式原语配合 Tailwind 浅色 Token 封装（规范固化于 `docs/UI_DESIGN.md`）；禁止重型 UI/动画库、禁止暗黑模式与冷灰底色、禁止 `backdrop-blur`、禁止 React 顶层承接 30Hz 遥测重渲染。
- **后果**：前端产物体积极小、键盘无障碍与弹窗/焦点管理零缺陷、纯 CPU 渲染流畅无卡顿，且可通过静态门禁 100% 机械约束 Agent 产出。
- **门禁落点**：`scripts/gate.ps1` Check 7（Wave 2 前端 Radix 原语与无 GPU 视觉静态扫描）。

## ADR-008：40ms 竞技默认挡 + 120ms 省电挡；Vocos 只导神经网络骨架，ISTFT 在 Rust 侧纯数学实现；WavLM 永不进入常驻引擎

- **背景**：W1-D 实测 MeanVC 2 的 120ms 挡 RTF 更漂亮，但 120ms 仅攒语音帧的固有窗口就占满 120ms，叠加计算与音频缓冲后端到端必然突破 140ms 竞技红线；同时 1.3GB WavLM 音色提取权重若进入 `vc-engine` 常驻进程，会直接击穿 PERF-05 的 300MB 内存上限；Vocos 的 `aten::complex` / `aten::istft` 无法直接导出 ONNX，硬导只会空耗工时。
- **决策**：
  1. 40ms 为**竞技低延迟默认挡**，120ms 仅作为 Wave 2 设置页的“高音质/省电”可选挡，不得替代默认挡。
  2. Vocos 导出在 ISTFT 前切开：`vocos_head_*.onnx` 只输出实数 `real/imag` 频谱，最后一步 ISTFT + Hann 窗 overlap-add 由 `vc-inference::Istft` 用 `realfft` 在 Rust 侧纯数学完成，全程零 Python、零复数算子。
  3. 1.3GB `wavlm_large_finetune.pth` 严格剥离出实时引擎：内置音色离线预提取为几 KB `speaker.f32bin`；用户克隆时按需拉起一次性提取进程，产出后立即退出，`vc-engine` 任何路径都不得加载该权重。
  4. DiT 的 4 个 KV-Cache 阶段图按需懒加载，同一时刻只驻留一个阶段 session；首包图完成首步后立即释放，以守住 300MB 常驻内存红线。
- **后果**：40ms 纯 Rust+ONNX 管线在 2 颗 E-Core 上 RTF 约 0.24（稳态）、常驻内存约 220MB、显存 0MB；120ms 仅作可选高音质挡。代价是 40ms 首包需累计 160ms 分析窗，端到端延迟验收必须按“稳态 + AI 队列”口径单独测量。
- **门禁落点**：`git ls-files` 零 `.pt/.pth/.onnx/.wav`；`scripts/gate.ps1` 7/7。

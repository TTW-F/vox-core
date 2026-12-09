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

---

## ADR-009：淘汰 `nnnoiseless 0.5.2`，默认实时降噪升级为 RNNoise 0.2（强制 AVX2）

- **背景**：`nnnoiseless 0.5.2` 是 RNNoise 旧模型的纯 Rust 移植。真实混合素材实测键盘带（1–4 kHz）仅衰减 **-15.0 dB**，DNSMOS **OVRL 1.731 / SIG 2.536 / BAK 2.178**；真机试听出现明显“声码器化”、人声被过度破坏的问题，已不具备游戏开黑可用性。
- **决策**：默认游戏降噪后端替换为 **RNNoise 0.2（48 kHz / 480 samples）**，并强制 AVX2 编译；保持 `DspConfig`、`vc-engine` 与 `DenoiseStage::process(frame, output)` 双参数签名零变更。`DenoiseBackend` 仅作为 `vc-dsp` 内部构造参数，默认 `RnnoiseV2`；`DeepFilterNet3` 只保留枚举位，传入时安全回退 RNNoise 0.2，不暴露给玩家。
- **实测依据**：同一真实混合素材上，RNNoise 0.2 键盘带 **-32.2 dB**、整体 **-22.58 dB**，DNSMOS **2.580 / 2.808 / 4.036**；Release + AVX2 下 RTF **0.0297**、P99 **0.617 ms**，算法时延 **20 ms**。标量构建 RTF 约 0.084，开 AVX2 约 3 倍收益，因此构建期必须硬注入 `/arch:AVX2` 或 `-mavx2`。
- **淘汰/暂缓依据**：
  - FastEnhancer Small：算法时延 10.67 ms，但 SIG 仅 2.282（低于旧模型），ONNX 偶发最高 28 ms 尾延迟抖动。
  - DeepFilterNet3：官方 CLI 质量最高（OVRL 2.646 / SIG 2.933 / BAK 3.964），但 30 ms 算法时延会把全链路推到约 143.4 ms，击穿 140 ms 红线；纯 Rust 移植 `deep-filter-rt` 质量缩水到 OVRL 1.834。
  - DPDFNet2：40 ms，仅适合离线克隆音频清洗；16 kHz 方案不值得引入额外重采样损耗。
- **工程约束**：禁止依赖开发者本机临时 `LIBCLANG_PATH`/libclang；采用预生成手写 FFI + `cc` 直接编译 vendored C 源码。完整模型 `rnnoise_data.c` 不进入 Git，放在 gitignored `models/weights/rnnoise2/`，由 `scripts/fetch_rnnoise2_model.ps1` 校验 SHA-256 后拉取；`build.rs` 从该目录编译，清空 `LIBCLANG_PATH` 仍可零配置构建。
- **UI 约束**：调音台只显示“键盘降噪（开/关）”，严禁出现 RNNoise 0.2、nnnoiseless 等工程名词。
- **后果**：全链路按真实 20 ms 算法时延 + 8.4 ms HIL 固定差值重算为 **133.4 ms**，仍守在 <= 140 ms；裸管线验收细分为降噪关 <= 35 ms、降噪开 <= 55 ms。`bench-loopback` 的 `render_underruns=23040` 仍是既有 I/O 限制，另立 P1 `W2-IO-UNDERRUN`，本 ADR 不掩盖该欠载。

> 红线修订说明（2026-12-09）：本条中的 140 ms 红线与“DFN3 击穿红线”结论均为当时决策依据；该红线已由 ADR-010 放宽至 300 ms，DFN3 的 30 ms 时延在新预算下已可容纳，但其是否接入仍需按 GATES §3.2 重新 HIL 验收。

---

## ADR-010：全链路端到端硬红线由 140 ms 放宽至 300 ms，并建立均衡 / 极速双挡位

- **背景**：
  - W1-INT HIL 实测表明 RNNoise 0.2 的真实算法时延为 20 ms（而非旧标称 10 ms），`bench-loopback` 裸管线净中位已达 43.4 ms，旧“裸管线 <= 35 ms”验收线本身已不可达；MeanVC 2 120 ms 挡在 265K E-Core 上 RTF 0.287–0.351，40 ms 挡 RTF 0.838，两挡均可稳定实时。
  - 继续守 140 ms 会让强降噪与抗抖动缓冲几乎没有余量：RNNoise 0.2 占 20 ms、DFN3 占 30 ms，DFN3 会把全链路推到约 143.4 ms 直接击穿红线，等于封死质量更高的降噪升级路径。
  - 产品优先级明确为“**开黑不掉帧 + 零爆音 + 音色自然度**”，而非把端到端数字压到 140 ms 以内；在 WASAPI 共享模式下 300 ms 封顶仍能保证竞技报点不抢话。
- **决策**：
  1. 全链路硬红线统一放宽至 **<= 300 ms**；裸管线 Bypass 无降噪 **<= 45 ms**，开降噪（RNNoise 0.2）**<= 65 ms**。
  2. 建立双挡位预算：**均衡默认挡**（MeanVC 2 120 ms + RNNoise 0.2 20 ms）实机合计约 230–255 ms，预留 45–70 ms 驱动与抗抖动余量，硬红线 <= 300 ms、Median 目标 <= 260 ms；**竞技极速挡**（MeanVC 2 40 ms + RNNoise 0.2 20 ms）合计约 150–180 ms，硬红线 <= 220 ms、Median 目标 <= 180 ms。
  3. 前端状态灯同步为 `> 260 ms` 预警黄灯、`> 300 ms` 告警红灯；`bench-loopback` 按挡位判定（45 / 65 / 300 / 220 ms），`scripts/gate.ps1` 校验项与阈值不变。
- **后果**：
  - 默认模式可放心采用 120 ms 低 CPU 挡位，为 RNNoise 0.2 及后续 DFN3 留出真实余量；抗抖动缓冲可吸收驱动与调度毛刺，优先保证零爆音、不断帧。
  - 放宽的是“硬红线”而非“目标值”：均衡挡仍以 220–260 ms 为设计目标，300 ms 只是不可逾越的封顶线；极速挡面向竞技极限，220 ms 封顶。
  - 旧文档与 `research/` 中出现的 140 ms 均为历史决策证据，保留原样；本条生效后，所有活动验收线以 `docs/GATES.md` §3.2 为准。

---

## ADR-011：默认实时降噪切换为官方 DeepFilterNet3 v0.5.6，RNNoise 0.2 保留为自动 fallback

- **背景**：
  - ADR-009 的 RNNoise 0.2 在真实混合素材上键盘带 -32.2 dB、DNSMOS 2.580 / 2.808 / 4.036，质量可用，但 SIG 与自然度仍有提升空间；ADR-010 将端到端红线放宽到 300 ms 后，30 ms 的 DeepFilterNet3 已能进入预算。
  - Stage 0 对 2024–2026 候选做了真实素材复跑：官方 DFN3 `v0.5.6` 达到 OVRL 2.646 / SIG 2.933 / BAK 3.964、键盘带 -30.71 dB、算法时延 30 ms、RTF 0.0604；`deep-filter-rt 0.2.0`（OVRL 1.834 / SIG 1.994）与 `dfn3_rs 0.1.2`（OVRL 1.848 / SIG 2.010）虽然体积小、时延低，但 SIG 严重缩水，不能作为默认；`v0.5.7-pre`（SIG 2.868）也低于 2.90 门槛。
- **决策**：
  1. 锁定官方仓库 `github.com/Rikorose/DeepFilterNet` tag `v0.5.6`，commit `978576aa8400552a4ce9730838c635aa30db5e61`；Cargo 使用 git 依赖 `default-features = false, features = ["tract"]`，不启用 `default-model` 的 `include_bytes!` 路径。
  2. 模型 `DeepFilterNet3_onnx.tar.gz`（7,983,136 B，SHA-256 `C94D91F70911001C946E0FABB4AA9ADC37045F45A03B56008CB0C8244CB63616`）不进入 Git，放在 gitignored `models/weights/deepfilternet3/`，由 `scripts/fetch_dfn3_model.ps1` 下载并校验；运行时用 `DfParams::new(PathBuf)` 从外部文件加载。
  3. `DenoiseBackend` 默认 `DeepFilterNet3`；缺权重、SHA-256 不符或 tract 初始化失败时记录告警并自动回退 `RnnoiseV2`，严禁 panic。RNNoise 0.2 的 vendored C 源码、手写 FFI 与 20 ms 链路保留，不删除。
  4. `DenoiseStage::process(frame, output)` 双参数签名、`DspConfig`、`vc-engine` 主管线零变更。
  5. VAD 使用 DFN3 `process` 返回的局部 SNR 线性归一化到 `[0,1]` 喂给现有 `VadGate`（`((lsnr+15)/50).clamp(0,1)`，0.45 约对应 7.5 dB）；不引入 Silero / WebRTC 等额外模型，DFN3 不可用时沿用能量判据支撑 200 ms 闭麦休眠。
- **文档校准**：
  - `ARCHITECTURE.md` §3 降噪行由 RNNoise 0.2 20 ms 改为 DFN3 30 ms，裸管线开降噪验收线 `<= 65 ms` 校准为 `<= 75 ms`（P95 `<= 85 ms`）；均衡挡 `<= 300 ms`、极速挡 `<= 220 ms` 不变。
  - `GATES.md` §3.1 / §3.1.1 / §3.2 同步 DFN3 质量、60,000 帧与 30 ms 口径；`bench-loopback` 的 `render_underruns = 23040` 继续标 `KNOWN_LIMITATION`，专项 `W2-IO-UNDERRUN` 保持 OPEN。
  - `ADR-010` 原文不动；本 ADR 只记录降噪后端切换及其预算影响。
- **后果**：
  - 默认链路获得更高的 SIG/自然度，代价是算法时延由 20 ms 增至 30 ms；均衡挡实机预算约 240–265 ms，仍守在 <= 300 ms。
  - 包体不再内嵌 7.98 MB 模型，但部署时必须执行模型拉取脚本；首次缺少权重会安全落到 RNNoise 0.2，不阻断引擎启动。
  - `deep-filter-rt` / `dfn3_rs` 的“小包体 + 低时延”路线保留为历史调研结论，不进入默认实现。

---

## ADR-012：废除 AI 推理与 WebView2 的绝对 GPU 禁令，改为「默认纯 CPU 护航 + 可选 DirectML 显卡加速 + 退托盘销毁前端」

- **背景**：
  - 原 `PERF-01` 与 `UI_DESIGN` 把「独显 0% / 0 MB」和「WebView2 强制 `--disable-gpu`」写成绝对禁令。实际落地暴露三个问题：弱 CPU 机器（低压轻薄本 / 老平台）纯 CPU 跑 MeanVC 2 时余量不足；WebView2 纯软件光栅化使阴影、模糊与细腻过渡明显粗糙，控制端难以达到消费级质感；本地参考音频的音色特征提取在 CPU 上耗时偏长。
  - CUDA 路线需要捆绑数百 MB 运行库并对驱动版本敏感，与「开箱即用、包体克制」冲突；DirectML 是 Windows 原生、核显/独显统一、无需 CUDA 的可行折中。
- **决策**：
  1. **默认挡不变**：`InferenceBackend::default()` 仍为 `CpuOnly`；默认挡不注册任何 DirectML / CUDA Provider，独显维持 ~0% / 0 MB。
  2. **新增显式挡位**：`InferenceBackend::GpuPreferred` 通过 DirectML Execution Provider 统一调用可用的核显或独显；无可用适配器、驱动不兼容或 EP 初始化失败时，必须记录告警并静默回退 `CpuOnly`，严禁 panic。`AutoIgpu` 保留为 `GpuPreferred` 的兼容别名，避免破坏既有调用方与线缆枚举值。
  3. **不引入 CUDA**：所有 GPU 路径只走 DirectML，不随包分发 CUDA / cuDNN / TensorRT，避免包体膨胀与驱动绑定。
  4. **禁止运行期设备漂移**：推理后端在引擎启动（`vc-inference` 构造）时一次性选定；切换 CPU / GPU 挡位必须由用户显式操作并重启引擎。运行中不监听适配器增减、不做热迁移，避免音频断流、显存尖峰与流式隐状态丢失。
  5. **前端松绑**：删除 `--disable-gpu` 强制启动参数与 CSS 阴影 / 模糊 / 过渡禁令，允许 WebView2 硬件加速与消费级视觉特效；后台零显存不再依赖软件光栅化，而由「退托盘 1 秒内销毁 WebView2 实例」这一生命周期铁律保证。纯浅色视觉系统与顶部 3 标签页信息架构不变。
  6. **门禁同步**：`scripts/gate.ps1` Check 7 删除 `--disable-gpu` 存在性检查与 `backdrop-blur` / `backdrop-filter` 扫描，仅保留重型 UI 框架黑名单、Radix 原语、`dark:` 与交互形态硬约束；Check 1–6 严格度不变。
- **后果**：
  - 默认用户体验与红线不变：不开启显卡加速时独显仍为 ~0%，竞技游戏不受影响。
  - 开启显卡加速后，变声器与游戏共享 GPU / 显存，可能在重载游戏下产生帧时间抖动；设置页必须明确提示并要求重启引擎，默认保持 CPU 护航。
  - DirectML 的算子覆盖与性能因厂商驱动而异；必须在启动时探测并回退，能力位与遥测需如实上报「请求挡位 / 实际生效挡位」。
  - 前端获得硬件加速后开窗质感提升；退托盘销毁机制成为后台零显存的唯一保障，任何延后销毁都视为违反 `INVARIANTS.md §5`。
- **取代关系**：本条取代 ADR-001 中「WebView2 禁用 GPU 加速」、ADR-007 中以纯 CPU 软件渲染为前提的 GPU 论证及 `backdrop-blur` 禁令；ADR-007 的 Radix 强制、重型库禁令、30Hz 遥测约束与纯浅色视觉体系继续有效。ADR-004 的「MeanVC 2 默认 CPU」不变，DirectML 仅为可选加速路径。

## ADR-008：40ms 竞技默认挡 + 120ms 省电挡；Vocos 只导神经网络骨架，ISTFT 在 Rust 侧纯数学实现；WavLM 永不进入常驻引擎

> 历史记录：本条的「40ms 默认挡」已被 W2-ALPHA-SHIP 修订为「120ms 均衡默认、40ms 极速可选」；保留原文以追溯 W1-D 决策。

- **背景**：W1-D 实测 MeanVC 2 的 120ms 挡 RTF 更漂亮，但 120ms 仅攒语音帧的固有窗口就占满 120ms，叠加计算与音频缓冲后端到端必然突破 140ms 竞技红线；同时 1.3GB WavLM 音色提取权重若进入 `vc-engine` 常驻进程，会直接击穿 PERF-05 的 300MB 内存上限；Vocos 的 `aten::complex` / `aten::istft` 无法直接导出 ONNX，硬导只会空耗工时。
- **决策**：
  1. 40ms 为**竞技低延迟默认挡**，120ms 仅作为 Wave 2 设置页的“高音质/省电”可选挡，不得替代默认挡。
  2. Vocos 导出在 ISTFT 前切开：`vocos_head_*.onnx` 只输出实数 `real/imag` 频谱，最后一步 ISTFT + Hann 窗 overlap-add 由 `vc-inference::Istft` 用 `realfft` 在 Rust 侧纯数学完成，全程零 Python、零复数算子。
  3. 1.3GB `wavlm_large_finetune.pth` 严格剥离出实时引擎：内置音色离线预提取为几 KB `speaker.f32bin`；用户克隆时按需拉起一次性提取进程，产出后立即退出，`vc-engine` 任何路径都不得加载该权重。
  4. DiT 的 4 个 KV-Cache 阶段图按需懒加载，同一时刻只驻留一个阶段 session；首包图完成首步后立即释放，以守住 300MB 常驻内存红线。
- **后果**：40ms 纯 Rust+ONNX 管线在 2 颗 E-Core 上 RTF 约 0.24（稳态）、常驻内存约 220MB、显存 0MB；120ms 仅作可选高音质挡。代价是 40ms 首包需累计 160ms 分析窗，端到端延迟验收必须按“稳态 + AI 队列”口径单独测量。
- **门禁落点**：`git ls-files` 零 `.pt/.pth/.onnx/.wav`；`scripts/gate.ps1` 7/7。

---

## ADR-013：音频 I/O 迁移到 cpal，路由只拦同 ID 自激

- **背景**：Wave 1 的 `vc-audio-io` 直接手写 COM vtable（`IMMDeviceEnumerator` / `IAudioClient3` / 事件句柄），设备枚举、MixFormat 与共享流生命周期全部耦合在自研代码里。Voicemeeter 的 2.667 ms tick 与 10 ms DSP 块叠加时，任何事件循环/缓冲实现偏差都会放大成插零、声码器电音或设备兼容故障；同时输入只认 `Capture` 端点，用户无法把任意 Render 的 Loopback 视图接回引擎。
- **决策**：
  1. 设备枚举、共享流打开、Loopback 采集全部交给 `cpal 0.18.2`：`DeviceId` 作为持久化与 IPC 的稳定 ID；对 Render 设备调用 `build_input_stream` 由 cpal 原生加 `AUDCLNT_STREAMFLAGS_LOOPBACK`；移除 `windows` crate 的 COM 音频依赖。
  2. 输入源 = 全部 `Capture` + 全部 `Render` 的 `Loopback` 视图；输出目标/耳返 = 全部 `Render`。任意跨端点组合放行，包括 `B1 → AUX Input` 等跨总线跳线。
  3. 唯一硬拦截：`input.flow == Loopback && input.id == output.id` 的同端点自环（数学上必然 100% 数字自激）。禁止任何“同族设备/虚拟声卡”启发式拦截；输出等于系统默认播放设备时只记录可忽略警告。
  4. 启动固定 `Stopped`：已持久化的有效路由在用户显式启动时按原样打开；目标离线/不存在直接报错并停留 `Stopped`，严禁静默回退默认端点或冷启动自动拉流。持久化文件 `%LOCALAPPDATA%\vox-core\routing.json`。
  5. 渲染环在开流前预填充 30 ms 静音水垫，吸收共享引擎周期与 10 ms DSP 块节拍差；直通路径（Bypass + 降噪关）跳过 VAD 门控与 40 ms Pre-Roll 重复注入。
- **后果**：
  - `bench-tap` 5 s 直通抓包达到 tap1 == tap2、0 削波、活跃段 0 零值断层、活跃 xrun 0；Loopback 路由可由 UI/CLI 自由选择。
  - cpal 的 10 ms 共享缓冲 + 30 ms 水垫使 `bench-loopback` 的旧 50/80 ms 内部预算仍 FAIL（降噪关实测 P95 约 163 ms，降噪开 P95 约 174 ms），但满足 ADR-010 的 300 ms 端到端红线；该差异作为 HIL 已知限制记录，后续在 W2-ALPHA-INTEGRATE 用真变声链路复测。
  - v1.0 不再自研 SYSVAD 虚拟麦克风驱动，统一复用现有虚拟声卡或商业授权；ASIO 移入 Backlog。自研驱动仅保留为 v2+ 的独立分支预研，不阻塞 Wave 2。
- **取代关系**：本条取代 ADR-002 中“必须由自研 `IAudioClient3` 事件流承载采集/渲染”的实现约束；ADR-002 的“禁止 Exclusive Mode、锁定 Shared Mode”仍然有效。ADR-003 的“端点无关、不硬编码 VB-Cable”继续有效，并扩展到 Loopback 输入。

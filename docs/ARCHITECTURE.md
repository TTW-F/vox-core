# ARCHITECTURE.md — vox-core 系统架构设计蓝图

- **文档状态**：FROZEN（首席架构师定稿，取代 P0-00 草案）
- **基准验证平台**：Windows 11 x64 | Intel Core Ultra 7 265K (8P + 12E) | RTX 5060 Ti (16GB) | Voicemeeter VAIO

---

## 1. 进程边界与双进程隔离架构

系统拆分为两个物理隔离的操作系统进程，严禁合并为单进程：

```text
+---------------------------------------------------------------+
|  Process B: vox-ui.exe (Tauri v2 + React, 按需拉起/退托盘销毁)  |
|  - 不再强制 --disable-gpu，允许 WebView2 硬件加速              |
|  - 仅负责配置下发、音色管理、30Hz 电平表展示                     |
|  - 进程崩溃或销毁对语音通话 0 影响                               |
+-----------------------------+---------------------------------+
                              | Windows Named Pipe (\\.\pipe\vox-core-engine-v1)
                              | 长度前缀 UTF-8 JSON；UI 断开后立即停止遥测推送
+-----------------------------v---------------------------------+
|  Process A: vc-engine.exe (纯 Rust 无界面后台守护进程)          |
|  - 独占 WASAPI 音频流、DSP 管线、ONNX Runtime 与全局热键        |
|  - 默认 CPU 护航：独显 ~0% / 0 MB；可选 DirectML 显卡加速        |
|  - 托盘常驻内存 <= 300 MB                                       |
+---------------------------------------------------------------+
```

---

## 2. 核心 4 线程无锁实时管线

引擎内部严格划分为 4 条单向数据流线程，**线程间唯一通信媒介为预分配无锁单生产者单消费者环形缓冲区（`rtrb::RingBuffer<f32>`）与原子状态变量**，彻底禁止跨线程 `Mutex` / `RwLock` 竞争：

```text
[物理麦克风]
   │  WASAPI Shared + Event-Driven (IAudioClient3 最小周期, <= 10ms)
   ▼
┌────────────────────────────────────────────────────────────────┐
│ Thread 1: Capture Thread (MMCSS "Pro Audio")                   │
│ - 读取设备 float32 PCM，多声道下混单声道                         │
│ - 若设备非 48kHz：使用预分配 rubato 重采样至 48kHz               │
│ - 写入 RB_CAP_TO_DSP (容量: 4800 samples = 100ms @ 48kHz)      │
│ - 队列满：丢弃并原子递增 capture_overruns，绝不阻塞              │
└───────────────────────────────┬────────────────────────────────┘
                                │ rtrb (48kHz Mono f32)
                                ▼
┌────────────────────────────────────────────────────────────────┐
│ Thread 2: Pre-DSP & VAD Thread (MMCSS "Pro Audio")             │
│ - 固定拼装 480 samples (10ms @ 48kHz) 帧                        │
│ - 执行：输入增益 -> DeepFilterNet3 降噪 (local SNR -> VAD 概率)        │
│ - 状态机：Silence / Speech / Hangover (200ms)                   │
│   * Silence: 写入 4 帧 (40ms) 循环 Pre-Roll 历史缓冲；           │
│              向 AI 通道发送静音标记，AI 线程进入休眠阻塞等待      │
│   * Silence -> Speech 瞬间：立即将 40ms Pre-Roll 历史帧打包      │
│     作为首包送入 AI 队列（消除开口吞字，且不增加稳态延迟）         │
│   * Speech/Hangover: 48kHz -> 16kHz 预分配降采样，满 640点(40ms) │
│     写入 RB_DSP_TO_INFER (容量: 3200 samples = 200ms @ 16kHz)   │
│ - 若处于纯 DSP/Bypass 模式：跳过 Thread 3，直通 RB_INFER_TO_OUT │
└───────────────────────────────┬────────────────────────────────┘
                                │ rtrb (16kHz Mono f32, 640点/块)
                                ▼
┌────────────────────────────────────────────────────────────────┐
│ Thread 3: AI Inference Thread (钉死至 E-Core, 最多 2 核)        │
│ - 仅在收到活跃音频帧时唤醒，静音期 CPU 占用 0%                   │
│ - 默认纯 CPU Execution Provider（不初始化 CUDA/DirectML）        │
│ - 仅 GpuPreferred 挡用 DirectML，失败即回退 CPU                  │
│ - 执行 MeanVC 2 / LLVC 流式推理，复用内部隐状态 Tensor 缓冲区    │
│ - 切换音色仅替换内存中的 Speaker Embedding (目标 < 50ms)         │
│ - SOLA 重叠平滑拼接 (160 点窗口, 64 点最大相关性搜索) 消除接缝爆音 │
│ - 16kHz -> 48kHz 预分配升采样，写入 RB_INFER_TO_OUT             │
└───────────────────────────────┬────────────────────────────────┘
                                │ rtrb (48kHz Mono f32)
                                ▼
┌────────────────────────────────────────────────────────────────┐
│ Thread 4: Post-DSP & Render Thread (MMCSS "Pro Audio")         │
│ - 执行后置轻特效：对讲机带通+软削波 -> 输出增益 -> Soft Limiter  │
│ - 单声道扩展至目标虚拟声卡声道数，非 48kHz 时预分配重采样        │
│ - 写入 WASAPI Shared Render (目标虚拟麦克风端点)                 │
│ - 队列空：输出静音并原子递增 render_underruns，绝不阻塞          │
│ - 可选旁路：异步拷贝一份至耳返监听环形队列（独立 Render 线程）    │
└────────────────────────────────────────────────────────────────┘
```

### 2.1 为什么 40ms Pre-Roll 不增加稳态延迟？

- `Silence` 期间，AI 队列为空，Render 端持续输出静音。
- 当玩家开口说出第一个辅音，VAD 在帧 `t` 触发 `Speech`，立即把循环历史缓冲中保存的 `[t-3, t-2, t-1, t]` 共 40ms 打包送入空队列。
- 因为 AI 引擎实时率 `RTF <= 0.60`（处理 40ms 音频耗时 <= 24ms），首包会在下一批 40ms 真实语音到来之前完成推理并排空，随后进入正常稳态节拍。因此既完整保留开口首字，又不引入额外的常驻 40ms 延迟。

---

## 3. 端到端延迟预算分解表（双挡位硬性红线：均衡 <= 300 ms / 极速 <= 220 ms）

任何环节超支，架构师有权否决合入：

| 管线阶段 | 均衡默认挡（120 ms） | 竞技极速挡（40 ms） | 口径说明 |
| :--- | :---: | :---: | :--- |
| 1. WASAPI Capture 周期 (`IAudioClient3`) | 12.0 ms | 12.0 ms | 理论 10.0 ms + 抖动 2.0 ms |
| 2. Capture -> DSP 无锁缓冲 + DeepFilterNet3 30 ms 帧（3×480 samples @48kHz） | 31.5 ms | 31.5 ms | 算法 30.0 ms + 抖动 1.5 ms |
| 3. 48kHz->16kHz 降采样 + 凑齐 40 ms AI 分块（扣减已缓冲 10 ms） | 31.0 ms | 31.0 ms | 算法 30.0 ms + 抖动 1.0 ms |
| 4. MeanVC 2 流式推理（265K E-Core，RTF < 0.65） | 120.0 ms | 40.0 ms | 挡位分块（DiT 单步 5.6 / 4.0 ms，含隐状态维持） |
| 5. SOLA 平滑窗（10 ms 重叠）+ 16kHz->48kHz 升采样 | 11.5 ms | 11.5 ms | 算法 10.0 ms + 抖动 1.5 ms |
| 6. Post-DSP + WASAPI Render 周期与驱动缓冲 | 25.0 ms | 25.0 ms | 周期 10.0 ms + 驱动/调度 15.0 ms |
| 7. HIL 实机链路固定差值（脉冲实测，含驱动/调度抖动） | 8.4 ms | 8.4 ms | W1-INT 实测常数 |
| **小计（理论 + 实机固定开销）** | **239.4 ms** | **159.4 ms** | — |
| **实机抖动浮动（run-to-run）** | **+0 – +25.6 ms** | **+0 – +30.6 ms** | 驱动/调度毛刺 |
| **实机合计区间** | **约 240–265 ms** | **约 160–190 ms** | 目标值仍按区间下沿设计 |
| **驱动与抗抖动安全余量** | **35–60 ms** | **30–60 ms** | 驱动差异 / 系统抖动 / 强降噪升级 |
| **架构硬红线** | **<= 300 ms** | **<= 220 ms** | 任何挡位超支即否决合入 |

- **Wave 2 裸管线（无 AI，Bypass 模式）实测验收线**：
  - 降噪关闭纯直通：中位延迟 **<= 45.0 ms**。
  - 降噪开启（DeepFilterNet3，30 ms，1440 samples）：中位延迟 **<= 75.0 ms**，P95 **<= 85.0 ms**。
- **AI 完整管线双挡位红线**：
  - **均衡默认挡（MeanVC 2 120 ms + DeepFilterNet3 30 ms）**：理论与实机计算合计约 **240–265 ms**，预留 **35–60 ms** 驱动与抗抖动安全余量，硬红线 **<= 300 ms 绝不松动**，Median 目标 **<= 260 ms**。
  - **竞技极速挡（MeanVC 2 40 ms + DeepFilterNet3 30 ms）**：合计约 **160–190 ms**，硬红线 **<= 220 ms**，Median 目标 **<= 180 ms**。
- **时延账本说明**：DeepFilterNet3 的脉冲实测算法时延为 **30 ms**（`fft_size - hop_size + lookahead*hop = 480 + 2*480 = 1440 samples`）；RNNoise 0.2 fallback 仍为 **20 ms**。本节按默认 DFN3 计入，并保留 W1-INT HIL 实测的 **8.4 ms** 固定链路差值，不再用理论值掩盖实机开销。

---

## 4. 音频设备模式与故障恢复状态机

### 4.1 强制端点与模式规范

- **严禁默认使用 WASAPI Exclusive Mode**：多游戏、语音软件共存场景下，独占模式必然造成其他软件无声或打开失败。全链路锁定 **WASAPI Shared Mode + Event-Driven (`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`)**。
- **虚拟声卡无关原则**：引擎不硬编码寻找 VB-Cable。任何 `DEVICE_STATE_ACTIVE` 的 Render 端点均可作为输出目标（本机默认使用 Voicemeeter VAIO 端点验证；Wave 3 切换自研 SYSVAD）。
- **损坏设备自动过滤**：枚举阶段强制过滤非 `DEVICE_STATE_ACTIVE` 及无法读取 MixFormat 的异常实例（如本机探针发现的 ToDesk Error 实例）。

### 4.2 引擎运行状态机（Wave 2 完整生效）

```text
[Stopped] --(Start)--> [Starting] --(Streams OK)--> [Running]
   ▲                       │                            │
   │                  (Init Fail)             (Device Lost / Error)
   │                       ▼                            ▼
   └────────────────── [Faulted] <---(Retries>5)--- [Recovering]
                                                        │ (Re-open OK, 退避 200ms/500ms/1s)
                                                        └──> [Running]
```

---

## 5. 代码仓库拓扑与目录职责

```text
D:\AAA-BianShen\
├── AGENTS.md                 # 多 Agent 协作最高纪律
├── MASTER_TASK_BOARD.md      # 波次与泳道状态单一看板
├── Cargo.toml                # Workspace 根配置、统一依赖版本与严苛 Lint
├── crates/
│   ├── vc-protocol/          # 冻结的跨模块类型、Trait 与 Named Pipe IPC 协议（零业务逻辑）
│   ├── vc-audio-io/          # Windows WASAPI 枚举/共享事件流/Loopback/重采样
│   ├── vc-dsp/               # 480帧拼装、DeepFilterNet3（RNNoise fallback）、Pre-Roll VAD 休眠、SOLA、特效、Limiter
│   ├── vc-inference/         # ORT 流式引擎（默认纯 CPU，可选 DirectML）、265K E-Core 亲和性
│   └── vc-engine/            # 4 线程引擎总装、CLI 压测入口、Named Pipe 服务与热键守护
├── apps/desktop-ui/          # Wave 2: Tauri v2 浅色顶栏前端
├── models/scripts/           # 离线 Python ONNX 导出、INT8 量化与基准脚本（禁入运行时）
├── bench/                    # 自动化压测脚本（报告输出至被忽略的 bench/reports/）
├── driver/                   # Wave 3: 自研 SYSVAD 虚拟麦克风驱动
├── scripts/gate.ps1          # 机械门禁脚本（6 项静态与编译测试检查）
└── docs/                     # 架构师权威文档集（PRD / ARCHITECTURE / CONTRACTS / INVARIANTS / ADR / GATES / ENV_BASELINE）
```

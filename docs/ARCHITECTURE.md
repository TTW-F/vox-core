# ARCHITECTURE.md — 不可变架构定案

> 本文件是架构定案，不是讨论稿。任何偏离都必须由首席架构师书面变更；
> Agent 不得在实现中"就地优化"或引入第二套架构。

## 1. 音频主链路：4 线程无锁模型

```
Capture ──SPSC──> Pre-DSP / VAD ──SPSC──> AI Inference ──SPSC──> Playback
 (线程1)             (线程2)                (线程3)              (线程4)
```

- **线程 1 Capture**：独占采集端点，按固定块长把原始帧写入下游队列。
- **线程 2 Pre-DSP / VAD**：RNNoise 降噪 + Silero VAD v5 判定，维护 40ms Pre-Roll，静音满 200ms 后整链休眠。
- **线程 3 AI Inference**：MeanVC 2 量化流式推理；不可用时回落 LLVC。
- **线程 4 Playback**：从队列取帧写播放端点（虚拟声卡），负责淡入淡出与欠载保护。

### 铁律

1. 线程间**只允许无锁 SPSC 队列**（单生产者单消费者、预分配、原子 head/tail + Acquire/Release）。
2. **彻底禁止 `Mutex` / `RwLock` / 任何阻塞同步原语**出现在实时链路与其模块内。
3. 所有缓冲在启动期一次性预分配；运行期零分配、零释放、零锁、零打印。
4. 队列满/空必须走"丢帧或补静音"的确定性分支，不得阻塞、不得扩容。
5. 线程优先级在初始化时固定，运行期不得动态调整。

## 2. 双进程隔离

- **`vc-engine.exe`**：无界面后台守护进程，唯一持有音频设备、推理会话与 DSP 状态。
- **Tauri v2 前端**：纯控制面，不直接接触音频线程与推理内存。
- **通信**：Windows Named Pipe（`\\.\pipe\vox-core-control`），消息结构由 `crates/vc-protocol` 单一维护；UI 崩溃不得影响引擎。
- **窗口最小化退托盘**：直接**销毁 WebView 渲染进程**（不是隐藏窗口），只保留托盘图标与引擎进程。

## 3. 算法选型（定案）

| 层级 | 方案 | 定位 |
| --- | --- | --- |
| 主力变声 | **MeanVC 2**（ONNX 量化、流式） | 音质与相似度优先，CPU 单核实时 |
| 极速兜底 | **LLVC** | 低算力机器或 MeanVC 2 不可用时接管 |
| 特效链 | 纯 Rust DSP | 零开销、零分配的增益/限幅/滤波类效果 |
| 前端降噪 | **RNNoise** | 采集后第一道，降稳态噪声 |
| 端点检测 | **Silero VAD v5** | 驱动 40ms Pre-Roll 与 200ms 静音休眠 |

### 时序约束

- **40ms Pre-Roll**：VAD 判定"开始说话"时，必须把判定前 40ms 的音频一并送入推理，防止吞字。
- **200ms 静音休眠**：连续静音达到 200ms 后，推理与重采样线程进入休眠，唤醒不得产生爆音。
- 推理与播放之间不允许出现"等模型"的阻塞；欠载时播放端补静音并计数。

## 4. 目录职责（与 Workspace 对齐）

| 路径 | 职责 |
| --- | --- |
| `crates/vc-protocol` | 进程间消息、状态码、版本号；无 IO 实现 |
| `crates/vc-audio-io` | 采集/播放端点、设备枚举、环形缓冲游标 |
| `crates/vc-dsp` | 纯 Rust 特效链、重采样、增益斜坡 |
| `crates/vc-inference` | 模型会话、量化、流式窗口调度 |
| `crates/vc-engine` | 守护进程入口、线程编排、Named Pipe 服务端 |
| `apps/` | Tauri v2 控制端（M3 起） |
| `models/scripts/` | 模型转换/量化脚本（**非运行时**） |
| `bench/` | 压测与回归报告（`bench/reports/` 不入库） |

## 5. 明确不做

- 不做游戏进程注入、不做画面 Overlay Hook（违反 `docs/INVARIANTS.md` 第 1 条）。
- 不做 GPU 推理路径作为默认；独显占用必须恒为 0。
- 不做左侧边栏式 IDE 风格 UI；M3 只允许顶部导航栏浅色布局。

## 6. Wave 1 架构终审裁决（2026-12-08）

1. **WASAPI 模式定案**：默认 **Shared Mode + Event-Driven**（`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`）。优先 `IAudioClient3::GetSharedModeEnginePeriod` + `InitializeSharedAudioStream` 申请驱动允许的最小硬件周期；驱动不支持时自动回退 `IAudioClient::Initialize`，并向调用方回报实际协商周期（ms）。**严禁默认 Exclusive Mode**。
2. **虚拟声卡端点无关架构**：引擎只面向任意 Capture / Render 端点工作，不绑定具体虚拟声卡产品。本机默认可直接使用 Voicemeeter VAIO 端点；压测与回归链路统一采用 **WASAPI Loopback**，待 M4 自研 SYSVAD 驱动落地后再替换默认端点。

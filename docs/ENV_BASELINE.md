# ENV_BASELINE.md — 本机开发环境基线（P0-00）

| 项 | 值 |
| --- | --- |
| 采集时间 | 2026-12-08 20:05:32 +08:00（Asia/Shanghai） |
| 采集主机 | `DESKTOP-2LJFFRR`（用户 `TTW`） |
| 仓库根目录 | `D:\AAA-BianShen`（本会话项目工作区；任务单原路径 `D:\Projects\vox-core` 未采用） |
| 采集原则 | 全部为 PowerShell 只读命令实测，原始输出摘录；标注"厂商规格"的条目为对照 Intel 官方参数，非本机命令推导 |

## 1. 操作系统与内存

| 项 | 实测值 | 采集命令 |
| --- | --- | --- |
| 操作系统 | Microsoft Windows 11 专业版 | `Get-CimInstance Win32_OperatingSystem` |
| 版本 / Build | `10.0.26200` / Build `26200` | 同上 |
| 架构 | 64 位；`x64-based PC` | `Win32_OperatingSystem.OSArchitecture`、`Win32_ComputerSystem.SystemType` |
| 物理内存总量 | `50,873,622,528 bytes`（47.38 GiB） | `Win32_ComputerSystem.TotalPhysicalMemory` |

## 2. CPU

| 项 | 实测值 | 采集命令 |
| --- | --- | --- |
| 型号 | `Intel(R) Core(TM) Ultra 7 265K` | `Get-CimInstance Win32_Processor` |
| 物理核数 | 20 | `NumberOfCores` |
| 逻辑线程数 | 20（未启用超线程，1 核 1 线程） | `NumberOfLogicalProcessors` |
| 最高主频 | 3900 MHz | `MaxClockSpeed` |
| 架构类型 | **混合大小核**（厂商规格：8 P-core + 12 E-core；WMI 仅暴露核总数，不拆分 P/E） | Intel 官方规格对照 |

## 3. 显卡

`Get-CimInstance Win32_VideoController` 原始结论：

| 类型 | 名称 | 驱动版本 | 驱动日期 | 显存 |
| --- | --- | --- | --- | --- |
| 独显 | `NVIDIA GeForce RTX 5060 Ti` | `32.0.15.9186` | 2026-01-20 | `17,103,323,136 bytes`（15.93 GiB，注册表 `HardwareInformation.qwMemorySize`） |
| 核显 | `Intel(R) Graphics` | `32.0.101.6629` | 2025-02-18 | `2,147,479,552 bytes`（WMI `AdapterRAM`，共享内存口径） |
| 虚拟显示 | `GameViewer Virtual Display Adapter` | `15.6.5.199` | 2026-02-28 | — |
| 虚拟显示 | `ToDesk Virtual Display Adapter` | `16.44.2.509` | 2023-04-24 | — |

> 注：WMI `AdapterRAM` 为 32 位字段，对大于 4 GiB 的显存会截断；RTX 5060 Ti 的真实显存取自注册表 `qwMemorySize`。

## 4. 音频设备

### 4.1 驱动层设备（`Get-CimInstance Win32_SoundDevice`）

| 设备 | Status |
| --- | --- |
| Realtek High Definition Audio | OK |
| NVIDIA High Definition Audio | OK |
| NVIDIA Virtual Audio Device (Wave Extensible) (WDM) | OK |
| VB-Audio Voicemeeter VAIO | OK |
| SteelSeries Sonar Virtual Audio Device | OK |
| YY AI Virtual Audio Device | OK |
| 网易虚拟音频设备 | OK |
| ToDesk Virtual Audio | 1 个 OK + 3 个 Error 实例 |
| NUX Audio | OK |
| USB Audio Device（USB Audio CODEC） | OK |
| teVirtualMIDI - Virtual MIDI Driver x64 | OK |

### 4.2 当前激活端点（`MMDevices\Audio`，`DeviceState=ACTIVE`）

**输出（Render）22 个**：

- 扬声器（网易虚拟音频设备）、扬声器（ToDesk Virtual Audio）、扬声器（USB Audio CODEC）
- `CF25F300L`、`G52E Max`（NVIDIA High Definition Audio）
- `Output 1/2`、`Output 3/4`（NUX Audio）
- SteelSeries Sonar：`Aux`、`Chat`、`Gaming`、`Media`、`Microphone`、`Stream`
- Voicemeeter VAIO：`Voicemeeter Input`、`Voicemeeter AUX Input`、`Voicemeeter VAIO3 Input`、`Voicemeeter In 1`–`In 5`
- `YY AI Speaker`（YY AI Virtual Audio Device）

**输入（Capture）17 个**：

- 立体声混音（Realtek）、麦克风（ToDesk Virtual Audio）、麦克风（USB Audio CODEC）、麦克风阵列（网易虚拟音频设备）
- `Input 1/2`、`Input 3/4`（NUX Audio）
- SteelSeries Sonar：`Microphone`、`Stream`
- Voicemeeter VAIO：`Voicemeeter Out A1`–`A5`、`B1`–`B3`
- `YY AI Microphone`（YY AI Virtual Audio Device）

### 4.3 VB-Cable 专项检查结论

**未安装 VB-Cable。** 判定依据（三条独立证据）：

1. `Get-PnpDevice -Class MEDIA` 全部 `FriendlyName` 中不存在 `CABLE Input` / `CABLE Output` / `VB-Cable`。
2. 端点枚举（Render 22 / Capture 17）中不存在任何 Cable 系列端点。
3. `C:\Program Files\VB` 下仅有 `VBVoicemeeterVAIOs`（Voicemeeter VAIO 套件），无 `VB-Cable` 安装目录。

现有 VB-Audio 产品为 **Voicemeeter VAIO**，它提供 `Voicemeeter Input` / `Voicemeeter Out A1–A5` / `B1–B3` 等虚拟端点，可临时充当虚拟声卡回路，但**不等价于** VB-Cable 的极简单缆路由。

## 5. 本地工具链

| 工具 | 版本 / 路径 | 状态 |
| --- | --- | --- |
| git | `2.47.1.windows.1` | ✅ |
| rustc | `1.100.0 (0ef1bc386 2026-11-09)`，host `x86_64-pc-windows-msvc`，LLVM `23.1.5` | ✅ |
| cargo | `1.100.0 (3acc79c0c 2026-11-05)` | ✅ |
| rustup | `1.29.3 (edbc831ce 2026-11-02)` | ✅ |
| rustup toolchains | `stable-x86_64-pc-windows-msvc`（active/default）、`1.98.1-x86_64-pc-windows-msvc` | ✅ |
| rustup components | `cargo`、`clippy`、`rust-docs`、`rust-std`（msvc + wasm32）、`rustc`、`rustfmt` | ✅ |
| Visual Studio | Community 2026 `18.0.11222.15`，`D:\Program Files\Microsoft Visual Studio\18\Community` | ✅ |
| MSVC 工具集 | `14.44.35207`、`14.50.35717`（两套并存） | ✅ |
| cl.exe | `19.44.35221`（x64），`...\VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64\cl.exe` | ✅（未加入全局 PATH） |
| link.exe | 同上目录存在 | ✅ |
| Windows SDK | `D:\Windows Kits\10`（`Include` / `Lib` 完整） | ✅ |
| node | `v22.23.2` | ✅ |
| pnpm | `10.26.1` | ✅ |
| python | `3.13.16` | ✅（仅限脚本目录，不得进入 `crates/`、`apps/`） |

缺失项：**无 rustc / cargo / MSVC 缺失**；`cl.exe` 未进全局 PATH（rustc 通过 VS 安装信息自动定位链接器，实测构建通过）。

## 6. 构建可用性实测

| 命令 | 结果 |
| --- | --- |
| `cargo build --workspace` | `Finished dev profile in 0.69s`，退出码 `0` |
| `cargo test --workspace` | 8 个单元测试全部通过，0 failed |
| `.\target\debug\vc-engine.exe --version` | 输出 `vc-engine 0.1.0`，退出码 `0` |

结论：本机具备完整 Rust MSVC 构建能力，可进入 P0-00 门禁校验。

## 7. 风险与阻塞项

1. **VB-Cable 缺失**：M1 若按"VB-Cable 回路"设计将无法直接落地。可选路径：Voicemeeter VAIO 端点 / 自研 SYSVAD（M4 才交付）——**需架构师裁决，M1 开工前必须明确**。
2. **虚拟音频端点过载**：本机同时存在 Voicemeeter、SteelSeries Sonar、YY、网易、ToDesk 多套虚拟设备（Render 22 / Capture 17），端点选择、独占模式（Exclusive）与采样率协商必须在 M1 明确策略，否则易出现设备占用冲突。
3. **ToDesk Virtual Audio 存在 3 个 Error 实例**：设备枚举时需过滤非 OK 实例，避免误选失效端点。
4. **两个虚拟显示适配器**（GameViewer、ToDesk）：与音频链路无关，但会影响后续 UI/GPU 相关验证的基线判断。
5. **物理内存 47.38 GiB、20 线程**：压测基线以本机为准，交付报告不得引用其他机器数据。

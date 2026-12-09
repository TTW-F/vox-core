# TASK SHEET: [W2-ALPHA-INTEGRATE] 合入 MeanVC 2 变声内核并交付自适应桌面 Alpha 版

工作目录：`D:\AAA-BianShen`（`main`）。前置条件：`W2-P0-CPAL-CLEAN` 已合入且产品负责人确认原声直通清晰无电音。

## Step 1：合入 w1d/meanvc2-onnx 并打通完整变声链路

1. 将隔离分支 `w1d/meanvc2-onnx`（`c2d92ef`）干净合并至 `main`，清理 `D:\AAA-BianShen-wt\W1-D` worktree。
2. 在 `vc-engine` 打通完整实时管线：`音频输入源 → DFN3 降噪（可开关） → MeanVC 2 推理（默认 120 ms 均衡挡 / 可选 40 ms 极速挡，支持 CpuOnly 与 DirectML GpuPreferred） → 音频输出目标 / 耳返`。
3. 跑通真实端到端压测与音色试听：端到端延迟 ≤300 ms、CpuOnly 显存 0 MB、常驻内存 ≤300 MB，生成真实变声回放音频供试听。

## Step 2：套用成熟组件拼装消费级浅色前端（归档 apps/desktop-ui）

1. 窗口与自适应布局：`tauri.conf.json` 开启 `resizable` / `maximizable`，默认 980×640、最小 720×520；退托盘 1 秒内 `destroy()` WebView2 实例；删除 `max-w-* mx-auto` 窄框限制，采用 48px 顶部轻导航 + 流式铺满工作区（`repeat(auto-fill, minmax(195px, 1fr))`）+ 64px 底部常驻 Dock（唯一变声总闸、实时电平条、耳返开关）。
2. 消费级声学视觉与去术语化：暖浅灰 `#F4F4F5` + 纯白卡片 `#FFFFFF` + 石墨黑主按钮 `#18181B` + 声波橙激活态 `#F97316`；不出现 `DFN3 / RNNoise / ONNX`；设备页展示 `[音频输入源] ──▶ [算力与模式] ──▶ [音频输出目标 / 耳返]`，提供「游戏护航（纯 CPU）」/「显卡加速（DirectML）」与「均衡省电（120ms）」/「竞技极速（40ms）」切换，工程诊断指标收进折叠面板。
3. 交回 720×520、980×640、1440×900 三尺寸实机截图，`scripts/gate.ps1` 7/7、exit 0，推送 `main`。

## 明确不做

- 不恢复 v1.0 自研虚拟麦克风驱动；ASIO 不排入 v1.0。
- 不在本阶段改动已冻结的 `vc-protocol` 契约；路由语义以 `docs/CONTRACTS.md` §5 为准。

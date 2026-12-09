# TASK SHEET: [W2-P0-CPAL-CLEAN] 用 cpal 替换手写 WASAPI 底层，消除直通电音并解禁跳线路由

工作目录：`D:\AAA-BianShen`（`main`）。优先级：P0。基线：`c31c6e9`（原单写的 `5c26f06` 已被 W2 连续提交推进）。

核心原则：停止手写底层 COM WASAPI 音频流代码，改用成熟开源库 `cpal` 解决断流插零与设备兼容问题；本批次只做最小必要的文档状态更新（取消 v1.0 自研驱动），不重写整套治理文档。

## Step 1：用 cpal 重构 vc-audio-io

1. 引入稳定版 `cpal`（保留 `rubato` 与 `rtrb`），移除手写裸 COM vtable 设备枚举与事件句柄流控制代码。
2. 统一枚举与流打开：
   - 输入源 = `host.input_devices()`（`[采集]`）+ `host.output_devices()` 的 `Loopback` 视图（`[环回]`）；输出目标/耳返 = 全部 `host.output_devices()`（`[播放]`）。
   - 指定设备 ID 不存在或打开失败直接返回错误，禁止回退默认设备；引擎启动默认 `Stopped`，持久化上次路由，首次无记录等待显式确认。
   - 任意跨端点组合放行；仅硬拒绝 `input.flow == Loopback && input.id == output.id` 的同端点自环；输出等于系统默认播放设备时只记录可忽略提示。
3. 修复直通电音与缓冲欠载：
   - 渲染流启动前向 `RB_INFER_TO_OUT` 预填充 25–30 ms 初始静音水位。
   - 核查多声道下混 `(L + R) * 0.5` 防削波与多声道输出交织步长；非 48 kHz 由 `rubato` 平滑重采样。
   - `denoise_enabled == false` 且 Bypass 时跳过多余 VAD 门控与 40 ms Pre-Roll 重复注入。

## Step 2：取消 v1.0 自研驱动

`MASTER_TASK_BOARD.md` 将 W2.5 自研虚拟麦克风驱动标记 `CANCELLED_FOR_V1`；v1.0 统一采用现有虚拟声卡或商业授权方案，ASIO 移入 Backlog。

## Step 3：实物抓包验收与门禁

1. `target\release\vc-engine.exe bench-tap --seconds 5`（Denoise OFF + Bypass），检查 `bench/reports/tap/`：削波 0、人声活跃段连续零值断层 0、活跃 render_underruns 0。
2. 复跑 `vc-engine.exe bench-loopback`（Denoise OFF 与 Denoise ON/DFN3）：均稳定检出脉冲，延迟 ≤ 300 ms。
3. `powershell -ExecutionPolicy Bypass -File scripts/gate.ps1` 7/7、exit 0；提交并推送 `main`（不纳入 `apps/desktop-ui/`）：

```text
refactor(audio): W2-P0-CPAL-CLEAN replace raw WASAPI COM with cpal, fix passthrough distortion, and unblock routing
```

## 验收证据（2026-12-09）

- 端点：43 个（13 Capture + 15 Render + 15 Loopback），全部 48 kHz（Sonar Gaming 为 96 kHz/8ch）。
- `bench-tap`（release `bench-tap.exe`，独立 bin；`vc-engine.exe bench-tap` 会打印 usage）：tap1/tap2 240000 帧，peak 0.60283，clipped 0，active zero_runs 0；tap1→tap2 max_abs 0；tap2→tap3 lag 8294、corr 1.00000、residual −93.73 dB；capture/render/loopback xrun 全 0。`bench/reports/tap/tap4_loopback_clean.wav` 为 tap3 回放副本。
- 路由：自环 `Voicemeeter In 2 → 自身` 被 `ROUTE_SELF_LOOP` 硬拒；`Voicemeeter Out B1 → Voicemeeter AUX Input` 正常 Running；冷启动 `Stopped` 并加载已持久化路由。
- `bench-loopback`（release，30 ms 水垫）：Denoise OFF/ON 均 20/20 检出，活跃 `render_underruns=0`，P95 163/174 ms（≤300 ms 红线）；Denoise ON 的旧 80 ms 内部预算 PASS，OFF 的 50 ms 预算仍 FAIL，作为 cpal 10 ms 块 + 30 ms 水垫的已知 HIL 差异记录。

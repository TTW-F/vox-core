# GATES.md — 质量门禁、压测方法论与波次验收标准

- **文档状态**：FROZEN（首席架构师定稿，取代 P0-00 草案）

---

## 1. 静态与编译机械门禁（`scripts/gate.ps1`，每次提交必跑）

任意分支提交前必须执行 `powershell -ExecutionPolicy Bypass -File scripts/gate.ps1`，**7/7 全绿且退出码为 `0`**：

1. **治理与架构文档完整性**：`AGENTS.md`、`MASTER_TASK_BOARD.md`、`README.md`、`docs/ENV_BASELINE.md`、`docs/PRD.md`、`docs/ARCHITECTURE.md`、`docs/CONTRACTS.md`、`docs/INVARIANTS.md`、`docs/ADR.md`、`docs/GATES.md`、`docs/UI_DESIGN.md` 全部存在且非空。
2. **源码体积上限**：`crates/`、`apps/`、`bench/` 下所有 `.rs`、`.ts`、`.tsx` 文件严格 <= 450 行。
3. **运行时语言边界**：`crates/` 与 `apps/` 下零 `.py` 文件。
4. **实时热路径静态扫描**：所有带 `// @rt-hot-path` 标记的 `.rs` 文件（`#[cfg(test)]` 之前），严禁出现 `Mutex`、`RwLock`、`println!`、`eprintln!`、`dbg!`、`format!`、`Vec::new`、`vec![`、`Box::new`、`String::from`、`.to_string()`。
5. **Rust 严格规范**：`cargo fmt --all -- --check` + `cargo clippy --workspace --all-targets -- -D warnings`（叠加根 `Cargo.toml` 禁止生产代码 `unwrap`/`expect`/`panic`）。
6. **全量单元测试**：`cargo test --workspace` 100% 通过，回执须严格引用终端真实用例计数。

### 1.1 Wave 2 前端门禁（Check 7，永久保留）

Check 7 在 `apps/desktop-ui/package.json` 存在时自动激活；不存在时输出 `[SKIP]`，但检查项本身不得删除或弱化。三项规则与 `scripts/gate.ps1` 现行实现保持一致：

1. **依赖黑名单（轻量化红线）**：`antd`、`@mui/*`、`@chakra-ui/*`、`@mantine/*`、`bootstrap`、`daisyui`、`element-*`、`framer-motion`、`gsap`、`lottie-web`、`three`、`@react-spring/*` 一律禁止声明。
2. **源码违禁形态（交互与视觉硬约束）**：`src/**/*.ts`、`src/**/*.tsx` 中禁止出现 `<select`、`type="range"`、`window.confirm`、`window.alert`、`dark:`。阴影、模糊、渐变与过渡动画不再属于违禁形态。
3. **Radix 原语强制存在**：`@radix-ui/react-tabs`、`@radix-ui/react-switch`、`@radix-ui/react-slider`、`@radix-ui/react-select`、`@radix-ui/react-dialog` 必须全部声明。

> 渲染策略不再设门禁项：不再要求 `apps/desktop-ui/src-tauri/` 配置 `--disable-gpu`，WebView2 硬件加速与 CSS 阴影 / 模糊 / 细腻过渡均允许；后台零显存由 `INVARIANTS.md §5`「退托盘 1 秒内销毁 WebView2」约束。

> 修订说明（2026-12-09）：W2-00-UNBLOCK-GPU 废除原第 4 项「禁用前端 GPU 加速」，并移除 `backdrop-blur` / `backdrop-filter` 两条 CSS 误杀规则；第 1–3 项中的依赖黑名单、Radix 原语、`dark:` 与交互形态校验原样保留，退出码语义不变。此为正式契约变更，非绕过门禁；除此之外 Check 7 检查项不得删除或弱化。

---

## 2. 分 Crate 强制单元测试矩阵（Wave 1）

| Crate | 必须覆盖的核心测试点 |
| :--- | :--- |
| `vc-protocol` | 全局常量数学一致性（48000/100=480, 16000*40/1000=640）、各 Config `Default` 铁律断言（默认 `CpuOnly`、默认 `denoise=true`） |
| `vc-audio-io` | 多声道→单声道下混与单声道→多声道扩展精度、端点子串模糊匹配与大小写处理、损坏端点过滤、无锁队列满/空计数器递增不阻塞、非 48kHz 重采样器预分配 |
| `vc-dsp` | RNNoise 0.2 fallback `[-1.0, 1.0]` ↔ `[-32768.0, 32767.0]` 往返幅度无失真、480 点任意切块拼装边界、40ms Pre-Roll 开口首帧完整吐出、200ms 静音进入休眠、SOLA 接缝一阶差分无爆音尖峰、Soft Limiter 严格钳位 `[-0.98, 0.98]`、对讲机滤波器数值稳定无 NaN/Inf、`DenoiseBackend::Off` 位精确直通、`DeepFilterNet3` 初始化失败安全回退 RNNoise 且不 panic、DFN3 60,000 帧连续压测 0 失败且 P99 <= 2.0 ms、RNNoise 0.2 fallback 60,000 帧 0 失败且 P99 <= 1.5 ms |
| `vc-inference` | 265K 混合大小核 `EfficiencyClass` 探测与亲和掩码生效校验、`BypassConverter` 零误差直通、`OnnxStreamingConverter` 加载合成流式 ONNX 连续推理 200 块无内存泄漏 + 10 次热切 Embedding 耗时 < 50ms |

---

## 3. 实机硬件在环（HIL）压测方法论

### 3.1 DSP 吞吐压测（`vc-engine bench-dsp --seconds 10`，Release 构建）

- 合成 10 秒 48kHz 测试信号（正弦人声模拟 + 突发宽带键盘噪声），全开 DeepFilterNet3（默认）+ VAD + Walkie-Talkie + Limiter，运行 1,000 帧。
- **验收线**：单帧（10ms）处理耗时均值 < 0.8 ms，**P99 <= 1.5 ms（RTF <= 0.15）**；其中 DeepFilterNet3 单项 **RTF <= 0.08、P99 <= 2.0 ms**，RNNoise 0.2 fallback 单项 **RTF <= 0.04**，10 秒压测内断言全链 RTF <= 0.15，硬拦截误退回标量构建。

### 3.1.1 降噪质量与稳定性验收（DFN3 默认 / RNNoise 0.2 fallback）

- 真实混合素材（`research/noise-suppression/outputs/mix_mono.wav`，以及可补充的女声/耳机麦样本）复跑：
  - DFN3 默认：DNSMOS **OVRL >= 2.55 / SIG >= 2.90 / BAK >= 3.9**，键盘带 1–4 kHz 衰减 **<= -25 dB**；
  - RNNoise 0.2 fallback：DNSMOS **OVRL >= 2.4 / SIG >= 2.6 / BAK >= 3.8**，键盘带 1–4 kHz 衰减 **<= -25 dB**；
  - 活跃人声段输出电平相对输入偏差 **在 ±2 dB 内**。
- `vc-dsp` Release 连续逐帧 **60,000 帧（等效 10 分钟 @48 kHz）**：**0 失败、内存无增长**；DFN3 **P99 <= 2.0 ms、RTF <= 0.08**，RNNoise fallback **P99 <= 1.5 ms、RTF <= 0.04**。

### 3.2 WASAPI 环回端到端延迟压测（`vc-engine bench-loopback`，Release 构建）

- **测量原理**：打开同一激活 Render 端点（如 `Voicemeeter Input`）的 Shared Event Render 流与 `AUDCLNT_STREAMFLAGS_LOOPBACK` 捕获流。
- **测试信号**：每隔 250ms 通过真实无锁管线（`rtrb -> vc-dsp -> [可选 AI] -> rtrb -> Render`）注入 1 个 5ms 1kHz 突发正弦脉冲（幅度 0.4），共 20 次。
- **时间判定**：记录脉冲写入 DSP 入口的高精度单调时间戳 `t_in`（`Instant::now()`），在 Loopback 捕获流中以包络上升沿阈值（幅度 > 0.08 且带 120ms 防重触发死区）检测脉冲到达时间戳 `t_out`，单次延迟 `L_i = t_out - t_in`。
- **验收线**：
  - 裸管线降噪关闭（纯 Bypass）：**Median <= 45 ms，P95 <= 52 ms，underruns == 0，overruns == 0**。
  - 裸管线降噪开启（DeepFilterNet3，30 ms）：**Median <= 75 ms，P95 <= 85 ms，render_underruns 维持 23040 且不恶化**。
  - AI 完整管线（均衡 120 ms 默认挡）：**Median <= 260 ms，P95 <= 300 ms，默认 CPU 护航挡 RTX 5060 Ti 占用 == 0%**。
  - AI 完整管线（极速 40 ms 挡）：**Median <= 180 ms，P95 <= 220 ms，默认 CPU 护航挡 RTX 5060 Ti 占用 == 0%**。
  - 可选显卡加速挡（`GpuPreferred`，DirectML）：如实记录 GPU / 显存占用与游戏帧时间；不设 0 值红线，但不得引入可感知掉帧或额外爆音，且初始化失败必须回退 CPU 并保持上述 CPU 挡红线。
  - 本批次不改音频 I/O；现有 `bench-loopback` 的 `render_underruns = 23040` 在报告中标记为 `KNOWN_LIMITATION`，只要求 DeepFilterNet3 开/关延迟符合预期（约 +20–30 ms）且欠载数不恶化。专项根因排查另立 P1 `W2-IO-UNDERRUN`，不得用降噪指标掩盖。

---

## 4. 波次封箱签字标准

- **Wave 1 封箱标准 (`W1-INT`)**：
  1. `W1-A / W1-B / W1-C` 全部合入 `main`，临时 worktree 全部清理干净。
  2. `scripts/gate.ps1` 7/7 全绿；更新 `gate.ps1` Check 1 覆盖全部 11 份治理与架构文档。
  3. Release 实测通过：`bench-dsp` P99 <= 1.5ms、`bench-loopback` 裸管线按 §3.2 现行红线（无降噪 <= 45ms、开降噪 <= 75ms）、`vc-inference` E-Core 亲和生效且 ORT 合成流式 200 块零报错、MeanVC 2 上游压测数据落盘并审计。
- **Wave 2 封箱标准 (`W2-INT`)**：
  1. 完整 Tauri v2 浅色顶栏应用可运行，点击关闭退托盘后任务管理器确认 WebView2 进程消失且 `vc-engine.exe` 内存 <= 300MB。
  2. 在真实游戏（高 GPU 负载）+ 语音软件中连续开黑 30 分钟：0 掉帧、0 崩溃、默认 CPU 护航挡 RTX 5060 Ti 占用 ~0%、切音色 < 100ms；若启用显卡加速挡，需附实测占用与帧时间记录，且不得出现可感知掉帧。
- **Wave 3 封箱标准 (`W3-INT`)**：
  1. 自有品牌 SYSVAD 虚拟麦克风安装/卸载干净，完成代码签名与反作弊兼容性回归。

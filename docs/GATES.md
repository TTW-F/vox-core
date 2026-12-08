# GATES.md — 门禁规范

> 门禁分两层：**静态/编译门禁**（每批次强制，`scripts/gate.ps1` 机械执行）与
> **动态性能回归门禁**（M1 起随批次启用）。任何一层不通过，批次不得提交验收。

## 1. 静态 / 编译门禁：`scripts/gate.ps1`

调用方式（PowerShell 5.1 与 PowerShell 7+ 均适用）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\gate.ps1
```

退出码语义：**全绿 `0`；任一检查失败 `1`**。失败项以红色 `[FAIL]` 输出并给出文件、行号或命令原文。

| # | 检查项 | 规则 | 失败输出 |
| --- | --- | --- | --- |
| 1 | 治理文件存在性（10 份权威文档） | `AGENTS.md`、`MASTER_TASK_BOARD.md`、`README.md`、`docs/ENV_BASELINE.md`、`docs/ARCHITECTURE.md`、`docs/INVARIANTS.md`、`docs/GATES.md`、`docs/UI_DESIGN.md`、`docs/CONTRACTS.md`、`docs/ADR.md` 必须存在且字节数 `> 50` | 缺失文件路径 / 实际字节数 |
| 2 | 单文件 450 行上限 | 遍历 `crates/`、`apps/`、`bench/` 下所有 `.rs`、`.ts`、`.tsx`；排除 `target/`、`node_modules/`；任一行数 `> 450` 即失败 | 文件名 + 实际行数 |
| 3 | 运行时边界 | `crates/`、`apps/` 下出现任何 `.py` 即失败（Python 只允许在 `models/scripts/`） | 违规 `.py` 路径 |
| 4 | 实时热路径静态扫描 | 所有含 `// @rt-hot-path` 的 `.rs` 文件，仅扫描 `#[cfg(test)]` 之前的区域；命中下列模式即失败 | 文件:行号 + 命中模式 + 原文 |
| 5 | 格式与严苛静态检查 | `cargo fmt --all -- --check`；`cargo clippy --workspace --all-targets -- -D warnings` | 命令原始输出 + 退出码 |
| 6 | Workspace 全量测试 | `cargo test --workspace` | 测试原始输出 + 失败用例 |
| 7 | Wave 2 前端原语与无 GPU 扫描 | 见 1.1 节；`apps/desktop-ui/package.json` 不存在时 `[SKIP]`，存在即硬拦截 | 依赖名 / 文件:行号 / 缺失项 |

### 检查 4 的违禁模式（12 条，逐条精确匹配）

- 锁与同步：`std::sync::Mutex`、`Mutex::new`、`RwLock`
- 打印与格式化：`println!`、`eprintln!`、`dbg!`、`format!`
- 堆分配：`Vec::new`、`vec![`、`Box::new`、`String::from`、`.to_string()`

补充约束（不弱化上述规则，仅防止标记被整体移除）：若仓库中**不存在任何** `// @rt-hot-path` 标记文件，检查 4 同样判失败。

### 检查 5 的配置前提

- `Cargo.toml` 的 `[workspace.lints.clippy]` 强制 `unwrap_used`、`expect_used`、`panic`、`todo`、`unimplemented`、`dbg_macro` 为 `deny`。
- `clippy.toml` 仅对测试代码豁免 `unwrap`/`expect`（`allow-unwrap-in-tests`、`allow-expect-in-tests`）。
- 任何 `#![allow(...)]`、放宽 lints、修改本脚本阈值的提交视为作弊，整单作废。

### 1.1 检查 7：Wave 2 前端 Radix 原语与无 GPU 视觉门禁

**自动激活条件**：`apps/desktop-ui/package.json` 存在即启用；不存在时输出 `[SKIP] Wave 2 UI not initialized yet`，不参与失败判定。

| 子项 | 规则 |
| --- | --- |
| 依赖黑名单 | `package.json` 的 `dependencies` / `devDependencies` / `peerDependencies` 中出现 `antd`、`@mui/`、`@chakra-ui/`、`@mantine/`、`bootstrap`、`daisyui`、`element-`、`framer-motion`、`gsap`、`lottie-web`、`three`、`@react-spring/` 任一即失败 |
| 源码违禁 | 扫描 `apps/desktop-ui/src/**/*.ts,*.tsx`：出现 `<select`、`type="range"`、`window.confirm`、`window.alert`、`backdrop-blur`、`backdrop-filter`、`dark:` 任一即失败并报文件:行号 |
| Radix 原语存在性 | `package.json` 必须声明 `@radix-ui/react-tabs`、`@radix-ui/react-switch`、`@radix-ui/react-slider`、`@radix-ui/react-select`、`@radix-ui/react-dialog` |
| 无 GPU 配置 | `apps/desktop-ui/src-tauri/` 下必须显式出现 `--disable-gpu` 配置（缺失即失败） |

设计依据见 `docs/UI_DESIGN.md`，决策记录见 `docs/ADR.md` ADR-007。

## 2. 动态性能回归门禁（M1–M4）

每批次必须在 `bench/` 留可复现脚本，报告写入 `bench/reports/`（不入库），并附原始日志与采样命令。

| 阶段 | 指标 | 阈值 | 采样方法 |
| --- | --- | --- | --- |
| M1 | 端到端延迟 | p95 `<= 140ms` | 采集时间戳 → 播放写出，30 分钟混合语料 |
| M1 | 音频欠载（xrun） | `0` 次 / 30 分钟 | 采集/播放回调欠载计数器 |
| M1 | 静音休眠 CPU | `< 0.5%`（整机） | 静音 ≥ 200ms 后 5 分钟均值 |
| M1 | Pre-Roll 防吞字 | 句首 40ms 保留率 `100%` | 爆破音/气声语料对拍 |
| M2 | 单核 RTF | `< 0.65` | 单帧推理耗时 / 帧时长，取 p95 |
| M2 | 说话时 CPU | `<= 8%`（整机） | 任务管理器/性能计数器进程 CPU |
| M2 | 独显占用 | `0%`，显存 `0 MB` | `nvidia-smi` 30 分钟采样，本进程零分配 |
| M2 | 切音色 | `< 100ms`，无爆音 | 点击 → 新音色首帧；波形斜率检查 |
| M2 | 兜底切换 | LLVC 接管中断 `<= 1` 帧 | 强制卸载主模型后播放连续性 |
| M3 | 托盘驻留内存 | `<= 300MB` | 引擎 + 托盘进程 Working Set 之和 |
| M3 | 退托盘销毁视图 | WebView 渲染进程消失 | 进程列表截图 + 句柄检查 |
| M3 | UI 视觉 | 纯浅色、顶部导航、无侧边栏 | 截图人工审查 |
| M3 | WebView2 GPU 加速 | 关闭 | 启动参数/注册表证据 |
| M4 | 驱动安装/卸载/回滚 | 100% 成功 | 100 次安装循环脚本 |
| M4 | 兼容性 | 主流反作弊零误判 | 兼容性矩阵回归 |

## 3. 门禁自测要求

每批次提交前必须做一次"反证"：故意写入一条违规（如实时热路径内的 `println!`），确认 `gate.ps1` 准确拦截并给出 `文件:行号`；随后还原违规行，再次全绿。反证记录随交付回执一并提交。

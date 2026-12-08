# AGENTS.md — 项目行为宪法

> 本文件是本仓库的最高行为约束。任何 Agent、任何波次、任何"临时方便"都不得越过它。
> 冲突时的优先级：`docs/INVARIANTS.md` > `AGENTS.md` > 任务单 > 个人习惯。

## 1. 项目身份

`vox-core` 是纯 Agent 协作开发的 **Windows 游戏开黑实时变声器**，交付形态固定为双进程：

- `vc-engine`：无界面后台守护进程，独占音频采集、DSP、推理与播放。
- `apps/`：Tauri v2 前端，只做控制面（音色选择、开关、状态），不做音频业务。

## 2. 每次开工前必读

按顺序读完再动手，缺一不可：

1. `AGENTS.md`（本文件）
2. `MASTER_TASK_BOARD.md`（当前波次与批次状态）
3. `docs/PRD.md`（产品需求与体验边界）
4. `docs/INVARIANTS.md`（不可违背的工程铁律）
5. `docs/CONTRACTS.md`（跨模块接口、缓冲容量与 IPC 契约）
6. `docs/UI_DESIGN.md`（前端设计系统与 Radix 原语约束）
7. 本批次的 TASK SHEET，特别是其中的 `WRITE_ALLOWLIST`

涉及具体模块时，再读 `docs/ARCHITECTURE.md`、`docs/GATES.md` 与 `docs/ADR.md`。

## 3. 波次制（Wave 三拍）

项目不再逐项串行派单，全部按波次推进：

1. **第 1 拍 `W*-00` 契约冻结（1 个 Agent，在 `main` 上快跑）**
   - 一次性锁定本波次全部跨模块 Trait、数据结构（`crates/vc-protocol`）、根 `Cargo.toml` / `Cargo.lock` 依赖。
   - 一次性在兄弟目录 `D:\AAA-BianShen-wt\` 下创建本波次全部并行分支与独立 git worktree。
2. **第 2 拍 多 Agent 真并行施工（`W*-A / B / C / ...`，3–4 路同时启动）**
   - 每个 Agent 独占一个 git worktree 与一段互斥目录写权限。
   - 并行 Agent 严禁触碰根 `Cargo.toml`、`Cargo.lock`、`crates/vc-protocol/`、`docs/` 与 `MASTER_TASK_BOARD.md`。
3. **第 3 拍 `W*-INT` 合流与封箱（1 个集成 Agent）**
   - 把本波次所有分支合入 `main`，在 `vc-engine` 完成总装连线。
   - 跑全量机械门禁 + 真机硬件压测，清理临时 worktree，更新看板并推送远端。

## 4. 并行 Worker 写权限硬规则（违者整单作废）

- **只允许写**任务单 `WRITE_ALLOWLIST` 列出的路径；提交前必须用 `git diff --name-only main` 自证改动范围。
- **严禁修改**：根 `Cargo.toml`、`Cargo.lock`、`crates/vc-protocol/**`、`docs/**`、`MASTER_TASK_BOARD.md`、`scripts/gate.ps1`。
- **严禁新增**任何依赖、crate、前端包；契约缺什么，停下来报告，不得自行扩契约。
- 严禁把 `main` 合入自己的分支，严禁切换/污染其他 worktree，只在自身分支上提交。
- 任何跨模块需求都必须在 `W*-00` 阶段提给架构师，进入并行期后一律视为阻塞。

## 5. 反作弊条款（触发即整单作废）

- 严禁添加全局 `#![allow(...)]` 或对 `[workspace.lints]` 做任何放宽。
- 严禁删除、跳过、注释掉测试；严禁修改 `scripts/gate.ps1` 的校验项、阈值或退出码语义。
- 严禁编造性能压测数据、环境信息或命令输出；所有证据必须是本机原始输出。
- 严禁用"本地临时脚本""手动执行一遍"替代门禁结果。

## 6. 实时线程纪律

任何标注 `// @rt-hot-path` 的文件，其非测试区域（`#[cfg(test)]` 之前）严禁：

- **堆分配**：`Vec`、`Box`、`String` 构造，`vec![]`、`format!` 等。
- **锁**：`Mutex`、`RwLock`、任何会阻塞的同步原语。
- **I/O 与打印**：`println!`、`eprintln!`、`dbg!`。

实时路径只允许：栈上固定尺寸数据、预分配缓冲、原子操作与无锁 SPSC 队列。

## 7. 升级机制（遇到即停，不得绕过）

出现以下任一情况，立即停止施工并向架构师提交结构化阻塞报告：

- 本机环境缺失（工具链、驱动、音频设备、SDK）。
- API 冲突、版本不兼容、依赖不可得。
- 架构疑问：任务单与 `docs/ARCHITECTURE.md` 不一致，或需要新增跨线程/跨进程通道。
- 并行期发现需要修改冻结契约、根依赖或写入他人目录。
- 性能触红线：任何 `docs/INVARIANTS.md` 指标不达标。

阻塞报告必须包含：**现象 → 复现命令/证据 → 候选方案（≥2）→ 影响面与风险 → 需要架构师裁决的问题**。

## 8. 交付纪律

每个批次收尾必须同时满足：

- `scripts/gate.ps1` 退出码 `0`，并附完整原始输出。
- 提供门禁有效性反证（故意违规 → 被拦截 → 还原 → 再次全绿）。
- 单条语义化 commit，提交信息与任务单逐字一致。
- 交付回执附 `git log -1 --stat` 与 `git diff --name-only main`。

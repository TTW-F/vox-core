# ADR.md — 架构决策记录

> 本文件只记录**已定稿、不可回退**的架构决策（ADR）。编号连续，只追加、不删改；
> 架构主体见 `docs/ARCHITECTURE.md`，门禁口径见 `docs/GATES.md`。

## ADR-007：桌面前端强制采用 Radix UI Primitives + Tailwind 浅色克制体系，禁用重型组件库与 CSS 模糊特效

- **背景**：桌面控制端为保护游戏独显强制关闭 WebView2 GPU 硬件加速（纯 CPU 软件渲染）；若允许 Agent 自由选型，极易出现手写残缺控件、或引入 AntD/MUI/Framer Motion 及 `backdrop-blur` 导致后台与开窗 CPU 飙升、风格跑偏。
- **决策**：前端交互层强制统一使用独立按需安装的 `@radix-ui/react-*` 无样式原语配合 Tailwind 浅色 Token 封装（规范固化于 `docs/UI_DESIGN.md`）；禁止重型 UI/动画库、禁止暗黑模式与冷灰底色、禁止 `backdrop-blur`、禁止 React 顶层承接 30Hz 遥测重渲染。
- **后果**：前端产物体积极小、键盘无障碍与弹窗/焦点管理零缺陷、纯 CPU 渲染流畅无卡顿，且可通过静态门禁 100% 机械约束 Agent 产出。
- **门禁落点**：`scripts/gate.ps1` Check 7（Wave 2 前端 Radix 原语与无 GPU 视觉静态扫描）。

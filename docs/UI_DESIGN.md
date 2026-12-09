# UI_DESIGN.md — vox-core 前端设计系统与 Radix UI 原语约束规范

- **文档状态**：FROZEN（2026-12-09 修订：解除 WebView2 软件渲染禁令，保留视觉系统与交互约束）
- **适用范围**：`apps/desktop-ui/`（Tauri v2 + React + TypeScript + Tailwind CSS）
- **核心前提**：WebView2 不再强制 `--disable-gpu`，允许硬件加速以获得消费级渲染质感；后台零显存由「退托盘 1 秒内销毁 WebView2」保证。视觉系统继续按 §2 / §3 锁定纯浅色实体声学桌面；所有组件选型与交互原语必须满足**极致轻量、高克制美学与零游戏抢占**。

---

## 1. 交互原语铁律：强制使用 Radix UI Primitives

### 1.1 依赖白名单与黑名单

- **唯一授权交互原语库**：按需安装的独立 `@radix-ui/react-*` 原语包（无预设样式、完整 WAI-ARIA 键盘无障碍、零多余运行时开销）。
- **图标库**：仅允许 `lucide-react`（按需 Tree-shaking 引入，统一线宽 `1.75px`）。
- **严格禁止引入（门禁直接拦截）**：
  - 禁止重型样式组件库：`antd`、`@mui/*`、`@chakra-ui/*`、`@mantine/*`、`bootstrap`、`daisyui`、`element-*`。
  - 禁止重型动画与图形库：`framer-motion`、`gsap`、`lottie-web`、`three`、`@react-spring/*`。
  - 禁止引入全量合包 `radix-ui` 若导致未用组件打入产物体积膨胀（优先按需独立原语包）。

### 1.2 交互控件 -> Radix 原语强制映射表

所有交互组件必须严格对应以下 Radix 原语，**严禁用原生 `<select>`、原生 `<input type="range">` 或手写 `<div>` 弹窗替代**：

| UI 场景 | 强制使用的 Radix 原语 | 强制约束与禁止行为 |
| :--- | :--- | :--- |
| **顶部主导航**（音色库 / 调音台 / 设备与性能） | `@radix-ui/react-tabs` | 严禁使用左侧边栏路由替代；切换状态由 `data-[state=active]` 驱动 |
| **布尔开关**（变声总闸、RNNoise 降噪、对讲机、耳返、VAD 休眠） | `@radix-ui/react-switch` | 严禁使用原生 Checkbox 伪装开关；必须明确区分开启/关闭对比度 |
| **连续参数调节**（输入/输出增益、音高微调、VAD 灵敏度） | `@radix-ui/react-slider` | 严禁使用原生 `<input type="range">`；拖动时附带精确数值读数，支持键盘方向键微调 |
| **下拉选择**（麦克风、虚拟麦克风、耳返设备、AI 引擎模式） | `@radix-ui/react-select` | 严禁使用原生 `<select>`；下拉列表必须走 `Select.Portal` 渲染，禁用设备项标记 `disabled` |
| **表单/配置弹窗**（导入参考音频提取音色、录入全局热键） | `@radix-ui/react-dialog` | 必须使用 `Dialog.Portal` + `Dialog.Overlay`；支持 ESC 关闭与焦点锁定 |
| **破坏性确认弹窗**（删除自定义音色、重置全部默认设置） | `@radix-ui/react-alert-dialog` | 严禁使用浏览器 `window.confirm()` / `window.alert()` |
| **参数说明/快捷键悬停提示** | `@radix-ui/react-tooltip` | 顶层统一挂载单一 `Tooltip.Provider`（`delayDuration={250}`），严禁嵌套多个 Provider |
| **音色卡片"更多"操作菜单**（重命名、绑定热键、删除） | `@radix-ui/react-dropdown-menu` | 走 `DropdownMenu.Portal`，禁止绝对定位手搓悬浮菜单 |
| **轻量操作反馈**（音色提取成功、热键冲突、设备重连提示） | `@radix-ui/react-toast` | 限制同屏最多显示 2 条，自动消失时长 3000ms |

### 1.3 Radix 封装与状态驱动规范

1. **统一薄封装层**：所有 Radix 原语必须统一封装在 `apps/desktop-ui/src/components/ui/` 下（每个文件严格 <= 180 行），业务页面禁止直接零散拼装冗长的 Radix 原始样式类。
2. **原生 `data-*` 状态驱动**：样式变化一律通过 Radix 暴露的 `data-[state=checked]`、`data-[state=open]`、`data-[state=active]`、`data-[disabled]` 与 `data-[highlighted]` 控制，严禁维护平行冗余的 JS 样式状态变量。
3. **强制 Portal 与层级表（Z-Index 锁死）**：
   - `z-10`：顶栏导航固定层
   - `z-30`：`DropdownMenu.Content` / `Select.Content`
   - `z-40`：`Dialog.Overlay` / `AlertDialog.Overlay`
   - `z-50`：`Dialog.Content` / `AlertDialog.Content`
   - `z-60`：`Tooltip.Content` / `Toast.Viewport`
4. **键盘焦点环不可删除**：所有交互原语必须保留 `focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#2563EB]/40 focus-visible:ring-offset-1`，严禁只写 `outline-none` 吞掉键盘焦点。

---

## 2. 视觉设计系统（纯浅色、克制、紧凑桌面工具风）

### 2.1 色彩 Token（锁死，严禁私自新增花哨颜色）

- **明确禁止**：禁止暗黑模式（严禁代码中出现 `dark:` Tailwind 变体）、禁止沉闷冷灰大底色、禁止渐变背景、禁止多色霓虹标签堆砌。
- **核心画布与文字 Token**：
  - 主画布背景：`#FFFFFF`
  - 顶栏与次级面板底色：`#FAFAF9`（极浅干净暖白，非发暗冷灰）
  - 悬停/微抬起面：`#F4F4F5`
  - 细分隔线与卡片描边：`#E4E4E7`（悬停描边 `#D4D4D8`）
  - 主文本：`#18181B`
  - 次级说明文本：`#52525B`
  - 弱提示/占位文本：`#A1A1AA`
- **功能语义色（全场唯一主强调色 + 3 个状态色）**：
  - 主强调色（选中音色、Switch 开启、Slider 激活轨）：`#2563EB`（悬停 `#1D4ED8`，浅底 `#EFF6FF`）
  - 运行正常 / 语音活跃：`#16A34A`（浅底 `#F0FDF4`）
  - VAD 休眠 / 降级警告：`#D97706`（浅底 `#FFFBEB`）
  - 设备故障 / 破坏性操作：`#DC2626`（浅底 `#FEF2F2`）

### 2.2 控件尺寸与比例克制红线（禁止巨型拉伸组件）

- **桌面主窗口规格**：默认 `920 × 600 px`，最小 `840 × 540 px`，支持标准桌面缩放，但内容区最大宽度锁定 `1040 px` 居中，防止宽屏下控件无限拉长。
- **硬性控件尺寸上限**：
  - 顶部导航栏高度：固定 `52 px`
  - 标准按钮高度：`32 px`（次要/工具栏）或 `36 px`（主要操作）；**严禁出现 `w-full` 横跨整个页面的巨型拉伸按钮**（弹窗内主操作按钮最大宽 `<= 160 px`）
  - `Select.Trigger` 宽度：固定区间 `200 px – 280 px`
  - `Switch.Root`：`36 × 20 px`，滑块 `16 × 16 px`
  - `Slider.Track`：高度 `4 px`，`Slider.Thumb` 直径 `14 px`
  - 音色卡片：固定紧凑卡片网格（`grid-template-columns: repeat(auto-fill, minmax(196px, 224px))`），单卡高度不超过 `108 px`
  - 圆角克制：卡片与弹窗 `8 px`，按钮与输入框 `6 px`，标签徽章 `4 px`（禁止全员大圆角泡泡风）

---

## 3. 顶栏布局与三页信息架构

```text
+-------------------------------------------------------------------------+
| [vox-core]   [ 音色库 ]  [ 调音台 ]  [ 设备与性能 ]   ● 28ms | [变声开关] |
+-------------------------------------------------------------------------+
|                                                                         |
|  主内容区（最大宽 1040px，内边距 20px，紧凑单屏优先，减少无意义滚动）       |
|                                                                         |
+-------------------------------------------------------------------------+
```

1. **顶栏常驻区（严禁侧边栏）**：
   - 左侧：极简文字标识 `vox-core` + 引擎连接状态点（绿/黄/红）。
   - 中间：`@radix-ui/react-tabs` 三个固定页签：**音色库**、**调音台**、**设备与性能**。
   - 右侧：精简实时状态胶囊（延迟 `ms` / `AI 休眠中`）+ 全局变声总开关（`@radix-ui/react-switch`）。
2. **页签 1：音色库（Voices）**
   - 顶部工具条：搜索筛选 + "+ 导入参考音频"按钮（打开 `Dialog`）。
   - 音色网格：每张卡仅展示音色名、引擎标签（`MeanVC 2` / `LLVC` / `纯 DSP`）、绑定热键徽章、`DropdownMenu` 更多操作；点击卡片直接切换（调用 `SelectVoice`）。
3. **页签 2：调音台（Mixer）**
   - 左列（音频链开关与特效）：RNNoise 键盘降噪、VAD 休眠门控、对讲机纯 DSP、本地耳返监听（全部 `Switch`）+ 对应 `Slider`（输入增益、输出增益、音高微调、VAD 阈值）。
   - 右列（实时双电平表与静音状态）：输入/输出电平条 + VAD 状态指示（`Silence` / `Speech` / `Hangover`）。
4. **页签 3：设备与性能（System）**
   - 音频路由表单（`Select`）：物理麦克风、目标虚拟声卡（如 Voicemeeter Input / 自研驱动）、耳返耳机设备 + 刷新设备按钮。
   - 引擎与隔离面板：模型模式切换（`MeanVC 2` / `LLVC` / `Bypass`）、只读硬件隔离状态（`纯 CPU · E-Core 锁定 · 独显 0%`）、端到端延迟与丢帧计数器。

---

## 4. 前端资源与渲染性能铁律

WebView2 允许硬件加速（不再强制 `--disable-gpu`），视觉系统继续按 §2 / §3 锁定纯浅色实体声学桌面。以下资源规则仍强卡：

1. **视觉特效自由**：允许 CSS 阴影、渐变、半透明、`backdrop-filter` / 适度模糊与细腻过渡、微动效，不再作为门禁拦截项；若在弱 GPU 或软件回退环境出现明显开窗卡顿，由实现者提供无模糊 / 低阴影降级样式。
2. **常驻装饰动画**：允许窗口可见期间的轻微动效，但禁止无限旋转 / 呼吸 / 脉冲等常驻动画；窗口隐藏、最小化或退托盘时必须全部停止。
3. **30Hz 电平表零 React 重渲染**：来自 Named Pipe 的 `TelemetryTick` 严禁写入顶层 React Context / Root State。电平条必须是独立叶组件，通过 `useRef` 直接操作 DOM `barRef.current.style.transform = scaleX(...)`，保证开着界面也不消耗额外 CPU。
4. **关窗即销毁 WebView**：点击关闭、最小化或隐藏至托盘时，Tauri Rust 宿主必须在 **1 秒内** 调用窗口 `destroy()` 彻底释放 WebView2 实例与前端进程，仅保留原生系统托盘菜单；再次点击托盘时重建窗口并通过 `GetSnapshot` 在 300ms 内恢复状态。

---

## 5. 修订说明

- **2026-12-09（W2-00-UNBLOCK-GPU）**：删除 `--disable-gpu` 强制启动参数与 `backdrop-blur` / `backdrop-filter`、阴影、过渡时长禁令；允许 WebView2 硬件加速与消费级视觉特效，后台零显存改由「退托盘 1 秒内销毁 WebView2」保证。原 §2 纯浅色色彩 Token 与实体声学桌面、§3 全视口布局与顶部 3 标签页信息架构保持不变。

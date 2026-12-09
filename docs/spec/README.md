# nekoland 规格说明（spec）

> 版本 v0.2 草案，2026-12-02。v0.2 按 [`../research/ui-redesign.md`](../research/ui-redesign.md) 重写了内置界面（07），并相应修改了 01–06、08–10。代码按 plan 的 U1–U6 跟进，跟进完之前，这几份 spec 写的是目标行为。
>
> - 调研依据：[`../research/implementation-path.md`](../research/implementation-path.md)、[`../research/ui-redesign.md`](../research/ui-redesign.md)
> - 实施计划：[`../plan.md`](../plan.md)

这份 spec 是实现的依据，人和 agent 都按它写代码。实现时发现 spec 不合理，先提出修改：单独提交，在 plan §0 说明改了什么、为什么，用户确认以后再改代码。

## 范围

目标是在平板上提供类似桌面的体验，之后也要能在 MacBook Air 上用。Asahi 目前还不支持用户手上的那台 MacBook Air，所以 MacBook 相关的实现和验证推迟到支持以后；spec 里先保留设计。

- **设备**：ARM64 平板，GPU 走 Mesa 的 Panfrost GLES 驱动，可以外接键盘套、手写笔和显示器；Apple Silicon 的 MacBook（Asahi Linux），GPU 走 Mesa 的 asahi GLES 驱动。两种设备走同一条 GLES 路径。
- **输入**：触摸和键鼠 / 触控板同等优先，每个操作两边都要有做法（07 R-UI-2）。

v1 要交付：

- **合成器本体**：DRM/KMS 后端；开发和测试用的 headless 后端。winit 后端推迟到有桌面环境时再做（2026-11-29 定）。
- **外壳**：可平移的画布、最大化、分屏和贴边、窗口列表、窗口切换器、系统手势、旋转。
- **内置界面**：顶栏和它的菜单、控制中心、通知中心、Launchpad、窗口列表、窗口切换器、窗口标题栏、屏幕键盘、OSD、电源对话框。用 egui 绘制（07）。
- **系统集成**：亮度、音量、电量、网络、蓝牙、自动旋转、空闲与熄屏、挂起、锁屏（锁屏界面由外部程序提供）。
- **X11 应用**：xwayland-satellite，按需启动。

v1 不做：

- 多 seat、HDR 与色彩管理、DRM lease。
- Vulkan，以及 Panfrost 和 asahi 以外的 GPU。
- Dock，以及在顶栏显示应用自己的菜单（appmenu）。
- 合成器内置的锁屏认证（PAM）。

## 文档列表

| 文件 | 内容 |
|---|---|
| [01-architecture.md](01-architecture.md) | 进程与线程、crate 划分、主循环、唤醒规则、状态归属、定时器、错误处理、构建 |
| [02-ecs.md](02-ecs.md) | ECS 数据模型：调度顺序、实体与组件、资源、Message、出站操作队列 |
| [03-protocols.md](03-protocols.md) | Wayland 全局对象清单、handler 职责、特权协议 |
| [04-render.md](04-render.md) | 画面层级、render element、重画状态机、帧回调、各后端的渲染 |
| [05-input.md](05-input.md) | 输入管线、触点归属、手势识别、键盘、指针、手写笔、开关 |
| [06-shell.md](06-shell.md) | 舞台（窗口模型）、窗口生命周期、布局、事务、焦点、动画、旋转 |
| [07-ui.md](07-ui.md) | 内置界面：框架、尺寸和视觉规范；画布和标题栏、顶栏和菜单、控制中心、通知、OSD、Launchpad、窗口列表、窗口切换器、电源 |
| [08-osk.md](08-osk.md) | 屏幕键盘与中文输入 |
| [09-system.md](09-system.md) | D-Bus 服务、亮度、音量、电源状态机、锁屏、进程启动、XWayland |
| [10-config-ipc.md](10-config-ipc.md) | 配置文件、热重载、IPC、命令行 |
| [11-testing.md](11-testing.md) | 测试分层、headless 测试、唤醒与性能度量、CI |
| [12-virtual-pad.md](12-virtual-pad.md) | 双边触控板与 8×8 和弦虚拟键盘（Virtual Pad） |
| [13-performance.md](13-performance.md) | 性能与资源预算：DRM 平面直出、TBDR 离屏绘制、内存 RSS 上限、高频输入与 D-Bus 隔离（R-PERF-1 到 R-PERF-12） |

## 约定

- **需求编号**：硬性条目写成 **R-领域-序号**，比如 **R-LOOP-1**。测试、代码注释和提交信息都用编号引用。
- **用词**：
  - “必须”是硬性要求。
  - “应该”是默认做法。有理由可以不照做，但要在代码注释里写明。
  - “可以”是可选项。
- **坐标**：
  - 布局、命中测试和协议用逻辑坐标（logical），渲染用物理像素（physical）。
  - 没有特别说明时，矩形都是“输出本地”的逻辑坐标，原点在输出左上角。
- **时间**：一律用 `CLOCK_MONOTONIC`，Rust 里用 `Duration` 表示。
- **默认值**：文中的阈值和时长都是初始值，到真机上再调。影响手感的那些（手势、动画、屏幕键盘、电源）放在配置里（见 10），其余的是代码里的常量。
- **真机问题**：不为具体机型提前写特判，真机上出了问题再修（见 research 第 9 节）。
- **授权**：nekoland 用 GPL-3.0-only（2026-11-29 定）。
  - 可以移植 niri（GPL-3.0-or-later）、catacomb（GPL-3.0-only）、smithay 和 anvil（MIT）的代码。移植的代码要在文件头写明出处、原作者和原授权。
  - xwayland-satellite（MPL-2.0）、fcitx5-osk（MIT）只作为独立程序或参考，不移植代码。

## 术语

| 术语 | 含义 |
|---|---|
| 输出（output） | 一块显示器，对应 smithay 的 `Output`。平板屏幕叫“内置输出” |
| 舞台（stage） | 一个输出上的窗口排布状态：画布、最大化、分屏或窗口列表，见 06 |
| 应用窗口 | 没有父窗口的 xdg_toplevel。X11 应用经过 satellite 之后也是 xdg_toplevel |
| 子对话框 | 有父窗口的 xdg_toplevel |
| 内置界面（UI） | 合成器自己画的界面：顶栏、控制中心、Launchpad、窗口标题栏、屏幕键盘等 |
| 界面块 | 内置界面里的一块矩形区域，用 egui 画进自己的离屏纹理，见 07 §2.1 |
| 弹出层 | 菜单、控制中心、通知中心、对话框这类临时出现的界面块 |
| 宽松 / 紧凑 | 内置界面的两套尺寸，见 07 §2.4 |
| 手势区 | 屏幕边缘的一条窄带。落在里面的触点归系统手势 |
| 事务（transaction） | 让多个窗口的新尺寸在同一帧生效的机制，见 06 |
| 唤醒（wakeup） | 主循环从 `epoll_wait` 返回一次 |
| 空闲 | 没有输入、没有客户端请求、没有动画，画面静止 |
| bridge | `nekoland` crate 里在 smithay 和 World 之间同步数据的代码 |

# nekoland 实施计划

> 版本 v0.2，2026-12-02：加了 U 阶段（内置界面重做）。
>
> - 规格：[`spec/`](spec/README.md)
> - 调研：[`research/implementation-path.md`](research/implementation-path.md)、[`research/ui-redesign.md`](research/ui-redesign.md)
>
> 本文取代 research 第 8 节的路线图。

## 0. 当前状态（2026-12-02）

- **M0 完成**：headless、单窗口舞台、IPC、输入注入、计时器和测试基建。
- **M1 完成**：seatd/libseat、DRM/KMS、GBM/EGL、VBlank、dmabuf、libinput、
  触摸映射、VT 切换、输出热插拔、uinput 虚拟触摸屏和 aarch64 构建均已接入并
  在虚拟机控制台上验证。
- **M2 完成**：舞台状态机、触点归属、边缘手势、事务、分屏、旋转、快照淡出、
  layer-shell、模态对话框、popup、xdg-activation、配置与输出热重载、后台
  suspend，以及 M2 协议全局对象。
- **M3 完成**：loader、内置 UI 绘制、画布背景、多任务视图、OSD 和电源菜单框架。
- **M4 完成**：屏幕键盘、text-input-v3、input-method-v2、virtual-keyboard-v1、
  内置文本框和 fcitx5 虚拟键盘 D-Bus 接口；真实 fcitx5 5.1.12 已提交中文。
- **M5 完成**：状态栏、快捷设置、系统服务、电源、锁屏、自动旋转、会话环境和
  autostart；真实 gtklock 4.0.0 已验证锁屏和 OSK 输入。
- **M6 完成**：xwayland-satellite 0.8.3、image-copy-capture、tablet-v2、多输出
  和通知；真实 xterm 显示/触摸/重拉及 grim 1.5.0 截图已验证。
- **D 进行中**：
  - 真机是 Redmi Pad 2022（yunluo，MT6789，Mali-G57，Panfrost），跑主线内核的移植版和 Debian 13。nekoland 已经在上面运行，egui 的验证也是在它上面做的（research/ui-redesign.md 7.1）。
  - 熄屏/亮屏已按 04 §7.3、09 §4 修复并部署；真机上 `Off` 时背光为 0，再按电源键恢复 `Active` 和原有画面。
  - 第 3 步的 U0 检查结果和真机数据已记进 `docs/metrics.md`。
- winit 按 M0-11 的决定继续推迟。
- **U 进行中**（2026-12-02 加入）：spec 已改到 v0.2，egui 验证和视觉稿都已完成，见 research/ui-redesign.md。M3、M5 里做的状态栏、快捷设置、多任务视图，由 U 阶段换成新的设计。
  - U0-1 到 U0-9 已完成并部署到真机：真实时钟统一到 `CLOCK_MONOTONIC`、VBlank 失败恢复、活动通知每轮一次、`wpctl` 独立线程和超时；`state.rs` 和 bridge 已拆分，shell timer 策略已归位，应用特判已删除。
  - `state/mod.rs` 现在约 520 行，`bridge/mod.rs` 约 530 行；`state/` 不再直接读写 World。`Nekoland` 只保留 Wayland/smithay 句柄、后端、`App`、`TimerService` 和按子系统聚合的状态结构。
  - U0-8 已把 `Density`、`SurfaceKind` 放进 shell，删掉 `TopBarAction`，并把 egui/顶栏状态收进 `UiRuntime`。U0 验收的真实时钟、timer 注册数、动画推进和真机熄屏/亮屏都已验证。
  - U1 已完成并部署到真机：egui 顶栏、系统/应用/输入法/电量菜单、指针/触摸/键盘输入转换、IME 列表和 `SetCurrentIM`、顶栏重画计时、`UiRepaint`、1.5 倍栅格化、全屏顶边露出、电源键亮屏恢复。`nekoland-ui` 已拆出 `icons`、`theme`、`surface` 三个 mod。真机数据见 `docs/metrics.md` 的“U1 完成”。
  - 2026-12-02 第二次 review 后补了 U0-10 到 U0-14：World 归 shell 私有（01 R-CRATE-2、02 §6），并改正 U1 里偏离 07 §2.9 的地方。下一步先做完它们，再从 U2-1 继续。
  - 同一天第三次 review（核对给 Codex 写的 skill，入口见根目录 `AGENTS.md`）又补了几条：
    - U0-10：`app_mut()` 也标 `#[deprecated]`；过渡接口的调用数还没记进 `docs/metrics.md`，现在 bin 里约 280 处。
    - U0-13：egui 缩放改用 07 §2.2 的写法。
    - 以上已做完的部分不用重做，只补这几条。
  - 2026-12-03 又补了：
    - U0-13：egui_glow 的 Painter 改成每个输出一个（07 §2.2）。现在每块一个 Painter，后打开的界面块拿不到字形图集。
    - U3-2、U3-4：标题栏的 View、圆角的分工、抓手的画法（07 §3.2、§3.4）。
  - 2026-12-03 U4–U6 收口：U4 的 Launchpad/窗口列表/切换器/四指手势、U5 的三种屏幕键盘形态已完成；U6 已删除 `UiNode`、节点 SDF 绘制和 `cosmic-text`，画布背景改由渲染器清屏色，窗口列表缩略图只剩 `RescaleRenderElement`。U6-2 真机复测已记入 `docs/metrics.md`：RSS `135,904 KiB`、stripped 二进制 `14,832,432` bytes、Launchpad 首帧 `4.027 ms`、顶栏 `1.478 ms`、静止零唤醒；首帧标题栏坐标与窗口一致，电源键熄屏/亮屏正常。
  - 2026-12-03 贴边预览：U3-3 的贴边预览框已实现并在真机验证（拖到左边缘显示实际分屏方向的半屏预览，松手进入分屏）；窗口阴影按用户要求去掉，spec 04 §9、07 §2.5、§3.4 和本页 U3-4 已同步。修复 `set_initial_window_layout` 只写 `TargetRect` 不写 `LayoutRect` 的首帧标题栏错位，新增 m3 回归测试。
  - 2026-12-03 U2-2/U3-5 收口：Wi-Fi 密码框和“连接”按钮抽成 `nekoland-ui::wifi_password`，菜单和控制中心共用；loader 增加预模糊壁纸（1/8 尺寸盒式模糊 + 提亮），Launchpad 和窗口列表在内容下面铺这张纹理。分屏释放改为按拖拽窗口显式指定左右/上下顺序，竖屏预览框与最终分屏一致。
  - 2026-12-03 第四次 review：U0-10 到 U0-14 只做到了 grep 归零。写操作变成了 `Shell` 上的 147 个方法，加上 bin 里 38 处 `relayout()`、16 处 `dispatch()`；手势还在 bin 里；排版计数在 `update()` 开头清零，数不到多跑的那几次。另外发现分屏配对选错窗口、标题栏不跟 `Visual` 走（错位）、首次提交前就发 configure。补了 U0-15 到 U0-21，下一步先做它们，期间不开新的功能任务。
  - 2026-12-04：U0-15 到 U0-19 已提交。review 发现 U0-19 把 bin 的手势状态原样搬成了一个全局资源 `Gestures`，补了 U0-22。Codex 在 U0-20 期间没经确认就改了 spec 02：删了 `SystemMsg` 里的几项，加了计时器豁免表，往 `SystemCmd` 里塞了一长串命令。这些改动已经回退，原样存在 `docs/spec/proposals/02-ecs-2026-12-04-codex.diff`。以后改 spec 要单独提交，并经用户确认（`AGENTS.md` §1）。
  - 2026-12-04 用户对这份提案的决定：
    - 接受：`ClientMsg::Unmapped`、`Modal`、`TransactionFinished`；`SystemMsg::ConfigReloaded`、`InputDevice`、`NotificationReceived`、`NotificationClosed`。
    - `StageCmd` 的新列表改过以后接受：`Snap` 用 `Side`，去掉 `Preview`，加上 `MoveToOutput`。
    - 拒绝：删除现有 Message 的那些；`TransactionStarted`、`Focus`、`Raised`、`InternalFocus`、`ShowOsd`、`RevealStatusBar`、`HideStatusBar`、`Split`、`SnapWindow`、`ShowNotification`、`BannerHover`、`NetworkConnecting` 这类由 bin 下决定的 Message（R-ECS-11）；计时器豁免表。
    - `SystemCmd` 重写：只放要产出 `Op` 的；屏幕键盘另立 `OskCmd`；界面状态由界面 system 直接改资源。
    - 计时器归还 bin（U0-24），协议和输出事件补 U0-23。
    - 都已写进 spec 02 §4.1、§6 和 spec 08 的 `OskOp`。
  - 2026-12-04 U0-20 到 U0-24 已提交：系统事件和 `UiAction` 走 Message、手势按输出拆分、
    协议写方法收口到 `sync_*`、计时器回到 bin、Shell 写 API 白名单等于 02 §6 的表。
    内置界面其余显式 `queue_redraw` 也已在 U0-21 收口到 `ExportSet::Damage`，
    只保留后端事实原因。
  - 2026-12-04 U0 完成审计：补齐了 `KeyAction`、`ClientMsg` 事实集、shell
    的窗口 raise/move-to-output，以及最后一处 `clippy::too_many_lines` 豁免。
    代码和全部测试已经通过；真机上此前已验证打开、拖动窗口和底边上滑时标题栏
    与内容贴合，但审计后的二进制还要在设备从 Android 切回 Debian 后重部署复测。
    数据见 `docs/metrics.md` 的“U0 完成审计补充”。
  - 2026-12-04 第五次 review（U0 完成审计之后）：
    - 数字都降了：白名单 13，等于 02 §6 的表；`relayout`/`dispatch` 0；`fn(&mut World)` 0；`queue_redraw` 加 `queue_all_outputs` 从 151+40 降到 28+12。shell 里的 system 已按阶段拆开，U0-22 的三个测试都在。
    - 但 bin 还在下决定，只是包成了 `UiActionMsg` 发进去：
      - `touch_down` 调完 `touch_owner` 又自己判一遍归属；
      - 概览卡片的上滑关闭、点按、拖到边缘分屏在 bin 里，`OutputGestureKind::Thumbnail` 从没被创建过；
      - Esc 和方向键的优先级、亮度键、静音键、顶边停留也在 bin 里；
      - 所以 U0-19、U0-20 的验收没达到，`TouchGestures` 也不只剩验收里说的几件事。
    - `8ae97c4` 没经确认就删了 U0-15 要求的 `schedule_runs`；`tests/u0.rs` 的断言永远成立。
    - 上一条说“内置界面的显式 `queue_redraw` 已收口，只保留后端事实原因”，没有逐条核对过：电源、事务、窗口、IPC、应用列表重载还在直接调。
    - tty 后端不注册估算 VBlank 的 timer，没有 damage 时等帧回调的客户端会卡住。
    - 补了 U0-25 到 U0-27。spec 02 §4.1、§6 和 05 §3、§5、§6 加了 `TouchOwner` 的分类、`KeyOwner`、`KeyPress`、`PointerAt`、`SystemMsg::MuteKey` / `BrightnessKey`，以及 `pointer_owner`、`key_owner` 两个查询。用户已确认，单独做一个 `spec:` 提交。
    - 用户决定装饰和客户端协商，spec 03 原来写的“一律服务端装饰”和 U3-2、07 §3.4 冲突，以协商为准。spec 03 §2.2、§2.4 写了协商的表；02 §2.2 加了 `WantsDecoration`、`Decoration`。客户端自己画装饰时要靠协议请求来移动和最大化，所以 `move_request`、`resize_request`、`maximize_request`、`show_window_menu` 从“不处理”改成写 `ClientMsg`（02 §4.1），05 §3 补了客户端交出触点的情况。补了 U0-28，和上面的 spec 改动放在同一个 `spec:` 提交里。
  - 2026-12-06 收口：修了全屏/子对话框内容仍扣标题栏、估算 VBlank 只看窗口、
    多输出指针交接和触摸接管、layer 归属、Esc 最上层、装饰 KDE 回退，并补了
    对应回归测试。全量 `283` 个测试和 aarch64 qemu 测试通过；stripped 二进制
    `15,291,112` bytes，sha256
    `eddcb2d143facb969132d279db694aed360c046b4dedd80f378895364307efa0`。
    已部署到真机 `10.2.0.9:/opt/nekoland/bin/nekoland` 并重启 tty1 会话；
    运行进程 sha256 与产物一致，IPC、DSI-1 输出、Chromium 和屏幕键盘画面
    均已确认。多输出和 KDE 装饰客户端在真机上不可复测，由 headless 集成测试覆盖。
  - 2026-12-06 U3-4 收口：按 04 §9 接入圆角 SDF 纹理 shader；服务端装饰只裁
    客户端内容下面两角，客户端装饰裁四角，全屏窗口不裁（R-RENDER-3）。
    新增三组 m3 截图测试，全量 `287` 个测试通过。抓手和缩放判定区沿用既有实现。
    aarch64 构建、qemu 测试和真机部署已完成；真机上 Chromium 窗口显示圆角，
    注入触摸点击书签后页面正常导航，触摸事件已进入客户端。
  - 2026-12-06 U3-4 后续：真机上发现用 `ClientSize` 会让 Chromium 的
    CSD 阴影边距落在裁剪几何里，导致只有对角两个角圆、右侧内容被裁。改用
    `Window::geometry()` 的 xdg window geometry 后四角正常；最终产物已重新部署
    并在真机上复测触摸导航。
  - 2026-12-06 用户要求所有输出默认横屏：`OutputSettings` 的默认
    `transform` 从 `normal` 改为 `90`；竖屏显示器需要在配置里显式写 `normal`。
    已部署到平板，IPC 返回 DSI-1 `1200x2000@90`、工作区
    `2000x1164`，Chromium 初始窗口在逻辑横屏坐标内。
  - 2026-12-06 设计重构确认：新增 shell 资源 `ActiveOutput`，作为“最近一次
    明确操作输入所在输出”的唯一事实源。触摸按下、指针按键/滚轮、触控板/多指
    手势开始更新它；普通悬停和键盘不更新。焦点、切换器、新窗口和无显式
    `wl_output` 的 layer 都读它；输出移除时回退到内置输出，其次第一个输出。
    用户已确认，先单独提交 spec，再实施 F-08。
  - 2026-12-06 设计重构 F-09 确认：电源对话框和通知气泡在打开时记录目标输出，
    显示期间不跟随 `ActiveOutput` 换屏。已写入 spec 07 §7.3、§12。
  - 2026-12-06 设计重构 F-26 确认：输入事件带真实来源输出，libinput 事件与
    IPC wire type 分离；触摸逐 slot 保存输出，指针保存当前输出，swipe 和 tablet
    沿用开始时的输出。已写入 spec 02 §4.1、10 §3.2。
  - 2026-12-06 F-26 完成：libinput 触摸逐 slot 记录输出，`Up`/`Cancel` 不再按
    首输出误处理；指针、绝对指针、tablet 和双输出 swipe 都带来源输出；IPC
    增加 `*On` 和 `CancelAll`，未知输出直接拒绝。headless 双输出回归测试和
    全量测试通过。
  - 2026-12-07 F-36 第一阶段：顶栏应用名和窗口菜单统一走 shell 的只读查询。
    新增 `Shell::front_window(output)`（Canvas 取最高 Stacking 的已激活根窗口，
    Single 取本身，Split 取焦点侧，Overview 不返回）和
    `Shell::windows_for_app(output, app_id)`（Canvas/Single/Split 下按可见顺序
    返回同应用根窗口，过滤 Unmapped 和子窗口）。窗口菜单的“目标窗口”和打开
    锚点还没有独立事实源；要补时先按 spec 02 §4.1 提出来。
  - 2026-12-07 F-36 收口：spec 02 §3 登记 `TopBarMenu` 资源，07 §5.3 规定
    窗口菜单打开时记录目标窗口，目标销毁时关闭菜单。相应代码已按该规则实现；
    协议 `show_window_menu(pos)` 的窗口本地坐标此时还没有当作输出锚点使用，
    由下一条补口实现。
  - 2026-12-07 42 条 findings 全部修复并提交：F-03/F-05 在审计前已修，
    其余按 F-01 到 F-42 逐项提交。全量测试、clippy、fmt 和 aarch64 release
    构建通过；真机 `10.2.0.9` 当前 SSH 超时，产物
    `sha256 c2622c18…` 尚未部署，待设备在线后复测。
  - 2026-12-07 F-36 补口：最终复核发现窗口菜单锚点和 `app_id` 回退还没落地。
    已按 `a99fdc8` 的 spec 保存打开锚点：标题栏右键用指针位置，协议
    `show_window_menu(pos)` 用窗口 `LayoutRect` 原点加窗口本地坐标；bin 的
    窗口菜单优先使用该锚点。`app_display_name` 改为找不到 `.desktop` 时回退
    `app_id`（空 `app_id` 仍回退标题）。全量 `372` 项测试、clippy 和 fmt
    通过；重新构建的 aarch64 产物 `95,141,504` bytes，sha256
    `ac39712faf26ad482a3d9226d591e16e1aa4dc00c084c6052bfebfa0a59c42aa`。
    真机 `10.2.0.9:22` 仍超时，待设备在线后部署复测。
  - 2026-12-07 F-31/F-36 最终补口：嵌套子对话框的 `TargetStates` 改从顶层根
    推导，子对话框不再继承 `maximized`/`tiled`；顶栏“窗口”菜单打开时记录
    当前前台窗口，切换菜单种类时清空旧 target/anchor。新增 shell 两项回归
    测试，全量测试、clippy、fmt 通过；最终 aarch64 产物 `95,243,320` bytes，
    sha256 `c73484b7f26eeb5cabe05cbf618f11ea23d2649792a6d04225e09dc6e29c057c`。
    真机仍超时，待部署。
  - 2026-12-07 新一轮 review（`docs/research/bevy-ecs-review-2026-12-07.md`）：
    24 条有效 finding 已按主因分成硬逻辑错误（B-01、B-04b、B-15、B-19、B-24、
    B-31、B-32）、意料外失误（B-10、B-14、B-29、B-30、B-35）和设计不合理
    （B-02、B-11、B-13、B-16、B-17、B-18、B-22、B-23、B-27、B-28、B-33、B-34）。
    修复顺序固定为先硬逻辑、再意料外、最后设计；设计项每条按“重构方案→方案审查
    →实施→验证→合理性评估→记录”执行。REJECTED 和重复项不排期。
  - 2026-12-08 设计项全部收口：B-02、B-11、B-13、B-16、B-17、B-18、B-22、
    B-23、B-27、B-28、B-33、B-34 已逐项提交。B-17 的 bench 现在走
    `Shell::update`，用 40 个已映射、已 `initial_configure`、已排版的窗口，
    断言空闲 update ≤10 µs；B-34 的 N² 路径在 B-11 已由 `WindowTree` 消除，
    本轮补了 100 层链回归。收口复核时又补了两处证据缺口：B-10 增加
    “删除标题栏同轮 queue 输出”的回归测试；B-17 的 bench 原先只发
    `Mapped`、没有布局组件，实测是空窗口，现改为真实映射/排版并加
    “40 个窗口都有 `LayoutRect`、布局跑过、空闲轮无 configure/redraw”
    的前置断言。全 workspace 串行测试、clippy、fmt 和 aarch64 release
    构建通过；真机 `10.2.0.9` 仍连接超时，最终产物尚未部署。

  - 2026-12-08 收口复核发现 05 §3 第 4 行“输入法 popup”没有实现：IME popup
    只在渲染和帧回调里出现，`touch_owner` / `pointer_owner` 完全看不到它，
    第三根手指落在候选词上会被判成 `TakeOver`。修它需要 bin 把 popup 的
    输出、父实体、输出本地矩形和存活状态报告给 shell，但 02 §4.1 的
    `ClientMsg` 没有这条 Message。按 AGENTS.md §1 先单独提 spec：
    在 `ClientMsg` 增加 `ImePopup { output, parent, rect, alive }`，
    由 `IngestSet` 维护 shell 侧的 popup 几何，供 05 §3 第 4 行命中。
    等用户确认后再写依赖它的代码；未确认前不动产品代码。
  - 2026-12-08 收口复核另外修了两条已确认的可达 bug：`B-22` 的
    `ui_surface_inputs_changed` 漏监听 `RemovedComponents<ParentWindow>`，
    子对话框清掉 parent 后标题栏不会回来（`clearing_a_parent_restores_the_title_bar_surface`）；
    以及 05 §3 第 10 行的分屏分隔条被窗口命中抢先，重叠区里拖不动
    （`split_divider_wins_over_the_windows_it_overlaps`）。两条都补了
    能复现失败的测试，修复后全 workspace 串行测试 32 个目标全绿、
    clippy 和 fmt 通过；aarch64 release 产物
    `sha256 4c3c811c…dfcc5` 已构建，真机仍离线未部署。
  - 2026-12-09 性能专项规划（P 阶段）：新增 [`spec/13-performance.md`](spec/13-performance.md)（R-PERF-1 到 R-PERF-12）与 [`plan-performance.md`](plan-performance.md)（P-01 到 P-22，按 4 波落地），覆盖 DRM 硬件光标/直出、TBDR 离屏 FBO、紧凑 OSK/PowerDialog、不透明壁纸遮挡与 1/8 模糊修复、字形图集与 `TitleBar` viewport 泄漏、90Hz `LastActivity` 拆分与 `VisibleWindowOrderCache`、VirtualPad 零 `timerfd` 抖动、每帧零克隆、D-Bus 精准订阅隔离及 `.desktop` 异步索引扫描。用户已确认并同步 `LastActivity` 拆分（02 §3、09 §4）与 `TitleBar` viewport 槽位池化（07 §2.1），单独作 `spec:` 提交后开始按波次实施。
  - 2026-12-09 会话/授权链修复：真机 `XDG_SESSION_ID=2` 已是 logind 里不存在的旧会话，电源按钮的 challenge 因此来自 remote session；`nekoland-session` 改成先验证 logind 会话再导入变量，`login_session_path` 在 id 失效时按 UID 和 `seat0`/`Class=user` 找回本地会话，`Logout` 改为传明确的 session id，不再用可能误杀 SSH 的 `auto`。spec 09 §9 已同步，新增失败时回退到本地会话的集成测试和 logout 单元测试；真机仍需先建立 seat0/tty1 的本地 active 会话后复测。
  - 2026-12-11 egui 界面层重构规划（E 阶段）：更新 [`spec/07-ui.md`](spec/07-ui.md) §2.2、§2.5、§2.9、§6（新增 **R-UI-8** 要求使用 egui 布局引擎与同源原子控件、清理 shell 侧纯视觉子模块像素表、扩展内容驱动弹出层的离屏自适应尺寸与 `set_ui_rect` 回写、顶栏锚点改按 `UiAction` 匹配、弹出层阴影暂不做、控制中心两列 1:1 且禁用滑块可见），并新增实施计划 [`plan-egui-refactor.md`](plan-egui-refactor.md)（E-01 到 E-16，按 6 个 Wave 分步落地；不硬做视觉稿细碎特判、不做弹出层阴影、不碰动画状态机与新动效）。按 AGENTS.md §1，spec 修改单独作 `spec:` 提交后再按 E-01 起实施。
  - 2026-12-11 E-16 已通过全量验证并部署到 `yunluo`。Launchpad 和亮度 OSD 已在 DSI-1 上复测，纹理与面板尺寸一致。构建校验值与截图见 [`metrics.md`](metrics.md#egui-重构-e-16--2026-12-11)。
  - 2026-12-11 整屏触控板模式：控制中心新增触摸模式开关，`Mixed` 保留原有“窗口原生、背景触控板”，`Touchpad` 把整屏（OSK、VirtualPad、电源对话框和 overlay 除外；手势区也归触控板）交给触控板，短按在指针位置点击、拖动产生指针移动。spec 05 §3、07 §3 已同步；实现、回归测试、全量门禁和真机复验见 [`metrics.md`](metrics.md#整屏触控板模式--2026-12-11)。整屏模式下控制中心、菜单等内置界面由触控板指针操作，不直接接收面板触摸。
  - 2026-12-11 动画系统重构规划（A 阶段，排在 E 阶段之后）：更新 [`spec/06-shell.md`](spec/06-shell.md) §9（新增 **R-SHELL-3** 规定纯 `dt` 弹簧区分量纲精度、到站必吸到目标且 `has_work == !is_at_rest`、逻辑与呈现分离、离散零初速与手势带速释放、retarget、配置单一来源、动画不污染布局与焦点）、[`spec/02-ecs.md`](spec/02-ecs.md)（§1 调整 `PolicySet::Animate` 排在 `PolicySet::System` 之后、§2.4 新增 `UiTransition` 组件、§3 剥离业务资源里的进度/弹簧/退场字段、§4.1 登记 `UiMotionCmd` 手势驱动通道）和 [`spec/07-ui.md`](spec/07-ui.md) §10（`WindowList` 遮罩随 `UiOpacity` 同步淡出），并新增实施计划 [`plan-animation-refactor.md`](plan-animation-refactor.md)（A-01 到 A-11）。按 AGENTS.md §1，spec 修改单独作 `spec:` 提交；代码待 E 阶段完成后从 A-01 起实施。
  - 2026-12-12 配置审计（C 阶段，穿插在 E/A 之间，不阻塞它们）：逐项核对了 `nekoland-config` 的每个字段在 bin 和 shell 里的读取方，查出三类问题，任务为 C-01 到 C-06（§4 的“C 配置补漏”）。开工前先做单独一个 `spec:` 提交，内容：
    - **实现了但没接上**：`power.dim_level` 没有乘到背光；`debug.child_log` 没写文件；`output.*.scale` 不写时的自动推算（`guess_monitor_scale`，M2-12）从没被调用；`rotation.locked` 热重载不更新；热重载不出“配置有误”提示（10 §2）；`input.keyboard` 的 `rules`/`model`/`variant`/`options` 只在重载时生效，启动只传了 `layout`。
    - **spec 没覆盖但代码有**：`[virtual_pad]` 段（只在 spec 12 里）、`ui.wallpaper_color`、`debug.text_cache_mb`、`[bindings]` 的 `center` / `pan-up` / `pan-down` 三个动作，都要补进 10 §1 和 05 §5 的表。
    - **spec 有但结构体没有**：`output.notch` 现在会被 `deny_unknown_fields` 拒绝。按 plan 的“推迟到 Asahi”只做**接受并忽略**（字段进结构体、热重载不报错），不做刘海避让。
    - **解析层小毛病**：`[output]` 用 `flatten`，拼错 section 名（`[output.intrnal]`）被当成一个不存在的输出名静默忽略，要改成校验时报错（新增 10 R-CFG-2）。
    - **用户 2026-12-12 的决定**：`center` / `pan-up` / `pan-down` 补进 spec（`center` 默认不绑定，留给用户自己配）；`rotation.locked` 热重载跟随配置，覆盖运行中通过 IPC 改的值。
    - 2026-12-12 已完成 **spec: 配置补漏** 和 C-01 到 C-06 的代码（C-05 的测试为 `xkb_config_for` 三处共用；C-06 的调暗、`child_log`、tty 自动缩放均已实现并补测试）：10 §1 补 `[virtual_pad]`、`ui.wallpaper_color`、`debug.text_cache_mb`、`notch`（注明不生效）、`scale` 自动推算的适用范围，新增 **R-CFG-2**（输出 section 名白名单）；05 §5 补 `pan-up` / `pan-down` 的默认绑定行、`center` 的说明和完整动作清单；10 §2 的热重载表补 `virtual_pad`、`rotation.locked`→立即、`debug`→重启；09 §3 写清调暗 = 当前亮度乘 `dim_level` 且不弹 OSD、不动记录的亮度；09 §7 写清 `child_log` 的 fd 继承做法。`tests/config/default.toml` 与 10 §1 的 TOML 现在已同步（`notch` 不进默认文档，因为它只是可选字段）。

  | 任务 | 状态 |
  |---|---|
  | C-01 | 结构/默认值/default.toml 对齐；`notch: Option<[i32; 4]>` 接受但不生效。测试 `output_notch_is_accepted_and_ignored` |
  | C-02 | 新增 `validate_output_name`（internal / `headless-N` / 连接器名），`output_section_names_are_validated` |
  | C-03 | spec 的 TOML 与 `default_bindings` 一致；`center` 仍可配置但不默认绑定；`text_cache_mb` 已在文档里 |
  | C-04 | 热重载跟随 `rotation.locked`（`config_reload_applies_rotation_lock`）；坏 TOML 重载经 `show_system_prompt("配置有误")` 走系统提示 |
  | C-05 | `xkb_config_for` 供启动、重载、设备移除三处共用；启动不再是只传 `layout` |
  | C-06 | 背光按 `base × dim_level` 调暗、`Dimmed→Active` 恢复，调暗期间上报记录值不变（`power::tests`）；`debug.child_log` 由 `spawn_detached` 在 fork 前打开并接 stdout/stderr（`child_log_receives_stdout_and_stderr`）；tty 输出 `scale` 未配置时用 `guess_monitor_scale`（`auto_scale_uses_guess_monitor_scale_and_falls_back_to_one`） |

  - 2026-12-13 配置能力补全规划（C2 阶段，C-07 到 C-18）：按用户反馈现有配置文件缺少日常必用原语（无触控板速度配置、VirtualPad 尺寸卡死在 104–152 dp 且仅支持单一正方形、`[bindings]` 写一条即清空全部默认且不支持 `spawn`、无 libinput 键鼠/触控板项、无 `[env]`、无窗口规则、校验漏项），更新 [`spec/10-config-ipc.md`](spec/10-config-ipc.md)（新增 **R-CFG-3** `[bindings]` 增量合并语义与 **R-CFG-4** 两层严格校验，补齐 `[input.pointer]` / `[input.touchpad]` / `[input.tablet]`、`[input.touchscreen].mode` 与 `touchpad_*`、`[virtual_pad]` 独立宽高/边距/速度、`[env]`、`[window]`、`[[window_rule]]`、`[output.*].enabled`、`[ui]` 可选光标尺寸/loader 壁纸模式/通知超时/勿扰、`[power]` 音量与亮度步进；运行态开关 `virtual_pad.enabled`/`touchscreen.mode`/`ui.dnd` 热重载采用差异覆盖），同步 [`spec/03-protocols.md`](spec/03-protocols.md)、[`spec/05-input.md`](spec/05-input.md)、[`spec/06-shell.md`](spec/06-shell.md)、[`spec/07-ui.md`](spec/07-ui.md)、[`spec/09-system.md`](spec/09-system.md)、[`spec/12-virtual-pad.md`](spec/12-virtual-pad.md)，并新增实施计划 [`plan-config-enhancement.md`](plan-config-enhancement.md)（C-07 到 C-18，分 4 个 Wave）。按 AGENTS.md §1，待用户确认后单独作 `spec:` 提交，再从 C-07 起实施代码。
  - 2026-12-13 C-07 到 C-18 已完成，每个任务一个提交：`[bindings]` 增量合并与新动作、pointer/touchpad/tablet/window/rule/env 配置结构、两层校验、libinput 与滚动系数、软件触控板与触屏模式、VirtualPad 尺寸/几何重构、`spawn` 与单按 Super、`[env]` 注入与电源步进、窗口规则、输出禁用/恢复、`[ui]` 外观（光标/壁纸模式/通知超时/勿扰）、全量门禁与热重载矩阵。C-18 的截图检查顺带发现启动时 `[virtual_pad].enabled = true` 不生效（差异覆盖把 `false` 资源与 `true` 配置当成“无变化”），已在 `Shell::new` 用运行态作基准修复并补集成测试。度量见 [`docs/metrics.md`](metrics.md) 的“2026-12-13 配置能力补全”。
  - 2026-12-14 对 C-07 到 C-18 做了一次代码 review（5 个 P1、12 个 P2）。按任务拆开修复：C-06 唤醒恢复用户亮度；C-09 解绑条目也过语法校验；C-10 触屏输出热重载重映射；C-12 VirtualPad 死区/竖直夹紧；C-13 跟随 `[bindings]` 的 `switcher`/`Alt+Tab` 解绑、`spawn` 带激活令牌；C-15 首次 configure 即带规则模式、第二个最大化窗口接管 `Single`、`internal` 输出匹配真实面板名、装饰随重载重算；C-16 多输出禁用先挑仍启用的目标、迁移窗口留后台、重建失败保留缓存；C-17 HiDPI 光标只缩放一次、通知悬停恢复配置超时。C-18 补了首帧 configure、MRU 末尾、事件级速度/步进和窄屏夹紧的覆盖，度量见 [`docs/metrics.md`](metrics.md) 的“2026-12-14 C-07 到 C-18 代码 review 修复”。

## 1. 前提

**开发机**：一台 Debian 13 x86_64 的 QEMU 虚拟机，2026-11-29 的状态如下。

- 显卡是 bochs-drm：只有 KMS，没有 GPU，也没有渲染节点。没有桌面会话。
- Mesa 25.0.7，带 llvmpipe 和 kms_swrast：headless 后端能用 llvmpipe 渲染，tty 后端能在 bochs-drm 上显示。
- 已经装了：weston（带 weston-terminal）、Xvfb、Xwayland、perf、strace、docker、qemu-aarch64、dbus-daemon。
- 还缺：
  - 开发包：libinput-dev、libseat-dev；
  - 服务和程序：seatd、foot、gtk4-demo、fcitx5、PipeWire / wpctl；
  - 系统服务：NetworkManager、UPower、BlueZ、iio-sensor-proxy（系统总线上只有 logind）。
- 权限：用户不在 `video`、`input` 组，`/dev/uinput` 只有 root 能写。

**真机**：

- 平板：Redmi Pad 2022（yunluo），见 §0。M0–M6 是在拿到它之前、在虚拟机上做完的。
- MacBook Air：Asahi 目前还不支持用户手上的这台，所以 U 阶段只在平板上验证。紧凑尺寸在虚拟机上用没有触摸屏的 headless 输出测；刘海和 Apple 键盘的部分等 Asahi 支持以后再做（见 U 阶段末尾）。

**开发方式**：以 headless 后端为主（spec 11）。agent 通过 IPC 注入输入、读截图和状态，自己完成“改代码 → 测试 → 看截图”的循环。

## 2. 环境准备

### 2.1 虚拟机上的依赖

```sh
sudo apt install build-essential pkg-config clang \
  libudev-dev libinput-dev libseat-dev seatd libgbm-dev libegl-dev libgles-dev \
  libxkbcommon-dev libwayland-dev \
  foot gtk-4-examples dbus-daemon
sudo usermod -aG video,input "$USER"     # 重新登录后生效
sudo systemctl enable --now seatd        # 再看一下 /run/seatd.sock 属于哪个组，把用户也加进去
```

- 虚拟触摸屏需要 `/dev/uinput` 的权限：新建 `/etc/udev/rules.d/60-uinput.rules`，写入 `KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"`，然后 `sudo udevadm control --reload && sudo udevadm trigger`。
- 用 `perf trace` 看自己的进程，需要 `sudo sysctl kernel.perf_event_paranoid=1`。
- 后面的阶段要装的，到时候再装：
  - M4：`fcitx5 fcitx5-chinese-addons`，以及 text-input 测试客户端；
  - M5：`gtklock`、`pipewire wireplumber`；
  - M6：`xwayland-satellite`，发行版没有的话就从源码构建，这需要 libxcb
    系列的开发包；还有 `xterm`、grim 1.5.0 或更新版本。

### 2.2 aarch64 交叉编译

```sh
sudo dpkg --add-architecture arm64 && sudo apt update
sudo apt install gcc-aarch64-linux-gnu \
  libudev-dev:arm64 libinput-dev:arm64 libseat-dev:arm64 libgbm-dev:arm64 \
  libegl-dev:arm64 libgles-dev:arm64 libxkbcommon-dev:arm64 libwayland-dev:arm64
rustup target add aarch64-unknown-linux-gnu
```

`.cargo/config.toml`：

```toml
[target.aarch64-unknown-linux-gnu]
linker = "aarch64-linux-gnu-gcc"
runner = "qemu-aarch64 -L /usr/aarch64-linux-gnu"

[env]
PKG_CONFIG_ALLOW_CROSS = "1"
# pkg-config crate 支持按目标区分的变量，这样写不影响 x86 的本机构建
PKG_CONFIG_PATH_aarch64_unknown_linux_gnu = "/usr/lib/aarch64-linux-gnu/pkgconfig"
```

- 如果 amd64 和 arm64 的开发包装在一起有冲突，就改用 `debian:trixie` 的 docker 容器做交叉编译。
- 纯逻辑的 crate（`nekoland-shell`、`nekoland-config`、`nekoland-ipc`）的单元测试用上面的 runner 在 qemu 里跑。

### 2.3 在虚拟机控制台上跑 tty 后端

- 在 SSH 里执行 `nekoland --backend tty`，通过 seatd 拿到 seat，画面出现在虚拟机的控制台上（从宿主机的 VNC 或 SPICE 窗口看）。
- 看不到控制台也没关系：截图和状态都能通过 IPC 取得。

## 3. 里程碑总览

| 阶段 | 目标 | 主要 spec | 在哪里做 |
|---|---|---|---|
| M0 | 骨架和测试基建：主循环、headless 后端、单窗口、IPC、测试框架 | 01、02、03、04、10、11 | 虚拟机 |
| M1 | DRM/KMS 后端：libseat、libinput、VBlank、dmabuf、VT 切换；aarch64 构建 | 04 §7.3、05 | 虚拟机控制台 |
| M2 | 窗口模型和手势：舞台、触点归属、手势、动画、事务、分屏、旋转、热重载 | 05、06 | 虚拟机 |
| M3 | 内置界面框架、画布、多任务视图 | 07 | 虚拟机 |
| M4 | 屏幕键盘和中文输入 | 08 | 虚拟机 |
| M5 | 状态栏、快捷设置、电源、锁屏、系统服务、自动旋转 | 07、09 | 虚拟机 |
| M6 | XWayland、截图录屏、手写笔、外接显示器、通知 | 03、05 §8、06 §10、09 §8 | 虚拟机 |
| D | 真机适配 | 全部 | 有设备以后 |
| U | 内置界面重做：egui、顶栏、控制中心、Launchpad、窗口列表、窗口装饰、屏幕键盘形态 | 07，以及 01、04、05、06、08、10 | 虚拟机；每步结束上平板检查 |

依赖关系：

```
M0 ─┬─► M1 ─────────────────────────► D（有设备时）
    └─► M2 ─► M3 ─► M4 ─► M5 ─► M6 ─► U
```

M1 和 M2 可以并行，因为 M2 只需要 headless 后端。

## 4. 各阶段的任务

每个任务都要带测试（spec 11 R-TEST-1）。“验收”是这个阶段整体的完成标准。

M0–M6 的任务表引用的是 spec v0.1 的章节号。07 在 v0.2 里重写了，那些 07 的章节号已经对不上，以 U 阶段为准。

### M0 骨架与测试基建

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M0-1 | workspace 和工具链 | 01 §2、§7；本文 §2.1 | 先装 §2.1 的开发包：smithay 开了 libinput 和 libseat 后端，编译时就需要 libinput-dev 和 libseat-dev。然后建五个 crate 的空壳；按 01 §2 钉好依赖；profile；`.gitignore` 改成 `/target`；rustfmt 和 clippy 配置；根目录放 GPL-3.0 的 `LICENSE`，workspace 的 `license` 写 `GPL-3.0-only` |
| M0-2 | CI | 11 §7 | `check`、`test`、`aarch64` 三个 job。aarch64 这时先只编译纯逻辑的 crate |
| M0-3 | 配置 v0 | 10 §1 | 结构体、默认值、解析、未知字段报错、`validate-config`；“10 §1 那段 TOML 等于 `Config::default()`”的测试 |
| M0-4 | IPC v0 和 `nekoland msg` | 10 §3 | 类型和编解码；`version`、`outputs`、`windows`、`stats`、`screenshot`、`quit`、`clock advance`、`inject touch` / `inject key` |
| M0-5 | 主循环和 App | 01 §3、§4；02 §1 | `Nekoland`、`after_dispatch`、`finish` / `cleanup`、SystemSet 顺序、`PendingOps` 和 `apply_ops`、用 signalfd 退出、`stats` |
| M0-6 | TimerService 和时钟 | 01 §5 | 真实时钟和手动时钟；`TimerFired` |
| M0-7 | M0 阶段的协议 | 03 §1、§2 | 表里阶段为 M0 的全部协议；bridge 的窗口生命周期 |
| M0-8 | 舞台 v0 | 06 §1–§4、§7 | 只有 `Single`：最新的窗口铺满工作区，其余进后台并 suspended；键盘焦点给前台窗口；`initial_configure`；`TargetRect` 和 `LayoutRect`，这时还没有事务 |
| M0-9 | 渲染 v0 | 04 §2–§6 | 纯色壁纸加窗口；重画状态机；帧回调节流；估算的 presentation |
| M0-10 | headless 后端 | 04 §7.1 | surfaceless EGL；`--output`；离屏纹理；模拟 VBlank；IPC 截图存成 PNG |
| M0-11 | ~~winit 后端~~ | 04 §7.2 | 推迟（2026-11-29 定）：开发虚拟机上没有桌面，写了也没法验证。有人在桌面环境上开发时再做，编号保留 |
| M0-12 | 统一输入路径和注入 | 05 §1；10 §3.2 | `process_input_event`；`inject touch/key/pointer`。触摸这时全部交给客户端，触点归属到 M2 再做 |
| M0-13 | 测试客户端 | 11 §3 | `toplevel`、`idle`、`animated` |
| M0-14 | 集成测试框架 | 11 §2、§5、§6 | `Compositor` 句柄、golden 截图比较、唤醒测试 |
| M0-15 | 度量 | 11 §5 | 新建 `docs/metrics.md`，写入第一条记录 |

验收：

- `cargo test --workspace` 全部通过，其中包括唤醒测试：画面静止 5 秒，主循环迭代 0 次，没有挂着的 timer（M0 还没有空闲计时和状态栏时钟）。
- headless 后端上能运行 `weston-terminal`，截图里能看到它。注入的按键能在终端里显示出来，用截图核对。
- `perf trace -s` 人工复核：静止 10 秒，没有任何系统调用。

### M1 DRM/KMS 后端

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M1-1 | 环境 | 本文 §2.1、§2.3 | 配好 seatd、用户组、uinput 规则（开发包在 M0-1 已经装了） |
| M1-2 | 会话和设备发现 | 04 §7.3 | `LibSeatSession`、`UdevBackend`；选 KMS 设备；`debug.render_node` |
| M1-3 | DRM 输出 | 04 §7.3 | `DrmDevice`、GBM、EGL、`GlesRenderer`；用 `DrmScanner` 分配 CRTC；每个连接器一个 `DrmCompositor`；输出实体 |
| M1-4 | VBlank 驱动的重画 | 04 §3、§5 | page flip 的时间戳用作 presentation；没有 damage 就不提交（R-RENDER-4） |
| M1-5 | dmabuf 和 syncobj | 03 §1；04 §7.3 | linux-dmabuf v4 和 feedback；drm-syncobj（设备支持时）；`debug.linear_buffers` |
| M1-6 | libinput | 05 §1、§2 | 键盘、指针、触摸、开关；设备热插拔；`InputDevices` |
| M1-7 | 触摸坐标映射 | 05 §7 | 映射到内置输出（虚拟机上就是唯一的输出），各种变换下都正确 |
| M1-8 | VT 切换 | 04 §7.3 | 暂停和恢复 |
| M1-9 | 输出热插拔和电源 | 04 §7.3 | 连接器增删对应输出实体的增删；`SetOutputPower`（`clear()`），给 M5 用 |
| M1-10 | 虚拟触摸屏 | 11 §3 | `uinput-touch` |
| M1-11 | 完整的 aarch64 交叉编译 | 本文 §2.2 | `nekoland` 本体也能交叉编译通过，CI 的 aarch64 job 改成全量 |

验收（在虚拟机控制台上）：

- `nekoland --backend tty` 通过 seatd 启动，在 `weston-terminal` 里能用键盘输入。
- 用 `uinput-touch` 点按，事件落到 `toplevel` 测试客户端上，看客户端日志确认。
- 画面静止时，`perf trace` 里看不到 DRM ioctl，也看不到其他系统调用（R-RENDER-4）。
- 切到别的 VT 再切回来，画面恢复。
- aarch64 构建通过。

### M2 窗口模型与手势

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M2-1 | 完整的舞台 | 06 §1–§3 | Canvas / Single / Split / Overview 的数据和转换。纯逻辑，单元测试覆盖 06 §3 表里的每一行 |
| M2-2 | 触点归属 | 05 §3 | `touch_owner`；归合成器的触点写成 `OwnedTouch` |
| M2-3 | 手势识别 | 05 §4 | 速度估计、底边手势、顶边手势；阈值放进配置；边界测试 |
| M2-4 | 动画 | 06 §9；04 §4 | 弹簧、`FrameClock`、`Visual`；交互结束后接动画 |
| M2-5 | 事务 | 06 §5 | commit blocker 和截止时间。用 `toplevel` 客户端的“不响应”模式测截止时间 |
| M2-6 | 分屏 | 06 §3、§4 | 分隔条、比例吸附、尺寸检查、横竖屏 |
| M2-7 | 子对话框和 popup | 06 §4；03 §2.2 | 居中、modal 压暗、popup 约束和 grab |
| M2-8 | layer-shell 和工作区 | 06 §4；03 §2.4 | `LayerMap`、独占区域、键盘交互 |
| M2-9 | 焦点和激活 | 06 §7 | 焦点优先级；xdg-activation |
| M2-10 | 后台窗口 | 06 §8 | suspended，并停发帧回调；用 `animated` 客户端验证 |
| M2-11 | 旋转 | 06 §6 | IPC `rotate`；快照动画；触摸映射同步切换 |
| M2-12 | 分数缩放 | 10 §1 | 移植 niri 的 `guess_monitor_scale`，文件头注明出处（spec README 的授权约定）；fractional-scale 的首选缩放 |
| M2-13 | 其余 M2 阶段的协议 | 03 §1 | 表里阶段为 M2 的协议；R-PROTO-1 的权限过滤 |
| M2-14 | 快捷键和光标 | 05 §5、§6 | `[bindings]`；光标的显示规则；触控板手势 |
| M2-15 | 配置热重载 | 10 §2 | inotify、事件合并、逐段生效 |
| M2-16 | update 开销基准 | 02 §7 | `cargo bench -p nekoland-shell`，接入 CI |

验收：

- 用 IPC 注入的触摸脚本走完以下流程：三指平移画布、底边停顿上滑进入多任务视图、横滑切换应用、从多任务视图进入分屏、拖动分隔条、顶边下拉（这时快捷设置还是空面板）。每一步的舞台状态和截图都符合预期。
- 旋转：两个窗口分屏时执行 `rotate 90`，在事务完成前后各截一帧，不能出现“一个窗口已经是新尺寸、另一个还是旧尺寸”的画面。
- 动画结束后，唤醒测试仍然通过。

### M3 内置界面框架、画布、多任务视图

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M3-1 | loader 线程 | 01 §1 | 加载字体、解码壁纸和内置图标的异步队列 |
| M3-2 | 节点模型 | 07 §1.1 | 各个组件、`ChildOf`、命中测试 |
| M3-3 | 绘制 | 07 §1.2；04 §2、§10 | SDF shader；文字排版和光栅化；图标；缓存和上限；满足 R-UI-1 |
| M3-4 | 画布 | 07 §2 | 壁纸层、浮动窗口、三指平移视口（不再有应用网格或主屏） |
| M3-5 | 多任务视图 | 07 §5 | 卡片、图标、标题、交互 |
| M3-6 | 壁纸和主题 | 10 §1 | `ui.*` 各项 |
| M3-7 | OSD 和电源菜单的框架 | 07 §6、§7 | 先用注入的电源键触发 |

验收：

- 画布和多任务视图的 golden 截图。
- 通过 IPC 启动 `weston-terminal`。窗口出现后保持 `Canvas`、浮动并置顶。
- 停在画布时唤醒测试通过；纹理缓存不超过上限。

### M4 屏幕键盘与中文

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M4-1 | 布局 | 08 §1、§2 | 布局文件格式、默认布局、content purpose 的处理 |
| M4-2 | 键盘界面和触摸 | 08 §3 | 按下、滑动、抬起、长按候选字符、Shift、下滑收起 |
| M4-3 | 协议 | 03 §1 | text-input-v3、input-method-v2、virtual-keyboard-v1 |
| M4-4 | 输出路径 | 08 §4 | 合成器充当输入法、按键反查表、内置文本框 |
| M4-5 | 弹出和收起 | 08 §5 | 自动、手动、物理键盘判定、状态栏的键盘按钮 |
| M4-6 | 让出空间 | 08 §5 | 缩小应用（走事务）和覆盖两种模式 |
| M4-7 | D-Bus 方案评估与接入 | 01 §1；09 §1 | 先试把 zbus 6 的 `Runtime` trait 接到 calloop 上；不行就用单独的 `dbus` 线程跑 zbus 默认运行时，并把它额外建的线程列进 R-THREAD-1。用唤醒测试验证，再接会话总线（fcitx5 要用） |
| M4-8 | fcitx5 | 08 §6 | 模式切换、`VirtualKeyboard1` 服务、调用 `Backend1` 和 `Controller1`、候选栏 |
| M4-9 | 测试 | 11 §3 | `text-input` 客户端；注入点按后断言提交的文字 |

验收：

- 注入点按键盘上的 `h e l l o`，`text-input` 客户端收到 `"hello"`。
- 在不支持 text-input 的 `weston-terminal` 里，用屏幕键盘输入 `ls` 和回车，走的是按键路径。
- 在虚拟机上装 fcitx5 和 fcitx5-chinese-addons，手动测试：输入 `nihao`，候选栏出现“你好”，点击后提交到 text-input 客户端和 GTK 4.18.6 的 `Gtk.Entry`；证据在 `/tmp/neko-gtk4/`，包括 `entry-report.jsonl`、`nihao.png` 和 `committed.png`。
- 在 purpose 为 Password 的输入框里输入的内容不经过 fcitx5，日志里也没有。

### M5 状态栏、快捷设置、电源与系统服务

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M5-1 | 系统总线 | 09 §1 | 按 M4-7 定下的方案接入系统总线；R-SYS-1 要求的订阅开关 |
| M5-2 | 模拟服务 | 11 §4 | `dbus-mock`：UPower、NetworkManager、BlueZ、iio-sensor-proxy、logind 的一部分接口 |
| M5-3 | 状态栏 | 07 §3 | 时钟、各个图标、全屏时的隐藏和临时露出 |
| M5-4 | 快捷设置 | 07 §4 | 磁贴、滑块、网络子页面、密码输入、电源行 |
| M5-5 | 亮度、音量、OSD | 09 §3；07 §6 | logind 或 sysfs；wpctl |
| M5-6 | 电源状态机 | 09 §4 | 调暗、熄屏、挂起前的准备、电源键、idle-inhibit、ext-idle-notify |
| M5-7 | 锁屏 | 09 §5；04 R-RENDER-1 | ext-session-lock；外部锁屏程序；锁屏程序崩溃时的处理 |
| M5-8 | 自动旋转和平板模式 | 09 §6 | 传感器的申请和释放；旋转锁定 |
| M5-9 | 会话环境和 autostart | 09 §7 | import-environment；autostart |

验收：

- 在模拟服务上改电量、开关 Wi-Fi，状态栏和快捷设置的截图跟着变。
- 熄屏后的唤醒测试：60 秒内所有线程都零唤醒（R-POWER-1）。
- 锁屏：装上 gtklock，锁定后只显示锁屏内容；用屏幕键盘输入密码能解锁。
- 锁定和 OSK 输入已在 gtklock 4.0.0 上验证；为测试 Unlock 状态切换临时使用
  `pam_permit`，随后恢复系统 PAM 配置。640×480 下 gtklock 的最小宽度
  653 px 与输出冲突，1280×800 正常。
- 模拟传感器发出方向变化时触发旋转；开着旋转锁定时不触发。

### M6 XWayland、截图录屏、手写笔、外接显示器、通知

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| M6-1 | satellite 按需启动 | 09 §8 | 探测、锁文件和 socket、启动、退出后重新监听 |
| M6-2 | 截图和录屏协议 | 03 §1；04 §8 | image-copy-capture、image-capture-source。portal 怎么选，届时另做调研 |
| M6-3 | 手写笔 | 05 §8 | tablet-v2；笔在内置界面上当触摸用 |
| M6-4 | 外接显示器 | 06 §10 | 每个输出一个舞台；热插拔；`move-window` |
| M6-5 | 通知 | 07 §8 | `org.freedesktop.Notifications`、横幅、列表、勿扰 |

验收：

- 合成器启动后、打开第一个 X11 应用之前，没有 satellite 和 Xwayland 进程。打开 `xterm` 后正常显示，注入的触摸能操作它。
- 截图工具能通过 image-copy-capture 截屏。grim 1.5.0 已验证；Debian 13
  仓库的 grim 1.4.0 只支持 wlr-screencopy，不能用于这项验收。

### D 真机适配

有设备以后随时插入，不必等 M6 完成。

1. 准备设备：一台 Panfrost 平板，装一个使用主线内核和新版 Mesa 的发行版，不限定具体是哪个。
2. 部署：按本文 §2.2 交叉编译，`scp` 到设备上，在 TTY 里通过 seatd 或 logind 运行 `nekoland --backend tty`。
3. 按顺序检查：画面能出来；触摸位置对；旋转对；空闲零唤醒；熄屏零唤醒；挂起和恢复。
4. 出了问题就当场修，先查 research 第 9 节列出的已知坑。确认是 Mesa 的问题时，报告由人来写（research 第 9 节）。
5. 把真机上的三项数据记进 `docs/metrics.md`，据此定下 spec 11 §5 的真机性能目标。

### U 内置界面重做

依据 spec v0.2 和 [`research/ui-redesign.md`](research/ui-redesign.md)。按编号顺序做，U0 做完再开始 U1。

**整个阶段的规则：**

- **不留两套并存的功能。** 每个任务删掉它替换掉的那部分旧界面。U6 只删剩下的框架：节点模型和 cosmic-text。
- **入口先于功能时不放占位。** 菜单项、状态项指向的功能还没做，就先不显示，等对应的任务再加。例外：U2-1 之前，顶栏的控制中心按钮和时间都打开旧的快捷设置面板（旧的通知列表也在里面），顶边下滑照旧。
- **配置跟着任务走。** 每个任务只加、改自己用到的配置项和绑定，`tests/config/default.toml` 在同一个提交里一起改。10 §1 写的是全部做完以后的样子。
- **旧测试跟着任务改写。** 被替换的功能，它的测试在同一个任务里改写；画面变了，golden 截图也在同一个提交里更新（11）。下面每一步都列出了已知会受影响的测试。
- **每一步结束时**：跑全部测试和唤醒测试；在平板上部署一次，检查四件事：
  - 用 `nekoland msg screenshot` 截图，看 1.5 倍缩放下文字清不清楚；
  - 用手指把这一步新加的控件都点一遍；
  - 记下 `stats` 里界面块的重画耗时；
  - 静止时的唤醒情况。

#### U0 修 bug 和整理代码

2026-12-02 review 时发现：`state.rs`（3149 行，`Nekoland` 有 85 个字段）和 `bridge/mod.rs`（6600 行）职责混杂，好几个 bug 都出在这里。U1 还要往这两个文件里加大量代码，所以先整理。

同一天的第二次 review 又发现：bin 绕开 shell 直接改 World，共 581 处。bevy 的调度、Message 和 `Changed` 基本没用上：02 里的 `OwnedTouch`、`BridgeSet` 都没实现，排版和 configure 靠 bin 手动调用。所以 spec 改成 World 归 shell 私有，bin 只能拿到 `&World`，写只能走 `Shell` 的接口（01 R-CRATE-2、02 §6），由 U0-10 到 U0-14 迁过去。U1 的界面代码有几处偏离 07 §2.9，也在这里改正（U0-13）。

- 先修 bug（U0-1 到 U0-4），再整理（U0-5 到 U0-9）。整理的提交只搬代码、不改行为；修 bug 的提交带测试。
- U0-10 到 U0-14 是第二次 review 后补的，按编号做完再继续 U2。U0-14 会改变排版和 configure 的时机，要带测试。
- U0 结束时部署到平板一次，顺带部署熄屏 `clear()` 的修复（D），并在平板上确认 U0-1 修好以后动画是逐帧推进的。

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U0-1 | 统一时间基准 | README（时间）；01 §5；04 §4、§5 | 现在合成器自己的时间从进程启动算起，DRM 的 VBlank 时间却是从开机算起的 `CLOCK_MONOTONIC`。两者混用后，平板上动画第一帧就会被推到终点。改成：真实时钟下 `clock_now()` 返回绝对的 `CLOCK_MONOTONIC`；VBlank 时间、presentation 反馈、`FrameClock`、动画起点都用它。headless 的 VBlank 时间也用同一套，不从 0 开始，这样测试能发现这类问题。去掉 4 处重复的 `match self.clock_kind`。测试：给一个远早于进程启动的起始时间，断言动画是逐帧推进的 |
| U0-2 | VBlank 出错不再卡死 | 04 §3 | `frame_submitted()` 出错时，现在会直接返回，重画状态停在“等待 VBlank”，这个输出从此不再刷新。改成：打日志，但照样推进重画状态，并重新请求一次重画。单元测试覆盖这条出错路径 |
| U0-3 | 活动通知每轮最多一次 | 01 §5 | 现在每个输入事件都调用 `power::activity`（会重设 Idle timer）和 `notify_activity`。改成：输入事件只记“本轮有活动”，由 `after_dispatch` 统一处理一次；Idle timer 到点时，先看 `last_activity`，再按剩余时间重设，不跟着输入重设。测试：连续注入触摸，`stats` 里的 timer 注册次数不变 |
| U0-4 | wpctl 不阻塞 D-Bus 线程 | 01 §1；09 §3 | `refresh_volume` 和 `run_wpctl` 在 `dbus` 线程上同步执行 wpctl，执行期间 fcitx5 的候选词也会停住。改到单独的线程，或者异步等待子进程，并设超时 |
| U0-5 | 拆 `state.rs` | 01 R-CRATE-2；02 | `Nekoland` 只留 Wayland 和 smithay 的句柄、后端、`App`、`TimerService`。其余按子系统收进各自的结构体和文件：IPC 和调试（`handle_command`、`dump_world`、`stats`）；输入（libinput、触摸、按键、手写笔）；输出（DRM、udev、重画状态、VBlank）；电源和锁屏；fcitx；界面渲染（按界面块实体统一管理，不给单个界面块开字段）。`new()` 拆成各子系统的初始化函数；timer 防抖参数由字符串改成 `Debounce` 枚举 |
| U0-6 | 拆 `bridge/mod.rs` | 01 R-CRATE-2 | 每个协议或子系统一个文件。`state.rs` 里直接读写 World 的地方（目前 39 处）挪进 bridge |
| U0-7 | 策略搬回 shell | 01 R-CRATE-1；02；05 §5；09 §4 | 电源键长按、单独按 Super 的判定、平板模式和合盖，以及 OSD、通知气泡、顶栏露出到点收起，都改成 shell 收到 Message 或 `TimerFired` 后自己处理，并补单元测试。bin 的 `handle_due_timers` 只留后端自己的 timer：VBlank、事务截止、配置防抖。这样也去掉了现在“bin 先改了 shell 的资源，再发一次 `TimerFired`”的重复处理 |
| U0-8 | 对齐已经开始的 U1 代码 | 01 R-CRATE-3；07 §2.9 | 现在 `Density`、`SurfaceKind` 在 `nekoland-ui` 里，要挪到 shell；`TopBarAction` 并入 shell 的 `UiAction`；`Nekoland` 上的 `ui_top_bar_*`、`ui_renderer` 等字段，收进 U0-5 的界面渲染子系统，按界面块实体管理 |
| U0-9 | 删掉应用特判 | 本文 §5 | 删掉 `bridge/app.rs` 的 `root_chromium_argv`、它在 `apply_ops` 里的调用和对应的测试 |
| U0-10 | `Shell` 接口 | 01 R-CRATE-2、§3、§4；02 §6 | 在 `nekoland-shell` 里加 `Shell`，把 `App` 收进去。提供 `world()`、`send()`、`update(&FrameInput, &mut UpdateOutput)` 和 02 §6 表里的方法；`PendingOps` 改由 `UpdateOutput.ops` 交出。bin 自己的组件（`OutputHandle`、`ToplevelWrap`、`RedrawState`、`LastConfigured` 等）挪出 World，放进按 Entity 索引的 `Handles`。过渡期保留标了 `#[deprecated]` 的 `world_mut()` 和 `app_mut()`，让还没迁的代码能编译（`app_mut()` 现在只标了 `#[doc(hidden)]`，新增调用不会有警告，要改成 `#[deprecated]`）；两者在 `crates/nekoland/src` 里出现的行数（命令见 `.agents/skills/nekoland-bevy-ecs/SKILL.md` §8）记进 `docs/metrics.md`，之后每个任务结束时记一次，只减不增 |
| U0-11 | 协议和系统事件改走 `Shell` 接口 | 01 R-STATE-1；02 §3、§6；03 §2 | handler 改用 `spawn_*`、`despawn`、`sync_*` 和 `initial_configure`。设备增删、触摸屏映射、D-Bus 状态、锁屏状态、fcitx、配置重载、应用列表，都改成 bridge 发 Message，由 shell 的 `IngestSet` 写进资源 |
| U0-12 | 手势和内置界面的输入搬进 shell | 02 §4.1；05 §1、§3、§4；08 §3 | 实现 `OwnedTouch`、`OwnedPointer`、`UiActionMsg`。bin 的 `TouchGestures` 只留三件事：按下时用 `Shell::touch_owner` 判定归属；归客户端的触点当场转发；把触点转换成 egui 事件。其余状态（底边、顶边、分隔条、画布平移、窗口拖动、触控板、屏幕键盘的拖动和多点触摸、滚动）挪进 shell 的 `Gestures`，由 `PolicySet::Input` 的 system 推进。每个识别器用合成的触点序列做单元测试。`UiAction` 改由 shell 的 system 处理，删掉 bin 的 `perform_ui_action` 里直接改 shell 资源的代码；顶栏菜单的切换顺序（`top_bar_menu_order`）也挪进 shell |
| U0-13 | 界面代码对齐 07 §2.9 | 01 R-CRATE-3；07 §2.1、§2.9 | 改正 U1 里偏离分层的地方：`UiSurface` 由 shell 的 system 生成和销毁，`density`、`opened_by` 由 shell 填；bin 的界面块运行时改成一张按 `UiSurface` 实体索引的表，刷新和输入路由各只有一份，不再按种类分 `top_bars`、`control_centers`；egui `Context` 每个输出一个，由 bin 持有，`nekoland-ui` 只提供 `fn xxx(ui, &View, &mut UiOutput)`，不持有 Context、事件队列和时间；View 派生 `Hash` 和 `PartialEq`，bin 比较 View 决定重画，删掉手写的 `*_signature`；顶栏高度、菜单行高、标题栏高度只在 shell 定义，删掉 ui 的 `Metrics` 里的那份和 bin 里 4 处自己算的地方；顶栏菜单改成独立的弹出层，按 07 §2.9 回写矩形，U2-2 的 Wi-Fi 菜单、U3-3 的窗口菜单都要用。顺带修好控制中心的三个问题：输入坐标没换成面板内的坐标；y 位置；`UiRepaint` 的键没用界面块实体。egui 缩放改照 07 §2.2：各块在 `RawInput.viewports` 里填 `native_pixels_per_point`，`zoom_factor` 保持 1.0；删掉 `ui_output.rs` 里调 `set_pixels_per_point`、拿 `ctx.pixels_per_point()` 回填 native 值的写法。现在的写法有两个问题：一是缩放一变（包括启动后第一次设缩放），之后跑的第一块的 `screen_rect` 会被 egui 按新旧比例改掉，那一帧排版不对；二是它能用，全靠 `ViewportId::ROOT` 从来没跑过。测试：同一块先按 1.0、再按 1.5 各跑一帧，断言换缩放后的第一帧排版尺寸就是对的。egui_glow 的 Painter 改成每个输出一个，和 Context 对应（07 §2.2）。现在每个界面块各建一个（`ui_runtime.rs` 里的 `UiRenderer::new`），而 egui 的纹理增量只交给当时在跑的那一块，所以后打开的块拿不到字形图集，也拿不到别的块先用过的字形和图标。改完后界面块只留自己的 `GlesTexture`。测试：同一个输出上先画顶栏，再依次打开控制中心和一个菜单，截图里每块的文字都完整 |
| U0-14 | configure 和重画改由 `UpdateOutput` 驱动 | 02 §1、§6；04 §3；06 §5 | `ExportSet` 填 `configures`、`outputs`、`redraw`，bin 在 `apply_update()` 里照着做。删掉 `configure_all`（现在 22 处调用）和 bin 直接调 `nekoland_shell::layout::*` 的地方（34 处）；`queue_redraw`（106 处）只留给后端自己的原因：客户端提交、光标、VBlank。`stats` 加上每轮的排版次数。最后删掉 `world_mut()` |
| U0-15 | 先让计量能数出问题 | 01 R-LOOP-*；02 §6 R-ECS-6 | ① `LayoutStats` 每跑一次排版就加一，不管结果变没变；清零放到每轮主循环开头，不放在 `update()` 开头（现在 `relayout()`、`dispatch()` 多跑的排版会被 `update()` 清掉）。`stats` 再加 `schedule_runs`：本轮 `app.update()` 跑了几次。② `nekoland-shell` 加单元测试 `shell_write_api`：列出 `Shell` 上所有带 `&mut self` 的 `pub fn`，和测试里的白名单比对，多一个就失败。白名单先放现有的全部，之后每个任务只删不加；要加先改 02 §6。③ 改完先在现有代码上一次注入 20 个触摸 move，把 `schedule_runs` 和排版次数记进 `docs/metrics.md`，确认大于 1，证明计数器数得到问题。之后每个任务结束时记四个数：白名单长度、bin 里 `relayout()` 和 `dispatch()` 的调用数、`queue_redraw` 的调用数、触摸流下每轮最大的 `schedule_runs`，只减不增 |
| U0-16 | 修分屏配对和尺寸检查 | 06 §3 | `bridge/gesture.rs` 的 `split_window` 按 `Stacking` 升序取第一个，挑中的是最底下的窗口；改成 06 §3 的“MRU 里它后面最近的窗口”。`Shell::split` 和 `Stage::split` 都没做 `max(最小尺寸, 320 px)` 的检查，补上：不满足就拒绝、弹回原状，拖动时也不出预览框。测试：从下到上 A、B、C，把 C 拖到左边缘，和 B 分屏；B 的最小宽度超过半屏时拒绝 |
| U0-17 | 修标题栏错位 | 07 §3.2；04 §9 | 窗口内容按 `LayoutRect` 加 `Visual.offset` 画，`Visual.scale` 用 `RescaleRenderElement`，再乘 `alpha`；标题栏只按 `UiSurface.rect`（`LayoutRect` 的拷贝）画，这三样都没用，所以打开、切换、底边跟手这些动画期间两者分开。另外三处：所有标题栏在所有窗口之后统一入列（`bridge/render.rs` 的 `elements.extend(chrome)`），后面窗口的标题栏压在前面窗口上；标题栏坐标用 `round()`，窗口内容用 `as i32` 截断，1.5 倍下差 1 px；缩放原点取的是内容左上角加外框半尺寸，偏了一个标题栏高度。改成：标题栏和窗口内容在同一处生成，用同一个变换（offset、scale、alpha，原点取外框中心，同一个取整函数），紧跟在自己窗口的内容后面入列。测试：打开动画中途截图，标题栏下沿紧贴内容上沿；两个重叠窗口，后面那个的标题栏被前面的窗口挡住；1.5 倍、窗口 y 为小数时两者之间没有缝。`title_bar_matches_the_window_rect_while_the_open_animation_settles` 里比较 dump 中两个矩形的断言删掉：两者都来自 `LayoutRect`，永远相等 |
| U0-18 | 首次提交前不发 configure | 03 §2.1；02 §6 | `protocols.rs` 的 `XdgDecorationHandler` 四个回调都直接调 `send_pending_configure()`。`decoration_mode` 和当前状态不同，smithay 会立即发送，客户端在首次提交前就收到一个 0×0 的 configure。改成只写 pending 状态，首次 configure 之前不发；之后的 configure 走 `UpdateOutput.configures`。测试：testclient 加一个参数，在首次提交前创建装饰对象，断言它收到的第一个 configure 就带 03 §2.1 的尺寸 |
| U0-19 | 手势搬进 shell（重做 U0-12） | 02 §4.1；05 §1、§3、§4 | U0-12 没做完：`bridge/touch.rs`（1811 行）和 `bridge/gesture.rs` 里还有边缘手势、底边、分隔条、滚动、滑块、标题栏拖动、贴边预览、分屏、前台动画的判定；`touch.rs` 的 `compositor_owns_touch` 在 `Shell::touch_owner` 之后又自己判一次归属。按 U0-12 原来的写法做完：归属只在 `touch_owner` 里判；归合成器的触点发 `OwnedTouch`，指针发 `OwnedPointer`；识别器在 shell 的 `Gestures` 里，每个都有合成触点序列的单元测试。bin 现在调的 `snap_window`、`set_snap_preview`、`split`、`pan_canvas`、`set_visual_follow`、`stage_action` 等从 `Shell` 删掉，白名单同步减。做法按 02 R-ECS-7 到 R-ECS-10，见 `.agents/skills/nekoland-bevy-ecs/SKILL.md` §9：识别器是普通 Rust 类型；`PolicySet::Input` 只产出内部的 `StageCmd`；舞台转换放进 `PolicySet::Stage` 的 system（现在这个 set 是空的）；新的 Message 和资源先写进 spec 02 |
| U0-20 | 系统事件和 `UiAction` 改走 Message（补 U0-11、U0-12） | 02 §4.1、§6；07 §2.9 | 音量、亮度、蓝牙、网络、电源、旋转、通知这些 `set_*`、`toggle_*` 改成 `SystemMsg`；界面块的动作改成发 `UiActionMsg`，由 shell 的 system 处理，删掉 `set_menu`、`set_control_center`、`set_power_menu`、`set_control_page`、`osk_*` 这类方法。`bridge/ui_actions.rs` 只留把 egui 输出换成 `UiActionMsg` 的部分。`SystemMsg` 在 `IngestSet` 里写进资源（值没变不写），`PolicySet::System` 靠 `Changed` 响应；`policy.rs` 里 `handle_messages` 这种读进所有 Message、用大 `match` 分发的 system，按 R-ECS-8 拆开。命令按 2026-12-04 改过的 02 §4.1 写：`StageCmd`、`SystemCmd`（只放要产出 `Op` 的）、`OskCmd`；内置界面自己的状态由处理 `UiActionMsg` 的 system 直接改资源。bin 只发报告事实的 Message（R-ECS-11），不发 `Split`、`ShowOsd`、`RevealStatusBar` 这类命令 |
| U0-21 | 去掉 `relayout()` 和 `dispatch()`（重做 U0-14） | 02 §1、§6；04 §3；06 §5 | 两个方法从 `Shell` 删掉。排版只在 shell 的调度里跑，configure 只从 `UpdateOutput.configures` 发；要当场给答案的只有 02 §6 表里的查询（`touch_owner`、`initial_configure`、`popup_constraint`）。`queue_redraw` 只留客户端提交、光标、VBlank 三种原因。排版、焦点、动画、导出现在是 `fn(&mut World)`（共 23 个），改成参数带类型的 system，由 `Changed` 驱动（R-ECS-7、R-ECS-9）；`BridgeSet` 改名 `ExportSet`，和 02 §1 一致。最后在 `nekoland-shell` 打开 `clippy::too_many_lines`。做完以后白名单等于 02 §6 的表 |
| U0-22 | 拆开 `Gestures`（补 U0-19） | 02 §2.1、§3；05 §3 | U0-19 把 bin 的 `TouchGestures` 原样搬成了 shell 的资源 `Gestures`（`policy/mod.rs`，13 个字段）。底边、顶边、右边、画布、分隔条、窗口拖动、四指手势都只有一份，两个输出不能各自做手势；`window_drag`、`divider`、`last_title_click` 存着窗口的 Entity，窗口关掉以后没有清理；6 个 system 都拿 `ResMut<Gestures>`；`active` 把 `OwnedTouch` 又存了一份；spec 里登记的 `GestureRecognizers` 代码里不存在。改成 02 §2.1 的 `OutputGesture`（每个输出一个枚举组件，每种手势一个 system，只处理自己的分支）和 §3 的 `PointerGestures`；屏幕键盘的拖动和多点触摸并进 `Osk`；界面块里的滚动、滑块、通知右滑挂在界面块实体上；删掉 `Gestures`。测试：两个输出同时做底边手势，互不影响；拖动标题栏时关闭这个窗口，手势复位、不 panic；同一个输出上拖动途中按下第二个触点，第二个触点被忽略 |
| U0-23 | 协议和输出事件收口（补 U0-11） | 02 §4.1、§6 R-ECS-6、R-ECS-11；03 §2 | U0-11 也只做到了改名，`Shell` 上还有约 22 个协议和输出相关的写方法。按下面改：<br>• `map_window`、`unmap_window`、`tick_commit`、`set_unmapped` → `sync_window`，加上 `ClientMsg::Mapped` / `Unmapped`；<br>• `set_modal` → `ClientMsg::Modal`；<br>• `set_output_mode`、`set_output_transform`、`set_output_position`、`set_exclusive_zones`、`sync_exclusive_zone`、`sync_output_assignment` → 并进 `sync_output` / `sync_layer`；<br>• `set_work_area` 删掉，工作区由排版算；<br>• `despawn_output` → `despawn`；<br>• `sync_fullscreen_request`、`set_window_fullscreen` → `ClientMsg::FullscreenRequest`；<br>• `add_touchscreen`、`apply_config` → `SystemMsg::InputDevice`、`SystemMsg::ConfigReloaded`；<br>• `set_keyboard_focus`、`set_suspended_windows`、`remove_from_stage` 由 shell 的 system 根据事件自己决定；<br>• `reassign_window_output` → `StageCmd::MoveToOutput`；<br>• 事务的结束由 bin 发 `ClientMsg::TransactionFinished`，事务的开始由 shell 决定。<br>02 §4.1 里还没接上的 Message（`ActivateRequest`、`LayerMapped`、`VolumeKey`、`Orientation`、`PrepareForSleep`、`SessionActive`、`TextInput`、`Fcitx`、`Lock` 等）在这个任务里接上，不从 spec 里删 |
| U0-24 | 计时器归还 bin | 01 §5；02 §5、§6 | `TimerService` 现在在 `Shell` 里面，VBlank、事务截止、配置防抖这些后端计时器先存进 shell 再取回来（`drain_backend_timers`）。按 01 §5、02 §6 改：`TimerService` 放回 `Nekoland`；shell 只通过 `UpdateOutput.ops` 交出 `Op::ArmTimer` / `Op::DisarmTimer`；到点后 bin `send(TimerFired)`；时间只走 `FrameInput.now`。删掉 `Shell` 的 `timer_mut`、`arm_timer`、`arm_timer_at`、`fire_due_timers`、`take_due_timers`、`deliver_timer`、`drain_backend_timers`、`set_clock_now`、`advance_clock`、`set_next_present`。屏幕键盘状态由 bin 读出，经 `Shell::new` 的参数传进来，保存走 `OskOp::SaveState`（08），删掉 `load_osk_state`、`save_osk_state` 和 shell 里的文件读写。shell 的测试改成直接 `send(TimerFired)`。唤醒测试照常通过 |
| U0-25 | 归属和按键只报事实（补 U0-19、U0-20） | 02 §4.1、§6 R-ECS-11；05 §3、§5、§6；07 §2.3、§2.9 | U0-19、U0-20 之后，bin 还在读 World、自己判断，再把结果包成 `UiActionMsg` 发进去。逐项改：<br>• **触点归属**：`bridge/touch.rs` 的 `touch_down` 调完 `touch_owner`，又自己判电源对话框、锁屏、`in_system_gesture_zone`、界面块命中；`touch_down_multi` 自己数触点决定多指接管。原因是 `TouchOwner` 只有 `Client`、`Compositor` 两种，bin 不知道该交给哪块 egui。改成 02 §4.1 的枚举，`touch_owner` 多带一个 `pressed` 参数，bin 只按返回值路由。指针按下用 `pointer_owner`，删掉 `is_draggable_title_bar`、`pointer_gesture_active`。<br>• **概览卡片**：`touch.rs` 里写死了上滑 30% 关闭、移动 ≤10 px 算点按、拖到 15%/85% 分屏、`dy < -24`；`overview_card_to_split` 还自己选左右和比例，并调 `transaction::finish`。改成：窗口列表归 `TouchOwner::Stage`，用 `OutputGesture::Thumbnail` 在 shell 里识别，按 shell 算的缩略图矩形判断（07 §2.9“几何敏感的界面”），阈值按 07 窗口列表一节。<br>• **按键**：`bridge/input.rs` 的 `process_internal_escape`、`dismiss_internal_panels`、`handle_internal_key`、`handle_power_menu_key`、`dismiss_shell_panels` 读 shell 的资源决定先关哪块、焦点怎么移。改成调 `key_owner`：返回 `Ui(e)` 就交给那块的 egui，Esc、方向键、回车由 egui 产出 `UiAction`；返回 `Switcher` 就写 `KeyPress`，删掉 bin 直接发的 `SwitcherMsg`。<br>• **系统键**：亮度键（`adjust_brightness`）在 bin 里算新值、写 `power.backlight_base`、直接发 D-Bus；静音键假装成 `UiAction::ToggleMute`。改成 `SystemMsg::BrightnessKey`、`MuteKey`，和 `VolumeKey` 一样由 shell 产出 `Op`。<br>• **顶边停留**：`pointer_top_edge_dwell` 在 bin 里判全屏和阈值，自己 arm 500 ms 的计时器，状态存在 `top_edge_dwell_armed`。改成每次移动写 `PointerAt`，由 shell 判断并发 `Op::ArmTimer` / `DisarmTimer`。<br>做完以后，bin 里的 `TouchGestures` 只剩 `forwarded`（哪些触点转发给了客户端）。测试见下面“U0-25 到 U0-28 的验收” |
| U0-26 | 计量改成结构性检查（补 U0-15） | 01 R-LOOP-*；02 §6 | `8ae97c4` 删掉了 `schedule_runs`，没有先提出来。`tests/u0.rs` 的问题：`layout_updates` 在 `update()` 开头清零，一次调度里排版只跑一次，所以断言永远成立；`max_iterations` 算完就丢了；测试名还叫 `show_repeated_scheduling`。<br>`update()` 现在是唯一跑调度的地方，所以不恢复计数器，改成两个扫源码的测试，写法和 `shell_write_api` 一样：<br>• `nekoland-shell` 里 `self.app.update()` 只出现一次，在 `Shell::update` 里；<br>• bin 里 `shell.update(` 只出现一次，在 `after_dispatch` 里。<br>`tests/u0.rs` 改成能失败的断言：拖动以后窗口确实跟着动了；松手、静止以后 `frames.rendered` 不再增加。测试名跟着改。<br>`queue_redraw` 的计数把 `queue_all_outputs()` 也算上。剩下的每一处，在 `docs/metrics.md` 里写明属于客户端提交、光标、VBlank 中的哪一种；都不是的，改走 `ExportSet::Damage`，或者写明为什么属于后端事实。`AGENTS.md` §4 的度量已经同步改了 |
| U0-27 | tty 后端补估算 VBlank 的 timer（修 bug） | 04 §3；11 R-TEST-2 | `bridge/render.rs:1078` 只在 headless 后端注册 `EstimatedVBlank` timer。tty 上一帧没有 damage、又有客户端在等帧回调时，输出停在 `WaitingForEstimatedVBlank`，没有 timer 来收尾。受影响的是被挡住的窗口、画布视口外的窗口、提交了相同内容的客户端：它们靠帧回调驱动，要等到下一次有 damage 的重画才会动。测试都跑在 headless 上，所以没抓到。<br>照 04 §3 改，和后端无关：<br>• 注册 timer，状态里带上 `TimerKey`；<br>• `…AndQueued` 渲染时、熄屏、VT 切走、输出移除时取消 timer。<br>测试：<br>• 把渲染后的状态转换抽成纯函数，参数里没有后端；单元测试覆盖 04 §3 表的每一行；<br>• headless 集成测试：客户端在视口外反复提交相同 buffer，每次都收到帧回调；停止提交后没有多余唤醒 |
| U0-28 | 装饰按协商（补 U3-2） | 03 §2.2、§2.4；02 §2.2、§4.1、§6；05 §3；07 §3.2、§3.4 | 2026-12-04 用户决定装饰和客户端协商。现在代码一律回复 ServerSide：`protocols.rs` 的 `XdgDecorationHandler` 四个回调都写死 `Mode::ServerSide`，`bridge/ops.rs` 的 `apply_configures` 每次 configure 也写死。改法：<br>• bin 在回调里把请求记成 `WantsDecoration`，当场调 `sync_window`，不当场发 configure（U0-18）；<br>• shell 用一个 `Changed<WantsDecoration>` 驱动的 system，按 03 §2.4 的表推出 `Decoration`。排版按它决定扣不扣标题栏高度，标题栏界面块跟着生成或删掉；`Configure` 带上模式，`apply_configures` 照它写 `decoration_mode`；`initial_configure` 按 `Decoration` 算尺寸；<br>• KDE server decoration 也记到同一个 `WantsDecoration` 上；<br>• 自己画装饰的窗口要能用：`handlers.rs:389-412` 的 `move_request`、`resize_request`、`show_window_menu` 现在是空函数，`maximize_request` 没接。按 03 §2.2 改成写 `ClientMsg`。serial 校验通过以后，用 smithay 的 grab 把触点或指针交给合成器，复用拖标题栏和拖缩放判定区的手势 system，不另写一套；<br>• `Decoration::Client` 的窗口，着色器裁四个角（07 §3.4）。<br>测试：<br>• testclient 加 `--decoration none\|client\|server\|unset`，以及调 `move`、`resize`、`set_maximized` 的参数；<br>• 每种请求，在首次提交前发、映射后发，各一个集成测试，断言 configure 里的模式和尺寸，以及 `dump` 里有没有标题栏界面块；<br>• 映射后从 Server 切到 Client：外框不变，客户端尺寸多出标题栏高度，回调里没有直接发 configure；<br>• 销毁装饰对象以后回到 Client；不创建装饰对象的客户端没有标题栏；<br>• 自己画装饰的窗口：用触摸调 `move` 拖到左边缘进入分屏；调 `set_maximized` 最大化；serial 过期的 `move` 被忽略 |

验收：

- 全部测试和唤醒测试通过；新增一个真实时钟的 headless 集成测试，覆盖 timer 注册次数和动画推进。
- `state.rs` 只剩核心结构和主循环；`state.rs` 和 bridge 里没有超过 100 行的函数。`dump_world` 拆成按子系统输出的小函数。
- 平板上：动画逐帧推进；熄屏再亮屏，画面正常。

U0-10 到 U0-14 的验收：

- `nekoland` 里没有 `world_mut()`、`app_mut()` 和 `configure_all`，不直接调 `nekoland_shell::layout::*`；`Nekoland` 上没有 `app` 字段。
- `docs/metrics.md` 里有从 U0-10 起每个任务结束时的过渡接口调用数，逐次减少到 0。
- 连续注入触摸移动时，`stats` 里每轮最多排版一次。
- 每个手势识别器都有单元测试；策略的集成测试只用 `Shell` 的公开接口。
- 控制中心用触摸和指针都能点中按钮；`dump` 的 `ui` 数组里，每个界面块都有自己的实体。
- 全部测试和唤醒测试通过；平板上部署一次，顶栏、菜单、控制中心手指点一遍，记下 `stats` 里界面块的重画耗时。

U0-15 到 U0-21 的验收（2026-12-03 第四次 review 后补。U0-10 到 U0-14 的 grep 都归零了，但办法是把写操作改名成 `Shell` 上的 147 个方法和 `relayout()`、`dispatch()`，所以上面那几条只数调用次数的验收不再作数，以这里为准）：

- 顺序：先做 U0-15 让计量可信，再修 bug（U0-16 到 U0-18），再整理（U0-19 到 U0-21）。U0-22 到 U0-24 是 2026-12-04 补的。做完手上的 U0-20 以后，按 U0-22 → U0-23 → U0-24 → U0-21 的顺序做：U0-21 的验收要求白名单等于 02 §6 的表，前面三个不做完，这一条过不了。`begin_loop_iteration` 和 `schedule_runs` 在 U0-21 删掉 `dispatch()` 以后就没用了，一并删掉；排版次数按每次 `update()` 统计。全部做完之前不开新的功能任务。
- `shell_write_api` 的白名单等于 02 §6 的表；`Shell` 上没有 `relayout`、`dispatch`。
- 一次注入 20 个触摸 move：每轮 `schedule_runs` 为 1，排版最多 1 次。U0-15 时记下的基线必须大于 1，否则说明计数器还是数不到问题。
- `bridge/touch.rs`、`bridge/gesture.rs` 里没有手势状态，也不调 `Shell` 的写方法；`TouchGestures` 只剩 U0-12 列的三件事。
- shell 里没有 `Gestures` 资源；触摸手势的状态只在 `OutputGesture` 里，全局资源里不存跟输出、窗口绑定的状态（02 §3）。
- shell 照 02 R-ECS-7 到 R-ECS-10 用 bevy：
  - `fn …(world: &mut World)` 只剩 02 §1 列出的例外；
  - 02 §1 表里每个 SystemSet 都有 system；
  - 没有输入、也没有动画的一轮 `update()`，排版 0 次（有测试）；
  - `clippy::too_many_lines` 打开后 clippy 通过。
  只把 bin 的代码原样搬进 shell 的一个大 system，不算完成。
- `docs/metrics.md` 里每个任务都记了 U0-15 列的四个数，只减不增。
- 全部测试和唤醒测试通过；平板上部署一次，打开窗口、拖窗口、底边上滑的时候，看标题栏和内容是不是贴在一起。

U0-25 到 U0-28 的验收（2026-12-04 第五次 review 后补，U0-28 是同一天用户对装饰的决定。上面“`schedule_runs` 为 1”那一条由 U0-26 的结构性测试代替；“`touch.rs` 里没有手势状态”那一条以这里为准）：

- 顺序：先做 `spec:` 提交（spec 02 §2.2、§4.1、§6，03 §2.2、§2.4，05 §3、§5、§6，07 §3.2），然后 U0-27 → U0-26 → U0-25 → U0-28。U0-27 是真机 bug，和其他几项没有依赖。U0-28 放在 U0-25 后面，免得在 U0-25 要删的 bin 路由上接 `move_request`。
- 允许的接口：
  - bin 里能产生 `UiActionMsg` 的只有 egui `UiOutput` 的转换那一处（`bridge/ui_actions.rs`）。`perform_ui_action` 这类包装也算：只能从那里调。加一个扫源码的测试，写法和 `shell_write_api` 一样。
  - bin 处理触摸按下只调 `touch_owner`，处理指针按下只调 `pointer_owner`，处理按键（系统键表以外）只调 `key_owner`。在这之前不读 `SessionLock`、`PowerMenu`、`Switcher`、`Launchpad`、`TopBarMenu`、`ControlCenter`、`InternalFocus`、`OutputStage`、`ShellConfig.gestures` 来做判断。
  - bin 不再 arm `TopEdgeDwell`；bin 自己 arm 的 timer 只剩后端的（VBlank、估算 VBlank、事务截止、配置防抖）、egui 的 `UiRepaint`，以及 07 §2.3 的 `LongPress`。
- 测试：
  - `touch_owner` 每种返回值各一个单元测试，测试名带上 05 §3 的行号；
  - 两个输出时，只有同一个输出上的第三个触点才返回 `TakeOver`；
  - Esc 在菜单、控制中心、电源对话框、Launchpad、窗口列表、切换器开着时，以及什么都没开时，各一个集成测试，断言关掉的是哪一块，或者转发给了客户端；
  - 窗口列表的上滑关闭、点按打开、拖到左右边缘分屏，各有一个合成触点序列的 shell 单元测试；
  - 亮度键按下以后，`SystemStatus` 和发出的 `Op::Dbus` 都对；
  - U0-26、U0-27 的测试见各自那一行。
- `docs/metrics.md` 记 `AGENTS.md` §4 的几个数，构造 `UiActionMsg` 的地方数做完 U0-25 应为 1。
- 全部测试和唤醒测试通过。平板上部署一次，检查以下几项：
  - 用手指关窗口列表里的卡片，和把卡片拖到边缘分屏；
  - 外接键盘按 Esc 关菜单；
  - 亮度键调亮度；
  - 全屏应用里，指针在顶边停留，顶栏会露出来；
  - 用 Firefox 或 Chromium 这类自己画装饰的应用：拖它的标题栏移动、拖到边缘分屏、点它的最大化按钮；Qt 应用请求服务端装饰时有合成器标题栏。

#### U1 基础设施和顶栏

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U1-1 | 触摸屏判定和基线 | 05 §2、§7；10 §4 | `InputDevices` 记下每块触摸屏映射到哪个输出；headless 已有 `--output …:touch`（`HeadlessOutput::touch`），把它接到同一个判定上。开工前在平板上量二进制体积和空闲时的 RSS，记进 `docs/metrics.md`，作为 U 阶段的基线 |
| U1-2 | egui 接入 | 01 §2；04 §1、§2、§10；07 §2.1、§2.2、§2.8、§2.9 | `nekoland-ui` crate，按 R-CRATE-3 分层：View 和 `UiOutput` 接口、按 View 比较决定重画、弹出层矩形回写；自建 glow `Context`、离屏纹理、`Flipped180`、复位 `UNPACK_ALIGNMENT`；`UiSurface` 和界面块调度；R-UI-1、R-UI-4（`UiRepaint` timer）；`stats` 加上各界面块的重画次数和耗时；`dump` 的 `ui` 数组；渲染路径改成复用 element 列表，不再每帧克隆 6 份 `UiFrameItem`（R-RENDER-2） |
| U1-3 | 主题、尺寸、字体和图标 | 07 §2.4–§2.6；10 §1 | 深浅两套颜色和 R-UI-6；两套尺寸和 `ui.size`；fontdb 找字体并 mmap 给 egui；Material Symbols；`ui.font`、`ui.accent`、`ui.size` 的新默认值 |
| U1-4 | 输入转换和焦点 | 05 §5、§6；06 §7；07 §2.3；10 §3.2 | 触摸：主触点转成指针，屏幕键盘除外；指针：悬停、右键、滚轮；键盘：Tab、方向键、回车、Esc；长按补发右键；`FocusTarget::Internal` 扩展到弹出层，关闭后还原焦点；`inject pointer button right` |
| U1-5 | 顶栏 | 07 §4；09 R-SYS-1 | 按壁纸亮度选底色和文字颜色；各状态项；时钟；全屏时隐藏，顶边下滑或指针停留（`TopEdgeDwell`）时露出。删掉旧状态栏 |
| U1-6 | 菜单 | 07 §5.1、§5.2、§5.4；08 §6.3 | 菜单框架和菜单栏的跟踪规则。系统菜单这时只有“关于”“锁定屏幕”“睡眠”，其余项在 U2-5、U4 加上；应用菜单；电量菜单；输入法菜单（`FullInputMethodGroupInfo`、`SetCurrentIM`），以及空格键和顶栏要用的输入法名称。窗口菜单在 U3-3 做，Wi-Fi 菜单在 U2-2 做 |

会受影响的测试：m5 `status_bar_uses_bundled_icons_and_updates_clock`、`fullscreen_status_bar_reveals_temporarily`；m3 `canvas_matches_golden`（`canvas.png`）。

#### U2 弹出面板和对话框

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U2-1 | 控制中心 | 05 §4.3；07 §6 | 模块、开关、滑块，Wi-Fi 和蓝牙的详情页；顶边下滑跟手；配置 `panel_open`、`panel_velocity`，取代 `quick_settings_*`。删掉旧快捷设置 |
| U2-2 | Wi-Fi 菜单 | 07 §2.7、§5.4 | 和控制中心的 Wi-Fi 详情页共用同一份控件代码；密码框 |
| U2-3 | 通知 | 05 §4.4；07 §7 | 通知中心：叠起来的卡片、月历；通知气泡：`NotificationHide`、悬停暂停、右滑关闭；右边缘手势和配置 `right_edge`；勿扰。顶栏的时间改为打开通知中心 |
| U2-4 | OSD 和系统提示 | 07 §8 | 右上角的音量、亮度卡片；其余文字提示改用系统提示。删掉旧 OSD |
| U2-5 | 电源 | 07 §5.1、§12 | 电源对话框、确认对话框；系统菜单补上“重新启动…”“关机…”“退出登录…”。删掉旧电源菜单 |

会受影响的测试：m5 里打开快捷设置的测试，比如 `quick_settings_network_page_lists_access_points`、`network_password_uses_osk_and_reaches_network_manager`、`brightness_and_volume_sliders_apply_values`；m3 `long_power_press_opens_menu_framework`；m6 里检查通知横幅和通知列表的测试。

#### U3 窗口装饰和贴边

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U3-1 | 舞台转换 | 06 §3 | 新增的转换：贴边、最大化、还原、拖出、居中、`Super+Shift+←/→`。纯逻辑，单元测试覆盖 06 §3 里新增的每一行 |
| U3-2 | 标题栏和外框 | 03；06 §4；07 §3.2 | 外框 = 标题栏 + 客户端内容，configure 扣掉标题栏高度；按 xdg-decoration 的协商结果判断要不要画；全屏不画；按外框重新核对分屏的最小宽度和子对话框居中。标题栏每个窗口一个界面块（`SurfaceKind::TitleBar`），上面两个角画圆角；View 不含位置，拖窗口、平移画布和动画时只改合成（07 §3.2）。删掉旧的窗口边框节点（shell 的 `spawn_window_chrome` 和 `UiLayer::WindowChrome`）。测试：拖动窗口期间，`stats` 里标题栏的重画次数不增加 |
| U3-3 | 标题栏的交互和窗口菜单 | 05 §4.6；07 §3.2、§3.3、§5.3 | 双击、拖动、贴边预览、拖出；右键或长按打开窗口菜单；顶栏的“窗口”菜单；绑定 `maximize`、`restore`、`snap-left`、`snap-right` |
| U3-4 | 缩放和圆角 | 04 §9；07 §3.4 | 缩放判定区和抓手；圆角纹理 shader（R-RENDER-3）。有合成器标题栏的窗口只裁客户端内容下面的两个角，客户端自己画装饰的裁四个角（07 §3.4）。抓手用所有窗口共用的一张静态纹理，不开 egui 界面块。窗口阴影不做（2026-12-03 决定：平板 GPU 上吃性能） |
| U3-5 | 壁纸 | 07 §2.2、§2.5 | 内置 SVG 壁纸；loader 线程生成模糊版 |

会受影响的测试：m2 里断言窗口尺寸的测试，因为外框改了以后，发给客户端的尺寸会变；`canvas.png`。

#### U4 Launchpad、窗口列表、窗口切换器、多指手势

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U4-1 | 应用列表 | 07 §9.4 | 扫描、过滤、inotify、`launchpad.toml`；按 `ui.icon_theme` 找图标 |
| U4-2 | Launchpad | 05 §4.2、§5；07 §9.1–§9.3；10 §3 | 外观、搜索、翻页、启动、拖动排序、右键菜单、预热；底边上滑；单独按 Super 和 `Super+Space`；系统菜单补上“Launchpad”；IPC `launchpad`；配置 `launchpad_open`、`launchpad_velocity` |
| U4-3 | 窗口列表 | 06 §1、§3、§4；07 §2.9、§10；10 §3 | `Overview` 去掉 `scroll_units`；平铺布局是 shell 里的纯函数，写进 `ThumbnailRect`，单元测试覆盖；缩略图（`RescaleRenderElement` 加圆角）、标题和 ×；上滑关闭、拖到边缘分屏；跟手开合；`Super+W`；系统菜单补上“窗口列表”；IPC `stage canvas`。删掉旧的多任务卡片 |
| U4-4 | 窗口切换器 | 05 §5；07 §11 | `SwitcherShow`、快速按一下、Shift+Tab、Esc；`switcher` 绑定取代 `previous-app` 和 `overview` |
| U4-5 | 多指手势 | 05 §4.5；10 §3.2 | 触摸屏从三指升级到四指；触控板按手指数分流 swipe 事件；`inject pointer swipe-*`；配置 `four_finger_*` |

会受影响的测试：m2 `bottom_edge_swipe_returns_to_canvas_without_reaching_client`（底边上滑现在会打开 Launchpad）、`paused_bottom_swipe_opens_overview`；m3 `overview_matches_golden_and_shows_window_preview`、`overview_card_tap_restores_floating_window`（`overview.png`）。

#### U5 屏幕键盘

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U5-1 | 三种形态 | 08 §1、§2、§5 | 浮动、停靠（`us-wide` 布局）、分离（布局文件的 `split` 字段）；切换形态，记进 `osk.toml`；`resize_apps` 只对停靠形态生效 |
| U5-2 | 改用 egui 画 | 07 §2.3；08 §2、§3 | 触摸仍走屏幕键盘自己的状态机，egui 只画。删掉旧的键盘节点 |

会受影响的测试：m4 里靠 `dump` 找键位的测试。

#### U6 收尾

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| U6-1 | 删掉旧框架 | 01 §2；07 | 删掉节点模型（`UiNode` 等）、节点的 SDF 绘制和 cosmic-text |
| U6-2 | 复测和记录 | 11 §5 | 在平板上复测体积、内存和各界面块的重画耗时，记进 `docs/metrics.md`；按下面的验收逐项检查 |

**验收：**

- 07 §13 表里每一格，至少有一种做法有集成测试：注入触摸、指针、按键或触控板 swipe，再用 `dump` 的 `ui` 数组和截图核对。同一格里的其余做法（多数是快捷键和手势变体），在 shell 的单元测试里覆盖。
- 唤醒测试：顶栏、控制中心、Launchpad、窗口列表各自打开后静止、关闭后静止，主循环都是零迭代，也没有挂着的 `UiRepaint`。
- 平板上（标准沿用 research/ui-redesign.md 第 7 节，用 `stats` 里的界面块耗时）：
  - 控制中心整块重画 ≤ 8 ms，Launchpad 整页 ≤ 12 ms；
  - 开机预热之后，Launchpad 第一次打开的那一帧 ≤ 16.7 ms；
  - 空闲 RSS 比 U1-1 记的基线多不超过 30 MB；
  - 二进制体积比基线多不超过 3 MB。超了就先给 egui 相关的 crate 设 `opt-level = "z"` 再量；还超，就把数字记进 `docs/metrics.md`，由人决定。

**推迟到 Asahi 支持用户的 MacBook Air 以后**（spec 里保留设计）：

- 刘海避让，以及顶栏左侧放不下时把菜单收进系统菜单（07 §4）；`notch` 配置项；
- Apple 键盘的 `XF86LaunchA` / `XF86LaunchB` 绑定和键码核对（05 §5）；
- 在 MacBook 上看紧凑尺寸的实际效果。紧凑尺寸的逻辑在虚拟机上用没有触摸屏的 headless 输出测。

#### C 配置补漏

2026-12-12 配置审计的收尾任务（§0 已记录）。不改变任何默认值，也不和 E、A 阶段抢同样的文件：C-01 到 C-03 只碰 `nekoland-config` 和 `nekoland-ui`，C-04 到 C-06 只碰 bin 的 `bridge/` 和 `state/`。

**先做 `spec:` 提交**（单独提交，经用户确认后）：

- 10 §1：补上 `[virtual_pad]` 段（引用 12 §5）、`ui.wallpaper_color`、`debug.text_cache_mb`、`output.notch`（字段接受但暂不实现，注明推迟）；05 §5 的默认绑定表补 `center` / `pan-up` / `pan-down` 三行，并写清 `center` 只在 `Canvas` 有作用（06 §3 已列为窗口菜单动作）。**已完成 2026-12-12。**
- 10 §1：`[output]` 的 section 名只允许 `internal`、`--output` 用的 `headless-N` 和 DRM 连接器名（形如 `DSI-1`、`HDMI-A-1`、`eDP-1`），拼错的名字在校验时报错（R-CFG-2）。**已完成 2026-12-12。**
- 10 §1：`scale` 不写时的自动推算在 tty 输出注册时做（`register_tty_output` 用物理尺寸和首选模式调用 `guess_monitor_scale`），之后重载时配置里写了 `scale` 就覆盖它；headless 输出保持现有 `--output` 带来的缩放。
- 10 §2：补上 `[virtual_pad]` 和 `rotation.locked` 的热重载行为（见 C-04）。
- 09 §3：调暗的行为写得更具体——`Dimmed` 时把背光设为 `current × dim_level`，恢复时回到进入调暗前的值；没有可用活动亮度基准时用 `power.brightness`。
- 09 §7：`debug.child_log` 的写法定下来（`SpawnRequest::Command` 带 `child_log: Option<PathBuf>`，`spawn_detached` 用它替换 `/dev/null`）。
- 10 §1 的 `scale` 注释与 M2-12：见上面第三条，内容以 10 §1 修订为准。

| 编号 | 任务 | spec | 产出 |
|---|---|---|---|
| C-01 | 配置解析补字段 | 10 §1 | `OutputSettings` 加 `notch: Option<[i32; 4]>`（接受、不生效、热重载不报错）；`wallpaper_color`、`text_cache_mb`、`[virtual_pad]` 的 spec 文档已补好，本任务只核对结构体、默认值和 `tests/config/default.toml` 三者一致。测试：`documented_default_toml_matches_defaults`；`notch` 写进配置后 `parse` 成功且热重载不报错 |
| C-02 | `[output]` 拼错的 section 报错 | 10 §1 | `OutputConfig` 的 `flatten` map 会把任何键都当成输出名，拼错的 section 静默忽略。在 `validate` 里检查键名：只允许 `internal`、`headless-N`（`--output` 用的名字）或连接器名（大写字母 + `-` + 数字，如 `DSI-1`），其余返回 `ConfigError::InvalidValue`，`nekoland validate-config` 返回非零。测试：`parse("[output.intrnal]\n")` 和 `parse("[output.internal]\n")` 各一个 |
| C-03 | 默认绑定与结构对齐 | 05 §5；10 §1 | `default_bindings` 和 `docs/spec/05-input.md` 的表、`10 §1` 的 TOML 三者一致：`pan-up` / `pan-down` 现已写进 spec；`center` 默认不绑定，但要保留 `BindingAction::Center` 让用户可配。`tests/config/default.toml` 同步 `text_cache_mb` 等字段。测试：`Config::default()` 的 `bindings` 与 10 §1 的 TOML 一致（现有 `documented_default_toml_matches_defaults` 覆盖） |
| C-04 | 热重载补项 | 10 §2；07 §8 | `ingest_config_messages` 里补 `rotation.locked = next.rotation.locked`（按用户 2026-12-12 的决定：跟随配置，覆盖运行中通过 IPC 改的值）；`reload_config` 里补“配置有误”的系统提示（07 §8），详细信息写日志。布局已经随 `ShellConfig` 变化重算（`work_area_inputs_changed` 里 `config.is_changed()`），不用另加。测试：改 `rotation.locked` 重载后 `Rotation.locked` 跟上；坏 TOML 重载发出提示且保留旧配置 |
| C-05 | 启动 keymap 用全部字段 | 09 §6；05 §5 | `create_seat` 的 `XkbConfig` 传 `rules`/`model`/`layout`/`variant`/`options`，与 `reload_keyboard` 完全一致；`DeviceRemoved` 的恢复 keymap 已是同一份代码，抽成 `xkb_config_for(&KeyboardConfig)` 供三处调用。测试：带 `variant` 的配置启动后 `set_xkb_config` 收到的和重载一致 |
| C-06 | 没接上的三处 | 09 §3、§7；10 §1 | `power.dim_level` 按 C 修订的 09 §3 接到背光（`Dimmed` 进入时 `SetBrightness(base × dim_level)`，恢复时还原 `backlight_base`，并且不触发亮度 OSD）；`debug.child_log` 接到 `SpawnRequest::Command` 和所有 `spawn_detached*`；tty 输出注册时 `scale` 不写就调用 `guess_monitor_scale(size_mm, mode)`，headless 保持现状。测试：调暗前后背光值；`child_log` 为空的子进程仍是 `/dev/null`，非空时写文件；`guess_monitor_scale` 落到 `OutputMode.scale` |

**验收：**

- `nekoland validate-config` 对拼错的输出 section 失败，对合法配置（含 `notch`、`[virtual_pad]`）成功。
- 热重载：改 `rotation.locked`、`osk` 后行为跟随；坏 TOML 保留旧配置并显示提示。
- `dim_level > 0` 且 `dim_after` 到点时背光是 `base × dim_level`；任意输入恢复原值；没有亮度 OSD。
- 启动装键盘不是只有 `layout` 生效：`variant` 等字段从第一次输入就生效。
- 全量门禁：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`；`shell_write_api` 白名单不变，`Shell` 写方法不新增。

## 5. 工作约定

- 一个任务对应一个提交或一个 PR。提交信息引用任务编号，相关的话再加上需求编号，比如 `M2-5: transaction commit blockers (R-SHELL-1)`。
- 实现改变了行为，就同步更新 spec。
- 合成器不为个别应用写特判，比如按程序名给 Chromium 加 `--no-sandbox`。应用需要的特殊参数，放在它的 desktop 文件、用户配置或发行版的配置目录里（比如 Debian 的 `/etc/chromium.d/`）。测试环境需要的参数，由测试自己加。
- spec 和 plan 里没有的功能不要顺手加。实现时觉得需要，先提出来，写进 spec 或 plan 以后再做。
- 交给 agent 的任务，给出任务编号、相关的 spec 章节和验收条件就够了。不要附上 deprecated 分支的文档（research 第 0 节）。
- 每个阶段结束时，做一次唤醒的人工复核，并更新 `docs/metrics.md`。
- 验收条件要写清楚允许哪些接口（比如白名单测试），不能只数某个名字的调用次数：换个名字，计数就归零了。用来验收的计数器，先在已知有问题的代码上确认它数得出问题（2026-12-03，见 U0-15）。

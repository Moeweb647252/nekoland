# nekoland 动画系统重构计划（A 阶段）

> 对应规格：[`spec/06-shell.md`](spec/06-shell.md) §6、§7、§9（含 **R-SHELL-3**）、[`spec/02-ecs.md`](spec/02-ecs.md) §1、§2.4、§3、§4.1、[`spec/07-ui.md`](spec/07-ui.md) §2.1、§2.5、§10、[`spec/11-testing.md`](spec/11-testing.md) §5、[`spec/13-performance.md`](spec/13-performance.md)（R-PERF-4/7/10）。
>
> 排期顺序：**排在 [`plan-egui-refactor.md`](plan-egui-refactor.md)（E 阶段）完成之后执行**。遵循 `AGENTS.md`、`.agents/skills/nekoland-bevy-ecs/SKILL.md` 与 [`plan.md`](plan.md) §5 工作约定。
>
> 版本 v1.0，2026-12-11。

---

## 0. 根因总览、保留范围与结构红线

### 0.1 为什么必须从 ECS 架构层根治

现有动画系统的数学层（阻尼弹簧、受限子步积分、`FrameClock` 采样、`UiComposite` / `composited_rect` 合成）是对的，但状态所有权和 ECS 调度存在四层递进问题：

1. **原语层**：`ProgressSpring::advance()` 在 `is_at_rest()` 时不把 `position` 吸到 `target`，而 `has_work()` 又检查 `(position - target).abs() > f64::EPSILON`，导致近零关闭永久卡死；`release*` 把 `last = ZERO` 导致每次固定吞首帧且离散关闭继承旧速度；`VisualSpring` 的 `alpha`/`scale` 错用像素级 `0.5` 阈值（`alpha = 0.55 → 1.0` 开局即 rest）；`LinearFade::begin` 同样首帧吞帧。
2. **交互层**：焦点（`focus.rs:82-94`）和命中/Dismiss（`shell.rs:1063-1110`）读 `progress > 0.0` 而不是逻辑 `open`，导致关闭动画最后 200–400 ms 吃掉应用的第一下点击；`Edge` cancel（`policy/input.rs:1102`）未释放弹簧、`MultiFinger` cancel（`policy/input.rs:1114-1122`）甚至反手调 `motion.track()` 锁死 `tracking = true`。
3. **ECS 所有权层**：动画没有做成挂在实体上的横向能力，而是嵌在 5 个无 `output` 归属的全局业务 Resource（`ControlCenter`、`NotificationPanel`、`Launchpad`、`WindowListState`、`TopBarMenu`）中，导致：
   - 无法按输出取 `next_present(output)`，被迫写 `outputs.iter().min()`；
   - 7 个系统（`drive_ui_motion`、`ui_motion_needs_tick`、`sync_ui_surfaces`、`sync_ui_presentation`、`focus.rs`、`shell.rs`、`policy/input.rs`）各写 5 份分支；
   - `Menu` 被迫造出幽灵字段 `closing`/`closing_for` 保活实体。
4. **调度与变更级联层**：`drive_ui_motion` 每帧标脏 5 个业务 Resource，反向在 60/90Hz 下每帧唤醒 `LayoutSet::layout_thumbnails`（甚至直接在布局阶段读 `window_list.motion.position()` 插值）、`FocusSet::update_focus` 和 `sync_ui_surfaces`；`PolicySet::System`（含离散开关）排在 `PolicySet::Animate` 之后、`begin_foreground_animations` 排在 `advance_visual_animations` 之后。

### 0.2 明确保留与明确禁止

- **保留**：`spring_substeps` 受限子步积分（F-035）、阻尼谐振子公式、释放速度限幅 `[-8.0, 8.0]`、`FrameClock`、`UiComposite`、`UiSurface::composited_rect`、渲染端合成公式。
- **结构红线**：
  - `shell_write_api` 白名单保持 13 项（零新增）；
  - `UiActionMsg` 构造保持唯一 1 处（R-ECS-11）；
  - `R-CRATE-1/2/3`、`R-ECS-7/8/9/10`、`R-LOOP-1/2`、`R-PERF-4`（菜单 100 ms 关闭淡出期间仍保持 0 次 egui 重画，P-15 不得回退）；
  - 不顺手改 `nekoland-ui` 布局代码（已由 E 阶段完成）。

### 0.3 分批任务总览（A-01 到 A-11）

每个任务一个提交（提交信息前缀 `A-XX:`，带 `R-SHELL-3` 等需求编号）。先确认并单独提交 `spec:`（`02-ecs.md`、`06-shell.md`、`07-ui.md`），待 E 阶段收口后从 `A-01` 顺序实施。

| 批次 | 任务编号 | 名称 | 关键 spec | 主要产出 |
|---|---|---|---|---|
| **Wave 1：原语与窗口动画止血** | A-01 | 重写 `animation.rs` 纯 `dt` 原语（`Spring` / `SpringPrecision` / `LinearFade` / `MotionDriver`） | 06 §9（R-SHELL-3） | 到站必吸到 target、`has_work == !is_at_rest`、区分像素/归一化阈值、消除首帧吞帧与离散继承速度 |
| | A-02 | 修复窗口 `VisualAnimation`（精度、调度顺序、retarget、目标收敛、清死代码） | 06 §9（R-SHELL-3） | `VisualSpring` 拆分 `Pixels`/`Normalized`、`begin_foreground_animations` 移前并支持 retarget、清理无用 `stage::Transition` |
| **Wave 2：逻辑/呈现分离与手势协议** | A-03 | 焦点与命中彻底切到纯逻辑 `open` | 06 §7、§9（R-SHELL-3） | 关闭当帧归还键盘焦点、立即透传点击，消灭 300–400 ms 吞点击 |
| | A-04 | 引入 `UiMotionCmd` 手势驱动通道并修复 `Edge`/`MultiFinger` 取消卡死 | 02 §4.1；06 §9（R-SHELL-3） | 手势识别器不再直改面板弹簧，任何退出路径（含 cancel/输出移除）必发 `Commit` 或 `Cancel` |
| **Wave 3：ECS 架构治本** | A-05 | 引入实体组件 `UiTransition` 与统一调度重排 | 02 §1、§2.4；06 §9（R-SHELL-3） | `UiTransition` 挂在 `UiSurface` 上，按自身 `surface.output` 采样，退场收敛自动 despawn |
| | A-06 | 剥离 5 个全局业务 Resource 中的 `progress`/`motion`/`closing`/`fade` | 02 §3；06 R-SHELL-3；13 R-PERF-4 | 业务资源只留逻辑态，删除全部 `release_progress` 冗余入口，保持菜单淡出 0 次 egui 重画 |
| | A-07 | `WindowList` 遮罩淡出 + 缩略图插值迁出 `LayoutSet` | 06 §9（R-SHELL-3）；07 §10 | `WindowList` `UiOpacity` 随过渡淡出，`LayoutSet` 只算静态目标，动画中途 `Layout`/`Focus` 0 唤醒 |
| **Wave 4：配置统一与全量验收** | A-08 | 清零 34 处 `SpringConfig::default()` 并接入配置热重载 | 06 §9（R-SHELL-3）；10 §2 | 所有弹簧读 `ShellConfig`，`ConfigReloaded` 同步更新进行中的 `UiTransition` 与 `VisualAnimation` |
| | A-09 | 多输出独立时钟验证与无用呈现字段清理 | 06 §9、§10；02 §2.2 | 60Hz + 120Hz 双输出各自按 `next_present(output)` 步进互不拖慢；核查并清理无读者字段 |
| | A-10 | 动画不变量总验收、零唤醒与 `docs/metrics.md` 更新 | 06 R-SHELL-3；11 §5 | 近零关闭、取消不卡死、关闭中点击透传、动画期间 0 次多余 Layout、静止零唤醒 |
| **Wave 5：独立收尾功能项** | A-11 | 旋转快照真旋转 + 淡出动画（spec 06 §6 实现补口） | 06 §6、§9；04 §8 | 替换 `bridge/render.rs` 硬编码 220 ms 纯淡出，改为弹簧驱动角度旋转 + 淡出 |

---

## 1. Wave 1：纯数学原语与窗口动画止血

### A-01：重写 `animation.rs` 纯 `dt` 动画原语（R-SHELL-3）

- **现状与根因**：
  - `crates/nekoland-shell/src/animation.rs:199, 248, 270`：`is_at_rest()` 为真时 `advance()` 直接返回 `false` 而不吸附 `position = target`，但 `has_work()` 仍因 `(position - target).abs() > f64::EPSILON` 返回 `true`，导致近零关闭永久卡死；
  - `animation.rs:232`：`release()` 继承当前 `velocity`；`:241, 274`：`last = ZERO` 导致首帧 `dt = 0` 空跑一帧；
  - `animation.rs:99`：`Spring::is_at_rest()` 硬编码像素阈值 `0.5 / 1.0`；
  - `animation.rs:332-363`：`LinearFade::begin()` 置 `started_at = None`，使 `has_work()` 初始为 `false` 且首帧只填时间戳不推进。
- **要做什么**：
  1. 新增 `SpringPrecision { pub position_eps: f64, pub velocity_eps: f64 }`，提供两个命名常量：
     - `SpringPrecision::PIXELS`（`0.5`, `1.0`）
     - `SpringPrecision::NORMALIZED`（`0.002`, `0.02`）
  2. 重构纯 `Spring`（只负责 `step(dt_secs: f64) -> bool`，不持有时钟）：
     - 字段：`position`, `velocity`, `target`, `config: SpringConfig`, `precision: SpringPrecision`；
     - `is_at_rest(&self) -> bool`：`(self.position - self.target).abs() <= eps && self.velocity.abs() <= vel_eps` 且 `self.position == self.target`（或：直接定义 `settled: bool`，一旦 settle 必有 `position == target && velocity == 0.0`，则 **`has_work() == !is_at_rest()` 严格成立**）；
     - 关键不变量：`step(&mut self, dt_secs: f64) -> bool` 无论入口已满足容差还是积分后满足容差，**只要收敛就无条件执行 `self.position = self.target; self.velocity = 0.0;`**，再返回 `false`；
     - 提供 `retarget(&mut self, target: f64, config: SpringConfig)`（保留位置与速度）、`set_config(&mut self, config: SpringConfig)`、`snap(&mut self, value: f64)`、`set_velocity(&mut self, velocity: f64)`。
  3. 重构纯 `LinearFade`（纯 `dt` 推进，不持 `started_at`）：
     - 字段：`position: f32`, `from: f32`, `target: f32`, `elapsed: f64`, `duration: f64`, `active: bool`；
     - `begin(target, duration)`：`duration <= 0` 时直接吸附，否则置 `active = true, elapsed = 0.0`（`has_work() == active`）；
     - `step(dt_secs: f64) -> bool`：首帧拿到非零 `dt` 即推进，到达 `elapsed >= duration` 时精确吸附 `position = target` 并置 `active = false`。
  4. 新增 `MotionDriver`（供 `UiTransition` 使用，取代原自持时钟的 `ProgressSpring`）：
     - 支持 `Spring { spring: Spring, tracking: bool }` 与 `Linear(LinearFade)`；
     - 显式区分三个出口：
       - `track(&mut self, value: f64)`（手势跟手，直写位置、清零速度、`tracking = true`）；
       - `release_discrete(&mut self, target: f64, config: SpringConfig)`（**离散开关统一零速度**，若已有运动则按需保留或归零——对反方向关闭必须不带原打开速度继续冲）；
       - `release_gesture(&mut self, target: f64, velocity: f64, config: SpringConfig)`（**仅手势释放带限幅初速度 `[-8.0, 8.0]`**）；
       - `cancel_gesture(&mut self, rest_target: f64, config: SpringConfig)`（**清 `tracking = false`，零初速回弹到 `rest_target`**）；
     - `step(&mut self, dt_secs: f64) -> bool`：直接按调用方传入的 `dt` 积分，不再内部存 `last` 吞首帧。
- **验证**：在 `crates/nekoland-shell/src/animation.rs` 补全单元测试：
  - 近零位置（`0.0005`、`0.0019`）调用 `release_discrete(0.0, cfg)` 后，单次 `step` 必精确等于 `0.0` 且 `has_work() == false`；
  - `has_work() == !is_at_rest()` 在任意 `(position, velocity, target)` 上恒成立；
  - `release_discrete(0.0)` 在刚以正向速度打开途中立刻关闭，不会继续向 `1.0` 过冲；
  - `LinearFade::begin` 后 `has_work() == true`，首帧 `step(0.016)` 进度立刻推进；
  - `cancel_gesture` 后必有 `is_tracking() == false` 且最终收敛到 `rest_target`。

---

### A-02：修复窗口 `VisualAnimation`（精度、调度、retarget 与死代码清理）

- **现状与根因**：
  - `VisualSpring` 对 `scale`/`alpha` 用了像素阈值 `0.5`，`policy/system.rs:37` `alpha = 0.55 → 1.0` 开局即被判 rest；
  - `crates/nekoland-shell/src/lib.rs:243-244` 把 `advance_visual_animations` 排在 `begin_foreground_animations` 之前，新动画晚一帧起步；
  - `policy/system.rs:31-33` 看到已有 `VisualAnimation` 直接跳过，不支持 retarget；
  - `animation.rs:461-465` 结束时无条件硬重置 `scale=1 / alpha=1 / offset=ZERO`，而不是落到弹簧目标值；
  - `crates/nekoland-shell/src/stage.rs:57` 的 `Transition` 结构从未使用。
- **要做什么**：
  1. `VisualSpring` 改为：`offset` 使用 `SpringPrecision::PIXELS`，`scale` 与 `alpha` 使用 `SpringPrecision::NORMALIZED`；增加 `target_visual(&self) -> Visual` 与 `set_config(&mut self, config: SpringConfig)`。
  2. `advance_visual_animations` 收敛时令 `*visual = animation.spring.target_visual()`（不再硬编码覆盖 `1.0/1.0/ZERO`），然后 `remove::<VisualAnimation>()`。
  3. `begin_foreground_animations` 改为：若窗口已有 `VisualAnimation`，调用 `animation.spring.retarget(target, config)` 保留当前位置与速度；调整调度顺序让 `begin_foreground_animations` 跑在 `advance_visual_animations` **之前**。
  4. 删除未使用的 `crates/nekoland-shell/src/stage.rs::Transition` 死结构。
- **验证**：单测覆盖：
  - 仅动画 `alpha: 0.55 → 1.0`（`offset = ZERO`）会真实经历多帧平滑过渡，不会 0 帧结束；
  - 动画中途二次触发 `AnimateForeground` 走 retarget 保持速度连续、无位置跳变；
  - 结束时 `Visual` 等于弹簧 target（含非默认 target 如 `alpha = 0.8` 场景）。

---

## 2. Wave 2：逻辑/呈现分离与手势会话协议

### A-03：焦点与输入命中彻底切到纯逻辑 `open`（R-SHELL-3）

- **现状与根因**：
  - `crates/nekoland-shell/src/focus.rs:82-94` 用 `panel.open || panel.progress > 0.0`、`notification.open || notification.progress > 0.0`、`launchpad.open || launchpad.progress > 0.0`、`window_list.progress > 0.0` 决定 `FocusTarget::Internal`；
  - `crates/nekoland-shell/src/shell.rs:859-865, 1014, 1063-1110` 用同样的 `open || progress > 0.0` 决定 `touch_owner` / `pointer_owner` / `key_owner` 与 `TouchOwner::Dismiss`；
  - 后果：关闭动画最后 200–400 ms 吃掉用户对下方窗口的第一次点击，且焦点滞留 `Internal`。
- **要做什么**：
  1. `crates/nekoland-shell/src/focus.rs::update_focus`：所有弹出层、Launchpad、WindowList 判定一律只读逻辑开关（`menu.open.is_some()`、`panel.open`、`notification.open`、`launchpad.open`、`window_list.open || stage == Overview`），删除全部 `progress > 0.0`。
  2. `crates/nekoland-shell/src/shell.rs`：`touch_on_popup`、`touch_on_launchpad`、`touch_on_window_list`、指针与按键归属判定全部只读逻辑开关（`open`），不再把正在播退场动画（`open == false`）的界面块纳入命中或 `Dismiss` 拦截。
  3. 注意：本任务阶段 `UiSurface` 的存活仍需兼顾 `is_tracking()`（跟手拉出过程中 `open == false` 但 `tracking == true`），避免在 A-05 前打断跟手拉出渲染；而焦点和普通点击命中按逻辑 `open` 判断，手势进行中触点归属由 `OutputGesture != Idle`（`TouchOwner::Gesture`）保障，不冲突。
- **验证**：集成/shell 单测覆盖：
  - 控制中心/通知中心/Launchpad 触发关闭后（弹簧仍在 `0.8` 处滑出），当帧 `KeyboardFocus` 立刻回到应用窗口，下一毫秒点击窗口位置返回 `TouchOwner::Client` 而非 `TouchOwner::Dismiss` 或 `Ui`；
  - 关闭动画中途再次按快捷键/顶栏按钮打开，立即重新拿回焦点并平滑反向展开。

---

### A-04：引入 `UiMotionCmd` 手势驱动通道并修复 `Edge`/`MultiFinger` 取消卡死

- **现状与根因**：
  - `crates/nekoland-shell/src/policy/input.rs` 里多处手势识别器直接调用 `launchpad.set_progress()`、`window_list.motion.track()`、`control.motion.release_with_velocity()`；
  - `policy/input.rs:1102-1104`（`Edge` cancel）只把 `output_gesture.kind = Idle`，漏了释放被 `track()` 的面板/Launchpad；
  - `policy/input.rs:1114-1122`（`MultiFinger` cancel）调 `launchpad.set_progress(target)` 与 `window_list.motion.track(target)`，反而把 `tracking` 显式锁死在 `true`！
- **要做什么**：
  1. 按 `spec/02-ecs.md` §4.1 定义内部 Message `UiMotionCmd`：
     - `Track { output: Entity, kind: SurfaceKind, progress: f64 }`
     - `Commit { output: Entity, kind: SurfaceKind, open: bool, velocity: f64 }`
     - `Cancel { output: Entity, kind: SurfaceKind }`
  2. 重构 `crates/nekoland-shell/src/policy/input.rs`（含触摸与触控板路径）：
     - `Edge`（顶边控制中心、底边 Launchpad、右边缘通知中心）和 `MultiFinger`（四指 Launchpad / WindowList）不再直接碰任何面板的 `motion`/`progress`，只写 `UiMotionCmd`；
     - 抽出统一的 `finish_gesture` / `cancel_active_gesture` 辅助，确保任何让 `OutputGesture` 退回 `Idle` 的路径（正常 `Up`、`Cancel`、被抢占、输出移除）必然对被驱动的 `SurfaceKind` 发出 `Commit` 或 `Cancel`；
     - 彻底修复 `Edge` cancel 与 `MultiFinger` cancel 两条路径，取消后 `is_tracking()` 必为 `false` 并平滑回弹到当前逻辑态。
  3. 先用单一消费 system 处理 `UiMotionCmd`（在 A-05 迁移到 `UiTransition` 组件后无缝对接到实体组件）。
- **验证**：shell 单测覆盖：
  - 顶边下拉控制中心中途触发 `TouchPhase::Cancel` → `is_tracking() == false`，最终回弹至 `0.0` 并删除 surface；
  - 底边上滑 Launchpad 中途 `Cancel` → `is_tracking() == false`，可正常重新打开；
  - 四指上滑/下滑中途 `Cancel` → `Launchpad` 与 `WindowList` 均不卡在 `tracking == true`；
  - 触点滞留时拔出输出 → 同样干净退出无残留。

---

## 3. Wave 3：ECS 架构治本（`UiTransition` 实体组件 + 剥离业务 Resource + 迁出布局插值）

### A-05：引入 `UiTransition` 组件与 `Update` 调度重排（02 §1、§2.4）

- **现状与根因**：
  - `crates/nekoland-shell/src/lib.rs:239-344` 当前把 `PolicySet::Animate` 排在 `PolicySet::System`（含离散 UI 开关 `apply_input_commands`）之前，把 `sync_ui_surfaces` 排在 `PostUpdate`；结果新打开的界面要等下一帧才进动画，动画推进时又只能查上一帧的 `surfaces`。
- **要做什么**：
  1. 在 `crates/nekoland-shell/src/animation.rs`（或 `ui.rs`）定义实体组件：
     ```rust
     #[derive(Debug, Clone, Copy, PartialEq, Eq)]
     pub enum TransitionKind {
         SlideDown,    // ControlCenter
         SlideLeft,    // NotificationCenter
         ZoomFade,     // Launchpad
         Fade,         // Menu(_) 100 ms LinearFade
         OverviewFade, // WindowList
     }

     #[derive(Component, Debug, Clone, Copy, PartialEq)]
     pub struct UiTransition {
         pub kind: TransitionKind,
         pub driver: MotionDriver,
         pub logical_open: bool,
         pub last_sample: Duration,
     }
     ```
  2. 调整 `crates/nekoland-shell/src/lib.rs` 调度顺序（对齐 `spec/02-ecs.md` §1）：
     - `Update`：`PolicySet::Input` → `PolicySet::Stage` → `PolicySet::Layout` → `PolicySet::Focus` → `PolicySet::System` → `ui::sync_ui_surfaces`（生成新实体、对逻辑关闭的实体切 `UiTransition` 退场而不立刻 despawn）→ `PolicySet::Animate`（`apply_ui_motion_cmds` → `begin_foreground_animations` → `advance_visual_animations` → `advance_ui_transitions` → 清理已收敛退场实体 `despawn_settled_ui_surfaces`）；
     - `PostUpdate`：`ExportSet::Configure` → `ExportSet::Output` → `ExportSet::Damage`。
  3. `advance_ui_transitions` 实现要点：
     - 遍历 `Query<(Entity, &UiSurface, &mut UiTransition, &mut UiOffset, &mut UiOpacity, &mut UiScale)>`；
     - 每个实体按**自身 `surface.output`** 取 `now = clock.next_present(surface.output).max(clock.now)`，计算 `dt = now.saturating_sub(transition.last_sample).as_secs_f64()`（实体 spawn 时 `last_sample = clock.now`，首帧即有有效 `dt` 或立刻起步，绝不把 `last_sample` 置 `Duration::ZERO` 吞一帧！）；
     - 推进 `transition.driver.step(dt)`，直接用 `set_if_neq` 写本实体的 `UiOffset` / `UiOpacity` / `UiScale`；
     - 仅当 `driver.is_animating()` 或本帧发生收敛变化时向 `surface.output` 写 `RedrawRequest`；
     - 当 `!transition.logical_open && !transition.driver.is_tracking() && !transition.driver.is_animating()` 时，在 `despawn_settled_ui_surfaces` 中统一 despawn 该实体（并写一次 `surface.output` damage）。
  4. **实体存活铁律**：跟手期间 `UiMotionCmd::Track` 会确保对应 `UiSurface` + `UiTransition` 存在（此时 `driver.is_tracking() == true`），因此 `despawn_settled_ui_surfaces` 绝不会误删跟手拉出的面板。
- **验证**：单测覆盖：
  - 打开控制中心同一帧即存在 `UiSurface` + `UiTransition` 且已开始推进；
  - 逻辑关闭当帧 `UiSurface` 保留播放退场动画，收敛后自动 despawn 且次帧零 `RedrawRequest`；
  - 退场动画中途重新打开，直接复用同一实体并从当前位置平滑 retarget 回 `1.0`，无闪断。

---

### A-06：从 5 个业务 Resource 剥离 `progress`/`motion`/`closing`/`fade`（R-SHELL-3）

- **现状与根因**：
  - `ControlCenter`、`NotificationPanel`、`Launchpad`、`WindowListState` 各自残留 `progress: f64` 和 `motion: ProgressSpring` 以及 `release_progress*` 方法；
  - `TopBarMenu` 残留 `closing`、`closing_for`、`fade: LinearFade`；
  - `policy/system.rs::drive_ui_motion` 和 `ui::sync_ui_presentation` 对 5 个 Resource 逐一硬编码分支。
- **要做什么**：
  1. 清理 5 个业务 Resource：
     - `ControlCenter`（`lib.rs`）：删除 `progress`、`motion`；
     - `NotificationPanel`（`system.rs`）：删除 `progress`、`motion`；
     - `Launchpad`（`apps.rs`）：删除 `progress`、`motion`、`set_progress`、`release_progress`、`release_progress_with_velocity`；
     - `WindowListState`（`components.rs`）：删除 `progress`、`motion`、`set_progress`、`snap_progress`、`release_progress`；
     - `TopBarMenu`（`ui.rs`）：删除 `closing`、`closing_for`、`fade`，只保留 `open: Option<TopBarMenuKind>`、`target`、`anchor`、`opened_by`。
  2. 删除旧的 `policy/system.rs::drive_ui_motion`、`ui_motion_needs_tick`、`advance_block` 和 `ui.rs::sync_ui_presentation`（职责已完全由 A-05 的 `UiTransition` + `advance_ui_transitions` 统一承载）。
  3. 同步更新 `crates/nekoland/src/bridge/menu.rs`（及 E 阶段后的 `bridge/ui_pipeline.rs`）：
     - 菜单关闭淡出期间（`menu.open != Some(kind)` 但 `UiSurface(Menu(kind))` 实体仍因 `UiTransition` 保活存在），复用已有离屏纹理按 `UiOpacity` 合成，**0 次重画 egui**（严格守住 P-15 / 13 R-PERF-4）。
  4. 同步清理测试中直接写 `panel.progress = 1.0; panel.motion.snap(1.0)` 的旧写法，改为通过逻辑开关或 `UiTransition` 辅助操作。
- **验证**：全 workspace 编译通过；确认菜单 100 ms 淡出期间 egui 重画次数为 0；确认离散开关控制中心/通知中心/Launchpad/WindowList/菜单全部走统一逻辑开关路径。

---

### A-07：`WindowList` 遮罩淡出与缩略图插值迁出 `LayoutSet`（06 R-SHELL-3、07 §10）

- **现状与根因**：
  - `ui.rs:287` 原先给 `SurfaceKind::WindowList` 硬编码 `UiOpacity = 1.0`，关闭时全屏半透明黑底保持 100% 直到最后一帧突兀消失；
  - `policy/layout.rs:602` 的 `layout_thumbnails` 在 `LayoutSet` 中读 `window_list.motion.position()` 每帧重算缩略图插值，让 90Hz 动画每帧触发 `LayoutSet` 并推高 `LayoutStats`。
- **要做什么**：
  1. **`WindowList` 遮罩淡出**：`UiTransition`（`TransitionKind::OverviewFade`）直接将 `UiOpacity` 设为 `driver.position() as f32`，确保遮罩与缩略图同步平滑淡入淡出。
  2. **缩略图布局与插值彻底解耦**：
     - 在 `components.rs` 区分静态平铺目标 `ThumbnailTarget(Rect)`（由 `LayoutSet::layout_thumbnails` 仅在进入 `Overview` / 窗口增删 / 工作区变化时计算一次，**不读动画进度**）与插值后的呈现矩形 `ThumbnailRect(Rect)`（或直接由 `PolicySet::Animate` 根据 `WindowList` 实体的 `UiTransition.driver.position()` 在 `ThumbnailFrom` 与 `ThumbnailTarget` 之间插值写入 `ThumbnailRect`，并仅在进度变化时 `set_if_neq`）；
     - 当 `WindowList` 退场动画完全收敛并 despawn 实体时，清理窗口上的 `ThumbnailFrom`、`ThumbnailTarget`、`ThumbnailRect`。
  3. 核对 `LayoutSet` 变更检测：确认在控制中心、通知中心、Launchpad、WindowList、菜单播放 60/90Hz 动画的每一中间帧，**`LayoutStats` 的窗口排版、工作区排版、缩略图静态排版、UI surface 同步计数增量均为 0**！
- **验证**：
  - 单测验证 `WindowList` 关闭到进度 `0.5` 时，`UiSurface(WindowList)` 的 `UiOpacity` 为 `0.5`（不再是 `1.0`）；
  - 单测验证各面板动画推进 20 帧期间，`LayoutStats` 增量 == 0、`FocusSet` 未被误唤醒。

---

## 4. Wave 4：配置单一来源、多输出时钟与全量验收

### A-08：清零 34 处 `SpringConfig::default()` 并支持配置热重载

- **现状与根因**：`crates/nekoland-shell/src/` 共有 34 处直接写 `SpringConfig::default()`，导致用户在配置里修改 `[animation]` 的 `stiffness` / `damping_ratio` / `slowdown` 对绝大多数界面不生效。
- **要做什么**：
  1. 在 `nekoland-shell` 内提供唯一辅助 `SpringConfig::from_config(&config.animation)`，删除全部业务路径里的 `SpringConfig::default()`（测试除外，或在测试里也显式传参）。
  2. 当 `SystemMsg::ConfigReloaded` 更新 `ShellConfig` 时，同步对当前所有活动 `UiTransition` 与 `VisualAnimation` 调用 `set_config(new_config)`。
- **验证**：
  - `grep -rn "SpringConfig::default()" crates/nekoland-shell/src | grep -v tests` 输出为 0（仅保留 `impl Default` 或测试）；
  - 单测验证修改 `animation.slowdown = 0.25` 并重载配置后，正在进行中的控制中心动画明显变慢。

---

### A-09：多输出独立时钟验证与无用呈现字段清理

- **要做什么**：
  1. 核对 `advance_ui_transitions`、`advance_visual_animations`、`LinearFade`（菜单淡出）全部按各自实体所在 `output` 读取 `clock.next_present(output).max(clock.now)`，确认源码中不再存在对所有输出取 `.min()` 的时钟采样。
  2. 补双输出独立时钟单测：输出 A（60Hz，16.67 ms）与输出 B（120Hz，8.33 ms）各自存在活动动画，验证推进 B 时只取 B 的 `next_present`、只 queue 输出 B 的 redraw，不拖慢也不误刷输出 A。
  3. 核查 `Visual.corner_radius`：当前无任何渲染读者（圆角改由渲染器按 `Decoration` 状态统一走 SDF shader，spec 04 §9）；如确认无需求引用，在独立小步清理（若修改 spec 02 §2.2 字段定义则同步说明）或在代码注记保留原因。

---

### A-10：全量行为不变量验收、门禁与 `docs/metrics.md` 更新

- **验收清单（全部必过）**：
  1. **行为不变量测试套件**（全部在 `cargo test --workspace -- --test-threads=1` 中运行）：
     - 近零关闭必收敛：`progress = 0.0001 / 0.001 / 0.0019` 释放后必然 `position == 0.0`、`has_work == false`、surface 删除、焦点归还；
     - 取消必复位：`Edge`（顶/底/右）与 `MultiFinger`（四指上/下）中途 `Cancel` 后 `is_tracking == false`，最终回到静息态；
     - 关闭中透传：控制中心、通知中心、Launchpad、WindowList、菜单逻辑关闭后当帧焦点即归还、点击立即透传窗口；
     - 关闭中重开：退场动画中途重新打开，无缝反向平滑展开且无闪烁/不忽略；
     - 动画中途零级联：90Hz 动画推进期间 `LayoutStats` 零增量、静止后零唤醒（`loop_iterations` 不涨、`armed_timers` 无残留）。
  2. **全量门禁**：
     ```sh
     cargo fmt --check
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test --workspace -- --test-threads=1
     ```
  3. **结构红线复核**：
     - `shell_write_api` 白名单 == 13；
     - `UiActionMsg` 构造点 == 1；
     - `relayout()/dispatch()` == 0；
     - 业务 Resource 中无 `progress`/`motion`/`closing`/`fade`；
     - 更新 `docs/metrics.md`。

---

## 5. Wave 5：独立收尾功能项

### A-11：旋转快照真旋转 + 淡出动画（spec 06 §6 实现补口）

- **背景**：`spec/06-shell.md` §6 第 6 步规定「快照从旧角度转到新角度并淡出，新画面在它下面」。当前 `crates/nekoland/src/bridge/render.rs:1170` 与 `bridge/mod.rs:177` 写死 220 ms 线性纯淡出，不做角度旋转，且不走 `[animation]` 弹簧配置。
- **要做什么**：
  1. 在旋转快照状态中记录起始角度差（`old_transform → new_transform`，如 `±90°` / `180°`），用 `Spring`（读取 `ShellConfig` 的 `[animation]` 参数，`SpringPrecision::NORMALIZED`）驱动 `0.0 → 1.0` 归一化过渡进度，按输出 `next_present(output)` 采样。
  2. 渲染端按过渡进度将旧画面快照纹理做角度插值（从旧朝向旋向新朝向）并同步淡出透明度（`1.0 → 0.0`），新画面位于其下方；收敛后释放快照纹理并停止 `RedrawRequest`。
  3. 注意 GLES/Panfrost 开销：仅在旋转事务完成后的过渡期绘制该快照元素，不引入离屏二次重绘，结束后静止零唤醒。
- **验证**：headless 旋转集成测试覆盖 0°→90° 与 90°→270° 旋转过渡：验证过渡中间帧存在快照旋转渲染、结束帧快照释放、静止后零唤醒。

# Bevy ECS review — 2026-12-06

基于 `.agents/skills/nekoland-bevy-ecs/SKILL.md`、`docs/spec/02-ecs.md` 和 `docs/plan.md` 审查当前工作树中的全部 Bevy/Bevy-adjacent 代码。

## 审查范围

- `crates/nekoland-shell/**`：World、组件、资源、Message、system、SystemSet、Shell API。
- `crates/nekoland/**` 中读写 World / Shell / Handles 的 bridge、state、runtime、ui、protocol 代码。
- `crates/nekoland-ui/**` 中读取 shell 类型的界面代码。
- 根 `Cargo.toml`、相关 crate manifest 与 `docs/research/ecs-bench/**`。
- `crates/nekoland/tests/**` 与 shell 内联测试中覆盖 ECS 行为的测试。

## 计划

1. 依赖、crate 边界、调度与 World 所有权。
2. 组件、资源、Message 的定义、注册与生命周期。
3. Ingest、输入、手势、键盘与 UI 输入 system。
4. Stage、Focus、Layout、Animation、System 策略。
5. Export、Shell 读写接口、UpdateOutput/PendingOps。
6. bin 侧 bridge、render、state、runtime 的 World 访问与句柄管理。
7. benchmark、测试覆盖与静态规则检查。
8. 汇总 findings，逐条派 subagent 核实，形成最终报告。

## 结论摘要

- 共 42 条：30 条 CONFIRMED、9 条 PARTIAL（含 3 条“契约/核心部分已证实”、1 条“实际后果更高”、1 条 latent）、1 条 REJECTED/LATENT、2 条已在 HEAD 修复。
- 每条 finding 都由独立只读 subagent 核实；F-03/F-05 的修复提交已包含回归测试，其余条目的测试缺口写在各 finding 末尾。
- 全 workspace 测试 293 passed / 0 failed；`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 均通过。测试通过不代表下列行为缺陷已修复。
- 建议先处理正常使用即可触发的 F-35 + F-04、F-37、F-39、F-28、F-14；多输出场景再统一 F-08/F-26 的 ActiveOutput；子窗口问题（F-31/F-34/F-40）应共用一棵层级树一次修好。

### 严重度索引

| 优先级 | ID | 结论 | 定位 |
|---|---|---|---|
| 高 | F-35 | CONFIRMED | `crates/nekoland-shell/src/shell.rs:213` |
| 高 | F-37 | CONFIRMED | `crates/nekoland-shell/src/policy/input.rs:580` |
| 高 | F-39 | CONFIRMED | `crates/nekoland-shell/src/policy/ingest.rs:696` |
| 高 | F-04 | CONFIRMED | `crates/nekoland-shell/src/stage.rs:194` |
| 高 | F-14 | CONFIRMED | `crates/nekoland-shell/src/shell.rs:677` |
| 高 | F-28 | CONFIRMED | `crates/nekoland-shell/src/policy/input.rs:1379` |
| 高（仅多输出） | F-08 | CONFIRMED | `crates/nekoland-shell/src/focus.rs:19` |
| 高（仅多输出） | F-26 | CONFIRMED | `crates/nekoland/src/bridge/input.rs:463` |
| 高（后果）/ PARTIAL | F-33 | PARTIAL | `crates/nekoland-shell/src/policy/ingest.rs:438` |
| 中高 | F-12 | CONFIRMED | `crates/nekoland-shell/src/shell.rs:622` |
| 中高 | F-22 | CONFIRMED | `crates/nekoland-shell/src/shell.rs:666` |
| 中高 | F-24 | CONFIRMED（仅多输出） | `crates/nekoland-shell/src/shell.rs:213` |
| 中高 | F-34 | CONFIRMED | `crates/nekoland/src/bridge/frame.rs:4` |
| 中高 | F-36 | CONFIRMED | `crates/nekoland/src/bridge/top_bar.rs:258` |
| 中高 | F-40 | CONFIRMED | `crates/nekoland/src/bridge/gesture.rs:75` |
| 中 | F-01 | CONFIRMED | `crates/nekoland-shell/src/policy/layout.rs:276` |
| 中 | F-02 | CONFIRMED | `crates/nekoland-shell/src/policy/input.rs:989` |
| 中 | F-09 | CONFIRMED | `crates/nekoland-shell/src/ui.rs:449` |
| 中 | F-13 | PARTIAL | `crates/nekoland/src/bridge/window.rs:25` |
| 中 | F-15 | CONFIRMED | `crates/nekoland/src/runtime.rs:40` |
| 中 | F-16 | PARTIAL | `crates/nekoland-shell/src/shell.rs:509` |
| 中 | F-17 | CONFIRMED | `crates/nekoland-shell/src/policy/ingest.rs:265` |
| 中 | F-19 | CONFIRMED | `crates/nekoland/src/bridge/ops.rs:17` |
| 中 | F-20 | CONFIRMED | `crates/nekoland/src/bridge/runtime_bridge.rs:20` |
| 中 | F-23 | CONFIRMED | `crates/nekoland-shell/src/osk.rs:547` |
| 中 | F-30 | CONFIRMED | `crates/nekoland-shell/src/policy/stage.rs:79` |
| 中 | F-31 | PARTIAL | `crates/nekoland-shell/src/shell.rs:566` |
| 中低/低 | F-06 | REJECTED/LATENT | `crates/nekoland/src/bridge/touch.rs:51` |
| 中低/低 | F-07 | CONFIRMED（低） | `crates/nekoland-shell/src/policy/layout.rs:52` |
| 中低/低 | F-10 | CONFIRMED（中低） | `crates/nekoland-shell/src/policy/input.rs:989` |
| 中低/低 | F-11 | PARTIAL（低） | `crates/nekoland-shell/src/shell.rs:519` |
| 中低/低 | F-18 | CONFIRMED（中低） | `crates/nekoland-shell/src/policy/ingest.rs:844` |
| 中低/低 | F-21 | CONFIRMED（低） | `crates/nekoland-shell/src/shell.rs:104` |
| 中低/低 | F-25 | CONFIRMED（中低） | `crates/nekoland/src/transaction.rs:50` |
| 中低/低 | F-27 | PARTIAL（低） | `crates/nekoland-shell/src/osk.rs:1092` |
| 中低/低 | F-29 | PARTIAL/LATENT（低） | `crates/nekoland-shell/src/policy/input.rs:989` |
| 中低/低 | F-32 | CONFIRMED（中低） | `crates/nekoland-shell/src/shell.rs:434` |
| 中低/低 | F-38 | PARTIAL（中低） | `crates/nekoland-shell/src/policy/layout.rs:240` |
| 中低/低 | F-41 | CONFIRMED（中低） | `crates/nekoland-shell/src/policy/input.rs:459` |
| 中低/低 | F-42 | PARTIAL（低） | `crates/nekoland/src/backend/tty.rs:321` |
| 已修复 | F-03 | FIXED at HEAD | `crates/nekoland-shell/src/policy/input.rs:807` |
| 已修复 | F-05 | FIXED at HEAD | `crates/nekoland/src/bridge/input.rs:191` |

## 按出现原因分类

按主因归类，不按后果严重度；部分条目有交叉，已在每类末尾注明。分类标准：

- **硬逻辑错误**：实现与明确规则、状态机或调用顺序直接冲突，按当前输入必错。
- **设计不合理**：抽象、数据模型或公共 API 使正确行为难以表达，单点修补容易反复。
- **意料外失误**：主逻辑看似正常，但由 change tick、参数复制、遗留代码等隐蔽疏漏造成。

### 硬逻辑错误（23）

| ID | 主因 |
|---|---|
| F-02 | `cancel_touch` 漏掉 Thumbnail 分支，Cancel 后手势仍 active。 |
| F-03 | 顶边 Motion 直接发 `Maximize`，违反“预览到松手才最大化”；已修。 |
| F-05 | Super 松开没进入 Switcher 提交路径，落入 Super tap；已修。 |
| F-10 | Cancel 用 `Entity::PLACEHOLDER` 清预览，真实窗口上的 `SnapPreview` 残留。 |
| F-11 | `touch_on_power_dialog` 完全忽略 `_point`，外部按下不返回 `Dismiss`。 |
| F-12 | 命中按 Entity id 排序，不读窗口 `Stacking` 或 layer z 序。 |
| F-13 | 先发 `FullscreenRequest` 后检查 Split，非法状态已经入队。 |
| F-14 | 把 `UiTextField` 实体当 `UiSurface`，键盘事件投递到不存在的 surface。 |
| F-16 | `TakeOver` 判断早于 OSK 命中，第三个 OSK 触点被错误接管。 |
| F-18 | `timer_ui` 末尾无条件 `queue_all_redraws`，即使该 key 与 UI 无关。 |
| F-19 | configure 只 set 不 unset，`tiled` 和后续 `bounds` 未写入 pending。 |
| F-20 | Clock 到点移除后没有重新 arm，顶栏时间停走。 |
| F-25 | 事务查询缺 `Without<Unmapped>`，不可见窗口会阻塞事务到 deadline。 |
| F-28 | 指针不区分 button；且 `Duration::ZERO` 让双击时间门恒真。 |
| F-29 | Cancel 未校验 slot 是否属于 CanvasPan/MultiFinger，直接结束手势。 |
| F-30 | Maximize/Restore/ToggleMaximize 不建事务，`LayoutRect` 提前生效。 |
| F-32 | 子对话框 `initial_configure` 未查 `ParentWindow`，仍给默认浮动尺寸。 |
| F-33 | 活动和 idle 只 push Op，不写回 `Power.state`，状态机自相矛盾。 |
| F-35 | `despawn` 先销毁实体，下一轮才处理 `Destroyed`，无法读取 `OnOutput`。 |
| F-37 | 标题栏 Down/短点击直接 `FocusFloating`，无条件把 stage 设为 Canvas。 |
| F-38 | WorkArea 无条件扣顶栏，未读取前台窗口 fullscreen。 |
| F-39 | 非 Split 的 `InteractedWith` 都走 `focus_floating`，Single 被打回 Canvas。 |
| F-41 | 质心使用完整 `active`，没有按手势 `slots` 过滤。 |

### 设计不合理（15）

| ID | 主因 |
|---|---|
| F-04 | MRU 把整组 Split 当成单个 `RecentItem`，退出/关闭一侧时无法自然恢复两个 Single。 |
| F-08 | 没有 ActiveOutput；focus、Switcher、UI 查找只能按首输出或全局顺序。 |
| F-09 | 内置 UI 打开时未记录目标输出，PowerMenu/Banner 直接取 `outputs.first()`。 |
| F-15 | `Option<Option<Entity>>` 同时编码 keep/clear/set，调用点无法表达“清除 parent”。 |
| F-17 | `SystemStatus`/`AppList` 整资源赋值，变更检测粒度过粗，触发全输出重画。 |
| F-21 | `UpdateOutput::clear` 的契约依赖调用方额外清理，公共 API 行为不一致。 |
| F-22 | `popup_constraint`/`set_ui_rect`/部分 `Handles` 是未完成 API，菜单命中与渲染没有统一事实源。 |
| F-23 | Shell 仍承担同步文件 I/O，违反 bin/shell 分层和 U0-24。 |
| F-24 | 输出迁移只处理根窗口，数据模型没有 ParentWindow 子树。 |
| F-26 | 输入事件没有来源输出/InputTarget，所有注入和物理路径只能固定首输出。 |
| F-27 | OSK 配置缓存藏在 `Local`，且 NaN 校验缺失，配置模型与 ECS 变更模型不一致。 |
| F-31 | Single/Split 命中只查 `mode.windows()` 根集合，没有统一的子窗口树。 |
| F-34 | 渲染先排根再统一 append 子窗口，没有父子层级排序模型。 |
| F-36 | 顶栏/窗口菜单从 StageMode 枚举窗口，缺少按输出和应用查询根窗口的接口。 |
| F-40 | 渲染与 `focus_under` 使用不同的排序模型，raise 根窗口不同步子树。 |

### 意料外失误（4）

| ID | 主因 |
|---|---|
| F-01 | 每轮 `remove` 再 `insert` 相同 `ThumbnailRect`，误判 Bevy change tick 语义，并造成拖动窗口期组件缺失。 |
| F-06 | `touch_cancel` 用函数参数 output 而不是每个 slot 的 `touch_outputs`；当前不可达，属遗留/复制错误。 |
| F-07 | 每轮 `insert` 相同 `CanvasRect` 仍推进 changed tick，形成布局反馈；属于 Bevy 0.20 `insert` 语义误区。 |
| F-42 | 公开的 `TtyBackend::output_entity` World 读 helper 无调用方，属遗留死代码/API 卫生。 |

### 交叉关系

- ActiveOutput 同根因：F-08、F-09、F-26。
- 子窗口树同根因：F-31、F-34、F-40。
- 窗口/UI 查询模型同根因：F-22、F-36。
- 变更检测/资源粒度同根因：F-01、F-07、F-17。
- 生命周期/状态回写同根因：F-20、F-33、F-35。
- F-11 的直接原因是忽略 point，但 `UiSurface.rect` 只表示整屏 scrim 是设计次因。
- F-04 的触发是 MRU 逻辑错误，但 Split 的表示方式是设计次因。

## Findings

### F-01 窗口列表缩略图每帧删除并重建组件

- 位置：`crates/nekoland-shell/src/policy/layout.rs` 的 `layout_thumbnails`
- 状态：**CONFIRMED**（subagent verify_thumb_churn）
- 现象：overview 期间每轮先 `remove::<ThumbnailRect>()` 所有窗口，再 `insert` 相同值；命令在同步点执行，组件变更检测因此每帧触发，`export_damage` 会持续请求重画。
- 核实补充：实际是每两轮一次 redraw（约 30/s），因为 removal 延后、`set_if_neq` 有时 no-op；更严重的是组件在触摸按下时可能正好不存在，缩略图拖动会被忽略。
- 测试缺口：补 overview 连续 update 不产生 `ThumbnailRect` changed/redraw，以及 Thumbnail Down 到 Motion 之间组件始终存在、拖动不被忽略。

### F-02 取消缩略图拖动后手势卡在 Thumbnail

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `cancel_touch`
- 状态：**CONFIRMED**（subagent verify_thumbnail_cancel）
- 现象：`TouchPhase::Cancel` 只清理 WindowDrag/Divider/Edge/CanvasPan/MultiFinger，Thumbnail 分支落到 `_ => {}`；`end_thumbnail_gestures` 只处理 Up。输出会继续保持 busy，后续触摸被忽略。
- 核实补充：只有同 slot 的下一次 Up 或窗口销毁会偶然清掉；正常 Cancel 没有恢复路径。
- 测试缺口：补 Thumbnail Down 后 Cancel 清空手势、输出 busy 恢复，以及 Cancel 后下一次 Down 正常开始。

### F-03 拖到顶边时提前最大化，而非只显示整屏预览

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `update_window_drag`
- 状态：**FIXED at HEAD（36e7682）**（原 finding 经 subagent verify_drag_maximize 确认）
- 现象：每次 Motion 进入顶边 24 px 就写 `StageCmd::Maximize`，而 `docs/spec/07-ui.md` §3.3 要求拖动时只显示预览框，松手才最大化；对 Split 中的窗口还会提前改变舞台。
- 核实补充：预览在窗口之前渲染且占满工作区，所以会被已最大化窗口盖住；Split 同时被 `activate_single` 替换成 Single。
- 当前代码：位移时不再发 `Maximize`；`finish_window_drag` 在松手越过顶边时发送，新增 `dragging_to_the_top_edge_previews_maximize_before_release`；预览绘制顺序也已调整。保留此条作为回归背景，不再算未修复 finding。
- 测试缺口：已有顶边预览后松手最大化的回归测试；还缺 Split 中拖到顶边只预览/松手最大化、取消拖动不最大化。

### F-04 Split 的 MRU 项被删除时丢失另一个窗口

- 位置：`crates/nekoland-shell/src/stage.rs` 的 `activate_single`、`focus_floating`、`remove`、`take_recent`
- 状态：**CONFIRMED**（subagent verify_split_mru_loss，高严重度）
- 现象：这些方法从 `recents` 中移除 `RecentItem::Split` 后只插入当前窗口；另一个窗口不在 recents 里。`remove` 关闭分屏一侧时还把舞台切到另一侧，但 recents 没有它；`take_recent` 还会把“被拆分的窗口”错误替换成它的搭档。
- 核实补充：spec 06 明确要求退出分屏/关闭一侧时拆回两个 Single。实际可导致 `Split(c,b)`、窗口消失、窗口列表空白；现有测试只断言 mode，没断言 recents。

### F-05 Super+Tab 切换器无法用 Super 松开提交

- 位置：`crates/nekoland/src/bridge/input.rs` 的 `handle_key_binding`、`crates/nekoland-shell/src/policy/key.rs` 的 `handle_key_presses`、`crates/nekoland-shell/src/shell.rs` 的 `switcher_owns`
- 状态：**FIXED at HEAD（13682c1）**（原 finding 经 subagent verify_super_switcher 确认）
- 现象：切换器支持 Alt 和 Super，但 `handle_key_presses` 只处理 Alt 松开；Super 松开被当作普通 Super tap 送入 `SystemMsg::SuperReleased`，可能打开 Launchpad 而不是提交切换器。Super+Tab 期间也没有发 `KeyPressed` 标记 `super_used`。
- 核实补充：松开 Super 必定打开 Launchpad，切换器保持 active；快速松开时 150 ms timer 还会把切换器画在 Launchpad 上。
- 当前代码：`switcher_owns` 处理 Super 松开；bridge 在 Switcher owner 下发送 `SystemMsg::KeyPressed`；新增 shell 单测和 `super_tab_release_selects_previous_window`。保留此条作为回归背景，不再算未修复 finding。
- 测试缺口：已有 Super+Tab 松开选择回归测试；还缺快速按下松开不打开 Launchpad、Alt/Super 混合释放和 Switcher 未显示时的计时器路径。

### F-06 多输出触摸取消使用第一个输出

- 位置：`crates/nekoland/src/bridge/touch.rs` 的 `touch_cancel`
- 状态：**REJECTED（当前不可触发）/ LATENT**（subagent verify_cancel_output）
- 现象：Cancel 时遍历所有 slot，但发送 `OwnedTouch::Cancel` 使用函数参数 `output`（IPC 路径固定传第一个输出），没有使用 `touch_outputs` 里每个 slot 的真实输出；多输出时 shell 会取消错误的 OSK/手势/UI 状态。
- 核实补充：当前 `TouchCommand` 没有 output 字段，`inject_touch` 和 libinput/tablet 路径都只产生绑定第一个输出的 slot，因此没有活着的非首输出 slot；OSK 取消按全局 slot，UI 取消按 entity/slot，唯一受影响的是按输出键控的手势状态。若未来实现 spec 10 的注入 touch `--output`，该缺陷会变得可触发，并可能遗留正确输出的手势 active 状态。建议预先改为从 `touch_outputs` 取每个 slot 的输出，并补双输出 down/cancel 测试。

### F-07 子对话框每轮重建 CanvasRect，形成布局反馈

- 位置：`crates/nekoland-shell/src/policy/layout.rs` 的 `layout_windows`
- 状态：**CONFIRMED（低）**（subagent verify_child_layout_loop）
- 现象：父窗口分支每轮 `commands.entity(entity).insert(CanvasRect(...))`，即使值相同也标记 Changed；`window_layout_changed` 又监听 `Changed<CanvasRect>`，子对话框存在时布局系统可能每轮都被重新触发。
- 核实补充：Bevy 0.20 `insert` 使用 replace 模式并必然推进 changed tick。外部 harness 用真实 `shell_app()` 验证：一个 mapped parent + child 时每帧永久 `+1` 布局运行，移除 `ParentWindow` 后归零。当前没有 redraw 循环，只是每次外部 update 浪费约 0.3–0.4 µs（1 个对话框）到 3.5–4.8 µs（100 窗口）。同时因为先快照 `TargetRect` 再应用 parent target，子窗口会晚一帧追上父窗口。修复不能只改 `set_if_neq`，还需把 `Changed<TargetRect>` 纳入 run condition 或改成 parent-first 的两阶段布局。
- 测试缺口：补 1/100 个对话框连续 update 的布局运行次数为 0、子窗口当轮追上父窗口、移除 `ParentWindow` 后反馈停止。

### F-08 键盘焦点和切换器总是使用第一个输出

- 位置：`crates/nekoland-shell/src/focus.rs` 的 `update_focus`，`policy/ingest.rs` 的 `ingest_switcher`，`policy/key.rs` 的 `handle_key_presses`
- 状态：**CONFIRMED（高，仅多输出）**（subagent verify_multi_output_focus）
- 现象：多输出时 `stages.iter().find_map` / `stages.iter().next()` 没有“当前输出”概念；Canvas 模式还会在所有输出的窗口里取全局最上层。焦点可能落到另一个输出的窗口，切换器也在第一个输出上选最近窗口。
- 核实补充：项目没有 ActiveOutput 资源；`KeyboardFocus`、`Switcher`、`InputState.pointer_location` 都不记录输出。双输出场景中，首输出 A 的 Single 窗口会盖过用户正在使用的 B；Alt+Tab 在 B 上却按 A 的窗口数量/最近项提交，A 为空时甚至无效。bin 的 `sync_keyboard_focus` 还会优先把焦点交给首输出上的 exclusive layer。另发现 `ui_surface_of_kind` 按 kind 全局查一个 surface 后再校验输出，重复 popup/Launchpad 时正确输出的 UI 可能无法触摸。需要统一 ActiveOutput，并在 focus/switcher/layer/UI 查找中按输出过滤。
- 测试缺口：补双输出焦点归属、Alt+Tab 按活动输出计数/提交、首输出无窗口、第二输出 exclusive layer，以及重复 Launchpad/popup 的 `ui_surface_of_kind` 命中。

### F-09 电源对话框和通知气泡固定显示在第一个输出

- 位置：`crates/nekoland-shell/src/ui.rs` 的 `sync_ui_surfaces`
- 状态：**CONFIRMED（中；多输出下电源/确认框偏高）**（subagent verify_ui_output）
- 现象：`active_output` 直接取 `outputs.iter().next()`，`push_power_dialog` 和 `push_banner` 只在它上面创建界面；用户在其他输出操作时，这些界面会出现在错误的屏幕上。
- 核实补充：spec 06 §2 定义活动输出为“最近一次有用户输入的那个输出”；项目没有 ActiveOutput，`new_toplevel` 也用 `outputs.first()`。第二输出打开确认框时，确认框只出现在首输出，键盘焦点还可能在首输出的对话框上。电源对话框实际 surface 是整屏 scrim（`UiSurface.rect` 为整个输出），不能仅用它判断面板内外。修复应让 PowerMenu/Banner 记录打开时的目标输出，或增加统一 ActiveOutput，并补双输出 surface 测试。

### F-10 取消窗口拖动没有移除预览框

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `cancel_touch`，`policy/stage.rs` 的 `apply_layout_commands`
- 状态：**CONFIRMED（中低）**（subagent verify_drag_preview_cancel）
- 现象：取消 WindowDrag 时写 `LayoutCmd::Preview { window: Entity::PLACEHOLDER, ... }`；应用命令时只对 PLACEHOLDER 移除 `SnapPreview`，真实被拖窗口上的预览不会清掉。
- 核实补充：headless harness 复现：拖动到左边缘生成 `SnapPreview`，发送 Touch Cancel 后手势归 Idle，但窗口上的组件仍为 Some，连续空转也不消失。正常 Up 路径使用 `drag.window` 清除，故 Cancel 是唯一坏路径。预览会一直绘制并污染 IPC `snap_previews`。修复：Cancel 使用 `drag.window` 和 `drag.output` 发 Preview(None)。
- 测试缺口：把 headless probe 落成回归测试：拖动到左边缘后 Cancel，窗口 `SnapPreview` 为 None、IPC `snap_previews` 为空，后续 update 不再绘制。

### F-11 电源对话框忽略触点位置，外部按下归属契约不成立

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `touch_on_power_dialog`
- 状态：**PARTIAL / CONFIRMED 契约问题（低）**（subagent verify_power_dismiss）
- 现象：函数参数叫 `_point` 且完全不使用；只要电源菜单打开且输出匹配就返回 `Ui(entity)`，未按 spec 05 §3 第 1 行在对话框外返回 `Dismiss`/取消。
- 核实补充：普通轻点外部仍会由 egui 全屏背景在抬起时产生 `CancelPower` 并关闭，因此“点外部完全不能关闭”不成立；但 owner 契约错误：按下外部应立即 `Dismiss`，而当前只有点击阈值内的抬起才关闭，拖动/按下后移动等场景会保留菜单。`PowerDialog` 的 `UiSurface.rect` 是整屏 scrim，实际面板矩形需由 shell/UI 额外提供。修复后由 `Dismiss -> ClosePowerMenu` 负责关闭，egui 背景点击可作为兜底。
- 测试缺口：补电源菜单打开时外部 Down 返回 `Dismiss`、内部 Down 返回 `Ui`、外部按下后拖动仍关闭，以及点击阈值内外两种抬起。

### F-12 标题栏和 layer surface 命中按 Entity id 排序

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `touch_on_title_bar`、`touch_on_layer`
- 状态：**CONFIRMED（中高；标题栏部分中高，layer 部分中）**（subagent verify_hit_order）
- 现象：重叠时用 `max_by_key(entity)` 选最上层，而 Entity id 与窗口 `Stacking`、layer surface 的 z 顺序无关；可能命中后面窗口的标题栏或下面一层 layer surface。
- 核实补充：标题栏候选完全不读 `SurfaceKind::TitleBar(window)` 对应的窗口 `Stacking`，且标题栏判断早于 `touch_on_window`。后窗标题栏若覆盖在前窗内容下方，点击可见前窗内容仍可能落到后窗标题栏按钮，关闭/最大化错误窗口。Layer 路径先选 Entity 最大的同层 surface 再测矩形，真实可见问题是 Entity 较小的同层 layer 完全漏命中，而非一定命中下层；当前 shell 只返回 bool，实际 surface 由 smithay 再选。最小修复：标题栏与窗口合并按窗口 Stacking 从高到低命中；layer 改成对所有同层矩形 `.any(contains)`，需要精确选择时再补 z/order 组件。
- 测试缺口：补后窗标题栏覆盖前窗内容、Entity id 与 Stacking 相反、同层多个 layer 中 Entity 较小者仍命中。

### F-13 分屏全屏请求未拒绝，退出分屏后会意外全屏

- 位置：`crates/nekoland-shell/src/policy/layout.rs` 的 `layout_windows`、`crates/nekoland/src/bridge/window.rs` 的 `set_fullscreen`
- 状态：**PARTIAL / CONFIRMED（中；仅 Split 全屏部分）**（subagent verify_split_fullscreen）
- 现象：`set_fullscreen` 先发 `ClientMsg::FullscreenRequest` 再检查 Split，shell 仍会写 `WantsFullscreen` 并导出 fullscreen 状态。
- 核实补充：当前 `StageMode::Single` fullscreen 已使用整个输出（`layout.rs` 的 `full`），原记录中“仍取 WorkArea”是过时断言。Split 请求会在消息已入队后才打印“ignoring”，shell 仍写入 `WantsFullscreen(true)`，derive 后在 Split 几何上导出 `fullscreen=true, tiled=true`，顶栏隐藏；退出 Split 进入 Single 后会无新请求地真正全屏。修复应在发消息前拒绝 `on && split`，或由 shell 按舞台状态拒绝并清掉 `WantsFullscreen`；保留 unfullscreen 路径。
- 测试缺口：补 Split 请求 fullscreen 不入队/不写状态、退出 Split 不自动全屏，以及 Single fullscreen/unfullscreen 仍正常。

### F-14 内置文本框焦点把字段实体当作 egui surface

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `active_internal_ui_surface`，`policy/ui_input.rs` 的 `FocusPassword`/`connect_network`
- 状态：**CONFIRMED（高）**（subagent verify_internal_key）
- 现象：`InternalFocus` 存的是 `UiTextField` 实体，但 `active_internal_ui_surface` 直接返回它，`key_owner` 随后把它当 `UiSurface` 实体交给 `key_event_to`；物理键盘字符事件可能静默丢弃，内置密码框无法输入。
- 核实补充：实际比原描述更严重。普通字母、数字、方向键映射成 `egui::Key` 后投给不存在的 surface，`queue_events` 返回 false 但调用方忽略；Backspace 的 xkb 名称是 `BackSpace`，egui 只认 `Backspace`，且 `!text.is_control()` 让 `'\u{8}'` 分支不可达，最终也丢失。只有空格、部分标点和非拉丁字符通过 `text_event_to` 的 `InternalFocus` 特判写入，且使用 raw keysym，Shift/CapsLock 不正确。OSK 路径不受影响，可绕行。测试确认物理 `p/w/a/1/Backspace/方向键` 都不进入字段。修复应分离字段与 surface 路由（如 `KeyOwner::Field { field, surface }`），显式处理 Backspace，使用 modified keysym，并让事件投递失败不再静默。

### F-15 客户端取消 parent 后 ParentWindow 组件不清除

- 位置：`crates/nekoland/src/runtime.rs` 的 `sync_window_info` 与 `crates/nekoland-shell/src/shell.rs` 的 `sync_window`
- 状态：**CONFIRMED（中）**（subagent verify_parent_clear）
- 现象：父 surface 为 `None` 时构造的是外层 `parent=None`，而 `sync_window` 用 `Option<Option<Entity>>` 区分“保持不变”和“清除”。`parent_changed` 传入 `None` 时 shell 保持旧 `ParentWindow`；真正的清除值 `Some(None)` 没有任何调用点。
- 核实补充：Smithay 在 `xdg_toplevel.set_parent(NULL)` 时会明确更新 `data.parent = None` 并回调，因此触发路径合法。窗口会永久继承旧 parent 的布局、焦点、激活、标题栏隐藏和渲染树位置；若旧 parent 不可见，子窗口也可能一起不渲染。父窗口销毁时也没有清理指向它的 `ParentWindow`。
- 修复建议：把 XDG parent 状态显式编码为 `Keep/Clear/Set(Entity)`，或在 `sync_window_info` 中把 `None` 转为 `Some(None)`；父窗口销毁时清理所有指向它的子窗口。补 set-parent-then-clear 的转换、shell 和 testclient 端到端测试。

### F-16 屏幕键盘的第三个触点被多指接管

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `touch_owner`
- 状态：**PARTIAL（中）**（subagent verify_osk_third_touch）
- 现象：`pressed >= 2` 的 TakeOver 判断在 OSK 命中之前；键盘上已有两个触点时第三个触点归 `TakeOver`，而 spec 08 §3 要求键盘每个触点独立。
- 核实补充：纯 OSK 场景当前仍能提交第三个键，因为 `begin_osk_touches` 不检查 owner，会重新把重放的 `Down` 注册为 OSK 触点；没有真正产生三指画布手势。但 owner 契约已被破坏，`take_over` 还会取消已转发给客户端的 touch stream。混合 OSK/客户端触点时可能“客户端输入被取消、手势又起不来”。严重度按键盘完全失效描述会高估。
- 修复建议：先判断是否命中 OSK，再决定 `TakeOver`；接管时排除或显式 Cancel OSK 触点；`begin_osk_touches` 只接受 `TouchOwner::Osk`。补 `pressed=2 + OSK`、三个 OSK 触点及混合触点测试。

### F-17 状态资源无变化也写入，触发全输出重画

- 位置：`crates/nekoland-shell/src/policy/ingest.rs` 的 `ingest_status_messages`、`ingest_app_list` 等
- 状态：**CONFIRMED（中）**（subagent verify_status_churn）
- 现象：电池/网络/蓝牙/音量/背光等相同值也直接赋给 `SystemStatus`（ResMut），`export_damage` 用整资源 `is_changed()`；任一变化会把所有输出排入渲染。`AppList` 同样整表赋值。
- 核实补充：不是固定轮询，而是 D-Bus `PropertiesChanged`、恢复订阅、`.desktop` 文件事件等重复输入触发。BlueZ 任意属性变化都可能只刷新出相同快照；UI 层 hash 通常会跳过 egui 纹理重绘，但完整 render/frame 路径已经执行。Volume/Backlight 当前没有周期性来源，原描述的“周期性”过宽。
- 修复建议：上游按字段 `set_if_neq`/先比较再写；D-Bus 按实际影响字段过滤。补相同 Battery/Network/Bluetooth/Volume/Backlight/AppList 不触发 `RedrawRequest` 的单元、双输出和多事件测试。

### F-18 TimerFired 的每个 key 都重画所有输出

- 位置：`crates/nekoland-shell/src/policy/ingest.rs` 的 `timer_ui`
- 状态：**CONFIRMED（中低，性能/能效）**（subagent verify_timer_redraws）
- 现象：匹配分支结束后无条件调用 `queue_all_redraws`，包括 `KeyRepeat`、`GesturePause`、`LongPress` 等不改变 UI 的 timer。
- 核实补充：`TimerFired` 是广播 Message；`timer_power -> timer_ui -> timer_input` 都会看到同一个 key，所以甚至 `Idle` 等与 UI 无关的 key 也会进入 `_ => {}` 后触发全输出重绘。bin 已拦截 `HeadlessVBlank`、`EstimatedVBlank`、`TransactionDeadline`、`Debounce`。`LongPress` 在 OSK 触点存在时可能改变 UI，`VolumeRepeat`/`KeyRepeat` 也可能间接改变状态，原描述不能一概而论；真正明确无变化的是无效 LongPress、未激活 SwitcherShow、没有匹配手势的 GesturePause。`UiRepaint(entity)` 本应只影响目标 surface 所在输出，却被扩大成全部输出。后续无实际 damage 时 backend 可能跳过 present，但 frame 准备/元素构建成本已经发生。
- 修复建议：删除末尾无条件 `queue_all_redraws`，按 key/目标块选择输出；真正改资源的 key 依赖 `export_damage` 或 `set_if_neq`。Clock 需要单独保留可见顶栏刷新。补单/双输出、音量边界、无 OSK KeyRepeat、无效 LongPress、GesturePause 和 UiRepaint 的 redraw 断言。
- 测试缺口：补单/双输出无变化 KeyRepeat、无效 LongPress、GesturePause、未显示 Switcher、`UiRepaint` 只重画目标输出，以及 Clock 可见顶栏仍重画的测试断言。

### F-19 Configure 导出遗漏 Tiled/取消状态和 bounds

- 位置：`crates/nekoland/src/bridge/ops.rs` 的 `apply_configures`，`crates/nekoland-shell/src/export.rs` 的 `export_configures`
- 状态：**CONFIRMED（中）**（subagent verify_configure_states）
- 现象：`apply_configures` 只在 `activated` 为 false 时 unset Activated，在 `suspended` 为 false 时 unset Suspended；`maximized` 和 `fullscreen` 只有为 true 时 set，没有 false 分支；`tiled` 完全没有写入；`Configure.bounds` 被计算并传入但从未写进 `pending.bounds`。因此从最大化/全屏恢复后客户端仍保留旧状态，分屏窗口也收不到 Tiled，bounds 永远不是工作区约束。
- 核实补充：`activated`/`suspended` 的 false 分支已经正确，原描述把这两项误列为缺陷。`maximized=false`、`fullscreen=false` 未 unset 属实，Smithay 的 `with_pending_state` 会从 last acked 状态克隆，导致小几何配 maximized/fullscreen 状态残留。xdg-shell 没有单一 `Tiled` state，只有四个方向状态；当前 `TargetStates.tiled: bool` 不足以表达方向。初始 configure 确实写入了工作区 bounds，所以“bounds 永远不是工作区约束”不成立；问题是后续普通 configure 不写 bounds，且 `LastConfigured` 不含 bounds，WorkArea-only 变化时甚至不会生成 configure。
- 影响：客户端 CSD/按钮/布局状态错误；Split 客户端不知道内部平铺边；WorkArea 变化后客户端继续用旧 bounds 决定尺寸。修复需双向 set/unset、方向 Tiled、bounds 写入 pending，并把 bounds（最好还有实际 configure size）纳入去重状态。补真实 Wayland client 的状态序列测试；现有 testclient 不记录 states/bounds。

### F-20 Clock timer 只触发一次，顶栏时钟不会继续走

- 位置：`crates/nekoland/src/bridge/runtime_bridge.rs`、`crates/nekoland/src/state/mod.rs`、`crates/nekoland-shell/src/policy/ingest.rs`
- 状态：**CONFIRMED（中）**（subagent verify_clock_timer）
- 现象：`arm_clock_timer` 只在启动和 `set_fullscreen` 时调用；`TimerService::remove_due` 到点会移除 `Clock` deadline，`dispatch_backend_timer` 只把 `TimerFired(Clock)` 送给 shell，`timer_ui` 的 `TimerKey::Clock => {}` 不重新 arm，其他路径也没有。首次整分钟触发后，顶栏日期/时间停在旧值，直到重新启动或全屏切换等少数路径再次 arm。
- 核实补充：真实动态验证为 `00:00 -> 60s 后 00:01，Clock 消失 -> 120s 后仍为 00:01`；任意其他重绘会让顶栏重新采样 `Zoned::now()`，所以问题表现为“有时准、有时停”。`set_fullscreen` 的 re-arm 在 shell 处理消息之前发生，不能可靠修复进入/退出全屏。熄屏恢复只重绘并 arm idle，不会重新 arm Clock；锁屏隐藏顶栏也没有 disarm。进入全屏可能会多留一次隐藏唤醒。
- 修复建议：每轮或状态变化后幂等同步 Clock：顶栏可见且亮屏时 arm 下一个整分钟，否则 disarm；覆盖锁屏、reveal、熄屏/恢复、全屏进出。删掉 `set_fullscreen` 的提前 arm。修 F-18 时必须保留 Clock 对可见顶栏的重绘。补连续两分钟、第一分钟后 armed 状态、恢复、全屏、锁屏和静态空闲唤醒测试。

### F-21 UpdateOutput 只清 ops/redraw，不遵守“先清空再填”

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `Shell::update`，`UpdateOutput::clear`
- 状态：**CONFIRMED（低）**（subagent verify_update_output_clear）
- 现象：`UpdateOutput::clear()` 清 configures、outputs、redraw、ops 和 transaction；但 `Shell::update` 开头只清 `ops` 和 `redraw`，configures/outputs/transaction 依赖调用方在 `apply_update` 之后另行 `shell_out.clear()`。主路径当前会清，但复用同一 `UpdateOutput` 的其他调用方会累积重复 configure/output 或保留旧 transaction，违反 02 §6 的 API 约定。建议直接调用 `out.clear()`，并测试连续两次 update 的复用场景。
- 核实补充：当前唯一生产调用链 `after_dispatch` 确实在 `apply_update` 后 `shell_out.clear()`，且 `apply_update` 本身会 take 大部分字段，所以生产路径没有实际泄漏。问题主要是公共 API 契约和测试复用时的残留；若干测试复用同一 `out` 却只断言 World，未覆盖该行为。
- 修复建议：`Shell::update` 开头改成 `out.clear()`；之后可删除 bin 侧重复 clear。补五字段哨兵值和连续两轮复用测试。

### F-22 Shell 的 popup_constraint/set_ui_rect 和部分 Handles 是未完成 API

- 位置：`crates/nekoland-shell/src/shell.rs`、`crates/nekoland/src/handles.rs`
- 状态：**CONFIRMED（中高）**（subagent verify_shell_dead_api）
- 现象：`popup_constraint` 忽略实体，固定返回 `800×600`；`set_ui_rect` 在全树没有调用方；`Handles.last_configured` 和 `Handles.runtime` 只有写入/删除，没有读取（`last_configured` 与组件 `LastConfigured` 还形成两份事实）。这些是 U0 过渡 API/死代码，不能作为已实现的 popup 约束或界面矩形回写。
- 核实补充：`popup_constraint` 完全没有调用方，`new_popup` 甚至丢弃 `PositionerState`；popup 当前不按输出/工作区约束。`set_ui_rect` 也没有调用方，而 shell 生成的菜单命中矩形和 bin 实际渲染锚点已经错位：除 Wi-Fi 外菜单 x 固定为 8，右侧 IME/Battery 菜单实际可能渲染到约 x=360–408，点击视觉菜单项会被判成外部 `Dismiss`；触摸屏 IME 第 3 行还超出 shell 固定两行高度。只补 `set_ui_rect` 调用不够，`sync_ui_surfaces` 下一轮会覆盖实测 rect。`Handles.last_configured` 实际只有声明和删除、没有写入；`Handles.runtime` 只是 `entity.to_bits()` 的自映射，完全无读取。
- 影响：右侧菜单/IME 菜单在真实触摸下可能不可用，popup 可越界。修复需统一菜单渲染/入坐标/命中 rect 的事实源，并让 `sync_ui_surfaces` 不覆盖实测 rect；popup constraint 接入 `new_popup`/`reposition_request`。删除 `Handles` 两个死字段。补视觉位置点击、IME 三行、边缘 popup 和 rect 回写测试。

### F-23 shell 仍同步读写文件，违反 02 §6/U0-24

- 位置：`crates/nekoland-shell/src/osk.rs` 的 `state_path/load_state/save_state/load_overrides/load_user_overrides`，`crates/nekoland-shell/src/shell.rs` 的 `new`
- 状态：**CONFIRMED（中）**（subagent verify_shell_osk_io）
- 现象：`Shell::new` 直接调用 `osk.load_user_overrides()` 读取 `$XDG_CONFIG_HOME/nekoland/osk`；`state_path/load_state/save_state` 也在 shell crate 中，bin 只是调用它们。plan U0-24 明确要求屏幕键盘状态由 bin 读出、经 `Shell::new` 参数传入，保存走 `OskOp::SaveState`，并删掉 shell 文件读写。当前实现没有完成该分层，策略 crate 仍承担文件 I/O。
- 核实补充：运行时 `osk.toml` 的启动读取已经由 bin 触发，但 `Shell::new` 仍扫描用户 override 目录；`OskOp::SaveState` 的路径处理和写文件仍调用 shell helper。保存只在抬手/切形态时发生，不是每帧，但同步 I/O 在主线程。任何库/测试构造 `Shell` 都会隐式访问真实用户目录；测试只重定向 `HOME`，未隔离 `XDG_CONFIG_HOME`/`XDG_STATE_HOME`。`docs/metrics.md` 关于“shell 文件读写已删除”的记录与当前代码不符。
- 修复建议：把路径、TOML 文件读写和 override 扫描移到 bin；`Shell::new` 只接收已解析的 `OskState` 和布局数据，`OskLibrary` 提供纯注入接口。保留 `OskOp::SaveState`，由 bin 写盘。补重启恢复、坏文件、override 优先级和“shell 生产代码无文件 I/O”的结构测试。

### F-24 移动/拔出输出时子对话框不跟随父窗口

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `despawn`，`crates/nekoland-shell/src/policy/stage.rs` 的 `move_to_output`
- 状态：**CONFIRMED（中高，仅多输出）**（subagent verify_child_output_migration）
- 现象：输出移除时只从 `Stage.mode` 和 `recents` 收集并发送 `StageCmd::MoveToOutput`，`move_to_output` 也只给目标 window 插入 `OnOutput`。带 `ParentWindow` 的子对话框不在 stage/recents 中，仍指向已移除的输出；`layout_windows` 因找不到输出直接跳过，子对话框随后不可见/不可布局。IPC/窗口菜单移动父窗口时同样不迁移子窗口。
- 核实补充：输出移除路径的父窗口会移动，子窗口不移动；IPC 移动父窗口同样如此。子对话框不一定消失，可能停在旧坐标、冻结，或因 `add_child_windows` 不看子窗口自己的 `OnOutput` 而显示在新/旧输出重复。迁移后 `window_layout_changed` 只监听 `Added<OnOutput>`，而 `insert` 替换已有组件只触发 `Changed<OnOutput>`，因此布局可能根本不会重跑。窗口菜单“移到另一个显示器”当前未实现，属 PARTIAL 子路径。嵌套子窗口在 protocol/model 中允许，但渲染/focus 只处理一层，Canvas 还会把子窗口当根窗口重复追加。
- 修复建议：`MoveToOutput` 递归收集 `ParentWindow` 子树，整树写同一目标输出；只把根加入目标舞台，保持相对父子布局。输出移除先收集根再迁移子树。布局 run condition 增加 `Changed<OnOutput>`。补双输出父+子移动、拔出、IPC 和嵌套/单层策略测试。

### F-25 事务收集未排除 Unmapped 窗口

- 位置：`crates/nekoland/src/transaction.rs` 的 `begin`
- 状态：**CONFIRMED（中低）**（subagent verify_unmapped_transaction）
- 现象：事务成员查询是 `With<Window>, With<OnOutput>`，没有 `Without<Unmapped>`；一个已经取消映射但仍有 `TargetRect`/`LayoutRect` 的窗口若尺寸不一致，会被加入事务并等待 configure/commit，直到 300 ms deadline。隐藏窗口不应阻塞可见布局切换。
- 核实补充：普通初始 `Unmapped` 窗口通常矩形一致，不会触发；真正的路径是客户端提交空 buffer/最小化后，unmapped 实体仍保留句柄和尺寸差。`export_configures` 排除 unmapped，所以该成员永远收不到 serial、永远不 ready；混合事务只能等 300ms deadline。全 unmapped 事务会在 `record_configures` 的“no configure sent”立即结束。事务开始后成员才 unmapped 时，仅给 `begin` 加过滤不够；还需从事务移除并释放 barrier。正常 `toplevel_destroyed` 路径会 `remove_window`，不必然多等。
- 影响：同一输出上的分屏、旋转、OSK 事务在 unmapped 尺寸差未修复时可能重复多等 300ms。修复：`begin` 加 `Without<Unmapped>`，unmap 转换时从 active transaction 移除/完成，补 unmapped 成员不进入事务、mapped 成员仍等待、事务中 unmap 立即释放和销毁移除测试。

### F-26 多条输入路径固定选择第一个输出

- 位置：`crates/nekoland/src/bridge/input.rs` 的 `inject_pointer`/`handle_internal_key`，`crates/nekoland/src/bridge/input_device.rs` 的 `system_swipe_output`、tablet/absolute pointer 路径，`crates/nekoland/src/bridge/touch.rs` 的 IPC touch
- 状态：**CONFIRMED（高，仅多输出）**（subagent verify_first_output_inputs）
- 现象：IPC 触摸、IPC 指针、触控板 SwipeMsg、libinput tablet 和绝对指针路径都使用 `state.outputs.first()`；键盘内部焦点文本路径也取第一个输出。只有真实设备触摸通过 `touch_outputs` 保留实际输出。多输出时第二块屏幕上的手势、平板笔、绝对指针和注入输入会作用到首输出。
- 核实补充：原描述“真实触摸保留实际输出”是错的；libinput 触摸先按设备映射算出 output，随后丢弃，只保留坐标并重新走 `inject_touch` 首输出，因此真实触摸也串屏。IPC wire type 没有 output。物理触摸、相对指针、绝对指针、tablet、swipe 都受影响；内部键盘和 OSK outcome 的 output 参数当前下游未使用，属潜在问题。`new_toplevel` 和无显式 `wl_output` 的 layer surface 也固定首输出，归入 ActiveOutput 缺陷。
- 修复建议：统一 `ActiveOutput`/`InputTarget`；空间事件带真实来源输出，非空间事件用最近活动输出；libinput 内部事件与 IPC wire type 分离并支持输出选择。触摸 `map_touch_position` 返回 `(output, point)` 并逐 slot 保存；指针保存当前输出；swipe Begin 用活动/指针输出；tablet 在 proximity 时确定输出并沿用。补双输出触摸、指针、swipe、tablet、IPC --output、未知输出和 new_toplevel 测试。

### F-27 Osk 配置缓存放在 Local 中

- 位置：`crates/nekoland-shell/src/osk.rs` 的 `apply_shell_config_system`
- 状态：**PARTIAL（低）**（subagent verify_osk_local_cache）
- 现象：system 用 `Local<Option<OskConfig>>` 缓存上次配置，而不是从 `Res<ShellConfig>` 的变更检测或显式资源读取。该项目 R-ECS-2 明确禁止把跨 system 状态藏在 Local；这里虽只是同一 system 的派生缓存，但与“配置变化由 Changed 驱动”的模型不一致，且无法被其他 system/测试观察。
- 核实补充：`Local` 确实是跨帧、system 私有状态，但只要 system 注册不变就能持久；它不直接命中“跨 system”的 R-ECS-2 条件。`ShellConfig` 写入已经 `set_if_neq`，读取端又比较窄的 `OskConfig`，因此常规配置不会每轮重放；`Shell::new` 与首次 update 会各应用一次，属一次性冗余。若只换成 `Changed<ShellConfig>`，任何无关配置变化都会重置 OSK 的 layer/shift 并触发全输出重绘，反而退化。附带发现 `height_landscape = NaN` 能通过配置校验，NaN != NaN 会让缓存失效并每轮重放。
- 修复建议：在 `Osk` 内保存 `applied_osk_config` 快照，用 `ShellConfig::is_changed()` 做快路径并仍比较快照；校验拒绝非有限 OSK 高度。补热重载同轮生效、无关配置不重置、相同配置多轮不重放和 NaN 测试。

### F-28 指针按钮处理忽略按钮种类，标题栏单击被当成拖动/双击

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `begin_pointer_button`、`end_pointer_button`、`handle_pointer`
- 状态：**CONFIRMED（高，仅指针/触控板）**（subagent verify_pointer_buttons）
- 现象：`OwnedPointer::Button { button: _ }` 完全不区分 Primary/Secondary/Middle；按下标题栏都会进入 `WindowDrag`，右键/中键也会改变 Stacking 并可能拖窗。`end_pointer_button` 把 `Duration::ZERO` 传给 `finish_window_drag`，所以所有指针标题栏点击的 `last_title_click.when` 都是 0，任意两次点击都会被判为 300 ms 内双击，可能意外最大化/还原。
- 核实补充：物理鼠标/触控板与 IPC 都走同一路径；标题栏正文/空白区、缩放边缘、Split 分隔条都会把右键/中键当左键。关闭/最大化按钮区会被 `Ui(entity)` 拦截，但 egui title bar 只处理主键，右键在该区域也无动作。`Duration::ZERO` 让时间条件恒真；仍保留同窗口、<16px、移动≤10px 条件。右键/中键也会写入 `last_title_click`，并可能污染触摸双击记录。指针路径的 Stage owner 还会先发 `FocusFloating`，在 Single/Split 下把舞台拉回 Canvas。
- 影响：标题栏右键窗口菜单失效，中键可拖窗/缩放/改分屏比例，普通慢速第二次单击可能最大化；真实规范双击反而难区分。修复：只让 Primary 启动移动/缩放/分隔条手势，Secondary 在标题栏走窗口菜单且不 raise，Middle 忽略；记录实际按下按钮并在同按钮释放时结束手势；用 `FrameClock` 传入真实时间，只让 Primary 更新 last click。补右键标题栏、慢速二次点击、按钮释放交叉、Single/Split 舞台不退出等测试。

### F-29 Cancel 会无条件结束 CanvasPan/MultiFinger 手势

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `cancel_touch`
- 状态：**PARTIAL / LATENT（低）**（subagent verify_cancel_gesture_slots）
- 现象：`OutputGestureKind::CanvasPan(_) | MultiFinger(_) => Idle` 没有校验取消的 slot 是否属于该手势；同输出上未参与手势的触点 Cancel 也会把正在进行的 CanvasPan/MultiFinger 清掉。Edge/Divider/WindowDrag 都做了 slot 校验，只有这两类没有。
- 核实补充：当前所有 `OwnedTouch::Cancel` 都来自 bridge 的全局 `touch_cancel`，会同时取消所有活动 slot，因此“单独取消非成员、留下成员”的生产路径不可达；若未来输入后端支持 per-contact cancel，就会提前结束手势并留下 active 残留。另一个当前可达的实际问题是：CanvasPan/MultiFinger 的 `centroid()` 使用完整 `OutputGesture.active`，而 Motion 只用 `slots.contains` 过滤事件；第 4/5 个未加入 slots 的触点会扭曲质心。`cancel_touch` 对 MultiFinger 只设 Idle，不清理 Launchpad/WindowList 中间进度。
- 修复建议：按 `slots.contains(&touch.slot)` 校验 Cancel，明确成员取消是移除后继续还是整体 abort；质心只用手势成员；取消 MultiFinger 时清理相关进度。补非成员 Cancel、额外第 4/5 指 Motion 和全局 Cancel 测试。

### F-30 Maximize/Restore/ToggleMaximize 没有启动布局事务

- 位置：`crates/nekoland-shell/src/policy/stage.rs` 的 `apply_stage_layout_command`
- 状态：**CONFIRMED（中）**（subagent verify_maximize_transaction）
- 现象：`SetSplitRatio`/`LeaveSplit`/enter_split 会设置 `PendingTransaction`，但 `Maximize`、`Restore`、`ToggleMaximize` 只改 `StageMode`，不设置事务。随后 `sync_layout_rects` 看到 transaction 为空，直接把 `LayoutRect` 设成新的 `TargetRect`，即使尺寸发生变化，违反 R-SHELL-1“尺寸变化等 configure ack”；客户端仍显示旧 buffer，但输入/命中已用新矩形，可能出现一帧错位。
- 核实补充：configure 仍会正常导出；错误是 `LayoutRect` 提前生效。客户端未提交新 buffer 时错位会持续，慢客户端/忽略 configure 没有 300ms 事务兜底。从 Single→Canvas、Split→Canvas 都可能同时改变多个窗口尺寸；同尺寸/纯位置变化不违反规则。`queue_layout_transactions` 只监听 WorkArea/WantsFullscreen，不监听 OutputStage；应在 `layout_windows` 后、`sync_layout_rects` 前按尺寸差和输出入队，或至少在成功的三个 stage 分支按实际 mode 变化设置事务。
- 修复建议：增加尺寸差事务检测（排除 Unmapped），不要只靠 export 阶段；补 Canvas 小窗→Maximize、Single→Canvas、Split→Canvas、同尺寸最大化和忽略 configure 的 300ms 测试。

### F-31 Single/Split 下子对话框无法命中

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `touch_on_window`
- 状态：**PARTIAL（中）**（subagent verify_child_hit_stage）
- 现象：`touch_on_window` 对非 Canvas 只接受 `stage.0.mode.windows()` 中的实体；Single/Split 的 windows 只包含根应用窗口，`ParentWindow` 子对话框不在其中。渲染和焦点会加入子对话框，但触摸/指针命中会落到后面的 Stage，子对话框无法接收输入。
- 核实补充：`TouchOwner::Client` 不带实体，bridge 之后会用 `focus_under` 递归解析 `ParentWindow`，所以子窗口本身不一定被排除；真正的主因是根窗口 raise 后 `Stacking` 不跟随子层级，`focus_under` 用扁平的 `(Stacking, Entity)` 排序，父窗口会先命中子窗口。Canvas 首次能点子窗口，父窗口 raise 后同一位置变为父窗口命中；Single/Split 中通常持续命中父窗口。父标题栏也会先于子窗口命中，遮住子窗口顶部。Single 中点击客户端内容还会经 `interacted_with -> focus_floating` 退出 Single，是独立缺陷。嵌套孙窗口在渲染层也没有递归加入。
- 影响：服务端装饰窗口的子对话框可见却可能不可交互，Split 中稳定失效，Canvas 中第一次后失效；应让渲染、`focus_under` 和 titlebar 命中共享 `(root_stacking, depth, entity)` 层级；`touch_on_window` 至少覆盖溢出父矩形的子窗口。`interacted_with` 在 Single 下不应切回 Canvas。补 Canvas 连续两次、Split/Single 中心点击、指针、父标题栏遮挡、超大子窗口和嵌套测试。

### F-32 子对话框 initial_configure 仍给默认浮动尺寸

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `initial_configure`
- 状态：**CONFIRMED（中低）**（subagent verify_child_initial_configure）
- 现象：初始 configure 统一使用工作区 72%×62% 的浮动尺寸，没有读取 `ParentWindow`；spec 06 §2.2 要求子对话框初始尺寸填 0，让客户端自己决定。若 parent 在第一次 commit 前已同步，仍会收到错误的初始尺寸，之后才被 child layout 改成目标尺寸。
- 核实补充：`parent_changed` 在 testclient 的 `set_parent` 后立即写 `ParentWindow`，第一次 commit 前通常已存在；实测 dialog 收到 `460x280` 初始 configure，随后才修正。若客户端采纳该尺寸，会变成持续错误大小而不是一帧抖动；若客户端自己提交 320×240，则服务器会重排但客户端已按错误 bounds 构造内容。当前 `handlers.rs` 和 `initial_configure` 还把 0 钳到 1，必须同时移除零尺寸路径的 `max(1.0)`；`bounds` 仍是工作区。
- 修复建议：`initial_configure` 检测 `ParentWindow`，子对话框返回/记录 0×0 客户端尺寸，保留工作区 bounds 和 activated；子窗口的 Canvas/Target/Layout/LastConfigured 不应先写默认外框。补首次子对话框 configure=0×0 的 testclient 记录和采纳初始尺寸的测试。

### F-33 用户活动唤醒只发 Op，不更新 shell 的 Power 状态

- 位置：`crates/nekoland-shell/src/policy/ingest.rs` 的 `ingest_activity`，`crates/nekoland/src/power.rs` 的 `set_state`
- 状态：**PARTIAL / 实际后果更高**（subagent verify_activity_power_state）
- 现象：`ingest_activity` 更新 `Power.last_activity` 后只在 Dimmed 时 push `Op::SetPower(Active)`，没有写回 `ResMut<Power>.state`；bin 的 `power::set_state` 只操作输出/定时器，也不写 shell 的 `Power`。因此 shell 仍认为处于 Dimmed，idle timer 仍按旧睡眠时间推进，下一次活动可能重复触发 Op。
- 核实补充：`handle_idle` 也只 push Op、不写 `power.state`，所以正常路径下 shell 不会进入 Dimmed；实际问题是自动调暗/熄屏/挂起状态从未写回。Dimmed 时重复 Op 成立，但“idle timer 按旧睡眠时间”不准确；活动会更新 last_activity。开启 `dim_after` 后 bin 读到的 shell 仍是 Active，`arm_idle` 可能算出 0 timeout，形成 immediate Idle 循环。Off/Suspending 下用户活动本来就应被过滤，不重复 Op。默认三个时长都是 0 所以默认不触发。
- 修复建议：让 shell 成为 Power.state 唯一写者：ingest_activity 在 Dimmed 且时钟非零时先写 Active；handle_idle 在 push Op 前写 next；用 set_if_neq/比较避免重复 Op。`arm_idle` 直接读 shell 的 last_activity，set_state 不再猜 previous。补 Active→Dimmed→Off、Dimmed+Activity、重复 Op、0 延迟 timer 和 Off/Suspending 不唤醒测试。

### F-34 子窗口渲染追加在所有根窗口之后

- 位置：`crates/nekoland/src/bridge/frame.rs` 的 `visible_windows`/`add_child_windows`
- 状态：**CONFIRMED（中高）**（subagent verify_child_render_order）
- 现象：Canvas 先按 Stacking 排所有根窗口，再把所有满足 parent 在 result 中的子对话框统一 append 到末尾；后台父窗口的子对话框因此会画在每个前台根窗口之上。spec 06 §1 要求子对话框跟着父窗口的前后台关系。
- 核实补充：Canvas 查询没有 `Without<ParentWindow>`，所以子窗口先作为普通窗口排一次，再被 `add_child_windows` 追加一次，实际绘制两次；Single/Split 的根列表只含根窗口，正常直接子窗口只追加一次。Canvas 后台父窗口的子对话框会盖住前台根窗口；Split 中左侧子窗口可覆盖右侧。headless probe 中 2 个真实窗口被报告为 3 个 frame windows。子窗口没有标题栏，追加后会盖住根标题栏；modal dim 也可能被后台子窗口影响。`focus_under` 的扁平 Stacking 命中与渲染顺序相反。
- 修复建议：Canvas 根集合加 `Without<ParentWindow>`；shell 提供统一父子树遍历，按 `(root_stacking, depth, sibling_stacking/entity)` 先序展开，每个父内容+标题栏后递归子窗口，过滤子 `OnOutput`/`Unmapped` 并去重。渲染、focus_under、titlebar 命中、derive_window_states、键盘焦点共享同一树。补双根+后台子窗口截图、可见窗口数量、连续点击、嵌套、跨输出、modal dim 和帧回调测试。

### F-35 despawn 先销毁实体再发 Destroyed，舞台/MRU 无法清理

- 位置：`crates/nekoland-shell/src/shell.rs` 的 `despawn`，`crates/nekoland/src/handlers.rs` 的 `toplevel_destroyed`，`crates/nekoland-shell/src/policy/ingest.rs` 的 `destroyed`
- 状态：**CONFIRMED（中高）**（subagent verify_despawn_order）
- 现象：`toplevel_destroyed` 调用 `Shell::despawn`；`despawn` 立即 `entity_mut(entity).despawn()`，之后才写 `ClientMsg::Destroyed(entity)`。下一次 `IngestSet` 处理 `Destroyed` 时实体已经不存在，`destroyed` 里的 `windows.get(entity)` 必定失败，因此无法取得 `OnOutput`、无法调用 `stage.remove(entity)`。`StageMode::Single`/`Split`/`recents` 会继续引用已销毁实体。
- 核实补充：Bevy `World::despawn` 立即生效，`Destroyed` 最早下一轮 update 才处理；headless probe 已复现 Single、Split、Canvas 和 pre-enqueued Destroyed 都留下 dead entity。只调整消息写入顺序无效，必须让 `destroyed` 不依赖活实体。Single 关闭后输出可能只剩背景；Split 半屏空白；Canvas 切换器出现空标题 dead 卡片；焦点丢失而不是崩溃。父窗口销毁后存活子窗口仍保留 dead `ParentWindow`，焦点可能落到不可见子窗口。
- 影响：普通关闭 Single/Split 窗口即可触发，直接导致空白/半屏和焦点丢失。与 F-04 联动：修好 F-35 让 `stage.remove` 生效后，现有 Split 分支会触发 F-04 的 MRU 丢失。
- 修复建议：`destroyed` 遍历所有 `OutputStage` 调 `remove(entity)`，不再依赖活实体/OnOutput；同时修 F-04 的 Split MRU；父窗口销毁时递归关闭/清理子窗口或移除 dead `ParentWindow`，并保证焦点不指向不可见子窗口。补 Single/Split/Canvas/Overview 和父子销毁测试。

### F-36 顶栏应用名和窗口菜单使用不完整的窗口集合

- 位置：`crates/nekoland/src/bridge/top_bar.rs` 的 `top_bar_app_name`，`crates/nekoland/src/bridge/menu.rs` 的 `menu_window_rows`
- 状态：**CONFIRMED（中高）**（subagent verify_topbar_window_menu）
- 现象：`top_bar_app_name` 在 World 中取“第一个 `activated` 的窗口”，不看 `StageMode::focused()` 或 `Stacking`；Canvas 中所有窗口 activated，Split 中两侧都 activated，因此可能显示后台窗口或非焦点侧应用名。`menu_window_rows` 用 `StageMode::windows()` 收集窗口；Canvas 返回空 Vec，Single 只有一个，Split 只有两个，和“窗口菜单列出所有窗口”不一致；Canvas 下窗口菜单模型为空，可能整块不渲染。
- 核实补充：Canvas 下 rows 全空，`build_menu` 因 `rows.is_empty() && detail.is_none()` 直接不创建纹理，窗口菜单完全不可见。当前顶栏甚至没有“窗口”按钮；`WindowMenuRequest` 还会先发 `FocusFloating`，把 Single/Split 打回 Canvas，再打开空菜单。`pos` 被丢弃，标题栏右键锚点也退到顶栏左下。窗口菜单应列出“这个应用”的所有窗口，当前 `mode.windows()` 还会把 Split 中另一应用列进来，并缺“移到另一个显示器”项；`app_display_name` 回退 title 而非 app_id。
- 修复建议：shell 提供按 output 的前台/焦点窗口只读查询：Single 用 Single，Split 用 focused 侧，Overview 不显示，Canvas 选该输出上已映射根窗口的最大 Stacking（Entity 稳定 tie-break）。窗口菜单按目标 app_id 查询同应用根窗口，保存目标窗口/锚点，不改变舞台；顶栏增加“窗口”入口。补 Canvas/Split/Overview、Stacking、后台同应用、Unmapped/子窗口和菜单纹理测试。

### F-37 标题栏一按下就 FocusFloating，Single/Split 立即退出

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `begin_window_drag` 和 `finish_window_drag`，`crates/nekoland-shell/src/stage.rs` 的 `focus_floating`
- 状态：**CONFIRMED（高）**（subagent verify_titlebar_focus_floating）
- 现象：标题栏触摸/指针按下时，`begin_window_drag` 立即发 `StageCmd::FocusFloating`；`finish_window_drag` 在移动距离不超过 10px 的单击路径也发 `FocusFloating`。`Stage::focus_floating` 无条件把 `mode` 设为 `Canvas`。因此 Single/Split 中即使只是按下或单击标题栏，也会在拖动阈值/松手之前退出当前舞台；Split 的另一侧随即消失。规范的恢复/分屏转换只应由拖动超过 24px 或明确的舞台命令触发。
- 核实补充：触摸和指针路径都在 Down/Press 当轮发出；PolicySet 同轮消费，没有模式守卫。Single 立即回 Canvas；Split 两侧都回 CanvasRect，MRU 仍保留 Split 项。`WindowDrag.origin` 在退出前取最大化/半屏的 LayoutRect，短拖动 Motion 还可能把 Full/Split 尺寸写进 CanvasRect。双击语义也被破坏；缩放边缘同样误触发。`FocusFloating` 在 mapped/Overview 等合法路径仍需要 Canvas 语义，不能全局删除。
- 修复建议：新增“只聚焦/置顶、不改 mode”的 StageCmd；Canvas 更新 MRU+raise，Split 用 focus_side+raise，Single 只 raise/MRU。删除按下和 `<=10px` 单击路径里的 FocusFloating；超过 24px 才 Restore，并保留按下前 CanvasRect。补 Single/Split Down、Up、短拖动、24px 边界、双击、两侧和 Cancel/缩放边测试。

### F-38 全屏时 WorkArea 仍扣减顶栏高度

- 位置：`crates/nekoland-shell/src/policy/layout.rs` 的 `layout_work_areas`
- 状态：**PARTIAL / 核心 CONFIRMED（中低）**（subagent verify_fullscreen_workarea）
- 现象：`layout_work_areas` 对每个有 `OutputStage` 的输出无条件用 `status_height` 把 `WorkArea.y` 推到顶栏下方；它没有读取 `StageMode::Single` 的 fullscreen / `TargetStates.fullscreen`，也没有把顶栏可见性纳入计算。全屏窗口的 `TargetRect` 由 `layout_windows` 用 `full` 覆盖，所以窗口本身铺满；但 `WorkArea` 仍是顶栏内缩的矩形。子对话框、OSK 缩小工作区、IPC `work_area`/bounds 和事务在 fullscreen 下会继续使用错误工作区。
- 核实补充：spec 06 §4 的 WorkArea 定义是全屏取消顶栏扣减，layer-shell 独占区仍保留；`TargetRect` 整屏是另一条规则。实测 640×480 无 layer 全屏 WorkArea 仍是 `[0,28,640,452]`，正确应为 `[0,0,640,480]`；exclusive 10 时仍从 28 开始，顶栏错误压过独占区；全屏+停靠 OSK 下为 253 而非 281。子对话框不会整体下移，WorkArea 只限制最大尺寸；只有超大对话框会被错误压小。初次 configure bounds 读 WorkArea，所以全屏新窗口 bounds 会错；后续 bounds 因 F-19 根本没写入。reveal 顶栏不应重新扣工作区。
- 修复建议：`layout_work_areas` 读取输出前台 root 的 fullscreen（优先 WantsFullscreen，避免 TargetStates 晚一帧），`bar_inset = if locked/power_off/foreground_fullscreen {0} else {status_height}`；`top=zone.y.max(bar_inset)`。注意 `queue_layout_transactions` 当前先检查 WorkArea，可能把全屏原因改成 work area。补全屏/无 layer、exclusive 10/50、reveal、退出、OSK、36px 密度、超大子对话框和初次 bounds 测试。

### F-39 Single 中客户端内容触摸会退出 Single

- 位置：`crates/nekoland-shell/src/policy/ingest.rs` 的 `interacted_with`，`crates/nekoland-shell/src/stage.rs` 的 `focus_floating`
- 状态：**CONFIRMED（高）**（subagent verify_child_hit_stage 的独立发现）
- 现象：`ClientMsg::InteractedWith` 到达时，`interacted_with` 只特殊处理 Split，其他模式都调用 `stage.focus_floating(entity)`；`focus_floating` 无条件把 mode 设为 `Canvas`。因此 Single 中任何触摸/点击落到客户端内容，都会在第一次交互时把最大化窗口还原成浮动窗口。
- 核实补充：subagent 在核对 F-31 的子窗口命中路径时独立确认：非 Split 分支没有模式守卫，`focus_floating` 的 `self.mode = StageMode::Canvas` 也无条件执行；正常客户端内容 Down 即可触发。
- 影响：Single 的“最大化”状态不能承受一次正常点击；子对话框交互也会触发，和 F-31/F-37 叠加。规范只要求 Split 时切 focused side，Canvas 时前置；Single 的点击不应改变舞台。
- 修复建议：`interacted_with` 对 Single 只更新 MRU/Stacking/焦点，不调用 `focus_floating`；如果要在 Canvas 之外前置，使用专门的 “focus without mode change” 路径。补 Single 内容单击、子对话框单击和 MRU 顺序测试。
- 测试缺口：补 Single 根窗口/子对话框内容 Down、Up 后 mode 仍为 Single，MRU 和 Stacking 正确更新；指针与触摸各一条。

### F-40 子窗口没有跟随父窗口的 Stacking，命中顺序与渲染顺序相反

- 位置：`crates/nekoland/src/bridge/gesture.rs` 的 `focus_under`，`crates/nekoland-shell/src/shell.rs` 的 `touch_on_title_bar`/`touch_on_window`，`crates/nekoland/src/bridge/frame.rs` 的 `add_child_windows`
- 状态：**CONFIRMED（中）**（subagent verify_child_hit_stage）
- 现象：渲染把子对话框追加到根窗口之后（视觉在上），但 `focus_under` 只按所有窗口的 `Stacking` 扁平排序；raise 根窗口时没有同步 raise 子窗口。父窗口 Stacking 更高后，子窗口可见却命中父窗口。父标题栏也先于子窗口命中；Single/Split 中更明显。
- 核实补充：subagent 对照 `add_child_windows` 与 `focus_under` 后确认两边使用不同的顺序模型：渲染是“根之后追加”，命中是扁平 `(Stacking, Entity)`；raise 只改根窗口，子窗口的 Stacking 不跟随。
- 影响：子对话框不可交互或只有第一次可交互；F-31 的“命中落到 Stage”只在子窗口溢出父矩形等边缘情况成立。修复：raise 时同步提升子树，或渲染/命中统一用 `(root_stacking, depth, entity)`；标题栏命中先测试覆盖它的子窗口。
- 测试缺口：补 Canvas 中父窗口 raise 后连续两次点击子窗口、Single/Split 中心点击、父标题栏覆盖子窗口、嵌套子窗口和双输出用例。

### F-41 CanvasPan/MultiFinger 质心包含未加入手势的触点

- 位置：`crates/nekoland-shell/src/policy/input.rs` 的 `centroid` 调用，`begin_touch_gestures`/`update_canvas_pan`/`update_multi_finger_touch`
- 状态：**CONFIRMED（中低）**（subagent verify_cancel_gesture_slots）
- 现象：CanvasPan/MultiFinger 建立时把当时的 `active` 复制到 `slots`，但之后 `centroid(&output_gesture.active)` 使用完整 active；第 4/5 个未加入 slots 的触点仍会改变质心。Motion 事件虽然按 `slots.contains` 过滤，质心在过滤前已偏移。
- 核实补充：subagent 确认 Motion 只把 `slots.contains` 的事件交给手势更新，但 `centroid` 读取的是完整 `active`；建立手势后新增的额外触点会进入质心计算，属于当前可达的漂移路径。
- 影响：多指手势在额外触点出现后跳变/漂移；当前不是 Cancel 路径，但会污染手势进度。修复：质心只计算手势成员（按 slots 过滤 active），并补额外触点 Motion 边界测试。
- 测试缺口：补手势开始后第 4/5 指 Motion 时质心/进度不跳变、非成员 Cancel 不影响手势，以及全局 Cancel 清空进度。

### F-42 TtyBackend::output_entity 是无调用方的公开 World 读接口

- 位置：`crates/nekoland/src/backend/tty.rs:321`
- 状态：**PARTIAL（低，死代码/API 卫生）**（subagent verify_backend_output_entity）
- 现象：`TtyBackend::output_entity` 遍历 `state.outputs` 并对每个实体调用 `state.shell.world().get::<OutputInfo>`，按名称返回输出实体；全仓库没有任何调用方。
- 核实补充：`rg '\.output_entity\s*\('` 零命中，定义是唯一代码引用；但 `lib.rs` 公开 `backend`、`backend/mod.rs` 公开 `tty`、方法本身也是 `pub`，因此删除属于仓库外 API breaking，尽管内部编译不受影响。`Shell::world()` 的只读访问是规则允许的，问题只是 spec 01 要求 Shell 接口调用集中在 `bridge/`，此处位于 backend；当前输出注册/注销不变量下没有悬空或 panic 风险。该实现还重复了 `output_entities` 的 O(n) 查找并忽略 `self`。
- 影响：当前无运行时影响；它扩大了 bin 侧 World 访问面、与 `bridge/` 归口不一致，并可能让后续调用绕过现有的输出查找约定。
- 修复建议：若无仓库外消费者，直接删除；若确需保留，把按名称查输出的逻辑移到 `bridge/output_state.rs` 并复用已有 helper，public API 只暴露实体查找结果，不暴露 World 访问。无需新增行为测试，但应在删除时确认没有外部 API 兼容要求。

## 覆盖记录

审查方式：先按文件读实现，再按 Bevy 规则做全局 grep（宽泛 Query、`Local`、热点增删组件、`Changed`/`set_if_neq`、`outputs.first()`、直接 `world_mut`），最后用现有 shell 单测、m2/m3 集成测试和临时 headless probe 验证。下表“无额外 finding”表示该文件已读过与 Bevy/World 相关的代码，没有发现未被现有条目覆盖的问题；不代表该文件的 UI 视觉验收已完成。

### shell crate（31 个 Rust 文件）

- `animation.rs`、`apps.rs`、`geometry.rs`、`layout.rs`、`lib.rs`、`switcher.rs`：无额外 finding；调度顺序和资源注册已核对。
- `components.rs`：F-19（`LastConfigured` 缺 bounds）、F-22（`Handles` 重复事实）、F-32（默认初始矩形）。
- `export.rs`：F-19、F-21、F-22。
- `focus.rs`：F-08、F-40。
- `gesture.rs`：纯识别器已读；F-29/F-41 的输入接线在 `policy/input.rs`。
- `ops.rs`：F-21。
- `osk.rs`：F-23、F-27。
- `shell.rs`：F-10、F-11、F-12、F-14、F-15、F-16、F-17、F-21、F-22、F-23、F-24、F-31、F-32、F-35、F-36、F-39。
- `stage.rs`：F-04、F-30、F-37。
- `system.rs`：F-33（Power 资源状态机）。
- `time.rs`：F-20（timer 语义）。
- `ui.rs`：F-09、F-22、F-36。
- `ui/menu.rs`：F-36；`ui/metrics.rs` 无额外 finding。
- `policy/decorations.rs`、`policy/mod.rs`、`policy/recognizer.rs`、`policy/top_edge.rs`：无额外 finding。
- `policy/ingest.rs`：F-17、F-30、F-33、F-35、F-39。
- `policy/input.rs`：F-03（HEAD 已修）、F-10、F-28、F-29、F-37、F-41。
- `policy/key.rs`：F-05（HEAD 已修）、F-08。
- `policy/layout.rs`：F-07、F-30、F-38。
- `policy/osk_touch.rs`：F-16、F-23。
- `policy/stage.rs`：F-04、F-24、F-30、F-37。
- `policy/system.rs`：F-18、F-23。
- `policy/ui_input.rs`：F-14、F-23、F-36。

### nekoland crate（World/Shell 访问点和 bridge）

- `src/backend/mod.rs`、`src/backend/headless.rs`：无 World/ECS 访问；后端的输出枚举与离屏渲染不经过 shell，无额外 finding。
- `src/backend/tty.rs`：`output_entity` 是后端唯一直接读取 `state.shell.world()` 的位置；全仓库无调用方，归入 F-42。其余 DRM/libinput/渲染代码不触及 ECS。
- `src/apps.rs`、`src/cli.rs`、`src/icons.rs`、`src/lib.rs`、`src/loader.rs`、`src/main.rs`、`src/protocols.rs`、`src/runtime_config.rs`、`src/services.rs`、`src/spawn.rs`、`src/systemd.rs`、`src/xwayland.rs`：无额外 Bevy finding；只核对了与 Shell/World 的接缝。
- `src/dbus.rs`、`src/dbus_system.rs`：F-17。
- `src/handlers.rs`：F-15、F-19、F-20、F-23、F-24、F-26、F-32、F-35。
- `src/handles.rs`：F-22。
- `src/ipc.rs`、`src/ipc_runtime.rs`：F-26、F-36。
- `src/loop_timer.rs`：F-20。
- `src/power.rs`：F-20、F-33。
- `src/runtime.rs`：F-15、F-26、F-35。
- `src/transaction.rs`：F-25、F-30。
- `src/ui_effects.rs`：F-18（重画/资源）。
- `src/ui_output.rs`：F-22（实际 UI rect 未回写）。
- `src/ui_renderer.rs`：无额外 finding。
- `src/ui_runtime.rs`：F-14、F-22、F-36。
- `src/state/mod.rs`、`src/state/runtime_state.rs`：F-20、F-21、F-24、F-26。
- `src/bridge/app.rs`：无额外 finding。
- `src/bridge/banner.rs`：F-09；`src/bridge/clipped_surface.rs` 无额外 finding。
- `src/bridge/control_center.rs`：F-22。
- `src/bridge/dbus_bridge.rs`：F-17、F-20。
- `src/bridge/debug_runtime.rs`、`src/bridge/ime_state.rs`、`src/bridge/session_state.rs`、`src/bridge/system_state.rs`：无额外 finding。
- `src/bridge/frame.rs`：F-31、F-34、F-40。
- `src/bridge/gesture.rs`：F-31、F-34、F-40。
- `src/bridge/input.rs`：F-05（HEAD 已修）、F-14、F-26、F-28。
- `src/bridge/input_device.rs`、`src/bridge/input_state.rs`：F-26。
- `src/bridge/ipc.rs`：F-26、F-36。
- `src/bridge/launchpad.rs`、`src/bridge/notification.rs`、`src/bridge/notification_center.rs`：无额外 finding（notification 的 D-Bus 重复输入归 F-17）。
- `src/bridge/menu.rs`：F-22、F-36。
- `src/bridge/mod.rs`：Redraw/消息生命周期已核对，无额外 finding。
- `src/bridge/ops.rs`：F-19、F-20、F-21、F-35。
- `src/bridge/osd.rs`：F-18；`src/bridge/osk.rs` 无额外 finding。
- `src/bridge/osk_bridge.rs`：F-26（当前 output 参数未使用）。
- `src/bridge/output_init.rs`：F-26；`src/bridge/output_runtime.rs`、`src/bridge/output_state.rs`：F-24、F-26。
- `src/bridge/power_bridge.rs`：F-33；`src/bridge/power_dialog.rs`：F-09；`src/bridge/power_state.rs` 无额外 finding。
- `src/bridge/render.rs`：F-03（HEAD 已修）、F-18、F-20、F-34、F-40。
- `src/bridge/runtime_bridge.rs`：F-20、F-33。
- `src/bridge/switcher.rs`：F-08；`src/bridge/title_bar.rs`：F-12、F-28。
- `src/bridge/top_bar.rs`：F-20、F-36。
- `src/bridge/touch.rs`：F-06、F-16、F-26。
- `src/bridge/transaction_state.rs`：F-25。
- `src/bridge/ui_actions.rs`、`src/bridge/ui_surface.rs`、`src/bridge/ui_input.rs`：F-14、F-22；`ui_actions` 本身无额外 finding。
- `src/bridge/window.rs`：F-13、F-24、F-26。
- `src/bridge/window_list.rs`：F-01、F-03（缩略图/圆角相关改动已核对）。

### nekoland-ui（15 个 Rust 文件）

- `banner.rs`、`control_center.rs`、`icons.rs`、`launchpad.rs`、`notification_center.rs`、`osd.rs`、`osk.rs`、`power_dialog.rs`、`switcher.rs`、`theme.rs`、`window_list.rs`：无直接 World 访问；已核对与 shell Action/View 的接缝，未发现超出 F-22/F-36 的问题。
- `lib.rs`、`menu.rs`、`title_bar.rs`、`wifi_password.rs`：F-22、F-36；`title_bar.rs` 还涉及 F-28 的按钮种类/右键行为。

### 测试与 benchmark

- `crates/nekoland/tests/common/mod.rs`：无额外 finding；已记录环境隔离/输出注入缺口。
- `m0.rs`：无额外 finding；包含 activity/idle 的旧验收。
- `m2.rs`：F-01、F-03、F-24、F-32、F-36；初始 configure、子对话框和多输出覆盖不足。
- `m3.rs`：F-03、F-17、F-28；标题栏/截图层级覆盖不足。
- `m4.rs`：F-23；F-38 的 WorkArea/OSK 断言不足。
- `m5.rs`：F-20、F-33、F-36；静止唤醒和全屏 WorkArea 覆盖不足。
- `m6.rs`：F-24、F-26；多输出只测根窗口迁移。
- `u0.rs`：无额外 Bevy finding；结构测试已核对。
- `crates/nekoland-shell/benches/update.rs`、`docs/research/ecs-bench/src/main.rs`、`docs/research/ecs-bench/src/bin/app_update.rs`：已读；没有发现新的实现错误。benchmark 主要测 idle/active 更新，不覆盖重复状态/子窗口/hit-order 的 damage 成本。
- `Cargo.toml`、`crates/*/Cargo.toml`、`docs/research/ecs-bench/Cargo.toml`：Bevy 版本、feature（无 `multi_threaded`）和 workspace 边界已核对。

### 静态验证

- `cargo fmt --check`：通过。
- `cargo test -p nekoland-shell --lib`：122 passed。
- `cargo clippy -p nekoland-shell --all-targets -- -D warnings`：通过。
- `cargo test --workspace -- --test-threads=1`：通过；m0/m2–m6/u0、各 crate 单测与集成测试共 293 passed，0 failed。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- 额外 headless probe 已覆盖 F-20、F-32、F-34、F-35、F-38、F-22 等关键行为；结果见各 finding 的核实补充。

## 残余风险

- 本文记录的 42 条已在 2026-12-07 全部修完，修复提交以 `F-xx` 编号；F-03/F-05 在审计前已修。
- F-42 已按“无仓库外消费者”删除；如果外部确实依赖 `TtyBackend::output_entity`，需要恢复该公开方法。
- 多输出、真实 Wayland 客户端、连续分钟计时和真机能效仍应以集成测试与真机复测为准；单测通过不等于这些环境已经验收。
- F-36 的窗口菜单已绑定打开时的目标窗口和输出本地锚点；协议
  `show_window_menu(pos)` 的窗口本地坐标先按目标窗口 `LayoutRect` 原点平移，
  窗口已不存在时才退回本地坐标。顶栏入口在打开菜单时记录当前前台窗口，
  并继续使用顶栏控件锚点；切换菜单种类会清空旧的 target/anchor。
- F-31/F-34/F-40 的子窗口状态从顶层根推导：嵌套对话框共享根的
  activated/suspended，只有根窗口收到 fullscreen/maximized/tiled 状态。

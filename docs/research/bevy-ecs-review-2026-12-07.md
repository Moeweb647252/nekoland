# Bevy ECS 独立审查 — 2026-12-07

依据 `.agents/skills/nekoland-bevy-ecs/SKILL.md`、`docs/spec/02-ecs.md`、
`docs/spec/01-architecture.md`、`docs/spec/06-shell.md`、`docs/spec/11-testing.md`
和当前工作树。上一轮 `bevy-ecs-review-2026-12-06.md` 只作背景；本轮的 finding
全部重新核对，不沿用上一轮结论。

## 方法

1. 先把仓库内所有 Bevy 触点列出，逐文件核对；清单状态见下面「覆盖清单」。
2. 发现候选问题后立即记录原文、行号和触发条件，再派一个独立只读 subagent 核实。
3. verifier 结论分 CONFIRMED / PARTIAL / REJECTED；主审再核对证据，不把 subagent
   结论直接当结论。
4. 本轮不修改产品源码、不建分支、不提交。为复现问题新增的探针测试只留在工作树，
   标记为临时/忽略；用户文件 `2026-12-05-235743-...txt` 不动。

本审查的「Bevy 代码」范围：

- `crates/nekoland-shell/src/**`：World、组件、资源、Message、system、SystemSet、
  Shell 接口、bench。
- `crates/nekoland/src/**` 中所有读写 `World`、`Entity`、`Shell`、`Handles`、
  `QueryState` 的代码，以及由 Bevy 调度边界决定的 bridge/input/render 代码。
- `crates/nekoland-ui/src/**` 中把 `Entity` 当 id/键的类型（纯绘制不单列）。
- `crates/nekoland/tests/**` 与 `crates/nekoland-shell/benches/**` 中的 ECS
  行为/性能断言。
- `docs/research/ecs-bench/**` 只作为 Bevy 0.20 性能参考，不是产品代码。

## 覆盖清单

状态：`DONE` 已逐行核对，`CROSS` 交叉核对（只读类型/测试/基准），`N/A` 无 Bevy
行为。未标 `DONE`/`CROSS` 的项在「未覆盖/限制」中单列。

### shell：核心与数据模型

- [x] `crates/nekoland-shell/src/lib.rs` — DONE
- [x] `crates/nekoland-shell/src/shell.rs` — DONE（实现、写接口、命中/遍历、测试辅助区）
- [x] `crates/nekoland-shell/src/components.rs` — DONE
- [x] `crates/nekoland-shell/src/ops.rs` — DONE
- [x] `crates/nekoland-shell/src/export.rs` — DONE
- [x] `crates/nekoland-shell/src/focus.rs` — DONE
- [x] `crates/nekoland-shell/src/animation.rs` — DONE
- [x] `crates/nekoland-shell/src/layout.rs` — DONE
- [x] `crates/nekoland-shell/src/stage.rs` — DONE
- [x] `crates/nekoland-shell/src/ui.rs` — DONE
- [x] `crates/nekoland-shell/src/ui/menu.rs` — DONE
- [x] `crates/nekoland-shell/src/ui/metrics.rs` — DONE
- [x] `crates/nekoland-shell/src/osk.rs` — DONE（状态机、几何、配置 system、测试）
- [x] `crates/nekoland-shell/src/apps.rs` — DONE
- [x] `crates/nekoland-shell/src/switcher.rs` — DONE
- [x] `crates/nekoland-shell/src/system.rs` — DONE
- [x] `crates/nekoland-shell/src/time.rs` — DONE
- [x] `crates/nekoland-shell/src/geometry.rs` — DONE
- [x] `crates/nekoland-shell/src/gesture.rs` — DONE

### shell：policy systems

- [x] `crates/nekoland-shell/src/policy/mod.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/ingest.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/input.rs` — DONE（关键识别器/触点/指针路径与尾部测试）
- [x] `crates/nekoland-shell/src/policy/stage.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/layout.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/focus.rs` — CROSS（实际实现位于 `focus.rs`）
- [x] `crates/nekoland-shell/src/policy/system.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/key.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/ui_input.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/active_output.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/decorations.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/osk_touch.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/recognizer.rs` — DONE
- [x] `crates/nekoland-shell/src/policy/top_edge.rs` — DONE

### shell：bench 与测试

- [x] `crates/nekoland-shell/benches/update.rs` — DONE
- [x] shell 内联测试中的 ECS 断言 — CROSS（按所属源文件核对）
- [x] `crates/nekoland-shell/tests/tmp_lock_redraw.rs` — TEMP（B-31 复现，已标 ignore）

### bin：World / Shell / Handles / Entity 触点

- [x] `crates/nekoland/src/state/mod.rs` — DONE
- [x] `crates/nekoland/src/state/runtime_state.rs` — DONE
- [x] `crates/nekoland/src/runtime.rs` — DONE
- [x] `crates/nekoland/src/handles.rs` — DONE
- [x] `crates/nekoland/src/handlers.rs` — DONE
- [x] `crates/nekoland/src/protocols.rs` — DONE
- [x] `crates/nekoland/src/power.rs` — DONE
- [x] `crates/nekoland/src/transaction.rs` — DONE
- [x] `crates/nekoland/src/ui_runtime.rs` — DONE
- [x] `crates/nekoland/src/ui_output.rs` — CROSS
- [x] `crates/nekoland/src/ui_effects.rs` — CROSS
- [x] `crates/nekoland/src/ui_renderer.rs` — CROSS
- [x] `crates/nekoland/src/bridge/mod.rs` — DONE
- [x] `crates/nekoland/src/bridge/input.rs` — DONE
- [x] `crates/nekoland/src/bridge/input_device.rs` — DONE
- [x] `crates/nekoland/src/bridge/input_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/touch.rs` — DONE
- [x] `crates/nekoland/src/bridge/gesture.rs` — DONE
- [x] `crates/nekoland/src/bridge/frame.rs` — DONE
- [x] `crates/nekoland/src/bridge/render.rs` — DONE
- [x] `crates/nekoland/src/bridge/output_init.rs` — DONE
- [x] `crates/nekoland/src/bridge/output_runtime.rs` — DONE
- [x] `crates/nekoland/src/bridge/output_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/transaction_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/ops.rs` — DONE
- [x] `crates/nekoland/src/bridge/window.rs` — DONE
- [x] `crates/nekoland/src/bridge/title_bar.rs` — DONE
- [x] `crates/nekoland/src/bridge/top_bar.rs` — DONE
- [x] `crates/nekoland/src/bridge/menu.rs` — DONE
- [x] `crates/nekoland/src/bridge/launchpad.rs` — DONE
- [x] `crates/nekoland/src/bridge/window_list.rs` — DONE
- [x] `crates/nekoland/src/bridge/switcher.rs` — DONE
- [x] `crates/nekoland/src/bridge/osd.rs` — DONE
- [x] `crates/nekoland/src/bridge/banner.rs` — DONE
- [x] `crates/nekoland/src/bridge/control_center.rs` — DONE
- [x] `crates/nekoland/src/bridge/notification.rs` — DONE
- [x] `crates/nekoland/src/bridge/notification_center.rs` — DONE
- [x] `crates/nekoland/src/bridge/power_dialog.rs` — DONE
- [x] `crates/nekoland/src/bridge/power_bridge.rs` — DONE
- [x] `crates/nekoland/src/bridge/power_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/text_input.rs` — CROSS（实际为 `dbus_bridge.rs`）
- [x] `crates/nekoland/src/bridge/dbus_bridge.rs` — DONE
- [x] `crates/nekoland/src/bridge/session_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/runtime_bridge.rs` — DONE
- [x] `crates/nekoland/src/bridge/ui_actions.rs` — DONE
- [x] `crates/nekoland/src/bridge/ui_input.rs` — DONE
- [x] `crates/nekoland/src/bridge/ui_surface.rs` — DONE
- [x] `crates/nekoland/src/bridge/app.rs` — DONE
- [x] `crates/nekoland/src/bridge/debug_runtime.rs` — DONE
- [x] `crates/nekoland/src/bridge/clipped_surface.rs` — CROSS
- [x] `crates/nekoland/src/bridge/ime_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/system_state.rs` — DONE
- [x] `crates/nekoland/src/bridge/osk.rs` — DONE
- [x] `crates/nekoland/src/bridge/osk_bridge.rs` — DONE
- [x] `crates/nekoland/src/bridge/ipc.rs` — DONE
- [x] `crates/nekoland/src/backend/headless.rs` — DONE
- [x] `crates/nekoland/src/backend/tty.rs` — DONE
- [x] `crates/nekoland/src/apps.rs` — DONE
- [x] `crates/nekoland/src/xwayland.rs` — DONE
- [x] `crates/nekoland/src/osk_state.rs` — DONE

### ui：消费 shell Entity 类型的边界代码

- [x] `crates/nekoland-ui/src/switcher.rs` — CROSS
- [x] `crates/nekoland-ui/src/window_list.rs` — CROSS
- [x] `crates/nekoland-ui/src/title_bar.rs` — CROSS
- [x] 其他 `nekoland-ui` 文件 — CROSS（只有纯绘制，不把 Entity 当 World 状态）

### 集成测试与基准

- [x] `crates/nekoland/tests/u0.rs` — DONE
- [x] `crates/nekoland/tests/m0.rs` — CROSS
- [x] `crates/nekoland/tests/m2.rs` — CROSS
- [x] `crates/nekoland/tests/m3.rs` — CROSS
- [x] `crates/nekoland/tests/m4.rs` — CROSS
- [x] `crates/nekoland/tests/m5.rs` — CROSS
- [x] `crates/nekoland/tests/m6.rs` — CROSS
- [x] `crates/nekoland/tests/common/mod.rs` — CROSS
- [x] `crates/nekoland/tests/tmp_fullscreen_click.rs` — TEMP（用户全屏点击探针，3 个用例通过）
- [x] `docs/research/ecs-bench/**` — CROSS（只作 Bevy 0.20 基线，不是产品路径）

### 无 Bevy 行为的文件（N/A）

下面这些文件在完整文件清单里存在，但本审查用 Bevy 触点扫描（`bevy_ecs`、
`bevy_app`、`World`、`Entity`、`Query`、`Message`、`SystemSet` 等）确认没有
Bevy 读写行为，因此只做“是否遗漏 Bevy 触点”的核对，不把它们当成逐行审查对象。

- [x] `crates/nekoland-ui/src/banner.rs` — N/A（纯绘制）
- [x] `crates/nekoland-ui/src/control_center.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/icons.rs` — N/A（图标资源）
- [x] `crates/nekoland-ui/src/launchpad.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/lib.rs` — N/A（纯绘制/控件）
- [x] `crates/nekoland-ui/src/menu.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/notification_center.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/osd.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/osk.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/power_dialog.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland-ui/src/theme.rs` — N/A（主题数据）
- [x] `crates/nekoland-ui/src/wifi_password.rs` — N/A（纯绘制/View 数据）
- [x] `crates/nekoland/src/backend/mod.rs` — N/A（后端枚举/纯数据）
- [x] `crates/nekoland/src/cli.rs` — N/A（参数解析；测试中构造 Entity 只是测试数据）
- [x] `crates/nekoland/src/dbus.rs` — N/A（D-Bus 通道/数据结构）
- [x] `crates/nekoland/src/dbus_system.rs` — N/A（D-Bus 系统服务；只发事件给 bridge）
- [x] `crates/nekoland/src/icons.rs` — N/A（图标资源）
- [x] `crates/nekoland/src/ipc.rs` — N/A（IPC 传输层）
- [x] `crates/nekoland/src/ipc_runtime.rs` — N/A（IPC 运行时数据）
- [x] `crates/nekoland/src/lib.rs` — N/A（crate 入口/module 声明）
- [x] `crates/nekoland/src/loader.rs` — N/A（字体/资源加载）
- [x] `crates/nekoland/src/loop_timer.rs` — N/A（calloop timer 计数；不读写 World）
- [x] `crates/nekoland/src/main.rs` — N/A（入口）
- [x] `crates/nekoland/src/runtime_config.rs` — N/A（配置路径/时钟数据）
- [x] `crates/nekoland/src/services.rs` — N/A（服务句柄）
- [x] `crates/nekoland/src/spawn.rs` — N/A（进程启动）
- [x] `crates/nekoland/src/systemd.rs` — N/A（systemd socket）
- [x] `crates/nekoland-config` — N/A（不依赖 bevy_ecs/bevy_app）
- [x] `crates/nekoland-ipc` — N/A（不依赖 bevy_ecs/bevy_app）
- [x] `crates/nekoland-testclient` — N/A（不依赖 bevy_ecs/bevy_app；只在 IPC 边界产生数据）
- [x] `docs/research/ecs-bench/src/main.rs` — CROSS（Bevy 0.20 参考基准）
- [x] `docs/research/ecs-bench/src/bin/app_update.rs` — CROSS（Bevy 0.20 参考基准）

## Findings

严重度按「对用户/运行时的实际影响 + 可触发性」排序。PARTIAL 表示主张的一部分成立，
另一部分不成立，摘要中写明。

### 按出现原因分类（修复顺序）

每条 finding 只归一个主类；根因跨类的写在备注里，但按主类排期。修复顺序固定为：
**硬逻辑错误 → 意料外失误 → 设计不合理**。前两类全部修完并验证后，才进入第三类；
第三类每条按「设计重构方案 → 方案审查 → 实施 → 验证 → 合理性评估 → 记录」执行。

### 修复记录：B-10（意料外失误）

1. **问题**：`sync_ui_surfaces` 用 deferred `Commands::despawn` 删除 `UiSurface`，
   同轮 `Changed<UiSurface>` 看不到被删实体；`Decoration::Server -> Client` 删除
   标题栏时没有其它 damage 兜底，旧像素会残留一帧。
2. **修法**：`apply_surface_diff` 在删除 surface 之前直接
   `redraw.queue(surface.output)`，让删除本身成为 damage 来源，不依赖变更检测。
3. **验证**：新增
   `shell::tests::removing_a_title_bar_queues_the_output_in_the_same_update`：
   Server 装饰创建标题栏 surface，通过 `sync_window` 切到 Client 后，同一轮
   `UpdateOutput.redraw` 包含该输出，且标题栏 surface 被删除。
4. **合理性评估**：删除路径的 damage 现在由删除动作显式产生，和新增/修改路径
   的 `Changed<UiSurface>` 分工明确；不引入额外查询或让 `Commands` 同步化。

### 设计项修复记录：B-02

1. **重构方案**：`layout_work_areas` 不再每轮运行。新增
   `work_area_inputs_changed` run condition，把工作区的全部输入（输出模式/独占区/
   舞台、窗口映射与全屏请求的增删改、配置、设备、OSK）放进 `Changed`/`Added`/
   `RemovedComponents` 查询；只有这些输入变化时才重算。工作区仍用 `set_if_neq` 写。
2. **方案审查**：条件必须覆盖首次生成、窗口映射和“全屏请求被移除”的边沿；
   run condition 只判断输入，不做排版；静止轮不得触发 `layout_work_areas`。
3. **实施**：`crates/nekoland-shell/src/policy/layout.rs` 新增
   `work_area_inputs_changed`，`lib.rs` 用 `.run_if` 注册。
4. **验证**：`cargo test -p nekoland-shell --lib` 200 passed，全工作区、clippy、
   fmt 通过；新增“修改输入会重算、静止不重算”断言，`LayoutStats` 记录实际工作区
   排版次数。
5. **合理性评估**：工作区从每轮 O(outputs × windows) 变为输入变化时一次，且仍
   只有一个写者，不引入缓存副本。复核发现 `WorkArea` 自身不能作为输入（否则每轮
   自触发），已从条件中移除；锁屏和电源是输入，保留在条件里。

### 设计项修复记录：B-11

1. **重构方案**：把 `ParentWindow` 的父子关系一次性收成 `WindowTree`：每个输出上
   一次遍历建立 `children`、`root_of`、`depth` 和 `subtree_max`，供
   `derive_window_states`、`update_focus` 和 `visible_window_order` 共用。树由
   组件数据现算，不跨帧缓存；`derive_window_states` 只在窗口集合、父关系、舞台/
   工作区、全屏请求和锁屏/电源变化时运行。焦点用树索引直接找子对话框，不再
   从每个节点重新查 World。
2. **方案审查**：不能把“缓存”做成第二事实源；树在每轮 `Layout` 前从当前组件
   重建，写者仍然只有 `ParentWindow`。必须保留环切断、跨输出与 `Unmapped`
   过滤，以及 `(Stacking, Entity)` 的稳定顺序。`visible_window_order` 的公开
   语义不变，B-34 的复杂度修复直接复用这棵树。
3. **实施**：新增 `WindowTree`（普通 Rust 类型，不持有 World 借用），在
   `shell.rs` 的只读遍历和 policy 的焦点/状态推导里共用；`update_focus` 与
   `derive_window_states` 增加 `run_if`。实现中发现焦点树不能要求
   `LayoutRect`（焦点先于首次排版），改为只过滤 `Unmapped`/输出/父关系。
4. **验证**：`cargo test -p nekoland-shell --lib` 201 passed；现有窗口顺序、
   子对话框焦点、嵌套状态测试全部通过；新增 100 层父子链测试，断言顺序与
   树形稳定。
5. **合理性评估**：`derive_window_states` 从每窗口父链回溯的 O(N²) 变为一次
   建树；焦点选择从两次全表扫描变为树索引；没有引入新的状态写者或跨帧缓存。

### 设计项修复记录：B-13

1. **重构方案**：新增 `UiOffset(Point)`、`UiOpacity(f32)`、`UiScale(f32)` 三个
   组件，给 `LayoutRect`、`Visual`、`UiSurface` 及这三个组件加
   `#[component(summary_tick)]`。动画只改这三个合成参数，不重画 egui 纹理；
   `UiSurface.rect` 仍是唯一的布局事实，命中盒由 `UiSurface::composited_rect`
   从 `rect + offset + scale` 算出。开合进度统一由 shell 的 `ProgressSpring`
   驱动，菜单关闭按 07 §2.5 使用 `LinearFade`（100 ms 线性）。
2. **方案审查**：`UiOffset`/`UiScale` 不能反向写 `rect`，否则又变成两份事实源；
   命中只在合成后的实际可见矩形上做，不影响布局和 configure。所有块默认
   `offset=0`、`opacity=1`、`scale=1`，没有动画时行为与之前一致。窗口列表和
   Launchpad 的子元素不重画纹理：窗口列表缩略图继续走
   `WaylandSurfaceRenderElement` + constrain/clip，Launchpad 图标继续用
   `TextureRenderElement`，动画只改变它们的位置和大小。
3. **实施**：
   - `sync_ui_presentation` 按界面块类型写合成参数：Launchpad（透明度 +
     1.1→1.0 缩放）、控制中心（纵向滑入）、通知中心（横向滑入）、菜单
     （关闭淡出）；窗口列表的整块纹理保持 `scale=1/opacity=1`，开合动画由
     缩略图自己的位置和大小插值完成；顶栏、标题栏等其余块保持默认值。
     动画进度只在 `drive_ui_motion` 里实际变化时用
     `bypass_change_detection` + `set_changed` 标脏，首帧和收敛帧不再多标一次。
   - 菜单打开时 `fade.snap(1.0)`，关闭时 `LinearFade::begin(0.0, 100 ms)`，
     淡出结束才删除 `closing` 和 surface；bin 的 `build_menu` 在关闭期间用
     `open.or(closing)` 继续生成元素，并在纹理画完后清掉 widget，关闭中的
     菜单不接输入。窗口列表在 `open=false` 但动画未结束时保留 surface；
     `layout_thumbnails` 用 `ThumbnailFrom` 保存打开前的位置，按 progress
     在它和平铺矩形之间插值，结束后才移除 `ThumbnailRect`。
   - `ProgressSpring` 增加 `release_with_velocity`；四指、底边、顶边、右边缘
     手势在松手时把手势速度换算成 progress/秒交给弹簧。
   - bin 的合成、输入坐标换算、shell 的命中测试（界面块、标题栏、popup、
     Launchpad、顶栏/菜单）统一读 `UiComposite`，不再各算一份几何；
     Launchpad 图标的渲染位置改为 `composited_origin + local * scale`，和
     `composited_local` 的命中换算一致。
4. **验证**：
   - 新增 shell 单测：默认合成等于布局矩形；`UiScale=1.1` 命中盒绕中心扩大；
     `UiOpacity` 不改变几何；`UiOffset` 只移动命中盒、不改布局矩形；
     `shell::tests::ui_scale_expands_the_shell_hit_box`；
     `closing_menu_fades_out_then_removes_its_surface` 断言 48 ms 时透明度
     约 0.52、菜单 `UiOpacity` 同步、128 ms 后 surface 被删除；
     `window_list_close_animates_thumbnails_back_and_keeps_its_surface` 断言
     关闭期间 surface 和缩略图仍在、缩略图从平铺矩形开始回退、动画结束后
     `ThumbnailRect` 和 surface 才消失；`progress_spring_keeps_release_velocity`
     验证松手速度参与弹簧；`gesture_release_velocity_is_progress_per_second`
     验证三类手势的换算。
   - `control_center_close_settles_on_the_frame_clock` 验证关闭动画在手动
     帧时钟上收敛，结束后不再排帧。
   - m2 的 `top_edge_swipe_opens_control_center`、m3 的
     `overview_matches_golden_and_shows_window_preview` 改成推进时钟到动画
     结束再断言/截图；m5 的 7 个面板测试用 `advance_until_json` 等 progress
     到位后再点面板局部坐标；m2 的关闭断言从 `<=0.01` 收紧为 progress 精确
     等于 0 且 surface 已移除。新增
     `closing_menu_stays_rendered_during_its_fade`，用截图证明关闭中的菜单
     确实参与了合成，而不是只有 shell 状态。
   - `cargo test --workspace -- --test-threads=1` 全部通过（m0 18、m2 29、
     m3 30、m4 8、m5 28、m6 13、u0 4、shell 211，其余 crate 单测和 doc-test
     通过）；`cargo clippy --workspace --all-targets -- -D warnings` 和
     `cargo fmt --check` 通过。m0 的
     `repeated_input_does_not_leak_loop_timers` 在非串行真实时钟下仍会因
     VBlank timer 注册时序偶发失败（单独运行或串行通过），与本项无关。
5. **合理性评估**：布局、命中、渲染共用同一个合成公式，动画期间可见区域和
   点击区域不再分叉；开合动画不触发 egui 纹理重画，静止帧不排帧。残留风险：
   `ProgressSpring` 的收敛时间是弹簧参数决定的，不是固定时长；07 §2.5 只对
   菜单规定了 100 ms，其他块按 06 §9 不设固定时长，因此符合规格。窗口列表
   的整块背景不做淡入淡出，缩略图和标题按同一 progress 插值，避免
   `ClippedSurfaceRenderElement` 没有 alpha 参数导致缩略图和背景透明度不一致。

### 设计项修复记录：B-28

1. **重构方案**：`UiActionMsg` 只作为 egui `UiOutput` 到 shell 的入站 Message；
   shell 内部的处理函数改用普通 Rust 值 `ActionRequest`（output、surface、
   opened_by、action）。`Dismiss` 和 `UiActionMsg` 由同一个 Input 阶段 system
   读取，先转成 `ActionRequest` 再走同一套分发。键盘的 Launchpad 快捷键调用
   抽出的 `toggle_launchpad`，窗口列表快捷键直接写 `StageCmd`。
2. **方案审查**：`ActionRequest` 不是 Message，不进入 World，也不改变
   02 §4.1 的入站契约；把 `Dismiss` 并入同一个 system 顺带消除了原先
   `translate_ui_actions` 和 `dismiss_on_touch` 之间的隐式调度顺序。
3. **实施**：删除 `dismiss_on_touch` system；`UiActionParams` 增加
   `MessageReader<Dismiss>` 和 UiSurface 查询；所有 `handle_*` 接收
   `ActionRequest`；`key.rs` 不再构造 `UiActionMsg`，Launchpad 与窗口列表
   快捷键直接产生资源变化或 `StageCmd`。
4. **验证**：`cargo test -p nekoland-shell --lib` 211 passed；m2 29 passed；
   m5 28 passed（含 Dismiss、顶栏菜单、面板关闭）；`cargo clippy --workspace
   --all-targets -- -D warnings`、`cargo fmt --check` 通过。
5. **合理性评估**：shell 内不再有 `UiActionMsg` 构造点，ui action 的来源只剩
   bin 的 egui 转换；Dismiss 与 egui 动作共用同一分发顺序，不再依赖 system
   注册顺序。键盘快捷键仍走同一套 Launchpad 打开逻辑，没有复制状态写入。

### 设计项修复记录：B-16 / B-27

1. **重构方案**：IPC 的 `rotation-lock` 和 `launchpad show/hide/toggle` 只报告
   外部请求：bin 发 `InputCmd::SetRotationLock(bool)` /
   `InputCmd::Launchpad(LaunchpadRequest)`，由 shell 的
   `apply_input_commands` 决定如何写入 `Rotation` 和 `Launchpad`。不再读 World
   复制当前状态，也不再按输出广播 `UiAction`。
2. **方案审查**：`InputCmd` 是 02 §4.1 已登记的 bin → shell 输入通道，内容
   原本没有枚举；新增的是请求语义，不是新的 Message 类型，因此不需要改
   spec。Launchpad 是全局资源，请求只处理一次；渲染是否覆盖多个输出仍由
   `sync_ui_surfaces` 决定。
3. **实施**：bin 的 IPC handler 只调用 `Shell::send`；shell 在
   `apply_input_commands` 里更新 `Rotation.locked`，并把 Launchpad 请求映射为
   `set_launchpad(open, Pointer, ...)`。`set_launchpad` 从原来的 toggle 逻辑
   抽出，供手势、键盘和 IPC 共用。
4. **验证**：新增 m6
   `ipc_launchpad_requests_are_applied_once_across_outputs`：真实双输出下
   `show → toggle → show → hide` 每次只改变一次状态；现有 m5
   `rotation_lock_stops_orientation_and_releases_sensor` 通过；`tests/u0.rs`
   增加 `bridge/ipc.rs` 不得调用 `push_action` 的源码检查。
5. **合理性评估**：bin 只报告外部请求，策略和状态写入都在 shell；二输出
   toggle 不再被输出数量放大，RotationLock 也不再为了复制当前值读 World。

### 设计项修复记录：B-17 / B-22 / B-23

1. **重构方案**：
   - B-17：bench 改为构造 `Shell`，通过 `spawn_output`/`spawn_window`/
     `sync_window` 建 40 个真实窗口（带 `TargetRect`、`LayoutRect`、
     `ClientSize`、`SizeHints`），发送 `Mapped` 并跑过首轮
     `initial_configure`，再等布局收敛；每轮走 `Shell::update`，并加 10 µs
     预算断言（20 批 × 200 次取最好批均）。bench 还断言 40 个窗口全部
     映射且有 `LayoutRect`、`layout_windows` 至少跑过一次、测量前的空闲轮
     不导出 configure/redraw。
   - B-22：`sync_ui_surfaces` 加 `ui_surface_inputs_changed` run condition，
     放到 PostUpdate 的 `PolicySet::Layout` 阶段；`LayoutStats` 增加
     `ui_surface_updates` 供测试观察。
   - B-23：`export_configures` 增加 `configure_export_inputs_changed` run
     condition；发送后插入 `ConfigurePending`，`mark_configured` 成功后才移除，
     发送失败时下一轮仍在脏集合里重试。
2. **方案审查**：run condition 必须覆盖所有输入，否则会漏同步；configure 的
   重试不能靠周期性全扫，否则空闲又会唤醒，因此用组件脏标记而不是计时器。
   为把空闲 update 压到 10 µs，另外给 `TargetRect`/`TargetStates` 和窗口变更
   查询里的组件加 `summary_tick`，并让 `export_damage` 在没有 shell-owned
   damage 时跳过；`layout_rect` 用 `LayoutRectDirty` 脏标记跳过空闲复制。
3. **实施**：见上；`layout_thumbnails` 在窗口列表关闭时只清理实际存在的
   `ThumbnailRect`，不再每帧对全部窗口排 remove 命令。
4. **验证**：
   - `cargo bench -p nekoland-shell --bench update -- --quick`：断言通过，
     Criterion `[9.982, 9.983, 9.986] µs`（40 个已映射、已排版的真实窗口，
     空闲轮无 configure/redraw，最好批均 ≤10 µs）。
   - 新增 `shell::tests::ui_surface_sync_skips_idle_updates`：连续空闲 update
     不增加 `ui_surface_updates`，改输出模式后会增加。
   - 收口复核补 `RemovedComponents<ParentWindow>`：清除子对话框的
     `ParentWindow` 后标题栏必须当轮回来；新增
     `clearing_a_parent_restores_the_title_bar_surface`，去掉该条件时失败。
   - `configure_export_waits_for_a_real_target_change` 增加未 mark 时重试、
     mark 后清掉 `ConfigurePending` 的断言。
   - m0 的真实时钟 timer 测试补 `avoid_minute_boundary()`，并把总注册数断言
     改为每步最多 +2（`registered_timers` 仍必须 ≤1），消除跨分钟边界和正常
     VBlank re-arm 的假阳性；连续 6 次串行 m0 全部通过。
5. **合理性评估**：空闲 update 现在只做每帧必要的系统调度；界面几何、configure
   和 layout rect 都由变化驱动。`ConfigurePending` 让失败重试不依赖全扫，
   也没有引入新的唤醒源。40 个真实窗口已覆盖布局、标题栏、export 和 damage
   路径，比原来的空壳 100 窗口更接近实际工作量。

### 设计项修复记录：B-18

1. **重构方案**：`export_damage` 不再把 15 个 UI 资源折叠成
   `global_changed → 所有输出`。有明确目标输出的资源只 queue 那个输出；
   没有单输出字段的全局资源（Launchpad、窗口列表、控制中心、通知中心、
   OSD、OSK、顶栏/菜单、状态、应用列表）通过 `UiSurface` 查询找到实际存在的
   对应界面块，只 queue 拥有这些块的输出。锁屏和顶栏露出确实影响所有输出，
   保留全输出广播。
2. **方案审查**：damage 的目标是“可见内容发生变化的输出”，不是“状态属于
   哪个资源”。因此按界面块所在输出来派发，不把全局资源强行绑定到某个输出；
   没有对应 surface 时自然不排队。`PowerMenu`/`Banner`/`Switcher` 使用资源里
   已经记录的目标输出。
3. **实施**：`export_damage` 增加 `all_surfaces` 查询和 `queue_kind` 辅助函数；
   按资源分别 queue Launchpad、WindowList、ControlCenter、NotificationCenter、
   TopBar、Osd、Osk、应用列表、系统状态、菜单、锁屏/露出和目标输出。
4. **验证**：新增
   `shell::tests::banner_damage_only_targets_its_output`：双输出下把 banner
   放到第二个输出，更新后 `out.redraw` 只包含第二个输出；`export_damage`
   的 run condition 和无变化跳过仍由 B-17/B-22/B-23 的 10 µs bench 覆盖。
5. **合理性评估**：多输出时一块屏的电源框、气泡或切换器不再触发另一块屏的
   完整 `prepare_frame`；全局界面按实际 surface 分发，也不依赖“主输出”假设。

### 设计项修复记录：B-33

1. **重构方案**：bin 的 `inject_sensor` 只把 IPC/D-Bus 方向报告成
   `SystemMsg::Orientation`，不再读 `Rotation`/`Power`/`ShellConfig`，也不再
   `rotate_output`。shell 的 `apply_rotation` 在 `PolicySet::Layout` 里选择
   `ActiveOutput`（无效时回退第一个输出），把 `Rotation.target` 写成
   `PendingTransaction { output_transform }`；输出变换由事务完成后再应用。
2. **方案审查**：旋转必须和其他布局变化共用同一个事务，否则输出先变、
   窗口后 configure，单输出也会闪。事务已完成/进行中时不能直接改
   `OutputMode`；`apply_rotation` 只在没有活动事务时发起，并用
   `rotation_needs_application` run condition 避免空闲帧调度。配置热重载时
   同步更新 `Rotation.auto`，保持原来 bin 每次读配置的行为。
3. **实施**：`inject_sensor` 精简为只发 Message；新增 shell `apply_rotation`
   和 run condition。`apply_update` 在开始带 transform 的事务时，清掉同一输出
   已排队但过时的 `OutputChange.transform`，让新事务的 transform 优先；
   `apply_output_change` 在事务进行中也不再应用旧 transform。scale 变化保留。
4. **验证**：新增
   `sensor_rotation_targets_active_output_through_a_transaction`：
   双输出、`ActiveOutput=second` 时方向改变产生指向 second 的 Rotate90
   事务，事务完成前 `OutputMode.transform` 不变；m5
   `private_dbus_orientation_rotates_output` 和
   `rotation_lock_stops_orientation_and_releases_sensor` 通过。
5. **合理性评估**：旋转决策和输出选择都在 shell，bin 只报告传感器事实；
   输出变换和窗口 configure 在同一事务里完成，旧输出变化不会再反过来
   覆盖新旋转。

### 设计项修复记录：B-34

1. **重构方案**：B-11 已经新增只读 `WindowTree`，`Shell::visible_window_order`
   和 `touch_on_window` 都改为一次建树后遍历；不再对每个根递归新建查询或
   全表扫 `ParentWindow`。
2. **方案审查**：确认 bridge/render、frame 和已删除的 `push_window_tree` 路径
   都走 `Shell::visible_window_order`，没有残留的每节点查询；`WindowTree::build`
   本身是一次 O(W) 扫描，之后是 O(W + E) 的 DFS。
3. **实施**：本轮不需要改产品代码，只补回归测试。
4. **验证**：新增
   `shell::tests::visible_order_walks_a_deep_child_chain_once`：100 层
   `ParentWindow` 链一次返回完整顺序且不重复；B-11 的树测试和窗口顺序/命中
   测试继续通过。
5. **合理性评估**：可见顺序、焦点、触摸命中共用同一棵树；最坏复杂度从
   Θ(W²) 降到 Θ(W + E)。没有跨帧缓存，窗口变化仍然即时可见。

| 主类 | ID | 主因 | 备注 |
|---|---|---|---|
| 硬逻辑错误 | B-01 | `window_layout_changed` 漏掉 `Changed<TargetStates>` 和组件移除，布局可能不重跑 | 与 B-31 的脏标记问题相邻，但这里直接导致布局停顿 |
| 硬逻辑错误 | B-04b | Single 已 fullscreen 后进入 Split，`WantsFullscreen` 未清，状态仍按全屏派生 | 状态机与 06 §3 直接冲突 |
| 硬逻辑错误 | B-15 | `drive_output_power` 先写 `OutputPower=Off`，bin 再读 `was_on=false`，跳过 DRM clear | 调用顺序错误；PowerState 双写是次因 |
| 硬逻辑错误 | B-19 | `entity_from_bits` 用 panic 版 `from_bits`，外部 IPC 可终止进程 | 输入校验错误，当前可复现 |
| 硬逻辑错误 | B-24 | Control Center/Banner 的 runtime rect 与 shell `UiSurface.rect` 不一致，底部内容被 shell 判成外部 | 两份事实源导致命中错误 |
| 硬逻辑错误 | B-31 | `derive_window_states` 与 `suspend_background` 每轮互相覆盖 `suspended`，锁屏/熄屏静止帧持续重画 | 两个写者直接冲突，违反静止不唤醒 |
| 硬逻辑错误 | B-32 | 子对话框焦点用 Query 顺序 `.last()`，不读模态、输出、Stacking、suspended | 焦点选择与 06 §7 优先级冲突 |
| 意料外失误 | B-10 | deferred `Commands::despawn` 的删除实体不会被同轮 `Changed<UiSurface>` 看到，删除标题栏无 damage | Bevy 变更检测边界失误 |
| 意料外失误 | B-14 | `runtime::output_enter` 遍历后只 `let _`，且无调用方 | 遗留死代码/API 卫生 |
| 意料外失误 | B-29 | 动画查询漏 `Without<Unmapped>`，窗口 unmap 后动画继续跑并继续 queue redraw | 生命周期过滤遗漏 |
| 意料外失误 | B-30 | 启动期 `spawn_output` 的 WorkArea 顶栏高度为 0；`initial_configure` 的 `at` 含 viewport，和布局 target 的坐标约定不一致 | 两处坐标/初始化约定不一致；原“发送失败仍标记”主张已 REJECTED |
| 意料外失误 | B-35 | 多个窗口查询没有必需组件，Bevy 0.20 会把资源实体也枚举进来 | 查询语义失误；当前无已复现误写 |
| 设计不合理 | B-02 | `layout_work_areas` 每轮全窗口扫描，无变化驱动 | R-ECS-9 性能/结构 |
| 设计不合理 | B-11 | `derive_window_states`/`update_focus` 每轮全窗口扫描、父链回溯可近 O(N²) | 需要统一窗口树/脏标记 |
| 设计不合理 | B-13 | 缺 `summary_tick` 和 `UiOffset`/`UiOpacity`/`UiScale`，动画命中盒仍是静态事实 | 组件模型不完整 |
| 设计不合理 | B-16 | IPC RotationLock 读 World 后伪造 `UiActionMsg` | 与 B-27/B-28 同属 bin→shell 边界 |
| 设计不合理 | B-17 | benchmark 绕过 `Shell::update`，没有真实布局组件和 10 µs 断言 | 验收工具不成立 |
| 设计不合理 | B-18 | 15 个 UI 资源折叠成全局 damage，全部输出重画 | damage 粒度缺目标输出 |
| 设计不合理 | B-22 | `sync_ui_surfaces` 每轮全量 diff，且不在 Layout SystemSet | 界面几何职责/run condition |
| 设计不合理 | B-23 | `export_configures` 每轮全窗口比较；重试依赖全扫 | 需要 dirty set 与重试分离 |
| 设计不合理 | B-27 | IPC 路径读 World 后按输出广播伪造 `UiActionMsg`；二输出 Launchpad toggle 两次 | 策略所有权错误；已有可见 bug |
| 设计不合理 | B-28 | shell 侧直接构造 `UiActionMsg`，`Dismiss` 未登记，Input 内隐式顺序 | Message 模型不完整 |
| 设计不合理 | B-33 | bin `inject_sensor` 自决旋转、选任意输出，并在 `Shell::update` 前应用变换 | 策略所有权 + 事务时序 |
| 设计不合理 | B-34 | `visible_window_order` 每节点新建查询、全表扫 ParentWindow，最坏 Θ(W²) | 需要缓存/一次建树 |

不属于修复队列：B-03、B-04、B-04a、B-05、B-06、B-07、B-08、B-09、B-12 已 REJECTED；
B-20/B-25 合并到 B-15，B-21 合并到 B-16，B-26 合并到 B-18。

### 高

| ID | 严重度 | 状态 | 位置 | 摘要 | verifier |
|---|---|---|---|---|---|
| B-31 | 高 | CONFIRMED | `crates/nekoland-shell/src/policy/stage.rs:489`、`:515-517`、`:554-562`；`crates/nekoland-shell/src/focus.rs:103-124`；`crates/nekoland-shell/src/export.rs:147-162`；`crates/nekoland/src/bridge/render.rs:1289-1316` | 锁屏/熄屏时，Canvas 窗口的 `suspended` 每轮先被 `derive_window_states` 写成 `false`，又被 `suspend_background` 写回 `true`；两次 `set_if_neq` 都标脏，`Changed<TargetStates>` 让 `export_damage` 每轮 queue 输出。最终值是 `true`，但静止帧持续重画。锁屏有锁屏 surface 时反复提交；熄屏时 `prepare_frame` 仍在 power 检查前执行；headless 还会重挂 VBlank timer。 | verify_b31_lock_suspend_churn |
| B-19 | 高 | CONFIRMED | `crates/nekoland/src/bridge/mod.rs:360` | `entity_from_bits` 用 panic 版 `Entity::from_bits`，`None` 分支不可达；IPC `close/focus/move-window/stage-single/stage-split` 接受外部 u64。低 32 位为 0 的输入（`0`、`1<<32`、`0xdead_beef_0000_0000`）会 panic/退出 101；release `panic=abort` 会终止进程。`u64::MAX` 反而合法；`dump` 不是该入口。 | verify_b19_entity_bits |
| B-33 | 高 | CONFIRMED | `crates/nekoland/src/bridge/input.rs:61-109`；`crates/nekoland/src/bridge/window.rs:79-117`；`crates/nekoland/src/transaction.rs:94-96`；`crates/nekoland-shell/src/policy/ingest.rs:122-140` | bin 的 `inject_sensor` 自己读 `Rotation`/`Power`/`ShellConfig` 决策，取 `output_entities.iter().next()` 后直接 `rotate_output`，再发 `SystemMsg::Orientation`；违反 R-ECS-11。更实际的是 `rotate_output` 在 `Shell::update()` 之前执行，`TargetRect == LayoutRect` 时事务成员为空，输出变换先于窗口 configure/commit 生效（单输出也可复现）；多输出时只旋转 HashMap 里任意一个输出。shell 只记录 `Rotation.target`、没有消费方，目前是重复策略而非双执行；补消费方会变成双策略。 | verify_b33_sensor_rotation_boundary |

### 中高

| ID | 严重度 | 状态 | 位置 | 摘要 | verifier |
|---|---|---|---|---|---|
| B-04b | 中高 | CONFIRMED | `crates/nekoland-shell/src/policy/stage.rs:285`、`:525` | Single 下已 fullscreen 后进入 Split，`WantsFullscreen(true)` 未清，`derive_window_states` 不检查是否 Single，导致 `TargetStates.fullscreen=true`、工作区整屏、顶栏隐藏。复现：`Maximize(a) → FullscreenRequest(a,true) → Snap/Split`。与普通点击路径不同。 | verify_b04a_split_fullscreen |
| B-27 | 中高 | CONFIRMED | `crates/nekoland/src/bridge/ipc.rs:203-218`、`:379-401`；`crates/nekoland/tests/u0.rs:72-120` | IPC 路径伪造 `UiActionMsg`：RotationLock 先读 World 再 push `UiAction::SetRotationLock`；Launchpad show/hide/toggle 读 World 后按输出广播 `OpenLaunchpad`/`CloseLaunchpad`。`Launchpad` 是全局资源，`OpenLaunchpad` 在 shell 是 toggle；两个输出会 toggle 两次，最终仍关闭。真实 headless 二输出 + `msg launchpad show` 已复现 `open=false`、`progress=0.0`。`u0.rs` 只扫字面量 `UiActionMsg {` / `perform_ui_action(`，看不到 `push_action`。违反 02 §4.1。 | verify_b27_ipc_ui_action_derivation |
| B-32 | 中高（多输出/多模态） | CONFIRMED | `crates/nekoland-shell/src/focus.rs:66-74`；`crates/nekoland-shell/src/policy/ingest.rs:697`、`:811` | 子对话框焦点只按父实体过滤后 `.last()`；Bevy 0.20 不保证 Query 顺序，`.last()` 没有 stacking 语义。未检查 `Modal`、`OnOutput == active`、`!TargetStates.suspended`，也未使用子窗口自身 `Stacking`。可能把焦点给非模态、其他输出或隐藏的子窗口。探针证明：旧模态子窗口 Stacking(5) 仍输给新子窗口 Stacking(4)；非模态新子窗口也能抢焦点；另一输出的子窗口也能抢焦点。打开/交互只 raise 根窗口，子窗口 stacking 不会更新。 | verify_b32_focus_child_stacking |

### 中

| ID | 严重度 | 状态 | 位置 | 摘要 | verifier |
|---|---|---|---|---|---|
| B-10 | 中 | CONFIRMED（仅删除路径） | `crates/nekoland-shell/src/ui.rs:1116` | `sync_ui_surfaces` 用 deferred `Commands::despawn` 删除 `UiSurface`；同轮 `Changed<UiSurface>` 看不到删除实体。`Decoration::Server -> Client` 删除标题栏时无其它 damage 兜底；探针复现同轮 `redraw=[]`、旧像素残留。新增/修改路径不受影响。 | verify_b10_surface_damage |
| B-13 | 中 | CONFIRMED（spec 缺口，含可见行为缺口） | `crates/nekoland-shell/src/components.rs:177`；`crates/nekoland-shell/src/ui.rs:147` | `LayoutRect`、`Visual`、`UiSurface` 缺 `#[component(summary_tick)]`；当前无 contiguous/parallel 迭代，标注本身暂无明显收益。更实质的是 `UiOffset`/`UiOpacity`/`UiScale` 完全不存在：菜单关闭淡出、Launchpad 图标淡入与 1.1→1.0 缩放等 spec 07 §2.5、§9.2 要求只由 bin 临时近似或缺失；shell 命中盒仍是静态 `UiSurface.rect`，动画期间可见区域与点击区域可能不一致。plan 无对应任务。 | verify_b13_summary_components |
| B-15 | 中 | CONFIRMED | `crates/nekoland/src/power.rs:24`；`crates/nekoland/src/bridge/window.rs:161` | 同一 `PowerState` 被 bin 和 shell 重复推导；`power::set_state` 重复 redraw 并互相抵消。真正 tty bug：shell `drive_output_power` 先把 `OutputPower` 改 Off，再发 `SetOutputPower`；handler 读到 `was_on=false`，跳过 `clear_drm_output()`，`On → Off` 未 `DrmCompositor::clear()`。没有重复 `SetOutputPower` 协议输出。 | verify_b15_power_duplicate |
| B-01 | 中 | PARTIAL（确认缺口） | `crates/nekoland-shell/src/policy/layout.rs:18` | `window_layout_changed` 不监听 `TargetStates`，`Changed<WantsFullscreen>` 不匹配组件移除；普通 fullscreen 请求因写 `WantsFullscreen` 能触发，Split 清理请求时可能漏排。 | verify_b01_layout_trigger |
| B-17 | 中 | CONFIRMED（benchmark 无效） | `crates/nekoland-shell/benches/update.rs` | 直接 `app.update()`，绕过 `Shell::update` 入口/出队。100 窗口没有 `TargetRect`/`LayoutRect`/`ClientSize`，`layout_windows`、`sync_layout_rects`、`export_configures`、标题栏查询都匹配不到；不测真实布局路径；无 10 µs 断言；CI 只跑 `--test` smoke。当前实测约 12.07–12.67 µs，不能作为 spec 02 §7 验收证据。 | verify_b17_benchmark |
| B-18 | 中（多输出）/低（单输出） | CONFIRMED | `crates/nekoland-shell/src/export.rs:178` | 15 个 UI 资源任一变化折叠成 `global_changed`，queue 全部输出；`PowerMenu`/`NotificationBanner`/`Switcher` 已有目标 output 仍广播；`PowerMenuFocus`、banner hover 会让每块屏完整 `prepare_frame`。无视觉变化的屏通常不 present，但构建成本放大。 | verify_b18_global_damage |
| B-24 | 中 | PARTIAL（Control Center/Banner 可观察，其余冗余） | `crates/nekoland/src/bridge/control_center.rs:86`；`crates/nekoland/src/bridge/banner.rs:99` | 多个 bridge 直接改 `UiRuntime::SurfaceRuntime.rect`，不调 `Shell::set_ui_rect`。Control Center 内容高度与 shell 固定 280/300/132 不一致；Banner 动作数扩展高度与 shell 固定 58/88 不一致；shell `touch_owner`/`pointer_owner` 用 World 矩形，底部内容会被判成 Dismiss。PowerDialog/Launchpad/OSK/OSD 当前公式一致，只是冗余副本。 | verify_b24_ui_rect_bypass |
| B-34 | 中 | CONFIRMED | `crates/nekoland/src/bridge/frame.rs:7`；`crates/nekoland-shell/src/shell.rs:657-668`、`:1200-1235`；`crates/nekoland/src/bridge/gesture.rs:147`；`crates/nekoland/src/bridge/render.rs:789`、`:1393-1411` | `visible_window_order` 对每个根递归 `window_tree`；`push_window_tree` 每到一个节点新建 `try_query<(Entity, &ParentWindow, Option<&Stacking>)>` 并全表扫 `ParentWindow`，最坏 Θ(W²)（链式/星形）；排序再叠加 Σk log k。100 个链式/星形窗口实测约 69/62 µs/次（扁平约 44 µs），800 个链式约 1.19 ms/次；每个实际渲染输出每帧一次，`complete_estimated_vblank`、截图、命中路径可再叠加。无缓存 QueryState/窗口树；`touch_on_window` 另有同样递归。 | verify_b34_visible_order_n2 |

### 低-中

| ID | 严重度 | 状态 | 位置 | 摘要 | verifier |
|---|---|---|---|---|---|
| B-02 | 低-中 | CONFIRMED | `crates/nekoland-shell/src/policy/layout.rs:323` | `layout_work_areas` 无 `run_if`，每轮每个输出扫描全部窗口；`set_if_neq` 不标脏，无状态错误，但违反 R-ECS-9，静止有固定成本；现有 idle 测试只查 `layout_windows` 的 `LayoutStats`。 | verify_b02_static_workarea |
| B-11 | 低-中 | CONFIRMED | `crates/nekoland-shell/src/policy/stage.rs:489`；`crates/nekoland-shell/src/focus.rs:update_focus` | `derive_window_states` 无 run_if/Changed，每轮 `parents.iter().count()` + 全窗口父链回溯，最坏接近 O(N²)；`update_focus` 无过滤，通常两次全窗口扫描。`set_if_neq` 只避免脏标记，不消除扫描。 | verify_b11_derive_states |
| B-22 | 低-中 | CONFIRMED | `crates/nekoland-shell/src/ui.rs:480` | `sync_ui_surfaces` 注册在 `PostUpdate`，无 run_if；每次 update 收集全部标题窗口、构造 desired、全量 surface diff，最坏 O(desired × surfaces)。静止不标脏，但固定扫描/分配成本存在；承担 02 §1 归 Layout 的界面几何职责，却不在对应 SystemSet。 | verify_b19_ui_sync_idle |
| B-23 | 低-中 | CONFIRMED | `crates/nekoland-shell/src/export.rs:20` | `export_configures` 无 run_if/Changed，每轮全窗口计算 bounds、比较 `LastConfigured`；已配置窗口提前 continue，但仍有 O(windows) 扫描。发送失败重试依赖全扫，简单加 run_if 会破坏重试，需要 dirty set。 | verify_b20_export_configures_idle |
| B-28 | 低-中 | CONFIRMED | `crates/nekoland-shell/src/policy/input.rs:196-223`；`crates/nekoland-shell/src/policy/key.rs:38-46`；`crates/nekoland/src/bridge/touch.rs:288`；`crates/nekoland/src/bridge/input.rs:734` | shell 侧直接构造 `UiActionMsg`（`dismiss_on_touch`、键盘快捷键），spec 02 §4.1 说 `UiActionMsg` 只在 egui `UiOutput` 转换处产生；`Dismiss` 是未登记的 Message，spec 说 `TouchOwner::Dismiss` 应写 `OwnedTouch`。当前无用户可见回归；`translate_ui_actions` 与 `dismiss_on_touch` 同在 Input 但不同 tuple，没有显式顺序，存在隐式调度依赖。 | verify_b28_shell_ui_action_msg |
| B-30 | 低-中 | PARTIAL | `crates/nekoland-shell/src/shell.rs:557`；`crates/nekoland/src/handlers.rs:737`；`crates/nekoland-shell/src/shell.rs:162`、`:176-181`；`crates/nekoland-shell/src/policy/layout.rs:347-377` | `initial_configure` 先插 `LastConfigured`、handler 再 `send_configure`；但 Smithay `send_configure` 返回 Serial、不返回 Result，并在发事件前设置 `initial_configure_sent`，“发送失败但已标记”不可达，只是健壮性/架构问题。标题栏高度重复 configure 被 REJECTED（两边都比较完整 rect）。真正邻近问题：`spawn_output` 初始 WorkArea 的 `status_height=0`，`layout_work_areas` 之后才 inset；客户端首次 commit 早于 first shell update 时会发第二次 configure，可能尺寸修正/闪烁。`initial_configure` 的 `at` 存 viewport-inclusive rect，layout 的 target 扣除 viewport；viewport 非零时 `LastConfigured` 与 export target 永久不一致，每轮尝试 export（协议层会抑制无变化 configure，但内部有重复工作、旧标记不收敛）。 | verify_b30_initial_configure_mark |

### 低

| ID | 严重度 | 状态 | 位置 | 摘要 | verifier |
|---|---|---|---|---|---|
| B-14 | 低 | CONFIRMED | `crates/nekoland/src/runtime.rs:296` | `output_enter` 遍历输出/舞台后只执行 `let _ = output;` / `let _ = handle;`，无状态影响，且全仓库无调用方；`pub mod runtime` 使其成为外部可调用 API，属死代码/API 卫生，不是行为缺陷。 | verify_b14_dead_output_enter |
| B-16 | 低 | CONFIRMED | `crates/nekoland/src/bridge/ipc.rs:203-218` | IPC RotationLock 先读 World 的 `Rotation.locked` 再发 `UiAction::SetRotationLock`；读 World 只为复制当前值，实际写由 shell 完成。无状态错误；属 R-ECS-11 / `UiActionMsg` 方向不一致，并绕过源码扫描。 | verify_b16_rotation_lock_read |
| B-29 | 低 | CONFIRMED（原“每轮重画”部分不成立） | `crates/nekoland-shell/src/animation.rs:171-176`、`:195`；`crates/nekoland-shell/src/policy/ingest.rs:717` | 动画查询没有 `Without<Unmapped>`；`unmap` 只 insert `Unmapped`、从舞台移除，不删 `VisualAnimation`。窗口不可见后动画仍继续到 spring 静止，期间继续 queue redraw。`dt=0` 只在测试/未推进手动时钟时出现，不是 runaway render；最终静止帧 redraw 是必要的。 | verify_b29_animation_redraw |
| B-35 | 低 | PARTIAL（规则成立，当前不可触发） | `crates/nekoland-shell/src/policy/stage.rs:21`、`:54`、`:442`；`crates/nekoland-shell/src/policy/ingest.rs:487-491`、`:522`、`:628`、`:657`、`:683`、`:710`、`:733`、`:803`、`:834` | `Query<(Entity, Option<&OnOutput>, Option<&ParentWindow>)>` 和 `Query<(Entity, Option<&ParentWindow>, Option<&OnOutput>)>` 没有必需组件或 `With<Window>`/`Without<IsResource>`；Bevy 0.20 资源实体带 `IsResource` 且默认查询不排除，所以 `move_to_output`、`destroyed`、`root_window` 的 `windows.iter()` 会枚举资源实体，违反 R-ECS-5。当前可达输入都先经窗口/IPC `Window` 校验，资源实体只增加固定扫描量（`root_window` 的计数上界也把资源算进去），尚无已复现的误写；加 `With<Window>, Without<IsResource>` 即可同时排除资源与伪造实体。 | verify_b35_query_resource_entities |

### REJECTED / 重复

| ID | 原主张 | 结论 | 证据 |
|---|---|---|---|
| B-03 | `LayoutStats` 清零掩盖同轮重复布局 | REJECTED；仅命名/文档歧义 | 清零在调度前；`layout_windows` 只注册一次、`app.update()` 只有一处，每轮最多一次。`layout_updates()` 返回历史最大值。 |
| B-04 | `Commands` 延迟导致同轮仍看到旧 fullscreen 真值 | REJECTED | `Commands` 在 `PreUpdate` 调度末尾应用，`Update`/`PostUpdate` 能看到；现有 `a_split_window_cannot_request_fullscreen` 通过。 |
| B-04a | 移除 fullscreen 请求后同轮状态残留 | REJECTED | 移除命令同轮 `derive_window_states` 会修正 `TargetStates`；真实问题是 B-04b 的 Split 未清请求。 |
| B-05 | `mapped` 先排队 remove 再读窗口，延迟影响字段 | REJECTED | 该查询只取 `Option<ParentWindow>`/`Option<OnOutput>`，没有 `Without<Unmapped>`；命令在调度末尾应用，后续 Layout/Export 已看到映射状态。 |
| B-06 | `unmap` 先 insert 再读旧值导致布局/导出错误 | REJECTED | 随后立即从舞台移除；下一阶段查询已看到 `Unmapped`。属可读性建议，不是缺陷。 |
| B-07 | `focus_floating` 不按 `Unmapped` 过滤会选未映射窗口 | REJECTED | `focus_floating` 只操作 `OutputStage`；映射后的窗口当轮进入舞台是预期行为。 |
| B-08 | 不同批次注册的 SystemSet 顺序不生效 | REJECTED | Bevy `configure_sets` 对同调度后续注册的 system 同样生效；Stage 链在 Layout 前。 |
| B-09 | 菜单保留旧 rect 会永不更新 | REJECTED | 只对已存在的同一 `SurfaceKind::Menu(_)` 保留；bin 每轮 `build_menu` 重新测量并 `set_ui_rect` 回写；切换 kind 走新建路径。剩余问题是 B-22 的每轮 diff。 |
| B-12 | 多个 `MessageReader` 会互相消费 Message | REJECTED | `MessageReader` 持有每个 system 独立的 `Local<MessageCursor<M>>`；同一 Message 可被多个 system 读取。 |
| B-20 / B-25 | 与 B-15 重复 | 合并到 B-15 | 同一 `PowerState` 重复推导、tty 熄屏 `clear` 失效。 |
| B-21 | 与 B-16 重复 | 合并到 B-16 | IPC RotationLock 读取 World。 |
| B-26 | 与 B-18 重复 | 合并到 B-18 | 全局 UI 资源变化广播全部输出。 |

## 用户报告的全屏点击问题

- 用户反馈：全屏客户端点一下屏幕就会让合成器退出全屏，但客户端仍保持全屏。
- `crates/nekoland/tests/tmp_fullscreen_click.rs` 用 headless 公开接口测了：
  - 内容 touch tap；
  - pointer tap；
  - 顶边 tap。
- 三个测试均未改变 `stage`、窗口 rect 或 `fullscreen`，全部通过。
- 当前不能由普通单窗口点击路径复现。B-04b 的 stale fullscreen + Split 状态污染与此相关，但不是普通点击路径。
- 仍需真机证据：输入类型（触摸/指针/笔）、全屏来源（客户端 `set_fullscreen` vs 合成器 `Maximize`）、标题栏/窗口菜单路径。不能声称本审查已解决该用户现象。

### 本轮临时文件

- `crates/nekoland/tests/tmp_fullscreen_click.rs`：用户全屏点击 headless 探针，3 个用例通过。
- `crates/nekoland-shell/tests/tmp_lock_redraw.rs`：B-31 锁屏/熄屏静止帧探针；复现时 2 个用例失败（`redraw=[output]`），现标记 `#[ignore]`，保留可运行证据。
- 两者都未进入产品代码、未提交；可按需要删除或改成正式回归测试。

## 核实记录

- `verify_b01_layout_trigger`：确认 `window_layout_changed` 主要缺口是组件移除不触发 `Changed<T>`；普通 fullscreen 请求因同时写 `WantsFullscreen` 能触发。结论 PARTIAL。
- `verify_b02_static_workarea`：确认 `layout_work_areas` 无 run condition、每轮遍历输出并扫描窗口；`set_if_neq` 相同值不标脏，所以是性能/spec 问题而非状态错误；现有 idle 测试覆盖不到。结论 CONFIRMED。
- `verify_b03_layoutstats`：核对 `Shell::update`、`lib.rs` 注册、Bevy `App::update` 主调度和扫描测试；`LayoutStats` 清零不掩盖同轮重复；`layout_updates()` 是历史最大值。REJECTED。
- `verify_b04_fullscreen_commands`：确认 `Commands` 在调度边界应用、现有 Split fullscreen 测试通过。REJECTED。
- `verify_b04a_split_fullscreen`：确认移除命令后同轮 `derive_window_states` 会修正 `TargetStates`，派生 B-04b 为真实状态错误：Split 没有清理 fullscreen 请求，派生状态仍按 fullscreen，影响工作区和顶栏。CONFIRMED（B-04b）；原 B-04a 主张 REJECTED。
- `verify_b05_mapped_commands`：确认 `mapped` 查询不读 `Unmapped`、`focus_floating` 不检查 `Unmapped`；REJECTED B-05/B-06/B-07。
- `verify_b09_menu_rect`：确认菜单旧 rect 是等待 bin 测量回写的设计选择；REJECTED。
- `verify_b10_surface_damage`：探针复现 `Decoration::Server -> Client` 同轮 `redraw=[]`、旧像素残留。CONFIRMED（仅删除路径）。
- `verify_b11_derive_states`：确认 `derive_window_states` 无过滤、父链回溯最坏接近 O(N²)；`update_focus` 同样全窗口扫描。CONFIRMED。
- `verify_b13_summary_components`：确认 `summary_tick` 缺失但当前无 contiguous/parallel 收益；`UiOffset`/`UiOpacity`/`UiScale` 缺失造成 menu 淡出、Launchpad 缩放等 spec 07 行为只由 bin 近似或缺失。CONFIRMED。
- `verify_b14_dead_output_enter`：确认 `output_enter` 无状态影响且无调用方；PUBLIC API 卫生问题。CONFIRMED。
- `verify_b15_power_duplicate`：确认 PowerState 重复推导，真正 tty bug 是 `was_on=false` 跳过 `clear_drm_output()`；记录别名 `verify_b25_power_duplicate`。CONFIRMED。
- `verify_b16_rotation_lock_read`：确认 IPC RotationLock 读 World 只为复制值，实际写入 shell；无状态错误。CONFIRMED。
- `verify_b17_benchmark`（记录名 `verify_b17_benchmark`）：确认基准绕过 `Shell::update`、没有布局组件、不测真实路径、无 10 µs 断言；当前约 12 µs。CONFIRMED。
- `verify_b18_global_damage`：确认 15 个资源折叠成 `global_changed` 并 queue 全部输出；PowerMenu/Banner/Switcher 有目标输出仍广播。CONFIRMED。
- `verify_b19_entity_bits`：headless 发单条 IPC 复现进程退出 101；低 32 位为 0 的 u64 会 panic。CONFIRMED。
- `verify_b19_ui_sync_idle`：确认 `sync_ui_surfaces` 无 run_if、每轮全量 diff、不在 Layout SystemSet。CONFIRMED（B-22）。
- `verify_b20_export_configures_idle`：确认 `export_configures` 无 run_if/Changed、每轮 O(windows) 扫描；重试依赖全扫。CONFIRMED（B-23）。
- `verify_b24_ui_rect_bypass`：确认真实 headless 运行中 Control Center/Banner runtime 高度与 shell 固定高度不一致，底部内容会被 Dismiss；其余是冗余副本。PARTIAL。
- `verify_b27_ipc_ui_action_derivation`：确认 IPC 读 World 后 `push_action`，绕过 u0 源码扫描；二输出 launchpad show/toggle 保持 `open=false`。CONFIRMED。
- `verify_b28_shell_ui_action_msg`：确认 shell 侧 `dismiss_on_touch`/键盘直接构造 `UiActionMsg`；`Dismiss` 未登记；Input 内两个 system 无显式顺序。CONFIRMED，当前无用户可见回归。
- `verify_b29_animation_redraw`：确认 unmap 后动画不停止；`dt=0` 只在测试/未推进时钟出现；静止帧 redraw 必要。PARTIAL。
- `verify_b30_initial_configure_mark`：确认 order、`send_configure` 不返回 Result、标题栏比较无问题；启动期 WorkArea 与 viewport 标记不收敛是邻近真实问题。PARTIAL。
- `verify_b31_lock_suspend_churn`：独立探针复现锁屏/lid 每轮 `redraw=[output]`、最终 `suspended=true`；确认两次 `set_if_neq` 造成 `Changed<TargetStates>`。CONFIRMED。
- `verify_b32_focus_child_stacking`：确认 `.last()` 无 stacking 语义、未检查 Modal/OnOutput/suspended；探针证明旧模态子窗口 Stacking(5) 输给新子窗口 Stacking(4)、非模态新子窗口也能抢焦点、其他输出子窗口也能抢焦点。CONFIRMED。
- `verify_b33_sensor_rotation_boundary`：确认 bin 抢先决策/执行旋转、shell 只记录 `Rotation.target`；单输出可复现变换早于 configure/commit 的时序错误；多输出取 HashMap 任意输出。CONFIRMED。
- `verify_b34_visible_order_n2`：确认每节点新建 `try_query` 全表扫 ParentWindow，最坏 Θ(W²)；100 链式/星形约 69/62 µs/次、800 链式约 1.19 ms/次；无缓存。CONFIRMED。
- `verify_b35_query_resource_entities`：确认两个无必需组件的查询会枚举资源实体、`root_window`/`move_to_output` 的扫描计入资源，违反 R-ECS-5；但当前 ClientMsg/IPC 入口都有 `Window` 校验，无资源实体误写路径，`Changed<OutputStage>` 等带组件查询不受影响。PARTIAL，严重度低。
- B-12：Bevy 0.20.1 `message_reader.rs` 显示 `MessageReader` 内含 `Local<MessageCursor<M>>`，游标按 system 实例保存；REJECTED。

## 未覆盖 / 限制

- `crates/nekoland-shell/src/policy/input.rs` 的极长测试尾部/个别识别器分支是按函数地图和关键区间核对，不是逐行全文；其余 policy 文件已逐行。
- `crates/nekoland/src/protocols.rs` 的 Smithay handler 只审了与 Entity/World 交互的部分；纯协议转发按 `nekoland-smithay` 范围，未逐行。
- `crates/nekoland/src/backend/tty.rs` 的 DRM/EGL 初始化是交叉核对，重点检查 Entity/Handles/状态回流，不是渲染后端完整审查。
- `docs/research/ecs-bench` 的数值只作 Bevy 0.20 基线；未把它当产品成本证据。
- 没有真机 tty/锁屏/多输出设备，B-31 的 headless 唤醒复现不能替代真机功耗测量；B-30 的第二次 configure 需要在客户端首发 commit 早于 first update 的时序下真机或 headless 抓包确认。

## 验证命令与结果

本轮未修改产品源码。只新增/调整了审查台账与临时探针：

- `cargo fmt --check`：通过（`cargo fmt` 只格式化临时探针）。
- `cargo test -p nekoland-shell --test tmp_lock_redraw -- --nocapture`：2 ignored（B-31 复现；此前运行两次失败，输出 `redraw=[output]`）。
- `cargo test -p nekoland --test tmp_fullscreen_click -- --nocapture`：3 passed。
- `cargo test -p nekoland-shell --lib --quiet`：190 passed（此前）。
- `cargo test -p nekoland --test u0 --quiet`：4 passed。
- `cargo bench -p nekoland-shell --bench update --no-run`：编译通过；bench 实测约 12.07–12.67 µs。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo test --workspace`（默认并行）：2 次都在 `m0::repeated_input_does_not_leak_loop_timers` 失败，`timer_registration_total` 在 `Clock` 到点时从 3 变成 5；单独运行该测试 3 次均通过。属测试对真实时钟/分钟边界的时序敏感，不是产品代码改动导致的失败。
- `cargo test --workspace -- --test-threads=1`：全量通过；包括 `m0 17`、`m2 29`、`m3 30`、`m4 8`、`m5 27`、`m6 13`、`u0 4`、`nekoland 30`、`nekoland-shell 190`，临时 B-31 测试 2 ignored。
- 计数（AGENTS.md §4）：`relayout()/dispatch()` = 0；`queue_redraw`/`queue_all_outputs()` = 32；bin 内字面量 `UiActionMsg {` = 1；shell 内 `fn …(world/w: &mut World)` = 2（均在 `#[cfg(test)]` 的测试辅助函数中，生产代码 0）。

## 结论摘要

本轮独立审查确认了 24 个有效 finding（含 PARTIAL 子项），按表中严重度分为高 3 个、
中高 3 个、中 8 个、低-中 6 个、低 4 个；中/低跨输出的两项按较严重一侧计数。
另有 9 个原主张被 REJECTED、4 个重复 ID 合并。
最需要先修的是：

1. B-31：锁屏/熄屏静止帧每轮重画，直接影响功耗和“静止不唤醒”。
2. B-19：IPC 外部 u64 触发 panic/进程退出。
3. B-33：bin 抢先旋转，单输出也可让输出变换早于窗口 configure/commit；多输出还会选错输出。
4. B-34：`visible_window_order` 每节点全表扫，100 窗口已是几十 µs，800 窗口到毫秒级。
5. B-04b / B-27 / B-32：Split stale fullscreen、IPC Launchpad 二输出 toggle 失效、子对话框焦点不按 stacking/模态选择。

## 修复建议（按根因）

1. **调度与脏标记**：B-31 不能只把 `set_if_neq` 换成 `set`；要先统一 `suspend_background`
   与 `derive_window_states` 对 `TargetStates.suspended` 的唯一写者，再让
   `Changed<TargetStates>` 只在最终值变化时触发。B-02/B-11/B-22/B-23 需要
   run condition + 明确 dirty set；`export_configures` 的重试不能简单用
   `Changed` 一刀切。B-01 要监听 `TargetStates` 或显式处理组件移除。
2. **ECS 查询边界**：B-35 的窗口查询统一加 `With<Window>, Without<IsResource>`；
   B-11/B-34 改为一次收集 parent/child 关系后遍历，不要在每个节点新建 query。
   B-32 用窗口自身 `Stacking`、`Modal`、`OnOutput`、`TargetStates` 选择子焦点，
   不依赖 Query 顺序。
3. **策略所有权与事务**：B-33 的 `inject_sensor` 只报告 Orientation，旋转决策、
   输出选择和 `PendingTransaction` 写入放回 shell；bin 只在事务完成时应用变换。
   B-27/B-16 的 IPC 路径只发事件，不读 World 后伪造 `UiActionMsg`；B-28 把
   shell 侧直接构造的 `UiActionMsg` 改为报告事件，并给 Input 内的相关 system
   显式顺序或合并。
4. **UI 几何与 damage**：B-24 让所有 bridge 通过 `Shell::set_ui_rect` 回写，
   删除 runtime rect 的直接副本；B-10 的 surface 删除要在同轮产生 damage；
   B-18 按目标输出发送 damage，保留 `global_changed` 只给真正全局的界面块。
5. **安全与性能验收**：B-19 用 `Entity::try_from_bits` 或先校验再返回错误，
   IPC 不得 panic；B-17 的 bench 必须走 `Shell::update` 并构造真实布局组件，
   加 10 µs 断言；B-13 的动画字段和命中盒按 spec 07 落到 shell 组件，
   不要让 bin 继续维护近似值。

本台账保留证据和行号，便于后续按任务编号逐项开修复；临时探针不属于产品代码。

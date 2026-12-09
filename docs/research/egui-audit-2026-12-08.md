# egui 代码审查（2026-12-08）

目标：覆盖项目内全部 egui/egui_glow 代码，判断正确性、最优性和效率；逐条记录 finding，并派独立 subagent 核实。最终报告以本文件为准。

## 1. 覆盖矩阵

版本边界：`egui = 0.37.0`、`egui_glow = 0.37.0`，均 `default-features = false`（根 `Cargo.toml`）。审查依据为 `.agents/skills/nekoland-egui/SKILL.md`、`docs/spec/07-ui.md`、`docs/spec/11-testing.md` 以及本机 0.37 源码。

### 1.1 `nekoland` 运行时

| 文件 | 审查内容 | 状态 |
|---|---|---|
| `crates/nekoland/src/ui_renderer.rs` | egui_glow Painter、副作用 GL 状态、离屏纹理生命周期 | 已审；F-013（原命题 REJECTED，仅低优先级释放延迟） |
| `crates/nekoland/src/ui_output.rs` | 每输出 Context、ViewportId、RawInput、缩放、多 pass、repaint_delay | 已审；F-002、F-012、F-024。缩放路径已按 skill 目标写法核对：`RawInput.viewports[viewport].native_pixels_per_point = Some(scale)`，`zoom_factor` 保持默认；生产代码无 `set_pixels_per_point`/`set_zoom_factor`/`ViewportId::ROOT`（仅 `nekoland-ui/src/lib.rs:605` 的测试用 ROOT）。skill 第 4 节标注的旧错误行号已不适用于当前 baseline。 |
| `crates/nekoland/src/ui_runtime.rs` | Surface 生命周期、事件队列、纹理缓存、命中测试、重画调度 | 已审；F-001、F-006、F-013（边缘）、F-017 |
| `crates/nekoland/src/ui_effects.rs` | 是否与 egui 界面块调度/合成有关 | 已审无 finding（窗口阴影/SDF shader，非 egui 绘制调度；其 uniform 无害） |

### 1.2 `nekoland` bridge

| 文件 | 审查内容 | 状态 |
|---|---|---|
| `crates/nekoland/src/bridge/top_bar.rs` | View 构建、hash、重画条件、纹理合成 | 已审；F-003、F-014、F-032 |
| `crates/nekoland/src/bridge/control_center.rs` | 面板定位、View 构建、重画条件 | 已审；F-009、F-014、F-026b |
| `crates/nekoland/src/bridge/launchpad.rs` | Launchpad View、动画合成、事件 | 已审；F-004、F-014、F-033 |
| `crates/nekoland/src/bridge/window_list.rs` | 窗口列表 View、缩略图布局、事件 | 已审；F-014、F-034 |
| `crates/nekoland/src/bridge/menu.rs` | 菜单 View、锚点、宽度回写、重画 | 已审；F-014、F-031（菜单开关/返回小目标） |
| `crates/nekoland/src/bridge/notification_center.rs` | 通知中心 View、重画、定位 | 已审；F-009、F-014、F-020 |
| `crates/nekoland/src/bridge/banner.rs` | 通知气泡 View、定位、淡出 | 已审；F-014、F-018、F-019、F-023、F-031 |
| `crates/nekoland/src/bridge/power_dialog.rs` | 电源框 View、composited rect | 已审；F-014、F-026 |
| `crates/nekoland/src/bridge/switcher.rs` | 切换器 View、缩略图、事件 | 已审；F-014、F-028、F-030 |
| `crates/nekoland/src/bridge/osk.rs` | 屏幕键盘 View/纹理、触点例外 | 已审无 finding（OSK 走 shell 状态机，egui 只画；hit_rect 正确） |
| `crates/nekoland/src/bridge/osk_bridge.rs` | 顶栏 OSK 图标与状态 | 已审；F-005（硬编码 TopBar）、F-007（InternalFocus 优先） |
| `crates/nekoland/src/bridge/osd.rs` | OSD View、重画、定位 | 已审；F-009（固定 Comfortable/高度）、F-014 |
| `crates/nekoland/src/bridge/title_bar.rs` | 标题栏 View、输入、composited rect | 已审；F-014、F-027、F-027b |
| `crates/nekoland/src/bridge/input.rs` | 输入到 egui 事件、长按/键盘/指针路径 | 已审；F-007、F-025a、F-026、F-026b |
| `crates/nekoland/src/bridge/touch.rs` | 触点归属、UI touch 生命周期、Cancel | 已审；F-005、F-016（Stage）、F-034、F-036 |
| `crates/nekoland/src/bridge/ui_input.rs` | 长按、键、文字事件 | 已审；F-005、F-007、F-025a |
| `crates/nekoland/src/bridge/ui_surface.rs` | 事件局部化和 composite 缩放；End/Cancel 事件 | 已审；F-008、F-033（触摸只转主触点）、F-036（Cancel 被当点击） |
| `crates/nekoland/src/bridge/render.rs` | UI 层合成顺序、输出定位、重画循环 | 已审；F-014（壁纸/抓手/旋转快照）、F-029 |
| `crates/nekoland/src/bridge/clipped_surface.rs` | 窗口缩略图圆角裁剪元素的 scale/src/geometry（egui 合成相邻路径） | 已审无 finding（输出 `scale` 正确传入，`Scale::from(scale)`，不属于 F-014 漏点） |
| `crates/nekoland/src/bridge/window.rs` | 窗口销毁时清理 UI 触点状态 | 已审无 finding（`state.ui.clear_ui_touches()`，避免窗口关闭后残留 UI 触摸） |
| `crates/nekoland/src/bridge/ipc.rs` | `dump` 的控件矩形、测试接口 | 已审；F-010（Widget.rect 仅 dump/测试用）、F-029（icon_bytes 统计）、F-031（dump/命中不一致） |
| `crates/nekoland/src/bridge/ops.rs` | UI 相关 op/输出 damage | 已审；F-023（NotificationHide 处理） |
| `crates/nekoland/src/bridge/mod.rs` | 模块挂接和共享导入 | 已审；F-029（UiRenderCache 定义） |
| `crates/nekoland/src/bridge/frame.rs` | 帧调度、标题栏/UI 重画与输出唤醒 | 已审无 finding（重画走每个 bridge 的 repaint_delay；静止时无 UiRepaint 的现有唤醒测试覆盖） |
| `crates/nekoland/src/bridge/ui_actions.rs` | egui `UiAction` 到 `UiActionMsg` 的转换、surface/输入方式 | 已审；F-006（surface 恒 None、opened_by 从 TopBar 读） |

### 1.3 `nekoland-ui`

| 文件 | 审查内容 | 状态 |
|---|---|---|
| `crates/nekoland-ui/src/lib.rs` | TopBarState、顶栏绘制、Widget/Action、字体、测试 | 已审；F-003、F-004（Widget rect 复用）、F-010、F-011、F-032 |
| `crates/nekoland-ui/src/theme.rs` | 主题、字体加载、egui Visuals、对比度 | 已审；F-017、F-022、F-024、F-032（Monospace 映射） |
| `crates/nekoland-ui/src/icons.rs` | SVG 光栅化、纹理缓存、缩放 | 已审无 finding（按请求尺寸光栅化；缺图标返回 None，不 panic） |
| `crates/nekoland-ui/src/control_center.rs` | 主/网络/蓝牙页、滑块、开关、键盘操作 | 已审；F-009、F-010、F-011、F-026b、F-031 |
| `crates/nekoland-ui/src/launchpad.rs` | 搜索、网格、图标、分页、拖拽、右键菜单 | 已审；F-004、F-011、F-020、F-021、F-025a、F-031、F-033 |
| `crates/nekoland-ui/src/window_list.rs` | 窗口列表、空态、标题、关闭按钮 | 已审；F-011、F-031、F-034 |
| `crates/nekoland-ui/src/menu.rs` | 菜单绘制、尺寸、键盘/悬停 | 已审；F-011、F-031 |
| `crates/nekoland-ui/src/notification_center.rs` | 通知列表、日历、高度、滚动 | 已审；F-009、F-011、F-020、F-031 |
| `crates/nekoland-ui/src/banner.rs` | 通知气泡、按钮、高度 | 已审；F-011、F-018、F-019、F-023、F-031 |
| `crates/nekoland-ui/src/power_dialog.rs` | 电源框、确认框、按钮 | 已审；F-011、F-026 |
| `crates/nekoland-ui/src/switcher.rs` | 切换器卡片、标题、按钮 | 已审；F-011、F-028、F-030 |
| `crates/nekoland-ui/src/osd.rs` | OSD、滑块、图标 | 已审；F-009、F-011 |
| `crates/nekoland-ui/src/osk.rs` | 键盘绘制、多触点视觉、形态 | 已审无 finding（布局由 shell 给，视觉/命中与 OSK 状态机一致） |
| `crates/nekoland-ui/src/title_bar.rs` | 标题栏、按钮、抓手 | 已审；F-011、F-027、F-027b |
| `crates/nekoland-ui/src/wifi_password.rs` | 密码框、连接按钮 | 已审；F-007、F-011（子入口测试缺口）、F-031（按钮 34 px/字段 36 px） |

### 1.4 测试与依赖

| 文件/范围 | 审查内容 | 状态 |
|---|---|---|
| `crates/nekoland/tests/m2.rs`、`m3.rs`、`m5.rs`、`m6.rs`、`u0.rs` | egui 截图/重画/命中/输入测试覆盖 | 已审；F-011（ui 单元测试不足）、F-012（多 pass 缺口）、F-014（1.5x 像素断言缺口）、F-018/019/020/021/023/025a/026/026b/027/027b/030/034/035/036 的测试缺口 |
| `crates/nekoland/tests/common/mod.rs` | headless 截图、dump、输入注入 | 已审无 finding（测试字体从 `tests/fonts/` 加载，输入注入够用；但见 F-011 的覆盖缺口） |
| `crates/nekoland-shell/src/shell.rs` | 只读核对 UI surface 归属、命中顺序、打开/关闭与键盘焦点边界（R-CRATE-3） | 已审；F-005、F-006、F-007、F-026、F-026b、F-034、F-035、F-036 |
| `crates/nekoland-shell/src/ui.rs` | 只读核对 egui 本应不依赖的 UI 策略/几何边界（R-CRATE-3） | 已审；F-006、F-009、F-027b、F-030、F-034 |
| `crates/nekoland-shell/src/ui/menu.rs` | 只读核对菜单模型、锚点与宽度回写 | 已审；F-006、F-032 |
| `crates/nekoland-shell/src/ui/metrics.rs` | 只读核对标题栏/顶栏/控件密度尺寸 | 已审；F-027b |
| `crates/nekoland-shell/src/switcher.rs` | 只读核对切换器选中模型与候选项语义 | 已审；F-028、F-030 |
| `crates/nekoland-shell/src/policy/recognizer.rs` | 只读核对标题栏命中、边缘手势与触摸归属 | 已审；F-027b、F-033、F-036 |
| `crates/nekoland-shell/src/policy/top_edge.rs`、`policy/decorations.rs` | 只读核对顶边/装饰命中是否与 egui 表面冲突 | 已审无 finding（仅在 UI 外区域作用，未绕过 egui 的 surface 归属） |
| `crates/nekoland-shell/src/policy/osk_touch.rs` | OSK 触摸策略与 egui 边界（OSK 不走 egui） | 已审无 finding（OSK 独立状态机符合 spec 07 §2.3 例外） |
| `crates/nekoland-shell/src/policy/system.rs`、`animation.rs` | UI 开合 spring 采样、progress/opacity、surface 生命周期 | 已审；F-035（大步长显式欧拉发散） |
| `crates/nekoland-shell/src/focus.rs`、`policy/ui_input.rs` | Internal focus、UI action、Launchpad 开关 | 已审；F-007、F-015（缺失 feature）、F-026、F-026b、F-035 |
| `crates/nekoland-shell/src/export.rs`、`lib.rs`、`components.rs`、`apps.rs` | UI surface 导出/damage、UiOffset/UiOpacity/UiScale、Launchpad/WindowList 状态 | 已审；F-001、F-005、F-006、F-009、F-027b、F-030、F-034、F-035 |
| `crates/nekoland/src/state/mod.rs`、`bridge/input_device.rs`、`bridge/input_state.rs`、`loader.rs`、`icons.rs` | UI runtime 持有、libinput 轴/按钮、指针/触点状态、字体/图标加载 | 已审；F-007、F-008、F-016、F-017、F-022、F-029、F-036 |
| `crates/nekoland-shell/src/policy/{input,key,ingest,layout}.rs`、`policy/stage.rs`、`switcher.rs`、`ui/menu.rs` | Launchpad/窗口列表输入、分屏切换器计数、顶栏收纳/刘海工作区、菜单锚点 | 已审；F-006、F-009、F-015、F-016、F-030、F-032、F-033、F-034、F-035 |
| `crates/nekoland-config/src/lib.rs`、`crates/nekoland/src/bridge/gesture.rs`、`notification.rs`、`dbus_bridge.rs` | UI 配置/刘海模型、Stage 合成点击、通知 D-Bus 动作 | 已审；F-015、F-016、F-019、F-023、F-032 |
| `Cargo.toml`、`crates/*/Cargo.toml` | egui feature、重复依赖、版本一致性 | 已审无 finding（`egui`/`egui_glow` 均 `=0.37.0`、`default-features=false`，无重复依赖） |
| `docs/spec/07-ui.md` §2、`docs/spec/11-testing.md` §5–6 | 必须满足的行为和测试要求 | 已审；F-011、F-012、F-014、F-017、F-022、F-031、F-032、F-033 等 spec 未实现/测试缺口 |

## 2. 审查方法

1. 每个文件按“API 正确性、状态/生命周期、布局/输入、性能、测试”五项检查。
2. 对照 egui 0.37 本地源码核实 API 和行为，不按旧教程推断。
3. 对照 spec 中 R-UI-*、R-ECS-*、R-LOOP-* 和 §2.1–§2.9 的要求。
4. finding 编号 `F-001` 起。每条必须包含：位置、现象、证据、影响、建议、核实状态。
5. 每条 finding 派一个独立 subagent 核实；核实结论分 `CONFIRMED`、`REJECTED`、`NEEDS-MORE-EVIDENCE`。
6. 最后按文件做覆盖审计：矩阵中每项必须标为“已审且无 finding”或“已审且有 finding 编号”。

实际执行顺序如下（与覆盖矩阵一一对应）：

| 阶段 | 范围 | 产物 |
|---|---|---|
| A | `Cargo.toml`、`ui_renderer.rs`、`ui_output.rs`、`ui_runtime.rs`、`ui_effects.rs` | F-001、F-002、F-012、F-013、F-017、F-024 等运行时 finding |
| B | `bridge/` 的 View 构建、合成、输入与 dump（含 `clipped_surface.rs`、`window.rs` 相邻路径） | F-005、F-006、F-008、F-014、F-025a、F-026、F-027、F-031、F-034、F-035、F-036 等 bridge finding |
| C | `nekoland-ui` 全部 15 个源文件，逐 View 检查绘制、交互、Widget 登记、测试 | F-004、F-007、F-009、F-010、F-011、F-018、F-019、F-020、F-021、F-022、F-023、F-028、F-029、F-030、F-031、F-032、F-033 等 UI finding |
| D | shell 的 UI 几何/归属（`shell.rs`、`ui.rs`、`ui/menu.rs`、`switcher.rs`、policy 的输入/焦点/动画/导出） | F-005、F-006、F-007、F-009、F-015、F-016、F-027b、F-030、F-032、F-034、F-035、F-036 |
| E | 测试与截图证据（`m2/m3/m5/m6/u0`、`tests/common`、`target/ui-review`、设计基准） | 测试缺口、视觉对比限制、F-014 的 1.5x 结论 |

阶段 B/C 每发现一条 finding，立即派独立 subagent 核实并在 §3 写“核实”行，再继续下一文件；因此 finding 与核实记录不是事后补写。

### 2.1 与 skill 硬规则的逐条对照

| skill 规则 | 审查结果 |
|---|---|
| 每输出一个 `Context`/`Painter`，各块只持有自己的 `GlesTexture` | 通过。`UiRuntime::ensure_surface` 按 output 建 `OutputUi`/`UiPainter`；`SurfaceRuntime` 只持 `UiTexture`；`textures_delta` 在 `paint_surface` 交给共享 painter（F-013 已核对生命周期）。 |
| 不用 `set_pixels_per_point`/`set_zoom_factor` 设缩放，不改 `ViewportId::ROOT` | 通过。缩放写 `RawInput.viewports[viewport].native_pixels_per_point`；生产代码无上述调用；测试只在 `nekoland-ui/src/lib.rs:605` 用 ROOT。 |
| 每个 pass 的 `repaint_delay` 从本块 `ViewportId` 读取；ZERO -> redraw、有限 -> timer、MAX -> disarm | 通过。`ui_output.rs:197-201` 按 `viewport_output.get(&viewport)` 取值；各 bridge 的 `refresh_*` 按此三分支处理；`tests/m5.rs:1848-1879` 覆盖静止时无 `UiRepaint`。 |
| 闭包内不做一次性副作用，多 pass 只保留最后 pass | 部分不符。当前无 `request_discard` 路径，但多 pass 会重复 `widgets`/拖动动作（F-002）；缺回归测试（F-012）。 |
| `Event::Touch` 与 `PointerMoved`/`PointerButton`/主触点附加发送；坐标转局部 | 通过（`ui_surface.rs:84-113`）；但 `End`/`Cancel` 都发 Primary 释放，Cancel 会误点击（F-036）。 |
| 长按由 shell 补发右键并取消点击，控件不在 egui 内计时 | 部分不符。450 ms 路径只发 TopBar（F-005），且 Cancel 语义不对（F-036）；Launchpad 右键菜单实际来自 egui 0.8 s long-touch。 |
| 物理键盘字符走 `Event::Text`，导航键走 `Event::Key` | 不符。字符键先命中 `Key::from_name` 并提前 return（F-025a）。 |
| ui 层不决定尺寸、不写状态，尺寸只在 shell | 部分不符。UI 仍写多份布局常量（F-009），含 Compact OSD 固定 Comfortable metrics 的 latent 分支；`Widget.rect` 与真实命中/视觉分离不清（F-010）。 |
| `View` 的 `Hash` 覆盖所有影响绘制的字段，hash 不变且无输入时复用纹理 | 通过。`TitleBarView` 的 `icon/icon_path` 已进入 Hash；xdg buffer 变化由 bridge 每帧重建覆盖层并 `queue_all_outputs`。整体门禁是 `rendered.dirty \|\| view_hash != Some(hash) \|\| has_input()`，方向正确。 |
| 不开内置字体、字体加载完才画 | 部分不符。字体链有空集放行和 CJK 假回退（F-017/F-022）。 |
| 离屏纹理 `Abgr8888`、画完恢复 `UNPACK_ALIGNMENT=4`、合成翻转 | 通过。`ui_renderer.rs` 按此实现；`TextureRenderElement` 的 `Flipped180`/`scale` 是 F-014 的合成侧问题。 |
| UI 改动跑截图/唤醒测试 | 部分不符。现有截图覆盖 1x/1.5x，但缺 1.5x 像素断言；UI 单测不足（F-011）。 |

## 3. Findings

### 3.0 按出现原因分类（修复顺序）

每条 finding 只归一个主类；跨类的根因写在备注里，但按主类排期。修复顺序固定为：
**硬逻辑错误 → 意料外失误 → 设计不合理**。前两类全部修完并验证后，才进入第三类；
第三类每条按「重构方案 → 方案审查 → 实施 → 验证 → 合理性评估 → 记录」执行。
`REJECTED`、重复项和纯 spec 缺口不排期。

| 主类 | ID | 主因 | 备注 |
|---|---|---|---|
| 硬逻辑错误 | F-014 | 纹理已按输出物理尺寸栅格化，却仍按 UI 逻辑尺寸 + `scale=1` 合成，源矩形只覆盖左上逻辑区域 | 已修：标准 `TextureRenderElement` 保留，内部改报物理尺寸，外包 `RescaleRenderElement`；1.5x 顶栏与标题栏截图回归通过 |
| 硬逻辑错误 | F-016 | Stage 合成点击使用 `pointer_location`，而不是触点坐标 | 已修：`Op::PointerClick` 携带触点坐标，合成指针也更新到该点；shell 测试通过 |
| 硬逻辑错误 | F-004 | Launchpad overlay 用 cell rect 代替 icon rect | 已修：`Widget.icon` + bridge 使用 icon rect；UI 单测通过 |
| 硬逻辑错误 | F-008 | `amount()` 与 `amount_v120()/120` 相加，滚轮数值重复计数 | 已修：二选一而非相加；`Source`/phase 传播属设计子项 |
| 硬逻辑错误 | F-005 | 长按固定发送到 TopBar surface | 已修：按实际 UI surface 发；shell/bridge 路径已改 |
| 硬逻辑错误 | F-006 | `last_input(output)` 固定读 TopBar | 已修：`last_input_of(surface, output)` + 动作携带 surface |
| 硬逻辑错误 | F-007 | 内部文本框与 egui `TextEdit` 两套事实源；离开界面不清 `InternalFocus` | 已修：密码草稿按 key 取真值，开合界面清内部焦点；shell 测试通过 |
| 硬逻辑错误 | F-017 | 空 `FontSet` 仍置 `fonts_loaded=true` | 已修：空集不置门禁；单测通过 |
| 硬逻辑错误 | F-022 | 缺失 CJK 字体时回退 Latin，并当作 CJK | 已修：CJK 只查精确 family；单测通过 |
| 硬逻辑错误 | F-018 | 通知正文交互区在动作按钮之后创建，盖住按钮 | 已修：先建 body 再建按钮；UI 命中测试通过 |
| 硬逻辑错误 | F-019 | 成对 `key,label` actions 被当扁平字符串并两次加一 | 已修：`Notification` 解析 key/label，动作携带 key；双端单测通过 |
| 硬逻辑错误 | F-020 | 通知卡片停止条件未扣除日历保留区 | 已修：卡片视口扣除日历保留区，支持滚轮/拖动；UI 测试通过 |
| 硬逻辑错误 | F-021 | 用逐帧平滑 delta 与固定 24 px 比较 | 已修：按原始 wheel 事件累计；单档滚轮单测通过 |
| 硬逻辑错误 | F-025a | 可打印字符先命中 `egui::Key` 并提前返回 | 已修：先发 `Event::Text`；集成测试通过 |
| 硬逻辑错误 | F-030 | 切换器候选用 `recents.len()`，bridge 按窗口展开 | 已修：统一展开候选计数与映射；分屏单测通过 |
| 硬逻辑错误 | F-034 | Overview 归属先返回 `Stage`，WindowList 的 egui 控件不可达 | 已修：WindowList 优先命中；shell 测试通过 |
| 硬逻辑错误 | F-035 | spring 大步长显式欧拉过冲后夹回，又从 0 弹回 1 | 已修：受限子步积分；动画测试通过 |
| 硬逻辑错误 | F-036 | `End` 与 `Cancel` 都发 Primary 释放 | 已修：Cancel 不发按钮释放；UI 事件测试通过 |
| 硬逻辑错误 | F-038 | 旋转输出的截图用逻辑尺寸纹理配合带 transform 的 damage tracker，画面被裁成正方形 | 已修：截图统一逻辑方向 + `Transform::Normal`；旋转截图补底边像素回归 |
| 意料外失误 | F-002 | 多 pass 闭包外的 `widgets`/`clicked` 每次 pass 都追加 | 已修：每 pass 清空；`request_discard` 测试通过 |
| 意料外失误 | F-011 | 10 个公开绘制入口没有 `run_ui` 测试 | 已修：所有公开绘制入口与 Wi-Fi 密码子入口都有 `run_ui` 测试 |
| 意料外失误 | F-012 | 没有 `request_discard` 回归测试 | 已修：`ui_output` 多 pass 测试通过 |
| 意料外失误 | F-023 | Default/Action/Clear 通知路径漏清气泡与 `NotificationHide` | 已修：统一 `consume_banner`；shell 测试通过 |
| 意料外失误 | F-024 | `set_visuals` 写进当前主题槽，未同步 `ThemePreference` | 已修：`set_theme` + `set_visuals_of`；浅色槽测试通过 |
| 设计不合理 | F-001 | 每次 `ensure_surface` 都做全表 prune | 已修：每帧 prune 一次 + `HashSet`，见 2026-12-09 第五轮记录 |
| 设计不合理 | F-009 | 布局高度在 shell/UI/bridge 多处写死；OSD density 未参与几何 | 已修：三页布局/OSD/banner/通知中心/Wi-Fi 菜单/日历统一 metrics；见 2026-12-09 第二、七轮记录 |
| 设计不合理 | F-010 | `Widget.rect` 同时承担 dump、锚点、覆盖绘制，没有 hit/visual 区分 | 已闭合：`rect` 是 dump/锚点，`icon_rect` 只给覆盖层；第五轮修正 Launchpad 拖动时 `rect` 仍误跟视觉位移 |
| 设计不合理 | F-026 | 电源框视觉 `view.focus` 与 egui 实际焦点两套状态 | 已修：`view.focus` 映射到 `request_focus`，方向键/Enter/Space 有测试 |
| 设计不合理 | F-026b | 控制中心没有模块焦点模型和方向键/空格导航 | 已修：模块焦点、方向键/空格/焦点框和测试已落地 |
| 设计不合理 | F-031 | 触屏常驻控件命中区直接等于视觉尺寸，多数 18–44 px | 已修：视觉尺寸保持，命中区统一扩到 `control_height`（受面板裁剪）；见 2026-12-09 第五轮记录 |
| 设计不合理 | F-027 | 标题栏没有图标来源，也没有接 xdg-toplevel-icon | 已修：xdg-toplevel-icon 像素优先，desktop `Icon=` 回退；见 2026-12-09 第六轮记录 |
| 设计不合理 | F-027b | 标题栏按钮视觉/判定都是 24/32 | 已修：shell/UI 共用命中槽，宽松 44×40、紧凑 32×32；44 解释为水平宽度，不越过 40 px 标题栏 |
| 设计不合理 | F-028 | 切换器没有缩略图和应用图标 | 已修：窗口缩略图 + desktop 应用图标覆盖层共用 `SwitcherCardMetrics`；见 2026-12-09 第五轮记录 |
| 设计不合理 | F-029 | 图片缓存无 LRU、不读 `icon_cache_mb`、导入失败 strand | 已修：LRU + budget、启动读取配置、解码失败清 pending、壁纸独立生命周期 |
| 设计不合理 | F-033 | Launchpad 缺触摸横拖/边缘拖翻页，背景只注册 click | 已修：页宽吸附、跨帧拖拽状态、页码槽、拖动跟手；第五轮修正 `Widget.rect` 不跟视觉位移 |
| 设计不合理 | F-032 | 顶栏缺刘海避让、左侧收纳、名称截断和等宽时钟 | 部分修：名称截断、时钟固定槽位已落地；刘海/左侧菜单收纳按 `docs/plan.md:628` 推迟到 Asahi 支持 MacBook Air 之后 |
| 不排期 | F-003 | 与 F-014 同一根因，仅保留为症状证据 | 重复 |
| 不排期 | F-013 | 纹理尺寸“只增不减”被 REJECTED | 原命题不成立 |
| 不排期 | F-015 | 触控板两指点按右键是 spec 缺口，不是 0x110 映射 bug | 原命题 REJECTED；需单独立项 |

#### 2026-12-09 第五轮：重新审视六条重点 finding

用户点名的 F-010、F-027b、F-031、F-009、F-037、F-033 逐条复核结果：

- **F-010 / F-033：发现并修掉一个残留硬逻辑错误。** Launchpad 拖动时
  `cell` 已经 `translate(page_offset)`，但 `Widget.rect` 也用了这个视觉矩形，
  与第四轮“命中/登记保持提交页”的结论不一致。现在 `Widget.rect` 用
  `committed_cell`，只有 `icon_rect` 跟手；新增测试同时断言提交页 rect 不动、
  图标覆盖层随手指移动、松手 offset 归零。真实输入本来就走 `committed_cell`，
  所以这不是用户命中错误，但确实是 dump/测试几何的回归。
- **F-009 / F-037：复核后维持闭合。** 控制中心三页、OSD、banner、通知中心
  的布局边界都由 shell metrics 给出；`OsdView` 的 density 在 Hash 中，
  Compact/Comfortable 高度和滑块都不同。UI 里剩余的数字只影响字号、圆角、
  文字基线等纯视觉位置，不再影响面板边界或触点归属。
- **F-027b：按“44 是水平判定宽度”解决规格冲突。** 40 px 高的标题栏无法容纳
  44×44 判定区；强行溢出会抢走客户区顶部 4 px。新增 shell 的
  `title_bar_button_rects`，两个按钮各占 44×40（紧凑 32×32）命中槽，视觉按钮
  仍为 32/24。shell `title_bar_owner` 和 UI `interact` 共用同一函数；补了
  “视觉按钮外、命中槽内仍能关闭”的 UI/shell 测试。若以后要把 44 解释成
  垂直尺寸，必须先把标题栏改到 44；当前实现不越过标题栏边界。
- **F-031：把视觉尺寸和命中区拆开。** 新增 `touch_target`，在面板边界内把
  Banner/通知/窗口列表关闭、通知清除与日历翻页、控制中心静音/返回/开关/
  网络行、Wi-Fi 密码框与连接按钮、Wi-Fi 菜单开关等命中区扩到
  `control_height`。视觉不变，右键/键盘焦点仍使用原控件。滑块继续登记视觉
  track，真实拖动区保持更大的交互矩形；Launchpad 页码点继续使用 44 槽。
- **F-027 / F-028：共享真实图标覆盖层。** 新增 `bridge/icon.rs`，Launchpad、
  切换器和标题栏共用同一份 `UiRenderCache`、物理尺寸栅格化和
  `TextureRenderElement` 合成。标题栏的 desktop `Icon=` 路径现在会覆盖首字母
  占位；切换器新增 `SwitcherCardMetrics::icon`，bridge 在缩略图和 egui 表面
  之后合成真实应用图标。标题栏图标在窗口视觉缩放时按窗口中心同步缩放。
  仍缺 xdg-toplevel-icon 的 buffer 解码，所以 F-027 保留部分修；F-028 的
  “应用图标”已由 desktop 路径满足。
- **F-029：收口缓存生命周期。** 启动时读取 `debug.icon_cache_mb`，配置重载后
  立即 trim；loader 解码失败发送 `ImageFailed` 并清除 pending，之后可以重试；
  壁纸换路径时释放旧壁纸纹理和 luma，图标 LRU 与壁纸预算分离。GPU
  `import_memory` 失败仍保留 `rgba` 供下一次重试。
- **F-032 时钟回归：** 第四轮的固定槽曾用“最宽数字 × 全字符串字符数”，把空格
  和汉字也按数字宽算，导致 640×480 金标整体左移 4 px（308 像素超差）。改为
  `max(当前字符串宽度, "00:00" 宽度)` 后，分钟数字变化不再改槽宽，初始布局
  与 `tests/golden/canvas.png` 完全一致，未修改金标或验收阈值。

验证：`cargo test -p nekoland-ui --lib`（46）、
`cargo test -p nekoland-shell --lib`（230）、
`cargo test -p nekoland --lib`（48）通过；
`m0::screenshot_matches_golden_with_tolerance` 重新通过。

#### 2026-12-09 第六轮：xdg-toplevel-icon 解码、双缓冲与优先级闭合

- **方案：** `xdg_toplevel_icon` 的 `set_icon` 只标记待更新；等 toplevel
  `wl_surface.commit` 后从 `ToplevelIconCachedState::current()` 读取已提交状态。
  像素 buffer 按 `Argb8888/Xrgb8888/Abgr8888/Xbgr8888` 转成 RGBA，限制在
  `256×256` 内（与广告的 preferred size 上限一致），选择面积最大的 buffer，
  懒导入为窗口私有纹理；标题栏和切换器优先用这层覆盖。没有 buffer 时，
  icon name 由 loader 线程按 XDG 主题解析并缓存（负结果也缓存），最后才
  回退 desktop `Icon=`。
- **方案审查：** 不能在 `set_icon` 里直接应用 pending 状态，否则破坏协议的
  double-buffering；也不能把 smithay 给出的客户端内存直接做成 Rust slice
  （`with_buffer_contents` 明确说明 pool 可能被客户端并发修改）。清除
  `set_icon(NULL)` 时必须同时清像素和图标名，否则会回退到旧 desktop 图标。
  标题栏覆盖层还必须在纹理之后画，否则 18×18 图标会被不透明标题栏盖住。
- **实施：** `Handles` 增加 `window_icons` 和 `pending_window_icons`；协议 handler
  在 commit 后调用 `sync_toplevel_icon`，解码使用 `ptr::copy_nonoverlapping`
  先复制出客户端 pool，再做格式转换。`Shell::sync_window` 的 icon 参数改成
  patch 语义：`None` 保留、`Some(None)` 清除、`Some(Some(name))` 设置。
  标题栏图标覆盖顺序改为 title → icon，确保最终 front-to-back 里 icon 在顶层。
  测试客户端新增 `--icon-color/--icon-size`，通过真实
  `xdg_toplevel_icon_manager_v1` 提供 SHM buffer；新增 `--icon-name` 和
  loader `ResolveIconPath`，避免在渲染线程同步查图标主题。
- **验证：** `cargo test -p nekoland --lib` 52 passed（新增 RGBA 格式/短行拒绝
  和 icon-name 缓存测试）；`cargo test -p nekoland-shell --lib` 232 passed
  （新增 icon set/clear 测试）；`cargo test -p nekoland --test m3` 32 passed；
  新增
  `xdg_toplevel_icon_is_composited_into_the_title_bar` 从真实截图断言粉色
  xdg buffer 出现在标题栏图标槽；新增
  `xdg_toplevel_icon_name_resolves_through_the_icon_theme` 用临时
  `hicolor/64x64/apps/*.svg` 断言 name-only 路径。实际截图见
  `target/test-artifacts/xdg-toplevel-icon.png` 和
  `target/test-artifacts/xdg-toplevel-icon-name.png`。`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --check`
  全部通过。
- **合理性评估：** xdg 像素现在是窗口图标的首选来源；无像素时 icon name
  走完整 XDG 主题查找，最后才回退 desktop `Icon=`。文件系统查找和图片解码
  都在 loader 线程，渲染线程只读缓存。像素在协议层解码一次、GPU 纹理懒导入，
  标题栏和切换器复用同一份 `Handles::window_icons`。F-027 闭合。16/24/32 等
  尺寸仍由同一个最大 buffer 缩放到目标槽，后续若内存压力明显再按目标物理
  尺寸选择 buffer，不影响当前正确性。

#### 2026-12-09 第七轮：六条重点 finding 的最终复核

- **F-010 / F-033：** 维持闭合。Launchpad 拖动时 `Widget.rect` 仍指向提交页，
  只有 `icon_rect` 跟手；真实命中由 `committed_cell` 和 `SetLaunchpadPage`
  处理，dump 与覆盖层语义一致。
- **F-027b：** 44×40 不是新的魔数，而是 shell
  `title_bar_button_rects` 对“40 px 高标题栏里能容纳的 44 px 水平判定槽”的
  唯一实现；紧凑档为 32×32。UI 的标题文本区现在从
  `buttons.maximize_hit.x` 反推，不再固定减去 106 px，紧凑标题栏因此多出
  约 42 px 可用宽度。
- **F-031：** 弹层常驻控件继续用 `touch_target` 扩到
  `control_height`；顶栏状态项原先只命中内缩后的 30/38 px 高视觉矩形，
  现在命中整条顶栏高度（视觉仍内缩 3 px），这是 36/28 px 高表面能做到的
  最大垂直目标，不占用下方客户区。标题栏按钮仍走 shell 共享命中槽。
- **F-009 / F-037：** 面板总高、模块矩形、OSD 的 width/height/padding/
  icon/slider、通知卡片步进/日历保留区都由 shell metrics 给出；`OsdView`
  的 density 参与 Hash。本轮又收口了两处残留：Wi-Fi 菜单的 38 px 行高 /
  42 px 步进 / 密码起点改由 `MenuModel` 提供（紧凑档 6 行加密码框不再超出
  菜单表面）；通知日历按 6 周月份预留 206 px，并把星期/日行起点、步进和
  半径放进 `NotificationCenterMetrics`。UI 中剩余数字只影响字号、圆角、
  文字基线等纯视觉位置。F-037 继续作为 F-009 子项，不单独排期。
- **F-038（本轮新增）：** 复核真机截图时发现旋转输出截图被裁成 1200×1200。
  根因不在 `TextureRenderElement`，而是 capture 使用逻辑纹理却重复应用了
  扫描输出的 transform；已按本文件 F-038 修复并补底边像素断言。

> 注：§5 保留 2026-12-08 的初始审查结论；修复状态和验证证据以 §3.0 及逐项
> 记录为准。

### F-001：`UiRuntime::prune_surfaces` 在每个 `ensure_surface` 里做二次扫描，复杂度过高

- 位置：`crates/nekoland/src/ui_runtime.rs:234-243`、`:176-231`、`:291-325`。
- 现象：每次 `ensure_surface` 都先收集全部 `UiSurface` 实体到 `valid: Vec<Entity>`，随后三个 `retain` 闭包分别对每个 key 调 `valid.contains`。`Vec::contains` 是 O(S)，而 `ensure_surface` 在渲染路径里被每个界面块（顶栏、每个菜单、每个标题栏）各调用一次，单帧会出现 O(S²) 的清理成本，按所有界面块求和后最坏 O(S³)。
- 证据：`prune_surfaces` 的 `valid` + `retain` 三段；`build_title_bars` 逐窗口调用 `ensure_surface`；`build_*` 各自也调用。
- 影响：机制成立；但在仓库当前 dump 的 surface 数（1–5）下不可测，不能称为性能缺陷。应降级为低优先级清理，不要引用 R-LOOP（R-LOOP 管唤醒，不是每帧 CPU）。`title_bar_surfaces` 的每帧全表扫描比这里更值得关注。
- 建议：用 `HashSet<Entity>` 一次收集，或用 `Entity` 的存活检查 / 让 shell 维护 `UiSurface` 列表；至少避免每个 key 重新线性扫描。
- 核实：`CONFIRMED (mechanism) / overstated (magnitude)`（verify_f001_prune）。证据确认 `valid` + 三个 `retain` 是 O(S²)，且 `ensure_surface` 每帧调用 `11 + N_titlebars` 次；但实际 S≤5，帧时间 3–7 ms 下不可测。修复优先做“prune 提到每帧一次”，其次用 `HashSet`/`World::get`。

#### 2026-12-09 第五轮：prune 已提出 `ensure_surface`

- 实施：`ensure_surface` 不再调用 `prune_surfaces`；`build_ui_layers` 每帧在
  构建任何界面块前调用一次 `UiRuntime::prune`。收集集合改为
  `HashSet<Entity>`，三个主表都按 O(1) 查找清理。
- 验证：`cargo test -p nekoland --lib` 与现有界面块构建测试通过；没有新增
  可观测行为变化。
- 合理性评估：原 finding 的“每次 ensure_surface 全表扫描”已消失；标题栏
  surface 列表的每帧查询是另一个更小的常数级路径，不在本项范围内。

### F-002（机制成立，当前路径不可达）：`OutputUi::run_at` 的多 pass 闭包把 `widgets`/`clicked` 累积副作用带出，可能重复登记或重复动作

- 位置：`crates/nekoland/src/ui_output.rs:144-218`。
- 现象：`run_ui` 的闭包可能因 `request_discard` 跑多次；`widgets`、`clicked` 在 `run_at` 外只创建一次，每次 pass 向同一个 Vec 追加。`events` 在每 pass 前 `std::mem::take`，第二次 pass 看不到输入，但 `paint_*` 仍可能把同一控件再次 push 到 `widgets`，点击动作也可能再次 push。
- 证据：同文件 `widgets`/`clicked` 的创建和 `ctx.run_ui(raw, |ui| ...)`；egui 0.37 `run_dyn` 会在 `request_discard` 时重复调用 pass。
- 影响：机制成立：egui 0.37 的 `run_dyn` 在 `request_discard` 时重跑闭包，`widgets` 确定会多一份；`response.dragged()` 在多 pass 下也会重复触发 `SetVolume`/`SetBrightness`。但当前仓库没有任何 `request_discard` 路径（无 `Grid`/`Resize`/`Aligned`/`ScrollArea`），属于 latent 防御性问题，不是当前 bug。
- 建议：在闭包第一行 `widgets.clear()` / `clicked.clear()`，按 egui 自己的“只保留最后一个 pass”语义处理；再加一个故意 `request_discard` 的回归测试。
- 核实：`CONFIRMED (mechanism) / REJECTED (current impact; latent)`（verify_f002_multipass）。实测 `widgets` 重复、拖动动作重复；当前代码路径不可达。

### F-003（症状成立，根因归入 F-014）：2000×1200@1.5 截图上顶栏右侧状态项缺失，但同一逻辑布局在 640×480 截图里正常

- 位置：`crates/nekoland/src/bridge/top_bar.rs:302-380`、`:382-425`，`crates/nekoland-ui/src/lib.rs:249-435`。
- 现象：`target/ui-review/current/02-canvas.png`、`03-control-center.png`、`06-launchpad.png` 等 2000×1200 截图里顶栏只剩左侧 logo；`dump` 仍有 Wi-Fi/电量/CC/时钟控件矩形，`fonts_loaded=true`。仓库已有的 `target/test-artifacts/shared-painter-top-bar.png`（640×480）显示右侧状态项完整。
- 证据：同一 `dump` 的 `ui` 包含 `wifi`、`battery`、`control-center`、`clock` 控件；截图只有 logo；640×480 对照图有右侧项。
- 影响：控制中心、通知中心、Wi-Fi/电量菜单均无法从顶栏操作，属于用户可见的阻断性缺陷；同一根因还影响其他 1.5x 界面块（已拆为 F-014）。
- 建议：修 F-014 的 `scale` 传递，不要改布局或字体；`top_bar_elements` 只是症状最明显的位置。
- 核实：`CONFIRMED (symptom) / root cause REJECTED-as-framed`（verify_f003_topbar）。根因是 `top_bar_elements` 把 `scale` 写成 1：纹理 2000×54，却按 logical 1333×36、buffer 1333×36 采样，只覆盖左侧 1333 texel；状态项从 logical x≈888 起被裁掉，同时产生 1.5×1.5 放大。640×480 恰好 `texture==logical`，所以无裁切。

### F-014：所有 egui 纹理合成元素都硬编码 `scale = 1`，非 1.0 输出缩放时只采样纹理左上角并放大

- 位置：`crates/nekoland/src/bridge/top_bar.rs:410-421`、`crates/nekoland/src/bridge/notification_center.rs:279-290`、`crates/nekoland/src/bridge/window_list.rs:360-373`、`crates/nekoland/src/bridge/launchpad.rs:214-227`、`crates/nekoland/src/bridge/osk.rs:221-235`、`crates/nekoland/src/bridge/menu.rs:382-394`、`crates/nekoland/src/bridge/osd.rs:225-237`、`crates/nekoland/src/bridge/banner.rs:210-222`、`crates/nekoland/src/bridge/control_center.rs:355-367`、`crates/nekoland/src/bridge/power_dialog.rs:187-199`、`crates/nekoland/src/bridge/switcher.rs:193-206`、`crates/nekoland/src/bridge/title_bar.rs:263-275`；同一模式还在 `crates/nekoland/src/bridge/render.rs:188-199`（壁纸）、`:235-246`（模糊壁纸）、`:317-329`（抓手）、`:761-772`（旋转快照）、`crates/nekoland/src/bridge/launchpad.rs:352-364`（应用图标）。
- 现象：这些 `TextureRenderElement::from_static_texture` 调用的第 4 个参数（`scale`）都是 `1`，而 `UiPainter` 已按输出 scale（例 1.5）把 egui 画成 2000×54 纹理。smithay 的 `logical_size`/`src` 处理会把源矩形限制在 logical 大小（1333×36）并换算成 buffer 1333×36，于是只采样纹理左上 1333×36 texel，右侧内容被裁剪，并被再次放大到 2000×54 物理像素。
- 证据：1.5x 顶栏 2000×1200 截图只剩 logo；640×480（scale=1）正常。通知中心/窗口列表/Launchpad/OSK/菜单的 `scale=1` 同型代码全部命中；控制中心在 1.5x 下也只露出 71px 片段。
- 影响：所有内置 UI 在平板 1.5x/2x 缩放下的右侧/下侧被裁切并整体放大；这是当前 UI 大面积视觉错误的根因，优先级高于任何样式差异。
- 建议（修正）：不能简单把 `scale` 改为 `scale.round()`，也不能仅显式传完整 logical `src`。smithay 的 `scale: i32` 表示逻辑到 buffer 的倍率；无论 `src` 是 1333×36 还是 2000×54，`to_buffer(1.0, Flipped180, logical_size=1333×36)` 都会得到错误源矩形（后者还会因 Flipped180 产生 y=-18）。正确做法是新增一个专用 render element（如 `UiTextureElement`），直接报告完整物理 `texture_size` 作为 `src`，并自行按输出 `scale` 计算 `geometry`；标题栏再外套 `RescaleRenderElement` 处理 `Visual.scale`。该抽象可统一修复 egui 表面、图标、壁纸、抓手和旋转快照。必须加 1.0/1.5/2.0 单元测试和 1.5x 顶栏右侧像素断言。
- 核实：`CONFIRMED defect / PARTIALLY-INCORRECT proposed fix`（verify_f014_texture_scale）。逐一确认 17 个调用点全部只在输出 scale=1.0 时正确；包括壁纸在内也没有例外：壁纸纹理是物理 2000×1200，logical 1333×800 + scale=1，因此 1.5x 只采样左上 1333×800 后拉伸。顶部状态项从逻辑 x≈953 起，对应物理 x≈1430，超出采样区，故缺失。Launchpad 图标同时叠加 F-004。原“显式 full logical src”修复无效，因 `src` 仍会经 `scale=1` 转 buffer；`scale.round()` 在 1.5x 下会要 2666×72，超过纹理。需要自定义 element，SVG/纹理合成层统一改。
- 修复（2026-12-08）：结论修正为 `TextureRenderElement` 本身没写错，是参数组合用错。修法保留标准 element：inner 把**物理纹理尺寸**作为 logical `size`（`scale=1`），这样 `src` 覆盖整张纹理；外层 `RescaleRenderElement` 用输出目标物理尺寸 / 纹理物理尺寸 / 输出 scale 的倍率，把 geometry 落到目标物理矩形。集中在 `bridge/ui_texture.rs`：`ui_surface_element` 处理 UI surface/壁纸/抓手/旋转快照，`ui_texture_inner` 供标题栏外套 `Title`。17 处调用全部改走这两个 helper，不再有 `NekoElement::Texture` 或独立的 `from_static_texture` 调用点。
- 验证（2026-12-08）：`bridge/ui_texture.rs` 两个单测分别断言（a）1.0/1.5/2.0 下整张 2000×54 纹理的 `src` 与 `geometry` 都完整；（b）旧的 `scale=1` + logical 1333×36 确实只采样左上角。`m5::top_bar_rasterizes_at_output_scale` 增加 1.5x 时钟像素断言并通过；实际截图 `target/test-artifacts/top-bar-scale.png` 显示右侧时钟完整。`m3::title_bar_and_content_have_no_seam_at_fractional_scale` 通过；标题栏外层倍率修正为 `visual.scale / output_scale`。

### F-015：触控板两指点按没有生成右键（spec 缺口；原“0x110 写死”判断不成立）

- 位置：`crates/nekoland/src/bridge/gesture.rs:44`、`crates/nekoland-shell/src/policy/input.rs:1054-1062`、`crates/nekoland/src/bridge/ops.rs:193-195`。
- 现象：`pointer_click_from_touchpad` 固定发送 `button: 0x110`（`BTN_LEFT`），但该函数实际服务的是触摸屏单指在画布/舞台上的合成左键点击，`TouchpadState` 也由触摸屏 `OwnedTouch` 驱入，不是 libinput 触控板双指 tap。真实触控板双指点按没有独立实现，因此 spec 07 §13 / 05 §4.6 的“两指点按 = 右键”在当前版本缺失。
- 影响：触控板用户无法用双指点按打开右键菜单；但这是缺失功能，不是把左键误写成右键的代码 bug。
- 建议：为 touchpad tap 单独识别并发送 secondary；不要改动触摸屏单指左键路径的 `0x110`。另可重命名 `TouchpadState`/`TouchpadTap`（`recognizer.rs:12-15`）以反映其触摸屏来源。
- 核实：`REJECTED`（as originally framed，verify_f015_touchpad_rightclick）。0x110 在触摸屏单指画布点击路径中是正确值；没有任何其他 libinput 双指 tap -> secondary 的实现，spec 需求整体未实现。应作为“缺失 feature/spec gap”跟踪，不计入按钮映射 bug。

### F-016：触摸屏画布单指点击的合成指针使用上一次鼠标位置，而不是触点位置

- 位置：`crates/nekoland/src/bridge/gesture.rs:43-47`、`:57-83`、`crates/nekoland-shell/src/ops.rs:163-165`、`crates/nekoland-shell/src/policy/input.rs:1054-1062`、`crates/nekoland/src/bridge/input.rs:547-555`。
- 现象：`pointer_click_from_touchpad` 用 `state.pointer_location` 计算 `focus_under` 并生成 motion/button 坐标；触摸屏输入只更新触点状态，不更新 `pointer_location`。`Op::PointerClick` 只携带 `output`，触点的 `Point` 在 shell 中被丢弃。
- 影响（修正后）：不属于 egui 表面路径；内置 UI 触摸走 `TouchOwner::Ui`，窗口正文走 `Client`，均不经过此处。真实影响仅限 `TouchOwner::Stage` 的画布背景/Overview/分隔条：多输出时用上一次指针所在输出的坐标在触摸输出上命中，可能点错窗口或无动作；单输出时“画布即触控板”语义未在 spec 中定义。
- 建议：让 `Op::PointerClick` 携带触点坐标，合成事件和 `focus_under` 都用该坐标；如需移动合成指针，同时更新 `pointer_location`/`pointer_output`。加“先把鼠标移到 A，再触摸 B，点击必须落在 B”的回归测试。
- 核实：`PARTIALLY-CONFIRMED`（verify_f016_touch_click_coords）。坐标取自 `pointer_location`、`Op::PointerClick` 丢弃 `touch.pos`、单指按下不更新指针位置，这三条机制均确认（`gesture.rs:42-84`、`policy/input.rs:1054-1061`、`ops.rs:163-165`、`input.rs:554-555`）。但“窗口内容/UI 误点击”被推翻：窗口正文是 `TouchOwner::Client`，UI 是 `TouchOwner::Ui`，只有 `TouchOwner::Stage` 进入合成点击。真实缺陷是多输出时 `output` 来自触摸而坐标来自另一输出（`pointer_output` 被忽略，`input_state.rs:14`），以及单输出画布轻点语义未定义。严重度中；建议先定语义：若保留虚拟触控板则 guard `pointer_output == touch output`，否则让 op 携带触点坐标。此项非 egui 范围。

### F-004：Launchpad 的应用图标覆盖层使用整格矩形，而不是 80px 图标矩形

- 位置：`crates/nekoland/src/bridge/launchpad.rs:232-330`，`crates/nekoland-ui/src/launchpad.rs:167-243`。
- 现象：`launchpad_icons` 从 `surface.rendered.widgets` 里取 `widget.rect`；这个 rect 是 app 单元格（当前 181×132），不是 UI 里实际绘制的 icon rect（约 `cell` 中心、`0.42` 高度处的 80×80 区域）。因此应用图标纹理被放大到整格，截图里表现为大块色块/错误尺寸，且真实图标与首字母底色叠加。
- 证据：`Widget { rect: cell }` 在 `launchpad.rs:239-244`；`launchpad_icon_element(... rect, ...)` 直接用 `rect.width/height` 请求纹理；截图中图标块尺寸明显大于设计稿 80×80。
- 影响：Launchpad 视觉错误，图标纹理请求尺寸偏大，浪费纹理内存和上传带宽。
- 建议：让 `Widget` 带一个可命名的命中/绘制子矩形，或在 bridge 按同样规则重新计算 icon rect；命中仍用 cell，图标纹理用 icon rect。
- 核实：`CONFIRMED`（verify_f004_launchpad_icons，代码 + 像素双重证据）。`launchpad.view` 的 18 个 widget rect 均为 181×132 cell；`launchpad_icons` 用同一 rect 做纹理请求、定位和绘制（`bridge/launchpad.rs:258/272/278/312/341`）。UI 实际 icon 是 `80×80`，中心在 `cell.top()+cell.height()*0.42`（`nekoland-ui/src/launchpad.rs:159/178`）。2000×1200@1.5 截图中实测 tile 为约 120×119 逻辑尺寸，比设计 80×80 大 2.7 倍面积，列距 272 逻辑 > cell 宽 181，横向溢出并叠在相邻 cell；1x 截图同样错位。纹理请求 272×198，方形源 contain 后解码 198×198（39,204 px），按 icon rect 应为 120×120（14,400 px），单图标 RGBA 节省 63%；`UiRenderCache` 无淘汰，放大纹理长期驻留。
- 修复补充：`Widget` 增加 `icon: Option<Rect>`（其余构造默认 `None`），`launchpad_icons` 取 `widget.icon.unwrap_or(widget.rect)`；命中与 IPC dump 继续用 cell。改后需删除 `:341` 的 `* 0.42`（icon rect 后应直接用中心）。

### F-008：滚轮事件固定 `MouseWheelUnit::Point` / `Source::Unknown`，没有区分滚轮与触控板

- 位置：`crates/nekoland/src/bridge/ui_surface.rs:55-73`。
- 现象：`pointer_axis` 固定把 smithay delta 当 `Point` 单位，`source: Unknown`；egui 0.37 的滚轮处理按单位区分 Point/Line/Page，Unknown 来源还会影响滚动/缩放判定。上层输入源没有保留“鼠标滚轮 vs 触控板”或 libinput axis 类型。
- 影响：当前只有 Launchpad 真正消费滚轮（`launchpad.rs:282-289` 读 `smooth_scroll_delta`），控制中心/菜单没有滚动处理，因此“控制中心翻页不准”不成立。生产 libinput 滚轮路径约快 7%；line-delta 后端（X11/winit）会慢约 15 倍。`Source::Unknown` 和固定 `Move` 相位在引入 `ScrollArea` 前基本潜伏，引入后会失去触控板橡皮筋滚动和 1 s 停指超时。
- 建议：先修数值换算（`amount().or_else(|| amount_v120()*15/120)`，不要相加），再把 source/phase 端到端传下来；两者分开提交。
- 核实：`PARTIALLY-CONFIRMED`（verify_f008_mousewheel）。确认 `ui_surface.rs:55-73` 硬编码 `Point/Unknown/Move`，上层 `input_device.rs:299-303` 只保留 `(dx,dy)`，且把 `amount()` 与 `amount_v120()/120` 相加（smithay 明确两者是备选表示，anvil/smallvil 用 fallback）。egui 0.37 中 `Trackpad` 才启用橡皮筋 overscroll（`scroll_physics.rs:199-214`），`Unknown` 用 150 ms 而非 1 s 超时（`wheel_state.rs:217-221`）。严重度当前低、潜伏中。附带：Launchpad 把逐帧平滑后的 delta 与 `>24.0` 比较，单档约 16 永不触发，多档可能被拆帧，翻页本身不稳定，应另立 finding。

### F-005：长按事件硬编码发送到顶栏 surface，其他界面块上的长按不会到达 egui

- 位置：`crates/nekoland/src/bridge/ui_input.rs:3-38`。
- 现象：`touch_long_press` 通过 `state.ui.top_bar(output)` 取 surface，然后向该实体发送 Secondary 按下/抬起和 Touch Cancel。控制中心、通知中心、Launchpad、窗口列表等上的长按，即使 shell 将其识别为内部焦点，也不会送到实际被按下的 surface。
- 证据：函数只查 `top_bar`；`queue_events` 的实体是 top bar entity，不是 `surface_at` 或长按起点所属实体。
- 影响：长按/右键等价规则在非顶栏界面块失效；用户长按通知、Launchpad 应用、窗口列表卡片时没有预期菜单。
- 建议：长按调用点带上命中 surface 或改用 `surface_at`；把 long-press 事件发送到实际 surface，并保持 top bar 的原有行为。
- 核实：`CONFIRMED`（verify_f005_longpress）。两处独立硬编码：`osk_bridge.rs:14` 对 `surface.key.kind != TopBar` 直接返回，`ui_input.rs:4` 又固定取 `state.ui.top_bar(output)`。`ui_touch_down` 对任意 `TouchOwner::Ui(entity)` 都启动 450 ms timer，`Op::LongPress` 也确实到达 `osk_long_press`，只是在上述两处被丢弃。真实鼠标右键走 `ui_pointer_button`，能正确到达所有 surface，所以缺陷是触摸长按专属。具体违反 spec 07:466（Launchpad 长按菜单）、07:99/05:128（长按等于右键）、07:538（长按打开右键/窗口菜单）。
- 附带发现：触控板两指点按在 `gesture.rs:44` 固定发送 `0x110`（左键），spec 07:538 的“两指点按 = 右键”也未实现；应另立 finding（见 F-015）。

### F-006：`last_input` 按输出只记录顶栏的输入方式，非顶栏打开路径可能把 `opened_by` 记错

- 位置：`crates/nekoland/src/ui_runtime.rs:378-381`、`crates/nekoland/src/bridge/ui_actions.rs:4-12`、`crates/nekoland/src/bridge/touch.rs:289-293`、`crates/nekoland/src/bridge/input.rs:690-695`。
- 现象：`last_input(output)` 固定读 `SurfaceKind::TopBar` 的 `last_input`，但每个 surface 自己都有 `last_input`。顶栏点击打开控制中心/通知中心时通常恰好正确；但标题栏长按/右键打开窗口菜单、从其他界面块内部触发“打开 Launchpad”等路径，`opened_by` 会继承顶栏最后一次输入，可能把触摸打开的弹出层记成 Pointer/Keyboard。
- 证据：`SurfaceRuntime::last_input` 已按 surface 保存；调用方却用 output 级 `last_input`；`UiActionMsg.surface` 在 bin 侧始终是 `None`（`crates/nekoland/src/bridge/ui_actions.rs:10-12`），shell 无法按实际 surface 纠正。
- 影响：`Density::resolve_popup` 选错尺寸，触摸目标可能小于 44 px；打开后的尺寸规则与 spec §2.4 不一致。不是“所有弹出层”都错，只限非顶栏打开路径。
- 建议：动作携带实际 surface 或实际 `InputKind`；如果 `UiActionMsg` 暂不能改，至少从 `surface_at` 的命中块读取 `last_input`，不要固定顶栏。
- 核实：`CONFIRMED`（verify_f006_last_input），但范围和描述需收窄。`last_input(output)` 确实固定读 TopBar（`ui_runtime.rs:378-381`），`pending_actions` 只存 `(output, action)`，surface 在 `perform_ui_action` 前丢失，`UiActionMsg.surface` 恒为 `None`。全仓库只有两个 surface 产出打开弹出层的动作：TopBar（碰巧正确）和 `window_list.rs:89` 空态的 `OpenLaunchpad`（真实可达错误路径：指针在顶栏留下 Pointer，随后触摸点击窗口列表按钮，Launchpad 会按 Pointer 选 Compact）。标题栏不会打开窗口菜单；两个 `Dismiss` 调用点的 `opened_by` 目前被所有 `Close*` 处理器忽略，故无当前影响但属潜在错误。键盘路径目前没有非顶栏 opener。“触摸密码/搜索输入”之类推论不成立。
- 建议补充：`push_action` / `take_actions` 改为携带 surface entity，`perform_ui_action` 用 `state.ui.surface(entity).last_input()`；`set_last_input` 当前零调用，属死代码。

### F-007（部分表述被推翻，核心缺陷成立）：键盘文本事件在内部文本框和 egui `TextEdit` 之间有二选一路径，且内部字段会吞掉控制中心密码框的输入

- 位置：`crates/nekoland/src/bridge/ui_input.rs:61-76`、`crates/nekoland/src/bridge/input.rs:311-377`、`crates/nekoland/src/bridge/control_center.rs:149-172`、`crates/nekoland-ui/src/wifi_password.rs:22-40`。
- 现象：Wi-Fi 密码和 Launchpad 搜索是 egui `TextEdit`，但 shell 还有 `InternalFocus`/`UiTextField` 的内部文本框。`text_event_to` 只要 `InternalFocus` 有值就走 `edit_internal_field`，完全忽略目标 egui surface；`handle_internal_key` 也在 `field_focused` 时先处理 Backspace/字符。两个文本框来源可能同时存在（控制中心密码框 open 时，`UiPasswordDraft` 和 `InternalFocus`），造成输入落到错误字段或被吞。
- 证据：`ControlCenterState.password` 从 `UiPasswordDraft` 读取；`text_event_to` 优先内部字段；`paint_wifi_password` 用 egui `TextEdit`。
- 影响：至少两个当前可达的正确性问题：(a) 遗留 `InternalFocus` 会跨界面吞掉 Launchpad 搜索或其他 egui 文本；(b) 第二次连接同一 Wi-Fi 时 egui 编辑值与 shell `UiTextField` 提交源不一致，可能静默提交旧/空密码且 OSK 不出现。应拆分为 F-007a/F-007b 记录。
- 建议：统一到一条文本真源；每次密码框重新可见时重设内部焦点并激活 OSK；离开控制中心/返回网络列表/打开其他界面块时清空 `InternalFocus`；文本事件必须校验目标 surface；流程结束销毁或失效 `UiTextField`。
- 核实：`CONFIRMED`（verify_f007_textinput），原表述“密码框完全收不到输入”判为 `REJECTED`：首次新字段路径由 shell 接管，`tests/m5.rs:1181` 与 `:1288` 证明 OSK/物理键盘密码均可达 NetworkManager。真实问题为：(a) `text_event_to` 仅凭 `InternalFocus.is_some()` 就写内部字段（`ui_input.rs:61-75`），`input.rs:340-376` 与 `osk_bridge.rs:48-67` 同样优先内部字段，而关闭控制中心/`NetworkBack`/Launchpad 均不清除内部焦点（`policy/ui_input.rs:427-435`、`:711-716`、`:1050-1077`）；(b) `connect_network` 仅在首次 spawn 时设焦（`:785-799`），提交清 `InternalFocus` 但不销毁字段（`:725-742`），egui 修改仅写 `UiPasswordDraft`（`wifi_password.rs:24-34`），提交却读 `UiTextField.value`。严重度：高。现有测试只覆盖首次密码字段，未覆盖关闭后重开、Launchpad 搜索和跨 surface 输入。

### F-009：控制中心/通知中心/顶栏高度在 UI 里又写了一份硬编码尺寸

#### 2026-12-09 复审：把“视觉常量”和“布局尺寸”分开

- 重新定性：原 finding 的“UI 里所有尺寸都该搬去 shell”过宽。spec 07 §2.9
  明确：影响布局/命中的尺寸放 shell，纯视觉尺寸（颜色、字号、内边距、圆角、
  阴影）放 UI。当前控制中心的 190/112/54/50/64、通知卡的 88/80、日历 176 里，
  既包含布局尺寸，也包含纯视觉间距；不能一刀切。
- 确认的布局双份来源：
  - `control_center_height` 在 shell 计算总高，UI `paint_main` 又写一套
    112/54/50/64；Network 页密码控件实际高度与 shell 预留不一致。
  - OSD 高度由 shell/bridge 的 78/52 和 UI 的 14/28/48/22 各写一份；Compact
    OSD 仍取 Comfortable metrics。
  - banner 高度由 shell 计算 44 行区，UI 用 Comfortable metrics 画；density
    两条解析路径不一致，靠固定高度掩盖。
- 方案：新增 shell 侧 `PanelMetrics`/`OsdMetrics` 纯函数，输出“总高、卡片行高、
  日历保留区、OSD 图标/滑块/边距”这些影响布局的数值；UI 只读这些值，视觉间距
  仍可留在 UI。通知中心高度不再由 bridge 的 `display_height - bar - 16` 和
  UI 的固定 176 各写一份，而是用同一个 `notification_center_metrics`。
- 方案审查：不能把所有内边距搬进 shell，否则 UI 失去视觉调整能力；也不能只
  删除 `notification_center_height`，它本身不是问题，问题是它与实际布局没有
  联动。必须让 shell 的 metrics 和 UI 的绘制函数共享同一个结构，测试断言
  “UI 实际占用的高度 == shell 预留高度”。
- 当前处置：保留 `OsdView.density` 和 `osd_height` 的方向，但把 `osd_height`
  的固定 Comfortable 改为按传入 density；先把控制中心/通知中心的高度与 UI
  布局对齐，再谈搬全部常量。
- 合理性评估：这能消除真正的“高度漂移”，又不会把纯视觉数值无意义地集中到
  shell。F-009 应从“所有尺寸搬家”降级为“布局高度单一来源”。

#### 2026-12-09 第二轮：三页布局与 OSD/banner 高度落地

> 本节是 F-009 的计划与验证记录，实际代码状态以本节“实施/验证”为准；
> 未列出的通知中心自适应高度仍按 spec 07 §7.2 的滚动视口处理。

- 方案：在 shell 的 `ControlCenterMetrics` 里保存 Main/Network/Bluetooth 三页共用的
  `width/padding/gap/row_height/back/toggle/network_module/password` 矩形，UI 通过
  `main_rects()`、`network_module_row_rect()`、`network_row_rect()`、
  `network_password_rect()` 取几何；OSD 新增 `OsdMetrics`，由 shell 的
  `osd_height` 和 bridge 的 surface 宽度共用；banner 继续使用 shell 的
  `BannerMetrics`；通知中心新增 `notification_center_surface_height`，去掉
  bridge 里的固定 `-16` 与 UI 的重复计算。
- 方案审查：Network 页的密码控件实际高度是 80（36 输入 + 10 间距 + 34 按钮），
  shell 原先按 96 预留，会导致底部空隙；Main 页的 Wi-Fi/蓝牙两行在 190 宽模块里
  必须使用 8 的内缩，不能复用详情页 12 的左右内缩。两处都改为共享矩形，避免
  UI 自己再算一遍。
- 实施：`crates/nekoland-shell/src/ui.rs` 增加三页 metrics 与
  `OsdMetrics`；`nekoland-ui/src/control_center.rs`、`osd.rs`、`notification_center.rs`
  读取共享值；`bridge/osd.rs` 的 280/288 改为 metrics 派生。
- 验证：新增 `every_page_fits_the_shell_reserved_height`（Main/Network/Bluetooth，
  Compact/Comfortable，含密码字段）断言控件底边不超过 shell 高度；OSD 新增
  Compact/Comfortable 的 `compact_osd_uses_its_own_geometry`；shell 新增
  `osd_geometry_changes_with_density_and_contains_its_controls`。实跑
  `cargo test -p nekoland-ui --lib`（37 项）与
  `cargo test -p nekoland-shell --lib metrics_tests`，均通过。
- 合理性评估：真正影响面板边界和命中的矩形只剩 shell 一份，UI 只保留颜色、
  圆角、字号等视觉值。Main 页按 spec 的 44 行高计算约 358，不采用设计稿
  `CC.dc.html` 的 52 行高 372；设计稿是视觉参考，spec 07 §2.4 的实现依据优先。
- 残余：通知中心的高度仍由输出高度驱动，没有改成“按条目数自适应”，因为
  spec 07 §7.2 要求底边留 8、卡片区滚动，现有 `cards_viewport` 已按日历保留区
  截断；这一项不再重复引入第二套总高来源。

- 位置：`crates/nekoland-ui/src/control_center.rs:134-157`（padding 12、gap 8、left_width 190、高度 112/54/50/64）、`crates/nekoland-ui/src/osd.rs:40-51`（固定 Comfortable metrics、28/14 固定值）、`crates/nekoland/src/bridge/osd.rs:61`（78/52 固定高度）。
- 现象：spec §2.9 要求“影响布局和命中判断的尺寸只放在 shell”，ui 只放视觉尺寸；控制中心的高度由 shell 的 `control_center_height` 计算，但内部模块尺寸在 ui 又手写一份，OSD 的高度在 bridge 写死 78/52，UI 内部用固定 14/28/22/padding。修改任何一处都不会联动，已经出现控制中心实际布局和高度/面板越界不一致的迹象。
- 证据：`control_center_height` 只算总高；`paint_main` 仍用固定 112/54/50/64；`OsdView.height` 由 bridge 写死，`paint_osd` 用固定 28px icon。
- 影响：尺寸规则漂移；已确认通知中心多卡片可与日历重叠，以及 banner density 两条解析路径；控制中心多数是过度分配而非当前裁切。纯视觉内边距/字号可留在 UI，影响面板边界/命中/滚动区的尺寸必须收敛到 shell。
- 建议：由 shell 返回实际内容矩形/总高，UI 只读取；通知中心把日历保留区纳入卡片可用高度（超出部分滚动或截断）；banner/OSD 统一使用 `UiSurface.density`；删除未使用的 `notification_center_height` 或让它成为唯一来源。
- 核实：`PARTIALLY-CONFIRMED`（verify_f009_layout_constants，严重度中）。确认：(a) 通知中心实际高度由 bridge `display_height - bar_height - 16` 决定，`notification_center_height` 零调用；卡片从 y=96、步进 88，但停止条件未扣除日历区（日历顶部 `H-176`），640×480 下第 3 张卡片完整落入日历区，2000×1200 下第 6 张重叠 44 px，且无滚动；(b) control center Main 页 280 高自洽，Network 页 shell 多分配 42–66 px（UI 密码控件实际高 80，不是 96），非裁切；(c) OSD 78/52 与 UI 14/28/48/22 自洽，但 UI 强制 Comfortable、忽略 density；(d) banner shell 用 `Density::resolve`（第三参数被忽略）而非触摸输出得 Compact，bridge 固定 `resolve(..., true, true)` 得 Comfortable，靠 shell 固定 44 行动区高度掩盖差异；(e) Main 页无旋转/OSK 小方块时勿扰仍仅 54 高，未按 spec 07:403 占满右边，属相邻布局缺陷。1.5x 截图异常由 F-014 引起，不能归因本项。
- 补充核实：`F-037 / PARTIALLY-CONFIRMED（verify_f037_osd_density，严重度低，latent）`。`paint_osd` 固定 `Density::Comfortable`（`nekoland-ui/src/osd.rs:40`），但 bridge 按输出解析 OSD density（`bridge/osd.rs:50-60`、`shell/src/ui.rs:1189`），`OsdView`/Hash 不含 density（`osd.rs:8-30`）。当前没有可见裁切：OSD 高度固定 78/52，density 不参与高度计算，Compact 输出只是沿用 Comfortable 字号/固定内边距；`osd_hash` 含 `config.ui.size`，显式切档会重画。风险只在未来让 OSD 高度/控件随 density 联动时出现，且没有 Compact OSD 的 `run_ui`/截图测试。最小修复：把 OSD 内容几何收进 shell `OsdMetrics`，`OsdView` 带 density 并参与 Hash，`paint_osd` 从同一份 metrics 取 14/28/48/22；不要把它当成 F-009 之外的独立用户可见 bug。

#### 2026-12-09 复审：F-037 是 F-009 的子症状，不是独立设计项

- 重新定性：F-037 的现象成立（`paint_osd` 固定 Comfortable、`OsdView` 的 Hash
  不含 density），但当前没有用户可见裁切，严重度低。它和 F-009 的根因相同：
  “影响布局的尺寸没有单一来源”。不应单列一套 OsdMetrics 再复制 14/28/48/22。
- 方案：把它并入 F-009 的 `PanelMetrics`，OSD 只保留视觉字号/图标尺寸；高度由
  shell 的同一份 metrics 给出，`OsdView.density` 只作为 Hash 和字号输入。
- 方案审查：如果单独引入 `OsdMetrics`，会重复 `UiMetrics` 的控制高度又加一套
  尺寸表，正是 F-009 要消除的“多份来源”。必须复用同一个 metrics。
- 当前处置：保留 `OsdView.density` 和 Hash 修复；把 `osd_height` 改成接收
  density，并在 F-009 的统一 metrics 落地前不把 14/28/48/22 当成定稿。
- 合理性评估：F-037 不应在 §3.0 独立排期；标为 F-009 子项并随 F-009 验证。

#### 2026-12-09 第二轮：F-037 随 `OsdMetrics` 收口

- 方案：OSD 的 `width/height/padding/icon/文字/滑块` 全部由 shell 的
  `OsdMetrics::of(has_value, density)` 给出；`OsdView` 继续带 density 并参与
  Hash。UI 只负责字号、圆角和颜色。
- 方案审查：没有为 OSD 单列另一套 `UiMetrics`；`OsdMetrics` 内部复用
  `UiMetrics::of(density)` 的 `control_height/bar_font/popup_padding`，避免又写
  28/22/78/52 这类数字。
- 实施：`bridge/osd.rs` 用 `OsdMetrics::width` 定位；UI 的图标、文字基线、滑块
  交互区都从同一 `OsdMetrics` 读取。
- 验证：Compact 与 Comfortable 的高度不同，且两种 density 下滑块都在面板内；
  `volume_osd_registers_a_slider_inside_the_panel` 与
  `compact_osd_uses_its_own_geometry` 通过。
- 合理性评估：F-037 的风险点（density 不参与几何、Hash 缺 density）都已消失；
  它不再需要单独设计项，记录为 F-009 的子项已闭合。

#### 2026-12-09 第四轮：随 F-009 一并确认闭合

- 复核：`OsdView` 的 `density` 已在 Hash 中，`paint_osd` 的
  `width/height/padding/icon/slider` 都来自 `OsdMetrics::of(..., view.density)`；
  `bridge/osd.rs` 不再单独写 78/52 高度。Compact 与 Comfortable 的几何不同，
  且两者的滑块都落在面板内。
- 合理性评估：F-037 不是独立 finding，随 F-009 的 `OsdMetrics` 收口闭合；
  保留“F-009 子项”标记，不再在 §3.0 单独排期。

### F-017：`ui_output.set_fonts` 在空 `FontSet` 时仍让 `fonts_loaded` 为真，可能用空字体表画字

- 位置：`crates/nekoland/src/ui_runtime.rs:689-696`、`crates/nekoland/src/ui_output.rs:74-82`、`crates/nekoland/src/loader.rs:331-337`。
- 现象：`UiRuntime::set_fonts` 无条件 `fonts_loaded = true`，只把非空字体集交给各 `OutputUi`；`OutputUi::set_fonts` 又在 `!fonts.any()` 时跳过 `ctx.set_fonts`。若字体发现失败返回空集，所有 bridge 的字体门禁都会放行，但 egui 没有字体定义。
- 影响（修正后）：缺少指定字体的设备上，egui 会用空字体链绘制 synthetic tofu 方块，文字不可读但不会崩溃；`fonts_loaded=true` 与 `dump` 都会掩盖问题。重载为空时，已有输出继续用旧字体，新输出用空字体，状态与字体表不一致。
- 建议：在 loader 实现 spec 07 §2.6 的回退链（`ui.font → ui.font_cjk → DejaVu Sans`）；`fonts_loaded = fonts.any()`；`OutputUi::set_fonts` 对空集不更新内部状态；加“非空 fontdb 但缺少请求字体”的测试和 `UiRuntime::set_fonts(FontSet::default())` 单测。
- 核实：`CONFIRMED`（verify_f017_fonts_empty），严重度中至高。机制确认（`ui_runtime.rs:689-691`、`ui_output.rs:74-82`、`theme.rs:233-238`）；空集可达：`fontdb` 非空但缺少配置字体时不会加载内置 `TEST_FONT`，`Family::Name(font)` 与 `Family::SansSerif` 都找不到即返回 None（`loader.rs:229-267`）。egui/epaint 默认空字体表不会 panic，而是画 synthetic tofu（`epaint-0.37.0/src/text/fonts.rs:816-833`、`context.rs:5167` 等）。现有测试设置 `NEKOLAND_TEST_FONT=1`，永远构造不到空集，启动逻辑只等 `fonts_loaded`，因此无法捕获。

### F-022：CJK 字体缺失时 `cjk_regular` 回退到 Latin 字体，`FontSet` 非空但中文仍显示 tofu

- 位置：`crates/nekoland/src/loader.rs:242-247`、`crates/nekoland-ui/src/theme.rs:187-229`。
- 现象：`cjk_regular = bytes_for(font_cjk).or_else(|| regular.clone())`，`cjk_bold` 同样回退到 Latin。若系统有 Inter 但没有配置的 CJK 字体，`FontSet::any()` 为真、`fonts_loaded=true`，但所谓 CJK 字体实际是 Latin。
- 影响：中文界面文字无字形，显示 tofu；比 F-017 更隐蔽，因为字体集非空、状态门禁全部通过。
- 建议：CJK 字体缺失时不要用 Latin 冒充；明确报告缺少 CJK 能力，或选择实际含 CJK 字形的系统字体（spec 07 §2.6 的回退链），并加“只有 Latin 字体时中文布局/字形”测试。
- 核实：`CONFIRMED`（verify_f022_cjk_fallback，严重度中）。`loader.rs:244-245` 把缺失的 CJK 回退到 Latin；`bytes_for`（`loader.rs:254-267`）在 `Family::Name(font_cjk)` 失败后还会查 `Family::SansSerif`，而生产路径 `loader.rs:234` 把 sans-serif 设为 `config.font`（Latin），所以仅删 `or_else` 仍会拿到 Latin。`theme.rs:197-229` 把 `cjk_regular` 放进 Proportional 链；epaint 0.37 无系统字体兜底，缺字时画 `.notdef` tofu（`family.rs:124-145`、`fonts.rs:57-61`）。`FontSet::any()` 为真且 `UiRuntime::set_fonts` 无条件置 `fonts_loaded=true`（`ui_runtime.rs:689-691`），问题静默。现有 `loader::tests::test_fonts_include_a_cjk_face` 只断言字节非空，甚至在只有 DejaVu 的 fontconfig 环境下仍通过，属假阳性。修复应精确查 CJK family、不要 SansSerif 回退，并按 spec 07 §2.6 实现回退链、用 U+4E2D 校验字形覆盖。

### F-010：`Widget` 的命中矩形和绘制矩形没有区分，多个控件被登记成整块区域

#### 2026-12-09 复审：拆分 `dump_rect` / `hit_rect` / `icon_rect`

- 重新定性：**原 finding 把三个不同消费者混在了一起**。`Widget.rect` 目前只服务
  `dump`、测试辅助点击、菜单锚点和 Launchpad 图标覆盖层；真实触摸/指针命中由
  egui `interact` 决定，`widget_at*` 没有生产调用者。因此不存在“用户按 Widget
  矩形误命中”的问题；真实问题是**同一字段承担了不同语义**，而 Launchpad 覆盖层
  还缺一个独立图标矩形（F-004）。
- 方案：`Widget` 保留 `rect` 作为界面几何（`dump` 和锚点），新增
  `icon_rect: Option<Rect>` 只给 bridge 覆盖层使用；不再新增 `hit_rect` 到
  `Widget`。命中区属于 egui 控件本身，若视觉与命中不同，应在绘制函数里显式
  使用独立变量并只写进 `dump` 的可选 `hit_rect`，不能让测试矩形冒充命中。
- 方案审查：否定了“给所有 Widget 加 `hit_rect` 并把 `widget_at` 改成 hit 优先”
  的做法。它解决了不存在的生产命中问题，还会让 dump 与测试辅助点击偷偷改变
  语义；`widget_at*` 应删除或明确标为测试接口。`icon_rect` 是必要字段，因为
  F-004 的 bridge 覆盖层确实需要图标矩形。
- 实施：F-004 的 `icon` 字段保留并更名为 `icon_rect`；`dump` 输出 `icon_rect`；
  `widget_at*` 删除（没有调用者）；`rect` 文档改为“dump/锚点几何”。
- 验证：Launchpad 图标单测断言 cell、icon、纹理位置三者分离；`dump` 快照断言
  有图标时 `icon_rect` 存在且与 `rect` 不同；删除 `widget_at*` 后全量编译通过。
- 合理性评估：这是最小且语义正确的模型。测试辅助点击应继续按 dump 里的 `rect`
  中心注入，不能按“不可见的命中矩形”注入；真实输入仍由 egui 负责。

#### 2026-12-09 第二轮：滑块登记改为视觉 track

- 方案：`control_center` 与 `osd` 的滑块继续用真实交互区（`interact(rect, ...)`）
  接收拖动，但 `Widget.rect` 只登记视觉 track，避免 dump 让 6 px track 冒充
  30 px 命中区。
- 方案审查：不给所有 Widget 增加 `hit_rect`；命中仍由 egui 的交互矩形负责，
  dump 只表达视觉几何。这样既保留了测试点击的语义，也不会重新引入
  `widget_at*` 这类假命中接口。
- 实施：`paint_slider_rect` 的 Widget rect 改为 track；OSD 滑块同理。
- 验证：控制中心的 every-page 越界测试仍通过，OSD 的
  `volume_osd_registers_a_slider_inside_the_panel` 只断言视觉 rect 在面板内。
- 合理性评估：Widget 的单一字段现在有明确文档（dump/锚点几何），真实输入和
  视觉轨迹不再被同一字段混淆；不再需要把 `hit_rect` 扩成通用字段。

#### 2026-12-09 第四轮：结论闭合

- 复核：`Widget.rect`、`icon_rect` 的字段文档与所有调用点已经一致；
  `rg "widget_at"` 无命中，真实输入仍由 egui `interact` 决定。Launchpad
  bridge 只消费 `icon_rect`，dump 同时输出两者。没有发现新的“同一 rect 冒充
  命中区”的生产路径。
- 合理性评估：原 finding 的“用户按 Widget.rect 误命中”已被前两轮驳回，
  剩余语义拆分已经完成；F-010 作为设计项闭合，不需要再引入通用 `hit_rect`。

#### 2026-12-09 第五轮：拖动态的 `Widget.rect` 回归已修

- 复核：第四轮文档说“视觉 cell/icon 跟手、`Widget.rect` 保持提交页”，但代码
  仍把 `Widget.rect` 写成 `cell`（已经 translate）。真实输入用的是
  `committed_cell`，所以用户交互没坏；dump 和按 dump 注入的测试却会跟着视觉
  偏移。
- 实施：Launchpad app widget 的 `rect` 改回 `committed_cell`，`icon_rect`
  继续保存跟手的视觉矩形；bridge 只消费 `icon_rect` 合成图标。
- 验证：拖动测试新增三组断言：视觉 icon 位移等于手指位移、`Widget.rect`
  与按下帧完全一致、松手 offset 为 0。
- 合理性评估：`Widget.rect` 的“dump/锚点几何”语义现在和 F-010 的结论一致；
  没有引入 `hit_rect` 字段，也没有让测试矩形重新参与真实命中。

- 位置：`crates/nekoland-ui/src/control_center.rs:198-203`（网络整块登记为 `NetworkPage`）、`:318-323`（静音 28px）、`:724-729`（滑块登记为 track）、`crates/nekoland-ui/src/launchpad.rs:239-244`（app cell）、`crates/nekoland-ui/src/banner.rs:151-160`（正文整块）。
- 现象：`Widget` 只有 `rect` 一个矩形，同时用于 dump、命中测试和部分 bridge 覆盖绘制。结果命中区、绘制区和测试区无法分开，已经造成 F-004 的图标整格问题；控制中心网络整块登记会让点击任意模块区域都触发 `NetworkPage` 或覆盖更具体控件。
- 证据：`Widget` 定义在 `lib.rs:59-65` 只有一个 rect；`widget_at` 用 `widget.rect.contains`；`launchpad_icons` 用同一 rect。
- 影响（修正后）：真实输入并不消费 `Widget.rect`；`UiRuntime::widget_at*` 全仓库无调用者，用户触摸/指针命中由 egui 自己的 `interact` 决定。`Widget.rect` 影响的是 dump、测试辅助点击、菜单锚点和 bridge 覆盖层；其中唯一已确认的用户可见后果是 F-004 的 Launchpad 图标覆盖层。原“Touch 按 Widget.rect 误命中”判为 REJECTED。
- 建议：为 `Widget` 增加可选 `visual_rect`（Launchpad 图标用），命中仍用 cell；修正 Banner 交互层顺序（见 F-018）；修正通知动作索引（见 F-019）；删除无调用者的 `widget_at*` 或明确只用于测试。
- 核实：`PARTIALLY-CONFIRMED`（verify_f010_widget_rect）。确认 `Widget` 只有一个 rect 且用于 dump/锚点/覆盖层；`widget_at`、`widget_at_kind`、`widget_action_at` 零调用，真实输入走 egui `interact`，故“用户命中错误”被推翻。具体案例：控制中心网络整块登记只污染 dump，空区域点击不会导航；静音 28×28 的交互与登记一致，属触摸目标尺寸问题；滑块真实交互区 30 px、dump 登记 6 px track；Launchpad 命中用 cell 正确、覆盖层错误即 F-004；Banner body 与按钮重叠是独立真实命中 bug（F-018）。

### F-018：通知气泡的正文交互区覆盖动作按钮，按钮点击会触发默认动作并关闭通知

- 位置：`crates/nekoland-ui/src/banner.rs:120-160`、`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui-0.37.0/src/hit_test.rs:417-437`。
- 现象：先创建动作按钮的 `ui.interact`，随后创建覆盖更大的 `body_rect` 交互区；同一 layer 内 egui 平局时取最后创建（最上层）的交互区。
- 影响：点击任一动作按钮中心会命中 body，发送 `NotificationDefault` 并关闭通知，而不是执行所选动作；按 360 宽计算三个按钮中心 x=300/216/132 全部落在 body 的 `12..312` 内，按钮基本不可用。
- 建议：先创建 body 交互区，再创建动作按钮；或从 body 命中区剔除按钮矩形。加“点击动作按钮中心返回该动作”的 UI 测试。
- 核实：`CONFIRMED`（verify_f018_banner_overlap）。按钮先创建、body 后创建；egui 0.37 同一 layer 平局取最后创建者（`hit_test.rs:76-80`、`:416-437`），按下/抬起只给 `hits.click`（`interaction.rs:162-181`）。360 宽 banner 的 body 为 x 12..312，动作按钮中心为 300/216/132，全部落在 body 内；仅按钮 0 最右 28 px 窄条逃出。关闭按钮在 `right()-38..right()-10`，不与 body 重叠，正常。严重度中高：动作按钮基本不可用，正文默认动作和关闭仍可用。

### F-019：通知动作索引在 UI 和 shell 两端各加一次 1，实际读取越界

- 位置：`crates/nekoland-ui/src/banner.rs:120-125`、`crates/nekoland-shell/src/policy/ui_input.rs:934-946`。
- 现象：D-Bus 的 `actions` 是成对的 `key,label` 字符串数组，但 UI 和 shell 都把它当扁平列表：UI 用 `skip(1).enumerate()` 后传 `NotificationAction(index+1)`，shell 再读 `actions.get(index+1)`。`["default","Open"]` 本该没有动作按钮，当前却生成幽灵按钮并读越界；默认动作固定取 `actions.first()`，不检查 `"default"` 键。
- 影响：即使 F-018 修好，动作按钮仍会执行错误键或静默失败；默认动作不在首位时正文会执行错误动作；动作区高度按原始字符串数量计算。
- 建议：在接收或 shell 边界解析成 `(key,label)` 对并校验偶数长度；`NotificationAction` 携带 key 而不是下标；UI 只展示 `key != "default"` 的对并用 label 显示；正文查找 `default` 键，没有则不发送 `ActionInvoked`；`banner_height` 按非默认动作对数量计算；动作和正文路径都同步清气泡、disarm `NotificationHide`、移除中心条目。
- 核实：`CONFIRMED`（verify_f019_action_index），但原描述不完整：核心下标机制成立，且根因是“成对数组当扁平字符串”。严重度中高。freedesktop 通知规范要求偶数长度、`key,label` 成对，`"default"` 不保证首位。当前结果表：`["default","Open"]` 幽灵按钮且读越界；`["default","A","B","C"]` 一个合法非默认动作却生成 3 个按钮，第一个恰好发对 `B`、第二个把 label `C` 当 action；`["Open","打开","default","忽略"]` 点正文发 `"Open"` 而非 default。另确认 `NotificationDefault` 只移除中心条目、未清气泡/未 disarm `NotificationHide`，正文点击后气泡可能继续显示。现有 `m6.rs:639-672` 只验证原始数组保留，没有按钮点击或信号断言。

### F-023：通知默认动作路径未清理气泡定时器，点击正文后气泡可能继续显示

- 位置：`crates/nekoland-shell/src/policy/ui_input.rs:918-932`、`crates/nekoland/src/bridge/ops.rs` 的 `NotificationHide` 处理。
- 现象：`NotificationDefault` 发默认动作后移除通知中心条目，但没有清 `NotificationBanner.visible` / `notification` / `output`，也没有 `DisarmTimer(TimerKey::NotificationHide)`。`NotificationAction` 只清 visible/notification，同样不 disarm；只有 `DismissBanner` 同时 disarm。
- 影响：普通通知气泡会残留到最初 5 秒计时结束；critical 通知的 `NotificationHide` 本来就被 disarm，点击正文后没有其它路径清气泡，会永久残留。`ClearNotifications` 也完全不处理当前气泡。严重度中高。
- 建议：抽取统一的“消费通知”收尾函数，Default/Action/Clear 都用；只在被消费的通知就是当前气泡时清 `output` 并 disarm `NotificationHide`（该 timer 是全局的，清理其它条目不能停掉当前气泡计时）。加普通/critical 正文点击和 ClearNotifications 的气泡断言。
- 核实：`CONFIRMED (core) / PARTIALLY-CONFIRMED (comparison)`（verify_f023_default_cleanup）。确认 Default 路径无任何气泡清理（`ui_input.rs:918-932`），Action 只清 visible/notification（`:934-952`），仅 Dismiss 分支 disarm（`:954-957`）；普通通知 arm 5 秒、critical disarm（`policy/ingest.rs:361-372`），timer 到期才清气泡（`:1008-1012`）。`NotificationClose` 只发 D-Bus 信号，不会回来清理本地气泡（`dbus.rs:415-418`）。spec 07:429 只写“点正文触发默认动作”，未逐字要求立即关闭，因此普通通知严格说是行为遗漏，critical 永久残留是明确缺陷。

### F-011：`nekoland-ui` 的界面块测试覆盖不足，10 个公开绘制入口没有单元级布局/命中测试

- 位置：`crates/nekoland-ui/src/*.rs`。
- 现象：当前 `nekoland-ui` 实跑 8 个测试，其中 6 个直接跑绘制（`paint_top_bar` 2 个、`paint_control_center` 1 个点击测试、`paint_osk` 3 个布局测试）。Launchpad、窗口列表、菜单、通知中心、Banner、电源框、OSD、切换器、标题栏、Wi-Fi 密码框共 10 个公开绘制入口没有 `Context::run_ui` 级别的单元测试；控制中心的 Network/Bluetooth 页也未覆盖。`notification_center_height` 和 `control_center_height` 没有与实际布局联动的断言。
- 证据：`rg '#\[test\]' crates/nekoland-ui/src` 列出上述 8 个测试；spec §2.9 明确要求 ui 层用不带 GL 的 egui Context 检查排版、控件登记和 UiAction。
- 影响：设计稿差异、控件越界、命中矩形错误会直接进入集成测试，只能靠少数截图和手工发现；F-003/F-004 这类回归没有早点挡住。
- 建议：每个 View 至少一个 `run_ui` 测试，断言控件登记、关键矩形不越界、点击返回的 `UiAction`；高度函数与 `paint_*` 使用同一布局结构，测试总高。
- 核实：`CONFIRMED`（verify_f011_ui_tests，严重度中）。实跑 8 个测试、6 个直接绘制测试；10 个公开绘制入口 + 复用子入口 `paint_wifi_password` 缺直接 `run_ui` 测试，Control Center 的 Network/Bluetooth 页也未覆盖。spec 07 §2.9 要求 ui 层直接检查排版、控件登记和 `UiAction`。

### F-020：通知中心多卡片没有滚动，卡片会绘制到日历区并在底部被遮住

- 位置：`crates/nekoland-ui/src/notification_center.rs:163-232`、`:295-397`、`crates/nekoland/src/bridge/notification_center.rs:136-148`。
- 现象：卡片从 `y=96` 起每张高 80、步进 88，只以整个面板高度为停止条件；日历固定画在面板底部 `H-176` 起。卡片超过可用区后仍在日历区绘制，后画的日历会覆盖它们。
- 影响：通知多时部分通知不可见且无法滚动；640×480 下第 3 张卡片完整落入日历区，2000×1200@1.5 下第 6 张与日历重叠 44 px。
- 建议：用 `calendar_top` 限制卡片区，超出部分放 `ScrollArea` 或明确滚动/截断，并补多卡片布局测试。
- 核实：`CONFIRMED`（verify_f020_notification_overflow，严重度中）。通知中心由 bridge 设为 `display_height - bar_height - 16`，UI 没有按日历保留区扣减；`paint_notification_center` 的卡片循环只检查 `y + 80 <= state.height`（`notification_center.rs:219-225`），日历顶部是 `state.height - 176`。折叠组卡片路径（`:180-216`）甚至没有 80 px 边界检查，640×480 下第 3 张卡片完整落入日历区，2000×1200@1.5 下第 6 张与日历重叠 44 px；全仓库无 `ScrollArea`，卡片不可滚动。`notification_center_height(items, density)` 零调用，bridge 高度不随条目数变化。与 F-009 的“尺寸两套来源”相关，但这是独立的用户可见布局/滚动缺陷。

### F-021：Launchpad 翻页用逐帧平滑后的横向 delta 与固定 24 px 阈值比较，单档滚轮无法翻页

- 位置：`crates/nekoland-ui/src/launchpad.rs:282-289`、`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui-0.37.0/src/input_state/wheel_state.rs:160-205`。
- 现象：`MouseWheelUnit::Point` 的事件在 `smooth_scroll_delta` 中被多帧平滑；单档 libinput 滚轮约 15–16 px，低于代码固定的 `> 24 px` 阈值，且多档滚动会被拆到多帧，每帧都不一定超过 24。
- 影响：Launchpad 的横向滚轮翻页不稳定/几乎无法触发；现有测试没有滚轮翻页用例。
- 建议：在事件到达时累计一次滚动，或用 `raw_input` 的累计量/`is_scrolling` 判断；阈值改成明确的“单档”语义，并补 1–2 档横向滚动翻页测试。
- 核实：`CONFIRMED`（verify_f021_launchpad_wheel，严重度中）。代码固定读 `smooth_scroll_delta` 且 `|x| > 24.0`（`launchpad.rs:282-289`）；egui 0.37 的 `smooth_wheel_delta` 每帧按 `dt` 平滑，单档约 15–16 px 的滚轮事件首帧只保留约 4.78 px，永远达不到 24；多档也会被拆到多帧，每帧阈值不稳定。现有测试没有滚轮翻页用例。与 F-008 的 source/unit 修复独立：即使单位正确，这一阈值/采样方式仍然错。

### F-012：没有对 egui 多 pass / `request_discard` 的回归测试

- 位置：`crates/nekoland/src/ui_output.rs:144-218`、`crates/nekoland-ui/src/*`。
- 现象：实现依赖 `run_ui` 通常只跑一次，但 egui 0.37 在 `request_discard` 时会最多跑 `max_passes`（默认 2）次；当前没有测试构造多 pass 场景来验证 `widgets`/`clicked`/textures 的最终状态。
- 证据：搜索 `request_discard` 无命中；`ui_output.rs` 没有 pass 计数或重置；现有测试全部单 pass。
- 影响：F-002 这类问题无法被 CI 捕获；未来任何使用 `TextEdit`、`ScrollArea` 或 `request_discard` 的控件都可能引入重复动作。
- 建议：加一个故意 `ctx.request_discard()` 的单元测试，断言 `widgets` 数量、点击动作数量和最终 pass 的纹理/尺寸。
- 核实：`CONFIRMED`（verify_f012_multipass_tests，严重度低，测试缺口/潜伏）。生产路径当前不触发第二 pass：仓库只用 `ui.interact`、`painter`、`put`/`TextEdit`，没有 `Grid`、`Resize`、`Aligned`、`ScrollArea`；egui 0.37 只有 `grid.rs:468`、`resize.rs:286`、`aligned.rs:95` 调用 `request_discard`，`TextEdit::show`（`builder.rs:483`）和 `ScrollArea::show`（`scroll_area.rs:1067`）本身不请求；`crates/` 搜索 `request_discard|max_passes|num_completed_passes` 为 0 命中。现有 `run_ui` 测试都是单 pass（`lib.rs:618`、`osk.rs:389`、`control_center.rs:846-896` 三帧各自单 pass、`ui_output.rs:534-553` 两次独立 `run_at`）。多 pass 机制本身成立：`context.rs:1080-1132` 的 `run_dyn` 在 `requested_discard()` 后重跑，`max_passes=2`（`memory/mod.rs:291`、`:345`）。F-002 需按此修正：`widgets` 确定重复，拖动动作（`osd.rs:113-120`、`control_center.rs:717-723`）会重复，普通点击因第二 pass 事件已 `take` 清空而不会重复。

### F-013（原命题 REJECTED）：`UiTexture` 的纹理尺寸只增不减，大面积界面块长期占用显存

- 位置：`crates/nekoland/src/ui_renderer.rs:60-66`、`crates/nekoland/src/ui_runtime.rs:294-325`。
- 现象：原判断认为 `paint` 只在 `texture.size != size` 时重建，缩小界面块时旧的大纹理仍保留。
- 核实：`REJECTED`（verify_f013_texture_lifetime，原命题不成立）。尺寸条件 `texture.size != size` 是双向的，缩小同样触发 `create_buffer` 并直接覆盖 `Option<GlesTexture>`（`ui_renderer.rs:60-66`）；旧纹理最后一个引用消失后进入 Smithay `GlesTextureInternal::drop` 并排队 `DeleteTextures`（`texture.rs:138-142`、`gles/mod.rs:350-355`、`:2572-2579`）。surface 关闭时 shell `despawn()`（`ui.rs:1410-1412`），`SurfaceRuntime` 内含 `UiTexture`，随 `prune_surfaces` 一并 drop（`ui_runtime.rs:73-77`、`:234-242`）；输出注销 `remove_output` 也移除 `outputs`/`surfaces`/`surface_by_kind`（`:584-596`）。全屏 Launchpad/电源框关闭动画结束后 surface despawn，重新打开按新尺寸重建，不存在“一次全屏永久保留”。`UiOutput` 不持有 surface 纹理 map。残余问题仅有低严重度：`prune_surfaces` 只在 `ensure_surface` 时执行，最后一个 UI 关闭后若不再打开 UI，纹理释放会延迟到下次 `ensure_surface`；`OutputRuntime::element_buffers` 在输出注销时未清理（`bridge/output_state.rs:556-574`、`bridge/output_runtime.rs:19`），反复热插拔输出会增长。后者属独立输出注销清理缺口，不是 `UiTexture` 尺寸问题。
- 影响：原 finding 应删除；若要保留，只作为“UI 纹理释放延迟/输出 element buffer 清理”两个低优先级边缘项跟踪，不再作为大面积显存泄漏。

### F-024：`OutputUi::set_theme` 把浅色 Visuals 写进当前深色主题槽，主题语义与缓存槽不一致

- 位置：`crates/nekoland/src/ui_output.rs:97-105`、`crates/nekoland-ui/src/theme.rs:241-262`、egui `Context::set_visuals`（`context.rs:2704-2706`）。
- 现象：`OutputUi` 从未调用 `ctx.set_theme`，所以 `egui::Context` 的主题偏好仍是默认 `ThemePreference::System`；`system_theme` 也没写进 RawInput，默认回退为 Dark。`set_theme` 只调用 `ctx.set_visuals(...)`，而 `set_visuals` 写入的是“当前主题”槽（此处为 Dark），不是 Light 槽。
- 影响（修正后）：配置为浅色时，`theme_visuals(Light)` 返回 `Visuals::light()`，被写进当前激活的 Dark 槽；`TextEdit`、滚动条等经 `ui.visuals()` 实际拿到这套浅色 Visuals，因此“原生控件仍是深色默认样式”的用户可见症状不成立。真实问题是 `ctx.theme()`/`ThemePreference` 仍报告 Dark、Light 槽保持默认；任何未来调用 `ctx.set_theme(Light)`、填写 `RawInput.system_theme`，或按 `ctx.theme()` 分支的控件，都会丢掉自定义 Visuals。属低严重度语义/健壮性问题。
- 建议：把配置主题映射为 `ctx.set_theme(ThemePreference::Dark/Light)`，再用 `set_visuals_of` 写对应槽；或始终同时写两个槽。加浅色/深色 `TextEdit` 截图或 Visuals 断言。
- 核实：`PARTIALLY-CONFIRMED`（verify_f024_theme_slot）。机制确认：`set_theme` 只调用 `ctx.set_visuals`（`ui_output.rs:97-105`），egui 0.37 写入当前主题槽（`context.rs:2704-2706`）；默认 `ThemePreference::System`、`system_theme=None`、fallback Dark（`memory/mod.rs:326-335`、`:360-370`），`run_at` 的 `RawInput` 未填 `system_theme`（`ui_output.rs:160-173`），`set_system_theme` 零调用。故 `ctx.theme()` 恒为 Dark，`set_visuals` 恒写 Dark 槽；但 `theme_visuals(Light)` 返回 `Visuals::light()`，被写入 Dark 槽后原生控件仍能读到浅色 Visuals，原“用户看到深色控件”被推翻。降级为低严重度。修复：映射 `ctx.set_theme(ThemePreference::Dark/Light)` 并写对应槽，或填 `RawInput.system_theme`；加 Dark/Light 槽与 `TextEdit` 实际 `ui.visuals()` 断言。

### F-025a：Launchpad 搜索框的物理键盘字符输入被当成 `Event::Key` 提前消费，`TextEdit` 收不到 `Event::Text`

- 位置：`crates/nekoland/src/bridge/input.rs:314-376`、`crates/nekoland/src/bridge/ui_input.rs:40-76`、`crates/nekoland-ui/src/launchpad.rs:91-120`、`~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui-0.37.0/src/widgets/text_edit/builder.rs:1289-1295`。
- 现象：`handle_internal_key` 先执行 `let egui_key = egui::Key::from_name(&name); if let Some(key) = egui_key { key_event_to(...); return true; }`，再才走 `modified.key_char()` 的 `text_event_to`。普通字符键（例如 `a`）能映射成 `egui::Key::A`，因此只发 `Event::Key` 并提前返回；egui 0.37 的 `TextEdit` 只在 `Event::Text` 插入字符（`builder.rs:1289-1295`），“`Event::Key` + Space/Enter”只会触发 fake primary click 或光标/编辑命令。Launchpad 搜索框虽然是 `TextEdit::singleline`，物理键盘输入的字符永远到不了它。
- 影响：物理键盘无法在 Launchpad 搜索应用；spec 07 §2.3/§9 要求的“打开后直接打字就开始搜索，回车启动第一个结果”只在使用屏幕键盘、IME `Event::Text` 或其他能发 `Event::Text` 的路径时成立。字符键还被 `KeyOwner::Ui(entity)` 限定到当前 UI surface，不会外泄到客户端，但目标文本框本身拿不到文本。
- 建议：区分“文本输入”和“导航/快捷键”键。字母、数字、可打印符号在 `TextEdit` 有焦点时应优先/同时发 `Event::Text`；方向键、Tab、Enter、Escape、Backspace 等保留 `Event::Key`。不要在 `Key::from_name` 命中后无条件 `return true`。补一个 `Context::run_ui` 级测试：给 Launchpad 搜索框注入 `a` 的字符键，断言 query 变化；以及物理键盘集成测试。
- 核实：`CONFIRMED`（verify_f025a_search_keyboard，严重度高）。完整路径是：Launchpad 打开时 `key_owner()` 返回 `KeyOwner::Ui(launchpad surface)`（`shell.rs:745`、`:785`、`:814`；TopBar 被排除在 `:836`），`handle_internal_key` 取 keysym 名 `"a"`（`input.rs:338`），`InternalFocus` 为空（`:340`），`egui::Key::from_name("a")` 返回 `Key::A`（egui `data/key.rs:557`），只入队 `Event::Key`（`ui_input.rs:50`）并立即 `return true`（`input.rs:358`），后面的 `Event::Text` 分支（`:370`）永远不可达。egui 0.37 `TextEdit` 只在 `Event::Text` 插入字符（`builder.rs:1289`），`Event::Key` 只处理删除/撤销/Enter 等（`:1563`），`focus_search` 的 `request_focus()`（`launchpad.rs:102`）不补发文本。临时 headless 复现确认 `Key::A` 后 query 仍为空，`Event::Text("a")` 才变为 `"a"`；仓库没有向 egui 入队 `Event::Ime`，OSK 在无 `InternalFocus`/text-input 时走 `inject_text` 到 seat 客户端，不能兜底。对 `a-z`、`0-9` 和能映射到 `egui::Key` 的可打印键，物理键盘搜索完全不可用；空格等不在 `from_name` 表的 keysym 可能仍走 `Event::Text`，但不改变结论。原“F-025 键盘导航完全无法到达控件”的框架被 `REJECTED`，当前确认的是独立的字符输入缺陷 F-025a。

### F-026：电源对话框的键盘焦点框与 egui 实际焦点不同步，方向键/回车选择未按 spec 实现

#### 2026-12-09 设计记录

- 重构方案：电源框不再依赖“打开后碰巧有某个 egui 控件拿到焦点”。`view.focus`
  作为唯一选中索引；绘制按钮时若它不是 egui 的当前焦点则 `request_focus()`，
  保证视觉焦点框与键盘焦点一致。方向键直接发 `PowerMenuFocus(±1)`，Enter/Space
  发 `ActivatePower`（主对话框）或 `ConfirmPower`（确认框），沿用 shell 已有
  的状态机和 `PowerAction::ALL` 顺序。确认框的取消/确认焦点也读 `view.focus`，
  不再固定为“取消不聚焦、确认永远聚焦”。
- 方案审查：没有把 `view.focus` 变成第二套独立于 egui 的焦点状态，而是把
  shell 的索引映射到 egui 焦点；反过来也没有让 egui 的 Tab 顺序去改 shell
  `focus`，因为 shell 只在打开/方向键时写这个值，避免两个生产者互相覆盖。
  Enter/Space 直接按 `view.focus` 执行，能保证“高亮哪个就执行哪个”，不依赖
  egui 当前焦点控件。Esc 仍发 `CancelPower`。
- 实施：`paint_power_dialog` 处理 ArrowLeft/Up = -1、ArrowRight/Down = +1、
  Enter/Space = 当前选中项；`paint_button` 在 `focused` 时请求 egui 焦点；
  确认框按钮的 focused 参数改为 `view.focus == 0/1`。
- 验证：`power_dialog_arrows_move_focus_and_enter_activates_the_selected_item`
  注入 ArrowRight 发 `PowerMenuFocus(1)`，焦点 2 时 Enter 发
  `ActivatePower(Reboot)`；`confirmation_dialog_enter_confirms_the_pending_action`
  发 `ConfirmPower(PowerOff)`；原有“注册四个动作/确认和取消”测试仍通过。
- 合理性评估：焦点真源仍是 shell 的 `PowerMenu.focus`，egui 只负责让当前
  选中按钮有键盘焦点；按钮的视觉、键盘焦点、执行动作三者一致。若以后增加
  更多电源动作，`PowerAction::ALL` 和 shell 的 count 需要同步改，不能各写一份。

- 位置：`crates/nekoland-ui/src/power_dialog.rs:32-152`、`:168-200`、`crates/nekoland-ui/src/control_center.rs:30-45`、`:79-157`、`crates/nekoland-shell/src/policy/ui_input.rs:1217-1219`、`crates/nekoland-shell/src/shell.rs:5058-5102`。
- 现象：电源框画 `view.focus` 的 accent 焦点框，按钮用 `ui.interact(...)` + `response.clicked()`；`PowerMenuFocus` 只在 shell 的 `UiAction` 处理里存在，仓库里没有任何 UI 代码 push `PowerMenuFocus`，也没有在 `paint_power_dialog` 读取方向键/Enter 产生 `ActivatePower` 或确认/取消。`paint_button` 只按传入的 `focused` 画框，没有读取 `response.has_focus()`/`gained_focus()`，也没有用 `view.focus` 调 `request_focus`；确认框两个按钮的 `focused` 参数是固定 `false`/`true`，不是 `view.focus`。egui 的 `Sense::click()` 会把控件加入 Tab/方向键焦点顺序，Space/Enter 可产生 fake primary click，所以 Tab+Enter 可能“碰巧”能触发按钮；但打开时没有代码建立初始焦点，`view.focus` 与 egui 实际焦点可以完全不一致。
- 影响：spec 07 §2.3/§12 的“方向键选择、回车执行”没有由应用层实现；只靠指针/触摸或偶然的 Tab+Enter。视觉焦点框与实际键盘焦点错位，用户按 Enter 后执行的是 egui 当前焦点控件而不是画面上高亮的 `view.focus`。严重度高（键盘可达性与焦点反馈都不可靠）。
- 建议：在 UI 中把 `view.focus` 映射到 egui 焦点（`response.request_focus()` / 读取 `has_focus`），或在 UI 内统一处理方向键并 push `PowerMenuFocus`；Enter/Space 读取当前 focused response 后 push `ActivatePower`/`ConfirmPower`。确认框也要按 `view.focus` 画框和设置焦点。加 `run_ui` 测试：方向键改变 `view.focus` 并画框、Enter 产生正确 `UiAction`；Tab 导航与 `view.focus` 一致。
- 核实：`PARTIALLY-CONFIRMED`（verify_f026_power_keyboard，严重度高）。键盘事件确实投到 `KeyOwner::Ui(entity)`，不是 TopBar；egui 的 `Sense::click()` 会注册 FOCUSABLE（`sense.rs:56-62`），方向键/Tab 移动 egui 焦点，Space/Enter 对焦点控件产生 fake primary click（`context.rs:1758-1765`、`response.rs:188-190`），因此“完全不能键盘操作”被推翻。真实问题是：(a) 打开时没有 `request_focus`，不能断言回车直接执行；(b) UI 不发送 `PowerMenuFocus`，生产代码没有该动作的生产者，只有 shell 测试（`shell.rs:5079-5102`）直接构造；(c) `paint_button` 只看 `view.focus` 画框，不看实际 `has_focus`，确认框更是传固定 `false`/`true`，两套焦点状态不同步。应拆成 F-026（电源）和 F-026b（控制中心）。

### F-026b：控制中心没有初始焦点、方向键移动和空格切换，整条键盘导航未实现

#### 2026-12-09 第四轮：按 F-026 同一模型闭合

- 方案：控制中心的 `state.focus` 仍是唯一选中索引；UI 从当前页收集可聚焦模块矩形，
  方向键/Tab 发 `ControlCenterFocus`，Space/Enter 发当前目标动作，Esc 保持原关闭
  路径。焦点环只在 `focus_visible` 为真、且没有 TextEdit 焦点时绘制。
- 方案审查：没有让 egui Tab 顺序反向写 shell 的 `focus`，因为 shell 在打开界面时
  写入初始索引，键盘移动由 UI 显式发动作，避免两个生产者互相覆盖；也没有把
  焦点框画到控件视觉中心之外，避免再次出现“高亮哪个和执行哪个不一致”。
  文本框获得焦点时不再抢方向键，避免破坏密码输入。
- 实施：`paint_control_center` 返回当前页的 `FocusTarget` 列表，
  `handle_keyboard_focus` 处理方向键/Shift+Tab/Tab、Space/Enter；`paint_focus_ring`
  用 `Sense::focusable_noninteractive()` 请求 egui 焦点并画 2 px accent 框；
  `focus_visible` 在键盘打开时置真，指针/触摸按下时清除。
- 验证：`arrows_move_between_visible_modules_and_space_activates_the_selected_one`
  与 `pointer_press_requests_that_the_keyboard_focus_ring_not_be_painted` 通过；完整
  `nekoland-ui` 测试通过。
- 合理性评估：焦点真源仍是 shell 的 `focus`，egui 只承载当前选中控件的键盘焦点；
  视觉、键盘焦点、执行动作三者一致。F-026b 的键盘可达性问题闭合。

- 位置：`crates/nekoland-ui/src/control_center.rs:30-45`、`:76-121`、`:288-290`、`:712-716`、`:745-749`、`crates/nekoland-shell/src/policy/ui_input.rs:443-447`。
- 现象：`ControlCenterState.focus` 只在定义、Hash、测试初始化和 bin 填值出现；绘制函数没有读它，也没有 Tab/方向键/空格/Enter 的焦点移动或触发逻辑。`paint_control_center` 只处理 Escape 和上滑关闭。所有模块用 `Sense::click()`/`click_and_drag()`，可能进入 egui 的 Tab/方向键焦点顺序，但 `response.clicked()` 只处理 Space/Enter 的 fake click，不会把“方向键移动”映射到模块焦点，也不会把焦点框画到 `state.focus` 指向的模块。shell 打开控制中心时把 `focus` 置 0（`ui_input.rs:443-447`），之后没有方向键/空格动作，`UiAction` 枚举也没有控制中心焦点动作。
- 影响：spec 07 §6 要求的“打开后焦点在第一个模块上，方向键移动，空格切换，Esc 关闭”未实现；键盘用户只能靠 egui 的偶然 Tab 顺序，不能按模块导航，也没有初始焦点反馈。与控制中心的自绘控件/滑块/模块结构不匹配，属整条路径缺失。
- 建议：引入明确的 `ControlCenterFocus`/`focus` 动作（例如 `ControlCenterFocusDelta` 或 UI 内部维护），把 `view.focus` 映射到 egui 的 `request_focus`/`has_focus`，并在 UI 中画 2 px accent 焦点框；空格切换当前模块、Enter 执行，Esc 关闭。加 `run_ui` 测试：首帧焦点在 Network，ArrowRight/Down 后焦点移动，Space 产生对应 `UiAction`。
- 核实：`CONFIRMED`（verify_f026_power_keyboard，严重度高）。`focus` 是死字段，整个文件没有 `request_focus`/`has_focus`；`paint_control_center` 只处理 Escape 和 swipe。egui 的 Tab/Space 只能作为偶然兜底，不等于 spec 的方向键模块导航。与 F-026 共享“egui 焦点与 view.focus 两套状态”根因，但界面和 spec 条款不同，单独记录。

### F-030：切换器候选数用 `recents.len()`，bridge 却按分屏展开成两个窗口，选中索引会错位

- 位置：`crates/nekoland-shell/src/policy/key.rs:151-155`、`crates/nekoland-shell/src/policy/ingest.rs:905`、`crates/nekoland/src/bridge/switcher.rs:36-39`、`crates/nekoland-shell/src/stage.rs:77-85`。
- 现象：`handle_key_presses` 与 `ingest_switcher` 用 `stage.0.recents.len()` 作为切换器候选数；`Stage::recents` 的每个 `RecentItem` 在分屏时包含一对窗口。bridge 在构造 `SwitcherEntry` 时用 `stage.recents.iter().flat_map(|item| item.windows())`，会把每个窗口展开成单独卡片。UI 的 `selected` 是 `Switcher` 索引，按 `recents.len()` 递增，但 `paint_switcher` 按展开后的窗口数画卡片；分屏时选中索引与卡片不一一对应，可能高亮错误卡片或在 release 时切错窗口。
- 影响：分屏场景下 Alt/Super+Tab 的 MRU 选择错位；单窗口/无分屏正常，所以既有测试没有覆盖。属于切换器正确性缺陷，不是视觉样式。
- 建议：让 `RecentItem` 暴露统一的候选数量/窗口展开顺序（例如 shell 提供 `SwitcherEntry` 列表或 `item.windows().len()` 的和），`Switcher::step/release` 与 bridge 使用同一个候选模型；或者明确“分屏作为一组”并在 UI 画一个组合卡片。加一个分屏后 Alt+Tab 两次再释放的集成测试，断言目标窗口和 UI 选中卡片一致。
- 核实：`CONFIRMED`（verify_f030_switcher_index，严重度中）。`policy/key.rs:151`、`policy/ingest.rs:905` 使用 `recents.len()`；`bridge/switcher.rs:36` 用 `flat_map(|item| item.windows())` 展开，`RecentItem::windows()` 对 Split 返回两个窗口（`stage.rs:95`）。有 n 个 Single、s 个 Split 时候选数是 n+s、卡片数是 n+2s。`Switcher::step`/`release` 原样返回组索引（`switcher.rs:56`、`:66`、`:83`），release 进入 `select_recent` 的组索引语义（`stage.rs:564`），UI 却用同一整数做展开窗口索引高亮（`bridge/switcher.rs:75`、`ui/switcher.rs:94`）。具体例子 `recents=[Split(a,b),Single(c)]`：第一次 Alt+Tab 候选数 2、`selected=1`，画面高亮 b，释放 `SelectRecent(1)` 聚焦 c；只有一个分屏项时卡片 [a,b]，`selected` 只能在 0，b 永远选不中，release 聚焦分屏第一侧。点击卡片走 `SwitcherSelect(window)` 实体路径（`policy/ui_input.rs:336`）不受影响，键盘 release 和点击因此用两套候选模型。`shell/src/ui.rs:1154` 也用组数算 surface 宽度。现有测试只用合成 item_count 或两个 Single，没有分屏切换器测试。与 F-028 分开：F-028 是缺少缩略图/图标，F-030 是候选索引模型不一致。

### F-031（部分表述被修正）：触屏常驻/弹出小控件使用 18–36 px 命中区，且部分控件视觉/交互/dump 矩形不统一

#### 2026-12-09 复审：重新按元素类别定性

- 重新定性：**原 finding 的“触摸常驻元素”范围过大**。spec 07 §2.4 的
  “常驻元素（顶栏、窗口标题栏、窗口边缘）判定区按手指尺寸”只覆盖常驻元素；
  菜单、控制中心、通知中心、Launchpad、窗口列表、对话框是“弹出层”，其尺寸由
  §2.4 的紧凑/宽松表决定，不是一律 44。设计稿里 Banner 关闭 28、通知关闭 28、
  清除 32、Launchpad 页码 24 是**视觉尺寸**，不能直接当成命中判定区，也不能
  因为小于 44 就判违反常驻元素规则。
- 仍然确定的真实问题：
  1. `paint_slider_rect` 的 `interact` 用 30 px 交互区，`Widget.rect` 只登记
     6 px 视觉 track；`dump` 与真实命中不一致，测试按 dump 点击会落到错误语义，
     应让 `dump` 记录视觉 track、另附可选 `hit_rect`，并把真实交互区只在绘制
     函数里使用。
  2. Launchpad 页码点视觉 4–8 px、旧命中 12/16 px 且互相重叠，属于交互 bug；
     应改成互不重叠、至少覆盖一个页码槽的点击区，不能靠加大视觉点。
  3. 控制中心滑块、OSD 滑块存在同一类“视觉 track / 交互区不同”的问题，应统一
     按“视觉 rect + 可选命中 rect”登记，而不是让 dump 的 rect 变成命中矩形。
  4. 弹出层小按钮要不要统一放大到 44 是**规格空白**，不是已确认 bug。当前
     设计稿明确画的是 28/32/24，若强行放大命中区会与密集布局冲突（例如通知卡
     片、清除按钮、页码点）。需要先定“弹出层内小按钮的最小命中区”规则，再改
     代码，不能在审计里自行假设 44。
- 撤回：Banner 关闭、通知关闭、通知“清除全部”、勿扰、控制中心静音/返回/
  蓝牙开关/网络行开关、菜单 Wi-Fi 开关、Wi-Fi 连接按钮、窗口列表关闭等一批
  `touch_target(...control_height)` 改动**没有规格依据**。它们会被回退到视觉
  矩形，直到 §2.4 补充“弹出层小按钮命中区”规则。
- Launchpad 页码点例外：不是“放大到 44”，而是“至少按页码槽宽度铺满且不重叠”。
  当前 `dot_gap` 由 `control_height` 推导也是把“控件高度”误用到分页布局，
  应回到设计稿的 24 px 槽/4 px 点关系，并保证点击槽不重叠。
- 合理性评估：这组问题的根因不是“所有控件都太小”，而是**尺寸表把“视觉尺寸”
  和“判定区”只对标题栏显式区分，其他弹出层控件没有规则**。正确顺序是先补
  spec 的弹出层命中规则，再统一实现；在此之前只修确有重叠/不可达的控件。

#### 2026-12-09 第二轮：只收口确有语义错误的部分

- 已实施：控制中心/OSD 滑块 `Widget.rect` 改登记视觉 track；Launchpad 页码点
  改为受控 `control_height` 槽位（Comfortable 44）且互不重叠；标题栏仍保留
  24/32，等待 F-027b 的 spec 决策。
- 方案审查：没有把 Banner 关闭、通知清除、控制中心静音/返回/开关等一批
  28/32/36 控件硬扩到 44。spec §2.4 只对常驻元素规定手指尺寸，弹出层小按钮
  的 44 规则是空白；硬扩会挤压密集布局并改变设计稿。
- 验证：`page_dots_have_full_touch_targets_without_overlap` 断言槽宽等于
  control_height 且不重叠；`page_dots_do_not_register_a_second_overlay_rect`
  仍通过；控制中心 every-page 测试保持越界检查。
- 合理性评估：F-031 从“所有小控件都违规”收窄为“滑块 dump 语义、页码点重叠、
  弹出层最小命中区待定”。前两项已修，后一项需要 spec 规则，不能算完成。

#### 2026-12-09 第五轮：把弹出层命中区也收口

- 重定性：§2.4 的“普通控件高度 32/44”可以按“命中高度”执行，视觉仍允许小于
  这个值；不需要为弹出层再发明一套 44×44 规则，也不能让命中区越出面板。
- 方案：新增 `touch_target(visual, control_height, bounds)`，以视觉矩形中心为
  基准扩到 `control_height`，再夹进面板/卡片范围。视觉绘制和 `Widget.rect`
  保持原尺寸，`Ui::interact` 用扩展后的命中矩形。
- 实施：Banner 关闭、通知关闭/清除/日历翻页、窗口列表关闭、控制中心静音/
  返回/页头开关/网络行开关、Wi-Fi 菜单开关、Wi-Fi 密码框与连接按钮全部改走
  这个 helper；密码框和连接按钮的高度改成 density 的 `control_height`，
  ControlCenter/菜单预留高度同步改用 `wifi_password_height`。
- 验证：新增 Banner“命中槽内、视觉圆外仍关闭”、标题栏命中槽、`touch_target`
  边界夹取和每页高度测试；UI 单测 46 项、shell 230 项通过。
- 合理性评估：F-031 的已确认项（命中区偏小、滑块 dump 语义、页码点重叠）
  都有实现和测试；剩余滑块交互高度仍大于视觉 track，不影响可触摸性。

- 位置：`crates/nekoland-ui/src/banner.rs:94`、`crates/nekoland-ui/src/window_list.rs:122-129`、`crates/nekoland-ui/src/notification_center.rs:247-255`、`:98-105`、`crates/nekoland-ui/src/control_center.rs:288-290`、`:352-357`、`:435-440`、`:571-580`、`:638-716`、`crates/nekoland-ui/src/launchpad.rs:310-325`。
- 现象：spec 07 §2.4 要求普通控件宽松 44、紧凑 32；代码里多个触屏可见控件的命中区直接等于视觉尺寸：Banner 关闭 28×28；窗口列表关闭 24×24；通知中心关闭 24×24、清除按钮 88×32；控制中心静音圆 28×28、返回按钮 48×32、蓝牙页返回 48×32、蓝牙开关 44×24、网络行圆形开关 36×36；Launchpad 页码点 18×18。它们不是“只画在触屏出现”的控件，而是触屏上常显的关闭/开关/分页入口，判定区没有按宽松尺寸扩大。`paint_slider_rect` 还有第三套矩形：交互 rect 高 30、视觉 track 高 6，`Widget.rect` 只登记 track（`rect: track`），dump 与真实命中不一致。
- 影响：平板上关闭通知/窗口、静音、返回、蓝牙开关、Launchpad 翻页都偏难点；spec 的 44 px 触摸目标要求未执行。测试按 dump 中心点击可能通过了，但边缘/外部命中不可达，测试覆盖会误导。与 F-027b 的标题栏按钮是同类但不同界面，不能合并——这些控件没有独立 shell `TouchOwner` 几何，主要修 UI `interact`/Widget 矩形。严重度中（可触摸性）。
- 建议：统一引入 `visual_rect`/`hit_rect`（或 `HitTarget`）；触屏常显控件 hit rect 按 density 至少 44×44（紧凑至少 32×32），视觉保持原尺寸；通知中心“全部清除”按钮高 32 应在宽松下 44；Launchpad 页码点可保持视觉 4 px 点，但命中 44×44 且不能互相重叠。dump 默认输出 visual，增加可选 hit，禁止用 track 当命中。`ui.interact` 始终用 hit rect，视觉与 dump 分离。加 `run_ui` 测试：视觉 rect 不变、hit rect 达标、hit 外 1 px 不触发；加 640×480 触摸截图。
- 核实：`PARTIALLY-CONFIRMED`（verify_f031_touch_targets，严重度中高）。触摸输出上的常驻小控件（Banner 关闭 28×28、通知关闭 24×24、清除全部 88×32、控制中心静音 28×28/返回 48×32/开关 44×24/网络行 36×36、Launchpad 页码点 18×18、标题栏按钮 24/32）的 visual、`ui.interact`、`Widget.rect` 多数是同一套矩形；真正“三套矩形”的是滑块（音量交互 30、亮度 20、视觉 track 6、`Widget.rect` 登记 6）和 Launchpad 图标/格子（图标 72/80、cell 命中、bridge 覆盖层用 cell）。spec §2.4 对触摸常驻元素要求判定区达到 44（紧凑至少 32），28/32/36 不能解释为合法实际命中区。`Ui::interact` 会把命中区与 `clip_rect` 相交（egui `ui.rs:964`），所以 44 在大面板内可装下，但 28/36/40 高的顶栏/标题栏表面装不下，顶栏/标题栏必须 shell + UI 一起改（shell 扩展 `TouchOwner`/`hit_rect`，UI 分离视觉与命中）；当前 `SurfaceRuntime.hit_rect` 只有 OSK 使用（`bridge/osk.rs:132`）。更严重的独立缺陷：窗口列表正常打开即 `OutputStage` Overview，`touch_owner`/`pointer_owner` 在 `stage_is_overview` 就返回 `Stage`（`shell.rs:652`、`:725`），`WindowList` surface 的卡片和 × 收不到 egui 事件，触摸关闭实际靠缩略图上滑手势，UI 里的 × 是死控件；这不属于触摸目标尺寸，但不应被 F-031 掩盖。Launchpad 页码点 18×18、间距 12/16，命中框互相重叠 6/2 px，可能翻错页。Banner 正文覆盖动作按钮已单列 F-018。严重度中高。

### F-028：窗口切换器只画首字母色块，没有 spec 要求的窗口缩略图和应用图标

#### 2026-12-09 第三轮：缩略图几何收口，应用图标仍未真实接入

- 方案：把切换器卡片与缩略图几何收成 `SwitcherCardMetrics`，由 UI 绘制和
  bridge 合成共用；`SwitcherEntry.thumbnail` 只存卡片内局部矩形，bridge 在
  合成时只加一次卡片原点。应用图标仍沿用现有 `AppInfo.icon` 来源，不在本轮
  引入新的图标缓存模型。
- 方案审查：旧的 bridge 代码把 `thumbnail.min` 当作表面坐标，又在外面加
  `card.x/y`，形成双重偏移；如果只在 bridge 减一次，UI 占位和真实缩略图仍会
  各算一套。共用 metrics 并明确“局部矩形”是唯一不会再次漂移的写法。
- 实施：新增 `SwitcherCardMetrics` 与 `SwitcherEntry::thumbnail_rect`；
  `paint_switcher` 和 `bridge/switcher.rs` 都调用它；bridge 不再自己写
  8/8/0.62/20 的几何。
- 验证：新增 `thumbnail_rects_are_card_local_and_do_not_add_the_card_offset_twice`；
  实际 `m5::switcher_shows_only_after_the_show_timer_and_then_stays_quiet`
  通过。该测试没有像素断言，缩略图坐标的回归由几何单测覆盖。
- 合理性评估：矩形语义统一后，窗口纹理不会落到卡片外；应用图标仍是首字母
  色块，不满足 spec 07 §11 的“应用图标”，所以 F-028 只能标为部分修。下一轮
  设计项需要把 `SwitcherEntry.icon` 从名称字符串改成真实图标路径/纹理，并补
  三窗口截图断言。

#### 2026-12-09 第五轮：应用图标走共享覆盖层

- 方案：`SwitcherEntry` 增加 `icon_path`，`SwitcherCardMetrics::icon` 给出
  卡片内的 44×44 图标矩形；bridge 从 `AppList` 解析 desktop `Icon=`，把
  Launchpad 已经验证过的 `bridge/icon.rs` 合成路径复用到切换器。
- 方案审查：不能在 egui 纹理里直接上传图标，否则会和 Launchpad 形成第二套
  缓存；也不能把缩略图和应用图标混成一个元素，缩略图来自窗口 surface，
  应用图标来自文件缓存，生命周期不同。
- 实施：切换器元素顺序为“窗口缩略图、应用图标覆盖层、egui 卡片”，合成时
  缩略图在底层、图标覆盖首字母占位、卡片选中框仍在最上层。标题栏也接同一
  helper，desktop `Icon=` 优先于首字母。
- 验证：`switcher_icon_rect_is_shared_by_painting_and_the_bridge` 断言 UI 和
  bridge 共用 44×44 矩形；标题栏新增 `title_bar_icon_dest` 的窗口缩放几何
  测试。
- 合理性评估：F-028 要求的是“应用图标”，desktop 路径已满足；xdg-toplevel
  icon 是窗口身份的首选来源，仍按 F-027 的剩余项跟踪。

- 位置：`crates/nekoland-ui/src/switcher.rs:59-145`、`crates/nekoland/src/bridge/switcher.rs:144-204`、`crates/nekoland-shell/src/switcher.rs:1-119`、`docs/spec/07-ui.md` §11（505-507 行）。
- 现象：spec 11 要求每张卡片是“缩略图、应用图标和标题”；`paint_switcher` 只画卡片底色、首字母色块、首字母文字和标题。`bridge/switcher.rs` 只把整张 egui surface 合成成一个 `TextureRenderElement`，没有像 `window_list` 那样叠加 `RescaleRenderElement` 缩略图；`SwitcherEntry` 只有 window/title/app_id，没有纹理或缩略图矩形。
- 影响：press-and-hold 切换器显示的是首字母占位图，不是真实窗口预览；和窗口列表/Launchpad 的应用识别不一致，违反 spec 07 §11 的每卡三元素。属于视觉/功能缺口，不会崩溃。
- 建议：按窗口列表的现有路径——shell 在 `Stage.recents` 基础上提供每张卡片的缩略图矩形（或窗口 surface handle），bridge 用 `RescaleRenderElement` 合成窗口纹理；egui 只画卡片框、选中描边、应用图标和标题。若应用图标也缺，则 `SwitcherEntry` 增加 icon source/path，由 `paint_switcher` 画。补一个三窗口 MRU 截图和“选中第二张卡片”的焦点/图标断言。
- 核实：`CONFIRMED`（verify_f028_switcher，严重度中）。spec 07 §11/§2.2 要求缩略图、应用图标、标题，且缩略图由 `RescaleRenderElement` 合成；`SwitcherEntry` 只有 window/title/app_id（`nekoland-ui/src/switcher.rs:11`），`paint_switcher` 只画 44×44 `surface_3` 色块 + 首字母 + 标题。`bridge/switcher.rs:36-57` 只从 `recents` 取标题/app_id，`:183-208` 只合成一个 egui surface；窗口列表则有 `window_previews`（`window_list.rs:118-121`、`:247-343`）。`Stage.recents`/`RecentItem` 只存 Entity，无缩略图几何。属 spec 未实现，不是 egui 单独漏画；窗口切换本身可用，但无法用缩略图辨认窗口。
- 附带发现（另立 F-030）：切换器候选数用 `recents.len()`（`policy/key.rs:151-155`、`policy/ingest.rs:905`），而 bridge 对分屏 `RecentItem` 用 `flat_map` 展开成两个窗口（`bridge/switcher.rs:36-39`）。分屏时“两组、两张卡片”的选中索引会错位；不要并入 F-028。

### F-029：`UiRenderCache` 的图片缓存只增不淘汰，`last_used` 只写不读，违背 04 §10 的缓存上限

- 位置：`crates/nekoland/src/bridge/mod.rs:207-271`、`crates/nekoland/src/bridge/render.rs:251-282`、`crates/nekoland/src/bridge/launchpad.rs:282-365`。
- 现象：`UiRenderCache` 以 `(PathBuf, width, height)` 为 key 保存 `CachedImage`，`accept_image` 插入时 `last_used = 0`，`cached_image_texture`/`launchpad_icon_element` 每次命中只更新 `last_used`；全仓库没有按 `last_used` 排序、`retain`、`remove` 或读取 `icon_cache_mb` 的淘汰逻辑。`icon_bytes` 只在 IPC `ui_cache` 统计里被读，不触发回收；`image_luma` 也按 PathBuf 永久保存。窗口列表/切换器/Launchpad 的图标路径会为不同 path 或 `(width,height)` 生成新条目；窗口关闭、Launchpad 切换分辨率或主题不清理。spec 04 §10 行 173 的 16 MB LRU 明确针对“图标纹理缓存（系统/应用图标）”；壁纸/模糊壁纸在行 174 是独立生命周期：壁纸或输出尺寸变化时释放。`UiRenderCache` 把壁纸与图标混在同一张无淘汰 map，所以两条规则都没执行。
- 影响：真实长期驻留的是 GPU `GlesTexture` 和 `(path,width,height)` key，不是 `rgba`。`rgba` 在首次 `import_memory` 时被 `rgba.take()` 移入函数局部，正常路径导入后即 drop；`icon_bytes` 无论纹理是否已导入都按 `width*height*4` 统计，混淆了 CPU/GPU 占用。若 `import_memory` 失败，`rgba` 已被 take、`texture` 仍为 `None`，后续调用永不重试，导致该 key 永久无法渲染。`image_luma` 每路径只占几字节，是不受控 key 增长但 RSS 影响小。窗口/Launchpad/壁纸切换不回收旧 key 时，会随内容/几何变化增长；当前小规模测试下不可测，属结构性缺陷，不是日常可测泄漏。与 F-013 的 per-surface offscreen texture 不同，这是共享图片缓存；与 F-004 的“Launchpad 请求整格 rect”不同，后者只是放大单 key 尺寸。严重度中。
- 建议：在 `UiRenderCache` 中引入“resident texture bytes”并按 `last_used` 在成功渲染后做 LRU（只对图标/系统图标；壁纸按独立生命周期清理），读取并校验 `icon_cache_mb`（明确 0 的语义）；在窗口/Launchpad/壁纸路径/输出尺寸变化时移除不可达 key，`image_luma` 与图像 key 联动。`rgba` 只在导入成功前暂存；导入失败要么保留可重试数据、要么标记失败，不能静默 strand。IPC `ui_cache` 增加 `texture_bytes`/`pending_bytes`/条目数，并在测试中断言上限。
- 核实：`PARTIALLY-CONFIRMED`（verify_f029_image_cache，严重度中）。“无 LRU/不读 `icon_cache_mb`”确认：`accept_image` 只插入（`mod.rs:225-241`），`render.rs:259-281`、`launchpad.rs:286-314` 只 lookup/重新插入，`last_used` 只写不读，`icon_bytes` 只用于 `bridge/ipc.rs:787-791`，`icon_cache_mb` 定义在 `nekoland-config/src/lib.rs:528/538` 但无人读取。`rgba` 正常路径在首次导入后释放（`rgba.take()`），不是长期备份；原写法需修正。真实驻留是 GPU 纹理和 key；`image_luma` 无上限但字节很小。spec 04 §10 的 16 MB 只约束图标/系统图标，壁纸是独立生命周期；当前同一 map 两者都没管理。窗口/输出移除只清 `UiSurface`（`ui_runtime.rs:584-596`），不清图片缓存。无 `cleanup_texture_cache()`，尽管 `docs/spec/04-render.md:178` 要求渲染后清理。导入失败路径会把 `rgba` take 掉且永不重试，属独立失败模式 bug。结论：结构性确认，当前未测到增长；严重度中。

#### 2026-12-09 第五轮：缓存预算和失败路径闭合

- 方案：`UiRenderCache` 按 `last_used` 做 LRU，只统计非壁纸 key；壁纸在路径
  变化时清理旧纹理和 luma；启动和 `ReloadConfig` 都应用
  `debug.icon_cache_mb` 并立即 trim。
- 方案审查：不能在 loader 解码失败时只丢弃事件，否则 `pending_images` 永远
  不会清除，下一次重绘也不会重试；也不能在 GPU `import_memory` 失败时丢掉
  RGBA，否则该 key 永久空白。两种失败必须分开处理。
- 实施：loader 新增 `ImageFailed { path, requested }`；`reject_image` 清
  pending 并保留后续重试机会。`cached_image_texture`/共享 `icon_element` 在
  GPU 导入失败时保留 `rgba`，成功后清空。`start_services` 在 loader 启动前
  应用配置预算；`reload_config` set + trim。
- 验证：新增 `a_failed_decode_can_be_requested_again`、
  `a_new_wallpaper_replaces_the_old_wallpaper_lifetime`、LRU/预算测试；
  `cargo test -p nekoland --lib` 通过。
- 合理性评估：F-029 的“无 LRU/不读配置/导入失败 strand”三项均已消除；
  窗口关闭时仍依赖 LRU 而不是主动逐窗口回收，避免把共享图标按窗口误删。

### F-027：标题栏未绘制应用图标，也没有接入 xdg-toplevel-icon 优先路径

#### 2026-12-09 第三轮：desktop icon 来源已接，真实图标绘制仍未完成

- 方案：`TitleBarView` 增加 `icon` 并纳入 Hash；bridge 优先取
  `AppInfo.icon`，再回退到 `AppList.icon_path(app_id)`。UI 用 18×18 的固定
  图标槽位，本轮不改变标题栏高度。
- 方案审查：只加字段不纳入 Hash 会让图标变化不触发重画；只接 `AppInfo` 又
  会漏掉 desktop 文件的 `Icon=` 路径。两项都在方案里补齐。xdg-toplevel-icon
  的 buffer 解码涉及纹理生命周期，和 F-029 的图片缓存设计重叠，不能在本轮
  直接用一条路径替换。
- 实施：`TitleBarView`、`bridge/title_bar.rs` 和 `paint_title_bar` 的字段/
  Hash/布局已接入；UI 绘制仍是首字母色块。
- 验证：现有标题栏集成测试和截图（`title-bar-pointer.png`、
  `title-bar-fractional-scale.png`）确认布局/缩放正常，但没有真实图标像素
  断言；因此不能把 F-027 标成完成。
- 合理性评估：来源和重画条件已正确，剩余是“如何把桌面图标或
  xdg-toplevel-icon 解码成纹理并叠加到标题栏”。这需要和 F-029 的缓存/失败
  路径一起设计，避免第二个图标纹理生命周期。

#### 2026-12-09 第五轮：desktop 图标真正合成，xdg buffer 仍是剩余项

- 方案：新增 `TitleBarView.icon_path`，`TitleBarFrame` 携带图标路径和
  `title_bar_icon_rect` 给出的 18×18 局部矩形；`push_scene_windows` 在窗口
  `visual.scale` 下把局部矩形绕窗口中心变换成屏幕矩形，交给共享
  `bridge/icon.rs` 合成。合成顺序是图标覆盖层在标题栏纹理之前（反转后绘制在
  标题栏之上）。
- 方案审查：不能只把图标画进 egui 纹理，因为图标来自 loader 线程和共享缓存；
  也不能用屏幕坐标固定不动，窗口缩放/最大化动画时图标必须跟标题栏一起缩放。
  `title_bar_icon_dest` 的几何因此单独有单元测试。
- 实施：`TitleBarView` 增加 `icon_path` 并纳入 Hash；bridge 从 `AppList`
  解析 desktop `Icon=`；Launchpad/切换器/标题栏共用 `bridge/icon.rs`。
- 验证：`title_bar_icon_scales_around_the_window_center` 与
  `title_bar_hit_slots_and_icon_stay_inside_the_surface` 通过；UI/shell
  全量单测通过。
- 合理性评估：desktop `Icon=` 路径已从“首字母占位”变成真实纹理覆盖层；
  仍缺 xdg-toplevel-icon 的 SHM buffer 解码与优先级，因此 F-027 继续保持
  部分修，不把 desktop 回退冒充完整实现。

#### 2026-12-09 第六轮：xdg 像素 buffer 接入并闭合

- 方案：`set_icon` 记录待更新实体，toplevel commit 后读取 current 状态；SHM
  像素安全复制后转 RGBA，限制 `256×256`，选择最大 square buffer；窗口图标
  存入 bin 侧 `Handles::window_icons`，标题栏/切换器优先合成，desktop
  `Icon=` 仅在无像素时回退。
- 方案审查：协议要求 double-buffering，不能在 pending 请求时提前显示；清除
  图标时必须同时清 `AppInfo.icon`，否则会继续显示旧名字对应的 desktop 图标。
  客户端共享内存不能直接做 slice；纹理覆盖层还必须在标题栏纹理之上。
- 实施：`protocols.rs` 新增四种 SHM 格式转换和尺寸/stride 校验；
  `runtime::after_commit` 应用 current 状态；`Shell::sync_window` 用
  `Option<Option<String>>` 区分保留/清除/设置；`bridge/render.rs` 修正
  title/icon 合成顺序；cache 增加 icon-name 路径缓存，loader 线程调用
  `apps::find_icon` 解析未出现在已扫描应用列表里的主题图标名。
- 验证：新增真实 Wayland 测试客户端路径
  `xdg_toplevel_icon_is_composited_into_the_title_bar` 和
  `xdg_toplevel_icon_name_resolves_through_the_icon_theme`；截图
  `target/test-artifacts/xdg-toplevel-icon.png` 中 64×64 粉色 buffer 出现在
  标题栏 18×18 图标槽，`xdg-toplevel-icon-name.png` 验证 name-only 主题查找。
  格式转换、短 stride、unsupported format、icon-name 正负缓存和 icon
  set/clear 均有单测；全量 workspace 测试、clippy、fmt 通过。
- 合理性评估：xdg 像素优先、name-only 主题解析、desktop 回退、清除语义和
  double-buffering 一致；F-027 闭合。

- 位置：`crates/nekoland-ui/src/title_bar.rs:9-16`、`:30-120`、`crates/nekoland/src/bridge/title_bar.rs:142-150`、`crates/nekoland-shell/src/ui/metrics.rs:17-40`。
- 现象：`TitleBarView` 只有 window/width/height/title/focused/maximized，`paint_title_bar` 只画标题文字，没有应用图标纹理/Image；`bridge/title_bar.rs` 构造 View 时只取 `AppInfo.title`。spec 07 §3.2（279/284 行）明确“左边是应用图标和标题”，View 也应包含图标。全仓库 `icon_path` 只在 Launchpad（`bridge/launchpad.rs:254-258`）、IPC dump（`bridge/ipc.rs:682`）和 `apps.rs:189` 使用，标题栏/窗口列表/切换器/`render.rs` 都没有消费；`render.rs:452-463` 只把标题栏纹理整体贴到窗口上，没有单独叠加图标。另有 spec 07 §2.6（201 行）要求窗口图标优先用 xdg-toplevel-icon，03 §1（34 行）把该协议列为标题栏/窗口列表/切换器使用；当前 `XdgToplevelIconHandler` 为空（`protocols.rs:539`），`ToplevelIconCachedState` 数据没有进入 shell 或 View。
- 影响：标题栏视觉缺图标，和窗口列表/Launchpad 的应用身份不一致；xdg-toplevel-icon 优先路径完全未接，desktop `Icon=` 也没有进入标题栏。属于 spec 未实现的功能缺口，不是“视觉稿差异”；严重度中高（视觉身份缺失，且依赖图标协议/布局）。
- 建议：从 `AppEntry`/xdg-toplevel-icon 建立窗口图标来源，`TitleBarView` 增加 `icon` 字段（不要假定 `AppInfo` 有 icon/icon_path——它目前只有 app_id/title），UI 按当前 density 画图标并保留文字；`TitleBarView::Hash` 必须包含图标状态，否则只补绘制会导致图标变化不触发重画。补“有 desktop 图标 / xdg-toplevel-icon 优先 / 无图标布局正常 / 图标变化重画且拖动动画期间不重画”的测试。
- 核实：`CONFIRMED`（verify_f027_titlebar）。spec 07 §3.2/§2.6 与 03 §1 明确要求；代码中 `TitleBarView` 无图标字段、`paint_title_bar` 无图标绘制、`bridge/title_bar.rs` 不取图标，`icon_path` 的消费点只有 Launchpad/dump/apps。xdg-toplevel-icon handler 为空，优先路径未接。严重度中高。

### F-027b：标题栏按钮判定区在 UI 和 shell 两层都只有视觉尺寸 24/32，不是 spec 的 32/44

#### 2026-12-09 复审：规格冲突，先不要改代码

- 重新定性：**这是 spec 自身的几何矛盾，不是单纯实现漏改**。同一份 §2.4 同时写：
  - 常驻元素（含窗口标题栏）在有触摸屏的输出上一律用宽松尺寸；
  - 窗口标题栏高度宽松 40；
  - 标题栏按钮判定区宽松 44。
  40 px 高的表面装不下 44 px 高的判定区，而且上下各扩 2 px 会越过标题栏进入
  客户端内容或窗口上方。无论 UI 怎么把 `interact` 矩形放大，egui 都会把命中
  rect 与 `clip_rect` 相交。
- 设计稿证据：`Win.dc.html` 的标题栏高宽松 40、按钮视觉 32；设计稿没有给出
  44 px 判定区图形，也没有说明判定区可以越过标题栏边界。`07 §2.4` 的
  “32（44）”更像“视觉 32 / 判定 44”的意图，但与 40 px 标题栏高度冲突。
- 可能方案：
  1. 标题栏高度改为 `max(规定高度, 按钮判定区)`，即宽松 44，视觉按钮仍 32；
     代价是标题栏比设计稿高 4 px，窗口客户区少 4 px。
  2. 保持标题栏 40，按钮判定区限制为 40（或 32），把 44 只用于顶栏等更高的
     常驻元素；需要改 §2.4 的表格。
  3. 允许判定区越过标题栏下沿 4 px，由 shell 归属与 UI 命中共同接受这个
     “溢出带”；代价是标题栏下方 4 px 的客户端内容可能被按钮抢走，语义危险。
- 方案审查：方案 3 会制造新的命中冲突（客户端内容顶边 4 px 不可用）；方案 2
  违反“常驻元素判定区按手指尺寸”的明确要求；方案 1 最符合“判定区优先”，但
  必须同步改设计稿和窗口布局。**需要先改 spec 并由用户确认**，不能先改代码。
- 当前处置：撤回 `UiMetrics.title_bar_button_hit` 和 UI/shell 的标题栏扩展
  判定区改动，保留原有 24/32 视觉与判定一致的行为；在 §3.0 把 F-027b 标为
  `规格冲突，暂停`。补 spec 时明确标题栏高度是否取判定区下界，以及是否允许
  判定区越过表面。
- 合理性评估：在 spec 未定之前继续硬扩命中区，会把“标题栏下方 4 px 归谁”
  固化成隐式规则，后续很难改；暂停是正确选择。

#### 2026-12-09 第二轮：仍待 spec 决策

- 当前代码保留 `title_bar_height`（32/40）和视觉按钮 24/32，未把判定区扩到
  44；shell 的 `title_bar_owner` 与 UI 的 `interact` 继续使用同一视觉矩形。
- 需要用户三选一：
  1. 标题栏高度改为 44，视觉按钮仍 24/32；
  2. 保持标题栏 40，判定区上限改为 40，并修改 §2.4；
  3. 允许判定区溢出 4 px，但必须定义这 4 px 归标题栏还是客户端。
- 未确认前不改 spec、不改代码；本项不计入“已修完”。

#### 2026-12-09 第五轮：按“水平 44、垂直不越标题栏”解决

- 重定性：§2.4 的 “32（44）” 在 40 px 标题栏上只有一种不制造新命中冲突的
  读法：44 是水平判定宽度，垂直判定区最多到标题栏下沿。把 44 当正方形会
  要么把标题栏改高，要么让按钮抢走客户区顶部 4 px；两者都不如水平扩展稳妥。
- 方案：shell 新增 `title_bar_button_rects`，输出两套矩形：
  `close_visual`/`maximize_visual` 保持 24/32 视觉，`close_hit`/`maximize_hit`
  为紧凑 32×32、宽松 44×40。shell 的 `title_bar_owner` 和 UI 的 `ui.interact`
  都只读这一份函数；`Widget.rect` 仍登记视觉矩形，dump/测试中心点击不变。
- 方案审查：两个 44 宽命中槽各占右边缘 44 px，视觉按钮在槽内居中；不再保留
  “视觉中心 + 4 px 间隙”的旧几何，因为两个 44 宽矩形必然重叠。命中槽不越过
  标题栏高度，因此不会和客户区抢触点。
- 实施：`nekoland-shell/src/ui.rs` 增加共享函数；`title_bar.rs` 拆分视觉/命中；
  `title_bar_owner` 改用命中槽。
- 验证：新增 shell `title_bar_buttons_accept_their_full_hit_slot`（视觉外、
  命中内仍归 `TouchOwner::Ui`，命中外归 `Stage`）和 UI
  `title_bar_buttons_click_from_the_full_hit_slot`（视觉外、命中内触发关闭）；
  `title_bar_hit_slots_and_icon_stay_inside_the_surface` 断言不越界。
- 合理性评估：在 40 px 标题栏约束下，这是可达性和不侵入客户区之间的最小改动；
  若未来 spec 明确要求 44 垂直尺寸，应同步把 `title_bar_height` 改成 44，
  而不是在 UI 里把命中区画到表面外。

- 位置：`crates/nekoland-shell/src/ui/metrics.rs:17-40`、`crates/nekoland-ui/src/title_bar.rs:78-133`、`crates/nekoland-shell/src/shell.rs:1067-1084`、`docs/spec/07-ui.md:120-121`、`:246-248`。
- 现象：spec 07 §2.4 写的是标题栏按钮“判定区”Compact 32 / Comfortable 44；`UiMetrics` 只有 `title_bar_height`（32/40）和 `control_height`（32/44），没有独立的标题栏按钮判定区字段。`title_bar.rs` 的 `button_size = (view.height - 8.0).max(16.0)` 得到 Compact 24、Comfortable 32，绘制和 `ui.interact` 共用同一个 rect。shell 的 `title_bar_owner` 又按同样的 24/32 判定触点归属，所以接近按钮但落在视觉矩形外的触点会被判成 `TouchOwner::Stage`，根本到不了标题栏 egui；即使放行，UI 的 `Widget.rect`/`widget_at` 也按视觉 rect 命中。
- 影响：触屏上关闭/最大化按钮的 32×32 判定区明显小于 spec 的 44×44，违反常驻元素“有触摸屏时判定区始终按手指尺寸”的要求；按钮中心仍可用，所以不是完全失效，但边缘点按可达性差。与 F-027 的图标缺失是不同问题：这里是可触摸性/spec 数值，修复责任在 shell metrics + UI 命中层。
- 建议：`UiMetrics` 增加独立 `title_bar_button_hit`（Compact 32 / Comfortable 44）；shell 的 `title_bar_owner` 用同一判定区，或给标题栏 surface 带扩展 hit rect（`SurfaceRuntime.hit_rect` 机制已存在但标题栏未用）；UI 用视觉 rect 绘制、用判定 rect `interact` 并登记 Widget。注意 egui `Ui::interact` 会把命中矩形与 `clip_rect` 相交（`ui.rs:944-971`），44 不能塞进 40 高表面时需先按 spec 07 §2.6 确认裁剪/表面几何，不能只在 UI 里硬扩。
- 核实：`CONFIRMED`（verify_f027_titlebar，严重度中）。Compact 视觉/判定均为 24，Comfortable 视觉/判定均为 32；spec 要求判定区 32/44。`title_bar_owner`（`shell.rs:1067-1084`）与 UI 使用同一套 24/32，形成两层都偏小。修复要同时改 shell 归属和 UI 命中，并保留层级测试；建议加 UI “判定区外 1 px 不触发/内触发正确动作”和 shell `TouchOwner` 单测。

### F-033：Launchpad 缺少触摸横向拖动翻页和图标拖到屏幕边缘翻页，背景横拖甚至会关闭 Launchpad

#### 2026-12-09 复审：只修交互语义，翻页几何按页宽而不是 24 px

- 重新定性：F-033 的行为缺陷成立：背景只有 `Sense::click()`，横拖既不翻页，
  又可能关闭；图标边缘拖只做 reorder。但原建议里的“拖动超过宽度 25% 翻页”
  是临时拍的数字，spec 09.3 只写“跟手，松手吸附到最近一页”，没有给阈值。
- 方案：把背景拖动从 `click` 改为 `click_and_drag`，记录 press origin 和累计
  位移；以页宽为吸附单位，松手后 `round(dx / page_width)` 得到页偏移，夹到
  `[0, page_count-1]`。图标拖到左右边缘时发相邻页请求并抑制本次 reorder；
  边缘阈值用 `UiMetrics` 的语义值（或设计稿的边距），不要散落 24。
- 方案审查：不能只把背景的 `Sense` 改掉就结束；必须保证“背景 click 关闭”和
  “背景拖动翻页”互斥，且图标拖动优先于背景。`drag_stopped` 那一帧 `dragged()`
  为 false，不能再用 `total_drag_delta()`；必须记录 press origin。
- 实施：当前已按 press origin 修复背景/图标两类测试；但 25% 阈值和 24 px
  边缘阈值仍是临时值，应改为从页宽和 metrics 推导后再定稿。
- 合理性评估：交互语义修复正确，几何常数还需收口。F-033 不应被当成“加一个
  背景 drag 就完成”，还要验证图标边缘翻页不会误 reorder、背景拖动不会关闭。

#### 2026-12-09 第二轮：页宽吸附与拖拽状态

- 方案：背景拖动不再用 25% 像素阈值，而是按 `round(dx / page_width)` 吸附到最近
  页；拖动超过半页才翻页，符合 spec 09.3 的“松手吸附到最近一页”。把 press
  origin 从 egui temp data 移到 `LaunchpadDrag`，由 `SurfaceRuntime` 跨帧保存，
  避免图标离开边缘后 stale `edge_id` 继续生效。图标边缘翻页仍在松手时触发相邻页
  并抑制 reorder；页码点使用受控的 `control_height` 槽位（Comfortable 44），
  不再用 18/24 的重叠点击框。
- 方案审查：没有把翻页视觉做成 UI 自己累计动画，因为 spec 把开合/跟手列为
  合成层职责；当前实现至少保证“背景横拖不关闭、图标边缘拖不 reorder、页码点
  不重叠”。`page_width` 取自当前输出宽度，不引入新的魔数。
- 实施：`theme.rs` 删除 `page_swipe_threshold`/`page_dot_pitch`；`launchpad.rs`
  用 `LaunchpadDrag.background_origin` 和页宽吸附；`ui_runtime.rs`/`ui_output.rs`
  传递 drag 状态；`bridge/launchpad.rs` 改用 `Density::resolve_popup`，并移除
  未使用的 touchscreen 变量。
- 验证：`a_background_horizontal_drag_turns_the_page_without_closing_the_launchpad`
  改为拖过整页；新增 `a_background_drag_under_half_a_page_snaps_back_without_turning`；
  已有 `dragging_an_icon_to_the_right_edge_turns_the_page_instead_of_reordering`
  与 `page_dots_have_full_touch_targets_without_overlap` 均通过。
- 合理性评估：翻页判定现在是页宽语义而非百分比魔数，拖拽状态也不依赖 egui
  temp data。残余是“拖动过程中网格跟手位移”还未实现；spec 09.3 要求跟手，
  但这会引入跨帧页面偏移和动画状态，需单独立项，不能只凭一个常量补上。

#### 2026-12-09 第三轮：跟手位移仍是残余，不能标为完全修复

- 方案：保留页宽吸附和跨帧 `LaunchpadDrag`；跟手位移需要把背景拖动量作为
  合成层的页面偏移，不能只在松手时计算目标页。当前方案的边界是“松手吸附
  正确、过程中网格不动”。
- 方案审查：如果继续在 egui 绘制函数里累计偏移，会与 `SetLaunchpadPage` 的
  shell 真源形成两套页码状态；如果直接在 bridge 改图标层位置，又需要和
  `UiScale`/`UiOpacity` 的合成顺序统一。spec 09.3 的关键是“跟手”，不是再
  加一个阈值。
- 实施：本轮没有加入网格跟手位移，只保留松手吸附和边缘翻页。
- 验证：背景横拖超过半页、短拖回弹、图标边缘拖不 reorder 的 `run_ui` 测试
  通过；没有跟手像素/动画断言。
- 合理性评估：交互入口已补齐，但 spec 的“翻页跟手”仍未完成，F-033 继续
  保留为部分修。

#### 2026-12-09 第四轮：拖动跟手位移落地

- 方案：`LaunchpadDrag` 增加 `page_offset`，只保存展示用的横向位移。背景拖动时
  按 `pointer.interact_pos() - press_origin` 计算偏移，限制在 `[-width, width]`，
  首页不能向右、末页不能向左；松手时清零。网格绘制和 egui 命中矩形分离：
  `Widget.rect`/`interact` 始终使用提交页的几何，视觉 cell/icon 使用
  `committed_cell.translate(page_offset)`。
- 方案审查：不能把偏移写进 `LaunchpadState` 或 shell 的 `page`：前者会让
  View hash 每帧变化并触发无输入重画，后者会与 `SetLaunchpadPage` 的提交语义
  混在一起。也不在 bridge 只移动纹理而不移动图标层，否则拖动时会出现
  “网格动、应用图标不动”的双层错位。偏移只存在于 SurfaceRuntime 的
  `LaunchpadDrag`，松手那一帧清零，不形成第二份页码状态。
- 实施：`LaunchpadDrag` 增加 `page_offset`；`paint_launchpad` 让 visual
  `cell`/`icon` 跟随偏移，命中仍用提交页 `committed_cell`；松手时清零。
- 验证：新增 `a_background_drag_tracks_the_finger_and_clears_the_offset_on_release`，
  断言拖动帧的网格位移等于指针位移、松手后的 offset 为 0；背景横拖翻页、短拖
  回弹、图标边缘拖不 reorder、页码槽不重叠的既有测试全部通过。
- 合理性评估：拖动期间是“视觉跟手、命中提交页”，松手后才提交新页。这符合
  “手指拖动期间不要因为命中区移动而丢失当前拖动”的要求，也不会引入额外
  的 shell 写状态或 egui 重画。F-033 的行为项可以标为完成。

#### 2026-12-09 第五轮：登记几何修正

- 复核发现第四轮只改了 `interact`，`Widget.rect` 仍跟着 `cell` 位移，和文档
  不一致；dump/测试几何在拖动帧会漂移。
- 实施：`Widget.rect = committed_cell`，`icon_rect = icon`（视觉跟手）。
  bridge 图标覆盖层继续使用 `icon_rect`，所以视觉仍然跟手。
- 验证：`a_background_drag_tracks_the_finger_and_clears_the_offset_on_release`
  同时断言视觉位移、提交页 rect 不动、松手归零。
- 合理性评估：F-033 的真实输入、视觉跟手和登记几何三者现在语义一致；
  图标拖到边缘仍在松手时提交相邻页，不制造第二套页码状态。

- 位置：`crates/nekoland-ui/src/launchpad.rs:57`、`:182-186`、`:251-267`、`:276-289`、`:300-326`、`crates/nekoland/src/bridge/ui_surface.rs:88-115`、`crates/nekoland-shell/src/shell.rs:643-645`、`:1008-1024`。
- 现象：spec 07 §9.3 要求“触摸横向拖动”和“按住图标拖到屏幕左右边缘会翻页”（`docs/spec/07-ui.md:461`、`:465`）。当前整个 Launchpad 背景只注册 `Sense::click()`（`launchpad.rs:57`），egui 0.37 的 click-only 命中不返回 drag（`hit_test.rs:343-360`），背景横拖不会产生翻页；更糟的是按下后移动超过 `max_click_dist=6` 就不再算 click（`input_state/mod.rs:114-115`、`:1150-1152`、`:1192`），通常既不会翻页，也不会触发背景 click 关闭，只有松手回到起点 6 px 内才会关闭 Launchpad。app cell 有 `Sense::click_and_drag()`（`launchpad.rs:182-186`），确实吃下拖拽，但 `drag_stopped` 只做当前页 `grid_index_at` 重排（`:251-267`）；边缘 `x < 24` / `x > width-24` 返回 `None`，不会发 `ReorderLaunchpadApp`，拖拽过程中也没有边缘停留计时、页码切换或页面进度。当前翻页入口只有滚轮（`:282-289`）、左右方向键（`:276-281`）和页码圆点（`:300-326`）；四指横滑是 spec 明确要求不做（`07-ui.md:468`），`gesture.rs:398-407` 在 Launchpad 打开时直接 `Cancel`，不是兜底。shell 侧也没有单指横拖兜底：Launchpad 打开时触摸所有权先给 `TouchOwner::Ui(entity)`（`shell.rs:643-645`、`:1008-1024`），后续 move/up 沿用原 owner（`bridge/touch.rs:438-442`、`:494-497`），事件全部进 egui。
- 影响：spec 的两个明确触摸翻页入口都缺失。用户横向滑动整页时没有跟手翻页；拖动图标到边缘想翻页也不会翻；背景横拖还可能被误判为“点空白关闭”或什么都不发生。平板上这是明显的 Launchpad 导航缺陷。
- 建议：在 `paint_launchpad` 增加覆盖全面板的独立 drag 区域，记录按下位置和页面起始偏移，用 `total_drag_delta()` 累积页面偏移并按宽度吸附到最近页，松手发 `SetLaunchpadPage`；背景 click 关闭只在“未拖动”的 click 上执行。app cell 在 `drag_stopped` 前检查左右边缘阈值，进入时请求相邻页并抑制本次 `ReorderLaunchpadApp`；跨页后把图标落到新页位置。补 UI 测试：背景横拖超过 6 px 发翻页且不关闭；图标拖到 `x < 24` / `x > width-24` 不发 reorder 且发翻页；四指横向仍 `Cancel`。
- 核实：`CONFIRMED`（verify_f033_launchpad_paging，严重度高）。

### F-032：顶栏未实现刘海避让、左侧菜单宽度收纳、应用名截断，时钟也不是等宽数字

#### 2026-12-09 第四轮：应用名单行截断与时钟固定槽位

- 方案：先计算右侧状态组的起点，再用 `TextWrapping::truncate_at_width` 布局
  应用名；把“文字最大宽度”和“菜单 rect 最大宽度”分开，避免 18 px 点击留白
  又把 rect 推过右侧。
- 方案审查：`Painter::layout` 是换行布局，不能冒充单行省略；只限制
  `layout` 的 wrap 宽度而不先算右组起点，仍会被后画的状态项覆盖。左侧“窗口”
  菜单也要用同一个右边界夹住。
- 实施：`paint_top_bar` 先算 clock/CC/battery/wifi/IME/OSK 的起点，再绘制
  应用名和窗口菜单；`Widget` 仍按实际可见 rect 登记。
- 验证：新增 640/800 宽长名称测试，断言应用菜单/窗口菜单不超过右侧状态组；
  `top_bar_rasterizes_at_output_scale` 和实际 `top-bar-scale.png` 通过。
- 合理性评估：窄屏碰撞子项已修；刘海、左侧收纳仍未实现，等宽时钟只做到
  固定槽位，F-032 仍为部分修。

#### 2026-12-09 第四轮补充：时钟宽度不随分钟变化

- 方案：在布局右侧状态组时，先算一个固定槽位，宽度取 `00:00` 自然宽度和
  当前时钟自然宽度的最大值；时钟右对齐，槽位左缘因此不随分钟变化而漂移。
  不是接入 OpenType `tnum`，而是在 epaint 0.37 没有 `TextFormat` feature
  开关时保持宽度稳定的最小实现。第五轮修正：不要按“每位最宽数字 × 全字符串
  字符数”估算，空格、冒号和汉字不是数字宽，会无条件把状态组向左推。
- 方案审查：只把时钟字体改成 `Monospace` 不够：`FontSet` 的 Monospace 仍指向
  同一组 proportional 字体，而且 CJK 日期字符不属于等宽数字；只在当前日期
  字符串上测宽，`14:11` 和 `14:44` 仍会不同宽。固定槽位是正确的最小边界。
- 实施：`paint_top_bar` 计算 `clock_slot_width` 后用固定宽度 `clock_rect`，
  时钟右对齐；应用名/窗口菜单的右边界继续使用同一个右组起点。
- 验证：新增 `clock_slot_keeps_the_same_width_and_left_edge_across_digit_changes`，
  断言 `14:11`/`14:44` 的时钟 rect 宽度、左缘、右缘完全一致；完整 UI 测试通过。
- 合理性评估：时钟不再因为分钟变化推动右侧状态组；但这不是真正的 tabular
  figures。spec 07 §2.5 的“等宽数字”若按字体特性严格验收，仍需在字体链里
  选带 `tnum` 的字体或给 epaint 打补丁；当前实现只解决布局抖动。

- 位置：`crates/nekoland-config/src/lib.rs:71-78`、`crates/nekoland-ui/src/lib.rs:132-135`、`:190-247`、`:249-280`、`:488-490`、`crates/nekoland-shell/src/ui/menu.rs:322-339`、`crates/nekoland-shell/src/ui.rs:858-865`、`:976-991`、`crates/nekoland/src/bridge/top_bar.rs:132-134`、`crates/nekoland-shell/src/policy/layout.rs:424-448`、`docs/spec/07-ui.md:185`、`:246`、`:279`、`:342-344`、`docs/spec/10-config-ipc.md:17`。
- 现象与证据（4 个子断言全部 `CONFIRMED`，verify_f032_topbar_spec）：
  1. **刘海避让缺失**：`OutputSettings` 只有 `scale/transform/mode/position` 且 `deny_unknown_fields`（`config/lib.rs:71-78`），`rg notch crates` 零命中；`top_bar_height` 只按 density 返回高度（`ui/lib.rs:132-135`），shell 顶栏矩形（`shell/src/ui.rs:976-991`）和工作区（`policy/layout.rs:424-448`）都只减 bar height。spec 10 §1 要求 `notch = [x,y,宽,高]` 物理像素，07 §4 要求顶栏高度取 `max(刘海高度, §2.4 高度)` 并让左右内容避开。当前平台不可达，`docs/plan.md:628` 已明确推迟到 Asahi 支持 MacBook Air 之后；按 spec 验收则为中。
  2. **左侧菜单不按宽度收纳**：`paint_top_bar` 只在 `app_name.is_some()` 时无条件画应用菜单和“窗口”（`ui/lib.rs:190-247`）；`menu_order` 只按 app/IME/battery 可用性决定顺序（`shell/src/ui/menu.rs:322-339`），系统菜单固定行，未接收被收起项。spec 07:344 要求“左侧放不下时，从右往左把菜单收进系统菜单”，无兜底。
  3. **应用名不截断、与右侧碰撞**：应用名用 `layout_no_wrap` 取自然宽度加 18 px，不设上限（`ui/lib.rs:190-192`）；右侧从 `full.right()-8` 起并在左侧之后绘制（`:249-280`），后画的右侧覆盖左侧。headless 实测 640×480 Comfortable：普通名 “Visual Studio Code” 时“窗口”菜单 `205.4..253.4` 与 OSK 图标 `245.1..283.1` 已重叠 8.3 px；长名 “A very long application name with many words” 的应用菜单到 401.4，右组从 245.1 起，重叠约 4689 px²；800 宽竖屏上 `"SuperLongApplicationNameThatKeepsGoingAndGoing"` 左组到 460.7、右组从 405.1 起，gap=-55.6。`Widget` 矩形确实相交，右侧因后注册/后绘制在视觉与 `widget_at` 上都优先。1333 宽下同一长名仍有余量，但名称没有上界，更长名称仍可触发；窄屏/竖屏可达 P1。
  4. **时钟非等宽数字**：时钟用 `regular_font`=`FontFamily::Proportional`（`ui/lib.rs:250`、`:488-490`），矩形宽度取 galley 宽度加 18（`:251-254`）；spec 07:185 要求“常规，等宽数字”。epaint 0.37 的 `TextFormat` 没有 OpenType feature 字段，`shape_text` 固定 `ShapeOptions::new()`（`epaint/src/text/text_layout.rs:1605`），`FontTweak::coords` 只能改变量轴；`FontSet` 的 `Monospace` 也指向同一组 proportional 字体（`theme.rs:225-229`）。实测 Comfortable：`14:11` 宽 143.2/左缘 648.8，`14:44` 宽 150.3/左缘 641.7，`12月10日` 宽 155.8/左缘 636.2；分钟/日期变化会带动宽度和右组起点漂移。现有测试只验证文字更新和 Clock timer，不查宽度稳定（`tests/m5.rs:1581-1639`）。
- 影响：刘海机型上顶栏内容会被摄像头区域遮挡；窄屏/竖屏时长应用名会和右侧状态项重叠，右侧后画会盖住应用名/窗口菜单，点击也可能落到右侧；时钟分钟变化产生布局抖动。平板竖屏和 640–800 宽窗口是现实可达场景，不应只当设计稿差异。
- 建议：刘海按 plan 单独立项，在 `OutputSettings` 增加物理 `notch` 并校验，按输出 scale/transform 转逻辑矩形，shell 计算 `effective_bar_height = max(bar height, notch 下缘)`，给顶栏左右内容提供 notch 禁入区间，工作区同步使用；左侧收纳让 UI 测量左右组宽度回报 shell，由 shell 从右往左收起 `Window`、`App` 并加入系统菜单模型；应用名用 `TextWrapping::truncate_at_width`（单行、可断词、省略号）限制到右组起点，先定右组起点再画左侧，`Widget.rect` 同步缩短；时钟使用真正带 tabular figures 的字体族（如单独 `FontFamily::Name("clock")` 字体文件），或给 epaint 补 OpenType `tnum`，只改 `Monospace` 不够；至少先按最大数字宽度预留固定槽并右对齐。补 640/800 宽长名不重叠、`14:11`/`14:44`/`12月10日` 同宽且左缘稳定、刘海矩形避让的测试。
- 核实：`CONFIRMED`（verify_f032_topbar_spec，整体严重度中；#2/#3 在窄屏可升 P1）。

### F-034：窗口列表在 Overview 下整块归 `Stage`，UI 里的卡片/关闭按钮收不到 egui 事件

- 位置：`crates/nekoland-shell/src/shell.rs:652`、`:725`、`:899-930`、`crates/nekoland-ui/src/window_list.rs:96-160`、`docs/spec/07-ui.md:488-499`。
- 现象：窗口列表正常打开即 `StageMode::Overview`。`touch_owner`/`pointer_owner` 在 `touch_on_ui_surface` 之前就 `if stage_is_overview(world, output) { return TouchOwner::Stage; }`（`shell.rs:652`、`:725`），而 `touch_on_ui_surface` 才负责返回 `TouchOwner::Ui(entity)`（`:899-930`）。因此 WindowList surface 内的卡片点击、关闭按钮、空态“打开 Launchpad”按钮都不会进入 egui；触摸关闭实际靠 shell 缩略图上滑手势，鼠标指针也归 Stage。UI 仍为卡片和 × 调用 `ui.interact` 并登记 Widget，但这些是死控件。
- 影响：窗口列表的 × 在触摸和鼠标下都点不到；点击卡片不能按 UI 的 `OpenWindow` 路径切换，只能依赖 shell 的缩略图手势。用户看到按钮但按不动，属于可交互性缺陷，且不能被 F-031 的“触摸目标偏小”掩盖。空态按钮同样不可达（若 Overview 无窗口）。
- 建议：明确窗口列表的交互归属。若卡片/× 要由 egui 处理，`touch_owner`/`pointer_owner` 应在 Overview 下先检查 WindowList surface（并排除缩略图拖动区域或让 shell 手势优先判定边缘滑动），再返回 `Stage`；否则删除 UI 里的 ×/卡片 `interact` 和 Widget 登记，避免假控件，并在 UI 只画视觉。补“Overview 下点击窗口列表 × 发 `CloseWindow`”“点击卡片发 `OpenWindow`”“上滑仍关闭窗口列表”的集成测试。
- 核实：`CONFIRMED`（verify_f034_window_list_events，严重度中高）。`WindowListState::set_progress` 打开时同步 `open = progress >= 0.5`（`components.rs:362-366`），所有生产打开路径都经 `StageCmd::ShowOverview` 同时进入 Overview 和 `release_progress(1.0)`（`policy/stage.rs:197-201`）。`touch_owner` 在 `shell.rs:652-654`、`pointer_owner` 在 `:725-727` 先于 `touch_on_ui_surface`（`:655-657`、`:728-730`，定义 `:899-930`）返回 `Stage`；`stage_is_overview` 定义 `:1026-1030`。触摸 Stage 走 `send_owned_touch`（`bridge/touch.rs:260-261`、`:296-300`），鼠标走 `send_pointer_button_action` 而非 `ui_pointer_button`（`bridge/input.rs:667-687`），所以卡片、×、空态按钮全部收不到 egui。× 完全无效：按在缩略图内会被 shell `Thumbnail` 手势接管（`policy/input.rs:266-269`、`:329-343`、`:412-421`），短点按 `distance <= 10` 处理为 `OpenFromOverview`（`:1296-1300`），不是关闭；上滑关闭窗口仍可用（`:1290-1295`）。键盘 Esc 是唯一仍走 egui 的关闭入口（`shell.rs:759-765`、`:826-832`、`window_list.rs:56-58`）。责任主要在 shell 归属顺序，UI 暴露了不可达的 interact/Widget；spec 07:498、`:500`、`:543` 要求 × 常显且触摸/键鼠都能关闭，不能简单删 UI 交互。修复需在 Overview 分支前按 WindowList 子区域路由，或让 shell 手势与 egui 共享几何，并补触摸/鼠标 ×、卡片、空态按钮和上滑测试。

### F-035：Launchpad 关闭后 `progress` 可能停在 1.0，全屏表面残留并抢先命中 WindowList 输入

- 位置：`crates/nekoland-shell/src/policy/system.rs:193-220`、`:336-355`、`crates/nekoland-shell/src/animation.rs:254-283`、`crates/nekoland-shell/src/policy/ui_input.rs:1038-1087`、`crates/nekoland-shell/src/ui.rs:1104-1120`、`:1338-1412`、`crates/nekoland/src/bridge/launchpad.rs:27-35`、`crates/nekoland/src/bridge/render.rs:120-121`、`:140`、`crates/nekoland-shell/src/shell.rs:634-645`、`:716`、`:1008-1024`、`crates/nekoland-shell/src/focus.rs:82-97`。
- 现象：`set_launchpad(false)` / `close_launchpad()` 正确把 `open=false`、spring target 设为 0（`ui_input.rs:1038`、`:1080`，核心 `:1072-1074`、`:1081-1084`）；但 `drive_ui_motion` 每轮只调用一次 `motion.advance(frame_now)`（`policy/system.rs:193-220`、`:336-355`），`ProgressSpring::advance` 把 `dt` 截到 `0.1 s` 并用显式欧拉一步积分（`animation.rs:254-283`，截断 `:262`、更新 `:274-275`）。默认 `stiffness=800`、`damping_ratio=1.0` 下，`dt=100 ms` 的一步会把 1.0 拉过 0、夹到 0，下一步又从 0 弹回 1.0。manual clock 的 `adv 400/600` 只产生少量采样，因此 `progress` 可稳定停在 1.0，而不是继续衰减到 0。
- 证据：`target/ui-review/current/07-window-list.json` 的 `launchpad.open=false`、`progress=1.0`，`ui_stats.surfaces` 同时有 `WindowList` 和 `Launchpad`（rect 0,0,1333,800）；`08-osk.json` 同时有 `WindowList`、`Osk`、`Launchpad`；`09-osd.json`、`11-final.json` 在 `progress=1.0` 时 Launchpad 仍与 OSD/PowerDialog 并存。独立 manual-clock 复现：`hide; adv 16 -> 0.7952`、`adv 32 -> 0.4756`、`adv 64 -> 0.5919`（反弹）、`adv 100 -> 0.0` 且 surface 消失、`adv 188 -> 1.0` 且 surface 重现；换成一次 `adv 400` 则单步落点不同，随后 `overview; adv 600` 又回到 1.0。07/08 的截图脚本在 `launchpad hide` 后只 `adv 400`、`overview` 后只 `adv 600`（`capture-current.sh:75-88`），没有逐 16 ms 采样，放大了这个数值不稳定。
- 影响：`progress=1.0` 时 Launchpad surface 仍按 `!open && progress <= 0.0` 的条件创建和绘制（`shell/src/ui.rs:1104-1120`、`bridge/launchpad.rs:27-35`），despawn 也依赖 `desired`（`ui.rs:1338-1412`）；合成 opacity=1、scale=1（`ui.rs:231-236`）。渲染顺序是 Launchpad 先、WindowList 后、OSK 最后（`render.rs:120-121`、`:140`），所以 WindowList 的半透明背景会透出 Launchpad 图标（07 截图左上残留即此），OSK 会完全盖住它但 surface 仍在。`touch_on_launchpad` 用 `open || progress > 0.0` 判定（`shell.rs:1008-1024`，顺序 `:634-645`、`:716`），会先于 WindowList 抢走全屏内的触摸/指针；`focus.rs:82-97` 和 `shell.rs:814-816` 也把 `progress > 0` 当成内部界面占焦点。因此它既使 review 截图系统性失真，也可能在关闭动画尾巴期间抢走 WindowList 输入；正常逐帧 `dt≈16 ms` 下会衰减并 despawn，所以不是稳定 P0/P1，但属可复现的验收/交互缺陷。
- 建议：修数值积分，而不是改 `hide` 的 target：把 `dt` 限制到稳定子步（按 `stiffness/damping` 算，或固定 ≤1/120 s），大跨度拆成多个子步，或换半隐式/子步积分，避免 1→0 过冲再夹回 1。截图脚本同时改成小步推进并等待 `progress==0.0` 且 surfaces 中没有 Launchpad，再截 07/08/09/10/11。若要额外防御输入归属，可把 `progress > 0.0` 换成带 epsilon/方向判断的阈值，但根因修好后通常不需要。补 spring 大步长单测（大跨度 advance 后位置必须单调收敛到 target）和“关闭后 surface 一定消失”的集成断言。
- 核实：`PARTIALLY-CONFIRMED`（verify_f035_launchpad_progress，严重度中）。“表面残留/输入抢占”成立；“`hide` 没有释放目标”不成立，根因是 spring 单步大步长显式欧拉发散，截图脚本放大了它。07 左上残留是 WindowList 半透明背景透出的 Launchpad 图标纹理，不是 WindowList 自己画的。

### F-036：UI 触摸 Cancel 被翻译成主键释放，0.8 s 内会被 egui 当作点击

- 位置：`crates/nekoland/src/bridge/ui_surface.rs:106-114`、`crates/nekoland/src/bridge/touch.rs:341`、`:519`、`:668-690`、`:693-717`、`crates/nekoland/src/bridge/ui_input.rs:13-35`、`crates/nekoland/src/bridge/osk_bridge.rs:14`、egui `input_state/mod.rs:115`、`:1539-1555`、`:1192`、`interaction.rs:174-186`。
- 现象：`touch_event` 的 `End | Cancel` 分支都发送 `PointerButton { button: Primary, pressed: false }` 和 `PointerGone`；egui 的 `could_any_button_be_click()` 默认在按下后 0.8 s 内仍返回 true，`Released { click: Some }` 又通过 `potential_click_id` 绑定到控件。因此 third-finger takeover、设备取消、`TouchCancel`、tablet proximity out 等真实 Cancel 场景，在 0.8 s 内都会误触发一次点击。
- 证据：`cancel_ui_touches_on_output`（`touch.rs:341`）和 `cancel_touch_slot`（`:693-717`）都调用 `touch_event(..., Cancel)`；`touch_up` 的正常 `End` 在 `:519`。egui 的 `max_click_duration=0.8`（`input_state/mod.rs:115`）、`could_any_button_be_click`（`:1539-1555`）、`PointerEvent::Released` 生成 click（`:1192`）和 `interaction.rs:174-186` 的 `potential_click_id` 共同确认这一路径。现有测试 `touch.rs:879` 只测 takeover slot 集合，`m6.rs:1184` 只测 CancelOn 清触点，均未断言 Cancel 后不产生点击。
- 影响：触摸被系统/合成器取消时，控件可能仍执行一次默认动作（例如关闭/切换/启动），这是输入正确性缺陷。严重度中（P2），只在 0.8 s 内的 Cancel 命中，但取消通常发生在按下后很短时间内，实际可达。
- 长按的精确结论：spec 的 450 ms 长按路径（`Op::LongPress` → `osk_long_press`）只处理 TopBar（`osk_bridge.rs:14`），只注入 Secondary 按下/抬起 + `Touch Cancel`（`ui_input.rs:13-35`），不会二次触发同一控件的默认 Primary 点击，因为 Secondary 释放已消费 `potential_click_id`；但它把 Primary 留在按下状态直到手指抬起，会留下幽灵 `any_click`/焦点副作用。Launchpad 的 450 ms 长按描述不成立：`Op::LongPress` 不处理 Launchpad，Launchpad 右键菜单依赖 egui 0.8 s 的 `is_long_touch`/`secondary_clicked`（`launchpad.rs:248`），超过 0.8 s 才会触发。
- 建议：把 `End` 和 `Cancel` 拆开：`End` 保持普通 Primary 释放；`Cancel` 用“释放但不可点击”的 egui 路径（例如先发超出 `max_click_dist` 的 `PointerMoved` 再释放，或等价取消路径），并清掉 pointer down 状态。长按若要求不残留 Primary，也应在 450 ms 用同一取消路径显式结束，而不是只靠 Secondary 偶然清空 `potential_click_id`。补测试：widget 上 100–400 ms Cancel 不产生 `UiAction`；takeover/设备取消不点击；TopBar 450 ms 长按只产生 Secondary 动作、抬起后无 Primary 动作。
- 核实：`PARTIALLY-CONFIRMED`（verify_f036_cancel_as_click，严重度中）。普通 Cancel 误点击成立；450 ms 长按“二次默认点击”不成立，但幽灵 Primary 状态成立。

### F-038：旋转输出的截图只渲染左上 1200×1200，右侧 800 px 全黑

- 位置：`crates/nekoland/src/backend/headless.rs`、`backend/tty.rs`、`bridge/render.rs` 的 screenshot/capture 路径。
- 现象：DSI-1 `1200x2000@90` 的 IPC 截图是 2000×1200，但只有左上
  1200×1200 有内容，右侧 800 px 全黑；截图的顶栏也被转成左侧竖条。
  headless 的旋转截图同样只检查了尺寸，没有检查底边内容，所以此前测试全绿。
- 证据：`capture`/`render_size` 是逻辑方向 2000×1200，但
  `OutputDamageTracker::new(self.size, scale, transform)` 仍按物理方向
  1200×2000 + 90° 渲染；tracker 的输出几何是 2000×1200，旋转后的场景
  1200×2000 被裁到 1200×1200。`m2::split_layout_and_rotation_use_physical_mode_size`
  只断言 PNG 尺寸，未断言旋转后的底边仍非黑。
- 影响：真机截图不能作为布局证据，容易把截图的裁切误判成 UI 或
  `TextureRenderElement` 错误；image-copy-capture 也受影响。
- 修复：截图/离屏 capture 使用逻辑方向纹理和
  `OutputDamageTracker::new(render_size, scale, Transform::Normal)`；DRM
  扫描输出仍由 `DrmCompositor` 负责物理旋转。headless 的 `clear` 也统一为
  `Transform::Normal`。
- 验证：`m2::split_layout_and_rotation_use_physical_mode_size` 增加
  “旋转截图底边像素不全黑”的断言；修复前该断言失败，修复后通过。
- 合理性评估：截图和 capture 是调试/协议输出，不应重复应用一次扫描输出
  的 transform；主扫描链路保持物理方向，截图保持逻辑方向，两者的坐标语义
  明确分开。

## 4. Subagent 核实记录

| Agent | 核实 finding | 结论摘要 |
|---|---|---|
| `verify_f001_prune` | F-001 | 机制 CONFIRMED；当前 S≤5，影响被夸大，降为低优先级清理 |
| `verify_f002_multipass` | F-002 | 多 pass 机制 CONFIRMED；widgets 重复、拖动动作重复；当前路径不可达 |
| `verify_f003_topbar` | F-003 | 症状 CONFIRMED；根因是 F-014 的 `scale=1`，不是布局 |
| `verify_f014_texture_scale` | F-014 | CONFIRMED；17 处调用点全部只在 1.0x 正确；修复需自定义 element |
| `verify_f015_touchpad_rightclick` | F-015 | 原框架 REJECTED；0x110 是触摸屏左键正确值，触控板双指点按是缺失 feature |
| `verify_f016_touch_click_coords` | F-016 | PARTIALLY-CONFIRMED；Stage 合成点击坐标错，窗口/UI 误点击被推翻 |
| `verify_f004_launchpad_icons` | F-004 | CONFIRMED；cell 与 80×80 icon rect 混用，代码+像素证据 |
| `verify_f008_mousewheel` | F-008 | PARTIALLY-CONFIRMED；固定 Point/Unknown、amount 重复计数；当前仅 Launchpad 消费 |
| `verify_f005_longpress` | F-005 | CONFIRMED；长按固定发 TopBar，其他 surface 收不到 Secondary |
| `verify_f006_last_input` | F-006 | CONFIRMED；`last_input(output)` 固定读 TopBar；WindowList 空态是真实错路径 |
| `verify_f007_textinput` | F-007 | CONFIRMED；内部字段吞输入、第二次 Wi-Fi 密码提交旧值/空值；原“完全收不到输入”REJECTED |
| `verify_f009_layout_constants` | F-009 | PARTIALLY-CONFIRMED；通知日历重叠、banner density 两套路径；1.5x 异常归 F-014 |
| `verify_f017_fonts_empty` | F-017 | CONFIRMED；空 FontSet 仍 `fonts_loaded=true`，绘制 synthetic tofu |
| `verify_f022_cjk_fallback` | F-022 | CONFIRMED；CJK 缺失回退 Latin，测试假阳性 |
| `verify_f010_widget_rect` | F-010 | PARTIALLY-CONFIRMED；Widget.rect 仅 dump/锚点/覆盖层；真实输入走 egui |
| `verify_f018_banner_overlap` | F-018 | CONFIRMED；body 后创建覆盖动作按钮，按钮基本不可用 |
| `verify_f019_action_index` | F-019 | CONFIRMED；通知 actions 是 key,label 成对数组，当前当扁平字符串 |
| `verify_f023_default_cleanup` | F-023 | CONFIRMED core；Default/Action 不清气泡，critical 永久残留 |
| `verify_f011_ui_tests` | F-011 | CONFIRMED；8 个测试、10 个公开绘制入口缺 run_ui 覆盖 |
| `verify_f020_notification_overflow` | F-020 | CONFIRMED；无滚动，卡片落入日历区 |
| `verify_f021_launchpad_wheel` | F-021 | CONFIRMED；逐帧平滑 delta 与固定 24 px 阈值，单档滚轮无法翻页 |
| `verify_f012_multipass_tests` | F-012 | CONFIRMED；当前不可达，无多 pass 回归测试 |
| `verify_f013_texture_lifetime` | F-013 | REJECTED；缩小会重建并 drop；只留低优先级释放延迟/输出 buffer 清理 |
| `verify_f024_theme_slot` | F-024 | PARTIALLY-CONFIRMED；浅色 Visuals 写入 Dark 槽，但用户可见症状不成立 |
| `verify_f025a_search_keyboard` | F-025a | CONFIRMED；字符键只发 Event::Key，TextEdit 收不到 Event::Text，严重度高 |
| `verify_f026_power_keyboard` | F-026 / F-026b | PARTIALLY-CONFIRMED / CONFIRMED；焦点框与 egui 焦点不同步；控制中心导航缺失 |
| `verify_f027_titlebar` | F-027 / F-027b | CONFIRMED；无应用图标/xdg-toplevel-icon；按钮判定区 24/32 不是 32/44 |
| `verify_f028_switcher` | F-028 / F-030 | CONFIRMED；无缩略图/应用图标；分屏候选索引错位 |
| `verify_f029_image_cache` | F-029 | PARTIALLY-CONFIRMED；无 LRU/不读 icon_cache_mb；rgba 正常路径会释放；导入失败会 strand |
| `verify_f030_switcher_index` | F-030 | CONFIRMED；分屏时高亮与 release 目标不一致，release 会切错窗口 |
| `verify_f031_touch_targets` | F-031 / F-034 | PARTIALLY-CONFIRMED / CONFIRMED；触摸目标偏小；窗口列表 UI 事件被 Stage 截断 |
| `verify_f032_topbar_spec` | F-032 | CONFIRMED 4/4；刘海、收纳、应用名碰撞、时钟非等宽 |
| `verify_f033_launchpad_paging` | F-033 | CONFIRMED；背景横拖不翻页且可能无动作；图标边缘拖不翻页 |
| `verify_f034_window_list_events` | F-034 | CONFIRMED；Overview 先返回 Stage，卡片/×/空态按钮收不到 egui |
| `verify_f035_launchpad_progress` | F-035 | PARTIALLY-CONFIRMED；surface 残留/输入抢占成立，根因是 spring 大步长发散 |
| `verify_f036_cancel_as_click` | F-036 | PARTIALLY-CONFIRMED；普通 Cancel 会误点击；450 ms 长按无二次默认点击但有幽灵 Primary |
| `verify_f027b_titlebar_hit` | F-027b | CONFIRMED；视觉/判定均 24/32，spec 判定区 32/44，需 shell+UI 一起改 |
| `verify_f037_osd_density` | F-009（F-037 子项） | PARTIALLY-CONFIRMED；Compact OSD 仍用 Comfortable metrics，当前无可见裁切，属 latent；Hash 缺 density，建议并入 F-009 |

## 5. 最终报告

### 5.1 结论

1. **正确性**：egui 基础集成（每输出 Context/Painter、ViewportId、RawInput 缩放、纹理增量、重画延迟）方向正确，但输入路由、焦点、通知动作、窗口列表归属存在多条用户可见缺陷。最严重的是 1.5x/2x 下所有 egui 纹理合成错误（F-014）。
2. **最优性**：多数界面块是“手绘 rect + `ui.interact`”，没有用 egui 的布局/焦点体系；这不是统一的最优写法，导致命中区、焦点框、键盘导航各写一套且互不一致。布局尺寸仍有 UI/shell 双份来源（F-009）。
3. **效率**：当前没有可测的每帧 CPU/显存泄漏；F-001 的 O(S²) 在 S≤5 下不可测，F-013 原命题被推翻。真正低效的是图片纹理缓存无 LRU（F-029）、Launchpad 图标按整格请求（F-004）、以及全屏重绘缺少更细的 dirty 分区（属后续优化，不是本次 finding）。
4. **测试**：`nekoland-ui` 只有 8 个单元测试，10 个公开绘制入口没有 `run_ui` 测试；1.5x 像素、通知动作、键盘导航、分屏切换器、窗口列表 × 都没有回归测试。现有测试能过，不能证明这些路径正确。

### 5.2 证据与限制

- 版本：`egui = 0.37.0`、`egui_glow = 0.37.0`、`epaint = 0.37.0`，`default-features=false`；所有 API/语义结论对照本机 0.37 源码。
- 审查范围：`ui_renderer.rs`、`ui_output.rs`、`ui_runtime.rs`、`ui_effects.rs`、`bridge/` 下全部 egui 相关文件（含与 UI 合成相邻的 `clipped_surface.rs` 和 `window.rs`）、`nekoland-ui` 全部 15 个源文件、`m3/m5/u0` 及相关 `m2/m6` 测试、shell 的 UI 几何/归属、Cargo 版本。
- 设计稿对比的可用证据：`target/ui-review/design-artifact.png`、`design-artifact-2.png` 是 Cloudflare 验证页，**不是设计稿**，不能作为视觉基准。真正可用的设计参考是 `docs/research/ui-redesign/mockup/*.dc.html` 与 `docs/research/ui-redesign/spike-tablet-*.png`；当前实现用 `target/ui-review/current/*.png` 与对应 `*.json`。
- 1.5x 截图（2000×1200）的大面积裁切/放大由 F-014 主导，不能用来判断布局和样式差异。F-003 只是 F-014 在顶栏的症状；F-004 的 Launchpad 图标错位另有独立证据（1x 截图和 widget dump 均错）。
- 修复 F-014 后必须重新截 1.5x/2x 图，再做完整的视觉对比；在此之前，除 F-004/F-020 等已有独立证据的布局问题外，不对颜色/间距/圆角做“截图差异”定论。

### 5.3 P0（先修，阻断平板视觉正确性）

| ID | 问题 | 修复要点 |
|---|---|---|
| F-014 | 17 处 `TextureRenderElement` 硬编码 `scale=1`，1.5x/2x 全部裁切放大，含壁纸 | 新增 `UiTextureElement` 报告物理 texture_size 为 src、按输出 scale 算 geometry；标题栏外套 `RescaleRenderElement`；统一图标/壁纸/抓手/旋转快照；加 1.0/1.5/2.0 element 单测和 1.5x 顶栏右侧像素断言。不能只改 `scale` 或只传 logical src。 |

### 5.4 P1/P2（用户可达的功能/可交互性缺陷）

分级口径：P1 = 核实严重度为高/中高且当前用户可达；P2 = 核实严重度为中且当前用户可达。所有条目都已有独立核实，严重度以 finding 的“核实”行为准。

| ID | 核实严重度 | 问题 | 修复要点 |
|---|---|---|---|
| F-025a | 高（P1） | 物理键盘无法输入 Launchpad 搜索；字符键只发 Event::Key | 有 TextEdit 焦点时可打印字符同时/优先发 Event::Text；保留方向/Tab/Enter/Esc 的 Key；补注入 `a` 的 run_ui 测试 |
| F-026 / F-026b | 高（P1） | 电源框焦点框与 egui 实际焦点不同步；控制中心无初始焦点/方向键/空格 | `view.focus` 映射 request_focus/has_focus；UI 处理方向键并 push 焦点动作；补 run_ui 键盘测试 |
| F-007 | 高（P1） | 内部字段吞输入；第二次 Wi-Fi 密码提交旧值/空值 | 统一文本真源；关闭/返回/切换界面清 InternalFocus；提交读 egui 值；补重开测试 |
| F-033 | 高（P1） | Launchpad 无触摸横拖翻页、图标边缘拖不翻页 | 加背景 drag 翻页；图标拖到边缘请求相邻页并抑制 reorder；补 run_ui 测试 |
| F-018 / F-019 / F-023 | 中高（P1） | 通知动作被正文覆盖；actions 数组解析错；默认动作不清气泡、critical 永久残留 | 正文先建或剔除按钮区；解析 key,label 对，Action 携带 key；统一消费通知收尾并 disarm |
| F-004 | 中高（P1） | Launchpad 图标覆盖层用整格 rect，图标放大错位并浪费纹理 | Widget 增加 icon rect；bridge 用 icon rect，命中仍用 cell；补 1x/1.5x 像素测试 |
| F-017 / F-022 | F-017 中高（P1）；F-022 中（P2） | 空字体集仍放行；CJK 缺失回退 Latin，中文 tofu | `fonts_loaded=fonts.any()`；精确查 CJK family、不 SansSerif 回退；按 spec 回退链，用 U+4E2D 校验 |
| F-034 | 中高（P1） | 窗口列表 Overview 下 UI 卡片/×/空态按钮收不到 egui | Overview 分支前按 WindowList 子区域路由；或 shell 手势与 egui 共享几何；补触摸/鼠标 × 和上滑测试 |
| F-020 | 中（P2） | 通知中心无滚动，卡片画入日历区 | 用 calendar_top 限制卡片区，超出滚动/截断；补多卡片 640×480/2000×1200 测试 |
| F-027b | 中（P2） | 标题栏按钮判定区只有 24/32，不是 spec 的 32/44 | `UiMetrics` 增加独立按钮判定区；shell 归属与 UI interact 共用；补判定区边界测试 |
| F-035 | 中（P2） | Launchpad 关闭后 progress 可能停在 1.0，surface 残留并抢先命中 WindowList 输入 | spring 改为稳定子步积分；关闭后断言 progress==0 且 surface 消失；截图脚本改小步推进 |
| F-036 | 中（P2） | UI 触摸 Cancel 被当成主键释放，0.8 s 内误点击 | End 与 Cancel 分流；Cancel 用不可点击释放并清 pointer down；补 Cancel/长按测试 |

### 5.5 其余 confirmed（按主题）

- **输入/归属**：F-005 长按固定 TopBar；F-006 `last_input` 固定 TopBar；F-008 滚轮单位/来源丢失；F-016 Stage 合成点击坐标错；F-031 触摸目标 18–36 px；F-030 分屏切换器索引错位。
- **布局/视觉/焦点**：F-009 尺寸双份来源、通知日历重叠、banner density；F-028 切换器无缩略图/应用图标；F-027 标题栏无应用图标/xdg-toplevel-icon；F-032 刘海/左侧收纳/应用名碰撞/时钟非等宽。
- **性能/缓存**：F-001 prune O(S²)（低）；F-029 图片缓存无 LRU、不读 `icon_cache_mb`、导入失败 strand；F-004 纹理请求放大。
- **测试**：F-011 UI 单测覆盖不足；F-012 无多 pass 回归；F-013 的“只增不减”被推翻，但“大后小重建/关闭释放”仍无测试。
- **低/潜伏**：F-002 多 pass widgets/拖动重复（当前不可达）；F-024 主题槽语义；F-010 Widget.rect 复用（真实输入不受影响）；F-021 滚轮阈值（与 F-008 独立）。

### 5.6 被推翻或需要修正的 finding

- F-015：`0x110` 是触摸屏画布左键正确值；触控板双指点按右键是缺失 feature，不是按钮映射 bug。
- F-016：窗口正文/UI 误点击不成立；只剩 Stage 多输出合成点击坐标问题。
- F-010：Widget.rect 不参与真实输入；用户误命中不成立，真正后果是 dump/覆盖层/F-004。
- F-013：纹理不是只增不减；缩小会重建并 drop，surface 关闭会 despawn；只剩低优先级释放延迟和输出 element buffer 未清理。
- F-024：浅色 Visuals 实际能被原生控件读到；原“控件仍是深色”的症状不成立，降为低严重度语义问题。
- F-003：顶栏右侧缺失是 F-014 的症状，不是独立布局 bug。
- F-031 的“每个控件都有三套矩形”不成立；多数控件 visual/interact/Widget 同一矩形，三套的是滑块和 Launchpad 图标/格子。

### 5.7 修复顺序

1. F-014：自定义 `UiTextureElement`，统一所有纹理合成；重新截图，确认 1.5x/2x 基线。
2. 通知链路：F-019 解析成对 actions → F-018 命中顺序 → F-023 统一消费收尾；补动作点击/信号/气泡断言。
3. 文本与焦点：F-025a → F-007 → F-026/F-026b；先统一 TextEdit 输入和焦点真源，再处理各界面导航。
4. 字体：F-017/F-022 一起修，避免空字体和假 CJK 回退；补字形覆盖测试。
5. 布局/触摸：F-020 → F-004 → F-033 → F-034 → F-031/F-027b/F-032 → F-036；每项都补对应 640×480 和 2000×1200@1.5 断言。
6. 动画/防御：F-035 spring 子步积分 + 关闭后 surface 消失断言；F-029 LRU 与 `icon_cache_mb` → F-001 prune 每帧一次 → F-002/F-012 多 pass 防御与测试；F-008/F-021 滚轮单位+阈值一起验证。

说明：F-022/F-035/F-036 的核实严重度为中（P2），放在第 4–6 步是因为它们分别与字体/触摸/动画基线一起修更省回归成本，不代表优先级高于 P1。

### 5.8 测试补强清单

- 1.5x/2x：纹理 element 的 src/geometry 单测；顶栏右侧像素断言；Launchpad 图标 rect 与纹理尺寸断言。
- 通知：成对 actions 解析、动作按钮点击、正文默认动作、critical/普通气泡清理、无滚动/日历重叠。
- 键盘：Launchpad `a` 输入、第一个结果回车、控制中心方向键/空格、电源框焦点同步。
- 触摸/归属：Cancel 不产生点击、长按非 TopBar、标题栏按钮判定区 32/44、窗口列表 ×/卡片/空态按钮、Launchpad 横拖和边缘拖、页码点不重叠。
- 切换器：分屏 `[Split(a,b), Single(c)]` 的选中/释放目标；缩略图/应用图标存在性。
- 缓存/生命周期：图片导入失败可重试、LRU 上限、大后小纹理重建、surface 关闭释放、输出注销清理 element_buffers。
- 动画生命周期：大跨度 `advance` 后位置单调收敛；Launchpad 关闭 `progress==0` 且 surface 消失；WindowList/OSK 阶段不得残留 Launchpad surface。
- UI 单测：每个公开 `paint_*` 入口至少一个 `run_ui`，断言控件登记、关键矩形不越界、返回 `UiAction`；补多 pass 故意 `request_discard` 测试。

### 5.9 覆盖审计

矩阵中所有文件均已标为“已审且无 finding”或“已审且有 finding 编号”，无 `待审` 项。`ui_effects.rs`、`icons.rs`、`osk.rs`、`osk_touch.rs`、`bridge/osk.rs`、`bridge/frame.rs`、`bridge/clipped_surface.rs`、`bridge/window.rs`、`policy/top_edge.rs`、`policy/decorations.rs`、`tests/common/mod.rs`、Cargo 版本经核对无独立 finding；其相关行为已在相邻 finding（OSK/输入/渲染/窗口生命周期）中覆盖。

### 5.10 截图对比：可判定的差异

设计稿基准不是 `target/ui-review/design-artifact*.png`（Cloudflare 验证页）。可用基准是 `docs/research/ui-redesign/mockup/*.dc.html`（1333×800 = 2000×1200@1.5 的逻辑尺寸）和 `docs/research/ui-redesign/spike-tablet-*.png`（egui spike 的 2000×1200 输出，作为交互/布局参考，不作为像素级验收）。当前实现截图是 `target/ui-review/current/*.png`。

| 界面 | 设计基准要点 | 当前实现 | 结论 |
|---|---|---|---|
| Launchpad 网格 | 7×5 页、80 px 图标、名称在图标下、搜索框 280×36、页码点视觉 8 px | `06-launchpad.png` 和 `06-launchpad-1x.png` 的 app 覆盖层用整格 181×132 rect，图标被放大到约 120×119 逻辑、列距 272 逻辑 > cell 宽；真实 80×80 图标和标签被覆盖层压在下面，截图错位 | F-004（confirmed，代码+1x/1.5x 双重证据）；修复后重截 |
| Launchpad 搜索 | 设计稿有搜索框和“搜索”占位文字 | 1.5x 截图顶部搜索框只剩左下角圆角片段，位于 y≈0–22；布局 rect 来自 1333×800 逻辑，但纹理采样只取左上 1333×800（F-014），1080 之后的搜索框左移到画面边缘，右侧被裁 | F-014 症状；不能判成 Launchpad 布局错 |
| 控制中心 | 320 宽，从顶栏下方 8 出，Main 页网络左块 190×112 + 勿扰/旋转/OSK 小方块 + 显示/声音 | 1.5x `03-control-center.png` 只在右上露出约 71 px 宽的圆角片段；768/800 逻辑之后的面板主体被 F-014 裁掉。静态核对 1x 布局数值与设计基本一致，但本次没有 1x 控制中心实际截图；Network 页有 42–66 px 多余高度 | F-014 主导；F-009 的 Network 高度和 Main 页勿扰未占满右侧是独立布局差异 |
| 通知中心 | 360 宽、右 8、顶 44、底 8，标题/全部清除/卡片/日历，日历固定底部 | 1.5x `04-notification-center.png` 只露右上角一小块；1x 下卡片从 y=96 起、步进 88，日历从 `H-176` 起，640×480 第 3 张卡片完全落入日历区，2000×1200 第 6 张重叠 44 px；没有滚动 | F-014 + F-020；F-020 有独立的 1x/尺寸计算证据 |
| 窗口列表/空态 | 模糊壁纸 + scrim，窗口平铺；无窗口时提示“没有打开的窗口”和 Launchpad 入口 | `07-window-list.png` 的遮罩和文字可见，但截图左半屏透出 Launchpad 图标；dump 同时有 WindowList 和 Launchpad surface，Launchpad rect 0,0,1333,800、opacity/scale=1；空态按钮按 F-034 收不到 egui 事件 | F-035（Launchpad surface 残留/透出）+ F-034（空态按钮不可达）；不是截图时序，dump 可证 |
| OSK | 停靠/浮动/分屏三形态，按键矩形由 shell 状态机给 | `08-osk.png` 键盘完整可见、布局与 shell 几何一致；左边缘仍能看到窗口列表文字，dump 同时有 WindowList/Osk/Launchpad 三个 surface，OSK 最后合成所以盖住 Launchpad | F-035（残留 surface 占焦点/抢输入）；OSK 本身布局正确 |
| 独立窗口顶栏（spike） | 顶栏 36 逻辑高，左 logo/应用名/窗口，右 OSK/IME/WiFi/电量/CC/时钟 | 1.5x 当前截图只保留左侧 logo；右侧状态项的 dump 矩形存在但纹理采样不到 | F-014 症状；修复后应逐项比对状态项间距、按下态底色、时钟宽度 |
| 菜单（spike Wi-Fi 菜单） | 320 宽、锚在 Wi-Fi 下方 8、行高 44/紧凑 26、圆角 10、无动画出现/100 ms 淡出 | 1.5x 当前没有完整菜单截图；本次也没有 1x 菜单截图，只能静态核对 shell `MenuModel` 的宽度/行高与设计数值基本一致 | 需要 F-014 修复后重截再判定动画/间距；当前没有像素级可判定差异 |
| 文字/字体 | Inter + Noto Sans CJK SC，两档字重；时钟 tabular-nums | 当前字体链有 CJK 回退 Latin 和空字体放行风险；时钟用 proportional，分钟变化宽度漂移（实测 14:11 143.2 → 14:44 150.3） | F-017/F-022/F-032 已独立确认，不依赖截图 |
| 触摸目标 | 常驻元素 44，控件视觉可小但判定区不可小 | 多个 18–36 px 命中区；标题栏按钮 24/32；页码点 18×18 且重叠 | F-031/F-027b 已独立确认，不依赖截图 |

**当前不能下结论的项**：颜色、圆角、阴影、间距、字体清晰度、动画时序，以及所有 1.5x 下被裁掉的右侧/下侧内容。F-014 修复并重截后，应逐界面用 2000×1200@1.5 和 640×480@1.0 两套图对比；其中 640×480 能暴露窄屏碰撞（F-032），2000×1200@1.5 能暴露纹理采样错误（F-014）。

**F-014 修复后的验收重点**：顶栏右侧六个状态项完整且像素清晰；控制中心整块 320×280 完整；通知中心 360 宽完整；Launchpad 搜索框、7×5 网格、页码点完整；窗口列表缩略图不被裁；OSD/电源框/切换器完整。只要右侧或下侧仍有“只露左上角/被拉伸”的区域，就说明还有 `scale=1` 调用点漏改。

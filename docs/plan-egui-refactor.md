# nekoland egui 界面层与渲染管线重构计划（E 阶段）

> 对应规格：[`spec/07-ui.md`](spec/07-ui.md)（§2.1–§2.9、§3–§12，含 **R-UI-1** 到 **R-UI-8**）、[`spec/02-ecs.md`](spec/02-ecs.md) §6、[`spec/11-testing.md`](spec/11-testing.md) §5–§6、[`spec/13-performance.md`](spec/13-performance.md)（R-PERF-4/6/10）。
>
> 遵循 `AGENTS.md`、`.agents/skills/nekoland-egui/SKILL.md` 与 [`plan.md`](plan.md) §5 工作约定。
>
> 版本 v1.0，2026-12-11。

---

## 0. 范围、约束与非目标

### 0.1 已敲定的四项边界（实施全程不得偏离）

1. **尺寸不硬做特判**：以 `spec/07-ui.md` §2.4（`UiMetrics`）和 §2.5（字号与 4 px 倍数间距）自然推导布局；不为迎合单张 HTML 视觉稿的细碎差异硬编码打破 `UiMetrics`。
2. **弹出层阴影暂不做**：离屏纹理逻辑尺寸直接等于 `UiOutput.content_rect.size()`，不引入 `shadow_insets` 或 `POPUP_SHADOW`。
3. **动画暂不碰**：不改 `nekoland-shell/src/animation.rs`、`drive_ui_motion` 及 `UiOffset / UiOpacity / UiScale` 合成接口；也不在 `nekoland-ui` 新增 `animate_bool*` 悬停/开关过渡动效，保持静态无动画零唤醒路径完全纯净。
4. **结构红线只守不破**：
   - `Shell` 写 API 白名单（`shell_write_api` = 13 项，含现有 `set_ui_rect`）**零新增**；
   - `nekoland` 内构造 `UiActionMsg` 保持**唯一 1 处**（`bridge/ui_actions.rs` 或收口后的统一管线，spec 02 R-ECS-11）；
   - `R-CRATE-1/2/3`（`nekoland-shell` 不依赖 egui，`nekoland-ui` 不碰 World/GL/smithay）；
   - `R-LOOP-1/2`、`R-UI-1/4`（静止零唤醒，重画只读 `FullOutput.viewport_output[viewport].repaint_delay`，不在 `UiOutput` 另造第二套重画请求）；
   - `R-PERF-4/6/10`（保留 `paint_hash` 跳过重复 GPU 绘制、保留 `TitleBar` viewport 槽位池、保留 `LaunchpadView::apps_revision` 避免每帧重 hash 全部应用）。

### 0.2 分批任务总览（E-01 到 E-16）

每个任务独立提交（提交信息前缀 `E-XX:`，带相关 `R-UI-*` / `R-CRATE-3` 编号）。先完成 `spec:` 提交确认 `spec/07-ui.md`，再从 `E-01` 顺序实施。

| 批次 | 任务编号 | 名称 | 关键 spec | 主要产出 |
|---|---|---|---|---|
| **Wave 0：测试基建** | E-01 | `nekoland-ui` 真实字体布局与命中测试夹具 | 07 §2.8、§2.9；11 §6 | `run_ui_frame_full`、不越界/零重叠/真点击/多 pass/零唤醒通用断言 |
| **Wave 1：底座与闭环** | E-02 | `theme_style` 注入 `egui::Style`、`UiOutput` 与 `HashF32` | 07 §2.5、§2.9 | 5 档 `TextStyle`、间距随 `Density` 联动、`UiOutput`、`Widget.action_label: &'static str` |
| | E-03 | `nekoland-ui/src/widgets/` 原子控件库 | 07 §2.5、§2.9（R-UI-8） | `panel_frame`、`card_frame`、`clickable_card`、`sides_row`、`split_columns`、`pill_slider`、`round_toggle`、`toggle_switch`、`tile_button`、`menu_row`、`icon_box`、`focus_ring` |
| | E-04 | `OutputUi::run_surface` 与离屏按 `content_rect` 建纹理闭环 | 07 §2.1、§2.2、§2.9；02 §6 | 先 `run_ui` 再按实际 `content_rect` 建/复用 `GlesTexture` 并回写 `set_ui_rect` |
| **Wave 2：样板迁移** | E-05 | 重写 `ControlCenter` 与 `WifiPassword`，清理 `ControlCenterMetrics` | 07 §2.7、§2.9、§6 | 1:1 两列、非触屏无空底、禁用滑块可见、按顶栏 `UiAction` 右对齐锚定 |
| | E-06 | 重写 `OSD`，清理 `OsdMetrics` | 07 §2.9、§8 | 复用 `pill_slider`，视觉/命中/`dump` 同源 |
| | E-07 | Wave 2 样板全量回归与 1x/1.5x 截图验收 | 07 §2.9；11 §5、§6 | 补全两档 density、无硬件、长 SSID 回归与截图人工确认 |
| **Wave 3：弹出层迁移** | E-08 | 重写 `Menu`（含电量/Wi-Fi），清理 `MenuModel` 视觉尺寸 | 07 §2.9、§5 | 同帧 `request_discard` 2-pass 按内容定宽 + `set_ui_rect` 回写 + `UiAction` 锚点 |
| | E-09 | 重写 `Banner`，清理 `BannerMetrics` | 07 §2.9、§7.3 | `clickable_card`（`UiBuilder::sense`）+ 正文自动换行/截断 + `Banner` 纳入悬停跟踪 |
| | E-10 | 重写 `NotificationCenter`，清理 `NotificationCenterMetrics` | 07 §2.9、§7.2 | 卡片区换 `ScrollArea::vertical()`，删手写滚动与多余 `request_repaint()` |
| | E-11 | 重写 `PowerDialog`（含确认框） | 07 §5.1、§12 | 补齐图标、`Compact`(72)/`Comfortable`(88) 两档居中流式布局 |
| **Wave 4：常驻与全屏层** | E-12 | 重写 `TitleBar` 与 `TopBar` | 07 §2.9、§3.2、§4 | `Sides::shrink_left().truncate()` 根治长标题压按钮与顶栏重复右列计算 |
| | E-13 | 重写 `Switcher` 与 `Launchpad` | 07 §2.9、§9、§11；13 R-PERF-10 | 流式布局输出缩略图/图标槽位，保留 `apps_revision` 与横向跟手翻页 |
| | E-14 | 重写 `WindowList` 与统一 `Osk` 到 `UiOutput` | 07 §2.3、§2.9、§10；08 §3 | `WindowList` 真实字宽截断替换 46 字符盲截；`Osk` 保持 shell 布局仅换签名 |
| **Wave 5：管线收口** | E-15 | 统一 `bridge/ui_pipeline.rs`，删除 13 个 `OutputUi` 旧包装与手写 Hash | 07 §2.9；01 R-CRATE-3；02 R-ECS-11 | 收口 14 份平行 bridge、删 11 份手写 `impl Hash` 与 `track_hover`、修 `top_bar.rs` 双重构建 |
| | E-16 | 全量门禁、结构计数审计、截图与唤醒复测 | 11 §5、§6；01 R-LOOP-2 | `fmt`/`clippy`/`test`、1x/1.5x 截图、唤醒测试与 `docs/metrics.md` 记录 |

---

## 1. Wave 0：测试基建

### E-01：`nekoland-ui` 真实字体布局与命中测试夹具

- **背景**：当前 `crates/nekoland-ui/src/lib.rs:53-80` 的 `run_ui_frame` 不加载字体（egui 只能走空字形回退），且只返回 `(Vec<Widget>, Vec<UiAction>)`，无法断言 `content_rect`、重叠、真实点击命中与静止 `repaint_delay`。
- **要做什么**：
  1. 在 `crates/nekoland-ui/src/lib.rs`（`#[cfg(test)] mod test_util`）提供测试辅助：
     - 加载仓库自带测试字体（与 `crates/nekoland/tests/fonts/` 一致，绝不扫描系统字体，spec 11 §6）；
     - `run_ui_frame_full(constraint: Vec2, density, theme, events, paint) -> (UiOutput, egui::FullOutput)`（使用非 `ViewportId::ROOT` 的稳定测试 `ViewportId`，设置 `native_pixels_per_point = Some(1.0)`）；
     - `assert_layout_invariants(out: &UiOutput, constraint: Vec2)`：检查 `out.content_rect` 非空且在 `constraint` 内、所有 `widget.rect` 在 `out.content_rect` 内（允许 0.5 px 浮点容差）；
     - `assert_no_overlap(widgets: &[&Widget])`：断言同级互斥控件互不相交；
     - `click_widget(ctx, viewport, constraint, paint, widget) -> UiOutput`：向 `widget.rect.center()` 注入 `PointerMoved` → `PointerButton(Primary, true)` → `PointerButton(Primary, false)`，返回触发的 `UiOutput` 供断言确实触发 `widget.action`；
     - `assert_idle_no_repaint(full_output: &egui::FullOutput, viewport: egui::ViewportId)`：断言该 viewport 的 `repaint_delay == Duration::MAX`；
     - `assert_multipass_idempotent(...)`：首 pass 调用一次 `ui.ctx().request_discard("test")`，断言最终 `UiOutput.actions` 与 `widgets` 数量与单 pass 完全一致。
  2. 为夹具自身补 2 个自测（验证重叠检出能报失败、验证多 pass 清空生效）。
- **验收**：`cargo test -p nekoland-ui` 全绿，零生产行为改动。

---

## 2. Wave 1：设计系统底座与离屏尺寸闭环

### E-02：`theme_style`、`UiOutput`、`HashF32` 与 `&'static str` 标签

- **背景**：`crates/nekoland-ui/src/theme.rs:245-266` 忽略了 `density`（`let _ = density;`）；`nekoland-ui` 仍未落地 spec 07 §2.9 的 `UiOutput`；11 个 View 手写 `impl Hash`；`Widget.action_label` 是 `String` 导致每帧 `format!`。
- **要做什么**：
  1. 在 `crates/nekoland-ui/src/theme.rs` 新增 `pub fn theme_style(theme: Theme, density: Density) -> egui::Style`：
     - 复用现有 `theme_visuals`（保持 `v.text_cursor.blink = false`）；
     - 按 spec 07 §2.5 配置 `style.text_styles`：
       - `TextStyle::Heading` → `bold` 17 / 20（title）
       - `TextStyle::Body` → `Proportional` 13 / 15（body）
       - `TextStyle::Button` → `bold` 13 / 14（label）
       - `TextStyle::Small` → `Proportional` 11 / 12（caption）
       - `TextStyle::Monospace` → `Proportional` 13 / 15（clock）
     - 按 `UiMetrics::of(density)` 配置 `style.spacing.item_spacing`、`button_padding`、`interact_size.y`；
     - 在 `crates/nekoland/src/ui_output.rs::OutputUi::set_theme` 中改调 `self.ctx.set_style_of(egui_theme, nekoland_ui::theme_style(theme, density))`（`egui-0.37.0/src/context.rs:2674`）。
  2. 在 `crates/nekoland-ui/src/lib.rs` 定义：
     - `pub struct UiOutput { pub actions: Vec<UiAction>, pub widgets: Vec<Widget>, pub content_rect: Rect }`（附 `clear()`、`push_action()`、`register()`）；
     - `pub struct HashF32(pub f32)`（`-0.0` 归一到 `0.0` 后用 `to_bits` 实现 `PartialEq`/`Eq`/`Hash`）与 `pub struct HashRect(pub Rect)`；
     - `Widget.action_label` 改为 `Cow<'static, str>` 或 `&'static str`（优先 `&'static str`，检查全部调用点无动态拼接需要）。
  3. 同步更新 `crates/nekoland-ui` 与 `crates/nekoland` 编译点，保持旧绘制函数继续可用。
- **验收**：`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 全绿。

---

### E-03：`nekoland-ui/src/widgets/` 设计系统原子控件库（R-UI-8）

- **背景**：当前 15 个界面各自手写 `painter` + `ui.interact` + `widgets.push`，导致绘制、命中、`dump` 三套矩形频繁脱节；且容易踩 egui 0.37 交互层级坑（子控件后追加父 `interact` 会吃掉子控件点击）。
- **要做什么**：新增 `crates/nekoland-ui/src/widgets/mod.rs`（按需拆子模块），所有控件必须满足：**推进 `ui` 布局游标、一次分配产生唯一 `Response`、绘制与 `out.register` 均使用同一 `Response.rect`**。
  1. `panel_frame(theme, corner_radius, inner_margin)`：基于 `egui::Frame::NONE.fill(theme.surface_1).stroke(Stroke::new(1.0, theme.outline)).corner_radius(r).inner_margin(pad)`，并在 `show` 后直接写 `out.content_rect = inner.response.rect`。
  2. `card_frame(theme, inner_margin)`：基于 `egui::Frame::NONE.fill(theme.surface_2).corner_radius(12).inner_margin(pad)`。
  3. `clickable_card(ui, id_salt, sense, add_contents) -> InnerResponse<R>`：
     - 必须使用 `ui.scope_builder(UiBuilder::new().id_salt(id_salt).sense(sense), add_contents)`（`egui-0.37.0/src/ui_builder.rs:177`、`ui.rs:1090-1121`）。
     - 严禁在子控件之后调用 `ui.interact(ui.min_rect(), ...)`，防止父容器盖死内部按钮/开关。
  4. `sides_row(ui, height, gap, left, right)`：封装 `egui::Sides::new().height(height).spacing(gap).shrink_left().truncate().show(ui, left, right)`（`egui-0.37.0/src/containers/sides.rs:45-165`），右侧固定内容先占位，左侧自动省略号截断。
  5. `split_columns(ui, ratios_or_count, gap, add_col)`：基于 `ui.available_width()` 扣掉 `gap` 后，用 `ui.horizontal_top` + `ui.allocate_ui_with_layout(vec2(col_w, min_h), Layout::top_down_justified(Align::Min), ...)`（**不用 `ui.columns`**，支持任意列比与精确间距）。
  6. `pill_slider(ui, out, ...)`：
     - **不用 `egui::Slider`**（0.37 无法定制全圆角粗轨道外观）；
     - 用 `ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag())`，在 `response.rect` 内绘制全圆角轨道、填充条和圆钮；
     - `!available` 时轨道使用与 `surface_2` 明显区分的禁用底色（例如 `surface_3` 或 `outline` 描边 + `text_3` 填充），绝不能与模块背景同色；
     - 拖拽/点击时从 `response.interact_pointer_pos()` 换算 `0.0..=1.0`，`out.register` 写入 `response.rect`。
  7. `round_toggle`、`toggle_switch`、`tile_button`、`menu_row`、`icon_box`：全部以 `allocate_exact_size` 分配符合 `Density` 触摸最小尺寸的槽位（图形在槽位内居中，不再事后用 `touch_target` 越界扩张抢兄弟命中），统一登记 `response.rect`。
  8. `paint_focus_ring(ui, rect, radius, theme, keyboard_nav)`：仅当 `keyboard_nav` 为 `true` 时画 2 px `theme.accent` 焦点框（spec 07 §2.3），不随指针/触摸误显。
- **验证**：为每个原子控件写 `nekoland-ui` 单元测试，重点覆盖：
  - `clickable_card` 内嵌子按钮时，点子按钮只触发子按钮、点卡片空白处只触发卡片；
  - `sides_row` 超长左侧文本不侵入右侧区域；
  - `pill_slider` 拖动、点击与 `!available` 不可交互且轨道色与 `surface_2` 不同。

---

### E-04：`OutputUi::run_surface` 与离屏按 `content_rect` 建纹理闭环

- **背景**：`crates/nekoland/src/ui_output.rs:251-331` 事前锁死 `size`，画完原样返回 `Rect::from_min_size(ZERO, size)`，导致无法支持由 egui 排版决定尺寸的弹出层。
- **要做什么**：
  1. 在 `crates/nekoland/src/ui_output.rs` 新增 `OutputUi::run_surface`：
     - 入参：`key: SurfaceKey`、`constraint: Vec2`、`density: Density`、`theme: Theme`、`scale: f32`、`events: &mut Vec<egui::Event>`、`paint: impl FnMut(&mut egui::Ui, &mut IconCache, &mut UiOutput)`；
     - `RawInput.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, constraint))`、`viewports[viewport].native_pixels_per_point = Some(scale.max(0.1))`（严禁 `set_pixels_per_point` / `set_zoom_factor` / `ViewportId::ROOT`）；
     - 闭包开头 `out.clear()`，保证多 pass（`request_discard`）幂等；
     - 结束后取 `actual_size = if out.content_rect.is_positive() { out.content_rect.size() } else { constraint }`，按 `(actual_size * out.pixels_per_point).ceil()` 计算 `PaintResult.pixels` 与 `PaintResult.rect = Rect::from_min_size(Pos2::ZERO, actual_size)`；
     - `repaint_delay` 严格从 `out.viewport_output.get(&viewport)` 读取，缺省 `Duration::MAX`。
  2. 核对 `UiPainter::paint_and_update_textures` 与 `UiTexture`：确认传入 `PaintResult.pixels`（而非事前 `constraint`）创建/复用离屏 `GlesTexture`；仅当 `pixels` 变化时重建 FBO（13 R-PERF-2/4），`paint_hash` 逻辑照旧工作。
  3. 在 `crates/nekoland/src/bridge/` 提供内容定尺寸弹出层的定位助手：按锚点（左对齐 / 右对齐 / 居中 / 右上角）+ `PaintResult.rect.size()` 计算最终屏幕逻辑 `Rect` 并 clamp 到输出边界，仅在矩形变化时调用既有 `Shell::set_ui_rect(entity, final_rect)`（02 §6）。
- **验证**：单测覆盖：
  - `constraint = (400, 600)`、内容只占 `(220, 140)` 时，`PaintResult.rect` 为 `(220, 140)`、`pixels` 在 `scale = 1.5` 下为 `(330, 210)`；
  - 闭包内首 pass 调 `ctx.request_discard("size")`、第二 pass 调整宽度时，`UiOutput` 动作/控件不重复且最终尺寸取第二 pass 结果。

---

## 3. Wave 2：样板界面迁移（控制中心、OSD、Wi-Fi 密码）

### E-05：重写 `ControlCenter` 与 `WifiPassword`，清理 `ControlCenterMetrics`

- **背景**：控制中心是当前视觉与几何漂移最严重的界面（`shell/src/ui.rs:1148-1320` 的 `ControlCenterMetrics` 写死 190:90 列宽、非触屏多算 `vpad` 空底；`control_center.rs` 1699 行手算绝对坐标且禁用滑块与底色同色消失；`bridge/control_center.rs` 硬算 `display_width - 320 - 8` 未锚定顶栏图标）。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/wifi_password.rs`：改为纯流式垂直布局（`TextEdit::singleline(...).password(true)` + 右对齐“连接”按钮），签名为 `paint_wifi_password(ui, ssid, password, id_salt, theme, out)`，删掉 `origin: Pos2` / `paint_wifi_password_in` 与 `too_many_arguments`。
  2. 重写 `crates/nekoland-ui/src/control_center.rs`：
     - 签名统一为 `paint_control_center(ui, view: &ControlCenterView, icons: &mut IconCache, out: &mut UiOutput)`，`ControlCenterView` 派生 `Hash`/`PartialEq`（用 `HashF32`）；
     - 宽度固定 `320.0`（spec 07 §6），高度完全由内容自然撑开（`panel_frame` 包裹 `ui.vertical`）；
     - **Main 页**：
       - 第一行用 `split_columns` 严格 1:1 两等列（扣 `gap`）：左列 `card_frame` 放 Wi-Fi / 蓝牙两行（`clickable_card` + `round_toggle` + 截断文本）；右列 `ui.vertical` 上半放勿扰 `tile_button`，下半按 `(rotation_available, touchscreen)` 放 0/1/2 个小瓦片（两个都无时勿扰占满右列高度，spec 07 §6）；
       - 下面依次是显示卡片（亮度 `pill_slider`）、声音卡片（静音图标按钮 + 音量 `pill_slider`）；
       - 仅当 `view.touchscreen` 为 `true` 时渲染虚拟手柄开关卡片，非触屏零底部空洞；
       - `!available` 时轨道与按钮保持清晰禁用样式（见 E-03），绝不与 `surface_2` 同色隐身。
     - **Network / Bluetooth 详情页**：顶部 `sides_row`（返回按钮 + 标题 + 开关），下方列表行（`clickable_card` + 信号/锁图标），展开密码时直接内联调用新的 `paint_wifi_password`。
     - 键盘焦点：使用 `view.focus_visible` 门控 `paint_focus_ring`，非 `TextEdit` 聚焦时响应方向键/空格/Esc。
  3. 更新 `crates/nekoland/src/bridge/control_center.rs`：
     - 切换到 `OutputUi::run_surface`（`constraint = (320.0, display_height - bar_height - 12.0)`）；
     - 锚点从顶栏 `widgets` 中按 `widget.action == UiAction::ToggleControlCenter` 查找，控制中心右缘对齐该 `widget.rect.right()`（无顶栏时才回退 `display_width - 8.0`），并 clamp 在输出内；回写 `Shell::set_ui_rect`。
  4. **删除 `crates/nekoland-shell/src/ui.rs` 中的 `ControlCenterMetrics`、`ControlCenterMainRects`、`control_center_height` 与 `wifi_password_height`**；`push_control_center` 只需给出初始锚定约束矩形（宽 320，高待回写或保底高度）。
- **验证**：
  - `nekoland-ui` 单测：Main / Network（含密码展开）/ Bluetooth 三页 × Compact/Comfortable × `(touchscreen, rotation_available)` 4 种硬件组合 × `!available` 服务，全过 `assert_layout_invariants`、兄弟无重叠、`click_widget` 真点击、静止零唤醒；
  - 验证左列与右列宽度差 `<= 1.0 px`；验证 `!available` 滑块轨道颜色与 `theme.surface_2` 不同。

---

### E-06：重写 `OSD`，清理 `OsdMetrics`

- **背景**：`crates/nekoland-ui/src/osd.rs` 中 `interact` 用 `slider` 但 `Widget.rect` 登记 `track`；`shell/src/ui.rs:1529-1560` 的 `OsdMetrics` 纯属视觉像素表。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/osd.rs`：固定宽 `280.0`（spec 07 §8），高度由内容自然撑开；使用 `panel_frame` + `sides_row`（左侧图标/文案 + 右侧百分比）+ 可选 `pill_slider`（复用 E-03，样式与控制中心一致，可直接拖动）。
  2. `OsdView` 派生 `Hash`/`PartialEq`（用 `HashF32`），签名统一到 `paint_osd(ui, view, icons, out)`；`bridge/osd.rs` 切换 `run_surface` 并按 `content_rect` 回写 `set_ui_rect`。
  3. **删除 `crates/nekoland-shell/src/ui.rs` 中的 `OsdMetrics` 与 `OsdSliderMetrics`**。
- **验证**：`nekoland-ui` 单测覆盖音量/亮度/信息/错误 4 种 `OsdKind` × 两档 density，通过不越界、真点击拖动 `SetVolume`/`SetBrightness` 与零唤醒测试。

---

### E-07：Wave 2 样板全量回归与 1x/1.5x 截图验收

- **要做什么**：
  1. 跑 `crates/nekoland/tests/m5.rs` 与 `m3.rs` 的控制中心、Wi-Fi 密码、亮度/音量滑块、OSD、唤醒测试，修正因旧硬编码坐标而脆断的测试断言（改为通过 `dump` 按文字/动作找控件中心点击）。
  2. 分别在 `scale = 1.0` 和 `scale = 1.5` 下生成控制中心（主页面 + 网络页 + 不可用服务状态）与 OSD 的 headless 截图，**打开 `target/test-artifacts/` 里的实际 PNG 人工确认**：
     - 控制中心右缘对准顶栏控制中心图标下方；
     - 1:1 两列整齐无裁剪、非触屏底部无空洞；
     - 不可用滑块轨道肉眼清晰可见；
     - 文字清晰无重叠、1.5x 无糊边或裁切。
- **验收**：全 workspace 测试与 clippy 通过，截图确认无误后进入 Wave 3。

---

## 4. Wave 3：弹出层迁移（菜单、通知气泡、通知中心、电源对话框）

### E-08：重写 `Menu`（含电量/Wi-Fi），实现按内容定宽与 `UiAction` 锚点

- **背景**：`MenuModel::width()` 硬编码 `232.0`/`320.0`，未实现 spec 07 §5「宽度按内容定」；`bridge/menu.rs:145-157` 用 `action_label == "wifi"` 字符串查顶栏锚点；`MenuModel::wifi_row_step` 等像素常量在 shell 里。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/menu.rs`：
     - 签名统一到 `paint_menu(ui, view: &MenuView, icons: &mut IconCache, out: &mut UiOutput)`；
     - **普通菜单**（系统/应用/窗口/输入法）：宽按内容自然测量（设置合理 `min_width` 如 `180.0` 与 `max_width = constraint.x`），用 `menu_row`（内含 `sides_row` 实现快捷键右对齐）与分组细分隔线。若首 pass 测出的自然宽度大于当前 pass 的行对齐宽度，存入本 viewport 临时状态并调用一次 `ui.ctx().request_discard("menu-width")`，同帧第二 pass 用定宽对齐全部行的右快捷键；
     - **电量详情**：流式两行 `sides_row` + 可选剩余时间 `caption`；
     - **Wi-Fi 详情**：宽 `320.0`，顶部 `sides_row`（“Wi-Fi” + `toggle_switch`）+ 列表行 + 内联 `paint_wifi_password`（复用 E-05）。
  2. 更新 `crates/nekoland/src/bridge/menu.rs`：
     - `menu_anchor` 改为从顶栏 `widgets` 按 **`UiAction` 值**匹配（`OpenSystemMenu` / `OpenAppMenu` / `OpenWindowMenu` / `OpenImeMenu` / `OpenBatteryMenu` / `OpenWifiMenu`），删除字符串表；
     - 切换 `OutputUi::run_surface`，将 `out.content_rect` 结合锚点 clamp 后回写 `Shell::set_ui_rect`。
  3. **删除 `crates/nekoland-shell/src/ui/menu.rs` 中的 `width()`、`height()`、`wifi_rows_top()`、`wifi_row_height()`、`wifi_row_step()`**。
- **验证**：单测覆盖 6 种菜单 + 长窗口标题/长快捷键 + Wi-Fi 密码展开 + 2-pass 幂等 + 真点击 + 菜单关闭 100 ms 淡出期间不重画 egui（13 R-PERF-4）。

---

### E-09：重写 `Banner`，清理 `BannerMetrics` 并补悬停跟踪

- **背景**：`crates/nekoland-ui/src/banner.rs` 的 `painter.text` 不换行不裁剪、长正文直接覆盖右上角 `×` 与动作按钮；`surface_tracks_hover` 漏了 `SurfaceKind::Banner`（spec 07 §7.3 悬停时暂停隐藏并显示 `×` 和动作按钮）。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/banner.rs`：
     - 固定宽 `360.0`（spec 07 §7.3），高度自然撑开；
     - 外层 `panel_frame`（`urgency >= 2` 用 2 px `accent` 描边）内包 `clickable_card`（触发 `NotificationDefault`）；
     - 顶部 `sides_row` 放 `app_name · summary`（自动截断）与右上角 `×` 按钮（在触摸屏或 `view.hovered` 时显示，spec 07 §7.3）；
     - 正文使用 `egui::Label::new(...).wrap()` 自动换行（必要时限制最大行数防止单条超长通知占满屏幕）；
     - 底部 `ui.horizontal` 右对齐排布最多 3 个动作按钮（天然排在正文下方，永不重叠）；
     - 因为外层用的是 `UiBuilder::sense` 的 `clickable_card`，`×` 和动作按钮天然优先命中。
  2. 在 `crates/nekoland/src/ui_runtime.rs::surface_tracks_hover` 中加入 `SurfaceKind::Banner`。
  3. **删除 `crates/nekoland-shell/src/ui.rs` 中的 `BannerMetrics` 与 `banner_height`**；`bridge/banner.rs` 切换 `run_surface` 并回写 `set_ui_rect`。
- **验证**：保留并加强 `action_button_center_is_not_covered_by_the_body`；新增超长 summary/body 压力测试，断言正文与 `×`、动作按钮零重叠。

---

### E-10：重写 `NotificationCenter`，换 `ScrollArea` 并清理 `NotificationCenterMetrics`

- **背景**：`crates/nekoland-ui/src/notification_center.rs:170-208` 手写 `ctx.data` 滚动偏移、手写 `MouseWheel` 事件解析并调用两处 `request_repaint()`；日历与卡片区手算绝对坐标；`shell/src/ui.rs` 存在 `NotificationCenterMetrics`。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/notification_center.rs`：
     - 固定宽 `360.0`，高贴合工作区（顶栏下方 8、底边留 8，spec 07 §7.2）；
     - 顶部 `sides_row`（“通知”标题 + 非空时的“全部清除”按钮）+ 勿扰状态条；
     - 底部固定预留月历区域（仅在 `view.calendar.is_some()` 时绘制：顶部月份切换 `sides_row` + 7 列等宽 `split_columns` 星期头与日期网格，今天高亮 `accent`）；
     - 中间剩余高度交给 **`egui::ScrollArea::vertical().max_height(avail_h).auto_shrink([false, false])`**（**不用 `show_rows`**，因为分组头、折叠堆叠卡片、展开多条卡片高度均不相同），彻底删除手写 `scroll_id`、`ctx.data` 临时偏移、手写 `MouseWheel` 解析和那两处 `request_repaint()`；
     - 每张通知卡片用 `card_frame` + `clickable_card` + `Label::wrap()` + 清除按钮，零绝对坐标。
  2. **删除 `crates/nekoland-shell/src/ui.rs` 中的 `NotificationCenterMetrics`**；`bridge/notification_center.rs` 切换 `run_surface`。
- **验证**：单测覆盖空态、多应用分组折叠/展开、20 条通知滚动不压月历、翻月点击、静止 `repaint_delay == Duration::MAX`。

---

### E-11：重写 `PowerDialog`（含确认对话框）

- **背景**：`crates/nekoland-ui/src/power_dialog.rs:128` 硬编码 88×88 按钮忽略 Compact 72×72，缺失图标，全部手算坐标。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/power_dialog.rs`：
     - 签名统一到 `paint_power_dialog(ui, view: &PowerDialogView, icons: &mut IconCache, out: &mut UiOutput)`；
     - **主电源框**（spec 07 §12）：居中标题 + 水平一行 4 个 `tile_button`（锁定/睡眠/重新启动/关机），上方系统图标、下方文字；尺寸按 `Density` 取 `72×72`（Compact）或 `88×88`（Comfortable），关机按钮用 `danger-soft` 底 + `#FF7A7E` 前景；
     - **确认框**（spec 07 §5.1）：标题 + 说明文字 + 水平等宽“取消”/“确认”两按钮；
     - 键盘焦点由 `view.focus` 与 `paint_focus_ring` 统一渲染，不调用混乱的 `response.request_focus()`。
  2. `bridge/power_dialog.rs` 切换 `run_surface`，按 `out.content_rect` 屏幕居中定位并回写 `set_ui_rect`；清理 `shell/src/ui.rs::power_dialog_panel` 的固定宽高假设（仅在未回写前提供约束或居中计算）。
- **验证**：单测覆盖主框/确认框 × Compact/Comfortable、4 按钮图标与尺寸断言、方向键/回车/Esc 与真点击。

---

## 5. Wave 4：常驻与全屏层迁移（标题栏、顶栏、切换器、Launchpad、窗口列表、OSK）

### E-12：重写 `TitleBar` 与 `TopBar`

- **背景**：`title_bar.rs:98-108` 长标题压右侧按钮；`lib.rs:215-420` 顶栏算两遍右侧各状态项宽度，重复 7 次 `item + widget + focus_ring + hover-switch`。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/title_bar.rs`：
     - 保留 shell 提供的外框尺寸与 `title_bar_button_rects`（`close_hit` / `maximize_hit`，spec 07 §2.9 C 类硬几何，与窗口拖动/双击判定共享）；
     - 顶部圆角 10、底部直角 0（spec 07 §3.2）；
     - 左侧区域（`0 .. buttons.maximize_hit.x`）用流式 `ui.horizontal_centered` 排应用图标 + `egui::Label::new(&view.title).truncate()`，彻底杜绝长标题覆盖最大化/关闭按钮；
     - 保留标题栏拖动 `Sense::click_and_drag()` 区域与两按钮 `Response` 登记。
  2. 重写 `crates/nekoland-ui/src/lib.rs` 里的 `paint_top_bar`（建议拆出独立 `crates/nekoland-ui/src/top_bar.rs`）：
     - 签名统一到 `paint_top_bar(ui, view: &TopBarView, icons: &mut IconCache, out: &mut UiOutput)`，删除 `track_hover: bool` 参数；
     - 使用 `sides_row`（`Sides::new().height(bar_height).shrink_left().truncate()`）：
       - 右侧先排状态项（从右到左依次：时钟、控制中心图标、电量、Wi-Fi、输入法、屏幕键盘，只渲染存在数据的项），只需算一次自然宽度；
       - 左侧排系统标志、应用名（加粗，自动截断）、“窗口”，绝不侵入右侧状态项；
     - 抽成统一 `top_bar_item` 辅助，处理按下态底色、焦点框、点击与“已有菜单打开时悬停切换菜单”（07 §2.3）。
     - 注：刘海避让按 `docs/plan.md` 仍推迟到 Asahi 支持后，本次不额外扩 scope。
- **验证**：单测覆盖极窄宽度下的长窗口标题（标题栏）与超长应用名（顶栏）均不与右侧按钮/状态项重叠；菜单悬停切换测试通过；拖动窗口时标题栏重画次数不变（07 §3.2）。

---

### E-13：重写 `Switcher` 与 `Launchpad`

- **背景**：`switcher.rs` 与 `launchpad.rs` 目前全手算绝对坐标，且 `bridge` 要二次推导缩略图/图标位置。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/switcher.rs`：
     - `panel_frame` 包裹 `ui.horizontal` 居中卡片条，每张卡片用 `card_frame` + `clickable_card` 排布顶部缩略图占位槽（宽/高按比例分配）、中部应用图标槽、底部截断标题；
     - 将缩略图与图标的真实槽位矩形写入 `Widget.icon_rect`（或 `SwitcherView` 对应的槽位输出），让 `bridge/switcher.rs` 直接消费，删除重复的 `SwitcherCardMetrics` 坐标推导。
  2. 重写 `crates/nekoland-ui/src/launchpad.rs`：
     - 用 `ui.vertical_centered` 组织顶部全圆角搜索框（`TextEdit::singleline`，保持 `text_cursor.blink = false` 与首次打开聚焦）、中间 7×5（横屏）或 5×6（竖屏）应用网格（`split_columns` 嵌套行布局，图标下方用 `Label::truncate()` 替代手算截断）、底部页码圆点行；
     - 保留 `LaunchpadView::apps_revision`（spec 13 R-PERF-10，不每帧重 hash `apps`）；
     - 保留 `LaunchpadDrag` 横向跟手翻页偏移与拖拽排序/右键菜单语义（背景 `Sense::click_and_drag()` 必须通过 `UiBuilder::sense` 在子图标之前注册，避免盖住应用图标点击）；
     - 每个应用图标的准确 `icon_rect` 由布局直接产出并登记进 `Widget.icon_rect`，供 `bridge/launchpad.rs` 叠放高清应用图标纹理。
- **验证**：单测覆盖空态、多页翻页、搜索过滤、图标 `icon_rect` 均在对应 cell 内且互不重叠、右键菜单弹出、静止零唤醒。

---

### E-14：重写 `WindowList` 与统一 `Osk` 到 `UiOutput`

- **背景**：`window_list.rs:136` 用 `truncate(&entry.title, 46)` 盲截字符；`osk.rs` 布局归 shell 是 spec 07 §2.3 例外，无需改布局，只需统一到 `UiOutput` 签名。
- **要做什么**：
  1. 重写 `crates/nekoland-ui/src/window_list.rs`：
     - 空态（“没有打开的窗口” + “打开 Launchpad”按钮）用 `ui.vertical_centered` 居中流式布局；
     - 非空态背景点击使用 `UiBuilder::sense` 预注册在卡片前，不再手写 `!entries.any(|e| e.rect.contains(pos))`；
     - 每张卡片严格按 shell 给出的 `entry.rect`（spec 07 §2.9 B 类硬几何）用 `ui.new_child(UiBuilder::new().max_rect(...))` 放置底部居中的 `Label::new(&entry.title).truncate()`（按 `entry.rect.width()` 真实字宽截断，删除 `fn truncate` 字符盲截）以及右上角 `×` 按钮（触屏常显、非触屏悬停显）。
  2. 更新 `crates/nekoland-ui/src/osk.rs`：
     - 保持全部按键几何由 `OskView`（来自 shell）决定；
     - `OskView` 改用 `HashF32`/`HashRect` 派生 `Hash`（删手写 35 行 `impl Hash`），绘制签名统一到 `paint_osk(ui, view, icons, out)`。
- **验证**：`window_list` 覆盖空态、多窗口、长 CJK 标题截断、触屏/键鼠 `×` 显示差异与真点击；`osk` 保持全部现有 m4 键盘测试全绿。

---

## 6. Wave 5：管线收口与全量清理

### E-15：统一 `bridge/ui_pipeline.rs`，删除 13 个 `OutputUi` 旧包装与手写 Hash

- **背景**：`ui_output.rs` 存在 13 个几乎一致的包装、`bridge/` 存在 14 份平行复制流水线、`bridge/top_bar.rs:74-75` 每帧无条件构造两次 `TopBarState`。
- **要做什么**：
  1. 新增 `crates/nekoland/src/bridge/ui_pipeline.rs`，收口所有界面块的公共流水线：
     - `ensure_surface` → 计算唯一一次 `View` hash（`DefaultHasher` 仅此 1 处）→ 判定 `dirty || view_hash != Some(hash) || has_input()` → `OutputUi::run_surface` → 按 `PaintResult.pixels` 更新纹理与 `paint_hash` → 按定位策略计算屏幕 rect 并在变化时 `Shell::set_ui_rect` → 统一处理 `repaint_delay` 三分支（`ZERO` / 有限 / `MAX`）→ 通过唯一出口转发 `UiActionMsg`（spec 02 R-ECS-11）。
  2. 把全部 14 个 `bridge/{top_bar,control_center,notification_center,banner,menu,osd,power_dialog,title_bar,switcher,launchpad,window_list,osk}.rs` 迁到 `ui_pipeline.rs`，每个 bridge 文件只保留“从 World 拍快照拼 `View`”和“定位/合成元素组装”。
  3. 修复 `bridge/top_bar.rs`：只构建一次 `TopBarView` 并做 hash，不再在 `needs_ui == false` 时构建第二遍。
  4. 删除 `crates/nekoland/src/ui_output.rs` 中全部 13 个旧 `pub fn top_bar / control_center / ...` 包装及 `run` / `run_at` 旧 7 参数签名；全量清理 `nekoland-ui` 与 `ui_output.rs` 中的 `#[allow(clippy::too_many_arguments)]` 与 `track_hover: bool` 死参数。
  5. 确认 `nekoland-ui` 中不再有手写 `impl Hash`（`LaunchpadView` 通过包装保留 `apps_revision` 快速 hash）。
- **验证**：全 workspace 编译、clippy、测试全绿；`shell_write_api` 白名单测试与 `UiActionMsg` 唯一构造点测试通过。

---

### E-16：全量门禁、结构计数审计、截图与唤醒复测

- **验收清单（全部通过后才算 E 阶段完成）**：
  1. **构建与静态检查**：
     ```sh
     cargo fmt --check
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test --workspace -- --test-threads=1
     ```
  2. **结构边界审计**：
     - `nekoland-shell/src/ui.rs` 及 `ui/menu.rs` 不再含 `ControlCenterMetrics`、`OsdMetrics`、`NotificationCenterMetrics`、`BannerMetrics`、`MenuModel::width/height/wifi_row_*`；
     - `shell_write_api` 白名单保持 13 项（零新增）；
     - `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l` == 1；
     - `nekoland-ui` 中 `#[allow(clippy::too_many_arguments)]` == 0；
     - `ui_output.rs` 仅剩 `run_surface` 单一绘制入口；
     - `nekoland-ui` 8 个 A 类页面业务文件中不再存在手算绝对坐标（所有自定义绘制均封装于 `widgets/`）。
  3. **真实视觉截图验收（spec 11 §6）**：
     - 在 1x 与 1.5x 缩放下打开 `target/test-artifacts/` 中的实际 PNG，逐个核对：顶栏、菜单（含 Wi-Fi 密码）、控制中心（Main/Network/不可用态）、通知气泡、通知中心、OSD、电源对话框、标题栏（含长标题）、Launchpad、窗口列表、切换器；
     - 确认零重叠、零溢出、零截断错位、锚点对齐。
  4. **零唤醒与性能复测（spec 11 §5、13 R-PERF-*）**：
     - 顶栏、控制中心、通知中心、Launchpad、窗口列表打开静止与关闭静止时 `loop_iterations` 不增长、`armed_timers` 无 `UiRepaint`；
     - 将最新数据记入 `docs/metrics.md`。

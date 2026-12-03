---
name: nekoland-egui
description: 在 nekoland 里写或改 egui 内置界面时使用：顶栏、菜单、控制中心、通知、Launchpad、窗口列表、窗口标题栏、屏幕键盘、OSD 的绘制函数和 View，把输入转换成 egui 事件，用 egui_glow 画进离屏纹理，重画调度和零唤醒要求。给出钉死的 egui 0.37 的 API 名字、字体、触摸、多 pass、重画延迟的已核实写法，以及三层分工（shell、ui、bin）。动 crates/nekoland-ui、crates/nekoland 里的 ui_*.rs 和 bridge 之前先读。
---

# egui（nekoland）

egui 0.37 的 API 和网上的教程有出入。先看源码，不要凭记忆。界面的需求和视觉规范以 `docs/spec/07-ui.md` 为准，这里只记写代码时的要点。

## 1. 版本和源码

- `egui`、`egui_glow`、`epaint` 都钉死在 `=0.37.0`，`default-features = false`（根 `Cargo.toml`）。
- 本地源码：

  ```
  ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui-0.37.0/src
  ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui_glow-0.37.0/src
  ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/epaint-0.37.0/src
  ```

- 找 API：`grep -rn "pub fn 名字" <上面某个目录>`。
- `egui` 的 `default = []`，内置字体在 `default_fonts` feature 里，我们没开。**没有任何内置字体**。字体用 `Context::set_fonts(FontDefinitions)` 加载（`context.rs:2505`）。字体没加载完就不要画界面（现有代码用 `fonts_loaded` 判断）。

## 2. 先读的 spec

| 内容 | 读 |
|---|---|
| 框架、渲染方式、输入、尺寸、视觉规范 | `docs/spec/07-ui.md` §2（尤其 §2.2 渲染、§2.3 输入、§2.9 三层分工） |
| 各个界面的内容 | `docs/spec/07-ui.md` §3 以后 |
| 屏幕键盘（触点不交给 egui） | `docs/spec/08-osk.md`，`07-ui.md` §2.3 |
| 重画和零唤醒 | `docs/spec/04-render.md`、`01-architecture.md` R-LOOP-* |
| 截图测试和字体 | `docs/spec/11-testing.md` §6 |

## 3. 三层分工（07 §2.9，R-CRATE-3）

| 层 | 做什么 | 不做什么 |
|---|---|---|
| `nekoland-shell` | 状态、规则、会影响布局的几何（尺寸档、矩形）；处理 `UiAction` | 不依赖 egui |
| `nekoland-ui` | 纯绘制函数：`fn xxx(ui: &mut egui::Ui, view: &View, out: &mut UiOutput)`；`View` 派生 `Hash` 和 `PartialEq` | 不持有 `Context`，不碰 World，不决定尺寸、不写状态 |
| `nekoland`（bin） | 每个输出一个 `Context`；从 World 拼 `View`；转换输入；决定何时重画；用 egui_glow 画进纹理；把 `UiOutput` 交回 shell | 不决定界面长什么样 |

- 上表和 07 §2.9 的签名 `fn xxx(ui: &mut egui::Ui, view: &View, out: &mut UiOutput)` 是 plan U0-13 要改到的样子。现有代码还没改：`UiOutput` 不存在，绘制函数是 `paint_control_center(ui, state, density, theme, widgets, clicked, track_hover)` 这种形状，`UiScale` 组件也还没有。新写的代码按目标写，改旧代码时顺手往目标靠，不要照着旧形状再写一个。
- 尺寸只在 shell 里定义一份（`nekoland_shell::ui::UiMetrics`、`Density`）。`nekoland-ui` 里不要再写一份 28 / 36 / 44 之类的常量。
- 控件被触发后写 `UiAction`，由 shell 的 system 处理。ui 层不直接改状态。
- 签名手写 hash 是错的做法：`View` 派生 `Hash`，用它判断要不要重画。

## 4. 0.37 的 API（已核实）

| 要做的事 | 写法 |
|---|---|
| 跑一帧 | `ctx.run_ui(raw_input, \|ui: &mut egui::Ui\| { … }) -> FullOutput`（`context.rs:950`）。闭包拿到的是 `&mut Ui`，不是 `&Context`。分步版是 `begin_pass` / `end_pass`（`:1223`、`:2926`） |
| 去掉背景和边距 | `egui::Frame::NONE`、字段 `corner_radius`（`containers/frame.rs:122`、`:161`）。旧教程里的 `Frame::none()`、`rounding` 在 0.37 里没有了 |
| 转成三角形 | `ctx.tessellate(full_output.shapes, full_output.pixels_per_point)`（`context.rs:3358`） |
| 设缩放 | 输出的缩放写进 `RawInput.viewports[id].native_pixels_per_point`，`zoom_factor` 保持 1.0。见下面「缩放和 ViewportId」 |
| 下一次重画 | `ctx.request_repaint_after(d)`（`:2179`）；结果读 `FullOutput.viewport_output` 里这块界面自己的 `ViewportId` 那一项的 `repaint_delay`（`viewport.rs:1303`） |
| 画到 GL | `egui_glow::Painter::new(gl: Arc<glow::Context>, shader_prefix: &str, shader_version: Option<ShaderVersion>, dithering: bool) -> Result<Painter, PainterError>`（`painter.rs:141`），现有调用是 `Painter::new(Arc::new(gl), "", None, false)`（`ui_renderer.rs:39`）；`paint_and_update_textures(screen_size_px, pixels_per_point, primitives, &mut textures_delta)`（`:356`），调用前要先清屏；用完 `destroy()`（`:719`） |

### 缩放和 ViewportId（07 §2.1、§2.2）

- **不要用 `ctx.set_pixels_per_point` / `set_zoom_factor` 设输出缩放。** 它们改的是整个 `Context` 共用的 `zoom_factor`，要等下一次最外层 `begin_pass` 才生效。生效的那一 pass 里，egui 会把 `screen_rect` 按新旧比例缩放（源码注释自称 "a bit hacky"），那一帧排出来的版面尺寸不对（`context.rs:479`–`496`、`:2720`、`:2761`）。
- 正确做法：每次 `run_ui` 都在 `RawInput.viewports` 里给这块的 `ViewportId` 填 `ViewportInfo { native_pixels_per_point: Some(输出缩放), .. }`，不动 `zoom_factor`。实际的 `pixels_per_point = zoom_factor × native_pixels_per_point`（`:496`）。
- 现有代码是错误示范，不要照抄：`ui_output.rs:84` 调了 `set_pixels_per_point`，`:165` 把 `ctx.pixels_per_point()` 当成 native 值填回去。在 pass 外，`ctx.pixels_per_point()` 读的是 `ViewportId::ROOT` 的输入，因为没有在跑的 viewport 时 egui 退回 ROOT。现在它能用，是因为 ROOT 从来没跑过。
- **任何界面块都不要用 `ViewportId::ROOT`。** `end_pass` 会删掉父 viewport 是刚结束那个、这一 pass 又没被用到的 viewport（`context.rs:3245` 起）。我们的块没有登记父 viewport，默认父是 ROOT。所以只要有一块用 ROOT 跑一次，其他块的 viewport 状态（指针位置、重画计时、焦点）就会全部被清掉。块的 id 用 `ViewportId::from_hash_of(SurfaceKey)` 这类稳定值（`ui_output.rs:122`）。

### 多 pass

`run_ui` 的闭包**通常只跑一次，但调了 `ctx.request_discard()` 之后会再跑**，最多 `Options::max_passes` 次，默认 2（`context.rs:925`、`:2309`）。

- 闭包里不要有一次性的副作用：不要在闭包里直接 `emit`、递增计数、消费事件队列。要先写进 `UiOutput`，闭包跑完以后再统一处理。
- 同一个 `View` 在两个 pass 里要画出一样的结果。

### 触摸

- `Event::Touch` 是「**附加**」事件：doc 要求在 `PointerMoved`、`PointerButton`、`PointerGone` 之外**再**发（`data/input/event.rs:146`）。egui 自己的 touch 状态只用来识别多指手势。
- spec 07 §2.3 规定：主触点转换成 `PointerMoved` / `PointerButton`，同时发 `Touch`；其他触点只发 `Touch`。doc 里把 `PointerGone` 也列在要配合发的事件里，触点抬起后要补发，让 egui 知道指针离开了。
- 坐标要换算成「界面块内」的逻辑坐标再交给 egui，不要把屏幕坐标直接给它（plan U0-13 里列的控制中心 bug 之一）。
- 长按：触点按住 450 ms 不动，合成器给 egui 补发一次右键的按下和抬起，并取消这次点击（07 §2.3）。所以控件只处理右键（`response.secondary_clicked()`、`context_menu`），不要自己在 egui 里计时判断长按。
- 悬停只能当装饰，不能承载功能：每个操作都要在触摸和键鼠上都能做（R-UI-2，07 §13 有逐项对照表）。

### 键盘和文本框（07 §2.3、§2.7）

- 菜单、弹出面板、对话框、Launchpad 打开时，键盘焦点是 `FocusTarget::Internal`，按键转成 `Event::Key`，文字转成 `Event::Text` 交给 egui（现有代码在 `bridge/ui_input.rs`）。Tab 和方向键移动焦点，回车或空格触发，Esc 关最上层。
- 键盘焦点框只在用键盘移动焦点时画（2 px `accent`），指针和触摸操作时不画。
- 文本框用 `TextEdit`。密码框加 `.password(true)`，内容不进日志（R-LOG-1），也不经过 fcitx5。`tracing` 里不要打印任何用户输入的文字。

### 重画和零唤醒

- 结果里的 `repaint_delay`：`ZERO` → 写 `RedrawRequest`，跟着下一帧重画；有限且大于 0 → arm 一个一次性 `UiRepaint` timer；`Duration::MAX` → disarm（spec 07 §2.1）。画面静止时必须是 `MAX`，否则违反 R-LOOP-2。
- **不要**每帧调 `ctx.request_repaint()`。动画（`animate_bool` 之类）会自己请求重画，动画结束就会停。验收用唤醒测试（spec 11 §5）。
- `View` 的 hash 没变、也没有新输入事件时，不要跑 `run_ui`，直接复用上一张纹理。
- `UiOffset`、`UiOpacity`、`UiScale` 变化只改合成，不重画 egui（07 §2.2）。

## 5. 画到离屏纹理（07 §2.2）

现成的写法在 `crates/nekoland/src/ui_renderer.rs`，改它之前先读完。注意其中一点是错的：现在每个界面块各建一个 `Painter`，要改成每个输出一个（plan U0-13）。

- **Painter 和 `Context` 一一对应，也就是每个输出一个，不是每个界面块一个。** egui 的纹理增量（`FullOutput.textures_delta`：字形图集、新字形、`load_texture` 加载的图标）在一个 `Context` 里只发一次，哪一块正在跑就发给哪一块（`epaint/src/textures.rs:102`、`context.rs:3162`）。Painter 各自维护一张纹理表（`egui_glow/src/painter.rs:97`）。如果每块一个 Painter，后跑的块拿不到图集，egui_glow 只会打一条 `Failed to find texture` 的警告，画出来没有字。
  - 实测：同一个 `Context` 先跑顶栏，再跑控制中心。顶栏收到 `Managed(0) whole [2048, 32]`，控制中心收到的是空集。
  - 做法：界面块只持有自己的 `GlesTexture`。画哪块就绑定哪块的纹理，用这个输出共用的 Painter 画，每次 `run_ui` 的 `textures_delta` 都交给它。
  - Painter 不跨输出共用，因为各个 `Context` 都有 `Managed(0)`，会冲突。

- 不开 smithay 的 `renderer_glow`（它用 glow 0.16，egui_glow 用 glow 0.17，类型对不上）。用 `smithay::backend::egl::get_proc_address` 自己建 glow 0.17 的 `Context`，在 `GlesRenderer::with_context` 里调用 `Painter`。
- 只画离屏纹理：把界面块的 `GlesTexture` bind 成 framebuffer 再画，不在 smithay 的渲染 pass 中间插 GL 调用。纹理格式 `Fourcc::Abgr8888`。
- 画完把 `UNPACK_ALIGNMENT` 设回 4（egui 会留成 1，影响 smithay 之后的纹理上传）。
- egui 输出预乘 alpha 的颜色，和 smithay 的混合方式一致。
- 画出来的结果上下颠倒，合成时用 `Transform::Flipped180`。
- `textures_delta` 要交给 `paint_and_update_textures`，它会先上传再画、画完再释放。自己拆开做时，上传在画之前，`free` 在画之后（`data/output.rs` 的注释）。

## 6. 容易出错的地方

- 一个输出一个 `Context` 和一个 `Painter`，不要全局共用一个，也不要每个界面块各建一个（07 §2.1、§2.2）。窗口标题栏也一样：每个窗口一个界面块，不是每个窗口一个 egui 实例。同一个输出上的界面块共用这个 `Context`，各块用自己的 `ViewportId` 分别 `run_ui`，这样字体、字形图集和键盘焦点可以共享。`RawInput` 里用 `viewport_id` 指明是哪一块（`data/input/raw_input.rs:20`）。
- `FullOutput.viewport_output` 是按 `ViewportId` 分的表（`data/output.rs:39`），每块的 `repaint_delay` 要从它自己的 `ViewportId` 那一项里取，不要都读根 viewport。
- 窗口的 `Rect` 和界面块的矩形由 shell 决定。ui 层把实际用到的矩形写进 `UiOutput`，bin 用 `Shell::set_ui_rect` 写回（02 §6），不要自己改 World。
- 顶栏的菜单是独立的弹出层，不画在顶栏的纹理里（plan U0-13）。
- 字体：测试时不扫描系统字体，只加载 `crates/nekoland/tests/fonts/` 里的测试字体，不然截图不稳定（spec 11 §6）。
- 触摸目标要够大：常驻元素在有触摸屏的输出上用宽松尺寸（07 §2.4）。
- 视觉上的硬规则：不用 Apple 的素材，包括标志、SF 字体、SF Symbols、macOS 图标和壁纸（R-UI-3）；不做实时背景模糊，要模糊就用预先模糊好的壁纸（R-UI-5）；文字和底色的对比度不低于 4.5:1（R-UI-6）。

## 7. 验证

- ui 的绘制函数尽量写成「给定 `View`，画出来的结果可断言」，单元测试直接 `ctx.run_ui` 一帧，检查 `UiOutput` 和 `FullOutput`。不需要 GL，也不需要启动合成器（07 §2.9「测试也按三层分」）。
- 新控件要登记矩形、文字和动作（07 §2.8），IPC `dump` 的 `ui` 数组靠它。集成测试按文字找控件，再点它矩形的中心。
- 界面改动要跑截图测试，并打开 `target/test-artifacts/` 里的实际截图看一眼（spec 11 §6）。
- 改了重画逻辑，要跑唤醒测试，确认画面静止时 `loop_iterations` 不增长、`armed_timers` 没有 `UiRepaint`。
- 提交前：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。

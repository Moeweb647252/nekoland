# 13 性能与资源预算

> 版本 v0.1，2026-12-09。汇总渲染/GPU（Panfrost Mali-G57 & Asahi）、高频输入与 ECS 调度、离屏 UI 与内存（RSS）、D-Bus/I/O 与构建产物的硬性性能契约，配合 [`../plan-performance.md`](../plan-performance.md)（P-01 到 P-22）实施。

## 1. 目标与边界

本规格面向两类核心硬件：

- **平板（主目标）**：ARM64，Mali-G57（Mesa Panfrost，TBDR 架构，UMA 统一内存），DSI `1200×2000@90Hz`（默认横屏 `2000×1200@90Hz`，1.5× 缩放）。
- **笔记本（次目标）**：Apple Silicon MacBook Air（Mesa Asahi，TBDR 架构，UMA），`2560×1600@60Hz`（2.0× 缩放）。

原则：

1. **不以牺牲正确性或规格视觉为代价**：`R-RENDER-1`（锁屏隔离）、`R-RENDER-3`（全屏直出）、`R-RENDER-4`（无 damage 不提交）、`R-LOOP-1/2`（静止零唤醒）、`R-POWER-1`（熄屏零唤醒）、`R-CRATE-1/2/3`（crate 边界）与 `R-ECS-6`（`Shell` 13 个写接口白名单）全部保持不变。
2. **所有优化可度量、可回归**：每条硬性要求对应明确的自动化测试、基准或真机度量项，验收结果记入 `docs/metrics.md`。
3. **跨章变更先确认**：本规格中有少量条款细化或补充了既有章节（见 §8 跨章对照表）；在用户确认并单独以 `spec:` 提交之前，不修改依赖这些条款的产品代码。

---

## 2. 渲染、GPU（TBDR）与 DRM/KMS

### 2.1 DRM 硬件平面、直出与捕获

- **R-PERF-1（硬件平面与直出通路）**：
  1. **硬件光标平面**：所有光标元素（包括客户端 `CursorImageStatus::Surface`、默认箭头光标、命名光标与虚拟触控板软件光标）必须带 `Kind::Cursor`，使 `DrmCompositor` 能够将其分配到 DRM cursor plane；仅移动光标时不得退化为整屏主平面 GPU 合成。
  2. **主平面格式与直出**：`DrmCompositor` 的主平面格式候选顺序必须优先不透明格式 `[Fourcc::Xrgb8888, Fourcc::Argb8888]`，确保全屏 `Xrgb8888` 客户端在 `FrameFlags::DEFAULT` 下满足主平面格式匹配条件。
  3. **Scanout dmabuf feedback**：tty 后端必须按 04 §7.3 查询 primary plane 支持的格式/modifier，在 `DmabufFeedback` 中配置 `TrancheFlags::Scanout` 偏好 tranche；前台窗口进入/退出全屏时更新其 per-surface feedback（`debug.linear_buffers = true` 时仍仅暴露 `Modifier::Linear`）。
  4. **Overlay 平面资格**：可见的全屏客户端 surface、无圆角裁剪的独立客户端主 surface 及视频 subsurface 应标记 `Kind::ScanoutCandidate`，允许 `DrmCompositor` 尝试分配硬件 overlay plane。
  5. **按需捕获与零拷贝优先**：`TtyOutput` 的离屏 `capture` 纹理必须延迟到存在截图请求或活跃 `ext-image-copy-capture` 会话时才分配，捕获结束且无会话后允许释放；`ext-image-copy-capture` 在 tty 后端应优先声明并支持 dmabuf 缓冲约束，仅在客户端选择 `wl_shm` 时退回读回路径。

### 2.2 TBDR 友好的离屏 egui 绘制

- **R-PERF-2（离屏 FBO 持久化与真清屏）**：
  1. 每个 `UiTexture` 持久化绑定自己的 GL FBO，仅在纹理首次创建或尺寸变化时创建/校验一次 FBO，纹理销毁时删除；**禁止**每次 egui 重画都执行 `glGenFramebuffers` + `glCheckFramebufferStatus` + `glDeleteFramebuffers`。
  2. 离屏重画清屏必须使用 `glClearColor(0, 0, 0, 0)` + `glClear(GL_COLOR_BUFFER_BIT)`（在无 scissor 裁剪的完整 FBO 上执行），不得用绘制透明四边形替代清屏，保证 Panfrost / Asahi 等 TBDR GPU 丢弃旧 tile 而不是从 DRAM 读回整张纹理。
  3. 同一帧内重画多个界面块时，不得在每块之间强制 `glFinish()`；仅在脱离 egui GL 上下文前恢复 Smithay 所需状态（包括 `UNPACK_ALIGNMENT = 4` 与默认 FBO 绑定）。

### 2.3 紧凑离屏纹理、不透明遮挡剔除与 1/8 模糊壁纸

- **R-PERF-3（最小包围盒与遮挡剔除）**：
  1. **OSK 紧凑表面**：屏幕键盘的离屏纹理与渲染矩形必须紧贴可见内容包围盒（`keyboard`、`form_options` 与激活 `alternate` 候选条的并集），不得为透明空白区分配全屏纹理；每次按键仅产生该包围盒内的重画与 damage。
  2. **电源对话框分离压暗**：电源对话框的半透明全屏压暗层必须由 1×1 `SolidColorBuffer` 承担，egui 离屏纹理仅覆盖居中对话框面板区域；点击面板外部由现有 `TouchOwner::Dismiss` 处理。
  3. **不透明区域声明**：普通壁纸、模糊壁纸（不透明度为 1.0 时）以及完全不透明的界面块必须以不透明格式（`Xbgr8888`）导入或显式向 `TextureRenderElement` 声明满尺寸 `opaque_regions`，使 Smithay `OutputDamageTracker` 跳过无用清屏、关闭 `GL_BLEND`，并在 Launchpad / 窗口列表以 100% 不透明度铺满屏幕时遮挡剔除底层的窗口、标题栏与原壁纸。
  4. **1/8 模糊壁纸**：模糊版壁纸在 `loader` 线程降采样至 1/8 分辨率并模糊提亮后，**直接以 1/8 物理尺寸上传为 GPU 纹理**（单屏约 150–256 KiB），由合成器渲染时通过 GL 线性采样（`GL_LINEAR`）放大铺满输出，禁止在 CPU 上放大回全屏分辨率；且普通壁纸与模糊壁纸的缓存键必须互相独立、互不驱逐。

### 2.4 稳定的 Damage 标识、Shader 与动画隔离

- **R-PERF-4（精确 Damage 与零多余重画）**：
  1. **持久化 Shader 元素**：贴边预览框（`push_snap_preview`）必须在 `UiRuntime` 中持久化 `PixelShaderElement`，仅在几何矩形或强调色变化时调用 `resize` / `update_uniforms`，禁止每帧新建 `ElementId`。
  2. **唯一实例 `ElementId`**：同一帧中多个窗口的缩放抓手（`builtin:grip`）或共享同一图标纹理的多个窗口/卡片，必须各自拥有独立稳定的 `ElementId`（按 `(窗口或槽位实体, 用途)` 绑定），仅底层 `GlesTexture` 共享，防止单实例移动污染其余实例的 damage 区域。
  3. **动画期零 egui 重画**：界面块在开合、位移动画或关闭淡出（含菜单 100 ms `UiOpacity` 淡出）期间，只更新合成参数，**不得**清除 `view_hash` 或重新标脏 egui；菜单在 `open.or(closing)` 期间保持其纹理不变，仅在完全关闭并移除 surface 后清理。
  4. **无视觉变化跳过 FBO 绘制**：对不追踪悬停（`track_hover == false`）的界面块，在无按键/触点按下态时收到纯 `PointerMoved` 不得标脏重画；即便为了处理事件执行了 `egui::Context::run_ui`，若输出的 `shapes`（及 `textures_delta`）与上次完全一致，应跳过 GPU FBO 绘制与 `ElementId` 更新。
  5. **圆角裁剪与 VirtualPad Shader 轻量化**：
     - `CLIPPED_SURFACE_SHADER` 必须先检查 `coords_geo` 边界再执行 `texture2D` 采样；`ClippedSurfaceRenderElement` 不得在每次 `draw()` 时反复堆分配 uniforms；当窗口内部存在大片 `opaque_regions` 时，应将内部不透明区域与圆角边缘分离或仅对非不透明圆角区域覆盖自定义 shader（保留 04 §9 / 07 §3.4 规定的非全屏圆角外观）。
     - VirtualPad 的静态视觉（圆角外框、边框、中心死区环、8 方向辐线）应烘焙进静态 atlas 纹理；无触碰且无激活/锁定扇区、无进度环时，空闲 pad 仅渲染 1 张静态纹理（0 次 SDF shader 绘制）；激活时用条件短路跳过无用的 `exp2`/掩码除法。

---

## 3. 内存（RSS）与缓存生命周期

- **R-PERF-5（动画无关的图标缓存）**：
  1. Launchpad、标题栏和窗口切换器向 `UiRenderCache` 请求图标纹理时，缓存键必须使用**未受动画缩放影响的稳态目标物理尺寸**（或量化档位，如 `32 / 48 / 64 / 96 / 128 px`），动画缩放完全交给 `RescaleRenderElement` 在 GPU 侧完成；弹簧动画期间不得产生额外解码请求。
  2. `UiRenderCache` 命中路径必须就地更新 LRU（`get_mut`），禁止先 `remove` 再 `insert`；`trim_to_limit()` 只在新纹理入库时调用，不在每次渲染命中时全表扫描。

- **R-PERF-6（有界 UI 内存与零泄漏）**：
  1. **字形图集上限**：`OutputUi` 传给 `egui` 的 `max_texture_side` 必须封顶在 `2048`（且不超过 `GL_MAX_TEXTURE_SIZE`），并与 `config.debug.text_cache_mb` 预算对齐，避免 Mesa 16384 宽度导致单输出字形图集膨胀到 16–32 MiB UMA 内存。
  2. **无 `TitleBar` viewport 泄漏**：在不违背 07 §2.1（禁止运行 `ViewportId::ROOT`）的前提下，标题栏不得为每个已销毁的窗口实体永久遗留 `egui::Context` viewport 状态与 `epaint` galley 缓存；标题栏应使用可复用的固定/池化 `ViewportId`，在窗口销毁时回收槽位。
  3. **字体加载去重与按需映射**：`loader` 线程启动与重载字体时，只构建一次字体数据库（单次扫描）同时产出 `FontSet` 与 `FontSelection`；同一字体文件（如 `.ttc` 或可变字体）只 `mmap` 一次并共享 `Arc`；中文字体在粗体家族中若未显式配置独立粗体或内存预算受限时允许回退到 `cjk_regular`（不默认强制加载第二份 20 MiB CJK TTC）。
  4. **测试字体不进入发布产物**：内置的 `DejaVuSans.ttf`（约 742 KiB）仅在测试或显式启用测试字体特性时编入，不得无条件打进 release 二进制 `.rodata`。

---

## 4. ECS、高频输入与主循环热路径

- **R-PERF-7（高频输入零级联误报）**：
  1. 将 `last_activity: Duration` 从 `Power` 资源拆分到独立资源 `LastActivity(Duration)`；`UserActivity` 只写 `LastActivity`（仅在 `PowerState::Dimmed` 唤醒回 `Active` 时才写 `Power`），确保 90–120Hz 输入期间 `Res<Power>` 保持不变，不触发 `layout_work_areas`、`derive_window_states`、`sync_ui_surfaces`、`drive_output_power` 级联。
  2. 窗口拖拽 `MoveWindow`、分屏比例 `SetSplitRatio`、点击激活 `InteractedWith`、`Destroyed` 与 `export_configures` 在写 `OutputStage` / `PendingTransaction` 或执行 `Commands::remove` 前必须先判等或判存（`Has<T>` / `set_if_neq` / 值确实变化时才 `DerefMut`），消除空操作导致的 `Changed` 传播与无用实体命令。
  3. `VirtualPad` 状态变化仅向 `virtual_pad.active_output` 发出重画请求，不得广播到所有输出。

- **R-PERF-8（缓存命中与渲染顺序、零重复树构建）**：
  1. `nekoland-shell` 在内部维护每输出的可见窗口有序缓存（例如 `VisibleWindowOrder` 资源，按 `OnOutput`、`OutputStage`、`ParentWindow`、`Stacking`、`Unmapped` 变化增量/按需刷新），供 `visible_window_order`、`touch_owner`、`pointer_owner` 直接只读访问，**禁止**在每次指针移动或触摸事件里重建 `WindowTree`。
  2. `touch_owner` / `pointer_owner` 中的弹出层、UI 表面与窗口命中优先单趟比较取最上层，减少临时 `Vec` 收集与 `world.try_query()` 构造次数。
  3. VirtualPad 与画布触控板的相对指针移动，单次事件最多执行一次 `focus_under` 命中，并合并 `pointer.motion` 与 `pointer.relative_motion` 为单次 `wl_pointer.frame()`。
  4. libinput 转发给客户端的触摸移动不得在逐 slot 回调中额外发送 `wl_touch.frame()`，统一由 `InputEvent::TouchFrame` 成批提交（仅 IPC 单步注入路径自行补发 `frame`）。

- **R-PERF-9（VirtualPad 零抖动输入路径）**：
  1. `VirtualPad::on_touch_*` / `tick` 不得预先计算随后被丢弃的 4 块 `PadVisualState`，视觉快照仅在渲染帧构建时计算。
  2. `VirtualPadTick` timer 按绝对 deadline 去重：仅当下次到期绝对时间真正变化（或由有变无）时才向 bin 发 `Op::ArmTimer` / `Op::DisarmTimer`，避免每次 `TouchMotion` 因 `now + delay` 微秒抖动触发 `timerfd` 重建。
  3. VirtualPad 产生的指针移动不得在 `shell.update()` 之后再回发滞后的 `PointerAt` 造成下一轮 VBlank 额外空重画；libinput 触摸设备到输出实体的映射在设备接入/变化时缓存，不在每次 `TouchMotion` 分配设备 ID `String`。

- **R-PERF-10（消除每帧大对象克隆、双倍 commit 同步与无条件 ECS 空转）**：
  1. **每帧渲染零无谓克隆**：`build_ui_layers` 与各 `build_*` 在检查可见性（如 `!osk.visible`）之前不得克隆资源；正常渲染帧中不得为计算 `view_hash` 克隆整个 `Config`、`Osk`、`SystemStatus` 或 `AppList.entries`；时钟字符串仅在分钟边界/格式变化时格式化一次并缓存；`UiRuntime::prune` 仅在 UI 表面集合变化时运行；`window_intersects_output` 每帧每个窗口只计算一次；`wallpaper_color` 仅在配置变化时解析。
  2. **精简 `wl_surface::commit` 热路径**：`after_commit` 合并为单次 `Shell::sync_window`，不克隆未变化的 `app_id`/`title`/`icon`，仅在元数据变化时调 `update_foreign_toplevel`，移除 `commit()` 中重复的 `sync_keyboard_focus`，对已知 toplevel 跳过 `ensure_layer_configured`，并从 `root` 解析输出。
  3. **ECS 条件调度与快捷键预解析**：为 `layout_thumbnails`、`update_banner_hover`、`osk::apply_shell_config_system`、`clear_stale_fullscreen`、`drive_ui_motion`、`tick_virtual_pad`、`track_active_output` 以及消息消费 system 补齐精确 `.run_if` 条件；系统键使用编译期 `KEY_XF86*` 常量，用户 `[bindings]` 在启动与配置重载时预解析。
  4. **熄屏与主循环清理**：`power::set_state(Off | Suspending)` 不得再调 `queue_all_outputs()`，`render_output_inner` 在 `prepare_frame` 之前检查 `power_on`；`after_dispatch` 复用单次 `now` 与持久 `FrameInput` 缓冲。

---

## 5. 启动、同步 I/O 与 D-Bus 隔离

- **R-PERF-11（主线程零阻塞扫描与 D-Bus 精准订阅隔离）**：
  1. **应用扫描异步化与目录索引**：`.desktop` 扫描（启动与 inotify 热更新）必须全部放在 `loader` 线程执行，通过 `LoaderEvent` 投递 `AppListMsg`，遵守 01 §1（`loader` 职责）与 `R-LOOP-4`。图标查找必须先对存在的图标目录建一次内存索引（`read_dir`），彻底消除每应用数百次 `stat()` 与 `/usr/share/pixmaps` 的 36× 重复探测。
  2. **零渲染线程文件 I/O**：`UiRuntime::app_display_name` 优先直接查询 `AppList` 内存索引，禁止在渲染热路径上同步 `std::fs::read_to_string`。内置 Material 图标的 SVG 光栅化应预热或异步化并量化像素尺寸，避免首次打开面板时在主线程同步跑 `resvg`。
  3. **精准 D-Bus 订阅**：`dbus_system` 必须使用按服务/接口限定的 match rule（仅订阅 UPower、NetworkManager、BlueZ、SensorProxy 及 BlueZ `ObjectManager`），严禁订阅全系统无过滤的 `org.freedesktop.DBus.Properties` 信号；回传主线程前在 D-Bus 线程对状态去重。
  4. **会话总线与系统总线解耦**：Fcitx5 / 通知（会话总线）与 NetworkManager / BlueZ / `wpctl`（系统总线）必须在独立的异步任务上并发运行，任何慢速系统查询不得队头阻塞屏幕键盘按键与候选词；`refresh_network` 拆分为轻量连接状态与按需全量 AP 枚举（仅打开 Wi-Fi 列表或显式扫描时拉全量 AP，且加防抖）；`/sys/class/backlight` 设备路径与 `max_brightness` 启动时缓存；`wpctl` 去掉 10 ms `thread::sleep` 轮询改为阻塞等待/超时回收。
  5. **搜索预归一化**：`AppEntry` 在扫描时预存小写搜索键，Launchpad 搜索过滤不再每帧逐应用、逐关键词分配小写 `String`。

---

## 6. 构建、分配器与体积预算

- **R-PERF-12（量化预算与构建卫生）**：
  1. 清理冗余依赖与特性：移除 `nekoland` 未使用的直接依赖 `unicode-segmentation`；按需评估用 `tracing-subscriber::filter::Targets` 替代 `env-filter`（移除 ~200 KiB 正则引擎）；禁用 `jiff` 未用特性；部署构建启用 `strip = "debuginfo"`（或分离调试符号）与评估 `lto = true`。
  2. 缓解多 arena 内存滞留：在 `loader` 线程完成大壁纸解码或字体扫描峰值后释放临时缓冲并验证稳态 RSS（必要时引入 `malloc_trim(0)` 或评估轻量分配器）。

### 目标度量基线与预算（验收门槛）

| 指标 | 当前基线（2026-12-09 审计前） | 目标预算 | 验证方式 |
|---|---|---|---|
| 真机空闲 RSS（DSI-1，含 Chrome 前） | ~120–140 MiB | **≤ 95 MiB**（净降 ≥ 30 MiB） | 真机 `nekoland msg stats`（`rss_kb`） |
| 开关 50 个窗口后 RSS 净增长 | 随死 `TitleBar` viewport 持续上涨 | **≤ 2 MiB**（无单调泄漏） | headless 集成测试 + `stats` |
| 单输出 `OutputUi` 字形图集上限 | 最大 `16384 × H`（可达 32 MiB） | **宽度 ≤ 2048 px** | 单元测试断言 |
| 40 窗口空闲 `Shell::update()` | ≤ 10 µs | **≤ 10 µs**（继续压低） | `cargo bench -p nekoland-shell` |
| 40 窗口 + 90Hz `UserActivity` + `PointerAt` 的 `Shell::update()` | 触发 5 个重型 system 级联 | **≤ 20 µs**，且 `layout_work_areas` / `sync_ui_surfaces` 执行次数 = 0 | 新增 `nekoland-shell` 基准与单测 |
| 指针移动命中（`pointer_owner` + `focus_under`） | 2–3 次 `WindowTree` 重建 | **0 次 `WindowTree` 重建** | 单元测试计数断言 |
| 连续 100 次 VirtualPad `TouchMotion` 的 `timer_registration_total` 增量 | 每次 motion 重建（+100） | **≤ 2** | headless 集成测试 |
| Launchpad 弹簧动画期间图标解码请求数（20 图标） | ~300–500 次 | **≤ 20 次**（每个图标最多 1 次） | 单元测试 / headless 统计 |
| 菜单关闭 100 ms 淡出期间 egui 重画次数 | 每帧重画（~6–9 次） | **0 次** | headless 集成测试断言 `repaints` 不增 |
| 静止 5 秒唤醒 / 熄屏 60 秒唤醒 | 0 额外唤醒（主循环） | **保持 0 额外唤醒**（含 D-Bus 线程不受无关系统信号唤醒） | 现有唤醒测试 + D-Bus 干扰信号测试 |
| 启动主线程同步 `.desktop` / 图标 `stat()` 数 | 10,000–30,000+ | **主线程 0 次**，loader 线程目录索引化 | 单元测试 + 启动耗时记录 |
| stripped aarch64 release 体积 | ~15.3 MiB（未 strip 97 MiB） | **≤ 14.5 MiB**（默认产物无 81 MiB 内嵌 DWARF） | 交叉编译检查 |

---

## 7. 验收与测试要求

按 11 §1（R-TEST-1 / R-TEST-2），本规格下每一项性能优化提交必须满足：

1. **行为零回退**：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1` 全绿；涉及界面/渲染的修改须检查 `target/test-artifacts/` 截图，确保视觉与既有 golden 一致。
2. **结构不变量守护**：`shell_write_api` 白名单保持 13（不增新写方法）、`self.app.update()` 与 `shell.update(` 各仅 1 处、无新增 `fn(&mut World)`。
3. **可证伪回归测试**：每个 bug/退化类性能项（如 `Power` 级联、动画图标击穿、模糊壁纸 `#blur` 失配、菜单淡出重画、VirtualPad timer 抖动、`TitleBar` viewport 泄漏、D-Bus 无关信号过滤）都必须附带在修前必败、修后必过的自动化测试。
4. **真机复测记录**：每批完成后交叉编译 aarch64 release，在真机恢复在线后部署复测 RSS、每帧 CPU、硬件光标/直出状态与静止零唤醒，并追加记录到 `docs/metrics.md`。

---

## 8. 跨章规格同步清单（已确认并同步）

21 项优化中绝大部分是对既有规格（01 §1/§5、02 §1 R-ECS-9、04 §2/§7.3、07 §2.2、09 §1）的补齐或纯实现优化，以下涉及既有 spec 文本的 2 处细化已获用户确认并同步回对应章节：

| 章节 | 变更内容 | 原因 | 状态 |
|---|---|---|---|
| `02-ecs.md` §3、`09-system.md` §4 | 将 `last_activity: Duration` 从 `Power` 拆为独立资源 `LastActivity(pub Duration)`，`Power` 仅在电源状态变化时标脏 | 消除 90–120Hz `UserActivity` 导致的 `Res<Power>` 误报级联（R-PERF-7） | 已同步 |
| `07-ui.md` §2.1 | 动态生命周期块（`TitleBar(Entity)`）使用槽位池化 `ViewportId`，窗口销毁时归还槽位 | 修复禁用 `ViewportId::ROOT` 时的死 viewport 与 galley 缓存泄漏（R-PERF-6） | 已同步 |
| `04-render.md` §9、`07-ui.md` §3.4 | 非全屏窗口圆角保持不变 | 先做内区不透明直通与局部圆角 shader，不改变既有视觉规范 | 保持不变 |

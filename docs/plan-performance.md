# nekoland 性能优化实施计划（P 阶段）

> 对应规格：[`spec/13-performance.md`](spec/13-performance.md)（R-PERF-1 到 R-PERF-12），并遵循 `AGENTS.md` 与 [`plan.md`](plan.md) §5 工作约定。
>
> 本文把 2026-12-09 性能审计查出的 **21 项优化（P-01 到 P-21）** 及 **构建/体积收尾（P-22）** 拆成可执行、可单独提交与逐项验证的任务清单。
>
> 版本 v1.0，2026-12-10：P-01 到 P-22 均已实现；自动化门禁通过，真机验收项见 §0.1。

---

## 0. 总览与分批路线

每个任务一个提交（提交信息前缀 `P-XX:`，带相关 `R-PERF-*` 编号）。不改动 `Shell` 的 13 个写接口白名单（`shell_write_api`），不破坏 `R-CRATE-1/2/3`、`R-LOOP-1/2`、`R-POWER-1` 和 `R-RENDER-1/3/4/5`。

| 批次 | 任务编号 | 名称 | 规格条款 | 主要收益 |
|---|---|---|---|---|
| **Wave 1：内存止血与明显 Bug** | P-09 | 封顶 `OutputUi.max_texture_side = 2048` | R-PERF-6 | 立省 12–28 MiB UMA RSS |
| | P-10 | 修复 `TitleBar` egui Viewport / Galley 泄漏 | R-PERF-6 | 消除长会话内存与 CPU 线性增长 |
| | P-13 | 动画缩放与图标缓存键解耦 | R-PERF-5 | 消除动画期 450+ 次解码与图标闪烁 |
| | P-14 | 修复模糊壁纸 `#blur` 失配并保持 1/8 分辨率 | R-PERF-3 | 修复模糊失效 + 省 10–16 MiB RAM/VRAM |
| | P-15 | 修复菜单 100 ms 关闭淡出期间每帧重画 egui | R-PERF-4 | 淡出期 0 次 egui 重画 |
| | P-11 | 字体加载单次 `fontdb` 扫描、Mmap 去重与裁剪 `TEST_FONT` | R-PERF-6 | 减半字体启动扫描 + 省 15–20 MiB RSS + 省 742 KiB `.rodata` |
| **Wave 2：90Hz GPU / 渲染管线压榨** | P-01 | 默认光标与虚拟触控板光标走 DRM 硬件 Cursor Plane | R-PERF-1 | 移动光标 0 GL 合成 |
| | P-02 | `UiPainter` 持久化 FBO + 真 `glClear` + 去逐块强制 flush | R-PERF-2 | 消除 FBO 校验停顿与 TBDR DRAM Tile Load |
| | P-03 | OSK 与 PowerDialog 紧缩离屏纹理 | R-PERF-3 | 按键/弹窗省 65%–80% 填充率与 10–16 MiB 显存 |
| | P-04 | 壁纸/模糊壁纸声明 `opaque_regions` 与 `Xbgr8888` | R-PERF-3 | 关闭整屏混合 + 遮挡剔除 Launchpad 下窗口 |
| | P-16 | 非 hover / 视觉无变化的 egui pass 跳过 FBO 绘制 | R-PERF-4 | 指针滑过顶栏/面板不无端刷 GPU |
| | P-17 | Shader / Damage / 捕获细项（SnapPreview、唯一 ID、VirtualPad 静态烘焙、圆角分离、按需捕获与 dmabuf） | R-PERF-1/4 | 降低拖拽/虚拟键鼠/录屏 GPU 与带宽开销 |
| | P-05 | DRM `Xrgb8888` 主平面优先、`DmabufFeedback` Scanout Tranche 与 Overlay `ScanoutCandidate` | R-PERF-1 | 打通全屏直出与硬件 Overlay 平面 |
| **Wave 3：90–120Hz 输入与 ECS 热路径** | P-06 | 拆分 `LastActivity` 消除 90Hz `Power` 变更级联 | R-PERF-7 | 90Hz 输入不再触发 5 个重型 ECS system |
| | P-07 | 缓存每输出 `VisibleWindowOrder`，消除每次指针移动 2–3× `WindowTree` 重建 | R-PERF-8 | 鼠标/触摸路由降为 O(1) 缓存读取 |
| | P-08 | VirtualPad 零 `timerfd` 抖动、去冗余 `visuals`、去滞后 `PointerAt` 与单输出 damage | R-PERF-7/9 | 消除每帧 `timerfd` syscall 与多余重画 |
| | P-18 | 消除渲染热路径每帧深度克隆（`Config`/`Osk`/`SystemStatus`/`AppList`）、缓存时钟与就地 LRU | R-PERF-5/10 | 大幅压低 60–90Hz 渲染主线程 CPU 与分配 |
| | P-19 | 合并 `after_commit` 双次 `sync_window` 与清理 `commit()` 冗余工作 | R-PERF-10 | 降低每个客户端 60–120fps 提交开销 |
| | P-20 | ECS 补齐 `.run_if` 条件、去空写 `Commands::remove` 与预解析快捷键 | R-PERF-7/10 | 压低 `Shell::update()` 空闲与交互耗时 |
| **Wave 4：启动 I/O、D-Bus 隔离与构建收尾** | P-12 | 缩窄系统 D-Bus Match Rule、解耦 Fcitx/系统任务、按需拉 AP 与缓存背光 | R-PERF-11 | 消除无关唤醒与打字队头阻塞 |
| | P-21 | `.desktop` 扫描迁入 `loader`、图标目录预索引、修复 `pixmaps` 36× 循环、搜索预归一化与内置 SVG 预热 | R-PERF-11 | 消除启动/装包上万次主线程 `stat()` 阻塞 |
| | P-22 | 构建产物 `strip` / `lto` / 精简依赖特性 / 评估分配器与 `malloc_trim` | R-PERF-12 | 压低体积与多 arena 稳态 RSS |

### 0.1 完成状态（2026-12-10）

**代码任务 22/22 已完成，剩余 0 项。** 实现提交：

| 批次 | 任务与提交 |
|---|---|
| Wave 1 | P-09 `3e7c8b4`、P-10 `f9022c6`、P-13 `827de5a`、P-14 `82b15f6`、P-15 `a29f590`、P-11 `ee0343e` |
| Wave 2 | P-01 `f393217`、P-02 `51aba60`、P-03 `df722ea`、P-04 `d994aa1`、P-16 `14c6a9b` + `b45f775`、P-17 `9c741cc`、P-05 `4af7342` |
| Wave 3 | P-06 `01b2e41`、P-07 `050e45b`、P-08 `8b169ea`、P-18 `af22a78`、P-19 `7e68141`、P-20 `7542704` |
| Wave 4 | P-12 `5322dcf` + `b9358d2`、P-21 `2527f49` + `845ed2c`、P-22 `9c67a5f` |

自动化门禁（2026-12-10，含 P-01/P-05/P-06 补审补丁）：

- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace -- --test-threads=1`：**586 项通过，0 失败**
- aarch64 user-mode：`qemu-aarch64` 跑 `nekoland-config`/`nekoland-ipc`/`nekoland-shell`/`nekoland-ui`/`nekoland`，**429 项通过，0 失败**
- `cargo bench -p nekoland-shell --bench update -- --quick`：90Hz `UserActivity` 40 窗口 **10.535–10.759 µs**（≤ 20 µs）
- `cargo build -p nekoland --profile dist --target aarch64-unknown-linux-gnu`：通过，产物 `14,242,184` bytes，sha256 `2379a58770cc96819faad8359e826c5e55e853115657dee9a04311f1b00c39c9`
- 结构计数：`shell_write_api = 13`、`relayout()/dispatch() = 0`、`queue_redraw/queue_all_outputs() = 33`、`UiActionMsg` 构造 1 处、shell `fn(&mut World)` 2 处（均为测试辅助）

真机验收（`yunluo` / `10.2.0.9`，2026-12-10）：

- **P-01：已验证。** `/sys/kernel/debug/dri/0/state` 中 cursor plane 55
  为 `fb=65`、`AR24`、`512x512`、`crtc-pos=512x512+765+342`；primary
  plane 37 保持 `fb=64`（`XR24 1200x2000`）。手动移动光标只更新 cursor
  plane 位置，主平面不换 buffer。
- **总体预算：未达成。** VirtualPad 关闭、无触摸的干净空闲状态 RSS
  `108,368 KiB`（`VmRSS`；`RssAnon` 32,784 + `RssFile` 75,584），
  高于 ≤95 MiB 预算约 13.2 MiB。预算未达成，记录为遗留项，不虚报为通过。
- P-01 实现细节：默认箭头改为 `MemoryRenderBuffer` + `Argb8888`
  （字节序与 DRM cursor BO 一致），`Kind::Cursor` 走
  `NekoElement::Cursor`；`renderer_pixman` 必须保留，因为这块屏是
  90° 旋转，smithay 的 `copy_element_to_cursor_bo` 在
  `output_transform != Normal` 时拒绝快拷贝，只有 pixman 回退能继续
  命中 cursor plane。不旋转的输出走快拷贝，不进入 pixman。
  `bridge/ui_texture.rs::cursor_memory_element` 用缓冲原生逻辑尺寸，
  不再把 `output_scale` 叠进元素目标尺寸，避免快拷贝因
  `src * size` 比例不一致而提前失败。
- P-02：真机重画耗时对比；
- P-05：全屏 `Xrgb8888` 直出与 overlay 命中（补审已补 `Kind::ScanoutCandidate`，待真机确认）；
- P-09：真机字形图集与 RSS；
- P-11：真机 RSS 与 `.rodata` 缩减；
- P-17：tty `ext-image-copy-capture` 的 dmabuf 路径；
- P-22：`dist` 产物真机 RSS 与 `malloc_trim(0)` 收益；

> **前置步骤（已完成）**：[`spec/13-performance.md`](spec/13-performance.md)（及 §8 对应的 `02-ecs.md`、`07-ui.md`、`09-system.md` 小幅同步）已由用户确认并单独以 `spec:` 提交，`P-06` 与 `P-10` 均按该版本实现。

---

## 1. Wave 1：内存止血与明显 Bug

### P-09：封顶 `OutputUi.max_texture_side`（R-PERF-6）

- **现状与根因**：
  - `crates/nekoland/src/ui_renderer.rs:30-32` 直接读 `GL_MAX_TEXTURE_SIZE`（Mesa 上常为 `16384`）。
  - `crates/nekoland/src/ui_output.rs:35, 177` 未封顶传入 `RawInput::max_texture_side`。`epaint::GlyphAtlas` 按 `16384 × H` 分配 RGBA8（4 B/px）图集，`H=128..256` 时 CPU + GPU UMA 占用达 16–32 MiB。
  - `nekoland-config/src/lib.rs:551, 561` 已定义 `debug.text_cache_mb = 8`，但未接入。
- **详细修法**：
  1. 在 `crates/nekoland/src/ui_output.rs` 增加常量 `const MAX_UI_ATLAS_SIDE: usize = 2048;`。
  2. `OutputUi::new` 中计算 `let max_texture_side = painter.max_texture_side().clamp(512, MAX_UI_ATLAS_SIDE);`（若 `debug.text_cache_mb` 显式更小，按 `sqrt(bytes / 4)` 向下取 2 的幂封顶，不低于 `512`）。
  3. 确认 `epaint` 字形图集与内置图标尺寸（最大 128–256 px）均远小于 `2048`，不会触发图集溢出。
- **验证与回归测试**：
  - 单测：`OutputUi` 在模拟 `max_texture_side = 16384` 时实际传入 `RawInput` 的值 `<= 2048`。
  - 真机/headless 复测：打开顶栏 + 控制中心 + Launchpad + OSK，确认全部中英文字形完整无截断，记下 RSS 降幅。

---

### P-10：修复 `TitleBar(Entity)` egui Viewport 与 Galley Cache 泄漏（R-PERF-6）

- **现状与根因**：
  - `crates/nekoland/src/ui_output.rs:138` 用 `ViewportId::from_hash_of(SurfaceKey { output, kind })`。每个窗口的 `SurfaceKind::TitleBar(entity)` 都注册一个永久 `ViewportId`。
  - 按 `07-ui.md` §2.1 禁止跑 `ViewportId::ROOT`，因此 `egui::Context::end_pass` 永远不会回收已关闭窗口的 `ViewportState` 与 `epaint::Fonts::galley_caches`，且每次任何面板重画都要遍历所有历史死 viewport。
- **详细修法**：
  1. 在 `UiRuntime` 或 `OutputUi` 中为 `SurfaceKind::TitleBar(Entity)` 维护一个紧凑槽位池 `title_bar_slots: HashMap<Entity, u32>` + `free_slots: Vec<u32>`（或 `next_slot: u32`）：
     - 窗口首次建立标题栏时，从 `free_slots` pop（空则递增 `next_slot`），赋予 `ViewportId::from_hash_of(("title-bar-slot", output, slot))`。
     - `prune_surfaces` 移除已销毁的 `TitleBar(entity)` 时，将 `slot` 归还 `free_slots`，并通知对应 `OutputUi` 复位该槽位在 `egui` 中的交互状态（仅清除该 slot 下的 `Memory` 临时态，不触碰 `ViewportId::ROOT`）。
  2. 同理检查 `SurfaceKind::Banner(u32)`（如未来支持动态 ID），同样使用固定槽位或常量 key，避免按递增 ID 建 viewport。
  3. 注意：`SurfaceRuntime` 仍按 `Entity` 索引，只改变传给 `OutputUi::run_at` 的 `ViewportId`，不影响纹理、命中或事件队列隔离。
- **验证与回归测试**：
  - 单测：在 `OutputUi::new_without_painter()` 上循环创建并销毁 200 个不同 `Entity` 的标题栏，断言 `ctx.viewports` 数量保持有界（`<= 最大并发窗口数 + 固定界面块数`），不会随历史窗口数线性增长。
  - 集成测试：在 headless 中依次开关 30 个测试窗口，确认截图、标题栏交互正常且 RSS 稳定。

---

### P-13：动画缩放与图标缓存键解耦（R-PERF-5）

- **现状与根因**：
  - `crates/nekoland/src/bridge/launchpad.rs:252-263`、`crates/nekoland/src/bridge/render.rs:646-659`（`title_bar_icons`）、`crates/nekoland/src/bridge/switcher.rs:163-190`（`switcher_icons`）把乘了动画缩放 `composite.scale` / `visual.scale` 的 `dest` 传给 `icon_element`。
  - `crates/nekoland/src/bridge/icon.rs:67-77` 直接用 `(path, ceil(dest.width * scale), ceil(dest.height * scale))` 查 `UiRenderCache`，导致弹簧动画每帧全 miss、往 `loader` 塞进数百次解码请求、冲爆 16 MiB 缓存并造成图标闪烁。
- **详细修法**：
  1. 修改 `crates/nekoland/src/bridge/icon.rs::icon_element` 签名，将“绘制目标矩形 `dest: ShellRect`”与“稳态解码尺寸 `target_size: ShellSize`”分离（或增加 `icon_element_sized(state, path, target_size, dest, scale, alpha)`）。
  2. 对 `target_size * scale` 做轻量量化（如按稳态整数向上取整，或落入 `[24, 32, 48, 64, 96, 128, 192, 256]` 最小不小于目标的档位），确保同一图标在相近尺寸下最大化复用。
  3. 调用点修改：
     - `launchpad_icons`：`target_size` 传未乘 `composite_scale` 的 `ShellSize::new(rect.width() as f64, rect.height() as f64)`，`dest` 仍传动画后的位置和尺寸。
     - `title_bar_icons`：`target_size` 传 `icon.rect.size()`（未乘 `visual.scale`），`dest` 传 `title_bar_icon_dest(...)`。
     - `switcher_icons`：同理传卡片未动画的基础图标尺寸。
  4. `texture_element` 保持不变，由 `ui_surface_element` 内部 `RescaleRenderElement` 完成 GPU 硬件缩放。
- **验证与回归测试**：
  - 单测：对同一路径在 `composite_scale = 0.85, 0.90, 0.95, 1.00` 连续调用 4 次，断言 `UiRenderCache::pending_images` / `loader` 请求数仅为 `1`。
  - 集成测试：Launchpad 开合动画中途截图验证图标持续可见不闪烁。

---

### P-14：修复模糊壁纸 `#blur` 缓存键失配并保持 1/8 分辨率上传（R-PERF-3）

- **现状与根因**：
  - **Bug**：`crates/nekoland/src/bridge/render.rs:209-213` 用 `"{base}#blur"` 插入 `pending_images`，调用 `loader::request_blurred_wallpaper(state, &base, ...)`；`crates/nekoland/src/loader.rs:552-566` 返回 `DecodedImage { path: base.path, ... }`（不含 `#blur`），被 `bridge/mod.rs:302` 的 `accept_wallpaper_image` 判定未请求直接丢弃；且 `bridge/mod.rs:305-315` 把 `wallpaper_images` 中所有 `path != &key.0` 的项当 stale 删掉，会导致普通壁纸与模糊壁纸互相驱逐。
  - **性能/内存**：`loader.rs:559` 在 1/8 模糊之后又用 CPU `f64` 双线性把 250×150 放大回 2000×1200（约 9.6–16 MiB），并用 2D 5×5 盒式模糊（25 taps/px）代替可分离 1D 模糊（10 taps/px）。
- **详细修法**：
  1. 在 `crates/nekoland/src/loader.rs::decode_blurred_wallpaper`：
     - 返回的 `DecodedImage.path` 显式设为 `PathBuf::from(format!("{}#blur", path.display()))`，`requested` 设为 `(width.max(1), height.max(1))`（与 `render.rs` 请求键一致）。
     - 删除第 559 行的 CPU 放大步骤 `fit_rgba(small_width, small_height, &blurred, width, height)`，直接返回 `width: small_width, height: small_height, rgba: blurred`（仅 ~150–256 KiB）。
     - 将 `box_blur_rgba` 改为可分离两趟 1D 水平 + 垂直模糊（可选执行 2 趟近似高斯，符合 07 §2.2）。
     - 若原壁纸是 SVG（`builtin:wallpaper` 或 `.svg`），可直接以 `(blur_width, blur_height)` 光栅化，省去全屏 SVG 解码。
  2. 在 `crates/nekoland/src/bridge/mod.rs::UiRenderCache`：
     - 区分 `wallpaper_base_path: Option<PathBuf>`，只有在基础壁纸路径（去掉 `#blur` 后缀）变化时才清理旧壁纸和旧模糊壁纸，使 `base` 与 `base#blur` 共存不互相驱逐。
  3. `blurred_wallpaper_element` 调用 `ui_surface_element` 时，`composited_texture` 已按 `dest = (0, 0, display_size.w, display_size.h)` 与 `texture.size() = (small_w, small_h)` 自动做 GPU 硬件线性拉伸，无需额外改渲染逻辑。
- **验证与回归测试**：
  - 单测（修前必败）：`request_image("builtin:wallpaper#blur", 1280, 800)` + `decode_blurred_wallpaper` + `accept_wallpaper_image` 必须返回 `true`，且不会驱逐已入库的 `"builtin:wallpaper"`；返回纹理尺寸为 `(160, 100)` 而非 `(1280, 800)`。
  - 截图测试：Launchpad / 窗口列表 golden 截图核对模糊背景正常显示。

---

### P-15：修复菜单 100 ms 关闭淡出期间每帧重画 egui（R-PERF-4）

- **现状与根因**：
  - `crates/nekoland/src/bridge/render.rs:1095-1101` 取 `active_menu = menu.open`（关闭淡出期间为 `None`），然后调 `state.ui.retain_menu_widgets(entity, active_menu)`。
  - `crates/nekoland/src/ui_runtime.rs:704-710` 见到 `Some(kind) != active` 就把 `surface.rendered.view_hash = None; surface.rendered.dirty = true;`，导致紧接着 `build_menu -> refresh_menu` 在淡出动画的每一帧都重跑 egui + 重画 FBO。
- **详细修法**：
  1. `render.rs:1095-1100` 改为 `let active_menu = menu.open.or(menu.closing);` 传给 `retain_menu_widgets`。
  2. 在 `crates/nekoland/src/bridge/menu.rs::build_menu` 中：当 `menu.open.is_none()`（仅 `menu.closing.is_some()`，处于关闭淡出态）且该 `SurfaceRuntime` 已有有效纹理（`surface.texture().is_some()`）时，直接跳过 `menu_context()` 构造与 `refresh_menu()`，只清空 `widgets`（禁交互）并调用 `menu_elements()` 按当前 `UiOpacity` 合成旧纹理。
- **验证与回归测试**：
  - 集成测试：打开任意顶栏菜单，记录 `stats` 中菜单 `repaints` 次数 `N`；关闭菜单，推进手动时钟 16 ms × 6（经过淡出中段），断言菜单仍渲染且 `repaints == N`（淡出期间增加 0 次）。

---

### P-11：字体加载优化与剥离发布版 `TEST_FONT`（R-PERF-6）

- **现状与根因**：
  - `crates/nekoland/src/loader.rs:96-97, 134-137` 两次调用 `fontdb::Database::new()` + `db.load_system_fonts()`。
  - `loader.rs:337` 对每个 face 独立 `Mmap::map`，未按 `PathBuf` 去重；默认加载 `NotoSansCJK-Regular.ttc`（19 MiB）+ `NotoSansCJK-Bold.ttc`（20 MiB），而全 UI 只有顶栏两处用 `bold`。
  - `loader.rs:8` 无条件 `include_bytes!("../tests/fonts/DejaVuSans.ttf")`（742 KiB `.rodata`）。
- **详细修法**：
  1. 合并 `load_ui_fonts` 与 `select_fonts` 为单个函数 `load_fonts(config: &FontConfig) -> (nekoland_ui::FontSet, nekoland_ui::FontSelection)`，仅创建一次 `fontdb::Database` 并扫描一次系统字体。
  2. 在 `load_fonts` 内维护 `mmap_cache: HashMap<PathBuf, Arc<dyn AsRef<[u8]> + Send + Sync>>`，同一字体文件路径只 `open` + `Mmap::map` 一次，不同 `face.index` 共享同一个 `Arc`。
  3. 仅当用户显式配置不同 CJK 粗体或系统存在独立非超大型粗体时加载 `cjk_bold`；若 `cjk_bold` 指向不同文件且文件体积 > 8 MiB（典型 20 MiB CJK TTC），在 `FontSet::definitions()` 中让 `bold` 家族使用 `[latin_bold, cjk_regular]`（复用已映射的 `cjk_regular`，避免仅为了顶栏应用名多 fault 进 20 MiB 页面；保留清晰注释与配置覆盖能力）。
  4. 为 `crates/nekoland/Cargo.toml` 增加 `embedded-test-font` feature（默认仅在 `cfg(test)` 或 dev/测试运行启用），release 构建不编入 742 KiB `DejaVuSans.ttf`；当设置了 `NEKOLAND_TEST_FONT` 且未启用内嵌 feature 时，允许从环境变量路径或 `CARGO_MANIFEST_DIR/tests/fonts/DejaVuSans.ttf` 读取。
- **验证与回归测试**：
  - 单测：`load_fonts` 对同一 `.ttc` 文件返回的 regular/bold 满足 `Arc::ptr_eq`；`FontSet` 中文/拉丁回退测试全绿。
  - 检查 `aarch64` release 二进制 `.rodata` 缩减 ~742 KiB，真机复测 RSS 降幅。

---

## 2. Wave 2：90Hz GPU / 渲染管线压榨

### P-01：默认光标与虚拟触控板光标接入 DRM 硬件 Cursor Plane（R-PERF-1）

- **现状与根因**：
  - `crates/nekoland/src/bridge/cursor.rs:65` 客户端 cursor surface 使用 `Kind::Cursor`，但 `default_arrow_element`（`cursor.rs:121-131`）调用 `ui_surface_element`，其内部 `ui_texture.rs:133` 硬编码 `Kind::Unspecified`。
  - Smithay `DrmCompositor::try_assign_cursor_plane` 要求 `element.kind() == Kind::Cursor`。
- **详细修法**：
  1. 在 `crates/nekoland/src/bridge/ui_texture.rs` 中，将内部 `composited_texture` 增加 `kind: Kind` 参数；保留 `ui_surface_element` 传 `Kind::Unspecified`，新增 `ui_cursor_element(...)` 传 `Kind::Cursor`。
  2. 在 `crates/nekoland/src/bridge/cursor.rs::default_arrow_element` 改调 `ui_cursor_element`。
  3. 检查 `CursorTextureCache` 尺寸是否超过 `drm.cursor_size()`（常见 64×64 或 256×256；当前 `24 * scale` 在 1.5× 为 36×36、2.0× 为 48×48，均落入 64×64 硬件光标尺寸内）。
  4. 核对 `ingest_pointer_position` 与重画路径：光标位置变化仍调用 `queue_redraw`，但交由 `DrmCompositor::render_frame` 自动识别“仅 Cursor Plane 变化”，跳过主平面 GL 合成直接做 cursor plane atomic commit。
- **验证与回归测试**：
  - 单测：`arrow_cursor_rasterizes_crisp_premultiplied_argb8888` 断言默认箭头按 `Argb8888` 字节序生成、尺寸与透明度正确。
  - 真机验证（2026-12-10）：cursor plane 55 `fb=65`、`512x512`、`AR24`；手动移动后 `crtc-pos` 变化而 primary plane 37 的 `fb` 不变。
  - 补审（2026-12-10）：`renderer_pixman` 是 90° 旋转屏命中 cursor plane 的必要条件。smithay 的 `copy_element_to_cursor_bo` 要求 `output_transform == Normal`，否则快拷贝直接失败；该设备 DSI-1 为 `transform=90`，必须由 pixman 回退把元素渲染进 cursor BO。不旋转的输出仍走快拷贝。

---

### P-02：`UiPainter` 持久化 FBO、真 `glClear` 与去逐块 flush（R-PERF-2）

- **现状与根因**：
  - `crates/nekoland/src/ui_renderer.rs:69-96` 每次重画都走 `renderer.bind(target)`（`glGenFramebuffers` + `glCheckFramebufferStatus` + `glDeleteFramebuffers`）+ `frame.clear()`（画透明四边形而非 `glClear`，在 Panfrost/Asahi 上触发全纹理 DRAM Tile Load）+ `frame.finish()`（逐块 `glFlush`/`glFinish`）。
- **详细修法**：
  1. 扩展 `UiTexture`（`crates/nekoland/src/ui_renderer.rs:110-124`）：
     ```rust
     pub struct UiTexture {
         texture: Option<GlesTexture>,
         fbo: Option<glow::Framebuffer>,
         gl: Option<Arc<glow::Context>>, // 复用 UiPainter 的 glow::Context，便于 Drop 安全回收 FBO
         size: (u32, u32),
     }
     ```
     实现 `Drop for UiTexture`（或在 `UiPainter::destroy_texture` / `UiRuntime::prune` 在 GL context 活跃时批量回收待删 FBO 列表 `pending_delete_fbos: Vec<glow::Framebuffer>`——**关键**：`Drop` 可能在 GL 上下文未绑定时触发，因此应采用 `pending_delete_fbos` 队列，由 `UiPainter` 在下一次 `with_context` 开头统一 `gl.delete_framebuffer`！）。
  2. 在 `UiPainter::paint` 中：
     - 纹理首次创建或尺寸改变时调用 `renderer.create_buffer(Fourcc::Abgr8888, ...)`，并把旧 `fbo` 推入待删队列、标记需新建 FBO。
     - 仅通过一次 `renderer.with_context(|_| { ... })` 进入当前 EGL 上下文：
       1. 清理 `pending_delete_fbos`。
       2. 若 `texture.fbo.is_none()`，执行 `gl.create_framebuffer()` + `gl.bind_framebuffer(FRAMEBUFFER, fbo)` + `gl.framebuffer_texture_2d(FRAMEBUFFER, COLOR_ATTACHMENT0, TEXTURE_2D, Some(NativeTexture(tex.tex_id())), 0)` 并校验一次 `check_framebuffer_status`。
       3. 每次重画仅执行：
          - 保存原 `DRAW_FRAMEBUFFER_BINDING`（通常为 0）并 `gl.bind_framebuffer(FRAMEBUFFER, fbo)`；
          - `gl.disable(SCISSOR_TEST); gl.viewport(0, 0, w, h); gl.clear_color(0.0, 0.0, 0.0, 0.0); gl.clear(COLOR_BUFFER_BIT);`（保证 TBDR 丢弃旧 tile）；
          - `self.painter.paint_and_update_textures([w, h], pixels_per_point, primitives, textures);`
          - 恢复 `gl.pixel_store_i32(UNPACK_ALIGNMENT, 4)`、`gl.bind_framebuffer(FRAMEBUFFER, prev_fbo)` 以及 `SCISSOR_TEST`/`BLEND`/`ACTIVE_TEXTURE` 等 Smithay 预期状态（或使用 `GlesRenderer::with_context` 后的状态复位）。
     - **不**在每块之间调 `frame.finish()`；让最终合成帧统一提交 GL 命令流。
- **验证与回归测试**：
  - 跑全量 headless 截图测试（`m0`、`m2`、`m3`、`m4`、`m5`、`m6`、`virtual_pad`），确保无 GL 状态污染、无上下翻转或混合异常、所有 golden 像素一致。
  - 真机对比 `ui_stats` 中顶栏/标题栏/OSK/Launchpad 重画耗时（µs）。

---

### P-03：紧缩 OSK 与 PowerDialog 的离屏纹理尺寸（R-PERF-3）

- **现状与根因**：
  - `crates/nekoland/src/bridge/osk.rs:69-71, 146-162` 分配全屏 RGBA8 FBO，每次按键重画并标脏整屏。
  - `crates/nekoland/src/bridge/power_dialog.rs:40-42, 78` 分配全屏 RGBA8 FBO 仅为了画全屏半透明黑底 + 居中对话框。
- **详细修法**：
  1. **OSK**：
     - 抽出纯函数 `osk_bounds(geometry: &OskGeometry, alternate: Option<&AlternatePopup>) -> ShellRect`（即当前 `ensure_osk_surface` 里算 `hit` 的逻辑，含 2 dp 抗锯齿边距，裁剪到 `display_size` 内）。
     - 将 `OskView` 的 `width/height` 改为 `bounds.width/height`，新增 `origin: ShellPoint`（或在构造 `OskView` 时把 `keyboard`/`panels`/`candidate`/`drag`/`form_button`/`form_options`/`keys`/`alternate.anchor` 全部平移 `-bounds.origin`）。
     - `set_ui_rect(state, entity, bounds)`（`hit_rect` 可与 `rect` 一致），`ui_surface_element` 定位在 `bounds`。
     - 核对触摸输入路由：OSK 触摸直接走 shell 的 `Osk` 状态机（屏幕绝对坐标），`nekoland-shell::osk::geometry` 不变，只改 `bridge/osk.rs` 和 `nekoland-ui/src/osk.rs` 的绘制局部原点，不影响命中测试！
     - 检查 `dump` 中 OSK widget 坐标：若测试通过 `dump` 读 OSK 控件绝对坐标，确认 `bridge/ipc.rs` 加上了 `surface.rect.x/y` 偏移（先核对再改）。
  2. **PowerDialog**：
     - 在 `UiRuntime` 增加复用 `power_dim_buffer: SolidColorBuffer`（`Color32F::new(0.0, 0.0, 0.0, 150.0 / 255.0)`，1×1 逻辑缓冲 resize 到 `display_size`，同 `modal_dim_buffer`）。
     - `nekoland-ui/src/power_dialog.rs` 导出 `power_dialog_panel_rect(display_size, density, confirm) -> ShellRect`；`paint_power_dialog` 仅在 `(0, 0, panel.width, panel.height)` 画对话框本身，不再画全屏 scrim。
     - `bridge/power_dialog.rs` 设置 `UiSurface.rect = panel_rect`，渲染时返回 `[Solid(power_dim_buffer), UiTexture(dialog)]`；点击面板外区域由 shell 的 `TouchOwner::Dismiss` / `pointer_owner` 触发关闭。
- **验证与回归测试**：
  - 单测 + 集成测试：断言 OSK 纹理物理像素面积 `<= 50%` 屏幕像素面积（浮动/停靠形态）；PowerDialog 纹理尺寸等于对话框面板尺寸；全量 `m4`、`m5` 交互和截图测试通过。

---

### P-04：壁纸与不透明 UI 表面声明 `opaque_regions` / `Xbgr8888`（R-PERF-3）

- **现状与根因**：
  - `crates/nekoland/src/bridge/render.rs:184-229, 251` 用 `Fourcc::Abgr8888` 导入壁纸和模糊壁纸，`ui_texture.rs:132` 传 `opaque_regions = None`。导致每帧先 clear 再全屏 `GL_BLEND`，且 Launchpad/WindowList 打开时底下的窗口和普通壁纸完全不被剔除。
- **详细修法**：
  1. `crates/nekoland/src/bridge/ui_texture.rs`：`composited_texture` 增加 `opaque: bool` 参数（或提供 `ui_opaque_surface_element`）；当 `opaque && alpha >= 1.0` 时，向 `TextureRenderElement::from_static_texture` 传入 `opaque_regions = Some(vec![Rectangle::from_size(inner_size)])`。
  2. `cached_image_texture` 区分不透明壁纸（`is_wallpaper`）与带透明通道图标：壁纸优先使用 `Fourcc::Xbgr8888`（若渲染器支持；否则保留 `Abgr8888` + 显式 `opaque_regions`）。
  3. 调用点：
     - `wallpaper_elements`：声明不透明（`alpha == 1.0`）。
     - `blurred_wallpaper_element`：仅当 Launchpad/WindowList 对应动画进度/透明度达到 `1.0` 时（即完全遮挡背景时）传 `opaque = true`；半透明开合过渡期按对应 `opacity` 混合，避免动画突变。
     - `render.rs:103-109` 进一步优化：当 `blurred_wallpaper_element` 已就绪且不透明度 `>= 1.0` 时，可直接在 `build_frame_elements` 中跳过构建被完全遮挡的底层 `wallpaper_elements`、`Background` layers 和普通 `push_scene_windows`（需注意：WindowList 自身仍需要渲染缩略图，仅跳过 Launchpad 满屏遮挡时的底层窗口构建，并保持 `R-RENDER-5` 帧回调语义不变）。
- **验证与回归测试**：
  - 单测：断言 `wallpaper_elements` 与满不透明度 `blurred_wallpaper_element` 返回的 `Element::opaque_regions(scale)` 覆盖整个输出物理矩形。
  - 截图测试：`canvas.png`、Launchpad、WindowList 截图与 golden 一致。

---

### P-16：非 hover / 视觉无变化的 egui pass 跳过 GPU FBO 绘制（R-PERF-4）

- **现状与根因**：
  - `crates/nekoland/src/ui_runtime.rs:385-405` 收到任何 `PointerMoved` 都设 `dirty = true; pending_redraw = true`，即使面板 `track_hover == false`（如 ControlCenter、NotificationCenter、Launchpad、OSK），或 `run_ui` 输出的 `shapes` 毫无变化，仍全量 tessellate + FBO 重画 + 换 `ElementId`。
- **详细修法**：
  1. 在 `SurfaceRuntime` 记录 `tracks_hover: bool`（仅 `TopBar`、`TitleBar`、`Menu`、`WindowList` 为 `true`）及 `pointer_pressed: bool`（根据 `PointerButton` / `Touch` 维护）。
  2. `UiRuntime::queue_events` 中：如果 `!surface.tracks_hover && !surface.pointer_pressed` 且本批事件全是 `egui::Event::PointerMoved(_)`，直接丢弃并不标 `dirty`/`pending_redraw`。
  3. 在 `OutputUi::run_at`（`crates/nekoland/src/ui_output.rs:191-210`）增加轻量 `shapes_fingerprint(&out.shapes) -> u64`（对每个 `ClippedShape` 的 clip_rect、几何顶点/文本/颜色关键字段算哈希）：
     - 若 `out.textures_delta.is_empty()` 且 `surface.texture().is_some()` 且 `surface.rendered.physical_size == next_pixels` 且 `shapes_hash == surface.rendered.last_shapes_hash`：
     - 跳过 `ctx.tessellate`、`paint_surface` 和 `record_paint`（保留旧 `ElementId` 和纹理，零 GPU 开销、零 damage），仅更新 `widgets` 和回传 `actions` / `repaint_delay`。
- **验证与回归测试**：
  - 集成测试：在 ControlCenter 打开后连续注入 20 次无按下的 `PointerMotion`，断言 ControlCenter 的 `repaints` 计数不变且输出 `frames.rendered` 不增加（光标若在硬件平面更不触发主平面渲染）。
  - 集成测试：在 TopBar 同一按钮内微移指针，断言视觉未变时 `repaints` 不增加；移入不同按钮触发 hover 高亮时正常重画。

---

### P-17：渲染/Shader/Damage/捕获 5 处细项收口（R-PERF-1 / R-PERF-4）

将渲染热路径中剩余的 5 个具体损耗集中收口（可按 2–3 个子提交落地，避免单提交过大）：

1. **持久化贴边预览框 `PixelShaderElement`**（`crates/nekoland/src/bridge/render.rs:861-868`）：
   - 在 `UiRuntime` 新增 `snap_preview_elements: HashMap<Entity, (ShellRect, [u8; 3], PixelShaderElement)>`，按输出持久化；仅在 `inset` 或 `accent` 变化时 `resize` / `update_uniforms`，拖拽预览静止时 0 damage。
2. **缩放抓手与重复图标使用实例级 `ElementId`**（`render.rs:286-319`、`bridge/icon.rs:113, 165`）：
   - 在 `UiRuntime` 维护 `instance_ids: HashMap<(Entity, InstanceSlot), ElementId>`（随窗口/surface 销毁清理），`grip_elements` 与 `icon_element` 共享 `GlesTexture` 但各自绑定独立 `ElementId`。
3. **`VIRTUAL_PAD_SHADER` 静态几何烘焙 + 激活分支短路**（`crates/nekoland/src/virtual_pad_shader.rs`、`crates/nekoland-ui/src/virtual_pad.rs`、`crates/nekoland/src/bridge/virtual_pad.rs`）：
   - 把圆角底框、细描边、和弦模式中心死区环和 8 方向辐线烘焙进已有的预烘焙静态 atlas（`paint_virtual_pad_atlas`）。
   - 当某 pad 处于空闲态（`touch_pos.is_none() && active_sector.is_none() && latched_sectors == 0 && locked_sectors == 0 && !center_accent && ring_progress <= 0.005`）时，仅输出 1 个 atlas `UiTexture` 元素（**0 次 SDF shader 绘制**）。
   - 激活态进入 `VIRTUAL_PAD_SHADER` 时，把 `exp2`/掩码除法包进 `if (u_latched_mask + u_locked_mask > 0.5)`，并把颜色/alpha 混合变量降为 `mediump`。
4. **`ClippedSurfaceRenderElement` 零每帧分配与先裁边界后采样**（`crates/nekoland/src/bridge/clipped_surface.rs:43-101, 210-235`、`crates/nekoland/src/ui_effects.rs:64-78`）：
   - `CLIPPED_SURFACE_SHADER` 将 `if (coords_geo.x < 0.0 || ...)` 移到 `texture2D(tex, v_coords)` 之前，越界直接 `gl_FragColor = vec4(0.0); return;`。
   - 在 `ClippedSurfaceRenderElement::new` 时预计算 `Uniform`（或复用固定 4 元素数组），消除每次 `draw()` 的 `Vec` 和 `Matrix3x3` 堆分配。
   - 当 `damage` 切片完全落在内部 `opaque_regions` 且不与四个 `rounded_corners` 相交时，直接跳过 `override_default_tex_program` 用默认 blit shader 绘制，保留全部非全屏圆角外观的同时大幅降低 Mali-G57 片元开销。
5. **`TtyOutput::capture` 延迟分配 + `ext-image-copy-capture` 支持 dmabuf 路径**（`crates/nekoland/src/backend/tty.rs:63, 95-102, 591-594`、`crates/nekoland/src/protocols.rs:197-286`）：
   - 将 `TtyOutput::capture` 改为 `Option<GlesTexture>`，仅在 `capture_needed` 或 IPC 截图时按需创建，在所有 `capture_sessions` 关闭且无 `capture_requests` 后释放（省 9.6–16 MiB 常驻 VRAM）。
   - 在 tty 后端 `ImageCopyCaptureHandler::capture_constraints` 中填充 `dma: Some(DmabufConstraints { node, formats })`；`frame()` 收到 dmabuf 客户端缓冲时直接 `renderer.bind(&mut dmabuf)` 渲染/blit，跳过 `glReadPixels` 与 `glMapBufferRange` 阻塞。
- **验证与回归测试**：
  - 单测覆盖：snap preview 连续两帧 `ElementId` 稳定；两窗口抓手 `ElementId` 不同；空闲 VirtualPad 不产出 `NekoElement::Shader`；`ClippedSurfaceRenderElement` 内区直通与圆角截图测试；`m6` 截图录屏测试全绿。

---

### P-05：打通 DRM Direct Scanout 与硬件 Overlay Plane（R-PERF-1）

- **现状与根因**：
  - `crates/nekoland/src/backend/tty.rs:583` 主平面格式传 `[Fourcc::Argb8888, Fourcc::Xrgb8888]`，配合 `FrameFlags::DEFAULT` 导致 `Xrgb8888` 全屏客户端直出被格式校验拒绝。
  - `crates/nekoland/src/state/mod.rs:201-206` 的 `DmabufFeedbackBuilder` 未添加 `TrancheFlags::Scanout` tranche，也未在窗口全屏时更新 per-surface feedback（违背既有 04 §7.3）。
  - `crates/nekoland/src/bridge/render.rs:550-555` 所有客户端 surface 均使用 `Kind::Unspecified`，`DrmCompositor::try_assign_overlay_plane` 直接跳过。
- **详细修法**：
  1. `backend/tty.rs:583` 将首选格式顺序改为 `[Fourcc::Xrgb8888, Fourcc::Argb8888]`。
  2. 在 `TtyOutput` 上记录主平面支持格式 `scanout_formats: Vec<Format>`（来自 `compositor.surface().plane_info().formats`，按 `config.debug.linear_buffers` 过滤）与 KMS 设备 `dev_id`。
  3. `state/mod.rs::configure_graphics_protocols`：默认 `DmabufFeedback` 保留 render tranche，并为 `DmabufState` 准备 per-surface scanout feedback（当有前台全屏窗口且主平面存在可用格式时，通过 `DmabufFeedbackBuilder::new(render_dev, render_formats).add_preference_tranche(kms_dev, Some(TrancheFlags::Scanout), scanout_formats).build()` 下发给全屏窗口的 `wl_surface`；退出全屏时恢复默认 feedback）。
  4. `bridge/render.rs::push_scene_window`：当窗口为全屏（或无圆角裁剪的独立不透明窗口）时，使用 `render_elements_from_surface_tree(..., Kind::ScanoutCandidate)`（或通过 `Window::render_elements` 后仅对全屏窗口主表面标 `Kind::ScanoutCandidate`），使硬件 overlay/primary scanout 生效。
- **验证与回归测试**：
  - 单测：验证全屏窗口构建的 `WaylandSurfaceRenderElement` 的 `kind()` 为 `Kind::ScanoutCandidate`、`debug.linear_buffers = true` 时 scanout tranche 仅含 `Modifier::Linear`。
  - 真机验证：全屏播放/运行 GL 客户端，检查 `DrmCompositor` 是否命中 primary/overlay scanout，记录 CPU/GPU 帧时间变化。
  - 补审（2026-12-10）：全屏 root surface tree 改用 `render_elements_from_surface_tree(..., Kind::ScanoutCandidate)`，popup 保持 `Kind::Unspecified`；`direct_scanout_surfaces_are_overlay_candidates` 覆盖 kind 选择，`linear_buffer_debug_filter_keeps_only_linear_formats` 覆盖 `debug.linear_buffers = true` 的格式过滤。

---

## 3. Wave 3：90–120Hz 输入与 ECS 热路径

### P-06：拆分 `LastActivity` 消除 90Hz `Power` 变更级联（R-PERF-7）

- **现状与根因**：
  - `crates/nekoland-shell/src/policy/ingest.rs:514-527` 每次输入写 `power.last_activity` 把 `Res<Power>` 标脏，触发 `layout_work_areas`、`derive_window_states`（重建全量 `WindowTree`）、`sync_ui_surfaces`、`drive_output_power`、`rotation_needs_application` 5 个 system 在 90–120Hz 每次移动时全量重跑。
- **详细修法**：
  1. 在 `crates/nekoland-shell/src/system.rs` 定义独立资源：
     ```rust
     #[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
     pub struct LastActivity(pub Duration);
     ```
     从 `Power` 结构体移除 `last_activity` 字段，在 `ShellPlugin` / `Shell::new` 中注册并初始化 `LastActivity(now)`。
  2. 更新 6 处写/读点：
     - `policy/ingest.rs::ingest_activity`：改为 `mut last_activity: ResMut<LastActivity>` + `mut power: ResMut<Power>`；仅写 `last_activity.0 = last_activity.0.max(*at)`，**仅当 `power.state == PowerState::Dimmed && !clock.now.is_zero()` 时才通过 `DerefMut` 修改 `power.state = PowerState::Active`**（注意：不要在条件外解引用 `ResMut<Power>` 的可变引用，或先用 `power.as_ref()` 判断再写）。
     - `policy/ingest.rs`（`ingest_power`、`handle_idle` 等）和 `crates/nekoland/src/power.rs:87-94` 改读/写 `LastActivity`。
  3. 同步更新 `crates/nekoland-shell/src/policy/mod.rs` 中的 3 个单元测试（以及 `docs/spec/02-ecs.md` §3、`09-system.md` §4）。
- **验证与回归测试**：
  - 新增单测（修前必败）：40 窗口稳态后发送 `UserActivity(now + 11ms)` 并跑 `Shell::update()`，断言 `LayoutStats.last_work_area_updates == 0`、`LayoutStats.last_updates == 0`，且 `derive_window_states` / `sync_ui_surfaces` 未运行。
  - 扩展 `crates/nekoland-shell/benches/update.rs`：新增 `shell_update_40_windows_with_user_activity_90hz` 基准，断言 `<= 20 µs`。
  - 补审（2026-12-10）：基准已补齐并实测 **10.535–10.759 µs**，满足 20 µs 断言。

---

### P-07：缓存每输出 `VisibleWindowOrder`，消除每次指针移动 2–3× `WindowTree` 重建（R-PERF-8）

- **现状与根因**：
  - `crates/nekoland-shell/src/shell.rs:608-770` 中 `touch_owner`、`pointer_owner`、`visible_window_order` 每次调用都现建 5–8 个 uncached `world.try_query()` 并调用 `WindowTree::build`（6+ 堆分配）。
  - 鼠标在窗口上移动时 `pointer_owner` + `focus_under` 建 2 次；VirtualPad / 画布触控板移动（`bridge/virtual_pad.rs:251-253`、`bridge/gesture.rs:19-21`）建 **3 次**并多发一次 `pointer.frame()`。
- **详细修法**：
  1. 在 `crates/nekoland-shell/src/window_tree.rs` 新增缓存资源：
     ```rust
     #[derive(Resource, Default)]
     pub struct VisibleWindowOrderCache {
         pub by_output: HashMap<Entity, Vec<Entity>>,
     }
     ```
  2. 在 `PolicySet::Layout` 末尾（`derive_window_states` 之后）注册条件 system `rebuild_visible_window_order`，仅在 `OutputStage`、`OnOutput`、`ParentWindow`、`Stacking`、`Unmapped`、`OutputMode` 或 `RemovedComponents<Unmapped | ParentWindow | Window>` 发生变化时，对受影响输出重建一次 `by_output`（复用已有 `Vec` 容量）。
  3. `Shell::visible_window_order(&self, output: Entity) -> &[Entity]`（或兼容返回 `Vec<Entity>` / 新增 `visible_window_slice(&self, output: Entity) -> &[Entity]`，零写接口新增！）直接读 `VisibleWindowOrderCache`。
  4. `touch_on_window` / `touch_owner` / `pointer_owner` 直接遍历 `visible_window_slice(output).iter().rev()`；同时把 `touch_on_ui_surface`、`touch_on_popup` 改为单趟取最高优先级（不 `collect` + `sort` 临时 `Vec`），去掉 `touch_in_shell_zone` 对 `config.0.gestures` 的 `.clone()`。
  5. 合并 `bridge/virtual_pad.rs:235-267` 和 `bridge/gesture.rs:3-35` 中的指针移动：将 `inject_pointer_motion` 拆出接受 `relative: Option<(f64, f64)>` 的内部 helper，单次 `focus_under` 后在同一帧发 `pointer.motion` + `pointer.relative_motion` + **1 次** `pointer.frame()`。
  6. `crates/nekoland/src/bridge/touch.rs:453-465`：对 libinput 来源的 `touch_motion` 不发 `handle.frame(state)`，统一由 `InputEvent::TouchFrame`（`input_device.rs:371-375`）成批发送；仅 IPC `TouchCommand::MotionOn` 保留原有 `frame` 行为。
- **验证与回归测试**：
  - 单测：验证 `VisibleWindowOrderCache` 在映射、抬升、子对话框增删、分屏、切换输出后与实时 `WindowTree::build` 结果 100% 一致；验证静止状态下连续调用 100 次 `pointer_owner` 期间 `WindowTree` 构建次数为 `0`。
  - 集成测试：VirtualPad / 鼠标移动与多指触摸测试全绿。

---

### P-08：VirtualPad 零 `timerfd` 抖动、去冗余 `visuals` 与单输出 damage（R-PERF-7 / R-PERF-9）

- **现状与根因**：
  - `crates/nekoland-shell/src/virtual_pad.rs:1285-1305, 1487-1500` 在每次 `TouchMotion` 调用 `build_step` 算完 4 个 `PadVisualState`，`policy/virtual_pad.rs` 直接丢弃。
  - `policy/virtual_pad.rs:60-67` 每次 motion 都发 `Op::ArmTimer(VirtualPadTick, delay)`，bin 侧 `arm_timer_after` 加上新的 `clock_now()` 导致微秒抖动，每次触摸移动都拆/建 calloop `Timer`（`timerfd` syscall）。
  - `export.rs:408-412` 在 `virtual_pad.is_changed()` 时向**所有输出**标脏。
  - `bridge/virtual_pad.rs:81` 每帧克隆整份 `ShellConfig`；`bridge/input_device.rs:608-613` 每次触摸移动分配 `event.device().id()` `String`。
  - `apply_ops` 执行 `Op::VirtualPad` 注入指针移动时再把 `PointerAt` 发回 shell，造成下一轮 VBlank 额外空重画。
- **详细修法**：
  1. `VirtualPad` 的 `PadStep` 移除（或设为按需计算）`visuals` 字段，仅在渲染端调用 `pad.visuals(...)`。
  2. 在 `VirtualPad` 内记录 `armed_deadline: Option<Duration>`：只有当本次计算出的 `next_deadline != self.armed_deadline` 时才输出 `ArmTimer(VirtualPadTick, deadline.saturating_sub(now))`（或 `DisarmTimer`），并在 `Op::ArmTimer` 或 `TimerService` 中对 `VirtualPadTick` 采用稳定目标时间（若 `now` 与目标差值在 1 ms 抖动内不重新注册 `LoopTimer`）。
  3. `export.rs:408-412` 改为仅向 `state.virtual_pad.active_output`（及刚失去 pad 的上一次输出）`redraw.queue(output)`。
  4. `bridge/virtual_pad.rs:77-82` 改为借用 `world.get_resource::<ShellConfig>()` 所需字段（`theme`、`accent`、`font`、`font_cjk`、`virtual_pad`），消除整份 `Config` 克隆。
  5. `bridge/input_device.rs` 在 `InputState` 中维护 `touch_device_outputs: HashMap<usize, Entity>`（或按 libinput device ptr/udev sysname 在 `DeviceAdded`/`DeviceRemoved`/输出变更时缓存），`map_touch_position` 零 `String` 分配。
  6. `bridge/virtual_pad.rs::inject_motion` 产生的指针移动：仅当指针进入/离开顶边停留区或悬停在通知横幅上时才回发 `PointerAt`（或直接不因普通画布移动触发额外 `PointerAt` 重画）。
- **验证与回归测试**：
  - 集成测试（修前必败）：打开 VirtualPad 并连续注入 50 次 `TouchMotion`，断言 `stats.timer_registration_total` 增量 `<= 2`；双输出下仅 `active_output` 的 `frames.rendered` 增加。

---

### P-18：消除渲染热路径每帧大对象克隆、缓存时钟与就地 LRU（R-PERF-5 / R-PERF-10）

- **现状与根因**：
  - `bridge/top_bar.rs:158-284` 每帧克隆 `Config`、`SystemStatus`、`Osk`（含全套布局），调 `jiff::Zoned::now()` + 3× `strftime` + 2× `.replace()`。
  - `bridge/osk.rs:27-34` 即使 `!osk.visible` 也先 `.clone()` 整份 `Osk`。
  - `bridge/launchpad.rs:36-47, 232-250` 每帧克隆 `AppList.entries` 两遍 + 克隆 `Config` + O(W×A) 查找。
  - `ui_runtime.rs:259-268` 每帧 `prune_surfaces` 建 `HashSet`；`render.rs:232-268` / `icon.rs:69-111` 命中时 `remove` + `insert` + `trim_to_limit()`；`window_intersects_output` 每帧重复算 3 遍；`render.rs:1538` 每帧解析 `wallpaper_color` hex。
  - `bridge/{control_center,notification_center,menu,switcher,window_list,title_bar,banner,osd}.rs` 每帧克隆 `Config`/`SystemStatus`/`Osk`/`OutputStage`。
- **详细修法**：
  1. **早退不克隆**：`build_osk`、`build_launchpad`、`build_notification_center`、`build_power_dialog`、`build_menu`、`build_switcher` 等先用不可变借用检查 `visible/open/progress`，不可见立即 `return None`，零克隆。
  2. **时钟缓存**：在 `UiRuntime` 存 `cached_clock: Option<(u64 /* minute_bucket */, String /* format */, String /* text */)>`，仅在分钟桶号变化、手动时钟前进或 `clock_format` 变化时调用一次 `jiff` + `format_clock`。
  3. **不克隆 `Config`/`Osk`/`SystemStatus`/`AppList` 来算 hash**：
     - 给 `top_bar_view_hash`、`title_bar`、`osk`、`launchpad` 等拆分“先借用 `&World` 直接算 `view_hash`”，仅当 `dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()` 时才构造 `View` 结构体（99% 的普通应用帧直接命中缓存返回，**0 克隆、0 堆分配**）。
     - `AppList` 内部增加 `revision: u64`（每次 `AppListMsg` 自增）与 `by_id: HashMap<String, usize>`、`by_icon: HashMap<String, usize>`；`LaunchpadState` 的 hash 直接混入 `app_list.revision` 而不逐条哈希 100+ 个 `AppEntry`；`launchpad_icons` 用 `by_id` O(1) 查 `icon_path` 且零克隆。
  4. **`UiRuntime::prune` 按需运行**：仅当 `surfaces` 数量与 World 中 `UiSurface` 数量不等或某 `Entity` 不再 `world.contains_entity(entity)` 时才做清理（用 `self.surfaces.retain(|entity, _| world.get::<UiSurface>(*entity).is_some())` 就地裁剪，**彻底去掉 `HashSet` 分配与 `try_query`**！）。
  5. **`UiRenderCache` 就地 LRU**：
     - 命中时用 `self.images.get_mut(&key)` 就地更新 `last_used`（仅当 `image.texture.is_none()` 需要 `import_memory` 时才借用 `renderer`，把 `rgba` `take()` 出来导入后再写回 `image.texture`）。
     - 只在 `accept_image` / 新纹理导入时调用 `trim_to_limit()`，不在缓存命中路径扫描全表。
  6. **单趟可见窗口筛选与缓存清屏色**：
     - `prepare_frame` 中把 `visible_windows` 按 `window_intersects_output` 预过滤一次（保留一份全量只给 `frame_callbacks` 如需要，或分开），`build_title_bars`、`grip_elements`、`push_scene_windows` 不再重复计算。
     - `title_bars`、`title_icons` 在窗口数 `<= 16` 时用 `Vec` 线性查找替代每帧建 3 个 `HashMap`。
     - 在 `UiRuntime` 缓存解析后的 `wallpaper_color: (String, Color32F)`。
- **验证与回归测试**：
  - 单测：`UiRuntime::prune` 清理死实体保留活实体；`AppList` 索引查询一致性；`cached_clock` 分钟切换刷新。
  - 全量测试 + 真机/headless `stats.frames.cpu_us_avg` 对比记录。

---

### P-19：精简 `wl_surface::commit` 热路径（R-PERF-10）

- **现状与根因**：
  - `crates/nekoland/src/runtime.rs:76-177` 每次客户端提交帧都调两次 `sync_window`、两次克隆 `info.icon`、克隆 `app_id`/`title`、无条件 `update_foreign_toplevel`；`handlers.rs:328` 对普通窗口也跑 `ensure_layer_configured`；`handlers.rs:358` 重复调 `sync_keyboard_focus`；`handlers.rs:347` 用 `surface` 而非 `root` 找输出。
- **详细修法**：
  1. `crates/nekoland/src/runtime.rs::after_commit`：
     - 合并两次 `with_renderer_surface_state` 为一次，一次读出 `(has_buffer, client_size)`。
     - 将两次 `state.shell.sync_window` 合并为**一次**；在 `with_states(&root, ...)` 内直接比对 `world.get::<AppInfo>(entity)` 和 `world.get::<SizeHints>(entity)`，仅当 `app_id`/`title` 真的变化时才克隆字符串并调 `update_foreign_toplevel`。
     - 在 `crates/nekoland-shell/src/shell.rs:363-370` 中，当 `icon` 参数为 `None` 时直接只比较 `info.app_id != app_id || info.title != title`，不再执行 `info.icon.clone()`。
  2. `crates/nekoland/src/handlers.rs::commit`：
     - 先求一次 `root`（传入 `after_commit`，避免走两遍 `get_parent` 链）。
     - 若 `runtime::surface_entity(&root)` 在 `self.handles.toplevels` 中，跳过 `ensure_layer_configured`。
     - 输出查找使用 `&root` 而非 `surface`（修复 subsurface commit 回退首输出的问题）。
     - 移除第 358 行的 `runtime::sync_keyboard_focus(self)`（已在 `after_dispatch` 统一执行，且 `enter_mapped_window` / `leave_mapped_window` 已处理映射切换）。
- **验证与回归测试**：
  - 单测：`sync_window` 在 `icon = None` 且元数据未变时不标脏 `AppInfo`。
  - 集成测试：验证 subsurface commit 路由到正确输出、窗口映射/解映射与焦点切换测试（`m0`、`m2`、`m3`）全绿。

---

### P-20：ECS 补齐 `.run_if` 条件、去空写与预解析快捷键（R-PERF-7 / R-PERF-10）

- **现状与根因**：
  - `crates/nekoland-shell/src/lib.rs:184-353` 约 45/57 个 system 无 `.run_if` 条件，其中 `layout_thumbnails`（Overview 静止时每轮分配 5 `Vec` + O(N²)）、`update_banner_hover`（每轮扫所有 `UiSurface`）、`osk::apply_shell_config_system`（每轮深比较）、`clear_stale_fullscreen`、`drive_ui_motion`、`tick_virtual_pad`、`track_active_output` 持续空转。
  - `export.rs:108` 和 `policy/stage.rs:433-435` 无条件执行 `Commands::remove`；`SetSplitRatio` / `interacted_with` / `destroyed` 无判等就 `DerefMut` 改 `OutputStage`。
  - `bridge/input.rs:182-194, 390-435` 每次按键调用 6× `keysym_from_name` 并重新切分 `config.bindings`。
  - `power.rs:44` 熄屏后又调 `queue_all_outputs()`；`state/mod.rs:470-490` `after_dispatch` 重复调 `clock_now()` 且每轮新分配 `FrameInput.next_present`。
- **详细修法**：
  1. **ECS 条件调度**（`crates/nekoland-shell/src/lib.rs` 及对应 policy 模块）：
     - `osk::apply_shell_config_system.run_if(resource_changed::<ShellConfig>)`
     - `policy::layout_thumbnails.run_if(thumbnail_layout_inputs_changed)`（监听 `WindowListState`、`OutputStage`、`OutputMode`、`WorkArea`、`Unmapped`、`OnOutput`、`ParentWindow`、`RemovedComponents`）
     - `policy::update_banner_hover.run_if(banner_hover_inputs_changed)`（`banner.visible && (gestures.is_changed() || banner.is_changed())`）
     - `policy::clear_stale_fullscreen.run_if(stale_fullscreen_inputs_changed)`（`Changed<OutputStage>` 或 `Changed<WantsFullscreen>`）
     - `policy::drive_ui_motion.run_if(any_ui_motion_active)`（检查 5 个控制器是否有任一 `is_animating()` 或对应资源变更）
     - `policy::tick_virtual_pad.run_if(virtual_pad_needs_tick)`（`pad.enabled && pad.has_active_motion_or_timer()`）
     - 消息消费 system 加上 `on_message::<...>`（`OwnedTouch`、`OwnedPointer`、`ClientMsg`、`UiActionMsg`、`KeyPress`、`KeyAction`、`TimerFired` 等）。
  2. **去空写**：
     - `export_configures` 查询加 `Has<ConfigurePending>`，仅当 `has_pending` 时才 `commands.entity(entity).remove::<ConfigurePending>()`。
     - `apply_layout_commands`（`MoveWindow`）查 `Has<SnapPreview>` 后再 `remove::<SnapPreview>()`；单窗口纯位移拖拽时不触发全量其他窗口的 `layout_windows`。
     - `SetSplitRatio`、`interacted_with`、`destroyed` 改用 `bypass_change_detection()` + 仅在状态真实变更时调 `set_changed()`。
  3. **快捷键预解析**：
     - `bridge/input.rs::handle_system_key` 改为直接匹配 `smithay::input::keyboard::keysyms::{KEY_XF86PowerOff, KEY_XF86AudioRaiseVolume, KEY_XF86AudioLowerVolume, KEY_XF86AudioMute, KEY_XF86MonBrightnessUp, KEY_XF86MonBrightnessDown}` 常量。
     - 在 `InputState` 中维护 `parsed_bindings: Vec<ParsedBinding>`，在启动与 `reload_config()` 时解析一次，`configured_binding` 直接做纯整数/位掩码匹配。
  4. **熄屏与 `after_dispatch` 清理**：
     - `power.rs:44` 仅在 `!matches!(next, PowerState::Off | PowerState::Suspending)` 时调用 `queue_all_outputs()`；`render.rs::render_output_inner` 将 `power_on` 检查提前到 `prepare_frame` 之前。
     - `Nekoland` 复用一个 `frame_input: FrameInput` 缓冲，`frame_next_present` 复用同一次 `now`。
- **验证与回归测试**：
  - 单测：Overview 静止时 `layout_thumbnails` 不重跑；无横幅时 `update_banner_hover` 不重跑；熄屏不触发 `prepare_frame`。
  - 跑 `cargo bench -p nekoland-shell`，验证 40 窗口空闲和 90Hz 输入基准均大幅优于预算。

---

## 4. Wave 4：启动 I/O、D-Bus 隔离与构建收尾

### P-12：精准 D-Bus 订阅、解耦 Fcitx 与系统总线、按需查 Wi-Fi AP（R-PERF-11）

- **现状与根因**：
  - `crates/nekoland/src/dbus_system.rs:84-93` 订阅了全系统无过滤的 `org.freedesktop.DBus.Properties`（且第 156 行 `ObjectManager` 分支成了死代码）。
  - 任何 NM 信号都触发 `refresh_network` 串行查所有 Wi-Fi AP（30–60 次 RPC），即使 Wi-Fi 列表未打开。
  - `crates/nekoland/src/dbus.rs:341-360` 单循环串行 await 请求与信号，慢速 NM / `wpctl` 队头阻塞 Fcitx5 打字。
  - `dbus_system.rs:658-722` 每次 RPC 新建 `Proxy::new`；`dbus_system.rs:811-832` 每次调亮度重扫 `/sys/class/backlight`；`wpctl` 线程用 `thread::sleep(10ms)` 轮询子进程。
- **详细修法**：
  1. **精准 Match Rule**：
     - 在 `dbus_system.rs` 为 4 个服务分别建立带 `sender` / `arg0` 过滤的 match rule：
       - UPower：`interface = Properties, path = /org/freedesktop/UPower/devices/DisplayDevice, arg0 = org.freedesktop.UPower.Device`
       - NetworkManager：`interface = Properties, sender = org.freedesktop.NetworkManager`（或 `arg0namespace = org.freedesktop.NetworkManager`）
       - BlueZ：`interface = Properties, sender = org.bluez` + 单独一条 `interface = org.freedesktop.DBus.ObjectManager, sender = org.bluez`（让 `InterfacesAdded`/`InterfacesRemoved` 真正生效）
       - SensorProxy：`interface = Properties, path = /net/hadess/SensorProxy, arg0 = net.hadess.SensorProxy`
     - 将上述 4 组流合入 `futures_util::stream::select_all`（熄屏 `SetStatusSubscriptions(false)` 时 drop UPower/NM/BlueZ 流，保留 `R-SYS-1`）。
  2. **解耦会话总线与系统总线**：
     - 在 `dbus` 线程的 zbus executor 上，把 **会话总线循环**（Fcitx5 + 通知）和 **系统总线循环**（UPower/NM/BlueZ/Sensor/logind/`wpctl`）拆成两个独立的 `async` task，通过各自通道接收对应 `DbusRequest`（路由仍在主线程发单一通道或分两条 channel，不新增 OS 线程，完全满足 `R-THREAD-1`！）。
  3. **拆分网络刷新与状态去重**：
     - `refresh_network_summary`：只拉 `WirelessEnabled`、active device 与 `ActiveAccessPoint`（3–4 次 RPC），供顶栏图标使用。
     - `refresh_network_aps`：仅在 `ScanWifi` 或控制中心/Wi-Fi 菜单打开（新增轻量 `SystemRequest::SetWifiListVisible(bool)`）时才调 `GetAllAccessPoints` 并用 `futures_util::future::join_all` 并发查 AP 属性，同时对连续 NM 信号做 250 ms 防抖。
     - 在 D-Bus 线程缓存上次发送的 `BatteryInfo`/`NetworkInfo`/`BluetoothInfo`，值未变时不向 calloop channel 发送，避免无谓唤醒主循环。
  4. **其他清理**：
     - `backlight_device()` 缓存到 `OnceLock<Option<(PathBuf, u64)>>`。
     - `dbus.rs` / `dbus_system.rs` 优先直接用 `connection.call_method(...)` 替代每次 `Proxy::new`。
     - `wpctl` 线程去掉 `thread::sleep(10ms)` 轮询，改为在带超时监控的辅助 wait（如 `waitpid` + pipe/超时期限或一次性 timer）完成，消除 10 ms 延迟毛刺。
- **验证与回归测试**：
  - 集成测试（修前必败）：在私有总线上用无关服务连发 50 条 `org.freedesktop.DBus.Properties.PropertiesChanged` 信号，断言合成器 `dbus` 线程和主循环零额外处理/唤醒；模拟慢速系统总线响应时 Fcitx5 按键不阻塞；现有 `m4`、`m5`、`m6` D-Bus 与 60 秒熄屏唤醒测试全绿。

---

### P-21：`.desktop` 扫描异步化、图标目录预索引与搜索预归一化（R-PERF-11）

- **现状与根因**：
  - `crates/nekoland/src/state/mod.rs:408-410, 509-519` 启动和 `.desktop` 变更都在主线程同步调用 `apps::scan_with_icon_theme`。
  - `crates/nekoland/src/apps.rs:426-467` 的 `find_icon_in_roots` 5 层循环每个应用最多发 432–648 次 `stat()`，且 `/usr/share/pixmaps` 在内层循环里把**同一路径重复 `stat()` 36 次**；`current_desktops()` 每个 `.desktop` 重读环境变量。
  - `crates/nekoland/src/ui_runtime.rs:728-766` 的 `app_display_name` 在渲染线程同步 `read_to_string` 读 `.desktop`。
  - `crates/nekoland-ui/src/launchpad.rs:143-149` / `nekoland-shell/src/apps.rs:22-33` 每次重画逐 app、逐 keyword 重新 `.to_lowercase()`。
  - `crates/nekoland-ui/src/lib.rs:134-156` 在主线程渲染期间同步调 `resvg` 光栅化内置 SVG 图标，且两份 crate 重复 `include_str!` 了 25 个 SVG。
- **详细修法**：
  1. **迁入 `loader` 线程**：
     - 在 `LoaderRequest` 增加 `ScanApps { icon_theme: String }`，在 `LoaderEvent` 增加 `Apps(Vec<AppEntry>)`。
     - 启动时（`state/mod.rs:408`）和 `Debounce::Apps`（`state/mod.rs:510`）改为向 `loader` 线程发 `ScanApps`，主线程收到 `LoaderEvent::Apps` 后发 `AppListMsg`。
     - 注意：在 `loader` 启动初始化阶段立即入队一次 `ScanApps`（紧随字体加载之后），并保持测试用 `NEKOLAND_TEST_APPS` / headless 启动等待逻辑兼容。
  2. **图标目录一次建索引**：
     - 在 `apps.rs` 新增 `IconIndex::build(icon_theme: &str)`：按优先级顺序遍历实际存在的 `{root}/{theme}/{size}/{category}` 及 `/usr/share/pixmaps`（**每个目录只 `read_dir` 一次**，pixmaps 单独处理不再套 `themes × sizes × categories` 循环！），用 `entry(stem).or_insert(path)` 建 `HashMap<String, PathBuf>`。
     - `scan_roots` 复用单次 `IconIndex`、单次 `current_desktops()` 与单次 `PATH` 目录缓存，将 10,000–30,000 次 `stat()` 压到 ~30 次 `read_dir`。
     - `find_icon`（给单次 `ResolveIconPath` 用）也修复 `pixmaps` 36× 重复 bug。
  3. **`app_display_name` 查内存 `AppList`**：
     - `top_bar_app_name` 先在 `world.get_resource::<AppList>()` 的 `by_id` 中查 `entry.name`，命中零 I/O；未命中再走 `app_names` 缓存（缺失时回退 `app_id` 而不在渲染线程同步读盘）。
  4. **预归一化搜索键**：
     - `AppEntry` 增加 `search_haystack: String`（或在 `scan` 时把 `id`/`name`/`keywords` 全部小写化），`matches_query(&self, normalized_query: &str)` 零堆分配做 `.contains(normalized_query)`。
  5. **内置 SVG 统一与尺寸量化**：
     - 消除 `crates/nekoland/src/icons.rs` 与 `crates/nekoland-ui/src/icons.rs` 重复的 25 份 `include_str!`，统一由 `nekoland-ui::icons` 提供；`IconCache::texture` 将 `size` 量化到 4 px 档位（如 `((size + 3) / 4) * 4`）并在启动预热阶段提前光栅化常用顶栏/控制中心/OSK 图标。
  6. **systemd 启动子进程去冗余阻塞**：
     - `crates/nekoland/src/bridge/app.rs:120-169` 的 `import-environment` / `dbus-update-activation-environment` 合并或异步派发，不串行卡住首帧进入主循环。
- **验证与回归测试**：
  - 单测：`IconIndex::build` 优先级与旧 `find_icon_in_roots` 结果完全一致（含 `pixmaps`、主题优先、尺寸优先、`svg > png > xpm`）；`matches_query` 中文/拼音/英文大小写不敏感测试全绿。
  - 全量测试通过，实测启动到首帧耗时下降。

---

## 5. P-22：构建配置、依赖清理与分配器评估（R-PERF-12）

- **改动项**：
  1. `crates/nekoland/Cargo.toml`：删除未使用的直接依赖 `unicode-segmentation`。
  2. `Cargo.toml`：
     - `jiff = { version = "0.2", default-features = false, features = ["std", "tz-system", "tzdb-zoneinfo"] }`（裁掉未用平台/串联 tzdb 代码）。
     - 评估将 `tracing-subscriber` 的 `env-filter` 替换为 `filter::Targets`（支持标准 `RUST_LOG=nekoland=debug,warn` 语法，砍掉 `regex-syntax` + `regex-automata` ~200 KiB `.text`；若确认需要正则过滤指令则保留并记录理由）。
     - `[profile.release]`：保留 `debug = "line-tables-only"` 给开发排查，或新增 `[profile.dist]`（继承 `release` + `strip = "debuginfo"` + `lto = true`）专门用于平板部署构建。
  3. **多 arena RSS 滞留缓解**：
     - 在 `loader.rs` 字体初始化及大图解码完成后调用一次 `#[cfg(target_env = "gnu")] unsafe { libc::malloc_trim(0); }`，实测对比真机稳态 RSS；如收益不足再做 `mimalloc` A/B 对比并记入 `docs/metrics.md`。
- **验证**：
  - `cargo check --workspace --all-targets`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1`、`aarch64` release 交叉编译全绿；记录体积与真机 RSS 变化。

---

## 6. 执行与度量纪律

1. **先立基线**：开始 Wave 1 前，在本地跑一次 `cargo bench -p nekoland-shell`、记录当前 headless RSS/帧时与 aarch64 二进制大小，写入 `docs/metrics.md` 作为 P 阶段基线。
2. **逐项提交、逐项验证**：严格按 `P-01..P-22` 一个任务一个提交（必要时 `P-17` 拆为 `P-17a..P-17e`），每次提交前跑满 `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1`。
3. **每波结束复核**：检查唤醒测试、截图 artifacts 与结构计数（`shell_write_api = 13`、`relayout/dispatch = 0`、`fn(&mut World) = 0`），并在真机在线后部署整波产物更新 `docs/metrics.md`。

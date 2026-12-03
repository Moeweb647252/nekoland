# 04 渲染与帧调度

## 1. 画面层级

每个输出的画面从下到上：

| 层 | `UiLayer` | 内容 | 备注 |
|---|---|---|---|
| 1 | | 壁纸 | 图片（配置 `ui.wallpaper`）或内置壁纸；窗口列表和 Launchpad 打开时换成模糊版（07 §2.2） |
| 2 | | layer-shell 的 `background` 和 `bottom` | 第三方程序 |
| 3 | `Stage` | 舞台 | 二选一：画布上的应用窗口，连同合成器画的标题栏、贴边预览框、popup 和子对话框；窗口列表的 `scrim`、缩略图和标题 |
| 4 | | layer-shell 的 `top` | |
| 5 | `TopBar` | 顶栏 | 前台应用全屏时隐藏 |
| 6 | `Launcher` | Launchpad | 全屏，盖住顶栏 |
| 7 | `Popup` | 菜单、控制中心、通知中心、通知气泡、窗口切换器 | 不压暗下面的内容 |
| 8 | `Osk` | 屏幕键盘和候选栏 | |
| 9 | | 输入法 popup | input-method-v2 的 popup surface |
| 10 | | layer-shell 的 `overlay` | |
| 11 | `Osd` | OSD、电源对话框、确认对话框 | 对话框下面铺 `scrim` |
| 12 | | 光标 | 只在用鼠标或触控板时显示 |

**R-RENDER-1**：会话锁定期间只渲染四样东西：锁屏 surface、屏幕键盘、OSD、电源对话框，其他层一律不画。`SessionLocker::lock()` 要等第一帧只含锁屏内容的画面提交以后才调用。例外：输出熄屏时什么都看不到，而且提交帧会重新打开 CRTC（09 §4），所以直接调用（同 niri）。

## 2. render element

只用 `GlesRenderer`，所以 element 枚举直接绑定具体的渲染器：

```rust
render_elements! {
    pub NekoElement<=GlesRenderer>;
    Surface = WaylandSurfaceRenderElement<GlesRenderer>,
    Texture = TextureRenderElement<GlesTexture>,                     // 界面块、壁纸、快照
    Solid = SolidColorRenderElement,                                 // 压暗、纯色块
    Shader = PixelShaderElement,                                     // 贴边预览框
    Moved = RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>>, // 动画和卡片
    Clipped = CropRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,  // 尺寸不符的窗口
}
```

构建规则：

- 渲染时按 §1 的层级查询 World，生成这一帧的 element 列表。用到的数据有：`Stage`、`LayoutRect`、`Visual`、界面块（`UiSurface` 及其纹理）、`Osk`，以及 smithay 的 surface 树。
- **R-RENDER-2**：每帧的 element 列表放进一个复用的 `Vec`，不每帧重新分配。
- **R-RENDER-3**：没有动画时，全屏窗口的 surface 直接用原始的 `WaylandSurfaceRenderElement`，不包缩放、位移、裁剪或圆角 shader。这样 `DrmCompositor` 才有机会把它直接放上硬件平面。其他窗口要画圆角，见 §9。
- 每个界面块对应一张纹理和一个稳定的 smithay `Id`，这个映射存在 `UiRuntime` 的界面块表（Entity → `UiTexture`）。egui 重画了这块的纹理时换一个新的 `ElementId`，damage tracking 才知道它变了。只改 `UiOffset`、`UiOpacity`、`UiScale` 时不重画纹理。

## 3. 重画状态机

每个输出一个 `RedrawState`，沿用 niri 的五状态设计：

```rust
pub enum RedrawState {
    Idle,
    Queued,
    WaitingForVBlank { redraw_needed: bool },
    WaitingForEstimatedVBlank(TimerKey),
    WaitingForEstimatedVBlankAndQueued(TimerKey),
}
```

| 当前状态 | 事件 | 新状态 | 附带动作 |
|---|---|---|---|
| `Idle` | 标脏 | `Queued` | |
| `Queued` 或 `…AndQueued` | 渲染，有 damage | `WaitingForVBlank { redraw_needed: false }` | 提交帧，然后发帧回调（§5）。`…AndQueued` 先取消 timer |
| `Queued` 或 `…AndQueued` | 渲染，没有 damage，有客户端在等帧回调 | `WaitingForEstimatedVBlank(t)` | 注册估算 VBlank 的 timer |
| `Queued` 或 `…AndQueued` | 渲染，没有 damage，也没人等帧回调 | `Idle` | |
| `WaitingForVBlank { .. }` | 标脏 | `WaitingForVBlank { redraw_needed: true }` | |
| `WaitingForVBlank { n }` | VBlank | `n` 为真时 `Queued`，否则 `Idle` | 只发 presentation feedback。帧回调在渲染后就已经发过了（niri 也是这样） |
| `WaitingForEstimatedVBlank(t)` | 标脏 | `WaitingForEstimatedVBlankAndQueued(t)` | |
| `WaitingForEstimatedVBlank(t)` | timer 触发 | `Idle` | 发帧回调 |
| 任意 | 熄屏、VT 切走、输出移除 | `Idle` | 取消 timer |

- `redraw_queued_outputs()` 只渲染处于 `Queued` 和 `WaitingForEstimatedVBlankAndQueued` 的输出。
- **R-RENDER-4**：没有 damage 时不提交帧（DRM 后端不做 atomic commit），也就不会有下一个 VBlank。画面静止时，输出停在 `Idle`。
- 有动画在跑时，策略每轮写 `RedrawRequest`，输出在每次 VBlank 后回到 `Queued`。动画结束后不再写，输出自然回到 `Idle`。

## 4. 帧时间

每轮 `update()` 之前，bin 算出下面这些时间，作为 `FrameInput` 交给 `Shell::update`，由 shell 写进 `FrameClock`（02 §6）：

- `now`：当前时间。手动时钟模式下取手动时钟的值。
- 每个输出的 `next_present`：下一帧的预计上屏时间。
  - 计算方法：取最近一次 VBlank 的时间戳 `t0` 和刷新周期 `T`，`next_present` 是 `t0 + k·T` 中第一个不早于 `now` 的值。
  - 没有 VBlank 记录时，就用 `now`。

动画按它所在输出的 `next_present` 采样。这样画出来的位置对应的是“这一帧上屏的那一刻”，而不是“开始渲染的那一刻”。

## 5. 帧回调与 presentation

**帧回调**

- 一个输出渲染完（或者被判定没有 damage）之后，给这个输出上可见的 surface 发帧回调，范围包括：
  - 前台窗口及其 popup、子对话框；
  - layer surface；
  - 锁屏 surface；
  - 输入法 popup；
  - 光标 surface。
- 节流：每个输出维护 `frame_callback_seq`，每个刷新周期加一。surface 在 `data_map` 里记下自己上次收到回调时的 seq，相同就不再发（niri `send_frame_callbacks` 的做法）。
- **R-RENDER-5**：不可见的 surface 不发帧回调。不可见包括四种情况：在后台、窗口列表打开时（只显示缩略图）、输出熄屏、会话锁定时锁屏以外的内容。这些窗口同时会收到 `suspended` 状态（06 §8）。

**presentation feedback**

- tty 后端：用 page flip 事件带的时间戳和序号，`Kind` 根据实际情况设置 `Vsync`、`HwClock`、`HwCompletion`、`ZeroCopy`。
- headless 和 winit 后端：用模拟或估算的时间，`Kind` 为空。

## 6. damage 与标脏

以下情况会把输出标脏（`RedrawState` 从 `Idle` 变成 `Queued`）：

- 客户端提交了在这个输出上可见的 surface；
- 内置界面节点变化、动画进行中，策略写了 `RedrawRequest`；
- `ExportSet::Damage` 发现某个窗口的 `LayoutRect`、`Visual` 或 `TargetStates` 变了，放进 `UpdateOutput.redraw`；
- 光标移动、光标图像变化；
- 输出模式、变换、缩放变化。

真正画哪些区域，由 damage tracking 决定：tty 后端用 `DrmCompositor` 内置的，headless 和 winit 用 `OutputDamageTracker`。

## 7. 各后端

### 7.1 headless（开发和测试）

- 渲染器：`EGLDisplay::new(EGLSurfacelessDisplay)` → `EGLContext` → `GlesRenderer`。在虚拟机上跑的是 Mesa 的 llvmpipe。
- 输出由命令行指定，可以有多个：`--output 1280x800@60`，后面可以接 `:1.5` 表示缩放。
- 每个输出有两块离屏纹理轮换使用，配一个 `OutputDamageTracker`。
- 渲染出画面后，用 `HeadlessVBlank` timer 在一个刷新周期后模拟 VBlank。没有画面就不注册。手动时钟模式下，这个 timer 由 `clock advance` 驱动。
- 输入只能通过 IPC 的 `inject` 命令（10 §3）注入，走和 libinput 相同的处理路径。

### 7.2 winit（推迟）

开发虚拟机上没有桌面，这个后端写了也没法验证，所以推迟到有人在桌面环境上开发时再做（2026-11-29 定）。到时按下面的设计实现：

- 一个 winit 窗口就是一个输出。`WinitEvent::Resized` 改输出模式，`Redraw` 把输出标脏。
- winit 的键盘、指针和触摸事件交给与 libinput 相同的处理路径。
- 宿主不提供 VBlank，帧节奏沿用 niri winit 后端的做法：提交后直接回到 `Idle`；有动画时调 `window().request_redraw()`，节奏由宿主合成器和 EGL 的交换间隔决定。
- 这个后端只用来开发调试，不做唤醒验收。

### 7.3 tty（真机，以及虚拟机的控制台）

- 会话：`LibSeatSession`。设备发现：`UdevBackend`。
- 设备选择：
  - v1 只用一个能做 KMS 的 DRM 设备：优先选带内置屏连接器（eDP、DSI 等）的那个，否则取第一个。其他 DRM 设备记一条日志后忽略。
  - 在这个设备的 GBM 上建 EGL 和 `GlesRenderer`。Mali 的 GPU 和显示控制器分属两个设备，由 Mesa 的 kmsro 接起来；虚拟机上的 bochs-drm 则由 Mesa 的 kms_swrast 处理。合成器不需要分别处理这两种情况。
  - 配置 `debug.render_node` 可以手动指定设备，对应 niri 的 `render-drm-device`。真机上选错设备时用它绕过（research 第 9 节）。
- 每个连接器对应一个 `DrmCompositor`。连接器和 CRTC 的分配用 smithay-drm-extras 的 `DrmScanner`。
- 分配器：`GbmAllocator`，flags 为 `RENDERING | SCANOUT`；framebuffer 用 `GbmFramebufferExporter` 导出。
- 渲染：`render_frame`；结果非空时 `queue_frame`；收到 `DrmEvent::VBlank` 后调 `frame_submitted`，再推进状态机。
- dmabuf feedback：
  - 主设备取 `EGLDevice::device_for_display(...).try_get_render_node()`，取不到就用 KMS 设备的节点。
  - 前台窗口全屏时，加一个 scanout tranche，格式取 primary plane 支持的格式。
- 配置 `debug.linear_buffers = true` 时，只允许 LINEAR modifier。这是真机上 AFBC 出问题时的退路。
- 会话暂停（VT 切走）时，暂停 libinput 和 DRM，停止渲染。恢复时激活 DRM，调 `DrmCompositor::reset_state()`，然后标脏所有输出。
- 熄屏：`DrmCompositor::clear()`（参考 niri 的 `set_monitors_active`）。亮屏时重新提交一帧。

## 8. 截图与快照

- **截图**（IPC `screenshot`，以及 M6 的 image-copy-capture）：把当前画面的 element 渲染到一块离屏 `GlesTexture`，`copy_framebuffer` 后再 `map_texture`。IPC 截图编码成 PNG 写到文件。三个后端用同一套代码。
- **快照**：需要旧画面做过渡动画时（目前只有旋转），在切换前把当前画面渲染成一张输出大小的纹理，动画结束就释放。

## 9. 效果

- 贴边预览框：用 `compile_custom_pixel_shader` 编译 SDF shader，启动时编译一次。窗口阴影不做：在平板 GPU 上代价高，U6 真机评估后去掉。
- 窗口圆角（07 §3.4）：照 niri 的 `src/render_helpers/clipped_surface.rs`，用 `compile_custom_texture_shader` 编译一个按 SDF 裁圆角的纹理 shader，可以指定只裁其中几个角：有合成器标题栏的窗口只裁下面两个角，上面两个角由标题栏画（07 §3.4）。绘制窗口和缩略图的 surface 时用 `override_default_tex_program` 换上它。这个 shader 做好之前先用直角。全屏窗口不用它（R-RENDER-3）。
- 内置界面里的圆角、阴影和文字都由 egui 画进界面块的纹理（07 §2.2），不用这里的 shader。
- 毛玻璃：v1 不做（07 R-UI-5）。需要模糊背景的地方用预先模糊好的壁纸。
- 内置的 shader 都按 GLSL ES 1.00 写，保证在 GLES 2.0 上也能用。

## 10. GPU 资源

| 资源 | 上限 | 释放时机 |
|---|---|---|
| 界面块纹理 | 每块一张，大小等于块的物理尺寸 | 块关闭时；Launchpad 和窗口列表关闭后保留一张，供下次打开 |
| egui 字形图集 | 每个输出一张 | 输出移除 |
| 图标纹理缓存 | 16 MB | LRU；系统图标、应用图标共用上限 |
| 壁纸和模糊版壁纸 | 每个输出各一张 | 壁纸或输出尺寸变化 |
| 旋转快照 | 一张输出大小的纹理 | 动画结束 |
| headless 离屏纹理 | 每个输出两张 | 输出移除 |

- **R-RENDER-6**：只在渲染完一帧之后调用 `cleanup_texture_cache()`，不每轮循环都调，以免在空闲时把 GPU 唤醒。
- 上面的上限放在配置的 `debug` 段，真机上再调整。

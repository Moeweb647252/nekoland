# nekoland 实现路径调研：基于 bevy_ecs + smithay 的平板 Wayland 合成器

> 调研日期：2026-11-29。文中的版本号、提交号以及“支持 / 不支持”都是当天的状态，会过时。升级依赖或依据本文做决定之前，请先重新核对。
>
> 文中的实测数据来自 [`ecs-bench/`](./ecs-bench/)，复现方法见[附录 B](#附录-b复现基准)。
>
> 其中“主屏 / 启动器”方案已废止：当前设计是横向无限画布，应用统一通过 IPC `spawn` 或 `autostart` 启动。

## 0. 硬性约束

后续设计和实现，包括交给 agent 的任务，都以下面四条为前提：

1. **事件驱动，空闲时零唤醒。**
   - 主循环是 `calloop::EventLoop::run(None, …)`，不存在固定周期的帧循环。
   - 能唤醒合成器的只有 fd 事件：输入、客户端请求、DRM VBlank、按需注册的一次性 timer，以及辅助线程、IPC、inotify 之类的事件。完整清单见 spec 01 的 R-LOOP-1。
   - 画面静止或熄屏时，合成器不应该有任何周期唤醒。
2. **只有一个 World。** 不在多个 World / SubApp 之间同步快照，也不引入“稳定 ID”这种中间层。
3. **渲染交给 smithay**（`GlesRenderer` + `DrmCompositor`），不引入 bevy_render / wgpu。
4. **smithay 钉 git rev；bevy 关闭默认 feature，使用单线程执行器。**

范围（2026-11-29 定，详见[第 10 节](#10-已定决策)）：

- 硬件是 ARM64 平板。GPU 目前只适配 Panfrost，直接用 Mesa 的 GLES 驱动。
- 屏幕键盘、画布、状态栏和快捷设置都做进合成器。
- 支持 X11 应用，用 xwayland-satellite 按需启动。
- 暂时没有真机，先在虚拟机上用 headless 后端开发。

详细的规格和计划见 [`../spec/`](../spec/README.md) 和 [`../plan.md`](../plan.md)。

`deprecated` 分支只当反面清单用，不当规范：

- 主循环每轮最多等 16 ms，然后把“提取 → 策略 → 渲染 → 呈现”整套跑一遍。画面静止时也要每秒醒 60 多次。
- 用 `EventLoop<()>` 配 `Rc<RefCell<…>>` 共享状态，smithay 的回调拿不到 `&mut State`。
- 三个 World 每帧互相拷贝快照，再加一套自造的 render graph 和材质系统。复杂度和每帧开销都出在架构本身。

## 1. 结论

1. **主循环以 calloop 为根。** 每轮 dispatch 之后跑一次 `app.update()` 处理策略，然后只重画被标脏的输出。
2. **只用一个 World。** 对照源码确认过，`WlSurface`、`ToplevelSurface`、`Output` 都是 `Send + Sync`，可以直接做成组件。
3. **渲染交给 smithay。** `DrmCompositor` 自带 damage tracking，也支持 primary / overlay / cursor plane 直接扫描输出。ECS 只描述“画面里有什么”，渲染时把它查成 render element 列表交给 smithay。
4. **依赖策略。**
   - smithay 0.7.0（2025-06-24）之后 17 个月没有发版，master 上积累了一长串 breaking change。niri 和 catacomb 都是钉 git rev 使用。
   - bevy 用 0.20.1，关闭默认 feature。不开 `multi_threaded` 就是单线程执行器，进程里不会多出线程。
5. **工作量集中在平板外壳。** 协议层 smithay 基本都已实现。要自己做的是触控手势引擎、窗口模型（画布 / 分屏 / 多任务视图）、旋转、内置界面（屏幕键盘、画布、状态栏、快捷设置）和电源管理。

## 2. 依赖现状

| 组件 | 2026-11-29 的状态 | 建议 |
|---|---|---|
| smithay | crates.io 最新是 0.7.0（2025-06-24）。master 版本号仍是 0.7.0，但 CHANGELOG 的 Unreleased 段里有大量 breaking change：<br>• 所有 `delegate_*!` 合并成一个 `delegate_dispatch2!`<br>• `current_state()` 改成 `with_committed_state()`<br>• DnD 重构<br>• virtual keyboard 改走 `VirtualKeyboardHandler`<br>master 最近一次提交在 2026-11-26 | 钉 git rev。可以从 niri 当前钉的 `54cf9c10fe214066f2e69f43784aafde0d921682`（2026-11-24）起步 |
| bevy_ecs / bevy_app | 0.20.1（2026-10-28）。大约每 4 个月一个 breaking 版本：0.18（2026-01-13）→ 0.19（2026-06-19）→ 0.20（2026-10-08） | `default-features = false, features = ["std"]` |
| calloop | 0.14.5 | 跟随 smithay |
| wayland-server | 0.31.14 | 跟随 smithay |

运行时依赖的外部程序：

- **Mesa**：用其中的 Panfrost GLES 驱动，跟随发行版。
- **xwayland-satellite**：最新是 v0.8.3（2026-09-24）。启动前用 `--test-listenfd-support` 探测它是否支持按需启动（niri 的做法）。
- **fcitx5**：中文输入用，最新 tag 是 5.1.24。要用到它的 `virtualkeyboard` 模块，见 6.1。

参考项目：

- **[niri](https://github.com/niri-wm/niri)**（原 `YaLTeR/niri`，旧地址会跳转）：帧调度、frame callback 节流、触控 / 手写笔 / 平板模式开关、按需拉起 xwayland-satellite，都是目前最好的参考。
- **[catacomb](https://github.com/catacombing/catacomb)**：用 smithay 写的手机合成器（1.5.0，约 1 万行，钉 smithay `dba255cd`）。手势、基于 iio-sensor-proxy 的旋转、“没有 damage 就停在 VBlank”都可以直接借鉴。
- **[Stardust XR server](https://github.com/StardustXR/server)**：走的是完整 bevy_render 路线，用 bevy 0.16 + bevy-dmabuf + vulkano 导入客户端的 dmabuf，当前 Cargo.toml 里没有 smithay。这条路能走通，但对低功耗平板来说太重。
- [`mecha-org/bevy_smithay`](https://github.com/mecha-org/bevy_smithay) 是客户端侧（SCTK）的集成，跟合成器无关。

## 3. 架构

### 3.1 主循环

```
calloop EventLoop<'static, Nekoland>      run(None)：没有 fd 事件就睡
  ├─ Wayland socket ─┐
  ├─ libinput       ─┤  smithay handler 回调拿到 &mut Nekoland：
  ├─ DRM VBlank     ─┤  直接改 World / trigger observer / run_system_cached_with
  ├─ udev / libseat ─┤
  ├─ calloop Timer  ─┤  动画、估算 VBlank、idle 超时，都是用到时才注册
  └─ calloop channel ┘  ← zbus 阻塞线程（iio-sensor-proxy、logind、fcitx5）
每轮 dispatch 之后：
  app.update() → apply_seat_ops() → redraw_queued_outputs() → flush_clients()
```

这和 niri 的结构一致：niri 是 `event_loop.run(None, &mut state, |state| state.refresh_and_flush_clients())`，这里只是把其中的 `refresh()` 换成了 `app.update()`。

### 3.2 状态放在哪

**放进 World：**

- 有身份和生命周期的对象做成实体：Output、窗口（toplevel）、layer surface、工作区 / 应用栈。
- 这些实体的组件包括几何、层级、可见性、动画，以及每个输出的 `RedrawState`。
- 全局单例做成资源：配置、平板模式、屏幕方向、手势状态。

**留在 World 外（作为 `Nekoland` 的字段）：**

- smithay 的各个 `*State`。handler trait 要返回它们的 `&mut`，放在外面最简单。
- `Seat`。
- `GlesRenderer`、`DrmCompositor`、GBM、libseat。它们都是 `!Send`。
- `LoopHandle`，它内部是 `Rc`。

其他规则：

- **双向映射**：实体存进 surface 的 `data_map`（用 `insert_if_missing_threadsafe`），smithay 句柄存在组件里。两个方向的查找都是 O(1)。
- popup 和 subsurface 留在 smithay 的 surface 树里，不镜像成实体。
- **不用 `smithay::desktop::Space`**，它的职责由 ECS 承担。`Window`、`PopupManager`、`LayerMap` 照常使用。对比：niri 只用 `Space` 管输出坐标，catacomb 完全不用。

### 3.3 协议和 ECS 之间怎么通

**协议 → ECS**

- 在 handler 里直接 spawn、insert、despawn。
- 需要当场做决定的，比如首个 configure 用多大尺寸，就用 `run_system_cached_with`（实测约 140 ns）或 `world.trigger`（约 30–40 ns）同步调用策略代码。
- commit 这类高频事件，原地改组件（比如计数器加一），不要每次 insert / remove 标记组件，否则每次都会引起 archetype 迁移。

**ECS → 协议**

- 不需要 `&mut State` 的 smithay 调用，直接在 system 里做：`with_pending_state` + `send_configure`、`send_close`、`Output::change_current_state`、frame callback、presentation feedback。
- 需要 `&mut State` 的调用，由 system 排进一个队列，等 `update()` 之后统一执行。典型的有 `KeyboardHandle::set_focus`、各种 grab、选区操作。整个设计里只需要这一个小队列。

**输入热路径**

- 在 libinput 回调里立即把事件转发给客户端，保证延迟最低。
- 只有落在手势区域内的触点才交给手势引擎。

### 3.4 代码骨架

下面的 API 已对照 smithay master 和 bevy 0.20 核实过。省略了 import 和与主题无关的部分。

```rust
/// smithay 句柄是 Send + Sync，直接当组件。
#[derive(Component)]
struct Toplevel(ToplevelSurface);
#[derive(Component)]
struct Unmapped;
/// 每次 commit 加一。system 用 Changed<CommitCount> 处理，不引起 archetype 迁移。
#[derive(Component, Default)]
struct CommitCount(u64);
/// 存进 surface 的 data_map，用来从 WlSurface 找到 Entity。
struct SurfaceEntity(Entity);

/// 需要 &mut Nekoland 才能执行的 smithay 调用：system 排队，update() 之后统一执行。
enum SeatOp {
    FocusKeyboard(Option<WlSurface>),
}
#[derive(Resource, Default)]
struct PendingSeatOps(Vec<SeatOp>);

pub struct Nekoland {
    app: bevy_app::App,                // 唯一的 World
    proto: Protocols,                  // CompositorState、XdgShellState、SeatState<Self>……
    seat: Seat<Self>,
    backend: Backend,                  // GlesRenderer + DrmCompositor 等 !Send 对象，不进 World
    dh: DisplayHandle,
    lh: LoopHandle<'static, Nekoland>,
}

fn surface_entity(surface: &WlSurface) -> Option<Entity> {
    with_states(surface, |s| s.data_map.get::<SurfaceEntity>().map(|e| e.0))
}

impl CompositorHandler for Nekoland {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.proto.compositor
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }
    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        // 子 surface 要先沿父链找到根 surface（这里省略）。
        if let Some(e) = surface_entity(surface) {
            if let Some(mut count) = self.app.world_mut().get_mut::<CommitCount>(e) {
                count.0 += 1; // 本轮 update() 里处理映射和标脏
            }
        }
    }
}

impl XdgShellHandler for Nekoland {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.proto.xdg_shell
    }
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let e = self
            .app
            .world_mut()
            .spawn((Toplevel(surface.clone()), Unmapped, CommitCount::default()))
            .id();
        with_states(surface.wl_surface(), |s| {
            s.data_map.insert_if_missing_threadsafe(|| SurfaceEntity(e));
        });
    }
    // new_popup / grab / reposition_request / toplevel_destroyed ……
}

smithay::delegate_dispatch2!(Nekoland);

/// 不需要 &mut State 的 smithay 调用，直接在 system 里做。
fn send_configures(q: Query<(&Toplevel, &Geometry), Changed<Geometry>>) {
    for (t, g) in &q {
        t.0.with_pending_state(|s| s.size = Some(g.size()));
        t.0.send_configure();
    }
}

impl Nekoland {
    fn apply_seat_ops(&mut self) {
        let ops = std::mem::take(&mut self.app.world_mut().resource_mut::<PendingSeatOps>().0);
        for op in ops {
            match op {
                SeatOp::FocusKeyboard(target) => {
                    if let Some(keyboard) = self.seat.get_keyboard() {
                        keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
                    }
                }
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    let mut event_loop: EventLoop<'static, Nekoland> = EventLoop::try_new()?;
    let mut state = Nekoland::new(&event_loop)?; // 注册 Wayland socket、libinput、DRM 等事件源
    event_loop.run(None, &mut state, |s| {
        s.app.update();            // 布局、焦点、动画、damage 判定；顺带 clear_trackers()
        s.apply_seat_ops();        // 需要 &mut Self 的 smithay 调用
        s.redraw_queued_outputs(); // 只渲染 RedrawState::Queued 的输出
        let _ = s.dh.flush_clients();
    })?;
    Ok(())
}
```

## 4. 渲染与帧调度

**渲染器与效果**

- 渲染器用 `GlesRenderer`（EGL + GLES2/3）配 `DrmCompositor`。`FrameFlags::DEFAULT` 允许 primary / overlay / cursor plane 直接扫描输出。
- GPU 只适配 Panfrost。`GlesRenderer` 直接跑在 Mesa 的 Panfrost GLES 驱动上，不写 Panfrost 专用的渲染代码。
  - Mali 只是 GPU，不带显示控制器。显示走 SoC 自己的 DRM 设备（比如 Rockchip 的 VOP），两者由 Mesa 的 kmsro 接起来。
- 不做 Vulkan。smithay master 没有 Vulkan 渲染器，`backend/vulkan` 只是对 ash 初始化的薄封装；PanVK 也不支持 Midgard 和 G57 / G68。
- 不用 Pixman 兜底：需要软件渲染的场合（虚拟机、CI）由 Mesa 的 llvmpipe 覆盖，渲染代码只有一套。
- 圆角、阴影用 `compile_custom_pixel_shader` / `compile_custom_texture_shader` 实现。毛玻璃用 master 新增的 `RenderElement::capture_framebuffer`。
  - T600 / T620 / T720 只有 GLES 2.0。smithay 里要求 GLES 3.0 的功能（比如 `blit`）在这几款上用不了，效果要能降级。

**重画状态**

- 每个输出一个 `RedrawState`，照搬 niri（`src/niri.rs`）的五个状态：`Idle`、`Queued`、`WaitingForVBlank { redraw_needed }`、`WaitingForEstimatedVBlank(timer)`、`WaitingForEstimatedVBlankAndQueued(timer)`。
- 三种情况会把输出标脏：
  - 客户端 commit；
  - system 检测到可见组件 `Changed`（0.20 可以给这类组件加 `#[component(summary_tick)]`，这样没变的整列可以低成本跳过）；
  - 有动画在跑时，每帧持续标脏。

**静止时不提交**

- VBlank 到来时如果没有 damage，就不提交 atomic commit，也就不会再有下一个 VBlank。catacomb 的 `stalled` 标志就是这个作用。
- 在支持 PSR（面板自刷新）的 eDP 面板和驱动上，显示链路这时可以进入自刷新。
- 如果画面没变，但有客户端在等 frame callback，就注册一个“估算 VBlank”的一次性 timer（niri 的做法），而不是开一个固定 60 Hz 的循环。
- niri 另有一个 1 秒的兜底 timer，熄屏时要停掉。

**frame callback 与后台应用**

- frame callback 只发给在当前输出上可见的 surface，每个刷新周期最多发一次（参考 niri `send_frame_callbacks` 里的节流）。
- 后台应用发 xdg_toplevel 的 `suspended` 状态（xdg-shell v6，smithay 已支持），同时停发 frame callback。niri 和 catacomb 都没做这一点，平板上很值得做。

**低延迟（后期再做）**

- catacomb 用 GPU fence 预测渲染耗时，压到 VBlank 之前才开始渲染，能降低从触控到上屏的延迟。

## 5. bevy 的用法、坑和实测

### 5.1 依赖

```toml
bevy_ecs = { version = "0.20.1", default-features = false, features = ["std"] }
bevy_app = { version = "0.20.1", default-features = false, features = ["std"] }
```

- **bevy_app 用什么、不用什么**：用它来组织 Plugin，也利用它每帧自动执行的 `clear_trackers()` 和 Message 更新。但不用它的 runner，由 calloop 的回调来调用 `app.update()`。
- **执行器**：不开 `multi_threaded` 时，`default_executor()` 返回 `SingleThreadedExecutor`。0.20 已经没有 `ExecutorKind` 了。实测整个进程只有 1 个线程。

### 5.2 注意事项

**单独使用 bevy_ecs 时，必须每轮调用 `world.clear_trackers()`。**

文档原话是 “When using `bevy_ecs` as a separate standalone crate however, you do need to call this manually.” 不调用的话，RemovedComponents 的记录会一直累积。实测：

- 20 万次 `run_system_cached_with` 之后，RSS 从 3.1 MB 涨到 6.2 MB；40 万次之后到 9.4 MB。
- 改成每 64 次调用清一次，再跑 40 万次，RSS 不再增长。
- 用 `App::update()` 跑 40 万次，RSS 只从 3.06 MB 变到 3.13 MB。

**时序**

不用 bevy 的 `Time`，也不用 0.19 新增的 `commands.delayed()`。动画按 DRM 给出的呈现时间戳推进，定时交给 calloop Timer。

**panic**

- 从 0.20 开始，system、command、observer 里的 panic 会转成 error，交给 `FallbackErrorHandler`。默认行为仍然是重新 panic。
- 可以改成记日志后继续运行，但要想清楚出错之后状态是否还一致。
- 这个功能依赖 unwind，和 `panic = "abort"` 只能二选一。

**API 变动**

- 0.19 起，资源存放在单例实体上。`Query<Entity>`、`Query<EntityMut>`、`Query<Option<&T>>` 这类宽泛查询也会匹配到资源实体，可能和 `Res` 冲突。加 `Without<IsResource>` 过滤即可。
- 0.20 改了 observer 签名：`On<Add, A>` 变成 `On<Add<A>>`。
- 所以 bevy 的用法要收拢在少数几个模块里。

### 5.3 实测

测试环境：

- AMD EPYC 9554 单核，rustc 1.100.0，bevy_ecs / bevy_app 0.20.1。
- release 构建：fat LTO，`codegen-units = 1`，`panic = "abort"`。
- 每项跑 20 万次取平均，共跑了多轮。

| 场景 | 开销 |
|---|---|
| `Schedule::run`：35 个 system、65 个实体，无变化 | 2.6–3.2 µs |
| 同上，64 个窗口全部重新布局 | 3.9–4.6 µs |
| `App::update()`：34 个 system，无变化 | 3.8–3.9 µs |
| `App::update()`：重新布局 + 1 条 Message | 4.7–4.8 µs |
| `world.trigger`（一个 observer） | 30–40 ns |
| `run_system_cached_with` | 133–149 ns |
| 线程数 | 1 |
| RSS（World + 调度） | 约 3 MB |
| 二进制大小（未 strip） | 1.3 MB |

粗略估算：如果平板上的 ARM 核慢 10 倍，一次 update 约 40 µs，120 Hz 下也只占单核约 0.5%；画面静止时它根本不会运行。所以瓶颈不在 ECS，而在 GPU 合成带宽和唤醒次数。

## 6. 平板功能对照（smithay master）

| 需求 | 协议 / 机制 | 现状与备注 |
|---|---|---|
| 多点触控 | wl_touch | ✅ `input::touch`（TouchHandle、TouchGrab） |
| 系统手势（画布、多任务、关闭、分屏） | 合成器自己实现 | ❗ 没有现成实现，是主要工作量。参考 niri 的 `src/input/touch_overview_grab.rs`、`src/input/swipe_tracker.rs` 以及 catacomb |
| 键盘套上的触控板手势 | pointer-gestures-v1 | ✅ |
| 手写笔 | tablet-v2 | ⚠️ manager 只到 v1，只支持笔（tool），不支持 pad（按键、环、条） |
| 二合一的平板模式 | libinput switch 事件 | ✅ `Switch::TabletMode`。niri 有 `tablet_mode_on/off` 绑定 |
| 屏幕旋转 | wl_output transform + 触摸坐标变换 | ✅ 渲染侧已支持 transform。传感器要自己接：<br>• iio-sensor-proxy 走 D-Bus，需要 polkit 授权 `net.hadess.SensorProxy.claim-sensor`，catacomb 带了一份规则<br>• 直接读 IIO 的话，catacomb 是每 500 ms 轮询一次，这种轮询不要常驻 |
| 分数缩放 | fractional-scale-v1 + viewporter | ✅ |
| 屏幕键盘 | 合成器内置；text-input-v3 | ✅ 合成器可以自己充当输入法，设计见 6.1。smithay 只实现了 text-input v3，没有 v1 / v2 |
| 中文输入 | fcitx5：input-method-v2、virtual-keyboard-v1，外加 fcitx5 的虚拟键盘 D-Bus 接口 | ✅ fcitx5 的 waylandim 模块实现了 input-method v1 和 v2。master 里 virtual keyboard 被当成普通输入设备处理，键盘绑定和 idle 判定都能正常工作。候选词由内置键盘来画，见 6.1 |
| 第三方的面板、壁纸程序 | wlr-layer-shell | ✅ `layer_map_for_output`。状态栏、快捷设置和通知是内置的（第 10 节），不走 layer-shell |
| 锁屏 | ext-session-lock-v1 | ✅ |
| 空闲、熄屏 | ext-idle-notify-v1、idle-inhibit、DPMS | ✅ 熄屏用 `DrmCompositor::clear()`（参考 niri 的 `set_monitors_active`），同时停止渲染 |
| 背光 | logind `Session.SetBrightness` | 需要自己接 D-Bus，不需要 root |
| 视频和全屏省电 | linux-dmabuf v4 feedback + 硬件平面 | ✅ drm-syncobj 也已支持 |
| 截图、录屏 | ext-image-copy-capture-v1 + PipeWire portal | ✅ 有 ext 版。没有 wlr-screencopy，niri 和 catacomb 都是自己实现的 |
| 任务切换器、Dock | ext-foreign-toplevel-list-v1 | ✅ 没有 wlr-foreign-toplevel-management，niri 是自己实现的 |
| X11 应用 | xwayland-satellite | ✅ 照 niri 的做法：先监听 X11 socket，有连接进来才拉起 satellite。<br>• satellite 会转发 wl_touch，也能用手写笔（tablet-v2）和分数缩放<br>• 它启动 Xwayland 时没加 `-terminate`，用过一次 X11 应用之后会一直常驻<br>• 不用 smithay 自带的 X11Wm：`XWayland::spawn` 自己建 socket，并且立刻启动 Xwayland，做不到按需启动 |

实测发现 fcitx5 的 X11 模块会在拿到 `DISPLAY` 后立刻连接 X socket。为了让“打开
第一个 X11 应用前没有 satellite”成立，autostart 和刚启动的会话总线环境不能发布
`DISPLAY`；只有用户主动启动的应用拿 `DISPLAY`，XWayland 真正启动后再把它发布给
后续的 D-Bus/systemd 服务。

### 6.1 内置屏幕键盘

**绘制和触摸**

- 键盘由合成器自己画成 render element。按键和候选词用 cosmic-text 之类的库光栅化成纹理，内容变了才重画。
- 落在键盘区域的触点由合成器处理，不转发给客户端。和手势一样，在 libinput 回调里当场处理，按键当场送出，不等 `update()`。
- 键盘状态（是否显示、当前布局、候选词）是 World 里的资源。

**弹出和收起**

- smithay master 要求实现 `TextInputActivation`：客户端启用 text-input 时调用 `activated(content_type)`，停用时调用 `deactivated()`。
  - 在这两个回调里弹出、收起键盘。
  - 按 content purpose 切换布局：数字、电话、邮箱、网址、密码。
- 客户端支持情况：
  - GTK 3 / 4 都支持 text-input-v3，Qt 从 6.7 开始支持。
  - Chromium 在 2025-04 的提交 `e48954bd` 里把 text-input-v3 设成了默认。
- 不支持 text-input-v3 的客户端（包括所有 X11 应用）不会触发 `activated`，所以还要留一个手动开关。

**文字怎么送出去**

- **支持 text-input-v3 的客户端**：合成器自己充当输入法。
  - 调用 `set_compositor_input_method(true)` 之后，即使没有 input-method-v2 客户端，smithay 也会给焦点客户端发 `enter`。
  - 之后合成器可以直接 `commit_string`。任何 Unicode 字符都能送，不受键盘布局限制。
- **其余客户端，以及退格、回车、方向键这类按键**：走 seat 的 `KeyboardHandle::input`，只能发当前 keymap 里有的键。

```rust
impl TextInputActivation for Nekoland {
    fn activated(&mut self, content_type: Option<(ContentHint, ContentPurpose)>) {
        self.app.world_mut().resource_mut::<Osk>().show(content_type);
    }
    fn deactivated(&mut self) {
        self.app.world_mut().resource_mut::<Osk>().hide();
    }
}

// 启动时打开：没有外部输入法时，也给焦点客户端发 text-input 的 enter。
state.seat.text_input().set_compositor_input_method(true);

// 键盘上点了一个字。
fn osk_commit(seat: &Seat<Nekoland>, text: &str) {
    let handle = seat.text_input();
    handle.with_active_text_input(|input, _surface| input.commit_string(Some(text.to_owned())));
    handle.done(false);
}
```

**中文**

转换交给 fcitx5。合成器实现 fcitx5 的虚拟键盘 D-Bus 协议，候选词就能画在内置键盘里。这套协议没有单独的文档，以 fcitx5 的 `src/ui/virtualkeyboard/virtualkeyboard.cpp` 为准。

- **合成器这一侧**：
  - 占用总线名 `org.fcitx.Fcitx5.VirtualKeyboard`，在 `/org/fcitx/virtualkeyboard/impanel` 上实现接口 `org.fcitx.Fcitx5.VirtualKeyboard1`。
  - fcitx5 发现这个名字出现以后，会调用其中的方法：`ShowVirtualKeyboard`、`HideVirtualKeyboard`、`UpdatePreeditArea(s)`、`UpdatePreeditCaret(i)`、`UpdateCandidateArea(as, b, b, i, i)`、`NotifyIMActivated(s)`、`NotifyIMDeactivated(s)`、`NotifyIMListChanged()`。
  - 屏幕键盘显示/隐藏时，调用 `org.fcitx.Fcitx5` 的 `/virtualkeyboard` 上
    `org.fcitx.Fcitx.VirtualKeyboard1.ShowVirtualKeyboard` /
    `HideVirtualKeyboard`。fcitx5 收到 `ShowVirtualKeyboard` 后才创建
    `org.fcitx.Fcitx5.VirtualKeyboardBackend` 服务。
- **fcitx5 这一侧**：按键和选词通过
  `org.fcitx.Fcitx5.VirtualKeyboardBackend` 的 `/virtualkeyboard` 上
  `org.fcitx.Fcitx5.VirtualKeyboardBackend1` 送过去，包括
  `ProcessKeyEvent(keyval, keycode, state, is_release, time)`、
  `SelectCandidate(i)`、`PrevPage`、`NextPage`。
- **谁来提交文字**：
  - 转换结果仍由 fcitx5 以 input-method-v2 客户端的身份提交给应用。fcitx5 在的时候，合成器不再自己 `commit_string`。
  - `ProcessKeyEvent` 只投给拿着焦点的 fcitx5 输入上下文，没有的话直接丢掉。所以当前没有激活的 text-input 时，按键仍由合成器通过 seat 发出。
- **线程**：D-Bus 的线程方案见 spec 01 §1。zbus 6 换了运行时，以前“阻塞连接放进单独线程”的做法要重新评估。
- **参考实现**：
  - [`fortime/fcitx5-osk`](https://github.com/fortime/fcitx5-osk)，Rust 写的；
  - [`openkylin/kylin-virtual-keyboard`](https://github.com/openkylin/kylin-virtual-keyboard)。fcitx5 里这个模块的作者来自麒麟。

**让出空间**

- 键盘弹出时缩小工作区，客户端按新尺寸重新布局。这和旋转是同一件事，直接复用 M2 的 transaction。
- 全屏应用可以选择让键盘盖在上面，不改尺寸。

## 7. 低资源清单

1. **唤醒**
   - 主循环用 `run(None)`。
   - 熄屏时停掉所有周期 timer。
   - 传感器只在“开了自动旋转且屏幕亮着”时启用。
   - 输入活动通知每轮循环只发一次，参考 niri 的 `notified_activity_this_iteration`。
2. **显存**
   - 一张 2560×1600 的 XRGB8888 缓冲约 16 MB。smithay 的 swapchain 最多 4 个槽（`SLOT_CAP = 4`），单屏最坏约 64 MB。
   - 通过 dmabuf feedback 引导客户端使用压缩 modifier。Panfrost 上是 AFBC，能不能直接扫描输出取决于显示控制器。
   - 多任务视图的缩略图降低分辨率，用完就释放。
3. **GPU 空闲**
   - smithay master 已修复 `cleanup_texture_cache` 无谓地 make-current、把空闲 GPU 唤醒的问题。
   - 没有在显示的输出不渲染。
   - 纯触控操作时隐藏光标，因为光标平面的更新也算一次提交。
4. **进程**
   - XWayland 按需启动（xwayland-satellite，见第 6 节）。
   - 不引入 tokio。niri 的做法是用 zbus 的阻塞连接，再通过 calloop channel 把消息送回主循环。zbus 6（2026-11-20）换成了自带的运行时，这条要重新评估，见 spec 01 §1。
   - 状态栏、快捷设置、画布都在合成器里画（第 10 节）：用 cosmic-text 把文字光栅化成纹理，内容变了才重画，不多占进程。

## 8. 路线图

> 已被 [`../plan.md`](../plan.md) 取代，下表只作为调研时的原始设想保留。

| 阶段 | 内容 | 验收 |
|---|---|---|
| M0 骨架 | winit 嵌套后端；calloop 为根，bevy_app 不用 runner；xdg-shell 单窗口全屏；RedrawState | 画面静止时，`powertop` 和 `perf trace -s` 看不到合成器的周期唤醒；foot、gtk4-demo 正常运行 |
| M1 真机 | 在 Panfrost 平板上跑通：libseat、udev、libinput、GBM、DrmCompositor；dmabuf feedback；触摸转发为 wl_touch；VT 切换和挂起恢复 | `mpv --fs` 走 primary plane 直接扫描输出 |
| M2 外壳 | 手势引擎：触点按下的那一刻就判定归属，不靠“等一等再看”来增加延迟<br>全屏栈、分屏、多任务视图；弹簧动画<br>旋转（含触摸坐标）和分屏都用 transaction：等所有客户端按新尺寸提交后再一起上屏，带超时，参考 catacomb 的 `update_transaction`<br>分数缩放 | 手势跟手；旋转时不撕裂 |
| M3 屏幕键盘 | 内置键盘的绘制和触摸处理；按 content purpose 切换布局；`commit_string` 和按键两条输出路径；fcitx5 虚拟键盘 D-Bus 接口，候选词画在键盘里；弹出时缩小工作区（复用 M2 的 transaction） | 只用触摸屏，能在 GTK4 和 Qt 6 应用里输入中英文；键盘收起后合成器零唤醒 |
| M4 电源 | idle → 熄屏 → 锁屏；背光；后台应用 suspended；传感器按需启用；挂起与恢复 | 熄屏后合成器零唤醒 |
| M5 其余 | 截图录屏（image-copy-capture + PipeWire portal）；XWayland（xwayland-satellite 按需启动）；手写笔；外接显示器 | 打开第一个 X11 应用之前，没有 satellite 和 Xwayland 进程；X11 应用能用触摸操作 |

每个阶段都记录三个数据：空闲唤醒次数、RSS、帧耗时（用 tracy 测）。

## 9. 风险

- **smithay master 持续有 breaking change。**
  - 钉住 rev，每次升级单独做一个提交。
  - 升级前先读 CHANGELOG 的 Unreleased 段。
- **bevy 大约每 4 个月一个 breaking 版本。**
  - 把 bevy 相关代码收拢在少数几个模块里。
- **真机问题遇到再修。**
  - 不为具体机型提前写特判。
  - 下面是别人踩过的坑，出问题时可以先查：
    - Panfrost 的渲染节点和显示控制器是两个 DRM 设备。smithay 的 anvil 和 niri 在 RK3399 上选主 GPU 都出过问题，两个 issue 截至 2026-11 都没关：[smithay#678](https://github.com/Smithay/smithay/issues/678)、[niri#320](https://github.com/niri-wm/niri/issues/320)。niri 的绕过办法是手动设置 `render-drm-device`。
    - Fydetab Duo 的触摸屏同时报告键盘和触摸两种能力，niri 曾因此丢掉全部触摸事件（[niri#4528](https://github.com/niri-wm/niri/issues/4528)，已修复）。
    - 触摸屏和面板方向不一致时，用 udev 属性 `LIBINPUT_CALIBRATION_MATRIX` 校正。
  - 如果确认是 Mesa 的 bug：Panfrost 上游不接受 AI 生成的补丁和 issue，报告要由人来写（见 Mesa `docs/drivers/panfrost.rst` 的 AI policy 一节）。
- **fcitx5 的虚拟键盘接口没有正式文档。**
  - 以 fcitx5 源码为准。升级 fcitx5 时，要检查 `src/ui/virtualkeyboard/` 有没有改动。

## 10. 已定决策

以下三条是 2026-11-29 定的。

1. **目标硬件：所有 ARM64 平板，GPU 目前只适配 Panfrost。**
   - 渲染直接用 Mesa 的 GLES 驱动，见第 4 节。
   - 这里的 Panfrost 指 Mesa 的 Panfrost 用户态驱动，它对应两个内核驱动：
     - panfrost：Midgard（T6xx–T8xx）、Bifrost（G31 / G51 / G52 / G71 / G72 / G76），以及非 CSF 的 Valhall（G57 / G68）；
     - panthor：CSF 架构，从 G310 / G610 开始。
   - GLES 版本：T600 / T620 / T720 是 2.0，其余都是 3.1。
   - 不在范围内：Mali-400 / 450（它们走 Lima 驱动），以及其他厂商的 GPU（Adreno、PowerVR 等）。
   - 典型机型：PineTab2（RK3566，G52，panfrost）、Fydetab Duo（RK3588S，G610，panthor）、联想 IdeaPad Duet Chromebook（MT8183，G72，panfrost）。
   - 真机上出了问题再修，见第 9 节。
2. **屏幕键盘一开始就做进合成器。** 设计见 6.1。中文的转换交给 fcitx5，候选词由内置键盘来画。
3. **支持 X11 应用。** 用 xwayland-satellite 按需启动，不用 smithay 自带的 X11Wm，原因见第 6 节。

后来又定了三条，也是 2026-11-29：

4. **主屏启动器已废止。** 合成器不扫描 `.desktop` 文件，也不提供应用网格；应用统一通过 IPC `spawn` 或 `autostart` 启动。
5. **状态栏和快捷设置都做进合成器。** 合成器自己对接 UPower、NetworkManager、BlueZ 等 D-Bus 服务。
6. **暂时没有真机。** 先在虚拟机上用 headless 后端开发（离屏渲染、IPC 注入输入、截图）；真机相关的步骤写成通用的，见 plan 的 D 阶段。

review spec 之后又定了四条（2026-11-29）：

7. **授权用 GPL-3.0-only。** 可以移植 niri（GPL-3.0-or-later）和 catacomb（GPL-3.0-only）的代码，移植时注明出处。
8. **新窗口一映射就切到前台**，不做防抢焦点。
9. **winit 后端推迟**，有人在桌面环境上开发时再做。M0 只做 headless 后端。
10. **单元测试只强制覆盖状态机和手势识别器**，其他 system 按需要写。

2026-12-01 到 12-02 又定了四条，详见 [`ui-redesign.md`](ui-redesign.md)：

11. **目标硬件加上 Apple Silicon 的 MacBook（Asahi Linux）**，GPU 走 Mesa 的 asahi GLES 驱动。和 Panfrost 走同一条 GLES 路径。
12. **目标是平板上的类桌面体验**。触摸和键鼠 / 触控板同等优先，不用手机的交互模式。
13. **内置界面改用 egui 绘制**，顶栏和 Launchpad 照 macOS 的布局和行为。
14. **第 4 条作废**：恢复从合成器启动应用的入口，即 Launchpad。合成器扫描 desktop 文件。

## 附录 A：资料来源

- **smithay**：<https://github.com/Smithay/smithay>，master 截至 `46643d20`（2026-11-26）。
  - CHANGELOG：<https://github.com/Smithay/smithay/blob/master/CHANGELOG.md>
  - 文中引用的文件：
    - `src/backend/drm/compositor/mod.rs`（`FrameFlags`）
    - `src/backend/allocator/swapchain.rs`（`SLOT_CAP`）
    - `src/wayland/dispatch2.rs`
    - `src/wayland/tablet_manager/`
    - `src/input/touch/`
    - `src/backend/libinput/mod.rs`（`Switch::TabletMode`）
    - `src/wayland/shell/xdg/mod.rs`（`suspended` 状态）
    - `src/wayland/text_input/`（`TextInputActivation`、`set_compositor_input_method`）
    - `src/wayland/seat/keyboard.rs`（键盘焦点变化时给 text-input 发 `enter` / `leave`）
    - `src/xwayland/xserver.rs`（`XWayland::spawn`）
    - `src/backend/renderer/gles/mod.rs`（GLES 版本和扩展要求）
  - issue：[#678](https://github.com/Smithay/smithay/issues/678)
- **niri**：<https://github.com/niri-wm/niri>
  - `src/niri.rs`（`RedrawState`、`refresh_and_flush_clients`、`send_frame_callbacks`）
  - `src/backend/tty.rs`（主 GPU 和渲染节点的选择）
  - `src/input/touch_overview_grab.rs`
  - `src/input/swipe_tracker.rs`
  - `src/utils/xwayland/satellite.rs`
  - `src/protocols/`
  - `src/dbus/`
  - issue：[#320](https://github.com/niri-wm/niri/issues/320)、[#4528](https://github.com/niri-wm/niri/issues/4528)
- **catacomb**：<https://github.com/catacombing/catacomb>
  - `src/catacomb.rs`（`create_frame`）
  - `src/udev.rs`（VBlank 处理）
  - `src/orientation/`
  - `rules/66-catacomb.rules.polkit`
- **bevy**：
  - 0.19 发布说明：<https://github.com/bevyengine/bevy-website/blob/main/content/news/2026-06-19-bevy-0.19/index.md>
  - 0.20 发布说明：<https://github.com/bevyengine/bevy-website/blob/main/content/news/2026-10-08-bevy-0.20/index.md>
  - 迁移指南：<https://github.com/bevyengine/bevy-website/tree/main/content/learn/migration-guides>（`0.18-to-0.19.md`、`0.19-to-0.20.md`）
- **fcitx5**：<https://github.com/fcitx/fcitx5>，master 截至 `71b4a4cf`（2026-11-27）
  - `src/frontend/waylandim/`
  - `src/ui/virtualkeyboard/virtualkeyboard.cpp`（虚拟键盘 D-Bus 接口）
- **fcitx5-osk**：<https://github.com/fortime/fcitx5-osk>
- **kylin-virtual-keyboard**：<https://github.com/openkylin/kylin-virtual-keyboard>
- **xwayland-satellite**：<https://github.com/Supreeeme/xwayland-satellite>，main 截至 `79aaba6`（2026-11-16）
  - `README.md`（宿主合成器要实现的协议、`-listenfd`）
  - `src/server/event.rs`（转发 wl_touch）
  - `src/lib.rs`（启动 Xwayland 的参数）
- **Mesa**：<https://gitlab.freedesktop.org/mesa/mesa/-/blob/main/docs/drivers/panfrost.rst>（2026-11-29 读取：各代 GPU 支持的 API 版本、kmsro、AI policy）
- **Linux**：master 截至 `f93eb7cf`（2026-11-28），`drivers/gpu/drm/panfrost/Kconfig`、`drivers/gpu/drm/panthor/Kconfig`
- **Chromium**：提交 [`e48954bd`](https://chromium.googlesource.com/chromium/src/+/e48954bdc391fcba2fd20a5a40a8a16332cf1638)（2025-04-10，“[ozone/wayland] Make WaylandTextInputV3 enabled by default”）
- **qtwayland**：<https://github.com/qt/qtwayland>，`src/client/qwaylandtextinputv3_p.h` 从 6.7 分支开始才有
- **Stardust XR server**：<https://github.com/StardustXR/server>

## 附录 B：复现基准

```sh
cd docs/research/ecs-bench
cargo run --release                   # bevy_ecs：Schedule、observer、one-shot、clear_trackers
cargo run --release --bin app_update  # bevy_app::App::update()
```

`ecs-bench` 是独立的 crate，`Cargo.toml` 里有一个空的 `[workspace]`，所以不属于根 workspace。在目标平板上跑一遍，就能把第 5.3 节的粗略估算换成实测数据。

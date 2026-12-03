# 01 架构

## 1. 进程与线程

**R-THREAD-1**：合成器进程里只允许有下面这些线程。

| 线程 | 作用 | 空闲时阻塞在 |
|---|---|---|
| 主线程 | calloop 主循环、bevy 调度（单线程执行器）、smithay 的全部工作、渲染 | `epoll_wait` |
| `dbus` | 系统总线和会话总线上的全部 D-Bus 工作（见下） | 总线 socket / channel |
| zbus 辅助线程（名称继承为 `nekoland`，实测 16 个） | zbus 6 zruntime 为一个连接保留的 helper / task 线程；只在有 D-Bus 任务时运行 | 无超时 futex |
| `nekolan:disk$0` | zbus 的阻塞工作池线程；只在有阻塞任务时运行，空闲 10 秒后退出 | 无超时 futex |
| `loader` | 加载字体、解码图片、生成模糊版壁纸、扫描应用列表 | 任务 channel |
| `wpctl` | 顺序执行 `wpctl` 查询和设置命令；单条命令超时后杀掉子进程 | 任务 channel |

- Mesa 自己建的线程不受这条约束，比如 llvmpipe 的渲染线程、shader 编译线程。
- 不开 bevy 的 `multi_threaded`。不引入 tokio、rayon 之类的线程池。
- 每个线程空闲时都必须阻塞在 fd、channel 或进程内工作队列的无超时 futex 上，不能用带超时的轮询。
- **D-Bus 的线程方案要在 M4-7 先评估再定**。zbus 6（2026-11-20 发布）换成了自带的运行时 zruntime，它会建自己的辅助线程和阻塞任务线程池；以前的 `internal_executor(false)` 也没有了。按优先顺序：
  1. 实现 zbus 6 的 `connection::Builder::runtime()` 所需的 `Runtime` trait，把连接接到 calloop 上。这样 D-Bus 跑在主线程，`dbus` 线程可以不要。
  2. 做不到的话，两条总线放进同一个 `dbus` 线程，用 zbus 默认的运行时。它额外创建的线程要逐个列进本表，并且必须通过空闲唤醒测试（11 §5）。

  评估结果采用方案 2：把 zbus 6 的 `Runtime` 完整接到 calloop 上需要自行复刻 readiness、timer 和 task handle，风险高于收益。两条总线共用一个 `dbus` 线程；zbus 的额外线程已列在上表。实测真实时钟空闲 5 秒时，主循环只增加处理 `stats` 请求的 1 次迭代，`dbus`、loader、zbus 辅助线程和 Mesa 线程的 `voluntary_ctxt_switches` 均无增加。
- 线程间通信：
  - 主线程 → 辅助线程：无界 channel，主线程只用 `try_send`，绝不阻塞。
  - 辅助线程 → 主线程：calloop channel。

子进程有三类：

- 按需启动的 xwayland-satellite（见 09）；
- 从 autostart 或 IPC 启动的应用；
- 一次性的辅助命令，比如设置音量的 `wpctl`。

## 2. crate 划分

```
crates/
  nekoland/             bin：运行时
  nekoland-shell/       lib：策略，纯 ECS
  nekoland-ui/          lib：内置界面的主题、控件和各界面块的绘制（egui）
  nekoland-config/      lib：配置
  nekoland-ipc/         lib：IPC 消息类型
  nekoland-testclient/  测试用的 Wayland 客户端、D-Bus 模拟服务、uinput 工具（不发布）
```

| crate | 内容 | 允许的依赖 |
|---|---|---|
| `nekoland` | calloop 主循环、smithay handler、后端（headless / tty；winit 推迟）、渲染、输入分发、bridge、D-Bus、IPC 服务端、`nekoland msg` 命令行；界面块的调度、egui_glow 离屏绘制、输入转换、字体加载、应用列表扫描 | 不限 |
| `nekoland-shell` | 对外的 `Shell` 接口（持有 `App`，02 §6）；组件、资源、Message 和 system：舞台、布局、焦点、手势识别、动画、键盘逻辑、电源状态机；内置界面的状态和动作（`UiSurface`、`UiAction`），以及影响布局和命中判断的那部分界面几何（07 §2.9） | bevy_ecs、bevy_app、unicode-segmentation、nekoland-config |
| `nekoland-ui` | 内置界面的表现：主题颜色、纯视觉的尺寸、控件、各界面块的 View 结构体和绘制函数（07 §2.9） | egui、nekoland-shell |
| `nekoland-config` | 配置结构、默认值、解析、校验 | serde、toml |
| `nekoland-ipc` | 请求与响应类型、JSON 行编解码 | serde、serde_json |
| `nekoland-testclient` | 脚本化的 Wayland 测试客户端；UPower 等服务的 D-Bus 模拟；虚拟触摸屏 | wayland-client、wayland-protocols、zbus、evdev |

- **R-CRATE-1**：`nekoland-shell` 不得依赖 smithay、calloop 或任何 wayland-* crate。这样策略代码可以脱离显示环境做单元测试，改策略也不必重编 smithay。
- **R-CRATE-2**：World 归 `nekoland-shell` 私有。`App` 和 `&mut World` 不出 shell，`nekoland` 只能通过 `Shell` 的接口访问 World（02 §6）：
  - 读：`world()` 拿到 `&World`，以及 shell 提供的只读遍历；
  - 写：只能发 Message，或者调 02 §6 列出的方法。
  - 调用 `Shell` 接口的代码集中放在 `bridge/` 模块，每个协议或子系统一个文件，handler 只调用 bridge 里的函数。
  - 这样边界由编译器守住：bin 绕不过 shell 去改状态。bevy 升级时，改动也只落在 `nekoland-shell` 和 `bridge/`。
- **R-CRATE-3**：内置界面按三层分（07 §2.9），依赖方向是 `nekoland → nekoland-ui → nekoland-shell`，另有 `nekoland → nekoland-shell`。
  - `nekoland-shell` 不得依赖 egui。
  - `nekoland-ui` 不得依赖 smithay、calloop、glow，也不读写 World：绘制函数只接收 View、返回 `UiOutput`。它对 shell 的依赖只限于纯数据类型，比如 `UiAction`、`SurfaceKind`、`Density`。

依赖版本：

| 依赖 | 版本 | 说明 |
|---|---|---|
| smithay、smithay-drm-extras | git rev `54cf9c10fe214066f2e69f43784aafde0d921682` | 升级单独做一个提交，见 research 第 9 节 |
| bevy_ecs、bevy_app | 0.20.1，`default-features = false, features = ["std"]` | |
| calloop、wayland-server、xkbcommon | 用 smithay 的 re-export | 不单独声明版本 |
| zbus | 6.x | 不开 `tokio`。线程方案见 §1 |
| egui、egui_glow | 0.37，`egui_glow` 关掉默认 feature | 内置界面（07 §2）。用 `=` 钉住小版本，升级单独做一个提交 |
| glow | 0.17 | egui_glow 用的 GL 绑定；用 EGL 的 `get_proc_address` 自己建 `Context`（07 §2.2） |
| png、resvg | 开工时的最新版 | 壁纸、系统图标和应用图标 |
| fontdb | 开工时的最新版 | 按名称找系统字体文件 |
| jiff | 开工时的最新版 | 本地时间。不用 `time` crate：它的 `now_local()` 在多线程进程里会返回错误 |
| tracing、tracing-subscriber | | 日志 |

smithay 开启的 feature：

- `wayland_frontend`、`desktop`
- `renderer_gl`、`backend_egl`
- `backend_drm`、`backend_gbm`、`backend_libinput`、`backend_udev`、`backend_session_libseat`

不开的 feature：

- `backend_winit`：winit 后端推迟了（04 §7.2），做的时候再开。
- `xwayland`：X11 交给 satellite。
- `renderer_pixman`：软件渲染已经由 Mesa 的 llvmpipe 覆盖。
- `use_system_lib`：只有 wl_drm 用得到它，客户端都走 linux-dmabuf v4。

## 3. 主循环

```rust
let mut event_loop: EventLoop<'static, Nekoland> = EventLoop::try_new()?;
let mut state = Nekoland::new(&event_loop, args)?;   // 里面调 Shell::new，它自己做完 App 的 finish / cleanup（不用 bevy 的 runner）
event_loop.run(None, &mut state, |s| s.after_dispatch())?;

impl Nekoland {
    fn after_dispatch(&mut self) {
        let frame = self.frame_input();                  // 本轮的 now 和各输出下一帧的预计上屏时间（见 04 §4）
        self.shell.update(&frame, &mut self.shell_out);  // 策略；结束时 clear_trackers()
        self.apply_update();          // 按 UpdateOutput 发 configure、同步输出、执行 Op、标记重画（见 02 §6）
        self.redraw_queued_outputs(); // 只画需要重画的输出（见 04）
        let _ = self.dh.flush_clients();
        self.stats.loop_iterations += 1;
    }
}
```

**R-LOOP-1**：主循环只能由 fd 事件唤醒。允许的事件源：

- Wayland 的监听 socket 和 display fd；
- libinput、udev monitor、libseat；
- DRM 设备 fd（page flip 和 VBlank）；
- calloop channel（来自辅助线程）；
- 按需注册的一次性 calloop Timer（规则见 R-LOOP-2）；
- IPC socket；
- xwayland-satellite 启动之前的 X11 socket，以及子进程的 pidfd；
- inotify（配置文件）；
- signalfd（SIGTERM、SIGINT）。

**R-LOOP-2**：不得注册周期性 timer。

- 需要周期行为时（动画、时钟、按键重复），每次只注册下一次，用不着了就停。
- 画面静止时，允许挂着的 timer 只有三种：
  - 空闲计时：下一次调暗、熄屏或挂起；
  - 顶栏时钟：屏幕亮着、时钟可见时，每到整分钟一次；
  - 客户端通过 ext-idle-notify 申请的空闲通知。这类 timer 由 smithay 的 `IdleNotifierState` 自己注册，是唯一不经过 `TimerService` 的例外（§5）。
- 熄屏之后，只允许挂着挂起计时（如果配置了自动挂起）和上面的空闲通知。

**R-LOOP-3**：`after_dispatch` 每轮都跑，就算无条件跑，开销也只有约 4 µs（research 5.3）。但它不得自己制造新的唤醒，比如每轮都重新注册 timer。

**R-LOOP-4**：主线程上不做可能阻塞的操作：不同步读大文件，不同步解码图片，不同步等 D-Bus 回复。小的配置文件可以同步读。

**R-LOOP-5**：输入事件在 libinput 回调里当场转发给客户端，不等 `app.update()`。只有归合成器的触点（手势、内置界面、屏幕键盘）才进 ECS（见 05）。

## 4. 状态归属

```rust
pub struct Nekoland {
    pub shell: nekoland_shell::Shell, // 持有唯一的 World（R-CRATE-2）
    pub shell_out: UpdateOutput,     // 每轮复用（02 §6）
    pub handles: Handles,            // 按 Entity 存的 smithay 句柄和重画状态，不进 World（02 §2）
    pub proto: Protocols,            // smithay 的各个 *State
    pub seat: Seat<Nekoland>,
    pub backend: Backend,            // Headless | Winit | Tty；渲染器、DrmCompositor 等 !Send 对象都在这里
    pub ui: UiRuntime,               // 每输出的 egui Context/Painter、界面块纹理、图标纹理（见 07）
    pub timers: TimerService,        // 见 §5
    pub dbus: DbusHandles,           // 发给辅助线程的 Sender
    pub ipc: IpcServer,
    pub xwayland: Option<Satellite>,
    pub dh: DisplayHandle,
    pub lh: LoopHandle<'static, Nekoland>,
    pub stats: Stats,
}
```

**R-STATE-1**：同一个事实只存一处。

- 协议状态以 smithay 为准，包括 pending / current state 和 surface 树。
- World 里只存策略需要的投影，比如 app_id、标题、尺寸限制，由 bridge 在 commit 时调 `Shell` 的投影方法同步（02 §6）。
- 只在值真的变了时才写组件，免得 `Changed` 误报。

**R-STATE-2**：策略代码（`nekoland-shell`）不调用 smithay。它对外只有两种影响：

- 修改组件。`update()` 结束前由 `ExportSet` 整理进 `UpdateOutput`，bin 照着调 smithay；
- 往出站操作队列里写 `Op`（见 02 §5）。

实体和 smithay 对象双向映射：

- 实体存进 surface 的 `data_map`，类型是 `SurfaceEntity(Entity)`，用 `insert_if_missing_threadsafe` 写入。
- smithay 句柄存在 bin 按 Entity 索引的表里（`Handles`），不进 World。
- 两个方向的查找都是 O(1)。

## 5. 时间与定时器

所有定时器都经过 `TimerService`，别处不得直接 `insert_source(Timer)`。唯一的例外是 smithay 的 `IdleNotifierState`：它按客户端的请求在内部注册 timer，我们只负责每轮最多调用一次 `notify_activity`。

```rust
pub enum TimerKey {
    Idle,                    // 下一个空闲阶段：调暗、熄屏或挂起
    Clock,                   // 顶栏时钟
    LongPress(TouchSlot),
    GesturePause(TouchSlot), // 底边上滑的停顿判定
    PowerButtonHold,         // 长按电源键弹出电源对话框
    VolumeRepeat,            // 按住音量键连续调节
    KeyRepeat,               // 内置文本框的按键重复
    OsdHide,
    NotificationHide,        // 通知气泡自动收起
    StatusBarReveal,         // 全屏时临时露出的顶栏，到点收回
    TopEdgeDwell,            // 指针在顶边停留，露出全屏时隐藏的顶栏
    SwitcherShow,            // 按住修饰键 150 ms 后显示窗口切换器
    UiRepaint(Entity),       // egui 要求的下一次重画（07 R-UI-4）
    Debounce(Debounce),      // 配置文件变化的合并；目前只有 Debounce::Config
    // 下面三类只在 nekoland 内部使用
    EstimatedVBlank(Entity),
    HeadlessVBlank(Entity),
    TransactionDeadline(u64),
}
```

- `TimerService` 以 `TimerKey` 为键。再次 arm 同一个键就替换原来的 deadline；`disarm` 一个没挂着的键不算错误。
- timer 触发后，往 World 写 `TimerFired(key)`，策略在随后的 `update()` 里处理。
- 有两种实现：
  - 真实时钟：基于 calloop `Timer`。
  - 手动时钟：只在 headless 后端的测试里用。时间只由 IPC 命令 `clock advance` 推进（见 11），动画读到的时间也来自这个时钟。
- 空闲计时不随每个输入事件重设 timer：
  - 输入只更新 `last_activity`。
  - timer 到点后先检查期间有没有活动，有的话就按剩余时间重新 arm。
  - 每轮循环最多处理一次活动通知，参考 niri 的 `notified_activity_this_iteration`。

## 6. 错误处理与日志

- 日志用 `tracing`，默认级别 info，可以用 `RUST_LOG` 调整。可选 feature `profile-with-tracy` 用来接入 tracy。
- 能预料到的错误，system 返回 `Result`。全局错误处理器记一条 warn 日志后继续运行。
- panic 当作 bug 处理。release 和 dev 都设 `panic = "abort"`，不依赖 bevy 0.20 的“panic 转 error”，因为那需要 unwind。
- 客户端的协议错误按 smithay 的方式处理（`post_error`，断开连接），不能拖垮合成器。
- **R-LOG-1**：日志里不得出现用户输入的文字，包括屏幕键盘提交的内容、密码框内容和剪贴板内容。

## 7. 构建

- edition 2024，工具链用当前 stable（1.100）。
- `[profile.dev.package."*"] opt-level = 2`：依赖在 debug 构建里也要优化，不然 smithay 和 bevy 太慢，没法交互测试。
- `[profile.release]`：`lto = "thin"`、`codegen-units = 1`、`panic = "abort"`、`debug = "line-tables-only"`。
- 两个目标：
  - `x86_64-unknown-linux-gnu`：虚拟机开发和 CI。
  - `aarch64-unknown-linux-gnu`：平板。交叉编译的步骤见 plan。
- 根目录 `.gitignore` 改成 `/target`。现在写的 `*/target` 匹配不到根目录下的 target。

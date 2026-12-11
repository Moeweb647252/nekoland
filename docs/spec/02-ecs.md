# 02 ECS 数据模型

本文列出 World 里的全部数据、谁负责写、谁负责读，以及 bin 访问 World 的唯一入口 `Shell`（§6）。类型写成 Rust 草图，字段名可以在实现时调整，但语义和归属不能变。

## 1. 调度

使用 bevy_app 自带的 `Main` 调度：`First → PreUpdate → Update → PostUpdate → Last`。在这几个阶段里定义下面的 SystemSet，用 `configure_sets` 固定先后顺序。

| 调度 | SystemSet | 注册方 | 做什么 |
|---|---|---|---|
| `First` | bevy 自带 | | 更新 Message 缓冲 |
| `PreUpdate` | `IngestSet` | shell | 处理 bin 发来的 Message，写进对应的组件和资源 |
| `Update` | `PolicySet::Input` | shell | 手势识别、内置界面发来的 `UiAction` → 外壳动作 |
| | `PolicySet::Stage` | shell | 舞台转换：打开、关闭、切换、分屏、贴边、窗口列表、画布平移 |
| | `PolicySet::Layout` | shell | 工作区、窗口的 `TargetRect` / `TargetStates`、界面块的矩形和尺寸档 |
| | `PolicySet::Focus` | shell | 决定键盘焦点 |
| | `PolicySet::System` | shell | 电源状态机、旋转、顶栏数据、屏幕键盘状态、离散 UI 开关命令 |
| | `PolicySet::Animate` | shell | 按各实体所在输出的 `FrameClock` 推进 `VisualAnimation` 与 `UiTransition`，写呈现组件并清理已收敛的退场界面块 |
| `PostUpdate` | `ExportSet::Configure` | shell | 把 `TargetRect` / `TargetStates` 变了的窗口整理成 configure 列表，组织事务（06 §5） |
| | `ExportSet::Output` | shell | 整理模式、变换、缩放变了的输出 |
| | `ExportSet::Damage` | shell | 根据可见组件的 `Changed` 和 `RedrawRequest` 算出要重画的输出 |
| `Last` | bevy 自带 | | `App::update()` 结束时 `clear_trackers()` |

- **R-ECS-1**：`PolicySet` 里的 system 只读写 shell 定义的组件、资源和 Message，以及 `PendingOps`。
- **R-ECS-2**：跨 system 传数据用组件、资源或 Message。不要把需要被别的 system 看到的状态藏在 `Local` 里。
- **R-ECS-7**：策略只在 `update()` 里由调度运行。每条策略写成参数带类型的 system（`Query`、`Res`、`MessageReader` 等），注册进上表对应的 SystemSet。`PolicySet` 和 `ExportSet` 里不用 exclusive system（`fn(&mut World)`），`Shell` 的方法也不直接调用策略函数。确实需要 exclusive system 的，写进本节并注明原因。
- **R-ECS-8**：按上表一行一行拆 system，相邻两步之间用 Message 或组件传数据：`Input` 只产出 shell 内部的命令 Message（比如 `StageCmd`），`Stage` 只按命令改 `OutputStage`，`Layout` 只根据舞台和工作区写 `TargetRect`、`TargetStates`。不要写一个 system 读进所有 Message、用一个大 `match` 一路改到布局。内部 Message 也写进 §4。
- **R-ECS-9**：下游由变化驱动。`Layout` 和 `ExportSet` 的 system 只在输入变了时干活（用 `run_if` 或 `Changed` 过滤）；写组件和资源用 `set_if_neq`，值没变就不标记变化。这样，没有变化的一轮不排版；一轮里不管来了多少触摸移动，最多排版一次。
- **R-ECS-10**：有内部状态的策略（手势识别器、电源状态机、屏幕键盘、事务）写成不依赖 World 的普通 Rust 类型，放在资源或组件里。system 只负责把 Message 喂给它，再把它的输出写成 Message 或组件。单元测试直接测这个类型，不用建 `App`。
- 所有 system 和 SystemSet 都由 shell 注册，bin 不往 `App` 里加 system（R-CRATE-2）。`ExportSet` 的结果放进 `UpdateOutput`，`update()` 返回后由 bin 调 smithay（§6）。
- `Startup` 调度在第一次 `update()` 时运行，负责插入默认资源、生成内置界面的根节点。

## 2. 实体与组件

World 里只有 shell 定义的组件（标 **[shell]**）。标 **[bin]** 的不是组件，而是 bin 按 `Entity` 索引的表（`Handles`）里的数据，不进 World（R-CRATE-2）。

### 2.1 输出

```rust
// [bin]
pub struct OutputHandle(pub smithay::output::Output);
pub struct RedrawState(/* 见 04 §3 */);

// [shell]
#[derive(Component)] pub struct OutputInfo {
    pub name: String, pub make: String, pub model: String,
    pub size_mm: (u32, u32),
    pub internal: bool,                 // 内置屏（eDP、DSI 等）
}
#[derive(Component)] pub struct OutputMode {
    pub size_px: Size,                  // 当前模式的物理分辨率
    pub refresh_mhz: u32,
    pub scale: Scale120,                // 以 1/120 为单位，120 = 1.0（和 fractional-scale 协议一致）
    pub transform: Transform,           // 最终变换 = 配置的安装方向 ∘ 旋转。旋转引起的变化只在事务完成时由 bridge 写（06 §5）
}
#[derive(Component)] pub struct OutputPosition(pub Point);   // 在全局逻辑空间里的位置
#[derive(Component)] pub struct ExclusiveZones(pub Rect);    // layer-shell 排布后的非独占区域，bridge 写
#[derive(Component)] pub struct WorkArea(pub Rect);          // 应用窗口可用的区域，策略写
#[derive(Component)] pub struct Stage { /* 见 06 §1 */ }
#[derive(Component)] pub struct OutputPower(pub PowerLevel); // On | Dimmed | Off
#[derive(Component, Default)] pub enum OutputGesture {        // 这个输出上正在进行的合成器手势，同一时间最多一个（05 §3）
    #[default] Idle,
    Edge(EdgeGesture),                  // 底边、顶边、右边缘（05 §4.2–§4.4）
    MultiFinger(MultiFingerGesture),    // 三指、四指（05 §4.5）
    CanvasPan(CanvasPan),
    Divider(DividerDrag),
    WindowDrag(WindowDrag),             // 标题栏拖动，含被拖窗口的 Entity
    Thumbnail(ThumbnailDrag),           // 窗口列表里缩略图的上滑和拖动
}
```

- `OutputGesture` 的每个分支装一个识别器，识别器是普通 Rust 类型（R-ECS-10）。从 `Idle` 进入某个分支只发生在触点按下时，按 `OwnedTouch.owner` 决定；松手或取消时回到 `Idle`。每种手势一个 system，只处理自己的分支。手势进行期间只就地改这个组件，不增删组件（R-ECS-4）。输出移除时，组件随输出实体一起删掉。

- shell 里的 `Transform`、`Rect`、`Size`、`Point` 是自己定义的小类型，bridge 负责和 smithay 的类型互相转换（R-CRATE-1）。
- 缩放用整数 `Scale120` 表示，避免浮点比较出错。

### 2.2 应用窗口和子对话框

```rust
// [bin]
pub struct Toplevel(pub ToplevelSurface);
pub struct WindowHandle(pub smithay::desktop::Window);

// [shell]
#[derive(Component)] pub struct Window;                        // 标记：这是一个 xdg_toplevel
#[derive(Component)] pub struct Unmapped;                      // 还没提交过 buffer
#[derive(Component, Default)] pub struct CommitCount(pub u64); // 每次 commit 加一
#[derive(Component, Default)] pub struct AppInfo { pub app_id: String, pub title: String }
#[derive(Component, Default)] pub struct SizeHints { pub min: Size, pub max: Size } // 0 表示不限
#[derive(Component)] pub struct ParentWindow(pub Entity);      // 有它就是子对话框
#[derive(Component)] pub struct Modal;                         // xdg-dialog 的 set_modal
#[derive(Component)] pub struct OnOutput(pub Entity);
#[derive(Component)] pub struct ClientSize(pub Size);          // 最近一次 commit 的窗口几何尺寸
#[derive(Component)] pub struct TargetRect(pub Rect);          // 布局要求的矩形，用来发 configure
#[derive(Component)] pub struct LayoutRect(pub Rect);          // 当前生效的矩形，渲染和输入都用它
#[derive(Component)] pub struct TargetStates(pub WindowStates); // activated、fullscreen、maximized、tiled、suspended
#[derive(Component)] pub struct Visual {                       // 动画中的视觉变换，相对 LayoutRect
    pub offset: Vec2, pub scale: f32, pub alpha: f32, pub corner_radius: f32,
}
#[derive(Component)] pub struct WantsFullscreen(pub bool);     // 客户端请求的全屏状态
#[derive(Component, Default)] pub enum WantsDecoration {      // 客户端在 xdg-decoration / KDE server decoration 上的请求（03 §2.4）
    #[default] NoObject,                                       // 没创建装饰对象，或者已经销毁
    NoPreference,                                              // 有装饰对象，没指定模式，或者 unset_mode
    Client, Server,                                            // request_mode 指定的
}
#[derive(Component)] pub enum Decoration { Client, Server }   // shell 按 03 §2.4 定下的结果。Server 时画标题栏（07 §3.2），configure 扣掉标题栏高度
#[derive(Component)] pub struct ActivationToken(pub u64);      // 激活请求对应的窗口
```

- `TargetRect` 和 `LayoutRect` 的关系见 06 §4：前者是“要求”，后者是“已生效”。
- `Visual` 不影响 configure，只影响画在哪里、画多大。手势和动画期间只改 `Visual`，不改 `TargetRect`。

### 2.3 layer surface

```rust
// [bin]
pub struct Layer(pub smithay::desktop::LayerSurface);

// [shell]
#[derive(Component)] pub struct LayerInfo {
    pub namespace: String,
    pub level: LayerLevel,                    // Background | Bottom | Top | Overlay
    pub keyboard: KeyboardInteractivity,      // None | Exclusive | OnDemand
}
// 另外带 OnOutput 和 LayoutRect（由 smithay 的 LayerMap 排布后，bridge 用 sync_layer 写入）
```

### 2.4 界面块

内置界面的每个界面块是一个实体，组件见 07 §2.1：`UiSurface`、`UiOpacity`、`UiOffset`、`UiScale`。需要开合或淡出过渡的界面块另外携带 `UiTransition` 组件（持有该实体的单轴 `MotionDriver`、最近同步的逻辑开关状态与所在输出上次采样时间）。逻辑关闭后，实体由 `UiTransition` 保活直至过渡收敛再 despawn（06 R-SHELL-3）。块里的控件不是实体，由 egui 在绘制时临时生成。

## 3. 资源

| 资源 | crate | 内容 | 主要写入方 |
|---|---|---|---|
| `ShellConfig` | shell | 解析后的配置（`nekoland_config::Config`） | 启动、热重载 |
| `FrameClock` | shell | `now`，以及每个输出下一帧的预计上屏时间（见 04 §4） | `Shell::update`，按 bin 给的 `FrameInput` |
| `ActiveOutput` | shell | 最近一次明确操作输入所在的输出（05 §1），以及没有输入时的回退结果（06 §2） | `IngestSet` 的输入跟踪 system、输出增删 |
| `AppList` | shell | 应用列表和 Launchpad 的排列顺序（07 §9.4） | loader → bridge |
| `PointerGestures` | shell | 指针和触控板上的手势：触控板模式、拖动、标题栏双击的判定。指针只有一个，所以放在资源里；触摸手势按输出放在 `OutputGesture`（§2.1） | 手势 system |
| `InputDevices` | shell | 有没有物理键盘、触控板、笔，平板模式开关的状态，以及触摸模式（`Mixed` / `Touchpad`，见 05 §3） | bridge（设备）；控制中心切换触摸模式 |
| `Rotation` | shell | 传感器方向、是否锁定、目标方向 | 传感器、控制中心、IPC |
| `KeyboardFocus` | shell | 策略决定的键盘焦点（`FocusTarget`） | 焦点 system |
| `Osk` | shell | 屏幕键盘状态（见 08），包括键盘上的拖动和多点触摸 | 键盘 system |
| `Ime` | shell | fcitx5 是否可用、候选词、预编辑文字 | D-Bus bridge |
| `TopBarMenu` | shell | 顶栏菜单的逻辑状态：当前打开的菜单、打开方式、窗口菜单打开时的目标窗口和锚点（07 §5.3）；关闭淡出由 `UiSurface` 上的 `UiTransition` 保活 | 内置界面 system |
| `Power` | shell | 电源状态机（见 09 §4）；不含 `last_activity`，只在电源状态真实变化时标脏 | 电源 system |
| `LastActivity` | shell | 最近一次用户活动单调时间（`Duration`，09 §4、13 R-PERF-7），独立资源以避免高频输入触发 `Power` 变更级联 | `IngestSet`、电源 system |
| `LockState` | shell | Unlocked / Locking / Locked | 锁屏 bridge |
| `SystemStatus` | shell | 电量、网络、蓝牙、音量、亮度、时间 | D-Bus bridge、时钟 |
| `Popups` | shell | 打开着的弹出层（控制中心、通知中心、窗口列表、对话框）的逻辑开关、打开方式和业务数据（如控制中心当前详情页）；开合过渡进度归实体上的 `UiTransition`（06 R-SHELL-3） | 内置界面 system |
| `Launchpad` | shell | 逻辑开关、打开方式、当前页、搜索词；开合过渡进度归实体上的 `UiTransition`（06 R-SHELL-3） | 内置界面 system |
| `Osd` | shell | 当前提示的类型和数值 | 各 system |
| `PendingOps` | shell | 出站操作队列（见 §5） | 策略 system |
| `PendingTransaction` | shell | 本轮布局变化要不要合成一个事务；原因；旋转时附带的新输出变换（06 §5） | 布局 system |
| `StageCmd` / `SystemCmd` / `OskCmd` / `UiMotionCmd` 的缓冲 | shell | 内部命令 Message（§4.1）；新加命令先在 §4.1 登记 | `PolicySet::Input` 写，`PolicySet::Stage` / `PolicySet::System` / `PolicySet::Animate` 读 |

- “主要写入方”写着 bridge 或 loader 的，都由 bridge 发 Message，再由 shell 的 `IngestSet` 写进资源，bin 不直接写。
- loader 找到的字体数据（07 §2.6）只给 egui 用，由 bin 持有，不进 World。
- `ActiveOutput` 是唯一的“当前输出”。焦点、切换器、新窗口和没有显式 `wl_output` 的 layer 都读它，不各自取第一个输出。它只记录最近一次明确操作输入所在输出，不随普通指针悬停变化；输入事件已经带输出，所以更新只做一次比较，不重新命中测试。
- 不要把跟输出、窗口、界面块绑定的状态放进全局资源。按输出的状态挂在输出实体上，按界面块的状态（滚动、滑块、通知气泡右滑）挂在界面块实体上。
- 组件或资源里存了别的实体的 `Entity`，那个实体销毁时要清掉。比如拖动途中窗口被关闭：读到 `ClientMsg::Destroyed` 时，把 `OutputGesture::WindowDrag` 复位成 `Idle`。

## 4. Message

### 4.1 入站：nekoland → shell

```rust
pub enum ClientMsg {
    Mapped(Entity),               // 窗口第一次提交 buffer
    Destroyed(Entity),            // 实体已经 despawn，策略只需清理引用
    FullscreenRequest(Entity, bool),
    MinimizeRequest(Entity),
    ActivateRequest(Entity),      // 通过校验的 xdg-activation 请求
    LayerMapped(Entity),
    LayerDestroyed(Entity),
    InteractedWith(Entity),       // 用户第一次触摸或按键落到这个窗口（见 06 §2）
    Unmapped(Entity),             // 客户端提交了空 buffer，窗口不再显示
    Modal(Entity, bool),          // xdg-dialog 的 set_modal / unset_modal
    TransactionFinished,          // 事务里的窗口都提交了，或者到了截止时间（06 §5）。事务由 shell 发起，bin 只报告结束
    MaximizeRequest(Entity, bool),                         // xdg_toplevel set_maximized / unset_maximized。是否生效由舞台决定（06 §3）
    MoveRequest { window: Entity, source: GestureSource },  // xdg_toplevel.move，serial 已校验；source 是交出来的那个触点或指针（03 §2.2）
    ResizeRequest { window: Entity, source: GestureSource, edges: ResizeEdges },
    WindowMenuRequest { window: Entity, pos: Point },      // show_window_menu，pos 是窗口本地坐标
    ImePopup {
        output: Entity,
        parent: Entity,
        rect: Rect,        // 输出本地的逻辑矩形，popup 相对父 surface 的 location 已加上父的 LayoutRect 原点
        alive: bool,
    },                     // input-method-v2 popup 的出现、移动和消失。只有 shell 需要它做 05 §3 第 4 行的命中
}

pub struct OwnedTouch {           // 只有归合成器的触点才会写这条
    pub slot: TouchSlot,
    pub phase: TouchPhase,        // Down | Motion | Up | Cancel
    pub pos: Point64,             // 输出本地的逻辑坐标
    pub output: Entity,
    pub time: Duration,
    pub owner: TouchOwner,        // 按下那一刻判定的归属（见 05 §3）
}
pub enum TouchOwner {             // touch_owner / pointer_owner 的结果（§6），对应 05 §3 表里的“归属”。bin 只按它路由，不自己再判
    Client,                       // 客户端 surface（第 3、4、9、11、12 行）：当场转发，用 smithay 找落点下的 surface
    LockSurface,                  // 会话锁定时落在锁屏 surface 上：转发给锁屏客户端
    Ui(Entity),                   // egui 画的界面块（第 1、6、7、8 行，落在块内）：转成这块的 egui 事件（07 §2.3），不写 OwnedTouch
    Dismiss(Entity),              // 第 1、6 行落在块外：写 OwnedTouch，shell 关闭这块；这个触点后面的事件照样写，不再往下传
    Osk,                          // 屏幕键盘（第 5 行）：写 OwnedTouch，状态机在 shell（08 §3）
    Gesture,                      // 手势区（第 2 行），或者这个输出上已有合成器手势（05 §3 表下第一条）：写 OwnedTouch
    Stage,                        // 窗口列表、分隔条、标题栏、缩放判定区、画布背景（第 10、13 行）：写 OwnedTouch，由手势 system 处理
    TakeOver,                     // 同一个输出上第三个触点按下（05 §3 多指例外）：取消客户端的触摸流，把前两个触点补写成 Down，再写这一个
}
pub struct OwnedPointer { /* 指针在内置界面上的移动、点击、滚轮 */ }
pub struct PointerAt { pub output: Entity, pub pos: Point64 } // 指针每次移动都写，不论归谁；一轮只看最后一条。shell 用它判断顶边停留（05 §6）
pub struct InputCmd { /* 内部输入命令，带 output；由 bin 注入，见 05 §1 */ }
pub enum KeyOwner {               // key_owner 的结果（§6），对应 05 §5 filter 的第 2 到 4 步
    Client,                       // 往下走：查快捷键绑定，没命中就转发给焦点客户端
    LockSurface,                  // 会话锁定：只转发给锁屏 surface
    Switcher,                     // 切换器进行中，这个键是 Tab、Shift+Tab、Esc 或修饰键松开：写 KeyPress
    Ui(Entity),                   // 内置界面有键盘焦点：先查快捷键绑定，没命中就交给这块的 egui。Esc 关最上层那块，那一块由 key_owner 选出
}
pub struct KeyPress { pub keysym: u32, pub pressed: bool, pub mods: Modifiers } // 归 shell 的按键，目前只有 KeyOwner::Switcher
pub struct KeyAction(pub Action); // 命中了一条快捷键绑定
pub struct UiActionMsg(pub Entity, pub UiAction); // 界面块实体和它触发的动作（07 §2.9）。只在 bin 把 egui 的 UiOutput 换成 Message 的那一处产生

// 以下三种是 shell 内部的命令 Message，bin 不发。来源是手势、UiActionMsg、KeyAction。
pub enum StageCmd {
    // PolicySet::Input 产出；PolicySet::Stage 只按命令改 OutputStage。每一项对应 06 §3 的一种转换，合法性检查在 Stage 里做。
    ShowOverview { output: Entity }, ExitOverview { output: Entity },
    OpenFromOverview { output: Entity, window: Entity },
    RestoreSplitFromOverview { output: Entity, first: Entity, second: Entity, ratio: Ratio, focused: Side },
    Maximize { output: Entity, window: Entity }, Restore { output: Entity, window: Entity },
    ToggleMaximize { output: Entity, window: Entity },
    Snap { output: Entity, window: Entity, side: Side },   // Side 同时表示左右和竖屏时的上下
    Split { output: Entity, first: Entity, second: Entity, ratio: Ratio },
    SetSplitRatio { output: Entity, ratio: Ratio }, LeaveSplit { output: Entity, keep: Entity },
    FocusSide { output: Entity, side: Side }, FocusFloating { output: Entity, window: Entity },
    Raise { output: Entity, window: Entity },
    SwitchRelative { output: Entity, next: bool }, SelectRecent { output: Entity, index: usize },
    SwitcherSelect { output: Entity, window: Entity },
    PanCanvas { output: Entity, delta: Point }, CenterWindow { output: Entity, window: Entity },
    MoveToOutput { window: Entity, output: Entity },        // 窗口菜单“移到另一个显示器”、IPC move-window（06 §10）
}

pub enum SystemCmd {
    // 只放要产出 PendingOps 的系统操作（§5），由 PolicySet::System 处理。
    SetVolume(f32), ToggleMute, SetBacklight(f32),
    SetWifi(bool), ConnectWifi { ssid: String, password: Option<String> }, SetBluetooth(bool),
    Power(PowerAction), Lock,
}

pub enum OskCmd {
    // 顶栏、控制中心、快捷键对屏幕键盘的操作（08），由键盘 system 处理。
    // 键盘本身上的触点直接走 OwnedTouch，不转成命令。
    Show, Hide, Toggle, SetForm(OskForm), ToggleFormPicker, ScrollCandidates(i32),
}

pub enum UiMotionCmd {
    // 手势识别器对可动画界面块的唯一驱动通道（06 R-SHELL-3）。
    // 手势离开活跃态（Up、Cancel、被打断、输出移除）必须发出 Commit 或 Cancel，禁止直接操作面板内部弹簧。
    Track { output: Entity, kind: SurfaceKind, progress: f64 },
    Commit { output: Entity, kind: SurfaceKind, open: bool, velocity: f64 },
    Cancel { output: Entity, kind: SurfaceKind },
}

pub enum SystemMsg {
    PowerButton { pressed: bool },
    VolumeKey { up: bool, pressed: bool },
    MuteKey { pressed: bool },
    BrightnessKey { up: bool, pressed: bool }, // 系统键只报按下和松开；调多少、显不显示 OSD 由 shell 决定（05 §5 第 1 步）
    TabletMode(bool),
    Lid { closed: bool },
    Orientation(SensorOrientation),
    Battery(BatteryInfo), Network(NetworkInfo), Bluetooth(BluetoothInfo),
    Volume(VolumeInfo), Backlight(BacklightInfo),
    PrepareForSleep(bool),
    SessionActive(bool),          // VT 切走 / 切回
    TextInput(TextInputMsg),      // Activated(content_type) | Deactivated（见 08）
    Fcitx(FcitxMsg),              // 见 08 §6
    Lock(LockMsg),                // Locked | Unlocked | LockerDied
    ConfigReloaded(Config),       // bin 防抖、解析、校验之后的新配置
    InputDevice(InputDeviceMsg),  // 设备增删；触摸屏映射到哪个输出
    NotificationReceived(Notification),
    NotificationClosed(u32),      // 应用调用了 CloseNotification
}

pub struct TimerFired(pub TimerKey);  // bin 的 TimerService 到点后发（01 §5）
```

- **R-ECS-11**：bin 发进 shell 的 Message 只报告发生了什么：客户端提交了、设备插上了、D-Bus 状态变了、用户按下了什么。不下决定：不发“去分屏”“显示 OSD”“把焦点给某个窗口”“露出顶栏”这类命令，这些由 shell 的 system 决定。
- 弹出层、菜单、文本框、电源菜单、勿扰这类内置界面自己的状态，由处理 `UiActionMsg` 的 system 直接改 `Popups`、`Launchpad`、`Osd` 等资源，不再转成命令。
- 工作区由排版算，计时器走 `Op::ArmTimer` / `Op::DisarmTimer`，都不是命令。
- bin 里能产生 `UiActionMsg` 的只有 egui `UiOutput` 的转换那一处，包一层函数再从别处调也算违反。bin 从按键、拖动距离、World 里的状态推出来的动作不是 egui 的输出：按键走 `KeyOwner` / `KeyPress`，拖动走 `OwnedTouch`，由 shell 判断。

### 4.2 shell → nekoland

shell 不往外写 Message，结果都放在 `update()` 填好的 `UpdateOutput` 里（§6）。

- shell 内部用 `RedrawRequest(Entity)` 标记要重画的输出（内置界面变化、动画进行中），由 `ExportSet::Damage` 并进 `UpdateOutput.redraw`。
- 窗口布局的变化由 `ExportSet::Configure` 按 `TargetRect` / `TargetStates` 的 `Changed` 整理进 `UpdateOutput.configures`。

## 5. 出站操作队列

```rust
#[derive(Resource, Default)]
pub struct PendingOps(pub Vec<Op>);

pub enum Op {
    FocusKeyboard(FocusTarget),          // Window(Entity) | Layer(Entity) | Lock(Entity) | Internal | None
    CloseWindow(Entity),
    Spawn(SpawnRequest),                 // argv、额外环境变量、是否附带激活 token
    ArmTimer(TimerKey, Duration),        // 绝对时间，时基同 FrameClock
    DisarmTimer(TimerKey),
    SetOutputPower(Entity, bool),
    SetBacklight(f32),                   // 0.0–1.0，感知亮度
    SetVolume(VolumeChange),
    Power(PowerAction),                  // Suspend | PowerOff | Reboot
    StartLocker,
    SetCursorVisible(bool),
    Osk(Entity, OskOp),                   // 见 08 §4；第一个字段是产生 outcome 的输出
    Dbus(DbusRequest),                   // 开关 Wi-Fi、蓝牙，连接网络等
}
```

- **R-ECS-3**：`PendingOps` 是唯一的出站操作队列。`update()` 结束时移进 `UpdateOutput.ops`，bin 在 `apply_update()` 里按写入顺序执行。需要 `&mut Nekoland`、`LoopHandle` 或渲染器的操作都走这里。
- configure、输出状态这类协议调用不进 `Op`，由 bin 按 `UpdateOutput` 里对应的列表执行（§6）。

## 6. Shell 接口

`nekoland-shell` 对外只暴露 `Shell`。它持有 `App`，bin 拿不到 `&mut World`（R-CRATE-2）。

```rust
pub struct Shell { app: App /* 以及缓存的 QueryState 等 */ }

impl Shell {
    pub fn new(config: Config, saved: SavedState) -> Self; // 内部做完 App 的 finish / cleanup；saved 是 bin 读出的持久状态（屏幕键盘的形态和位置，08）
    pub fn world(&self) -> &World;                       // 只读
    pub fn send<M: Message>(&mut self, msg: M);          // 入站 Message（§4.1）
    pub fn update(&mut self, frame: &FrameInput, out: &mut UpdateOutput); // 跑一轮调度
    // 以及下表里的方法
}

pub struct FrameInput {                 // shell 写进 FrameClock（04 §4）
    pub now: Duration,
    pub next_present: Vec<(Entity, Duration)>,
}

pub struct UpdateOutput {               // bin 持有，每轮复用；update() 先清空再填
    pub configures: Vec<Configure>,     // 要发 configure 的窗口：实体、尺寸、状态、装饰模式（Decoration）、所属事务（06 §5）
    pub outputs: Vec<OutputChange>,     // 模式、变换、缩放变了的输出
    pub redraw: Vec<Entity>,            // 要重画的输出
    pub ops: Vec<Op>,                   // 出站操作（§5），按写入顺序
}
```

**写**只有两条路：

- 发 Message（§4.1），在下一次 `update()` 里由 shell 处理。输入、系统事件、timer、`UiAction`、设备变化、配置重载都走这条。
- 调下表里的方法。它们只用于必须当场生效、或者需要当场给出答案的情况：

| 方法 | 用途 |
|---|---|
| `spawn_output`、`spawn_window`、`spawn_layer` → `Entity` | 协议对象创建时生成实体，bin 用返回的 Entity 建立双向映射（01 §4） |
| `despawn(Entity)` | 协议对象销毁。shell 同时写对应的 `Destroyed` / `LayerDestroyed` |
| `sync_window`、`sync_layer`、`sync_output` | commit 或输出变化时写投影组件：`AppInfo`、`SizeHints`、`ClientSize`、`CommitCount`、`WantsDecoration`、`ExclusiveZones`、layer 的 `LayoutRect`、`OutputMode` 等。值没变就不写（R-STATE-1）。装饰请求变化时也当场调 `sync_window`，不等 commit：客户端改了模式以后要等 configure，不会先 commit（03 §2.4） |
| `set_ui_rect(Entity, Rect)` | 弹出层排完版的实际矩形（07 §2.9）。当场生效，下一个触点的归属判断就能用上 |
| `mark_configured(Entity, Rect, TargetStates)` | configure 已成功交给协议层后标记，避免发送失败时 shell 认为已经配置过 |
| `osk_highlight_alternate(usize)` | 长按候选随触点移动高亮；只改选择，不提交 |
| `initial_configure(Entity)` → 尺寸和状态 | 新窗口第一次 configure（03 §2.1） |
| `touch_owner(output, point, pressed)`、`pointer_owner(output, point)` → `TouchOwner` | 触点或指针按下时归谁（05 §3）。`pressed` 是这个输出上已经按下的触点数，用来判多指接管 |
| `key_owner(keysym, mods)` → `KeyOwner` | 按键归谁（05 §5 第 2 到 4 步） |
| `popup_constraint(Entity)` → `Rect` | popup 的约束矩形 |

- **R-ECS-6**：`Shell` 的写方法只有上表这些。要加新的，先改本节；能用 Message 的就用 Message。计时器、时钟、文件读写都不在例外之列。
- 计时器归 bin 的 `TimerService`（01 §5）：
  - shell 用 `Op::ArmTimer` / `Op::DisarmTimer` 申请；
  - 到点后 bin `send(TimerFired)`；
  - 时间只通过 `FrameInput.now` 进 shell。

  shell 不持有计时器，也没有设置时钟的方法。测试要模拟到点，直接 `send(TimerFired)`，再在 `FrameInput.now` 里给时间。
- shell 不读写文件：持久状态读入走 `new` 的参数，保存走 `Op`。

**读**

- 渲染、命中测试、`dump`、拼界面块的 View，都通过 `world()` 读。
- 每帧都要遍历的东西（按层级排好的窗口、layer、界面块），由 shell 提供只读遍历接口，bin 不自己建 `QueryState`。
- 窗口的绘制顺序和命中顺序都取 `Shell::visible_window_order(output)`：
  根窗口按 `(Stacking, Entity)` 排序，每棵 `ParentWindow` 子树紧跟在根之后，
  同一层按同样的键排序；子窗口必须和根在同一个输出上、已映射。
  绘制按返回顺序从底到顶，命中从顶到底反向遍历。`Single` / `Split` 的根集合
  只来自舞台，子树仍然按 `ParentWindow` 展开；`Canvas` 的根不含任何带
  `ParentWindow` 的窗口，避免同一个子窗口被画两次。
- bin 不自己判断 `Changed`：`update()` 结束时 tracker 已经清掉，bin 读到的都是“没变”。变化由 `ExportSet` 在 `update()` 里整理进 `UpdateOutput`。

**测试**：策略的集成测试只用 `Shell` 的公开接口（`send`、上表的方法、`update`），不需要 smithay。

## 7. 性能规则

- **R-ECS-4**：高频事件（commit、触摸移动）不得增删组件，只就地修改或写 Message，避免 archetype 迁移。映射、关闭这类低频变化可以用标记组件。
- **R-ECS-5**：宽泛的查询（`Query<Entity>`、`Query<EntityRef>` 等）必须加 `Without<IsResource>`，否则会匹配到资源实体（bevy 0.19 起资源存在实体上）。
- 渲染相关的可见组件（`LayoutRect`、`Visual`、`UiSurface`、`UiOffset`、`UiOpacity`、`UiScale`）加 `#[component(summary_tick)]`，没变的整列可以快速跳过。
- 每轮 `update()` 在没有变化时应在 10 µs（x86 虚拟机）以内，CI 里有基准盯着（见 11）。

# 05 输入

## 1. 管线

```
libinput / IPC inject ──► process_input_event(&mut Nekoland, InputEvent)
   ├─ 键盘 ──► KeyboardHandle::input(filter)
   │            filter：系统键 → SystemMsg；快捷键 → KeyAction；其余转发给焦点客户端（或输入法 grab）
   ├─ 指针 ──► 命中测试 → 客户端：PointerHandle；内置界面：OwnedPointer
   ├─ 触摸 ──► 按下时判定归属（§3） → 客户端：TouchHandle；合成器：OwnedTouch
   ├─ 笔   ──► 内置界面上当作触摸；客户端上走 tablet-v2（M6）
   └─ 开关 ──► SystemMsg::TabletMode / Lid
```

- **R-INPUT-1**：所有输入来源（libinput、IPC 注入，以及以后的 winit）都汇入同一个 `process_input_event`。测试注入的事件和真实事件走同一条路径。
- **R-INPUT-2**：按事件类型处理，不按设备分类。一个设备可以同时报告键盘和触摸两种能力，比如 Fydetab Duo 的触摸屏（niri#4528），两类事件都要处理。
- 每个输入事件都通知空闲计时有活动（01 §5）。
- **活动输出**：只有明确操作输入更新 `ActiveOutput`（02 §3）：触摸 `Down`、指针按键按下、指针滚轮、触控板/多指手势的 `Begin`。同一输入的后续 `Motion` / `Up` / `Cancel` 沿用原输出；普通指针悬停移动不更新，避免鼠标划过另一块屏时抢走键盘焦点。键盘不更新活动输出，焦点窗口的输出优先，没有焦点窗口时才读 `ActiveOutput`（§5）。输入事件已经带输出，更新只比较一次，不做命中测试或遍历所有输出。

## 2. 设备

- 设备增删时更新 `InputDevices`：有没有物理键盘、触控板、触摸屏、笔。
- 硬件指针与触控板配置：libinput 设备接入（`DeviceAdded`）及配置热重载时，按设备类型应用 `[input.touchpad]`（`config_tap_finger_count() > 0` 的触控板设备）或 `[input.pointer]`（其余指针设备）的加速度、加速曲线、自然滚动、左手模式、轻触点击、打字禁用（DWT）、点击与滚动方式；滚动增量在分发时乘以对应设备的 `scroll_factor`。
- 触摸屏按 §7 的映射记到输出上。“有触摸屏的输出”指至少有一块触摸屏映射到它，内置界面按这个选尺寸（07 §2.4）。
- 手写笔按 `[input.tablet].output` 映射到目标输出（未配置或输出不存在时回退内置输出）。
- headless 后端没有真实设备，输出默认没有触摸屏；用 `--output` 的 `:touch` 后缀声明（10 §4）。
- “有没有物理键盘”的判定：存在带字母键的键盘设备，并且它不是触摸屏、电源键、音量键这类只带少数按键的设备。这个结果影响屏幕键盘的自动弹出（08 §5）。
- 平板模式开关：`Switch::TabletMode` 的初始状态和变化都写成 `SystemMsg::TabletMode`。

## 3. 触点归属

**R-INPUT-3**：触点在按下的那一刻就判定归属，此后不改，也不靠“先等一等再看”来判断。归客户端的触点当场转发，因此不会增加延迟。

`touch_owner` 是 shell 提供的查询函数（02 §6），由 bridge 在触摸按下时同步调用。它返回 02 §4.1 的 `TouchOwner`，下表“归属”一列的每一种对应一个分支。bridge 只按返回值路由：`Client`、`LockSurface` 转发，`Ui` 交给那块的 egui，其余写 `OwnedTouch`。bridge 不再自己判断手势区、锁屏、对话框和界面块命中，也不自己数触点决定多指接管。

会话锁定时只看三样：落在电源对话框上 → 对话框；落在屏幕键盘上 → 键盘；其余 → 锁屏 surface。

没有锁定时，按下面的顺序判定，命中第一条就停。除手势区以外，顺序和 04 §1 的画面层级从上到下一致：

| 顺序 | 条件 | 归属 |
|---|---|---|
| 1 | 电源对话框或确认对话框打开着 | 内置界面。落在对话框外就取消 |
| 2 | 落在顶边、底边或右边缘的手势区内 | 系统手势。系统手势总是可用，哪怕上面盖着全屏的 overlay surface |
| 3 | 落在 overlay 层的 layer surface 上 | 那个客户端 surface |
| 4 | 落在输入法 popup 上 | 那个客户端 surface |
| 5 | 屏幕键盘可见，并且落在键盘区域内 | 键盘 |
| 6 | 有弹出层打开着：菜单、控制中心、通知中心、窗口切换器 | 内置界面。落在弹出层外就关闭它，这个触点不再往下传 |
| 7 | Launchpad 打开着 | 内置界面 |
| 8 | 落在顶栏或通知气泡上 | 内置界面 |
| 9 | 落在 top 层的 layer surface 上 | 那个客户端 surface |
| 10 | 舞台是窗口列表，或者落在分屏的分隔条、窗口标题栏、窗口的缩放判定区上 | 内置界面 |
| 11 | 落在 popup、子对话框或窗口上（从上往下找） | 那个客户端 surface |
| 12 | 落在 bottom 或 background 层的 layer surface 上 | 那个客户端 surface |
| 13 | 都没有 | 画布背景（内置界面） |

- 一个系统手势进行期间，新按下的触点一律归这个手势（实际被忽略），避免误触。合成器的拖动（标题栏、分隔条、画布、窗口列表的缩略图）也一样：同一个输出上同一时间最多只有一个合成器手势（02 §2.1 `OutputGesture`）。不同输出互不影响。
- 多点触控时每个触点单独判定。同一个客户端 surface 上的多个触点照常一起转发。
- 客户端用 `xdg_toplevel.move` / `resize` 交出触点或指针时（03 §2.2），这个触点从那一刻起归合成器，按窗口拖动或缩放处理。这是客户端主动交出来的，不算改判（R-INPUT-3）。
- **多指手势是唯一的例外**：第三个触点按下、并且三个触点都按在同一个输出上时，合成器接管这几个触点，取消客户端的触摸流，转成三指或四指手势（§4.5）。前两个触点在这之前已经转发给了客户端，所以客户端会先收到按下，再收到取消。
- 下面几种情况也要把客户端的触摸流取消（`TouchHandle::cancel`）：会话锁定、输出旋转、熄屏。
- 手势区宽度（逻辑像素，可配置）：底边 16，顶边 12，右边缘 12。左边缘不用，留给应用自己的返回手势。
- 指针的归属用同一张表，去掉手势区那一行（`pointer_owner`，02 §6）。
- **整屏触控板模式**：初始模式由 `[input.touchscreen].mode`（默认 `mixed`）决定，运行中可通过控制中心或 `toggle-touch-mode` 快捷键切换；切到 `Touchpad` 后，除以下例外，所有触摸都按画布背景（`Stage`）处理，由触控板状态机转成指针移动和点按：
  - 电源对话框、overlay 层、屏幕键盘和 VirtualPad 仍按上表优先处理；系统手势区也归触控板，不再触发边缘手势；
  - 控制中心、菜单、通知中心、窗口切换器等内置界面不直接接收触摸，也不因面板外触摸而关闭；它们和客户端窗口一样由触控板指针操作；
  - 多指接管不再发生，所有触点都归触控板。
  触控板上的短按在指针当前位置产生一次 `PointerClick`；移动超过 8 px 的拖动产生 `PointerMotion`，移动期间不按住任何键；指针速度、加速曲线、双指滚动速度与自然滚动受 `[input.touchscreen]` 的 `touchpad_*` 项控制（10 §1、12 §3.2）。控制中心切回 `Mixed` 后恢复上表。

## 4. 手势识别

手势识别器在 `nekoland-shell` 里实现，输入是 `OwnedTouch`，输出是外壳动作，或者交互中的进度。每个识别器都是纯状态机，可以用合成的触点序列做单元测试。

### 4.1 速度估计

沿用 niri `SwipeTracker` 的做法：

- 保留最近 150 ms 的采样。
- 速度 = 首尾位置差 ÷ 时间差。
- 松手时的“投影终点” = 当前位置 + 速度 × 衰减时间常数。

### 4.2 底边手势（Launchpad、窗口列表、切换窗口）

用拇指从底边往上划，一只手就能完成；平板放在桌上时，也可以用四指手势（§4.5），两套入口打开的是同一个东西。

- 拖动过程中，Launchpad 的开合进度跟着手指走，进度 = 上滑距离 ÷ 输出高度的 30%。
- 判定“停顿”：上滑距离超过屏幕高度的 8% 以后，如果速度连续 150 ms 都低于 120 px/s，就置上停顿标记。
  - 用 `GesturePause(slot)` timer 实现：速度掉到阈值以下时 arm，速度回升时 disarm。
  - 置上停顿标记以后，Launchpad 淡出，改为窗口列表跟手：各窗口按进度移向平铺后的位置。
- 松手时按顺序判定：

| 顺序 | 条件 | 结果 |
|---|---|---|
| 1 | 横向位移 > 2 × 纵向位移，并且横向位移 > 48 px 或横向速度 > 600 px/s | 切到 MRU 里的前一个或后一个窗口（按方向） |
| 2 | 有停顿标记，并且上滑速度 < 1000 px/s | 窗口列表 |
| 3 | 进度 ≥ 30%，或者上滑速度 ≥ 800 px/s | Launchpad |
| 4 | 其他 | 取消，弹回原状 |

### 4.3 顶边手势（控制中心）

- 下拉时，控制中心跟着手指展开，进度 = 下拉距离 ÷ 面板高度。在顶边任何位置开始都可以。
- 松手时：进度 ≥ 40% 或下拉速度 ≥ 800 px/s 就展开，否则收回。
- 面板展开以后，在面板上往上滑收起，判定规则与展开对称。
- 前台应用全屏、顶栏隐藏时：下拉的第一段先拉出顶栏（07 §4），继续往下拉才开始控制中心的进度。

### 4.4 右边缘手势（通知中心）

- 从右边缘往左滑，通知中心跟着手指滑出，进度 = 左滑距离 ÷ 面板宽度。
- 松手和收起的判定同 §4.3。

### 4.5 多指手势

触摸屏和触控板用同一套分工，学会一边，另一边也会用：

| 手指数 | 归谁 | 用途 |
|---|---|---|
| 一指 | 应用；从屏幕边缘开始时归系统 | 点、拖、滚动；边缘手势见 §4.2–§4.4 |
| 两指 | 应用 | 滚动、缩放、右键（触控板两指点按） |
| 三指 | 系统 | 拖动平移画布，跟手，松手后带惯性 |
| 四指 | 系统 | 上滑打开 Launchpad，下滑打开窗口列表，左右滑切到上一个或下一个窗口 |

- **来源**：
  - 触摸屏：按 §3 的例外接管触点。三指按下后、质心位移超过 10 px 之前，如果第四指也按下，这次手势就升级成四指手势；超过 10 px 以后再按下的手指不改变手势。
  - 触控板：pointer-gestures 的 swipe 事件，按手指数分流。三指和四指的 swipe 不转发给客户端，其余照常转发。
- **四指手势的判定**：
  - 方向：手指质心移动超过 16 px 后，按横向和纵向位移哪个大来定方向，之后不再改。
  - 纵向跟手：开合进度跟着手指走，进度 = 位移 ÷ 输出高度的 30%。
  - 松手：进度 ≥ 30%，或者速度 ≥ 800 px/s，就完成；否则弹回。
  - 反方向：Launchpad 或窗口列表开着时，反方向的四指滑动就是关闭，同样跟手。
  - 横向：松手时才切换窗口，不跟手。Launchpad 开着时，横向四指滑动不做任何事，以免和翻页混淆。

### 4.6 其他识别器

| 识别器 | 用在哪里 | 行为 |
|---|---|---|
| 点击 / 长按 | 内置界面的控件、窗口标题栏、Launchpad 的图标 | 移动超过 10 px 就不算点击；按住 450 ms 算长按（`LongPress` timer），等于右键（07 §2.3） |
| 双击 | 窗口标题栏 | 两次点击间隔 < 300 ms，位置相差 < 16 px |
| 纵向滚动 | 控制中心的详情页、通知中心 | 跟手滚动，松手后按惯性减速，到边界时回弹 |
| 横向翻页 | Launchpad | 跟手；松手后吸附到最近的一页 |
| 缩略图上滑 | 窗口列表 | 上滑超过缩略图高度的 30%，或者上滑速度 > 1000 px/s：关闭这个窗口 |
| 缩略图拖动 | 窗口列表 | 拖到屏幕左右两侧 15% 的区域里松手：分屏（06 §3） |
| 标题栏拖动 | 画布、单应用、分屏 | 移动窗口；贴边和拖出规则见 07 §3.3 |
| 分隔条拖动 | 分屏 | 吸附到 1/3、1/2、2/3；拖进边缘 15% 的区域：退出分屏 |
| 滑块 | 控制中心、OSD | 跟手改值，节流到每帧最多一次 `Op` |
| 通知气泡右滑 | 通知气泡 | 右滑超过宽度的 30%，或者速度 > 800 px/s：关闭 |
| 屏幕键盘 | 见 08 §3 | |

- 交互期间，画面严格跟着手指走，不做平滑处理。松手后从当前位置和当前速度出发，接上弹簧动画（06 §9）。
- 所有阈值都放在配置的 `[gestures]` 段，上面的数字是初始值。

## 5. 键盘

- keymap 来自配置的 `[input.keyboard]`（xkb 的 rules、model、layout、variant、options）。热重载时用 `KeyboardHandle::set_xkb_config` 更新。
- 按键重复由客户端自己做，合成器只通过 `wl_keyboard.repeat_info` 告诉它速率和延迟。合成器自己需要按键重复的地方（内置文本框），用 `KeyRepeat` timer。
- filter 的处理顺序：
  1. **系统键**：`KEY_POWER`、`KEY_VOLUMEUP`、`KEY_VOLUMEDOWN`、`KEY_MUTE`、亮度键。一律拦截，写 `SystemMsg`，不转发给客户端。
  2. **会话锁定时**：只转发给锁屏 surface。
  3. **窗口切换器打开着时**：Tab、Shift+Tab、Esc 和修饰键的松开交给切换器（07 §11），不转发。
  4. **内置界面有键盘焦点时**（`FocusTarget::Internal`：菜单、弹出面板、对话框、Launchpad、内置文本框）：交给 egui（07 §2.3），不转发。下一步的快捷键照常生效，比如菜单开着时按 Super+W 仍然打开窗口列表。
  5. **快捷键绑定**（配置的 `[bindings]`）：命中就写 `KeyAction` 并拦截。前台客户端用 keyboard-shortcuts-inhibit 抑制快捷键时，这一步跳过。
  6. **其余**：转发给焦点客户端。如果有输入法的键盘 grab，就交给输入法（smithay 自动处理）。
- 第 1 步是固定的键表，bridge 自己拦截，写 `SystemMsg::PowerButton`、`VolumeKey`、`MuteKey`、`BrightnessKey`（02 §4.1）。这几条只报按下和松开，调多少、显不显示 OSD 由 shell 决定。
- 第 2 到 4 步由 shell 的 `key_owner` 判（02 §6），bridge 按返回的 `KeyOwner` 处理，不自己读切换器、菜单、Launchpad 的状态。

**默认绑定**（都在配置的 `[bindings]` 里，可以改）：

| 快捷键 | 动作 | 为什么这样定 |
|---|---|---|
| 单独按 Super | `launchpad` | 和 GNOME 按 Super 打开概览的习惯一致 |
| Super+Space | `launchpad` | Asahi 上 Cmd 键是 Super，对应 macOS 的 Cmd+Space |
| Super+W | `window-list` | 和 KDE 的 Meta+W 一致 |
| Alt+Tab、Super+Tab | `switcher` | PC 键盘习惯 Alt+Tab；Mac 键盘的 Cmd+Tab 就是 Super+Tab |
| Super+Q | `close` | 关闭前台窗口；对应 macOS 的 Cmd+Q |
| Super+↑ / Super+↓ | `maximize` / `restore` | 和 Windows、GNOME 一致 |
| Super+Shift+←/→ | `snap-left` / `snap-right` | Super+←/→ 已经用来平移画布 |
| Super+←/→ | `pan-left` / `pan-right` | 平移画布一屏 |
| Super+Shift+↑ / Super+Shift+↓ | `pan-up` / `pan-down` | 竖屏方向平移画布一屏；和 `pan-left` / `pan-right` 成一组 |
| XF86LaunchA / XF86LaunchB | `window-list` / `launchpad` | Apple 键盘的调度中心键和 Launchpad 键，键码等上了 MacBook Air 再核对 |

动作清单（`BindingAction` 的全部取值）：

- **舞台与窗口**：`launchpad`、`window-list`、`switcher`、`close`、`maximize`、`restore`、`fullscreen`、`snap-left`、`snap-right`、`center`、`pan-left`、`pan-right`、`pan-up`、`pan-down`、`move-to-next-output`。
- **界面与输入开关**：`control-center`、`notification-center`、`toggle-osk`、`toggle-virtual-pad`、`toggle-touch-mode`、`toggle-rotation-lock`、`lock`。
- **媒体与亮度**：`volume-up`、`volume-down`、`mute`、`brightness-up`、`brightness-down`（按 `[power]` 的 `volume_step` / `brightness_step` 调节并显示 OSD，与硬件媒体键走同一条 shell 路径）。
- **外部命令**：`{ spawn = ["程序", "参数..."] }`，经 `Op::Spawn` 启动子进程，附带会话环境变量、`[env]` 和激活 token（09 §7）。
- **解绑**：`none`，用于取消同键的默认绑定；配合 `"*" = "none"` 先清空全部内置默认绑定（10 R-CFG-3）。

- `center` 只在 `Canvas` 有作用：视口平移到让焦点窗口居中（06 §3）；其余舞台忽略它。默认不绑定任何键，留给用户自己配（窗口菜单的“居中”走的是同一个动作）。
- `fullscreen` 切换焦点窗口的全屏态（`Canvas` 下先切入 `Single` 再全屏，`Split` 下按 06 §3 忽略）；`move-to-next-output` 将焦点窗口移到按名称排序的下一个已启用输出（单输出时忽略）。
- `launchpad`、`window-list`、`switcher`、`close`、`maximize`、`restore`、`snap-*`、`pan-*` 的含义和 06 §3 的转换表一致。

- **单独按 Super**：Super 按下到松开之间，没有别的按键、指针按键或滚轮事件，松开时查找 `[bindings]` 中的 `"Super"`（回退 `"Logo"`）条目并派发对应动作；若该键被解绑（`"Super" = "none"` 或 `"*" = "none"`），松开时不触发任何动作。判定在松开时完成，不需要 timer。
- **切换器**：`switcher` 绑定的修饰键（Alt 或 Super）按住期间，第一次按 Tab 只记下状态，并 arm `SwitcherShow` timer（150 ms）。
  - timer 到点前就松开修饰键：直接切到 MRU 里的上一个窗口，不显示切换器；
  - timer 到点：显示切换器。之后 Tab / Shift+Tab 前后移动，松开修饰键时切到选中的窗口，Esc 取消。
  - 松开修饰键时 disarm timer。
- **Esc**：关闭最上层的菜单、弹出面板、对话框、Launchpad 或窗口列表；都没有时照常转发给客户端。最上层是哪一块由 `key_owner` 选出（`KeyOwner::Ui`），关闭的动作由那块的 egui 产出。

## 6. 指针和光标

- 用鼠标或触控板时显示光标。手指一碰屏幕就隐藏光标；指针再动时重新显示。
- 光标图像：客户端设置的 surface，或者 cursor-shape 请求的形状。主题优先取 `[ui].cursor_theme`（留空回退 `XCURSOR_THEME` 或内置箭头）；尺寸优先取 `[ui].cursor_size`（未配置时继承 `XCURSOR_SIZE` 环境变量，无效或未设时回退 24 dp），尺寸同时作为内置默认 SDF 箭头的逻辑尺寸；在第一次需要光标时加载。
- 指针在内置界面上时，移动、悬停、按键和滚轮都转成 `OwnedPointer`，交给对应的界面块（07 §2.3）。右键和长按等价。
- 顶栏菜单的跟踪规则见 07 §2.3。
- 指针在顶边停留 0.5 秒，露出全屏时隐藏的顶栏（07 §4）。bridge 每次移动都写 `PointerAt`（02 §4.1）；是否在顶边、前台是否全屏、`TopEdgeDwell` 的 arm 和 disarm，都由 shell 判断。
- 触控板手势（pointer-gestures）：三指平移画布，四指见 §4.5。其余手势转发给客户端。
- 指针按键按下、滚轮时更新 `ActiveOutput`；普通移动和悬停不更新（§1）。

## 7. 坐标变换

触摸屏的坐标要映射到它所在的输出。默认是内置输出，可以用配置 `[input.touchscreen] output` 改。映射方法照 smithay anvil 的 `touch_location_transformed`：

```rust
let t = output_mode.transform;                    // 安装方向 ∘ 旋转
let size = t.invert().transform_size(output_logical_size);
let pos = t.transform_point_in(event.position_transformed(size), &size.to_f64());
```

- libinput 会应用 udev 属性 `LIBINPUT_CALIBRATION_MATRIX`。触摸方向和面板不一致时，真机上用这个属性校正（research 第 9 节）。
- 旋转期间（06 §6）有触点按着时，等所有触点抬起再切换变换。

## 8. 笔（M6）

- 落在内置界面（包括屏幕键盘）上：笔尖接触当作触摸处理。
- 落在客户端上：通过 tablet-v2 转发，包括压感、倾斜和按钮。smithay 只支持工具（tool），不支持 pad。
- 笔悬停时显示光标；笔离开后隐藏。

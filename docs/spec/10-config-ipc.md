# 10 配置、IPC 与命令行

## 1. 配置文件

- 路径：`$XDG_CONFIG_HOME/nekoland/config.toml`，可以用 `--config` 指定别的路径。文件不存在就全部用默认值。
- 格式是 TOML，解析和校验在 `nekoland-config` 里完成。未知字段报错，免得拼错的键被悄悄忽略。
- **R-CFG-2**：`[output.*]` 的 section 名只允许三种：`internal`、`headless-N`（对应 `--output` 的顺序）和 DRM 连接器名（`接口-端口[-序号]`，比如 `DSI-1`、`HDMI-A-1`）。其余拼错的名字（比如 `[output.intrnal]`）在校验时报错，不当成一个不存在的输出名静默忽略。
- **R-CFG-3**：`[bindings]` 采用增量合并语义。配置文件只写需要新增或覆盖的快捷键，其余默认绑定保留；将某个键设为 `"none"` 单独解绑该键；将 `"*"` 设为 `"none"` 先清空全部默认绑定，再应用同一段内其余条目。`[[autostart]]` 采用标准 TOML 数组替换语义（不写时默认启动 `["fcitx5", "-d"]`；写 `autostart = []` 清空；写了 `[[autostart]]` 则按所写列表执行）。
- **R-CFG-4**：配置校验分两层执行，避免静默丢弃或运行期才失效，同时保持 `nekoland-config` 零协议/xkb 依赖（01 R-CRATE-1）：
  - **`nekoland-config::validate()`（纯数据层）**：
    - `[bindings]` 的键名语法（合法修饰键 `Super`/`Logo`/`Alt`/`Ctrl`/`Control`/`Shift` 且不重复；允许单独 `"Super"` / `"Logo"`；其余须含非空按键名；`"*"` 仅允许配合 `"none"`）与 `spawn` 非空参数；
    - `[ui]` 的十六进制颜色格式（`#RRGGBB` / `#RRGGBBAA`）、`cursor_size`（如有，须在 `8..=128`）；
    - `[animation]` 的 `stiffness`、`damping_ratio`、`slowdown` 均须有限且 `> 0`；
    - `[power]` 的 `dim_level` / `brightness` 在 `0.0..=1.0`，`volume_step` / `brightness_step` 在 `(0.0, 0.5]`；
    - `[input.keyboard]` 的 `repeat_delay > 0`、`repeat_rate > 0`；
    - `[input.pointer]` / `[input.touchpad]` 的 `accel_speed` 在 `-1.0..=1.0`、`scroll_factor` 在 `0.1..=10.0`；
    - `[input.touchscreen]` 与 `[virtual_pad]` 的触控板速度/滚动倍率在 `0.2..=4.0`，VirtualPad 的 `pad_size` / `chord_size` 在 `88.0..=256.0`、`touchpad_size` 在 `64.0..=360.0`、各边距在各自允许范围内；
    - `[gestures]` 所有阈值有限且非负（比例项在 `(0.0, 1.0]`）；
    - `[output.*]` 的 `notch`（如有）满足 `x >= 0 && y >= 0 && width > 0 && height > 0`；
    - `[[autostart]]` 每条 `command` 非空且 `command[0]` 非空；
    - `[env]` 的变量名非空且不含 `=` 或 NUL，禁止覆盖合成器强制管理的 `WAYLAND_DISPLAY`、`NEKOLAND_SOCKET` 和 `DISPLAY`（防止破坏 09 §7 的 XWayland 按需启动）；
    - `[window]` 与 `[[window_rule]]`：`corner_radius` 在 `0..=32`；每条 `window_rule` 至少含一个匹配条件（`app_id` 或 `title`）和至少一个动作字段，`size`（如有）宽、高均 `> 0`。
  - **`nekoland`（bin 侧 `validate-config`、启动与热重载）**：在 `nekoland-config::validate()` 通过后，进一步用 `xkb::keysym_from_name` 校验 `[bindings]` 中每条非单独 `Super`/`Logo` 的按键名，拼错的 keysym（如 `"Super+Retrun"`）直接报错，不得静默忽略。
- `nekoland validate-config [路径]`：只校验、不启动，校验结果作为退出码返回。

下面是全部配置项和默认值：

```toml
[output.internal]            # "internal" 表示内置屏；也可以写连接器名（DSI-1、HDMI-A-1、eDP-1）或 headless-N
enabled = true               # 设为 false 时关闭该输出；禁用最后一块可用输出时记录告警并忽略
# scale = 1.5                # 不写就按物理尺寸和分辨率自动推算（移植 niri 的 guess_monitor_scale，只对 tty 输出做）
transform = "90"             # 所有输出默认横屏；竖屏外接显示器写 normal。可选 normal | 90 | 180 | 270 | flipped | flipped-90 | flipped-180 | flipped-270
# mode = "1920x1200@60"      # 不写就用首选模式
position = [0, 0]            # 在全局逻辑空间里的位置
# notch = [x, y, 宽, 高]      # 物理像素。MacBook 用 apple_dcp.show_notch=1 打开刘海显示时填，顶栏避开这块（07 §4）。目前只解析、不生效（推迟到 Asahi 支持后）

[input.keyboard]
rules = ""
model = ""
layout = "us"
variant = ""
options = ""
repeat_delay = 400           # 毫秒，> 0
repeat_rate = 30             # 每秒次数，> 0

[input.pointer]              # 外接鼠标 / 轨迹球等非触控板指针设备（libinput，05 §2、§6）
accel_speed = 0.0            # -1.0 到 1.0
accel_profile = "adaptive"   # adaptive | flat
natural_scroll = false
left_handed = false
scroll_factor = 1.0          # 0.1 到 10.0，滚轮倍率

[input.touchpad]             # 硬件触控板（libinput，05 §2、§6；默认开启现代笔记本常用轻触与自然滚动）
tap = true                   # 轻触点击
tap_and_drag = true          # 轻触并拖拽
natural_scroll = true        # 自然滚动
dwt = true                   # 打字时禁用触控板
accel_speed = 0.0            # -1.0 到 1.0
accel_profile = "adaptive"   # adaptive | flat
scroll_factor = 1.0          # 0.1 到 10.0
click_method = "clickfinger" # button-areas | clickfinger
scroll_method = "two-finger" # two-finger | edge | none
left_handed = false
middle_emulation = false

[input.touchscreen]
output = "internal"          # 触摸屏映射到哪个输出
mode = "mixed"               # mixed | touchpad（整屏触控板模式默认值，05 §3）
touchpad_speed = 1.0         # 0.2 到 4.0，整屏触控板指针速度倍率
touchpad_scroll_speed = 1.0  # 0.2 到 4.0，整屏触控板双指滚动倍率
touchpad_accel_profile = "adaptive" # adaptive | flat
touchpad_natural_scroll = false     # 保持现有软件触控板滚动方向，可按需设为 true

[input.tablet]
output = "internal"          # 手写笔映射到哪个输出（05 §8）

[gestures]
bottom_edge = 16             # 手势区宽度，逻辑像素
top_edge = 12
right_edge = 12
pause_min_distance = 0.08
pause_speed = 120.0
pause_time_ms = 150
switch_distance = 48.0
switch_velocity = 600.0
launchpad_open = 0.3         # 底边上滑打开 Launchpad 的进度阈值（05 §4.2）
launchpad_velocity = 800.0
panel_open = 0.4             # 控制中心、通知中心（05 §4.3、§4.4）
panel_velocity = 800.0
four_finger_lock = 16.0      # 四指手势定方向的距离（05 §4.5）
four_finger_open = 0.3
four_finger_velocity = 800.0
long_press_ms = 450

[animation]
stiffness = 800.0
damping_ratio = 1.0
slowdown = 1.0

[ui]
font = "Inter"
font_cjk = "Noto Sans CJK SC"
theme = "dark"               # dark | light
accent = "#2f6fe0"
size = "auto"                # auto | compact | comfortable（07 §2.4）
wallpaper = ""               # 图片路径；留空就用内置壁纸
wallpaper_mode = "fill"      # fill | fit | center
wallpaper_color = "#202124"  # 没有壁纸或壁纸还没加载时的画布清屏色；壁纸加载后也用它判断顶栏明暗
icon_theme = ""              # 应用图标主题；留空就只找 hicolor
cursor_theme = ""            # 光标主题；留空回退 XCURSOR_THEME 或内置箭头（05 §6）
# cursor_size = 24           # 可选：8 到 128 逻辑像素；不写则继承 XCURSOR_SIZE 或回退 24
clock_format = "%-m月%-d日 %A %H:%M"   # %a/%A 都显示中文星期，例如“周三/星期三”
notification_timeout_ms = 5000         # 通知气泡自动隐藏时长（毫秒）；0 表示不自动隐藏（07 §7.3）
dnd = false                  # 启动默认勿扰状态（07 §7.2）

[window]                     # 窗口全局默认策略（03 §2.4、06 §2、07 §3.4）
default_mode = "floating"    # floating | maximized
decoration = "auto"          # auto | server | client
corner_radius = 10           # 0 到 32，逻辑像素（全屏始终为 0）

# [[window_rule]]            # 按顺序匹配并叠加（* 和 ? 通配符），在窗口首次映射时生效（06 §2）
# app_id = "org.mozilla.*"   # 可选；与 title 至少填一项
# title = "*视频*"           # 可选
# mode = "maximized"         # 可选：floating | maximized | fullscreen
# size = [1200, 800]         # 可选：浮动尺寸（逻辑像素）
# output = "internal"        # 可选：目标输出名，不存在时回退活动输出
# decoration = "client"      # 可选：auto | server | client
# corner_radius = 10         # 可选：0 到 32

[osk]
mode = "auto"                # auto | always | never
layout = "us"
height_landscape = 0.38      # 停靠形态的高度（08 §2）
height_portrait = 0.30
resize_apps = false          # 只对停靠形态生效：true 时缩小应用
long_press_ms = 350          # 长按弹出候选字符

[virtual_pad]
enabled = false              # 贴边虚拟键鼠（12 §2、§5）
pad_size = 128.0             # 默认方块边长，88 到 256 dp（受屏幕尺寸动态夹紧）
# chord_size = 128.0         # 可选：单独指定上区 8×8 和弦盘边长，88 到 256 dp；不写则用 pad_size
# touchpad_size = [128.0, 128.0] # 可选：单独指定下区触控板 [宽, 高]，64 到 360 dp；不写则用 [pad_size, pad_size]
edge_margin = 12.0           # 距屏幕左右边缘，0 到 128 dp
bottom_margin = 28.0         # 下方块底边距屏幕底边，0 到 256 dp
vertical_gap = 14.0          # 上下方块间距，0 到 128 dp
vertical_offset = 0.0        # 垂直偏移，用于避开不同机型的手势区
pointer_speed = 1.0          # 0.2 到 4.0，下区触控板指针速度倍率（12 §3.2）
scroll_speed = 1.0           # 0.2 到 4.0，下区触控板双指滚动倍率
accel_profile = "adaptive"   # adaptive | flat
natural_scroll = false       # 是否反转双指滚轮方向
idle_alpha = 0.24            # 静止不透明度
active_alpha = 0.58          # 触碰激活的不透明度

[power]
dim_after = 0                # 秒；0 表示不调暗
off_after = 0                # 秒；0 表示不自动熄屏
lock_on_off = true
suspend_after = 0            # 熄屏后多少秒挂起；0 表示不自动挂起
dim_level = 0.3
brightness = 0.8             # 启动和唤醒时恢复的亮度；0 到 1
menu_hold_ms = 800           # 长按电源键多久弹出电源对话框
volume_step = 0.05           # (0, 0.5]，单次音量键 / 快捷键步进（09 §3）
brightness_step = 0.05       # (0, 0.5]，单次亮度键 / 快捷键步进（09 §3）

[lock]
command = []                 # 比如 ["gtklock"]；留空表示没有锁屏程序

[rotation]
auto = true
locked = false
orientation = "auto"          # auto | normal | rotate-90 | rotate-180 | rotate-270

[xwayland]
enable = true
satellite = "xwayland-satellite"

[bindings]                   # 增量合并语义（R-CFG-3）；动作清单与 spawn 语法见 05 §5
"Super" = "launchpad"        # 单独按一下 Super
"Super+Space" = "launchpad"
"Super+W" = "window-list"
"Alt+Tab" = "switcher"
"Super+Tab" = "switcher"
"Super+Q" = "close"
"Super+Up" = "maximize"
"Super+Down" = "restore"
"Super+Shift+Left" = "snap-left"
"Super+Shift+Right" = "snap-right"
"Super+Left" = "pan-left"
"Super+Right" = "pan-right"
"Super+Shift+Up" = "pan-up"  # 平移画布一屏，竖屏方向
"Super+Shift+Down" = "pan-down"
"XF86LaunchA" = "window-list"
"XF86LaunchB" = "launchpad"
# "Super+Return" = { spawn = ["foot"] }  # 启动外部命令示例
# "Super+Q" = "none"                     # 解绑某条默认快捷键示例
# "*" = "none"                           # 清空全部默认快捷键后再自定义

[env]                        # 会话与子进程环境变量（09 §7）；不得覆盖 WAYLAND_DISPLAY / NEKOLAND_SOCKET / DISPLAY

[[autostart]]
command = ["fcitx5", "-d"]
# env = { GTK_IM_MODULE = "fcitx" }      # 可选：仅对该自启进程追加/覆盖的环境变量

[debug]
render_node = ""             # 手动指定 DRM 设备
linear_buffers = false
text_cache_mb = 8            # 每个输出字形图集的预算（13 R-PERF-6）
icon_cache_mb = 16
child_log = ""               # 子进程输出写到这个文件；留空就丢弃
```

- 默认值集中写在 `nekoland-config` 的 `Default` 实现里，这份文档和代码要保持一致。CI 里有一个测试，把这段 TOML 解析一遍，要求结果等于 `Config::default()`。

## 2. 热重载

- 用 inotify 监视配置文件所在的目录（`IN_CLOSE_WRITE`、`IN_MOVED_TO`、`IN_CREATE`、`IN_DELETE`），再按文件名过滤。监视目录而不是文件，是因为编辑器保存时常常是“写临时文件再改名”。
- **R-CFG-1**：不得轮询配置文件。niri 的 `src/utils/watcher.rs` 每 500 ms 轮询一次，是反例。
- 一次保存可能触发好几个事件，用 `Debounce(Config)` 合并 100 ms 内的事件。
- 重新解析失败：保留旧配置，用系统提示（07 §8）显示“配置有误”，详细信息写日志。
- 解析成功后，按段落比较新旧配置，逐项生效：

| 段落 | 生效方式 |
|---|---|
| `output` | 立即：启用/禁用、模式、缩放、变换、位置 |
| `input.keyboard` | 立即：`set_xkb_config`，重复参数通过 `repeat_info` 通知客户端 |
| `input.pointer`、`input.touchpad` | 立即：遍历已连接的 libinput 设备重新应用对应配置 |
| `input.touchscreen`、`input.tablet` | 立即：触摸屏/笔映射与整屏触控板调速立即生效；`touchscreen.mode` 仅在该字段相对上一份配置发生变化时覆盖运行态（避免改其他项重载时关掉控制中心切出的整屏触控板） |
| `gestures`、`animation`、`ui`、`osk`、`virtual_pad`、`power`、`lock`、`bindings` | 立即；其中运行态开关 `ui.dnd` 与 `virtual_pad.enabled` 仅在该字段相对上一份配置发生变化时覆盖运行态（保留控制中心/IPC 的临时切换；`virtual_pad.enabled` 变为 `false` 时取消进行中的触点） |
| `window`、`window_rule` | 立即：全局 `corner_radius` 与装饰策略变化作用于后续渲染/新窗口；`window_rule` 的 `mode`/`size`/`output` 只作用于新映射窗口，不强行移动既有窗口 |
| `rotation` | 立即：`auto`、`orientation`、`locked` 都跟随配置（会覆盖 IPC `rotation-lock` 运行中改的值） |
| `env` | 立即作用于之后新启动的子进程；启动时同步写入会话环境 |
| `xwayland` | 重启合成器后生效 |
| `autostart` | 只在启动时执行 |
| `debug` | 重启合成器后生效 |

## 3. IPC

- socket 路径：`$XDG_RUNTIME_DIR/nekoland-$WAYLAND_DISPLAY.sock`，权限 0600。这个路径通过 `NEKOLAND_SOCKET` 传给子进程。
- 协议：每行一个 JSON 对象。

```json
→ {"id": 1, "cmd": "windows"}
← {"id": 1, "ok": [{"id": 4294967301, "app_id": "foot", "title": "~", "output": "headless-1", "rect": [0, 28, 1280, 772], "states": ["activated", "maximized"]}]}
← {"id": 2, "err": "no such window"}
```

- 请求和响应的类型定义在 `nekoland-ipc`，用带 `cmd` 标签的 serde 枚举。窗口和输出的 id 就是 `Entity::to_bits()`，不另设 ID 层（research 第 0 节第 2 条）。
- IPC 的 socket 也是 calloop 事件源，没有连接、没有请求时不产生唤醒。

### 3.1 命令

| 命令 | 参数 | 结果 |
|---|---|---|
| `version` | | 版本和 smithay rev |
| `outputs` | | 输出列表：名称、模式、缩放、变换、工作区、舞台 |
| `windows` | | 窗口列表：id、app_id、标题、所在输出、`LayoutRect`、状态 |
| `focus` | 窗口 id | |
| `close` | 窗口 id | |
| `spawn` | argv | |
| `stage` | `canvas`、`overview`（窗口列表）、`single <id>`、`split <id> <id> [ratio]` | |
| `launchpad` | `show` / `hide` / `toggle` | |
| `move-window` | 窗口 id、输出名 | |
| `rotate` | 输出名、`normal` / `90` / `180` / `270` | |
| `rotation-lock` | `on` / `off` | |
| `osk` | `show` / `hide` / `toggle` | |
| `screenshot` | 输出名（可省略）、PNG 路径 | 写入文件 |
| `stats` | | 见 11 §5 |
| `reload-config` | | |
| `quit` | | |

### 3.2 调试命令

下面的命令只在两种情况下可用：用了 `--debug-ipc` 启动，或者使用 headless 后端。

| 命令 | 参数 |
|---|---|
| `inject touch` | `down <slot> <x> <y>`、`motion <slot> <x> <y>`、`up <slot>`、`frame`、`cancel`。坐标是输出本地的逻辑坐标，可以加 `--output`；wire type 带目标输出，不合法时拒绝 |
| `inject key` | keysym 名称或 keycode，再加 `press`、`release` 或 `tap` |
| `inject pointer` | `motion <x> <y>`、`button <名称> press/release`（名称是 `left`、`right`、`middle`）、`axis <dx> <dy>`、`swipe-begin <手指数>`、`swipe-update <dx> <dy>`、`swipe-end`、`swipe-cancel` |
| `inject tablet` | `proximity-in <x> <y>`、`motion <x> <y> <压力> <倾角X> <倾角Y>`、`tip-down`、`tip-up`、`button <按钮> press/release`、`proximity-out` |
| `inject switch` | `tablet-mode on/off`、`lid open/closed` |
| `inject sensor` | `orientation <值>` |
| `inject power-button` | `press` / `release` / `tap` |
| `clock advance` | 毫秒。只在手动时钟模式下可用（01 §5） |
| `dump` | 把 World 里的实体和组件以 JSON 输出，排查问题用。其中 `ui` 数组列出各界面块里的控件：块、矩形、文字、动作、是否可见（07 §2.8） |

调试手写笔时，先发 `proximity-in`，再发 `motion`、`tip-down` / `tip-up` 和
`proximity-out`；所有坐标都是输出本地逻辑坐标。例如：

```sh
nekoland msg inject tablet proximity-in 320 200
nekoland msg inject tablet motion 320 200 0.5 0 0
nekoland msg inject tablet tip-down
nekoland msg inject tablet tip-up
nekoland msg inject tablet proximity-out
```

## 4. 命令行

```
nekoland [--backend auto|tty|headless] [--config PATH]
         [--output WxH@HZ[:SCALE][:touch]]...  # 只对 headless 有效，可以重复
         [--clock real|manual]                 # 只对 headless 有效
         [--debug-ipc] [--socket NAME]
nekoland msg <命令> [参数...] [--json]
nekoland validate-config [PATH]
```

- `--output` 的 `:touch`：声明这个 headless 输出有触摸屏，内置界面按有触摸屏的规则选尺寸（07 §2.4）。
- `--backend auto`：目前等同于 tty。以后做了 winit 后端（04 §7.2），设置了 `WAYLAND_DISPLAY` 或 `DISPLAY` 时改用 winit。
- `--socket`：Wayland socket 的名字，默认自动选 `wayland-N`。
- `nekoland msg` 默认把结果格式化成人类可读的文字，加 `--json` 输出原始 JSON。

# 12. 双边触控板与 8×8 和弦虚拟键盘（Virtual Pad）

## 1. 目标与边界

为 Nekoland 平板触控场景提供一套贴边浮动虚拟键鼠输入层（Virtual Pad），在屏幕左右两侧各放置 2 个纵向堆叠的圆角方形（共 4 个交互区）：

- **下区双触控板（`PadLB`、`PadRB`）：** 相对光标移动、双击左键（及双击按住拖拽）、长按或双边先后点按右键、双指滚轮。
- **上区 8×8 方向和弦键盘（`PadLT`、`PadRT`）：** 左右各 8 方向组合产生 8×8 = 64 键位，直接向 Wayland `Seat` 注入标准键盘事件，兼容现有 Fcitx5 候选框与终端/桌面应用。
- **渲染目标（方案 A）：** 底层使用 Smithay 自定义 SDF `PixelShaderElement` 承担所有高频手势反馈；顶层使用 `egui` 离屏预烘焙的单张静态文字图集（`GlesTexture`）按需裁剪叠加。交互期间 **0 次 `egui` 重绘、0 次纹理上传**，严格限制 damage 到单个方块，静止时 0 Hz 唤醒。

### 非目标（Non-Goals）

- 不使用全屏 `UiSurface` 纹理，不吞噬 4 个方块之外的屏幕中央触摸事件。
- 不抢占 Wayland 窗口的 `KeyboardFocus` 或激活状态。
- 不走 `uinput` 内核回环；状态机纯逻辑产出语义事件，由合成器直接注入 Smithay `Seat`。

---

## 2. 布局与人机几何规范

所有几何计算放在 `crates/nekoland-shell/src/virtual_pad.rs` 中，使用逻辑像素（`dp` / `f64`），渲染时再按 `output_scale` 换算为物理像素。

| 参数 | 默认值 | 说明 |
| --- | --- | --- |
| `pad_size` | 128 dp | 单个圆角方形边长（允许配置范围 104–152 dp） |
| `corner_radius` | 22 dp | 圆角半径 |
| `edge_margin` | 12 dp | 距屏幕左右边缘距离 |
| `bottom_margin` | 28 dp | 下方块底边距屏幕底边距离（避开系统底部手势区） |
| `vertical_gap` | 14 dp | 上下两个方块之间的垂直间距 |
| `vertical_offset` | 0 dp | 用户可调垂直偏移（上限保证不压顶栏 `top_bar_height + 8dp`，下限保证不低于 `bottom_margin`） |
| `idle_alpha` | 0.24 | 无触碰时的基础不透明度 |
| `active_alpha` | 0.58 | 触碰激活时的目标不透明度（松手后 160 ms 线性/缓出回落） |

四个方块定义枚举 `PadSlot { LeftTop, LeftBottom, RightTop, RightBottom }`：

- `LeftBottom`: `x = edge_margin`, `y = H - bottom_margin - pad_size + vertical_offset`
- `LeftTop`: `x = edge_margin`, `y = y_LB - vertical_gap - pad_size`
- `RightBottom`: `x = W - edge_margin - pad_size`, `y = y_LB`
- `RightTop`: `x = W - edge_margin - pad_size`, `y = y_LT`

---

## 3. 输入路由与纯逻辑状态机（`nekoland-shell`）

所有状态机逻辑必须是确定性的（时间由外部传入单调 `Duration`，禁止调用 `Instant::now()`），便于在 `nekoland-shell` 内做纯单元测试。

### 3.1 `TouchSlot` 捕获与生命周期

1. **启用门控：** 当且仅当 `virtual_pad.enabled && !locked && !power_off && !osk_visible` 时接收输入与渲染。
2. **命中与独占：** `TouchDown(slot, pos, now)` 命中 4 个方块之一时，绑定 `slot -> PadSlot` 并消费该事件，不透传给 Wayland 客户端。未命中则原样透传。
3. **跨边界追踪：** 已绑定的 `slot` 在后续 `TouchMotion` 中即便划出方块几何边界，仍由虚拟面板独占处理，直到 `TouchUp` 或 `TouchCancel` 才释放（防止大范围移动光标或 8 方向滑动时断触）。
4. **焦点隔离：** 虚拟面板消费触摸时不得更改当前聚焦窗口或 `KeyboardFocus`。

### 3.2 下方双触控板（`LeftBottom` / `RightBottom`）

两个下板共享同一个 `TouchpadState` 状态机，支持单手与双手协同：

#### 1) 相对位移与非线性加速

设上一采样点为 `p_{k-1}`、当前点为 `p_k`，采样间隔 `dt = max(t_k - t_{k-1}, 1 ms)`，位移 `dp = p_k - p_{k-1}`，瞬时速度 `v = ||dp|| / dt`（单位 dp/s）：

- **起步死区：** 落指后累计最大位移 `< 3 dp` 不输出光标移动；移动状态触发阈值为 `8 dp`。
- **加速公式：**

```text
dp_out = dp * (s_min + (s_max - s_min) * clamp((v - v_0) / (v_1 - v_0), 0, 1)^gamma)
```

默认参数：`s_min = 0.8`，`s_max = 3.2`，`v_0 = 120 dp/s`，`v_1 = 1400 dp/s`，`gamma = 1.6`。

#### 2) 手势消歧规范

| 手势 | 触发条件 | 输出动作与状态转换 |
| --- | --- | --- |
| **光标移动** | 单指在 `LB` 或 `RB` 位移 `> 8 dp` | 进入 `Moving`，取消长按计时器；持续输出 `RelativeMotion(dx, dy)` |
| **单击 / 双击左键** | 短按轻点（按住时长 `<= 220 ms` 且位移 `<= 8 dp`）；同侧在 `260 ms` 内连续轻点可产生连续左键脉冲（系统双击） | 抬起时立即输出 `PointerButton(BTN_LEFT, Press)` + `Release` |
| **双击按住拖拽** | 满足双击条件进入第二次按下后，未抬起且位移 `> 8 dp` | 立即输出 `PointerButton(BTN_LEFT, Press)` 并进入 `Dragging`，持续发 `RelativeMotion`，抬起时输出 `PointerButton(BTN_LEFT, Release)` |
| **长按右键** | 单指静止（位移 `<= 8 dp`）满 450 ms | 180 ms 时进入 `LongPressCharging` 并驱动环形进度条 `p = (t - 180) / 270` in `[0, 1]`；满 450 ms 立刻触发 `BTN_RIGHT` 点击脉冲并进入 `Consumed`（抬起不再触发其他手势） |
| **双边先后点按右键** | 情形 A：一侧轻点抬起后 250 ms 内，另一侧完成一次轻点（`<= 220 ms`、位移 `<= 8 dp`）；情形 B：一侧按住静止时，另一侧按下并快速抬起（`<= 220 ms`、位移 `<= 8 dp`） | 第二指抬起时输出 `BTN_RIGHT` 点击脉冲，同时取消两侧的待定双击/长按计时器 |
| **双指滚轮** | 活跃触点数 `= 2`（同板双指，或 **`LB` + `RB` 左右各一指**），且任一触点移动超过 `8 dp` | 立即取消右键/双击待定态，进入 `Scrolling`；按两指平均位移 `(avg_dx, avg_dy) * k_scroll` 输出平滑 `PointerAxis { dx, dy }`，直到活跃触点数 `< 2` |

### 3.3 上方 8×8 和弦键盘（`LeftTop` / `RightTop`）

#### 1) 极坐标扇区判定与滞回

以落指点 `p_0` 为原点，`dp = p - p_0`，半径 `r = ||dp||`：

- **中心死区：** `r < 16 dp` 判为 `None`（未选方向）。
- **顺时针北向角（必须与 GLSL 着色器完全一致）：**

```text
theta = (atan2(dy, dx) + pi/2) mod 2pi   in [0, 2pi)
```

对应扇区索引 `d in {0..=7}` 依次为 `0=N, 1=NE, 2=E, 3=SE, 4=S, 5=SW, 6=W, 7=NW`：

```text
d = floor(((theta + pi/8) mod 2pi) / (pi/4))
```

- **扇区滞回（Hysteresis）：** 已锁定扇区 `d_cur` 时，其中心角为 `theta_c = d_cur * pi/4`；只有当圆周角差 `ang_diff(theta, theta_c) > pi/8 + 6°`（约 `28.5°`）时才切换到新扇区，防止边界抖动。

#### 2) 主从和弦协议

- **选组与保持（左手 `PadLT`）：** 划入扇区 `i` 后选中并保持 `latched_group = Some(i)`（松手后左盘该扇区保持蓝底高亮、右盘停留在第 `i` 组键面，支持单手先选组再连续输入）；划到其他扇区立即切换；划回中心死区再松手取消保持。
- **出键（右手 `PadRT`）：** 在当前选中或保持的组 `i` 下，右手划入扇区 `j` 后松手（`Release-to-Commit`），发射 `Key(i, j)`。
- **同组连打：** 无论左手按住不松还是松手保持，右手均可反复落指划出多个同组字符。
- **滑回取消：** 右手划出后若移回中心死区再松开，取消本次输入。
- **中心轻点快捷（位移 `< 16 dp` 且时长 `<= 220 ms`）：**
  - `PadLT` 中心短按：切换 `OneShotShift`（再短按取消）；中心长按满 350 ms 锁定 `ShiftLock`。
  - `PadRT` 中心轻点：发送 `KEY_SPACE`；若在中心死区内按住满 350 ms，触发 `KEY_BACKSPACE` 连续重复（每 75 ms 一次，直到松手）。

#### 3) 修饰键（One-Shot / Locked）协议

`Shift`、`Ctrl`、`Alt` 激活期间在控制盘面保持蓝底选中态（`Locked` 态进一步加深并加亮外缘），并在 `PadLT` 中心环提供强调色提醒：

- **快速松手（停留 `< 350 ms`）：** 在 `Off` 与 `OneShot` 间切换（若当前已为 `Locked` 则解锁回 `Off`）；
- **长时保持（停留 `>= 350 ms`）：** 在保持期间即刻锁定为 `Locked` 态（松手不再取消，后续持续生效，直到再次轻点解锁）；
- 下一次非修饰键 `K` 提交时，按序输出：`Press(active_mods) -> Press(K) -> Release(K) -> Release(active_mods)`，并清除非锁定的 `OneShot` 标志。

#### 4) 默认 64 键映射表（`[group][sector]`，扇区顺序 `N, NE, E, SE, S, SW, W, NW`）

| Group (`PadLT`) | 盘面标签 | `N (0)` | `NE (1)` | `E (2)` | `SE (3)` | `S (4)` | `SW (5)` | `W (6)` | `NW (7)` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `0 (N)` | `A–G` | `a` | `b` | `c` | `d` | `e` | `f` | `g` | `,` |
| `1 (NE)` | `H–N` | `h` | `i` | `j` | `k` | `l` | `m` | `n` | `.` |
| `2 (E)` | `O–U` | `o` | `p` | `q` | `r` | `s` | `t` | `u` | `/` |
| `3 (SE)` | `V–Z` | `v` | `w` | `x` | `y` | `z` | `;` | `'` | `-` |
| `4 (S)` | `1–8` | `1` | `2` | `3` | `4` | `5` | `6` | `7` | `8` |
| `5 (SW)` | `90符号` | `9` | `0` | `=` | `[` | `]` | `\` | `` ` `` | `Del` |
| `6 (W)` | `方向` | `Up` | `PgUp` | `Right` | `End` | `Down` | `PgDn` | `Left` | `Home` |
| `7 (NW)` | `控制` | `Esc` | `Tab` | `Enter` | `Bksp` | `Space` | `Shift` | `Ctrl` | `Alt` |

### 3.4 状态机输出接口

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum VirtualPadEvent {
    PointerMotion { dx: f64, dy: f64 },
    PointerButton { button: u32, pressed: bool }, // BTN_LEFT = 0x110, BTN_RIGHT = 0x111
    PointerAxis { dx: f64, dy: f64 },
    Key { keycode: u32, pressed: bool },          // Linux evdev keycode
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadVisualState {
    pub slot: PadSlot,
    pub rect: ShellRect,
    pub mode: PadMode,                    // Touchpad | Chord
    pub alpha: f32,                       // 0.24..0.58
    pub touch_pos: Option<[f32; 2]>,      // normalized [0, 1] inside pad
    pub touch_origin: Option<[f32; 2]>,   // normalized [0, 1] for chord pad
    pub active_sector: Option<u8>,        // 0..=7
    pub ring_progress: f32,               // 0.0..=1.0
    pub atlas_cell: AtlasCell,            // which pre-baked label tile to overlay
}
```

---

## 4. 图形渲染规范（方案 A：SDF Shader + 预烘焙图集）

### 4.1 双层合成架构与层叠顺序

在 `crates/nekoland/src/bridge/render.rs` 的合成栈中，Virtual Pad 位于普通应用窗口之上、`PowerDialog` / 控制中心 / 锁屏遮罩之下，且受 `locked` / `power_off` / `osk.visible` 门控。

每个 `PadSlot` 渲染 2 个元素（总共 8 个小矩形元素，中间区域完全无绘制）：

1. **底层：** 持久化的 `PixelShaderElement`（由 `GlesRenderer::compile_custom_pixel_shader` 编译的单一 GLES Fragment Shader 驱动）。
2. **顶层：** 共享同一张预烘焙 `GlesTexture` 的 `TextureRenderElement`，通过 `src` 裁剪矩形指向 `PadVisualState::atlas_cell`。

### 4.2 SDF 着色器 Uniform 契约

4 个方块共用一份着色器源码（位于 `crates/nekoland/src/virtual_pad_shader.rs`），Uniform 声明如下：

| Uniform | 类型 | 语义 |
| --- | --- | --- |
| `u_mode` | `UniformType::_1f` | `0.0` = 触控板，`1.0` = 8 方向和弦键盘 |
| `u_scale` | `UniformType::_1f` | 输出缩放因子（将 Smithay 逻辑 `size` 转为物理像素） |
| `u_radius` | `UniformType::_1f` | 圆角半径（物理像素） |
| `u_deadzone` | `UniformType::_1f` | 中心死区半径（物理像素，`16.0 * scale`） |
| `u_touch_pos` | `UniformType::_2f` | 归一化触点 `[0,1]`；未触摸传 `(-1.0, -1.0)` |
| `u_touch_origin` | `UniformType::_2f` | 归一化落指原点 `[0,1]`；未触摸传 `(-1.0, -1.0)` |
| `u_active_sector` | `UniformType::_1f` | `-1.0` = 无选中；`0.0..7.0` = N..NW |
| `u_ring_progress` | `UniformType::_1f` | `0.0..1.0` 长按右键进度环 |
| `u_base_color` | `UniformType::_4f` | 底板直通 RGBA（由 `Theme` 解析） |
| `u_accent_color` | `UniformType::_4f` | 高亮强调色直通 RGBA（由 `Theme::accent` 解析） |

着色器要求：

- 使用 `sd_rounded_box` 结合 `smoothstep(-0.75, 0.75, d_box)` 抗锯齿，**禁止使用 `discard`**。
- 最终输出预乘 Alpha：`gl_FragColor = vec4(col * out_alpha, out_alpha)`。
- 8 扇区角度计算与 Rust 侧保持同一公式：`mod(atan(v.y, v.x) + HALF_PI + TWO_PI, TWO_PI)`。

### 4.3 预烘焙静态文字图集（`crates/nekoland-ui/src/virtual_pad.rs`）

- **图集网格：** 4 列 × 5 行（共 20 格，使用 18 格），单格物理尺寸为 `ceil(pad_size * scale)` 见方。
  - Cell `0`：`PadLT` 8 组总览盘面（8 个扇区沿半径 `0.68 * (size / 2)` 放置组名 `A-G`、`H-N`、`O-U`、`V-Z`、`1-8`、`90符`、`方向`、`控制`，中心显示 `⇧`）。
  - Cell `1..=8`：`PadRT` 对应 Group `0..=7` 的小写/默认 8 键盘面（中心显示 `␣`）。
  - Cell `9..=16`：`PadRT` 对应 Group `0..=7` 的 Shift 大写/上档 8 键盘面。
  - Cell `17`：`PadLB` / `PadRB` 触控板极简底纹（四角定位点与中心十字提示）。
- **烘焙与缓存失效：**
  - 通过现有 `OutputUi` / `egui` + `UiPainter` 离屏绘制一次到独立 `UiTexture`（透明底），之后永久复用。
  - 缓存键 `AtlasKey { pad_px: u32, scale_bits: u32, theme: Theme, font: String, font_cjk: String }`；只有键变更时才重新烘焙。

### 4.4 Damage Tracking 与帧调度

- **持久化实例：** 在 `UiRuntime` 下按 `output: Entity` 持久化 `VirtualPadOutputRenderState`，持有 `[PixelShaderElement; 4]`、`[PadUniformSnapshot; 4]` 与 1 份 `AtlasCache`。
- **零空转更新：** 每帧生成量化后的 `PadUniformSnapshot`（坐标量化至 0.5 px，进度与透明度量化至 0.01）。若某方块快照未变，**禁止调用 `update_uniforms`**，直接复用现有 `PixelShaderElement` clone 提交渲染，保证 Smithay `CommitCounter` 不自增、该区域 0 damage。
- **定时唤醒：** 在 `nekoland_shell::ops::TimerKey` 新增 `VirtualPadTick`：
  - 静止且无淡出动画：disarm 定时器，0 Hz；
  - 落指等待长按（180 ms）/ 双击超时（260 ms）/ 右键超时（250 ms）/ 中心长按退格（350 ms）：按状态机返回的 `next_deadline: Option<Duration>` 精准 `arm_timer_after`；
  - 长按进度环推进（180–450 ms）或松手淡出动画（160 ms）：按帧推进，完成后自动停帧。

---

## 5. 配置、入口与 Wayland 注入

- **配置（`crates/nekoland-config/src/lib.rs`）：** 新增 `[virtual_pad]` 配置段：`enabled: bool`（默认 `false`）、`pad_size: f32`（默认 `128.0`）、`idle_alpha: f32`（默认 `0.24`）、`active_alpha: f32`（默认 `0.58`）、`vertical_offset: f32`（默认 `0.0`）。
- **控制入口：**
  - IPC / CLI 命令 `virtual-pad show|hide|toggle|status`（复用 `crates/nekoland-ipc` 与 `crates/nekoland/src/bridge/ipc.rs`）。
  - 控制面板在触屏输出上暴露“虚拟键鼠”开关。
- **Seat 注入（`crates/nekoland/src/bridge/virtual_pad.rs`）：**
  - `PointerMotion { dx, dy }`：更新合成器逻辑光标位置（夹紧到当前 output 矩形），调用 Smithay `PointerHandle::motion` + `relative_motion` + `frame`，同时刷新光标显示。
  - `PointerButton { button, pressed }`：调用 `PointerHandle::button` + `frame`。
  - `PointerAxis { dx, dy }`：构造 `AxisFrame::new(time_msec).source(AxisSource::Finger).value(Axis::Horizontal, dx).value(Axis::Vertical, dy)`，调用 `PointerHandle::axis` + `frame`。
  - `Key { keycode, pressed }`：调用 `KeyboardHandle::input`（使用 `Keycode::new(keycode + 8)` 与 Smithay/libinput 保持一致）。

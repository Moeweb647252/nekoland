# nekoland 配置能力补全计划（C2 阶段）

> 对应规格：[`spec/10-config-ipc.md`](spec/10-config-ipc.md) §1、§2（含 **R-CFG-1** 到 **R-CFG-4**）、[`spec/03-protocols.md`](spec/03-protocols.md) §2.4、[`spec/05-input.md`](spec/05-input.md) §2、§3、§5、§6、[`spec/06-shell.md`](spec/06-shell.md) §2、§10、[`spec/07-ui.md`](spec/07-ui.md) §3.1、§3.2、§3.4、§7.3、[`spec/09-system.md`](spec/09-system.md) §3、§7、[`spec/12-virtual-pad.md`](spec/12-virtual-pad.md) §2、§3.2、§3.3、§4.2、§4.3、§5。
>
> 承接 [`plan.md`](plan.md) 中的 C 配置补漏（C-01 到 C-06），任务编号从 **C-07** 延续至 **C-18**。遵循 `AGENTS.md`、三个库 skill 与 [`plan.md`](plan.md) §5 工作约定。
>
> 版本 v1.0，2026-12-13。

---

## 0. 问题总览、设计原则与结构红线

### 0.1 现有配置的六大短板

完成 C-01～C-06 后，原有字段的接线缺口已补齐，但 `nekoland-config` 仍停留在“调几个内部阈值”的阶段，日常使用存在六块硬缺口：

1. **触控板速度完全不可配**：
   - 硬件触控板/鼠标（libinput）没有任何速度、加速曲线、轻触点击、自然滚动、DWT、滚轮倍率配置；
   - 软件虚拟触控板（`VirtualPad` 下区与整屏触控板模式共用的 `TouchpadState`）加速参数和滚轮倍率全部写死在 `crates/nekoland-shell/src/virtual_pad.rs:36-43`。
2. **VirtualPad 尺寸与边距过死**：
   - 仅暴露单一 `pad_size`，且在 `nekoland-config` 与 `PadRects::compute` 双重卡死在 `104..=152 dp`；
   - 不能单独放大触控板或调成长方形，也不能调整 `edge_margin`、`bottom_margin`、`vertical_gap`；热重载关闭 `enabled` 时未取消进行中的触点。
3. **`[bindings]` 功能残缺且存在覆盖陷阱**：
   - `BindingAction` 只有 13 个固定枚举，**不能 `spawn` 外部命令**，也缺少锁屏、全屏、切换 OSK / VirtualPad / 整屏触控板 / 旋转锁定、控制中心、通知中心、跨屏移窗、音量与亮度步进等高频动作；
   - `Config` 对 `bindings` 直接使用 `#[serde(default)]`，用户在配置里只写一条自定义键就会清空全部 16 条默认绑定；
   - 键名在 `validate-config` 不校验，`bridge/input.rs:parse_bindings` 静默丢弃非法键名。
4. **缺 `[env]` 会话与子进程环境变量**：无法在 `config.toml` 集中配置 `QT_QPA_PLATFORM`、`MOZ_ENABLE_WAYLAND`、`ELECTRON_OZONE_PLATFORM_HINT` 等变量。
5. **缺窗口默认策略与 `[[window_rule]]`**：无法按 `app_id`/`title` 指定首次打开模式（浮动/最大化/全屏）、尺寸、目标输出、装饰偏好或圆角半径。
6. **输出、外观与校验遗漏**：无法禁用单个输出（`enabled = false`）；光标主题/尺寸、壁纸填充模式、通知超时、默认勿扰、音量/亮度步进均硬编码；`validate()` 漏检颜色、正数、有限值与空命令。

### 0.2 设计原则与结构红线

- **保持精简**：只补高杠杆、日常必用的配置原语，不引入 `regex` 等重依赖（窗口规则用零依赖 `*`/`?` 通配符）。
- **保持向后兼容**：既有合法 `config.toml` 无需修改即可通过解析与校验；不改动现有输出默认 `transform = "90"`（2026-12-06 用户决定）。
- **ECS 与性能红线**：
  - `shell_write_api` 白名单保持 13 项（零新增）；
  - `UiActionMsg` 构造保持唯一 1 处（R-ECS-11）；
  - `R-CRATE-1/2/3`（`nekoland-config` 保持纯数据结构与校验，不依赖 smithay/bevy/egui）；
  - `R-LOOP-1/2`（静止零唤醒，无轮询）；
  - `R-PERF-4`（VirtualPad 交互期间仍保持 0 次 egui 重绘，触控板底纹独立预烘焙一次后永久复用）；
  - 每轮主循环仍只调用一次 `shell.update()` / `self.app.update()`。

### 0.3 分批任务总览（C-07 到 C-18）

先单独做 `spec:` 提交并经用户确认，再按 Wave 1 → Wave 4 逐任务提交（提交信息前缀 `C-XX:`，带 `R-CFG-*` 等需求编号）。

| 批次 | 任务编号 | 名称 | 关键 spec | 主要产出 |
|---|---|---|---|---|
| **Wave 1：配置模型、合并语义与校验** | C-07 | `[bindings]` 增量合并语义、`spawn` 与扩展 `BindingAction`、`[[autostart]].env` | 10 §1（R-CFG-3）；05 §5 | 自定义反序列化实现默认保留 + `"none"` 解绑 + `"*" = "none"` 清空；`BindingAction` 补齐 `Spawn` 与新内置动作 |
| | C-08 | 全量新配置结构体、默认值与 `default.toml` 对齐 | 10 §1；12 §5 | 新增 `[input.pointer]`、`[input.touchpad]`、`[input.tablet]`、`[window]`、`[[window_rule]]`、`[env]` 及 `touchscreen`/`virtual_pad`/`output`/`ui`/`power` 新字段 |
| | C-09 | 两层严格校验补齐（R-CFG-4）与零依赖通配符匹配器 | 10 §1（R-CFG-4） | `nekoland-config` 校语法/范围/颜色/`notch`/`[env]`/`window_rule`，bin 侧 `validate-config`/热重载追加 `xkb::keysym_from_name`；实现 `glob_match` |
| **Wave 2：触控板速度与 VirtualPad 尺寸** | C-10 | 硬件鼠标/触控板 libinput 配置与热重载 | 05 §2、§6；10 §2 | `Nekoland` 追踪已连接 libinput 设备，接入及重载时应用 `[input.pointer]`/`[input.touchpad]`（纯函数可测），分发时应用 `scroll_factor`，手写笔读 `[input.tablet].output` |
| | C-11 | 软件触控板速度/曲线与整屏触控板配置 | 05 §3；12 §3.2 | 抽象 `TouchpadTuning`，同步驱动 `VirtualPad` 与 `screen_touchpad`；接入 `touchscreen.mode`（重载差异覆盖）与 `touchpad_*` 调速 |
| | C-12 | VirtualPad 放宽尺寸、独立宽高、死区/字号缩放与边距布局 | 12 §2、§3.3、§4.2、§4.3、§5 | `pad_size`/`chord_size` `88..=256`、`touchpad_size = [w, h]` `64..=360`、动态几何夹紧与死区/字号缩放；独立烘焙矩形触控板底纹；差异覆盖 `enabled` 并清理触点 |
| **Wave 3：快捷键、环境与系统步进** | C-13 | 快捷键 `spawn`、单按 `Super` 解绑与全部新增内置动作落地 | 05 §5；06 §3、§10 | `PolicySet::Input` 处理全部新 `BindingAction`；修复 `SuperReleased` 硬编码改为查 `config.bindings`；`spawn` 经 `Op::Spawn` 启动；无新增 `Shell` 写 API |
| | C-14 | `[env]` 环境注入、`[[autostart]].env`、音量/亮度步进 | 09 §3、§7；10 §2 | `[env]` 合并至会话发布与子进程启动（严格保护 `DISPLAY` 与未配的 `XCURSOR_SIZE`）；`volume_step`/`brightness_step` 替换 `ingest.rs` 硬编码 `0.05` |
| **Wave 4：窗口规则、输出开关、外观与验收** | C-15 | `[window]` 全局策略与 `[[window_rule]]` 首次映射规则 | 03 §2.4；06 §2；07 §3.2、§3.4 | `initial_configure` / `Mapped` 应用规则的 `mode`/`size`/`output`/`decoration`/`corner_radius`（默认 `10`，同步 `TitleBarView`）；遵守 03 §2.4 装饰真值表 |
| | C-16 | `[output.*].enabled` 输出禁用/恢复与末屏保护 | 06 §10；10 §1、§2 | 保留物理连接器/headless 规格缓存，支持禁用非唯一输出并迁移窗口、停交帧与热重载恢复；末屏保护告警忽略 |
| | C-17 | `[ui]` 外观补齐（光标、loader 壁纸模式、通知超时、默认勿扰） | 05 §6；07 §3.1、§7.3；13 R-PERF-3 | `cursor_theme`/可选 `cursor_size`（含 SDF 箭头缩放）、`wallpaper_mode` 下沉 loader 保持不透明纹理与模糊同步、`notification_timeout_ms`、`dnd`（重载差异覆盖） |
| | C-18 | 全量门禁、热重载矩阵、唤醒复测与 `docs/metrics.md` 更新 | 10 §2；11 §5；13 | 覆盖全段落热重载集成测试、VirtualPad 截图检查、静止零唤醒复测、更新度量记录 |

---

## 1. Wave 1：配置模型、增量合并与严格校验

### C-07：`[bindings]` 增量合并语义、`spawn` 与扩展 `BindingAction`（R-CFG-3）

- **现状与问题**：
  - `crates/nekoland-config/src/lib.rs:30, 494-531`：`Config::bindings` 使用普通 `#[serde(default)]`，写一条自定义绑定就会覆盖掉全部 16 条默认绑定；`BindingAction` 仅 13 项且不支持外部命令。
  - `Autostart` 仅含 `command: Vec<String>`，不支持单进程覆写环境变量。
- **要做什么**：
  1. 扩展 `BindingAction`（保留 `serde` 兼容原有 kebab-case 字符串写法，同时支持 `{ spawn = [...] }` 内联表）：
     - 原有 13 项：`Launchpad`、`WindowList`、`Switcher`、`Close`、`Maximize`、`Restore`、`SnapLeft`、`SnapRight`、`Center`、`PanLeft`、`PanRight`、`PanUp`、`PanDown`；
     - 新增：`None`（解绑）、`Fullscreen`、`Lock`、`ToggleOsk`、`ToggleVirtualPad`、`ToggleTouchMode`、`ToggleRotationLock`、`ControlCenter`、`NotificationCenter`、`MoveToNextOutput`、`VolumeUp`、`VolumeDown`、`Mute`、`BrightnessUp`、`BrightnessDown`、`Spawn(Vec<String>)`；
     - 为 TOML 序列化/反序列化实现清晰的自定义 `Serialize`/`Deserialize`（字符串对应无参内置动作，表 `{ spawn = [...] }` 对应 `Spawn`，未知字符串或未知表键直接报错）。
  2. 为 `Config::bindings` 实现增量合并反序列化（R-CFG-3）：
     - 先检查用户表里是否含 `"*"`: 若值为 `BindingAction::None`，从空 `BTreeMap` 起步；若 `"*"` 对应非 `None` 动作，直接报错；
     - 否则从 `default_bindings()` 起步；
     - 遍历用户其余条目：值为 `BindingAction::None` 则从结果表移除该键，否则插入/覆盖。合并完成后的 `Config.bindings` 不再保留 `BindingAction::None` 哨兵条目。
  3. 为 `Autostart` 增加 `#[serde(default)] pub env: BTreeMap<String, String>`（默认空表，兼容旧写法）。
- **验证**：`crates/nekoland-config` 单元测试：
  - 只写 `"Super+Return" = { spawn = ["foot"] }` 时，16 条默认绑定全部保留且新增 1 条；
  - 写 `"Super+Q" = "none"` 仅删除 `Super+Q`，其余 15 条保留；
  - 写 `"*" = "none"` + `"Super+Return" = { spawn = ["foot"] }` 结果只剩 1 条；
  - `"*" = "close"` 校验报错；`{ spawn = [] }` 与未知键 `{ foo = 1 }` 报错。

### C-08：全量新配置结构体、默认值与 `default.toml` 对齐

- **现状与问题**：
  - `crates/nekoland-config/src/lib.rs` 缺少鼠标、触控板、手写笔、窗口规则、`[env]` 等配置段，且 `VirtualPadConfig`、`TouchscreenConfig`、`OutputSettings`、`UiConfig`、`PowerConfig` 缺少日常必需字段。
- **要做什么**：
  1. 在 `nekoland-config` 中按 `spec/10-config-ipc.md` §1 新增/扩展结构体与枚举（全部带 `#[serde(default, deny_unknown_fields)]`，除 `WindowRule` 可不设默认动作外均保证部分字段缺省走默认）：
     - `OutputSettings` 新增 `enabled: bool`（默认 `true`）；
     - `InputConfig` 新增 `pointer: PointerConfig`、`touchpad: TouchpadConfig`、`tablet: TabletConfig`；
     - 公共枚举 `AccelProfile { Adaptive, Flat }`、`ClickMethod { ButtonAreas, Clickfinger }`、`ScrollMethod { TwoFinger, Edge, None }`、`TouchscreenMode { Mixed, Touchpad }`、`WallpaperMode { Fill, Fit, Center }`、`WindowMode { Floating, Maximized }`、`WindowRuleMode { Floating, Maximized, Fullscreen }`、`DecorationPolicy { Auto, Server, Client }`；
     - `TouchscreenConfig` 新增 `mode`、`touchpad_speed`、`touchpad_scroll_speed`、`touchpad_accel_profile`、`touchpad_natural_scroll`；
     - `VirtualPadConfig` 新增 `chord_size: Option<f32>`、`touchpad_size: Option<[f32; 2]>`、`edge_margin: f32`、`bottom_margin: f32`、`vertical_gap: f32`、`pointer_speed: f32`、`scroll_speed: f32`、`accel_profile: AccelProfile`、`natural_scroll: bool`；
     - `UiConfig` 新增 `wallpaper_mode`、`cursor_theme`、`cursor_size: Option<u32>`（默认 `None`，不写则继承 `XCURSOR_SIZE` 或回退 `24`）、`notification_timeout_ms`、`dnd`；
     - `PowerConfig` 新增 `volume_step`、`brightness_step`；
     - `Config` 新增 `window: WindowConfig`（`corner_radius` 默认 `10`，与现网 `WINDOW_CORNER_RADIUS` / `TitleBarView` 保持零回归）、`window_rule: Vec<WindowRule>`、`env: BTreeMap<String, String>`。
     - 注：`TouchpadConfig::default()` 显式开启现代笔记本常用默认（`tap = true`、`tap_and_drag = true`、`natural_scroll = true`、`dwt = true`、`click_method = Clickfinger`），而软件触控板（`TouchscreenConfig::touchpad_natural_scroll`、`VirtualPadConfig::natural_scroll`）保持 `false` 与现有平板滚动方向兼容。
  2. 同步更新 `tests/config/default.toml` 与 `spec/10-config-ipc.md` §1 完全一致。
- **验证**：
  - `documented_default_toml_matches_defaults` 通过；
  - 既有精简配置片段（只写一个字段、不写任何新段）解析结果与默认值一致，100% 向后兼容。

### C-09：两层严格校验补齐（R-CFG-4）与零依赖通配符匹配器

- **现状与问题**：
  - `crates/nekoland-config/src/lib.rs:612-664` 未校验颜色、`slowdown`、`dim_level`、重复率、手势负数、键名语法、`notch`、`autostart` 空命令；
  - `crates/nekoland/src/bridge/input.rs:5-47` 把非法快捷键静默丢弃；同时 `nekoland-config` 不依赖 `xkbcommon`（01 R-CRATE-1），不能仅靠 `nekoland-config` 发现 `"Super+Retrun"` 这种拼错的 keysym。
- **要做什么**：
  1. 在 `nekoland-config` 新增 `pub fn parse_binding_key(text: &str) -> Result<ParsedKeySpec, ConfigError>`：
     - 校验修饰键（`Super`/`Logo`/`Alt`/`Ctrl`/`Control`/`Shift`，不允许重复）；
     - 明确支持单独 `"Super"` / `"Logo"`（`ParsedKeySpec::StandaloneSuper`），保证默认配置与单独解绑 `"Super"` 均可通过；
     - 其余键须包含非空按键名，拦住 `"Super+"`、`""`、`"Super+Super+Q"`、`"Ctrl+Alt"` 无主键等语法错误。
  2. 补齐 `nekoland-config::validate()` 全部规则（逐条对应 10 R-CFG-4 纯数据层）：
     - 十六进制颜色 `#RRGGBB` / `#RRGGBBAA` 校验（`ui.accent`、`ui.wallpaper_color`）；
     - `ui.cursor_size`（`Some(size)` 时须在 `8..=128`）；
     - `animation.stiffness` / `damping_ratio` / `slowdown`（`is_finite() && > 0.0`）；
     - `power.dim_level` / `brightness`（`0.0..=1.0` 且有限），`volume_step` / `brightness_step`（`> 0.0 && <= 0.5`）；
     - `input.keyboard.repeat_delay > 0`、`repeat_rate > 0`；
     - `input.pointer` / `input.touchpad`：`accel_speed`（`-1.0..=1.0`）、`scroll_factor`（`0.1..=10.0`）；
     - `input.touchscreen`：`touchpad_speed` / `touchpad_scroll_speed`（`0.2..=4.0`）；
     - `virtual_pad`：`pad_size`（`88.0..=256.0`）、`chord_size`（`88.0..=256.0`）、`touchpad_size`（各维 `64.0..=360.0`）、`edge_margin`（`0.0..=128.0`）、`bottom_margin`（`0.0..=256.0`）、`vertical_gap`（`0.0..=128.0`）、`pointer_speed` / `scroll_speed`（`0.2..=4.0`）、`idle_alpha <= active_alpha` 且在 `0..=1`；
     - `gestures` 所有字段有限且非负（`pause_min_distance`/`launchpad_open`/`panel_open`/`four_finger_open` 在 `(0.0, 1.0]`）；
     - `output.*.notch`：`x >= 0 && y >= 0 && width > 0 && height > 0`；
     - `autostart` 每条 `command` 非空且 `command[0]` 非空，条目 `env` 同 `[env]` 键校验；
     - `env` 键非空、无 `=`/NUL，禁止 `WAYLAND_DISPLAY`、`NEKOLAND_SOCKET`、`DISPLAY`；
     - `window.corner_radius <= 32`，每条 `window_rule` 至少 1 匹配项 + 1 动作项，`size` 宽高均 `> 0`，`corner_radius <= 32`。
  3. 在 `nekoland` bin 侧提供 `validate_runtime_bindings(config: &Config) -> Result<(), String>`：对每条非单独 `Super`/`Logo` 的键名调用 `xkb::keysym_from_name` 严格校验，接入 `nekoland validate-config`、启动与 `reload_config`，`parse_bindings` 不再静默 `return None`。
  4. 在 `nekoland-config` 新增零依赖 `pub fn glob_match(pattern: &str, text: &str) -> bool`（支持 `*` 和 `?` 通配符，供 `window_rule` 使用）。
- **验证**：为每一条 R-CFG-4 校验规则编写正反单元测试（含 bin 侧 `"Super+Retrun"` 被 `validate-config` 与热重载拒绝、`"Super"` 合法通过）；为 `glob_match` 编写边界测试（空串、连续 `*`、Unicode 中文标题、无通配符精确匹配）。

---

## 2. Wave 2：触控板速度与 VirtualPad 尺寸/手感

### C-10：硬件鼠标/触控板 libinput 配置与热重载

- **现状与问题**：
  - `crates/nekoland/src/bridge/input_device.rs:131-190` 仅统计设备能力、映射触摸屏，不保存 libinput 设备句柄，也不调用任何 `device.config_*_set_*` 方法；
  - 手写笔输出映射未读 `[input.tablet].output`；指针滚轮未乘 `scroll_factor`。
- **要做什么**：
  1. 在 `Nekoland` 输入状态中保存已接入的 `smithay::reexports::input::Device` 列表（`DeviceAdded` 加入、`DeviceRemoved` 移除）。
  2. 实现 `apply_libinput_device_config(device: &mut Device, input: &InputConfig)`：
     - 用 `device.config_tap_finger_count() > 0` 区分硬件触控板与普通鼠标/指针；
     - 触控板应用 `[input.touchpad]`：`tap`、`tap_and_drag`、`natural_scroll`、`dwt`、`accel_speed`、`accel_profile`、`click_method`、`scroll_method`、`left_handed`、`middle_emulation`（对硬件不支持的项静默忽略错误并 trace 记录）；
     - 非触控板指针设备应用 `[input.pointer]`：`accel_speed`、`accel_profile`、`natural_scroll`、`left_handed`。
  3. 在 `DeviceAdded` 和 `reload_config`（当 `input.pointer` 或 `input.touchpad` 变化时）立即遍历并应用。
  4. 在 `on_pointer_event` 处理 `PointerAxis` 时，按事件来源设备是否触控板，分别乘以 `input.touchpad.scroll_factor` 或 `input.pointer.scroll_factor`。
  5. 手写笔（`tablet-v2`）输出查找改为读取 `config.input.tablet.output`（回退顺序：指定名 → 内置输出 → 首输出）。
- **验证**：
  - 将“按设备能力分类（触控板 vs 普通指针）并生成待应用的 libinput 配置项清单”、“`scroll_factor` 缩放”和“`tablet_output` 解析”抽成纯函数做单元测试；
  - 集成测试验证 `reload_config` 后 `scroll_factor` 变化立即反映在发往客户端的 `wl_pointer.axis` 值上，且无多余唤醒；真实 libinput 设备参数在 tty / 真机复核。

### C-11：软件触控板速度/曲线与整屏触控板配置

- **现状与问题**：
  - `crates/nekoland-shell/src/virtual_pad.rs:36-43, 362-370` 硬编码加速曲线与 `TOUCHPAD_SCROLL_SCALE = 1.0`；
  - `crates/nekoland-shell/src/policy/screen_touchpad.rs:57` 直接构造无参 `TouchpadState::default()`，无速度配置；
  - `InputDevices::touch_mode` 启动固定为 `TouchMode::Mixed`，配置无法设初始模式。
- **要做什么**：
  1. 在 `nekoland-shell::virtual_pad` 新增 `TouchpadTuning { pointer_speed: f64, scroll_speed: f64, accel_profile: AccelProfile, natural_scroll: bool }`，提供 `From<&VirtualPadConfig>` 与 `TouchpadTuning::from_touchscreen(&TouchscreenConfig)`。
  2. 重构 `accelerate_delta_with(delta, dt, tuning)`（保留 `accelerate_delta` 作为默认参数包装以免破坏既有单测语义）：
     - `AccelProfile::Adaptive`：`base_gain(speed) * tuning.pointer_speed`；
     - `AccelProfile::Flat`：`tuning.pointer_speed`；
     - 双指滚动乘 `tuning.scroll_speed` 并在 `tuning.natural_scroll` 为真时取反。
  3. `TouchpadState::on_motion` 接受 `&TouchpadTuning`（或持有 `tuning` 并在配置变更时刷新）；`VirtualPad` 传 `[virtual_pad]` 的 tuning，`update_screen_touchpad` 传 `[input.touchscreen]` 的 tuning。
  4. `Shell::new` 按 `config.input.touchscreen.mode` 初始化 `InputDevices::touch_mode`；`ingest_config_messages` 在 `ConfigReloaded` 时采用**差异覆盖**：仅当 `next.input.touchscreen.mode != prev.input.touchscreen.mode` 时才覆盖运行态，修改其他配置项热重载时不打断控制中心已切出的整屏触控板模式。
- **验证**：`nekoland-shell` 单元测试：
  - `pointer_speed = 2.0` 输出位移严格为 `1.0` 时的 2 倍；
  - `AccelProfile::Flat` 下快滑与慢滑增益恒等；
  - `scroll_speed = 1.5` 与 `natural_scroll = true` 输出正确的双指滚动符号与幅值；
  - 启动设 `input.touchscreen.mode = "touchpad"` 生效；控制中心切到 `Touchpad` 后仅改 `touchpad_speed` 热重载仍保持 `Touchpad`，显式改配置 `mode` 时跟随切换。

### C-12：VirtualPad 放宽尺寸、独立宽高、死区/字号缩放与边距布局

- **现状与问题**：
  - `crates/nekoland-shell/src/virtual_pad.rs:21, 186-201` 硬限制 `pad_size.clamp(104.0, 152.0)`，且四个方块共用同一正方形边长、边距和中心死区（`16 dp`）写死；
  - `crates/nekoland-ui/src/virtual_pad.rs:31` 同样 `clamp(104.0, 152.0)`，把 `AtlasCell::Touchpad` 塞进正方形 4×5 网格导致非正方形触控板会拉伸，且标签字号不随盘面尺寸缩放；
  - `VirtualPad::apply_config`（`virtual_pad.rs:1234`）直接改 `self.enabled = config.enabled`，既会在用户改 `pointer_speed` 重载时关掉控制中心开启的面板，又在真正关闭时未释放按住的触点或修饰键。
- **要做什么**：
  1. 重写 `PadRects::compute(screen, top_bar_h, config)` 与死区计算：
     - 读取 `chord_size.unwrap_or(pad_size)`（`88..=256`）与 `touchpad_size.unwrap_or([pad_size, pad_size])`（`64..=360`）、`edge_margin`、`bottom_margin`、`vertical_gap`、`vertical_offset`；
     - 做屏幕几何安全夹紧：左右方块宽度不大于 `max(64, (screen.width - 2 * edge_margin - 16) / 2)`，总高度 `cs + th + vertical_gap` 超出 `screen.height - top_bar_h - 8 - bottom_margin` 时按比例缩放，防止重叠或压到顶栏；
     - 中心死区改为 `deadzone_dp = (effective_chord_size * 0.125).clamp(12.0, 24.0)`（128 dp 时恰好等于原 16 dp，零回归），`ChordState` 与 `u_deadzone` uniform 共用该值。
  2. 重构 `nekoland-ui::virtual_pad` 与 `bridge/virtual_pad.rs` / `virtual_pad_shader.rs`：
     - 4×5 和弦盘图集改按 `effective_chord_size` 烘焙（去掉 `104..=152` 硬 clamp），扇区标签字号按 `effective_chord_size / 128.0` 比例缩放；
     - 触控板底纹（激活叠加 + 静止底板）按 `(effective_touchpad_w, effective_touchpad_h)` 独立烘焙为单张小纹理；
     - `AtlasKey` 更新为含 `chord_px` 与 `touchpad_px: [u32; 2]`；
     - SDF 着色器的 `u_radius` 夹紧至 `min(w, h) * 0.5`，`u_deadzone` 传 `deadzone_dp * scale`，确保小/大尺寸下圆角与死区环与逻辑严格一致；交互期间仍 0 次 egui 重绘（R-PERF-4）。
  3. 修复 `VirtualPad::apply_config(next, prev_enabled)`：
     - 尺寸/边距/速度/透明度立即更新；
     - `enabled` 采用差异覆盖（仅 `next.enabled != prev_enabled` 时才改变 `self.enabled`）；当 `self.enabled` 从 `true` 变为 `false` 时走 `set_enabled(false)` 取消活跃触点并产出需要释放的 `VirtualPadEvent`，由 `ingest` 发往 `PendingOps`。
- **验证**：
  - `nekoland-shell` 单测：`pad_size = 200`、独立 `chord_size = 96` + `touchpad_size = [220, 160]`、小屏防重叠夹紧、`deadzone_dp` 随 `chord_size` 缩放；控制中心开启后改 `pointer_speed` 重载保持开启，显式改 `enabled = false` 时释放按住的左键/按键；
  - headless 集成测试渲染非正方形触控板与大尺寸 VirtualPad，人工查看 `target/test-artifacts/` 截图确认无拉伸、无压顶栏、字号清晰、交互期间 `stats` 中 egui 重画计数不增。

---

## 3. Wave 3：快捷键、环境与系统步进

### C-13：快捷键 `spawn`、单按 `Super` 解绑与全部新增内置动作落地

- **现状与问题**：
  - `crates/nekoland/src/bridge/input.rs:5-47` 使用自有解析逻辑且静默吞错；
  - `crates/nekoland-shell/src/policy/ingest.rs:184-201` 对 `SystemMsg::SuperReleased` 硬编码 `set_launchpad(true)`，不读 `config.bindings`，导致 `"Super" = "none"` 或改绑无效；
  - `crates/nekoland-shell/src/policy/input.rs` 仅分发旧 13 个 `BindingAction`。
- **要做什么**：
  1. `bridge/input.rs::parse_bindings` 复用 `nekoland-config::parse_binding_key`（跳过单独 `Super`/`Logo`，交由 `SuperReleased` 处理），`KeyAction` 保持承载 `BindingAction`（因 `BindingAction::Spawn(Vec<String>)` 不再是 `Copy`，改为 `Clone`）。
  2. 修复 `ingest.rs` 中的 `SystemMsg::SuperReleased`：查 `config.0.bindings.get("Super").or_else(|| config.0.bindings.get("Logo"))`，有绑定则写 `KeyAction(action.clone())` 走统一分发路径；若被解绑（无条目）则不触发任何动作。
  3. 在 `nekoland-shell` 的 `PolicySet::Input` 完整处理新增 `BindingAction`：
     - `Spawn(argv)` → 写 `Op::Spawn(SpawnRequest::command(argv).with_activation())`（带激活 token）；
     - `Fullscreen` → 切换当前焦点根窗口全屏（`Canvas` 下切 `Single` 并置全屏，`Single` 下切换全屏，`Split` 忽略）；
     - `Lock` → 写 `SystemCmd::Lock`；
     - `ToggleOsk` → 写 `OskCmd::Toggle`；
     - `ToggleVirtualPad` → 写 `VirtualPadCmd::Toggle`；
     - `ToggleTouchMode` → 切换 `InputDevices::touch_mode`；
     - `ToggleRotationLock` → 切换 `Rotation::locked` 并显示系统提示；
     - `ControlCenter` / `NotificationCenter` → 切换对应面板逻辑态（经 `UiTransition` 零初速弹簧，符合 R-SHELL-3）；
     - `MoveToNextOutput` → 找按名称排序的下一个已启用输出，写 `StageCmd::MoveToOutput`；
     - `VolumeUp` / `VolumeDown` / `Mute` / `BrightnessUp` / `BrightnessDown` → 复用硬件媒体键同路径（按 `power.volume_step` / `brightness_step` 计算绝对值，发 `SystemCmd` 并显示 OSD，单次按键触发一次步进）。
  4. 严守 `shell_write_api` 白名单不变、不新增 bin 侧决策（R-ECS-11）。
- **验证**：
  - `nekoland-shell` 单测覆盖全部新增 `BindingAction`，以及 `"Super" = "none"` 不开 Launchpad、`"Super" = "window-list"` 改为打开窗口列表；
  - headless 集成测试：配置 `"Super+Return" = { spawn = [...] }`、`Super+Q = "none"`，注入按键验证外部命令启动、被解绑的 `Super+Q` 透传给客户端而非关闭窗口；热重载修改绑定后立即生效。

### C-14：`[env]` 环境注入、`[[autostart]].env` 与音量/亮度步进

- **现状与问题**：
  - `crates/nekoland/src/spawn.rs` 未读取配置 `[env]`；会话环境导入（`import-environment` / `dbus-update-activation-environment`）只发固定 4 个变量；
  - `crates/nekoland-shell/src/policy/ingest.rs:224, 241, 1151` 硬编码步进 `0.05`（`dbus_system.rs:295-298` 已经按 shell 给的绝对值执行 `wpctl set-volume @DEFAULT_AUDIO_SINK@ {:.0}%`，无需改动 `Op::SetVolume` 和 `wpctl` 参数格式）。
- **要做什么**：
  1. 在 `crates/nekoland/src/spawn.rs` 与 `bridge/app.rs` / `bridge/ops.rs` 中统一组装子进程环境：
     - 叠加顺序：进程当前环境 < `config.env` < 显式配置的 `ui.cursor_theme` / `ui.cursor_size`（仅当对应配置项显式指定且 `[env]` 未设置时注入 `XCURSOR_THEME` / `XCURSOR_SIZE`，不覆写用户外部 profile 已设的 `XCURSOR_SIZE`）< `autostart[i].env`（如有）< 合成器强制变量（`WAYLAND_DISPLAY`、`NEKOLAND_SOCKET`、`XDG_CURRENT_DESKTOP`、`XDG_SESSION_TYPE`、`DISPLAY` 按 09 §7 规则）< 激活 token；
     - 启动发布会话环境时，把 `config.env` 写入 `systemctl --user import-environment` 与 `dbus-update-activation-environment`，同时保持 `DISPLAY` 初始清空不触发 XWayland 提前启动。
  2. 把 `crates/nekoland-shell/src/policy/ingest.rs:224, 241, 1151` 里的 `0.05` 改为读取 `config.0.power.volume_step` 与 `config.0.power.brightness_step`。
- **验证**：
  - 集成测试启动脚本/命令检查子进程收到的 `[env]`、`[[autostart]].env`、未配 `cursor_size` 时保留外部 `XCURSOR_SIZE`、显式配 `cursor_size = 32` 时注入 `32`，且 `autostart` 中仍无 `DISPLAY`；
  - 热重载修改 `[env]` 后新 spawn 进程拿到新值；
  - `nekoland-shell` 单测验证 `volume_step = 0.1`、`brightness_step = 0.08` 生效。

---

## 4. Wave 4：窗口规则、输出开关、外观与总验收

### C-15：`[window]` 全局默认策略与 `[[window_rule]]` 首次映射规则

- **现状与问题**：
  - `crates/nekoland-shell/src/stage.rs` / `layout.rs` 中新窗口一律按浮动打开；
  - `crates/nekoland/src/bridge/render.rs:112` 与 `crates/nekoland-ui/src/title_bar.rs:47-52` 圆角均硬编码为 `10`；
  - `crates/nekoland-shell/src/policy/decorations.rs:16` 的 `sync_decorations` 只监听 `Changed<WantsDecoration>`，未考虑配置装饰偏好与 `AppInfo`。
- **要做什么**：
  1. 在 `nekoland-shell` 新增纯函数 `resolve_window_policy(config: &Config, app_id: &str, title: &str) -> ResolvedWindowPolicy`：
     - 以 `[window]` 为基底（默认 `corner_radius = 10`），按声明顺序遍历 `config.window_rule`，使用 `nekoland_config::glob_match` 匹配 `app_id` 与 `title`（同时填写时为逻辑与），命中项逐字段覆写。
  2. 更新 `decorations.rs::decoration_for(wants, policy)` 严格实现 `03 §2.4` 真值表（`WantsDecoration::NoObject` 永远返回 `Decoration::Client`）；`sync_decorations` 扩展触发条件以覆盖 `Changed<WantsDecoration>`、`Changed<AppInfo>` 与 `ShellConfig` 变更。
  3. 在窗口首次 `initial_configure`（仅针对无父窗口的应用窗口，排除子对话框）和首次 `Mapped` 时应用结果：
     - `output`：目标输出存在且已启用时将窗口的 `OnOutput` 切过去；
     - `size`：对浮动窗口作为初始外框尺寸基准并夹紧到工作区；
     - `mode`：`Maximized` 映射到 `StageMode::Single(w)`，`Fullscreen` 进入 `Single(w)` 并置 fullscreen 态；若客户端在 `initial_configure` 之后、`Mapped` 之前才补发 `app_id` / `title`，允许首次 `Mapped` 时补触发一次 `mode`（`size` 与 `decoration` 以首次 configure 为准，避免二次跳变）；
     - `corner_radius`：供 `Shell::window_corner_radius(window)` 返回（全屏强制返回 `0`），同时传入 `TitleBarView.corner_radius`（`paint_title_bar` 上两角）与 `bridge/render.rs` 圆角 SDF shader。
  4. 配置热重载只更新全局/规则渲染圆角、装饰策略与新映射窗口的规则，不强行移动或缩放既有已映射窗口。
- **验证**：
  - `nekoland-shell` 单元测试覆盖 `03 §2.4` 全部真值表、多条规则叠加顺序、通配符匹配、`Mapped` 前补发 `title` 触发 `mode`、子对话框免疫、目标输出不存在回退活动输出、`default_mode = "maximized"` 与 `mode = "fullscreen"`；
  - headless 集成测试用 `toplevel` 客户端验证规则设定的初始尺寸、最大化与 `corner_radius = 0` / `20` 截图（标题栏上两角与客户端下两角一致）。

### C-16：`[output.*].enabled` 输出禁用/恢复与末屏保护

- **现状与问题**：
  - 多输出场景下无法通过配置关闭其中一块屏（例如合盖外接显示器或禁用坏屏）；若简单 despawn 输出实体，重新启用与热插拔（`UdevBackend`）会丢失原始连接器/headless 规格。
- **要做什么**：
  1. 在后端引入物理输出规格缓存（tty 侧记录已连接 connector + preferred mode + 物理尺寸；headless 侧记录 `--output` 的 `WxH@Hz:scale:touch` 规格），与 `World` 中活跃逻辑输出实体解耦；物理拔出时同时清理该连接器缓存。
  2. 启动注册输出或热重载应用 `[output.*]` 时处理 `enabled`：
     - 设为 `false`：先检查是否会令系统剩余 0 块启用输出——若是，记 `tracing::warn!` 并忽略该禁用，避免黑屏锁死；否则在 tty 后端关闭该连接器 CRTC（`DrmCompositor::clear()`）、停止帧回调与 timer、按 06 §10 迁移其窗口至内置或其余启用输出，并从活跃输出实体与 `ActiveOutput` 摘除；
     - 热重载改回 `true`：按缓存的物理连接器/headless 规格重新注册输出实体并恢复渲染；
     - IPC `outputs` 返回每块输出的 `enabled` 状态（或同步列出已禁用的连接器信息）。
- **验证**：
  - headless 双输出集成测试：禁用第二输出后窗口迁回第一输出、热重载改回 `true` 后恢复并可再次移窗与渲染；试图把唯一启用输出设为 `enabled = false` 被告警拦截；拔出（模拟移除）已禁用输出后清理缓存不泄露。

### C-17：`[ui]` 外观补齐（光标、loader 壁纸模式、通知超时、默认勿扰）

- **现状与问题**：
  - `crates/nekoland/src/bridge/cursor.rs:23` 硬编码 `CURSOR_LOGICAL_SIZE = 24.0`；
  - 壁纸在 `loader.rs` 写死按 `Cover` 裁成满屏纹理；
  - 通知气泡超时写死 5000 ms，默认勿扰不可配置。
- **要做什么**：
  1. 光标：解析有效光标尺寸为 `config.ui.cursor_size.or_else(env_xcursor_size).unwrap_or(24)`；`cursor.rs` 的默认 SDF 箭头尺寸读该值（缩放或尺寸变化时重建 `CursorTextureCache`）；xcursor 加载优先读 `config.ui.cursor_theme`（留空回退 `XCURSOR_THEME`）与有效尺寸。
  2. 壁纸（保持 `13 R-PERF-3` 不透明遮挡与模糊壁纸同步）：
     - 扩展 `LoaderRequest::LoadWallpaper` / `LoadBlurredWallpaper` 携带 `mode: WallpaperMode` 与 `background_rgb: [u8; 3]`（来自 `wallpaper_color`），并把两者纳入图像缓存键；
     - 在 `loader.rs` 解码合成满屏不透明 RGBA 纹理：`fill` 等比铺满裁切（现有默认）、`fit` 等比完整居中空白填 `wallpaper_color`、`center` 1:1 逻辑像素居中空白填 `wallpaper_color`；模糊壁纸基于同一合成结果生成，继续使用 `ui_opaque_surface_element`。
  3. 通知：shell 内 `NotificationHide` 计时器时长改为读 `config.0.ui.notification_timeout_ms`（为 `0` 时不 arm 自动隐藏 timer）；`Shell::new` 初始化勿扰态为 `config.ui.dnd`；`ConfigReloaded` 采用**差异覆盖**（仅 `next.ui.dnd != prev.ui.dnd` 时覆盖运行态，不打断控制中心已手动切换的勿扰开关）。
- **验证**：
  - `nekoland-shell` 单测：`notification_timeout_ms = 2000`、`notification_timeout_ms = 0`（永不自动隐藏）、`dnd` 启动生效及热重载差异覆盖；
  - headless 集成测试验证 `cursor_size = 48`、`wallpaper_mode = "fit"`（含 Launchpad 模糊背景）截图正确。

### C-18：全量门禁、热重载矩阵、唤醒复测与度量记录

- **要做什么**：
  1. 补齐综合热重载集成测试矩阵：覆盖 `output.enabled`、`input.pointer/touchpad.scroll_factor`、`input.touchscreen.mode`（差异覆盖）与 `touchpad_speed`、`virtual_pad`（尺寸/速度/差异覆盖关闭）、`bindings`（增量合并、单按 `Super` 解绑、拼错 keysym 拒载）、`env`、`window`、`ui`（`dnd` 差异覆盖、`wallpaper_mode`）、`power.volume_step/brightness_step`。
  2. 跑完整门禁：
     ```sh
     cargo fmt --check
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test --workspace
     ```
  3. 检查渲染截图（`target/test-artifacts/` 中大尺寸/矩形 VirtualPad、`wallpaper_mode = "fit"`、`corner_radius = 0` / `20`、`cursor_size = 48`）。
  4. 跑唤醒测试，确认所有新配置项生效后画面静止仍保持 0 次唤醒、无残留 timer（R-LOOP-1/2、R-CFG-1），核对 `shell_write_api` 白名单仍为 13、`UiActionMsg` 为 1、`fn(&mut World)` 为 0。
  5. 更新 `docs/metrics.md` 与 `docs/plan.md` §0。

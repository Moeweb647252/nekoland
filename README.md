# nekoland

基于 Smithay 和 bevy_ecs 的平板 Wayland 合成器。规格与实施计划见
[`docs/spec/`](docs/spec/README.md) 和 [`docs/plan.md`](docs/plan.md)。

## 当前进度

- **M0 完成**：calloop 主循环、headless 后端、单窗口舞台、IPC、输入注入、
  真实/手动时钟、golden 截图和唤醒测试。
- **M1 完成**：seatd/libseat、DRM/KMS、GBM/EGL、VBlank 重画、linux-dmabuf、
  libinput、触摸映射、VT 切换、输出热插拔和虚拟触摸屏。x86_64 与
  aarch64 构建均通过。
- **M2 完成**：Canvas / Single / Split / Overview、触点归属、边缘手势、弹簧动画、
  事务截止、分屏、旋转快照、layer-shell、popup/子对话框、焦点、后台 suspend、
  协议全局对象、快捷键和配置热重载。
- **M3 完成**：loader 线程、内置 UI 节点与绘制缓存、画布背景、多任务视图、
  壁纸/主题、OSD 和电源菜单框架。
- **M4 完成**：屏幕键盘三套布局、触摸输入、text-input-v3 / input-method-v2 /
  virtual-keyboard-v1、内置文本框、fcitx5 虚拟键盘 D-Bus 接口、候选栏和让出空间。
  已用真实 fcitx5 5.1.12 验证 `nihao` → 候选“你好” → 提交；GTK 4.18.6 的
  `Gtk.Entry` 收到最终文本“你好”。
- **M5 完成**：状态栏、快捷设置、Wi-Fi 密码、亮度/音量/OSD、电源状态机、
  ext-session-lock、自动旋转、会话环境和 autostart。已用真实 gtklock 4.0.0
  验证锁屏、屏幕键盘输入和锁屏程序崩溃后保持锁定。
- **M6 完成**：按需 xwayland-satellite、image-copy-capture、tablet-v2、
  多输出窗口迁移和通知服务。已用真实 xwayland-satellite 0.8.3 验证 xterm
  显示、触摸和退出后重新拉起；用上游 grim 1.5.0 验证截图。
- **D（真机适配）**：尚无硬件，未开始。winit 后端按 M0-11 的决定继续推迟。

本轮验收环境为 Debian 13 x86_64 虚拟机；`cargo test --workspace` 共 125 个
测试通过，x86_64 与 aarch64 构建均通过，aarch64 的 56 个纯逻辑测试在 qemu
下通过。详细证据和指标见
[`docs/metrics.md`](docs/metrics.md)。

## 构建

Debian 13 上需要：

```sh
sudo apt install build-essential pkg-config clang \
  libudev-dev libinput-dev libseat-dev libgbm-dev libegl-dev libgles-dev \
  libxkbcommon-dev libwayland-dev libdisplay-info-dev
```

```sh
cargo build
cargo test --workspace -- --test-threads=1
cargo clippy --workspace --all-targets -- -D warnings
```

发行版没有 `xwayland-satellite` 时，从源码构建它还需要
`libxcb-cursor-dev libxcb-randr0-dev libxcb-composite0-dev libxcb-res0-dev`。
从源码构建 grim 1.5+ 需要 `meson ninja` 和包含 `ext-image-copy-capture`
的 wayland-protocols。

headless 后端不需要 seat 或输入设备：

```sh
cargo run -- --backend headless --output 1280x800@60
```

tty 后端通过 seatd 获取 DRM 和输入设备；用户需要能访问
`/run/seatd.sock`（通常是 `video` 组），虚拟触摸屏还需要 `/dev/uinput`
权限（通常是 `input` 组）：

```sh
cargo run -- --backend tty
```

## IPC

合成器的 Wayland socket 名会写入 `WAYLAND_DISPLAY`；IPC socket 位于
`$XDG_RUNTIME_DIR/nekoland-$WAYLAND_DISPLAY.sock`。另开终端运行：

```sh
nekoland msg outputs
nekoland msg screenshot /tmp/nekoland.png
nekoland msg inject key tap a
nekoland msg inject touch down 0 100 100
nekoland msg inject touch up 0
```

headless 后端和 `--debug-ipc` 还提供 `clock advance`、手写笔、传感器和
`dump` 等调试命令，详见
[`docs/spec/10-config-ipc.md`](docs/spec/10-config-ipc.md)。

按需 XWayland 要求 satellite 支持 `--test-listenfd-support`。截图协议是
`ext-image-copy-capture`，需要 grim 1.5.0 或更新版本；Debian 13 仓库里的
grim 1.4.0 只支持 `zwlr-screencopy`，不能用于验收。

## 配置

配置文件默认位于 `$XDG_CONFIG_HOME/nekoland/config.toml`。文件不存在时使用
默认值；未知字段会报错。用下面的命令只校验配置：

```sh
nekoland validate-config [PATH]
```

fcitx5 中文输入、gtklock 锁屏和 xwayland-satellite 都是外部程序：fcitx5 由
`[[autostart]]` 启动，gtklock 配在 `[lock]`，satellite 配在 `[xwayland]`。
grim 不需要配置。autostart 在 XWayland 启动前不会拿到 `DISPLAY`，以免
fcitx5 的 X11 模块提前拉起 satellite。

gtklock 4.0.0 在 640×480 输出下会申请最小 653×480 的锁屏 buffer，导致尺寸
冲突；1280×800 已验证正常。这是 gtklock 的最小宽度限制。

授权为 GPL-3.0-only；打包的 Material Symbols 图标使用 Apache-2.0，见
[`LICENSES/`](LICENSES/)。

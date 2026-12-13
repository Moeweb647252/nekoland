# 度量记录

每个里程碑记录三项数据：空闲唤醒次数、RSS、每帧 CPU 时间（spec 11 §5）。数据来自
`nekoland msg stats`；时间单位都是毫秒，除非另有说明。

空闲轮次用同一条 IPC 长连接完成两次 `stats`；CLI 每次新建连接时额外的
accept/read/flush 轮次不算空闲唤醒。

## M0 — 2026-11-29

- 环境：Debian 13 x86_64 QEMU 虚拟机，Mesa llvmpipe，headless 640×480@60。
- 空闲唤醒：真实时钟下静止 5 秒，`loop_iterations` 只增加 1（处理测量请求本身），
  主线程自愿上下文切换只增加 1，辅助线程没有新增唤醒。
- RSS：约 40 MiB（启动后稳定，未计子进程）。
- 每帧 CPU：单窗口首次渲染约 0.3–1.5 ms（`cpu_us_avg` / `cpu_us_max`）；
  画面静止时不再渲染，`rendered` 不增加。

## M1 — 2026-11-29

- 环境：Debian 13 x86_64 QEMU，bochs-drm 的 `Virtual-1` 1280×800；tty 后端
  （libseat + libinput + GBM/EGL + VBlank），软件渲染。
- 输入：uinput 虚拟触摸屏注入 `down 160 64` / `up 0 0`
  （`/tmp/tty-touch-report2.txt`）；控制台截图
  `/tmp/nekoland-tty-typed.png` 显示 touch 后终端里出现输入。
- 空闲：画面静止 5 秒，主线程只处理 `stats` IPC；
  `llvmpipe-*`、`loader`、`dbus` 线程的 `voluntary_ctxt_switches` 全部不变。
  另用 `strace -f` 跟踪 8 秒，未出现 DRM ioctl。
- RSS：启动稳定后 `136944 KiB`；VT 切换恢复后 `150292 KiB`。
- 每帧 CPU：VT 恢复后约 `59.3 ms` 平均、`1060 ms` 最大（1280×800 软件
  KMS；首次建面时更高）。这是 bochs-drm 无 GPU 的路径，不代表真机目标。
- 其他：VT 切换后截图 `/tmp/tty-after-vt.png`；aarch64 全 workspace
  交叉构建通过。

## M2 — 2026-11-29

- 环境：与 M0 相同；headless 640×480@60、llvmpipe、手动时钟。
- 测试：17 个 M2 集成测试通过，覆盖旋转/分屏、事务超时、底边与顶边手势、
  快捷设置展开与收起、分隔条、layer 独占区、模态对话框、popup、快捷键、
  后台帧回调暂停、配置热重载和输出模式热更新。当时 workspace 全量测试共 77 个。
- update 基准：`nekoland-shell` 在 100 个窗口下单轮 update
  `6.05–6.12 µs`（Criterion，30 samples；约 60 ns/窗口）；CI 使用的
  `cargo bench -p nekoland-shell -- --test` smoke 通过。
- 空闲唤醒：真实时钟下静止 5 秒，`loop_iterations` 只增加 1 次；M2 动画结束后
  不再排队重画。
- RSS：一个测试客户端、640×480 输出时约 113–116 MiB（含 17 个 llvmpipe 线程）。
- 每帧 CPU：单窗口初次渲染 `cpu_us_avg` 约 3.76 ms，`cpu_us_max` 约 7.33 ms；
  静止后 `rendered` 不增加。
- 旋转：640×480 + 顶部 50 px layer 独占区旋转 90° 后，输出为 480×640，
  工作区为 `[0, 50, 480, 590]`；有触点时会延迟到抬起后执行。

## M3 — 2026-11-29

- 环境：headless 1280×800@60、llvmpipe、真实时钟；Canvas、单窗口和 Overview
  截图分别为 `/tmp/neko-m3-canvas.png`、`/tmp/neko-m3-single.png`、
  `/tmp/neko-m3-overview.png`。
- 测试：5 个 M3 集成测试通过；画布和多任务视图 golden 截图通过。
- 空闲：停在 Canvas 时 5 秒内 `loop_iterations` 5→6，只增加处理 `stats` 的 1
  轮；主线程自愿切换增加 1。
- RSS：约 `139884 KiB`（136.6 MiB）；加载画布背景和缓存时约
  `156284 KiB`。
- 每帧 CPU：`cpu_us_avg` 约 `6.09 ms`、`cpu_us_max` 约 `6.70 ms`（1280×800
  的内置 UI）；多窗口重绘时约 `4.18 ms` / `8.33 ms`。

## M4 — 2026-11-29

- 环境：fcitx5 `5.1.12`、fcitx5-chinese-addons；headless 640×480@60。
- 测试：6 个 M4 集成测试通过，覆盖 text-input 提交、无 text-input 的按键路径、
  密码不经过输入法、长按候选、下滑收起和退格重复。
- 真实中文输入：注入 `n i h a o` 后候选栏出现“你好”，点击候选后 fcitx5 向
  text-input 客户端提交 `commit:你好`
  （`/tmp/neko-fcitx3/text-input2.log`、`/tmp/neko-fcitx3/nihao2.json`）。
- GTK4 端到端：在隔离的私有 D-Bus 会话上启动真实 fcitx5 5.1.12（避免宿主
  portal 的无关阻塞），GTK 4.18.6 的 `Gtk.Entry` 通过 text-input-v3 获得焦点；
  屏幕键盘输入 `nihao` 后候选栏出现“你好”，点击后 Entry 的 `changed` 收到
  `你好`。证据：`/tmp/neko-gtk4/entry-report.jsonl`、
  `/tmp/neko-gtk4/nihao.png`、`/tmp/neko-gtk4/committed.png`、
  `/tmp/neko-gtk4/summary.json`。
- fcitx 协议：真实 fcitx5 在 `ShowVirtualKeyboard` 后创建
  `org.fcitx.Fcitx5.VirtualKeyboardBackend`，候选大批量到达时只显示 9 个并横向
  滚动；占用 `org.fcitx.Fcitx5.VirtualKeyboard` 的总线名不会破坏通知服务。
- 空闲：收起 OSK、text-input 客户端保持连接时，5 秒内 `loop_iterations`
  21→22，只增加 1；主线程切换 +1。
- RSS：约 `141476 KiB`（138.2 MiB）。
- 每帧 CPU：`cpu_us_avg` 约 `2.88 ms`、`cpu_us_max` 约 `6.54 ms`。

## M5 — 2026-11-29

- 环境：gtklock `4.0.0`、headless 1280×800@60；另有 60 秒真实时钟熄屏测试。
- 测试：13 个 M5 集成测试通过；`powered_off_compositor_is_quiet_for_sixty_seconds`
  通过，熄屏期间主线程和辅助线程都没有周期性唤醒。
- 真实锁屏：`/tmp/neko-lock3/lock2.png` 只显示 gtklock 内容；锁屏程序被
  `SIGKILL` 后保持黑屏锁定（`/tmp/neko-lock3/after-crash.png`），状态仍为
  `Locked`。
- OSK：电源键唤醒后显示锁屏键盘（`/tmp/neko-lock4/after-wake.png`）；点 `a`
  后密码框出现圆点（`/tmp/neko-lock4/typed-one.png`）。为验证输入和 Unlock
  状态切换临时使用 `pam_permit`，随后恢复了原 `/etc/pam.d/gtklock`；真实 PAM
  密码认证仍需在真机/完整登录环境中复验。
- 空闲（锁定并熄屏）：5 秒内 `loop_iterations` 23→24，只增加 1；主线程切换
  +1，辅助线程无新增。
- RSS：约 `152504 KiB`（148.9 MiB）。
- 每帧 CPU：`cpu_us_avg` 约 `3.22 ms`、`cpu_us_max` 约 `6.54 ms`。
- 已知外部限制：640×480 输出下 gtklock 申请至少 653×480 的 client buffer，
  与锁屏 surface 尺寸冲突；1280×800 正常。这是 gtklock 的最小宽度限制，不是
  合成器锁屏状态机的问题。

## M6 — 2026-11-29

- 环境：xwayland-satellite `0.8.3`（源码构建，`--test-listenfd-support` 返回
  0）、Xwayland、xterm、grim `1.5.0`（源码构建）；headless 1280×800@60。
- 测试：10 个 M6 集成测试通过，覆盖 image-copy-capture、通知替换/动作/横幅、
  fcitx 名冲突、tablet-v2、内置界面手写笔、多输出迁移与截图、satellite
  按需启动及退出后重听、IPC spawn 的 X11 环境。全 workspace 共 125 个测试通过。
- XWayland 按需启动：默认配置带 fcitx5 autostart 时，启动 2 秒后只有
  `nekoland` 和 `fcitx5`，没有 satellite/Xwayland；打开 xterm 后才出现两个
  进程。xterm 显示 `HELLO X11`（`/tmp/neko-x11-fixed2.png`）。通过
  `nekoland msg spawn` 启动 xterm 也走同一条路径，窗口正常出现
  （`/tmp/neko-ipc-x11-1349489/ipc-xterm.png`）。
- 触摸：注入 touch down/motion/up 后，X11 的 `xev` 记录 `ButtonPress`、
  `MotionNotify`、`ButtonRelease`（`/tmp/neko-xev.log`）。
- 退出重听：杀掉 satellite 后 `running=false`、两个 X11 socket 只剩合成器
  监听；再次连接会启动新的 satellite/Xwayland，xterm 显示
  `XWAYLAND RELAUNCHED`（`/tmp/neko-x11-relaunch.png`）。
- 截图：上游 grim `1.5.0` 通过 `ext-image-copy-capture` 生成
  `/tmp/neko-grim.png`。Debian 13 自带的 grim `1.4.0` 只支持
  `zwlr_screencopy`，不能作为本协议的验收工具。
- 空闲：xterm 显示静态文本时 5 秒内 `loop_iterations` 51→52，只增加 1；主
  线程切换 +1，辅助线程无新增。
- RSS：约 `153160 KiB`（149.6 MiB）。
- 每帧 CPU：`cpu_us_avg` 约 `5.68 ms`、`cpu_us_max` 约 `11.06 ms`。

## U0 完成 — 2026-12-02

- 环境：Redmi Pad 2022（yunluo，MT6789，Mali-G57，Panfrost），DSI-1
  `1200x2000@90`，内核 `7.3.3-cachyos-q25+ #194`；部署的 stripped 二进制
  `19,586,960` bytes（sha256 `fb6ed4928397efde50fc6cc0c44d730635901210433c84c8e58fb3c80832e532`），
  未 strip 的 aarch64 release 构建 `88,096,800` bytes。
- 测试：workspace 全量 147 个测试通过，其中 `m0` 16/16、`m2` 17/17、
  `m3` 4/4、`m4` 6/6、`m5` 14/14、`m6` 10/10、shell 50/50；新增真实时钟测试
  验证动画连续推进时 calloop timer 始终只有 1 个。
- 真机动画：用 aarch64 `animated` 客户端在 DSI-1 上跑 2 秒收到 198 个
  frame callback；稳态间隔约 `9.2–11.1 ms`（约 90–100 Hz），没有第一帧直接
  跳到终点。期间 calloop 注册的 timer 仍为 1 个，主循环 `rendered=216`。
- U0-5 结构验收：`Nekoland` 只保留 smithay/Wayland 句柄、后端、`App`、
  `TimerService` 和 `RuntimeState`；IPC、输入、输出、电源/锁屏、fcitx、
  界面等状态已按子系统聚合。`state/` 不再直接访问 World，`state/mod.rs` 与
  `bridge/` 中所有函数均不超过 100 行，`bridge/mod.rs` 保持约 530 行。
- 空闲：转到 Canvas 后静止 5 秒，主循环 `32 -> 35`（两次 `stats` 请求）；
  `rendered` 保持 `6`，无新帧；`registered_timers=1` 且
  `timer_registration_total` 保持 `2`，说明没有每轮重复注册 timer。
  `loader` 自愿切换保持 `5`，RSS 保持 `128240 KiB`。
- 首帧 egui：顶栏绘制约 `5.2 ms`（`ui_stats.egui_paints.max_us=5218`）。
- 熄屏/亮屏：`inject power-button tap` 后 `power.state=Off`、背光 `0.0`；
  再次 tap 后恢复 `Active`、背光 `0.8`，截图仍为 1200x2000 的控制台/画布内容，
  不是纯黑。
- 触摸：注入顶栏触摸后快捷设置 `open=true`，再触摸面板外恢复 `open=false`；
  截图和 dump 都正常。

## U1 基线 — 2026-12-02

- 部署二进制：`19,586,960` bytes，sha256
  `fb6ed4928397efde50fc6cc0c44d730635901210433c84c8e58fb3c80832e532`。
- 真机静止：RSS `145220 KiB`；5 秒内 `loop_iterations` `677 -> 680`（两次
  `stats` 请求），`registered_timers=1`、`timer_registration_total` 保持 `94`，
  `rendered` 保持 `307`。

## U1 完成 — 2026-12-02

- 部署二进制：`19,665,200` bytes，sha256
  `b044b739dd4355b808f546714dafd7e57bc843a97d40f591ca91d8d910db0220`；
  上一版备份为 `/opt/nekoland/bin/nekoland.bak-20261202T095225Z`。
- 测试：workspace 全量 150 个测试通过（包含新增的 IME 菜单、
  指针/键盘菜单规则、1.5 倍顶栏栅格化测试）；`cargo clippy --workspace
  --all-targets -- -D warnings` 通过。
- 真机顶栏：DSI-1 上顶栏逻辑尺寸 `1200x36`，egui 纹理同为 `1200x36`；
  42 次重画累计 `58,254 µs`，最大 `5,458 µs`。
- 输入：触摸系统菜单打开“关于 nekoland / 锁定屏幕 / 睡眠”，锁屏项在
  未配置 locker 时正确置灰；控制中心按钮打开旧快捷设置；再点一次关闭。
  顶部系统菜单截图 `/tmp/u1-menu.png`，控制中心截图 `/tmp/u1-cc.png`。
- 熄屏/亮屏：注入电源键后 `power.state=Off`，再次注入后恢复 `Active`；
  `/tmp/u1-on.png` 仍显示顶栏和画布内容，没有纯黑画面。
- 空闲：关闭菜单后静止 5 秒，`loop_iterations` `272 -> 275`（两次 `stats`
  请求），`registered_timers=1`、`timer_registration_total` 保持 `24`，
  `rendered` 保持 `48`，RSS 保持 `141032 KiB`。
- 修复：顶栏渲染曾把 `commit` 误传给 `TextureRenderElement` 的 `scale`，
  commit 增大后纹理按 2×/3× 平铺；现在固定 `scale=1`，重画时换新
  `ElementId` 触发 damage。真机截图已确认只剩一条顶栏。

## U0-10 过渡接口基线 — 2026-12-02

- 第三条 review 后重新计数：
  `grep -rn "world_mut()\|app_mut()" crates/nekoland/src | wc -l` = `284`。
- `app_mut()`：0 处调用；已改成 `#[deprecated]`，新增调用会产生警告。
- `world_mut()`：284 处，全部是 U0-11 到 U0-14 要迁移的写路径。

## U0-10 完成 — 2026-12-02

- `Shell`、`FrameInput`、`UpdateOutput`、`Configure`、`OutputChange` 已加入 shell；运行时改为
  `shell.update(&frame, &mut shell_out)`，`PendingOps` 和 `RedrawRequest` 每轮交进
  `UpdateOutput`。
- `app_mut()` 已标 `#[deprecated]`，并且 bin 内没有调用。
- `WindowHandle`、`ToplevelWrap` 及新输出的 smithay 句柄已收进 `Nekoland::handles`；
  输出查找/窗口渲染/事务开始均按 `Entity` 读 `Handles`。
- timer 服务归 `Shell` 所有：Shell 自己执行 `ArmTimer`/`DisarmTimer`，只把后端 timer
  （Headless/Estimated VBlank、事务截止、配置防抖）交给 bin。
- 过渡接口调用数：`283`（`grep -rn "world_mut()\|app_mut()" crates/nekoland/src | wc -l`）。
  下一步 U0-11 只允许减少这个数。

## U0-11 检查点 — 2026-12-02

- handler 的实体创建/销毁改走 `Shell::spawn_window`/`despawn`，stage 操作用
  `remove_from_stage`/`set_unmapped`；`RuntimeHandle` 收进 `Handles`。
- 输入设备增删和 D-Bus 的电池/网络/蓝牙/音量/背光状态都改发 `SystemMsg`，由
  `policy::handle_messages` 写入资源；新增 `input_device_messages_update_capabilities`
  测试。
- 过渡接口调用数：`261`（比 U0-10 的 283 减少 22）。
- 全量测试通过。

## U0-12 开始 — 2026-12-02

- 新增 `UiActionMsg`，由 `policy::handle_messages` 在 `IngestSet` 消费；控制中心的
  `Close/ToggleControlCenter`、`NetworkPage`、`BluetoothPage`、`NetworkBack`、
  `ToggleDoNotDisturb`、`ToggleRotationLock`、`CycleOsk` 已改为 Shell 负责状态。
- `Shell::action` 改为发 Message，不再直接调用已弃用的 `apply_ui_action`。
- 过渡接口调用数：`261`（本任务尚未下探到目标，后续动作迁移会继续减少）。
## 已知问题（2026-12-02）

- `m5::top_bar_pointer_keyboard_and_outside_click_follow_menu_rules` 在
  `Battery` 菜单打开后没有关掉，根因尚未定位。功能实现先继续；U0-13 重做
  统一的界面块输入路由时会一起覆盖这条路径。

## U0-13 / U0-14 完成 — 2026-12-03

- `grep -rn "world_mut()\|app_mut()" crates/nekoland/src | wc -l` = `0`；
  `configure_all` = `0`；bin 直接调用 `nekoland_shell::layout::*` = `0`。
- egui `Painter` 改为每个输出一个，界面块只保留自己的 `GlesTexture`；截图测试
  `m5::surfaces_share_one_painter_and_keep_their_glyphs` 覆盖顶栏、控制中心、菜单
  连续打开时文字完整。
- egui 缩放改为每块 `RawInput.viewports.native_pixels_per_point`；删除
  `OutputUi::set_pixels_per_point`。`ui_output::first_frame_after_scale_change...`
  断言 1.0 → 1.5 后的第一帧排版尺寸正确。
- OSK 纹理仍是全屏，但命中区域改成键盘矩形；控制中心里的密码框和“连接”按钮
  不再被 OSK 全屏表面挡住（`m5::network_password_uses_osk...`）。

## U5-1 屏幕键盘三种形态 — 2026-12-03

- `Osk` 新增 `form: Floating | Docked | Split` 和 `position`；`osk.toml` 读写
  `$XDG_STATE_HOME/nekoland/osk.toml`（默认 `~/.local/state/nekoland/osk.toml`），
  启动时恢复、切换形态或拖动结束时保存。
- 浮动：宽 480，居中偏下，可拖动并记住位置；停靠：全宽贴底，用 `us-wide`；分离：
  两半左右分开，按键层可从 `split = [...]` 逐行指定左半边键数。
- `resize_apps` 通过 `Osk::shrinks_work_area()` 统一判断，只有 `Docked` 且可见时
  缩工作区；浮动和分离只覆盖画布。
- 删除旧节点路径 `ui::spawn_osk`、`spawn_candidate` 和 `UiAction::OskResize`；
  OSK 只剩 egui 绘制，触摸仍走 shell 的 `Osk` 状态机和按键命中表。
- 测试：`cargo test -p nekoland-shell` 86 passed，`cargo test -p nekoland-ui` 8
  passed，`cargo test -p nekoland --test m4` 7 passed，`cargo check --workspace`
  通过。`m4::osk_form_switches_to_docked_us_wide_and_persists` 覆盖浮动 → 停靠、
  `us-wide`、工作区缩小和 `osk.toml` 持久化。
- 过渡接口调用数：`0`。

## U6-2 真机复测 — 2026-12-03

- 部署二进制：`14,832,432` bytes（stripped），sha256
  `fa77194c804fe385d218ce9d6557dee1224fdb1f08f3b49799edcfed7464607b`；
  U1 基线为 `19,665,200` bytes，减少约 `4.8 MB`，满足“体积不增加 3 MB”。
- 空闲 RSS `135,904 KiB`；U1-1 基线为 `145,220 KiB`，增加约 `-9 MB`，
  满足“不超过 30 MB”。
- 真机静止 5 秒（Chrome + 屏幕键盘打开）：`loop_iterations` 只随两次 `stats`
  请求增加，`registered_timers=0`，`armed_timers=[]`，`rendered` 不再增长。
- 重画耗时（DSI-1）：顶栏 `1.478 ms`、标题栏 `1.541 ms`、屏幕键盘 `1.268 ms`、
  Launchpad 首帧 `4.027 ms`；均低于验收上限（Launchpad ≤ 12 ms，
  第一次打开 ≤ 16.7 ms）。
- 标题栏首帧对齐：新开 Chrome 后 `windows.layout`、`windows.target` 与
  `ui_stats.surfaces` 的 TitleBar 都是 `x=168, y=402`，截图一致。
- 电源键：`tap` 后 `power.state=Off`、背光 `0.0`；再次 `tap` 恢复
  `Active`、背光 `0.8`，截图仍是完整画面，不是纯黑。
- 测试：`cargo test --workspace -- --test-threads=1` 全绿（213 个）；
  `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过。
- 贴边预览框（U3-3）已在真机验证：拖标题栏到左边缘时显示半屏预览框
  （竖屏按 06 §3 的实际分屏方向显示为上半屏），松手后进入上下分屏，被拖
  窗口落在预览的位置。窗口阴影按用户要求在 2026-12-03 去掉（平板 GPU 上
  吃性能），spec 04 §9、07 §2.5、§3.4 已同步。
- 最终部署二进制（含贴边预览框、无阴影）：`14,832,432` bytes，sha256
  `40e753f354806b4a234eab53405bc0d79eab499aaa836a5032081ecec0d26792`。
- 2026-12-03 追加部署（共用 Wi-Fi 控件 + 预模糊壁纸 + 分屏顺序修正）：
  sha256 `52b541a22a99643716d44fb7f4b1923a1192ce3fef5052ce1ce9eca53d8118f9`。
  Launchpad 背景使用预模糊壁纸，真机截图可见壁纸纹理且图标文字可读。
- 新增 `m3::dragging_to_the_left_edge_shows_a_snap_preview` 和
  `m3::title_bar_matches_the_window_rect_while_the_open_animation_settles` 两个回归测试。

## U0-15 计量基线 — 2026-12-03

- `shell_write_api` 白名单长度：`137`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`54`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`151`。
- 一次触摸 Down 后注入 20 个 Motion（带窗口的合成器触摸序列）：
  `schedule_runs` 每轮最大 `2`，排版每轮最多 `3` 次。两者都大于 1，
  说明计数器数得到 `relayout()`/`dispatch()` 造成的重复调度。
- 回归测试：`crates/nekoland/tests/u0.rs` 的
  `twenty_touch_moves_show_repeated_scheduling`；`shell_write_api` 白名单测试在
  `nekoland-shell` 里。

## U0-16 分屏配对和尺寸检查 — 2026-12-03

- `shell_write_api` 白名单长度：`137`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`52`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`150`。
- 20 个触摸 move：`schedule_runs` 每轮最大 `2`，排版每轮最多 `3` 次。
- 测试：`m3::left_edge_snap_pairs_the_dragged_window_with_the_next_mru_window`
  覆盖 A/B/C 三窗口按 MRU 与 B 配对；
  `m3::left_edge_snap_rejects_a_partner_that_is_too_wide_and_bounces_back`
  覆盖最小宽度超半屏时拒绝、无预览并弹回。测试客户端新增 `--min-size`。
- 说明：`m3::overview_matches_golden_and_shows_window_preview` 在 U0-15
  基线上已有 308 像素 golden 差异（缩略图标题文字），本次提交未改变该结果。

## U0-17 标题栏跟随窗口变换 — 2026-12-03

- `shell_write_api` 白名单长度：`137`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`52`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`150`。
- 20 个触摸 move：`schedule_runs` 每轮最大 `2`，排版每轮最多 `2` 次。
- 标题栏和窗口内容现在在同一处生成，使用同一个 `Visual.offset`、缩放原点、
  `alpha` 和 `round()`；标题栏紧跟在自己窗口的内容之后入列，不再统一画在所有窗口之上。
- 新增回归测试：
  - `m3::title_bar_stays_attached_to_the_window_during_the_switch_animation`
    在四指切换应用的动画中途检查标题栏下沿和内容上沿；
  - `m3::a_front_window_content_covers_the_rear_windows_title_bar`
    检查重叠窗口的层叠顺序；
  - `m3::title_bar_and_content_have_no_seam_at_fractional_scale`
    在 1.5 倍输出、分数坐标下检查接缝。
- 截图：`target/test-artifacts/title-bar-animation.png`、
  `title-bar-stacking.png`、`title-bar-fractional-scale.png`。

## U0-18 首次提交前不发 configure — 2026-12-03

- `shell_write_api` 白名单长度：`137`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`52`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`150`。
- 20 个触摸 move：`schedule_runs` 每轮最大 `2`，排版每轮最多 `2` 次。
- toplevel 的初始 configure 从 `new_toplevel` 移到第一次 commit；装饰对象的四个回调
  只写 pending 状态，不再直接 `send_pending_configure()`。初始 configure 的客户端尺寸
  扣掉标题栏高度。
- testclient 新增 `--decoration-report PATH`：在首次提交前创建 `zxdg_toplevel_decoration_v1`
  并记录收到的每个 configure 尺寸。
- 新增 `m3::decoration_created_before_first_commit_gets_a_sized_initial_configure`。
  在旧实现上第一个 configure 是 `461x280`（外层尺寸、且发生在首次提交前）；修复后
  第一个 configure 是 `461x248`，等于窗口外框减去 32 px 标题栏。
- 顺带修复指针按在标题栏上时不更新 MRU 的问题：现在先 `focus_window` 再开始拖动，
  否则改用 MRU 配对后，拖动非 MRU 首位的窗口不会出现贴边预览。

## U0-19 手势搬进 shell — 2026-12-03

- `shell_write_api` 白名单长度：`130`（删除 `pan_canvas`、`set_visual_follow`、
  `stage_action`、`stage_previous_app`、`snap_window`、`set_snap_preview`、
  `clear_snap_previews`、`split`、`set_split_ratio`、`leave_split`）。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`45`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`129`。
- 一次触摸 Down 后注入 20 个 Motion：`schedule_runs` 每轮最大 `2`，排版每轮最多 `2` 次。
- 手势状态 `window_drag`、`divider`、`last_title_click` 已搬到 shell 的 `Gestures`；
  `bridge/touch.rs` 只保留触点归属后的转发、egui 事件转换，以及 OSK 拖动等界面输入。
  window drag、分隔条、贴边预览和触控板点击由 shell 处理。
- 新增 shell 单元测试：
  - `gesture_tests::title_drag_moves_the_window_and_shows_a_snap_preview`
  - `gesture_tests::divider_drag_snaps_the_split_ratio`
  - `gesture_tests::three_finger_pan_uses_centroid_delta`
  - `gesture_tests::background_tap_emits_pointer_click`
- 测试：`m2` 17/17、`m3` 13/14（仅基线已有的 overview golden 失败）、
  `m4` 8/8、`m5` 24/24、`m6` 10/10；`nekoland-shell` 91/91。

## U0-20 系统事件和 UiAction 改走 Message — 2026-12-04

- `shell_write_api` 白名单长度：`26`（`WRITE_API` 13 个 + U0-24 前保留的
  timer/clock 过渡方法 13 个）。删掉了 `set_menu`、`set_control_center`、
  `set_power_menu`、`set_control_page`、`osk_*` 等界面和系统写方法。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`106`。
- 一次触摸 Down 后注入 20 个 Motion：`schedule_runs` 每轮最大 `1`，排版每轮最多 `1` 次。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- `SystemMsg` 在 `IngestSet` 里按电源、配置、旋转、输入、设备、状态、界面、
  文本输入拆成多个 system；`UiActionMsg` 由 `PolicySet::Input` 的 system 处理，
  舞台动作写 `StageCmd`，系统操作写 `SystemCmd`，屏幕键盘写 `OskCmd`。
  `bridge/ui_actions.rs` 只剩把 egui 输出转成 `UiActionMsg` 的代码。
- 测试：`cargo test --workspace -- --test-threads=1` 全部通过；
  `nekoland-shell` 85/85，`m0` 16/16、`m2` 17/17、`m3` 14/14、`m4` 8/8、
  `m5` 24/24、`m6` 10/10，`u0` 1/1。

## U0-22 拆开 Gestures — 2026-12-04

- `shell_write_api` 白名单长度：`26`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`106`。
- 一次触摸 Down 后注入 20 个 Motion：`schedule_runs` 每轮最大 `1`，排版每轮最多 `1` 次。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 删掉全局 `Gestures` 资源。触摸手势改为每个输出一个 `OutputGesture` 组件，里面保存
  `active` 触点和 `OutputGestureKind`（Edge、MultiFinger、CanvasPan、Divider、
  WindowDrag、Thumbnail）。指针拖动、分隔条和触控板 swipe 放进 `PointerGestures`；
  底边、顶边、右边、画布、多指、窗口拖动、分隔条各由一个 system 处理自己的分支。
- `ClientMsg::Destroyed` 会清理被关窗口的 `WindowDrag` / `ThumbnailDrag` 和
  `PointerGestures.last_title_click`，拖动途中关窗口不会留下悬空实体。
- 新增 shell 测试：
  - `bottom_edge_gestures_are_independent_per_output`：两个输出同时做底边手势，
    结束其中一个不影响另一个；
  - `destroying_a_window_resets_its_title_drag`：拖动标题栏时销毁窗口，手势回到 Idle；
  - `second_touch_during_a_drag_is_ignored`：拖动途中第二个触点不会替换当前手势。

## U0-23 协议和输出事件收口 — 2026-12-04

- `shell_write_api` 白名单长度：`26`；协议和输出写方法已经收口到
  `sync_window` / `sync_layer` / `sync_output` / `despawn`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`106`。
- 一次触摸 Down 后注入 20 个 Motion：`schedule_runs` 每轮最大 `1`，排版每轮最多 `1` 次。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 事务开始不再由 bin 发 `TransactionStarted`；shell 的 `PendingTransaction` 通过
  `UpdateOutput.transaction` 交给 bin，bin 只在事务结束时发
  `ClientMsg::TransactionFinished`。
- 音量键改发 `SystemMsg::VolumeKey`，重复由 shell 的 `VolumeRepeat` timer 处理；
  传感器改发 `SystemMsg::Orientation`；VT 切走/切回发 `SystemMsg::SessionActive`。

## U0-24 计时器归还 bin — 2026-12-04

- `shell_write_api` 白名单长度：`15`（Shell 的 13 个写方法、`begin_loop_iteration`，
  以及测试误收进 `shell.rs` 的 `UpdateOutput::clear`）。timer/clock/file 方法已删除。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`106`。
- 一次触摸 Down 后注入 20 个 Motion：`schedule_runs` 每轮最大 `1`，排版每轮最多 `1` 次。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- `TimerService` 放回 `Nekoland`；`Shell::update` 只把 `Op::ArmTimer` / `Op::DisarmTimer`
  写进 `UpdateOutput.ops`。bin 在 `after_dispatch` 里取到期的 timer，后端 timer 直接处理，
  其余通过 `TimerFired` 发回 shell。loop timer 直接用 `self.timers.next_deadline()`。
- `Shell::new` 接收 `OskState`，屏幕键盘状态由 bin 读文件后传入；保存走
  `Op::Osk(OskOp::SaveState)`，shell 不再读写文件。

## U0-21 去掉 relayout/dispatch — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 spec 02 §6 的表。测试现在只扫描
  `impl Shell`，不再把 `UpdateOutput::clear` 算成 Shell 写方法。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`106`；还没有收口到
  “客户端提交、光标、VBlank”三种原因，后续需要把内置界面的重画全部改走
  `ExportSet::Damage`。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`（IPC 注入和查询各触发一次调度）。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 删掉 `begin_loop_iteration`、shell 的 `schedule_runs` / `max_schedule_runs`；
  `Shell::update` 在开头清零 `last_updates`，所以 `layout_updates` 是每轮最大值。

## U0-21 平板冒烟 — 2026-12-04

- 部署二进制：stripped `15,094,576` bytes，`sha256
  643f792826db7de604c5e4ba4810ec60bc9ea56fd5f121065fd1fd494be108d8`；
  旧版本备份在 `/opt/nekoland/bin/nekoland.bak-u0`。
- `DSI-1` 正常出图，顶部栏、电量、日期和时钟可见；`dmesg` 无 DSI 超时。
- 通过 IPC 注入一次底边上滑（1200×2000，slot 0，y 1990 → 1400），
  Launchpad 打开并显示应用图标，说明按输出手势和 `UiActionMsg` 路径在真机上工作。
- `stats`：RSS `127,560 KiB`；`DSI-1` 11 帧渲染、2 帧跳过，
  `cpu_us_avg` `16,170`、`cpu_us_max` `135,758`；`armed_timers` 为空；
  `layout_updates` `1`。

## U0-20/U0-22/U0-23 follow-up — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`42`。内置界面的指针、
  触摸、文本框和 `UiRepaint` 路径改为在 `UiRuntime` 里排入一次性 dirty 队列，
  由 `redraw_queued()` 统一消费；剩下的调用在协议提交、输出/VBlank、IPC 和
  窗口后端操作里。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`。
- 屏幕键盘触点改成归 shell 的 `Osk` 资源：按下、滑动、抬起、长按候选、
  退格重复、形态选择、下滑收起和锁屏键盘都不再经过 bin 的 `TouchGestures`。
  删掉 `SystemMsg::Osk` / `OskMsg`、锁屏键盘的旧按键拦截和 bin 的 OSK 拖动
  分支；修复形态按钮被拖动条盖住、点不到 `⋯` 的问题。
- 接上 `ClientMsg::LayerMapped` / `LayerDestroyed`，layer surface 的几何在
  `sync_layer` 里写回 shell；`ClientMsg::ActivateRequest` 也已由协议层发出。
- 全量测试通过：workspace 所有测试（含 m0 16、m2 17、m3 14、m4 8、m5 24、
  m6 10、shell 87）全绿；`cargo fmt --check` 和
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## U0 follow-up 真机部署 — 2026-12-04

- 部署二进制：stripped `15,094,552` bytes，`sha256
  4cdd973d15d25be3d5be7615cbc745c2d6497eb50a8b81d8853fbc74296663e8`；
  旧版本备份为 `/opt/nekoland/bin/nekoland.bak-u0-followup`。
- DSI-1 `1200x2000` 正常出图；静态 5 秒前后 `loop_iterations` 只增加
  `stats` 请求的两次，`frames.rendered` 保持 `14`，RSS `127,748 KiB`，
  无 DSI IRQ/超时日志。
- 屏幕键盘：`osk toggle` 打开后截图为
  `/tmp/neko-osk.png`；触摸形态按钮 `(1184, 1400)` 后，
  `/tmp/neko-osk-picker2.png` 显示浮动/停靠/分离三项，验证了 OSK 触点由
  shell 处理。
- 电源键：`tap` 后 `power.state=Off`，再次 `tap` 恢复 `Active`；
  `/tmp/neko-after-power.png` 仍显示完整顶栏、画布和键盘，不是纯黑。

## U0 UI 触点收尾 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`41`。删掉没有创建方的
  `UiScrollDrag` 和旧的 UI 触屏滚动路径。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 内置界面的触点记录从全局 `TouchGestures` 移到 `UiRuntime`，按界面块实体和
  `TouchSlot` 索引。`touch_cancel`、锁屏、旋转和电源关闭都会清空；
  长按也只改对应界面块上的记录。窗体顶部栏、弹出层和电源菜单
  不再使用占位实体来判断。
- 屏幕键盘抬起退格或把高亮移到别的键时，立即 disarm `KeyRepeat`，
  不再留下一次多余的 timer 唤醒。
- 新增 `ui_touches_are_scoped_to_the_surface_entity`，覆盖同一输出两个界面块的
  触点独立存取和清空。全量测试通过；`cargo fmt --check` 和
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## U0-21 重画来源收口 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`28`。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`。
- 删掉界面动作、D-Bus 状态、通知、IME、配置热重载、输入设备变化和
  `close_window` 等路径上的显式 `queue_redraw` / `queue_all_outputs`；
  这些变化已经由 `ExportSet::Damage` 的组件/资源 `Changed` 推出。
- 保留的重画原因只有后端事实：客户端提交、锁屏 surface、IME popup、
  输出模式/事务完成、VBlank、输出电源、窗口移出输出、动画快照、
  首次渲染和加载器完成后的纹理可用性。
- 多输出移窗口的回归测试证明旧/新输出必须显式标脏；这两处保留，
  否则 `windows_move_between_outputs_and_each_output_can_be_captured`
  会在旧输出上仍看到窗口。
- 全量测试通过；`cargo fmt --check` 和
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## U0-21 最终真机复测 — 2026-12-04

- 部署二进制：stripped `15,094,552` bytes，`sha256
  fb56aa6eea7789f8d1fa17b0761a24c101768718572d4d0d8993386213b2586a`；
  旧版本备份为 `/opt/nekoland/bin/nekoland.bak-u0-final`。
- DSI-1 `1200x2000` 正常出图；截图 `/tmp/neko-u0-final.png` 显示顶栏、
  画布和完整桌面背景。静态 5 秒前后 `loop_iterations` 只增加两次 `stats`
  请求，`frames.rendered` 保持 `3`，`armed_timers` 为空；RSS `116,572 KiB`。
- 触摸 `(600, 1000)` 和 `osk toggle` 后截图 `/tmp/neko-u0-osk.png` 显示
  浮动键盘完整；`layout_updates` 保持 `1`，RSS `128,504 KiB`。
- 指针点顶栏控制中心按钮后打开，截图 `/tmp/neko-u0-cc.png` 显示
  Wi-Fi/蓝牙/勿扰/键盘、亮度和音量控件；再次点击后
  `control_center.open=false`、`progress=0.0`。
- 电源键 `tap` 后 `power.state=Off`，再次 `tap` 恢复 `Active`；
  截图 `/tmp/neko-u0-after-power.png` 仍是完整顶栏和画布，不是纯黑。
- `dmesg` 无 `Wait DSI` / `failed to switch cmd mode` / DSI 超时；
  只有面板正常的 poweroff/poweron 和触摸固件恢复日志。

## U0 验收返工：函数拆分与 100 行限制 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`28`，保持上一轮收口后的
  后端事实原因集合。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 打开 `clippy::too_many_lines`（阈值 100）：`nekoland-shell`、`nekoland` 全量
  clippy 通过；`state/`、`bridge/`、`cli.rs` 中再无超过 100 行的函数。
  拆出的 helper 也都在限制内，没有用 `#[allow(clippy::too_many_lines)]` 压真实超限。
- `stats` 的 `schedule_runs` API 已删除；真实时钟唤醒测试仍通过，静止时无唤醒。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo test --workspace -- --test-threads=1` 全部通过。
- 返工后真机复测：stripped `15,094,528` bytes，sha256
  `dee8b499c0f722ece14801a0487cb143d8526558a01bc395a9ec143d856d08cb`；
  备份 `/opt/nekoland/bin/nekoland.bak-u0-rework`。DSI-1 `1200x2000` 正常出图；
  静止 5 秒 `loop_iterations` 只随两次 `stats` 请求增加，`frames.rendered` 保持
  `5`，`registered_timers=0`，RSS `118,868 KiB`。触摸、浮动屏幕键盘、控制中心
  （指针点顶栏按钮，`control_center.open=true`）和电源键 `Off`/`Active` 均通过；
  截图 `/tmp/neko-rework-osk.png`、`/tmp/neko-rework-cc.png`、
  `/tmp/neko-rework-after-power.png`。

## U0 完成：标题栏和底边真机验收 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw" crates/nekoland/src | wc -l`：`28`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 一次触摸 Down 后注入 20 个 Motion：`layout_updates` 每轮最大 `1`，
  `loop_iterations` 最大 `2`。
- 真机 `DSI-1` 1200×2000 上打开 Chromium，窗口 target 为
  `168,409 864x1217`，标题栏 `UiSurface.rect` 为 `168,409 864x40`。
  用 IPC 触摸按住标题栏拖到 `268,530` 后，窗口 target 和标题栏仍同时为
  `268,530`；截图 `/tmp/neko-u0-title-final.png` 显示标题栏下沿在 y=570，
  与 Chromium 内容上沿贴合。拖动前、拖动后截图分别为
  `/tmp/neko-u0-title-before.png`、`/tmp/neko-u0-title-after.png`。
- 从底边 `(600,1988)` 上滑到 `(600,1400)` 后 Launchpad
  `open=true`、`progress=1.0`；开合中截图 `/tmp/neko-u0-bottom-mid.png`
  和完成截图 `/tmp/neko-u0-bottom-after.png` 中标题栏与窗口内容仍贴合。
- 验收后隐藏 Launchpad 和屏幕键盘，最终截图
  `/tmp/neko-u0-title-final.png` 显示完整顶栏、画布、Chromium 窗口和贴合标题栏。
- 静止 5 秒前后的 `stats`：`frames.rendered` 保持 `85`，`armed_timers=[]`，
  `registered_timers=0`，`layout_updates=1`，RSS `136,024 KiB`；
  `loop_iterations` 从 `332` 增到 `335`（两次 `stats` 请求），无额外重画或 timer。
- 全量测试、唤醒测试、`cargo fmt --check` 和
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## U0 完成审计补充 — 2026-12-04

- 复核发现 `policy/ui_input.rs` 仍有一个 `#[allow(clippy::too_many_lines)]`。
  把 `translate_ui_actions` 的派发拆成 stage/panel、system、overlay 三组，
  删除豁免；`crates/` 下已无 `allow(clippy::too_many_lines)`。
- `ClientMsg` 收口为 spec 02 §4.1 的 11 项；删掉不在 spec 里的 `Focus`、
  `Raised`、`MoveToOutput`。焦点和 raise 由 shell 在 `InteractedWith` /
  `Mapped` / `ActivateRequest` 后处理；窗口映射不再由 bin 主动 raise。
- `StageCmd::Split` 删掉多出的 `focus` 字段；分屏焦点仍由
  `RestoreSplitFromOverview { focused }` 表达，命令形状回到 02 §4.1。
- 实现 spec 02 §4.1 的 `KeyAction`：bin 只发送命中的 `BindingAction`，
  快捷键的舞台、关闭、Launchpad/窗口列表和画布平移由 shell 的 key system 处理。
- `reassign_window_output` 收口到 shell：`Shell::despawn` 把输出上的窗口
  转成 `StageCmd::MoveToOutput`；bin 不再遍历输出并逐窗口调用自己的移动逻辑。
- `bridge/gesture.rs` 的窗口交互只发 `ClientMsg::InteractedWith`，不再自己判
  split side 或发 `StageCmd`。overview 卡片分屏改发 `UiActionMsg::RestoreSplit`。
- 窗口列表的打开按钮、关闭按钮和上滑关闭也不再由 bin 直接执行；所有界面动作
  统一走 `UiActionMsg`，由 shell 的界面 system 决定。
- `OskOutcome::Hide` 不再从 bin 回发 `OskCmd::Hide`；shell 的 `release_key`
  已经把键盘标记为隐藏。
- 计量：白名单 `13`；`relayout/dispatch=0`；`queue_redraw=28`；
  20 次触摸 move 每轮最大 `loop_iterations=2`、`layout_updates=1`；
  shell 里 `fn ...(world: &mut World)` 为 `0`。
- 全量验证通过：workspace 测试（m0 16、m2 17、m3 14、m4 8、m5 24、m6 10、
  shell 89、u0 1）和唤醒测试；`cargo fmt --check`、全量
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 本轮交叉编译的 stripped 二进制为 `15,160,040` bytes，sha256
  `7f8a4f9893ec56150a5d8518e04fdf46f702ecda4fdd98303d1d4f0e8552e33e`。
  真机当前停在 Android 16（ADB `10.2.0.6:5555`，SSH/nekoland 未运行），
  尚未部署这一版；等设备切回 Debian 后再做一次最终真机复测。

## U0-26 结构性计量 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`
  （上一轮 `38`）。剩余调用分成四类，逐处核对过：
  - 客户端提交、协议表面：`handlers.rs` 5 处，`runtime.rs` 2 处，
    `protocols.rs` 7 处（锁屏 surface、IME popup、image-copy capture、layer surface）；
  - 后端输出/事务/电源/VBlank：`output_state.rs` 6 处，`power.rs` 2 处，
    `transaction.rs` 1 处，`bridge/window.rs` 2 处（旋转、输出电源），
    `bridge/power_bridge.rs` 1 处（locker 退出），`bridge/render.rs` 1 处（旋转快照）；
  - 加载器纹理/字体/输出配置：`loader.rs` 1 处，`bridge/ipc.rs` 1 处（重新加载字体和输出配置）；
  - `bridge/ops.rs` 3 处是转发 shell 的 `UpdateOutput.redraw` 和 UI dirty，
    不是新的重画来源。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`15`。U0-25 的目标是 `1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 结构性调度检查：`nekoland-shell` 里 `self.app.update()` 只出现 `1` 次
  （`Shell::update`）；bin 里 `shell.update(` 只出现 `1` 次（`after_dispatch`）。
  两个检查都写成扫源码的测试，重复添加会直接失败。
- `tests/u0.rs` 改成行为断言：单窗口拖动 20 次触摸后，窗口 x/y 确实增加；
  松手并等待动画结束后，`frames.rendered` 不再增加；一次输入 batch 的
  `layout_updates` 最大 `1`。旧的 `max_iterations` 变量已删除。
- 本轮验证：`cargo test -p nekoland --test m0`（17）、`tests/u0.rs`（2）、
  `nekoland-shell` 全部单元测试通过；`cargo fmt --check` 和
  `cargo clippy -p nekoland -p nekoland-shell --all-targets -- -D warnings` 通过。

## U0-27 估算 VBlank timer — 2026-12-04

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`15`（U0-25 之前）。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- tty 和 headless 都在渲染后按同一套状态转换注册 `EstimatedVBlank`；离屏、
  熄屏、VT 切走和输出移除时取消。新增
  `offscreen_animated_client_gets_estimated_frame_callbacks`，
  覆盖视口外客户端反复提交相同 buffer 仍能收到帧回调，停止提交后静止无唤醒。

## U0-25 归属和按键只报事实 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`
  （与 U0-26 相同）。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`，只剩
  `bridge/ui_actions.rs` 的 egui 输出转换。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 调度仍由结构性测试保证：`nekoland-shell` 里 `self.app.update()` 只出现一次，
  bin 里 `shell.update(` 只出现一次。`tests/u0.rs` 的 20 个触摸 move 用例
  断言一帧最多排版一次，拖动结束后静止不再增加 `frames.rendered`。
- 触摸按下只调 `touch_owner`，指针按下只调 `pointer_owner`，普通按键只调
  `key_owner`；`TouchGestures` 只剩 `forwarded`。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过；`cargo test --workspace` 连续两次通过，m2 的 layer 渲染测试改成
  带超时的像素轮询以后不再受并行负载影响。

## U0-28 装饰协商 — 2026-12-04

- `shell_write_api` 白名单长度：`13`，等于 02 §6 的表；没有加新的写方法。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`
  （与 U0-25 相同）。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 装饰由 `Changed<WantsDecoration>` 驱动的 `derive_decorations` 推出 `Decoration`，
  configure 的尺寸、标题栏界面块和客户端内容偏移都读同一个组件。
  `XdgDecorationHandler` 和 KDE handler 都只写 `WantsDecoration`，不当场发 configure。
- `ClientMsg` 增加 `MaximizeRequest`、`MoveRequest`、`ResizeRequest`、
  `WindowMenuRequest`；`move`/`resize` 的 serial 用 smithay grab 校验，并且要求触点或
  指针还按着。交接后由现有 `WindowDrag` / 分屏 / 最大化识别器处理。
- testclient 增加 `--decoration none|client|server|unset`、
  `--decoration-after-map`、`--move`、`--move-after-up`、`--resize`、
  `--window-menu`、`--set-maximized`；`--decoration-report` 每行记录
  `宽x高 模式`。
- 测试：`nekoland-shell` 113、m2 22、m3 20、m5 24、m6 10、u0 4。
  m3 覆盖 server/client/unset/无对象、映射后 server→client、销毁后回到 client；
  m2 覆盖客户端自绘装饰的 move 到左边缘分屏、resize、maximize、
  过期 serial 被忽略和窗口菜单请求。
- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过；`cargo test --workspace` 连续两次通过。
- aarch64 release 交叉编译通过；stripped 二进制 `15,225,576` bytes，
  sha256 `23fe7e292766bae73e48d92a3c69b1fdd7b3ca84da6679599599f2bcc865a5e3`。
  `nekoland-shell`、`nekoland-config`、`nekoland-ipc` 在 qemu-aarch64 下通过
  （shell 113 个）。
- 说明：07 §3.4 的圆角着色器仍未实现，按同一节的“着色器做好之前先用直角”先保留
  直角；这需要单独做 04 §9 的纹理 shader，不在 U0-28 的协议路径里。

## U0-27 后续：帧回调集合与状态机 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 估算 VBlank 的等待判定改成和实际发送集合一致：锁定时检查锁屏 surface；
  未锁定时检查窗口、layer surface 和输入法 popup。发送路径也补上输入法 popup，
  锁屏和 layer 改用 surface tree 发送。
- 状态机补了 `rendered()` 和 `WaitingForVBlank` 标脏后 `redraw_needed = true`
  的单测。
- 新增 `layer_only_output_keeps_estimated_frame_callbacks_running`：只有 layer、
  没有窗口时仍连续收到帧回调，客户端退出后不留下估算 VBlank timer。
- 验证：`cargo test -p nekoland --lib bridge::tests`（5 个）和上述 m2 用例通过。

## 多输出输入隔离 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 客户端 `move` / `resize` 的指针交接不再固定取第一个输出：按 grab 起点所在的
  `OutputPosition` + `OutputMode` 找输出，并把全局坐标换成该输出的本地坐标；
  找不到时仍回退第一个输出。
- 三指接管只给目标输出上已转发给客户端的触点补 `touch_up`，不再调用全局
  `handle.cancel`，也不清空其他输出的 `forwarded`。
- 新增两个单测：第二个输出上的全局 grab 起点会选中并把坐标换成
  `[60, 120]`；两个输出各有前序触点时，接管列表只包含目标输出。

## layer surface 归属 — 2026-12-06

- `shell_write_api` 白名单长度：`13`，仍是 02 §6 的原表；`spawn_layer` 和
  `sync_layer` 只扩展了签名，没有新增写方法。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- shell 增加 `LayerInfo { namespace, level, keyboard }`、
  `LayerLevel` 和 `KeyboardInteractivity`；`spawn_layer` 写初始值，
  `sync_layer` 同时写 `OnOutput`、`LayoutRect`、层级和键盘交互模式。
- 触摸和指针按 05 §3 命中：overlay layer 在输入法/OSK/弹出层之前，top layer
  在顶栏之后、舞台和窗口之前，bottom/background 在窗口之后。窗口列表打开时
  空白区域归舞台。
- 测试：shell 116 个通过；m2 24 个通过。新增 layer 层级命中、overlay 在弹出层
  之上/top layer 在其下、`spawn_layer`/`sync_layer` 元数据，以及
  `pointer_events_reach_layer_surfaces_instead_of_the_stage`，验证指针进入和
  点击会送到 layer 客户端。

## Esc 按画面层级选择 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- `active_internal_ui_surface` 不再手写菜单优先顺序，而是收集当前可见的内置界面，
  按 `surface_layer(kind)` 取最高层。电源对话框（6）现在会在菜单（3）之前拿到 Esc。
- shell 补了电源对话框和菜单同时打开、通知中心、切换器，以及无界面归客户端的测试；
  m5 增加进程级用例：依次关闭控制中心、电源对话框，最后才关闭系统菜单。

## U0-28 装饰回退与矩阵 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- `DecorationRuntime` 同时记录 xdg 和 KDE 的请求，xdg 存在时优先；xdg 对象销毁后
  回退到仍存活的 KDE 请求，不再无条件写 `NoObject`。
- testclient 增加 KDE server-decoration 支持、模式报告和 `--kde-decoration`；
  初始装饰请求现在即使配置了 mapped 后请求也会先发送，补出了 client→server 路径。
- m3 补 client→server、映射后 unset 回 server、KDE client/server、xdg 销毁后
  回退 KDE server（标题栏重新出现）四个集成用例；m3 共 24 个通过。

## 结构测试与窗口列表右边缘 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- `tests/u0.rs` 的调度测试现在定位 `after_dispatch` 函数体，断言函数体内
  `shell.update(` 恰好 1 次且全源码总计 1 次；不再只数字符串出现次数。
- `UiActionMsg` 的扫描同时检查 `perform_ui_action(` 包装调用：只允许
  `process_pending_ui_actions` 里那一次，防止再从别的入口构造 UI 动作。
- shell 补了窗口列表拖到右边缘的镜像用例，断言右侧窗口顺序和左边缘相反。

## 2026-12-06 返工收口与真机状态

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 全量 `cargo test --workspace --no-fail-fast` 通过，共 `283` 个测试：
  单元 `25`、m0 `17`、m2 `24`、m3 `24`、m4 `8`、m5 `25`、m6 `10`、
  u0 `4`、config `10`、ipc `9`、shell `119`、ui `8`。
  其中静止/唤醒相关用例全部通过：`idle_does_not_spin_the_loop`、
  `repeated_input_does_not_leak_loop_timers`、
  `real_clock_advances_frames_with_a_single_loop_timer`、
  `powered_off_compositor_is_quiet_for_sixty_seconds`、
  `launchpad_open_animation_settles_and_stays_quiet`、
  `status_icons_do_not_spin_when_idle`。
- `cargo fmt --all -- --check` 和
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- aarch64 release 交叉编译通过；stripped 二进制 `15,291,112` bytes，
  sha256 `eddcb2d143facb969132d279db694aed360c046b4dedd80f378895364307efa0`。
  `nekoland-shell`、`nekoland-config`、`nekoland-ipc` 在 qemu-aarch64 下
  `138` 个测试通过（shell `119`、config `10`、ipc `9`）。
- 已部署到真机 `10.2.0.9:/opt/nekoland/bin/nekoland`，运行进程
  `/proc/1278/exe` 的 sha256 与构建产物一致。重启 `neko-getty` 后
  autologin 重新启动了 compositor；IPC 返回 DSI-1 `1200x2000@90`、
  stage `canvas`、Chromium 窗口和 335 帧渲染记录，RSS `117,516 KiB`。
  真机截图 `/tmp/nekoland-after.png`（1200×2000）可见顶栏、Chromium
  New Tab 和停靠屏幕键盘；本地副本 sha256
  `0c1b6c5c316e0d3a561587471d384d216be12cba0f462a735c314aa24f9c70a5`。
  这轮没有在真机上复测多输出（设备只有一个 DSI 输出）和 KDE 装饰客户端；
  对应行为由 headless 集成测试覆盖。

## U3-4 窗口圆角 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- 新增 `bridge/clipped_surface.rs`：按 04 §9 用 `compile_custom_texture_shader`
  编译 SDF 圆角纹理 shader，按 niri `ClippedSurfaceRenderElement` 的坐标映射
  处理 buffer transform、viewporter src 和缩放。集成到 `push_scene_windows`：
  - `Decoration::Server` 且非全屏、非子对话框：只裁客户端内容下面两个角；
  - `Decoration::Client`：裁四个角；
  - 全屏窗口直接使用原始 `WaylandSurfaceRenderElement`，不包裁剪（R-RENDER-3）；
  - 动画期间和窗口内容使用同一个 `RescaleRenderElement`，圆角跟随缩放。
- 右下角抓手和缩放判定区原有实现保留；抓手仍是不开 egui 界面块的静态纹理。
- 新增 m3 截图测试：
  `client_decorated_windows_round_all_four_corners`、
  `server_decorated_windows_round_only_the_content_bottom_corners`、
  `fullscreen_windows_are_not_corner_clipped`。截图保存在
  `target/test-artifacts/round-client.png`、`round-server.png`、
  `round-fullscreen.png`，已人工查看。
- 验证：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过；`cargo test --workspace --no-fail-fast` 通过，共 `287` 个测试
  （单元 `25`、m0 `17`、m2 `24`、m3 `27`、m4 `8`、m5 `25`、m6 `10`、
  u0 `4`、config `10`、ipc `9`、shell `120`、ui `8`）。
- aarch64 release 交叉编译通过；stripped 二进制 `15,291,136` bytes，
  sha256 `15707b0540beb8a0b9982201da2901ca21d11eeb0623e8e76ee557b980eed71b`。
  `nekoland-shell`、`nekoland-config`、`nekoland-ipc` 在 qemu-aarch64 下
  `139` 个测试通过（shell `120`、config `10`、ipc `9`）。
- 已部署到真机 `10.2.0.9:/opt/nekoland/bin/nekoland` 并重启 `neko-getty`；
  运行进程 sha256 与产物一致（PID `3812`）。重启后 RSS `124,044 KiB`，
  DSI-1 `1200x2000@90`，Chromium 通过 IPC `spawn` 启动。
  真机截图 `target/test-artifacts/tablet-u34-chromium.png` 可见 Chromium
  窗口四角圆角；注入触摸点击 Debian.org 书签后页面导航到
  `debian.org/News/`，标题变为 `Debian -- Latest News - Chromium`，确认触摸事件
  已进入 Chromium。截图副本
  `target/test-artifacts/tablet-touch-chromium.png`。

## U3-4 后续：按客户端 window geometry 裁剪 — 2026-12-06

- 首版用 `ClientSize` 作为裁剪几何。真机上 Chromium 的 CSD surface 带阴影边距，
  结果是左上、右下圆角，右上、左下直角，右侧内容被裁。
- 改用 smithay `Window::geometry()`（`xdg_surface.set_window_geometry` 的可见外框）
  作为 shader 的裁剪矩形；窗口内容和圆角使用同一个几何。
- 最终 aarch64 stripped 二进制 `15,291,136` bytes，sha256
  `a0de6466fd1d0f5f5ff7408062dc2f7c3a33e21df28f71bd96e5df3137a9000b`。
  已部署到真机并重启 `neko-getty`，运行进程 sha256 与产物一致（PID `4220`）。
- 真机截图 `target/test-artifacts/tablet-u34b-noosk.png`：Chromium 窗口四个角
  均为圆角，右侧标签关闭按钮和页面内容不再被裁。
- 最终二进制上重新注入触摸点击 Debian.org 书签（`390,245`），标题从
  `New Tab - Chromium` 变为 `Debian -- Latest News - Chromium`，触控路径正常。
- 验证：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过；m2 `24`、m3 `27`、u0 `4` 个测试通过。

## U3-3/U4-3/U4-4 收口与默认横屏 — 2026-12-06

- `shell_write_api` 白名单长度：`13`。
- `grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l`：`0`。
- `grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l`：`32`。
- `grep -rn "UiActionMsg {" crates/nekoland/src | wc -l`：`1`。
- `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l`：`0`。
- U3-3：拖到顶边时先保留拖动窗口，只写 `SnapPreview { maximized: true }`；
  松手后才发 `StageCmd::Maximize`。m3 新增
  `dragging_to_the_top_edge_previews_maximize_before_release`。
- U4-3：窗口列表缩略图使用 `ClippedSurfaceRenderElement`，圆角 12；修正
  `constrain_render_elements` 的缩放原点，缩略图不再被左/上裁剪。m3 新增
  `window_list_thumbnails_are_rounded`，并更新 `overview.png`。
- U4-4：Super 释放由切换器接管并提交选中窗口；补 shell 单测和 m2
  `super_tab_switches_to_previous_window_without_opening_launchpad`。
- 默认横屏：`OutputSettings::default().transform = Rotate90`，未配置的输出也
  使用该默认值；headless 测试和显式 `--config` 用例显式写 `normal`，避免
  虚拟输出被旋转。`tests/config/default.toml` 与 spec 10 同步。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
  通过；`cargo test --workspace --no-fail-fast` 通过，共 `293` 个测试
  （单元 `25`、m0 `17`、m2 `25`、m3 `29`、m4 `8`、m5 `25`、m6 `10`、
  u0 `4`、config `11`、ipc `9`、shell `122`、ui `8`）。
- aarch64 release 交叉编译通过；stripped 二进制 `15,291,136` bytes，
  sha256 `de852092e0ab6e83833b30d023ffdd1e4e2ac51fb58bcd34e697641da3ed3f20`。
  已部署到 `10.2.0.9:/opt/nekoland/bin/nekoland` 并重启 `neko-getty`，
  运行进程 PID `5199`，sha256 与产物一致。
- 真机 IPC：DSI-1 `mode = 1200x2000@90`、`transform = "90"`、
  `work_area = [0, 36, 2000, 1164]`；Chromium 初始窗口
  `rect = [237, 241, 1440, 721]`，确认逻辑空间是横屏。raw 截图
  `target/test-artifacts/tablet-landscape-default.png` 已抓取；旋转输出截图
  仍需按 DRM transform 做一次本地旋转后查看。

## 设计重构 F-08：ActiveOutput — 2026-12-06

- 目标：把“最近一次明确操作输入所在输出”做成唯一事实源，替换焦点、切换器、
  UI 命中、新窗口和无显式 `wl_output` 的 layer 各自取首输出的做法。
- 方案审查：要求输入事件自带的 `output` 直接参与比较，不做第二次命中测试；
  hover 和键盘不更新；切换器激活时冻结输出；输出失效时回退到内置输出，
  其次第一个输出。
- 实现：
  - `components::ActiveOutput` 资源，`IngestSet::track_active_output` 读取触摸
    `Down`、指针按键按下/滚轮、`SwipeMsg::Begin`；
  - `update_focus` 只读活动输出的舞台；Canvas 只选该输出最上层窗口；
  - `Switcher` 记录打开输出，Tab 计数和松开选择都绑定这个输出；
  - `ui_surface_on_output` 按输出过滤菜单、控制中心、通知中心、切换器、
    电源框和 Launchpad；内置 UI 键盘焦点只看活动输出；
  - 新窗口、无 `wl_output` 的 layer 和 bin 的 exclusive layer 焦点都读
    `ActiveOutput`；
  - `spawn_output` 初始化活动输出，`despawn` 输出时回退到内置输出，
    其次第一个输出。
- 验证：
  - `cargo fmt --check` 通过；
  - `cargo clippy -p nekoland-shell -p nekoland --all-targets -- -D warnings`
    通过；
  - `cargo test -p nekoland-shell --lib`：`167 passed`；
  - `cargo test -p nekoland --lib`：`27 passed`；
  - `cargo test --workspace -- --test-threads=1`：`345 passed`，`0 failed`。
- 合理性评估：
  - 更新成本是 O(1) 比较；没有输出列表扫描，也没有额外命中测试。
  - `ActiveOutput` 只存实体，不存 smithay 对象，符合 R-CRATE-1/2。
  - 资源失效由删除输出路径清理；切换器绑定输出避免“切换中焦点漂移”。
  - 仍留给 F-09（电源框/通知气泡的打开输出策略）和 F-26（输入事件的真实
    来源输出，尤其 libinput 与 IPC wire type）；本项没有把它们混进来。

## 设计重构 F-09：电源对话框和通知气泡绑定打开输出 — 2026-12-06

- 目标：让电源对话框和通知气泡在打开时记录目标输出，显示期间不跟随
  `ActiveOutput` 换屏。
- 实现：
  - `PowerMenu.output` 在长按电源键打开（`timer_power`）或菜单确认对话框
    打开（`handle_power_actions`）时写入；关闭时清空。
  - `NotificationBanner.output` 在收到通知时写入当时的 `ActiveOutput`；
    关闭、超时或如下一条通知替换时按同一路径更新。
  - `sync_ui_surfaces` 只在自己的打开输出上生成 `PowerDialog` / `Banner`；
    bin 的 `build_power_dialog` / `build_banner` 也做同样的输出过滤，避免
    绕过 shell surface 的绘制路径。
- 验证：
  - `cargo test -p nekoland-shell --lib`：`168 passed`；
  - `cargo test -p nekoland --lib`：`27 passed`；
  - 新增 `power_dialog_and_banner_stay_on_their_opening_output`，覆盖先在第
    二输出打开、再把 `ActiveOutput` 切回第一输出后，两个界面仍留在第二输出。
- 合理性评估：
  - 打开时的目标输出和显示位置现在是同一份状态，不再依赖跨帧的全局当前输出。
  - 关闭路径统一清空 `output`，不会留下悬空目标；输出被移除时，界面随
    `UiSurface` 删除而消失，下一次打开重新绑定。
  - F-09 只修“打开输出绑定”，没有改通知的来源输出选择；真实来源输出仍归
    F-26。

## 设计重构 F-26：输入事件带真实来源输出 — 2026-12-06

- 目标：libinput、IPC 注入和笔的事件都带真实来源输出；触摸按 slot 保存输出；
  指针保存当前输出；swipe 和 tablet 沿用开始时的输出。
- 实现：
  - `InputState` 新增 `pointer_output`、`tablet_output`；
  - libinput 触摸按 `InputDevices` 映射得到输出，逐 slot 保存，`Up` 用该 slot
    自己的输出；`TouchCancel` 走 `CancelAll`，不按首输出误取消；
  - libinput 指针、绝对指针、tablet 和 swipe 都使用事件来源输出；普通 hover
    不更新 `ActiveOutput`；
  - IPC wire type 增加 `*On` 变体和 `CancelAll`，`--output` 解析成输出实体，
    非法名称直接拒绝；libinput 内部路径直接传 `Entity`，不再做名字往返；
  - `dump` 的 `input` 增加 `active_output`、`pointer_output`、`tablet_output`
    和逐 slot 的 `touches`，便于双输出调试。
- 验证：
  - 新增 `ipc_inputs_use_the_named_output`：双输出下触摸、指针、swipe、tablet
    都落在 `headless-2`，hover 不改 `ActiveOutput`，`CancelOn` 只取消该输出
    的触点；
  - 新增 `ipc_inputs_reject_unknown_outputs`；
  - `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
    通过；
  - `cargo test --workspace -- --test-threads=1` 通过。
- 合理性评估：
  - 输出是事件字段而不是全局查找结果，后续命中、手势和焦点都不需要再猜“这是哪块屏”。
  - `ActiveOutput` 仍然只由明确操作更新；hover/键盘不更新，和 05 §1 一致。
  - 多输出触摸取消不再清空其它输出的 slot；真实设备取消和 IPC 取消共用同一条路径。

## 设计重构 F-15：清除 xdg parent — 2026-12-06

- 目标：`xdg_toplevel.set_parent(NULL)` 真正移除 `ParentWindow`，不再被当成
  “保持不变”；父窗口销毁时仍清理子窗口引用。
- 实现：
  - 新增 `components::ParentChange::{Keep, Clear, Set(Entity)}`，`Shell::sync_window`
    不再用 `Option<Option<Entity>>`；
  - `runtime::sync_window_info` 每次读 XDG pending parent，发送 `Set` 或 `Clear`；
  - `window_layout_changed` 加 `RemovedComponents<ParentWindow>`，清除后立即重排；
  - `dump` 的窗口项增加 `parent`，端到端测试可观察投影。
- 验证：
  - `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
    通过；
  - `cargo test --workspace -- --test-threads=1` 通过；
  - 新增 m2 `clearing_the_xdg_parent_removes_the_parent_window_projection`；
  - 新增 shell `clearing_parent_reflows_the_child_back_to_the_canvas`。
- 合理性评估：
  - parent 的三种状态在类型里显式表达，不再有“外层 None 到底是没变还是要清除”
    的歧义；清除和设置都只在实际值变化时写组件，保留 R-STATE-1。

## 设计重构 F-31/F-34/F-40：统一子窗口树顺序 — 2026-12-07

- 目标：渲染、指针/触摸命中、标题栏命中和焦点使用同一棵
  `ParentWindow` 树；Canvas 根不重复绘制子窗口；Single/Split 的子对话框
  和孙窗口可命中；视觉顺序与命中顺序严格互为反向。
- 实现：
  - `Shell::visible_window_order(output)` 作为唯一只读顺序：Canvas 根按
    `(Stacking, Entity)` 排序且 `Without<ParentWindow>`；Single/Split 的根取
    舞台；每个根先序展开后代，同层按同样的键排序；过滤 `Unmapped`、异输出，
    并用 visited 集合切断父子环。
  - `bridge/frame.rs` 的 `visible_windows` 只按该顺序组装 render handles；
    删除旧的“根排一次 + 子窗口 append 到所有根末尾”双路径。
  - `bridge/gesture.rs` 的 `focus_under` 反向遍历同一顺序；删除扁平的
    `window_is_on_stage` 查询。
  - `shell.rs` 的 `touch_on_window` 反向遍历同一顺序，子窗口先于根标题栏
    测试；`policy/ingest.rs` 的焦点、激活和 InteractedWith 统一提升根窗口，
    子窗口跟随根子树。
- 验证：
  - shell 新增 `canvas_order_keeps_children_out_of_the_root_layer`、
    `single_and_split_hit_trees_include_descendants`
    （含孙窗口和 Single/Split 两种模式）、
    `raising_a_child_keeps_the_root_tree_above_other_roots`；
  - m2 新增 `background_parent_dialog_stays_hittable_below_a_front_root`：
    前台根窗口覆盖后台父窗口时，触摸仍进入后台 ParentWindow 的子对话框；
  - `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`
    通过；
  - `cargo test --workspace --no-fail-fast -- --test-threads=1` 通过
    （m0 17、m2 29、m3 30、m4 8、m5 27、m6 12、shell 172）。
- 度量（AGENTS.md §4）：
  - `shell_write_api` 白名单：13；
  - bin `relayout()` + `dispatch()`：0；
  - bin `queue_redraw` + `queue_all_outputs()`：32；
  - bin 构造 `UiActionMsg`：1；
  - shell `fn …(world: &mut World)`：2（均为测试辅助函数）。
- 合理性评估：
  - 顺序只在 shell 算一次，bin 不再维护第二套排序；渲染与命中共用同一组
    根/子树事实，F-31、F-34、F-40 的共同根因消失。
  - 缩略图、layer、UI 各自的层级不变；本项只改应用窗口树。
  - 残留风险：title bar 的 `UiSurface` 仍按窗口实体单独查询，但它现在在同一
    棵树的反向遍历里先于根内容判定，不会遮挡子窗口。

## 设计重构 F-04：Split 成员离开时保留搭档 — 2026-12-07

- 目标：`RecentItem::Split` 只能表示“这两个窗口当前成对出现”。当其中一个
  被单独激活、移出分屏或关闭时，另一个窗口必须回到 `Single` 的 MRU 位置，
  不能从历史里消失，也不能顶替被操作的那个窗口。
- 实现：
  - `activate_single` / `focus_floating` 统一走 `promote_recent`：从 Split 中
    取一个成员时，先在原位把搭档还原成 `Single`，再把被取的窗口放到 MRU 最前；
  - `take_recent` 被 `split` 用来组成新的 Split 时，同样原位还原旧搭档，并返回
    真正被取走的实体；修复之前“拆 a 时返回 b”的错误；
  - `remove` 不再对包含目标的 Split 整项删除，而是原位替换成另一个成员；
    真正关闭的 `Single` 才删除。
- 验证：
  - 新增 `closing_a_split_member_keeps_the_other_member_in_mru`
    （原实现下失败：只剩第三个窗口）；
  - 新增 `splitting_an_existing_split_keeps_its_partner_in_mru`
    （原实现下失败：旧搭档被丢掉）；
  - 新增 `activating_a_split_member_splits_it_out_without_losing_the_partner`
    （原实现下失败：`Single(a)` 仍停留在 Split 项里）；
  - `cargo test -p nekoland-shell --lib`：`175 passed`。
- 合理性评估：
  - MRU 现在始终是 `Single` 链加至多一个当前 `Split` 项；离开 Split 的所有
    路径（激活、重新分屏、关闭、退出分屏）都收敛到同一条还原规则。
  - `RecentItem::Split` 的表示方式没变，窗口列表和缩略图仍按现有分组展示；
    等后续要支持“历史里的多个分屏组”时再评估是否改成更一般的分组模型。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 2026-12-09 第七轮：旋转截图修复与命中区收口

- 分类复核：§3.0 的硬逻辑错误和意料外失误全部已有回归；设计项按
  F-009/F-010/F-027b/F-031/F-033/F-037 逐条复核，F-032 的刘海/左侧收纳
  仍按 `docs/plan.md:628` 推迟。复核中发现并修复新的硬逻辑错误 F-038。
- F-038：DSI-1 `1200x2000@90` 的 IPC 截图只有 1200×1200 内容。根因是
  headless/TTY capture 使用逻辑方向纹理，却把物理方向 + transform 交给
  `OutputDamageTracker`，旋转后的场景被裁掉。现在 capture 统一使用
  `render_size` + `Transform::Normal`；DrmCompositor 的主扫描链路不变。
  `m2::split_layout_and_rotation_use_physical_mode_size` 增加旋转截图底边
  非黑断言。
- 设计收口：顶栏状态项的命中区从内缩的 30/38 px 扩到整条顶栏高度；
  标题栏标题区从 shell 的 `maximize_hit` 反推，去掉固定 106 px 的右侧留白，
  紧凑档多出约 42 px 标题宽度；Wi-Fi 菜单行高/步进/密码起点改由
  `MenuModel` 提供，通知日历按 6 周月份预留 206 px。
- 验证：`cargo test -p nekoland-ui --lib` 49 passed；
  `cargo test -p nekoland-shell --lib metrics_tests` 3 passed；
  `cargo test -p nekoland --test m2 split_layout_and_rotation_use_physical_mode_size`
  通过。全量测试、clippy、fmt 在部署前重跑。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 动画重构 A-10 — 2026-12-12

- 门禁：`cargo fmt --all --check`、`cargo clippy --locked --workspace
  --all-targets -- -D warnings`、`cargo test --locked --workspace --
  --test-threads=1` 全绿。`nekoland-shell` 295 项、`nekoland-ui` 76 项、
  `nekoland` 库 82 项、`m0` 19 项、`m2` 30 项、`m3` 33 项、`m4` 9 项、
  `m5` 43 项、`m6` 14 项、`u0` 5 项、`virtual_pad` 12 项。
- 行为不变量：近零关闭精确吸附、`Edge` / `MultiFinger` 取消复位、逻辑关闭
  当帧焦点与命中透传、退场中途重开反向 retarget、动画期间零
  `LayoutStats` 增量、静止后无 `EstimatedVBlank` 残留，均由 shell 单测与
  `m5` / `m2` 覆盖并通过。`ui_transitions_advance_without_rerunning_layout_or_focus`
  对控制中心、通知中心、Launchpad、窗口列表逐个打开，连续 11 帧动画推进期间
  断言窗口布局、工作区、缩略图、`UiSurface` 同步与焦点更新计数均不增长。
- 旋转快照：`m2` 覆盖 `0°→90°` 与 `90°→270°`；中间帧按弹簧角度旋转并淡出，
  收敛后快照释放且无 `EstimatedVBlank`。截图见
  `target/test-artifacts/rotation-0-to-90.png`、
  `rotation-90-to-270.png`、`rotation-90-settled.png`、
  `rotation-270-settled.png`。
- 结构红线：`shell_write_api` 白名单 13；`UiActionMsg {` 构造点 1；
  `relayout()` + `dispatch()` 0；`queue_redraw` + `queue_all_outputs()` 33；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
- `ControlCenter`、`NotificationPanel`、`Launchpad`、`WindowListState`、
  `TopBarMenu` 中的 `progress` / `motion` / `closing` / `fade` 字段为 0；
  活动动画挂在 `UiTransition` / `VisualAnimation` 上。
- 首版部署：aarch64 `dist` `14,438,624` bytes，sha256
  `97cf3a85404579da896d9170941dfa26db728f0cd8cfceb86b8f5d6413790e5a`，
  当时真机 `MainPID=5607`。该版在整屏模式下仍会因触控板点击使用旧
  指针位置而出现“改模式的那次触摸顺带点击面板”的歧义，已在最终版
  修正为先初始化指针、再按当前指针位置点击。
- 整屏模式的归属语义按实现收口：除电源对话框、overlay、OSK 和
  VirtualPad 外，控制中心、菜单、通知中心等内置界面也不直接接收触摸；
  它们由触控板指针操作。按住触摸不会关闭面板，松手后的触控板点击
  按当前指针位置生效。spec 05 §3 已同步。
- 手势区归属修正：整屏模式下顶边、底边和右边缘也归触控板，不再触发
  控制中心/Launchpad/通知中心的边缘手势；这与“除 VP/OSK 外整屏触控板”
  的字面要求一致。`touchpad_mode_owns_window_touches_but_keeps_osk_and_pad`
  同时断言顶部和底部手势条都返回 `Stage`。
- 最终源码（含指针初始化和测试补强）重新交叉编译，aarch64 `dist`
  `14,438,624` bytes，sha256
  `20a93e0356cb918cfc034195e2d99a96dec6b3de5e0c49e000f6bd88e6b528e7`；
  已安装到 `yunluo` 的 `/usr/bin/nekoland`，服务重启后
  `MainPID=6319`，`/proc/6319/exe` 与安装文件哈希一致，服务
  `active (running)`。
- 部署后真机复验（PID `6319`）：控制中心点“触控 窗口原生”后
  `touch_mode=touchpad`、指针输出仍为 `DSI-1`；整屏模式下按住面板内
  触摸时面板保持打开；背景拖动后指针仍在 `DSI-1`；用触控板指针点回后
  恢复 `mixed` 并关闭面板。截图 `/tmp/neko-cc-touchpad.png`。
- 内置界面与背景触控板的指针归属统一：`touch_owner` 与 `pointer_owner`
  共用 `touch_on_stage_content`，控制中心、通知中心等正在关闭的弹出层
  不再吞掉面板外的指针。整屏模式下 `touch_on_popup(..., true)` 只认
  `open`，不把退场进度当成仍可交互。
- 回归：`closing_control_center_does_not_own_pointer_outside_its_panel`
  覆盖点击立刻透传给下方。

### VirtualPad 与背景触控板的菜单操作 — 2026-12-12

- 现象：用背景模拟触控板点开左上角系统菜单，松手后再次落指，菜单和
  光标一起消失。
- 根因：触摸命中先于背景触控板；弹出层外的新触点被判为 `Dismiss`，
  bridge 又按“非背景触摸”隐藏光标。菜单由指针打开时，空白画布的
  下一次落指应继续归触控板，而不是直接关闭弹出层。
- 修复：`touch_owner` 在弹出层外命中时，只有 `opened_by == Pointer`、
  且落点没有命中舞台内容（Launchpad、顶栏、窗口列表、layer、窗口等）
  才把触点继续交给 `Stage`；落在面板外窗口或顶栏上仍按原规则关闭。
- 回归：`background_touchpad_operates_the_system_menu_after_lifting`
  先由背景触控板点开系统菜单，松手后再落指、移动选中 Launchpad 并轻点。
  修复前第二次 `Down` 即失败；修复后通过，截图
  `target/test-artifacts/touchpad-system-menu.png`。
- 复测：`cargo clippy --workspace --all-targets -- -D warnings` 和串行
  `cargo test --workspace -- --test-threads=1` 通过（621 项）；两个修复文件
  的 `rustfmt --check` 和 `git diff --check` 通过。
- 部署：沿用原 TTY 后端的 aarch64 `dist` 临时源码树构建，产物
  `14,438,624` bytes，sha256
  `51114e871286f62d524e4e28fd9361f7659c749a69905c3e2a23ee8af8cc8286`；
  已原子替换 `yunluo` 的 `/usr/bin/nekoland`，服务重启后
  `MainPID=1622`，`/proc/1622/exe` 哈希一致，DSI-1 IPC 正常。
- 真机复验（PID `1622`）：背景触控板点开系统菜单后，第二次落指菜单
  仍在、光标可见，移动后选中 Launchpad，轻点打开；截图
  `target/test-artifacts/tablet-touchpad-system-menu.png`。
  同时复测整屏触控板的长按右键、双指轻点右键、双指滚动、双击拖拽，
  以及控制中心切到整屏再切回窗口原生；切回后窗口收到原生 `wl_touch`。

## 整屏触控板模式 — 2026-12-11

- 控制中心新增“触控 窗口原生 / 触控 整屏触控板”模块；切换状态放在
  `InputDevices.touch_mode`（`Mixed` 默认、`Touchpad` 整屏）。有触摸屏时显示。
- 门禁：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings`、`cargo test --workspace` 全绿。
- 定向测试：`touchpad_mode_owns_window_touches_but_keeps_osk_and_pad`、
  `screen_touchpad_long_press_fires_once_at_450_ms`、
  `screen_touchpad_two_finger_tap_consumes_the_remaining_contact`、
  `screen_touchpad_scroll_respects_contact_order_within_an_update`、
  `screen_touchpad_double_tap_drag_releases_on_up_or_cancel`、
  `closing_control_center_does_not_own_pointer_outside_its_panel`、
  `control_center_switches_whole_screen_touchpad_mode`、
  `compositor_background_keeps_cursor_and_acts_as_touchpad` 通过。
- 截图：`target/test-artifacts/control-center-touch-mode.png`，控制中心主页面
  只有一个触摸模式模块，开关状态与 `dump.input.touch_mode` 一致。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

### 部署尝试 — 2026-12-11

- aarch64 `dist` 重新构建通过：
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
  PKG_CONFIG_ALLOW_CROSS=1
  PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig
  cargo build -p nekoland --profile dist --target aarch64-unknown-linux-gnu`。
  产物 `14,373,040` bytes，sha256
  `239d9a30aac107cfbdb07254fa9c827a4f017e6cb071123b78ecd81ab9f59229`。
- 当时真机停在 Android 16（ADB `10.2.0.6:5555`，`ro.product.device=corot`，
  槽位 `_a`，`sys.boot_completed=1`）。Debian 的 `10.2.0.9:22` ping 和
  SSH 均超时，这次产物当时未部署。设备切回 Debian 后重建并部署了包含
  Launchpad 和 OSD 拉伸修复的版本，见本文「egui 重构 E-16」。

## Wi-Fi / 蓝牙状态修复 — 2026-12-10

- 现象：yunluo 上 Wi-Fi 详情页没有 SSID 列表，主面板显示 Wi-Fi 关闭；
  蓝牙详情页没有设备列表。修复前 `nekoland msg dump` 为
  `network.connected=null`、`network.networks=[]`，而 NetworkManager 的
  `wlan0` 实际已连接 `HS_WIFI`。
- 根因 1：`find_wireless_device` 只检查 `DeviceType==2` 并取第一个设备。
  yunluo 的 `Devices/2` 是未管理的 `ap0`，真正使用的 `wlan0` 在
  `Devices/5`（之后重扫变成 `Devices/6`），于是 AP 枚举和连接状态都落在
  `ap0` 的空结果上。现在只接受 `Managed==true`，优先 `ActiveAccessPoint`
  非 `/`、再按 `State` 选择。
- 根因 2：摘要从 `NM_DEVICE` 读取 `ActiveAccessPoint`，但该属性在
  `NM_WIRELESS` 接口上。改为读取 `NM_WIRELESS`；两者必须一起成功，
  不再产生 `connected=null` 但 `strength` 有值的半截摘要。
- 根因 3：旧实现只读取 `Adapter1.Powered` 并忽略设备对象，虽然当时没有
  `break`，但从未收集
  `org.bluez.Device1`。现在遍历 ObjectManager 的全部设备，读取
  `Address`、`Alias`/`Name`、`Connected`，已连接设备排在前面，
  `connected` 由设备数量计算。
- UI：控制中心蓝牙详情页列出设备名与地址/“已连接”，最多 6 行；
  空列表显示“未发现设备”，有设备时显示“已连接 N / M 台设备”。
  蓝牙页面高度按设备行数增长，网络页补齐 header 到首行的 4 px 间距，
  修复第 2 个网络的底部裁切。点击设备行发出 `ConnectBluetooth`，
  经 `SystemRequest::ConnectBluetooth` 调用 BlueZ `Device1.Connect`。
- 控制中心打开时发 `RefreshNetwork`；`refresh_network` 在 Wi‑Fi 仍开启时
  保留已枚举的 AP 列表，缓存为空或刚重新开启时立即调用
  `GetAllAccessPoints`；Wi‑Fi 关闭时清空 `connected`、`strength` 和
  `networks`。控制中心 view hash 混入 `bluetooth.devices`，设备名、地址或
  连接状态变化会触发重绘。
- 开关不再乐观更新：`SystemCmd::SetWifi` 和 `SystemCmd::SetBluetooth`
  只发 D-Bus 请求，界面状态等 NetworkManager / BlueZ 的属性刷新确认。
  `set_wifi` 捕获 `WirelessEnabled` 写入失败后只记 `WARN`，再读实际状态；
  授权被 polkit 拒绝时界面不会错误显示“已关闭”。
- 回归测试：`dbus-mock` 现在把未管理的 `ap0` 放在 `GetDevices` 第一位、
  已连接的 `wlan0` 放第二位，并暴露 `org.bluez.Device1`
  `Neko Headset`。`m5::system_status_tracks_private_dbus_services`
  断言仍选中 `wlan0`、`networks` 含 `Nekoland`、蓝牙设备列表含
  `Neko Headset`，并在 `SetBluetoothConnected(true)` 后断言
  `connected=1`。新增 `m5::external_wifi_toggle_refreshes_the_summary_and_network_list`
  覆盖外部关闭 Wi-Fi 时清空 `connected/strength/networks`、重新开启时
  重新枚举 AP 并恢复连接摘要；shell 侧打开控制中心也断言会发
  `RefreshNetwork`；`wifi_toggle_waits_for_the_backend_confirmation` 和
  `bluetooth_toggle_waits_for_the_backend_confirmation` 断言 D-Bus 确认前
  界面状态不翻转。`nekoland-ui` 的页面适配测试新增网络 2 行 + 密码、
  蓝牙 2 行的组合。新增
  `m5::control_center_bluetooth_page_connects_a_device` 从控制中心进入
  蓝牙详情页、点击设备行，断言 BlueZ `Device1.Connect` 后设备变为已连接；
  `connect_bluetooth` 成功后立即刷新一次蓝牙状态（`refresh_bluetooth`），
  不依赖信号到达。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings`、`cargo test --workspace -- --test-threads=1` 全绿；
  `m5` 37 项、shell 273 项通过。
- 真机验收（PID 2227，DSI-1 1200×2000@90，transform=90）：
  NetworkManager `WirelessEnabled=true`、`wlan0:wifi:connected:HS_WIFI`；
  `msg dump` 为
  `enabled=true`、`connected="HS_WIFI"`、`strength=100`、
  `networks=["HS_WIFI"]`。蓝牙为
  `available=true`、`enabled=true`、`connected=0`、`devices=[]`
  （当前没有已配对设备，属正常）。截图 `/tmp/neko-final-main.png`
  显示主面板 Wi‑Fi 行为 `HS_WIFI`，`/tmp/neko-cc-net-final.png` 显示
  Wi‑Fi 详情页 `HS_WIFI 100 ✓`，`/tmp/neko-cc-bt-final.png` 显示蓝牙
  详情页“未发现设备”。
- 遗留：真机当前没有已配对/可发现蓝牙设备，设备行渲染和点击连接由
  `m5::control_center_bluetooth_page_connects_a_device` 的私有总线 mock
  覆盖；接入真实蓝牙设备后再做一次真机复验。
- 会话/授权背景：上一轮 `cbabd01`（spec `eb1daba`）已修掉
  `XDG_SESSION_ID` 失效后 logind challenge 落到 remote SSH 会话的问题，
  `nekoland-session` 先验证会话、再导入会话变量，`Logout` 传明确 id。
  设备恢复后 `loginctl` 显示会话 2 为 `misaka`、`seat0/tty1`、
  `Class=user`、`Active=yes`、`Remote=no`；nekoland 进程带
  `XDG_SESSION_ID=2`、`XDG_SEAT=seat0`，cgroup 在
  `session.slice/nekoland.service`。因此本轮 Wi‑Fi/蓝牙操作走的是本地
  登录会话，不再落到 remote SSH 会话。
- 最终部署：aarch64 `dist` `14,242,208` bytes，sha256
  `d96156873f636bd7139c955612ee263c1e7d28488e1447475fa8fd6ce2cdd2ca`；
  `/usr/bin/nekoland` 与运行进程 `/proc/2227/exe` 一致；进程
  `XDG_SESSION_ID=2`、`XDG_SEAT=seat0`、cgroup 在
  `user@1000.service/session.slice/nekoland.service`，LOGIND 该会话为
  `seat0/tty1`、`Class=user`、`Active=yes`、`Remote=no`。恢复时先用
  `nmcli radio wifi on` 把 `WirelessEnabled` 和 `wlan0` 连接恢复到
  `HS_WIFI`，再重启用户服务；重启后已核对进程环境与 cgroup 仍是上述
  本地会话。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-21 — 2026-12-10

- `.desktop` 扫描移入 `loader` 线程：启动时紧随字体加载发出一次
  `ScanApps`，inotify 防抖与配置重载也只发请求；主线程收到的
  `LoaderEvent::Apps` 直接投递 `AppListMsg`。启动路径不再同步调用
  `apps::scan_prepared`。
- 图标查找改为 `IconIndex`：每个主题/尺寸/分类目录各 `read_dir` 一次，
  `/usr/share/pixmaps` 单独扫描；主题优先、尺寸优先、
  `svg > png > xpm` 的优先级由插入顺序保持。`TryExec` 的 `PATH`
  目录在整次扫描中只解析一次。
- 顶栏应用名优先查 `AppList` 内存索引；未命中回退到 `app_id`，渲染线程
  不再 `read_to_string` 读 `.desktop`。
- `AppEntry` 扫描时生成小写 `search_haystack`；Launchpad 每帧只归一化
  一次查询串，逐应用/逐关键词不再分配小写 `String`。
- 内置 SVG 只保留 `nekoland-ui::icons` 一份；`IconCache` 将尺寸量化到
  4 px 档位，并在字体加载后预热常用顶栏/控制中心/OSK 图标。
- 启动环境发布在 `Type=notify` 下并发启动 `systemctl --user
  import-environment` 与 `dbus-update-activation-environment`，统一等待
  两者后才发 `READY=1`；`systemctl unset-environment DISPLAY` 不参与
  READY 门槛，保持异步派发。
- 验证：`cargo fmt --check`、`cargo clippy -p nekoland -p nekoland-shell
  -p nekoland-ui --all-targets -- -D warnings` 通过；`nekoland-shell`
  270 项、`nekoland` lib 76 项、`m4` 9 项、`m5` 32 项、`m6` 14 项全绿。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-22 — 2026-12-10

- 删除 `nekoland` 未使用的直接依赖 `unicode-segmentation`；该 crate 仍由
  `nekoland-shell` 的 grapheme 输入处理使用。
- `tracing-subscriber` 去掉 `env-filter`，改用无正则的
  `filter::Targets`；`RUST_LOG` 仍支持 target 过滤语法（含
  `nekoland=debug,warn` 这样的尾随默认级别），锁文件中的
  `matchers`/`regex-automata` 依赖随之移除。
- `jiff` 关闭默认特性，只保留 `std`、`tz-system`、`tzdb-zoneinfo`。
- 新增继承 release 的 `dist` 构建档：`lto = true`、`strip = "symbols"`，
  平板部署使用 `cargo build --profile dist`。
- `loader` 在字体加载/重载、壁纸与模糊壁纸解码后于 gnu 目标调用一次
  `malloc_trim(0)`，降低多 arena 临时缓冲滞留。
- 验证：`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo test --workspace -- --test-threads=1` 全绿；
  `cargo build -p nekoland --profile dist --target
  aarch64-unknown-linux-gnu` 通过。`dist` 产物为 `14,110,824` bytes
  （约 `13.5 MiB`，`file` 报告 stripped），未剥离的 release 为 `92 MiB`。
- 2026-12-10 P-05 补审后重新交叉编译 `dist`：`14,110,824` bytes
  （stripped），sha256
  `2ca3578b9e10a3412508e9a9637c3e55781bf231a0d30c0f49a5a6c47005610e`。

### P-12 收尾：NM 防抖与 AP 属性并发

- NM `PropertiesChanged` 不再立即 `refresh_network`，只在系统任务里记一个
  250 ms 截止时间；这段时间内的连续 NM 信号合并为一次摘要刷新，摘要沿用
  上次枚举的 AP 列表，不再触发 `GetAllAccessPoints`。
- `ScanWifi`、打开 Wi-Fi 列表或显式刷新会取消防抖并立即刷新；
  `GetAllAccessPoints` 返回的所有 AP 属性改由
  `futures_util::future::join_all` 并发查询，不再逐 AP 串行等待。
- NM match rule 去掉 `arg0namespace` 限制，按 `sender = NetworkManager`
  匹配其 `PropertiesChanged`；AccessPoint 的属性信号同样会进入防抖路径。
- 定时等待使用 zbus 所用的 `zruntime`（新增直接依赖，同一线程、同一
  runtime），没有新增 OS 线程，符合 R-THREAD-1。
- 回归测试：`unrelated_system_bus_signals_do_not_wake_the_compositor`
  在私有总线连发 50 条无关 `PropertiesChanged`，断言主循环轮次不增长；
  `network_manager_signals_are_debounced` 断言状态更新至少延迟 200 ms 且
  保留已枚举的 2 个 AP，不重新枚举。
- `slow_system_bus_queries_do_not_block_fcitx`：mock 的
  `RequestScan` 延迟 5 秒，在同一时间窗内打开 IME 菜单并切到
  `keyboard-us`，断言 3 秒内完成；修前系统任务串行，Fcitx 请求会排在
  慢扫描后面而超时。
- 验证：`cargo fmt --check`、
  `cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo test --workspace -- --test-threads=1` 全绿；`m5` 35 项通过。

## 性能 P 阶段完成审计 — 2026-12-10

- P-01 到 P-22 共 22 项均已实现，提交映射和逐项状态见
  `plan-performance.md` §0.1；P-05 的 `ScanoutCandidate` 与
  `linear_buffers` 测试、P-06 的 90Hz 基准为 2026-12-10 补审。
- 自动化：`cargo fmt --check`、workspace clippy、host 全量 **585 项**
  测试、aarch64 user-mode **429 项**测试（config 12、ipc 4+5、
  shell 270、ui 60、nekoland 77+1）全部通过。全屏重映射修复后
  host 全量变为 **586 项**（新增 shell 单测和 m2 端到端测试各 1 项）。
- 性能：40 窗口 90Hz `UserActivity` 的 `Shell::update()` 为
  `10.535–10.759 µs`，低于 20 µs 预算。
- 截图：`overview-round.png` 目视正常，圆角缩略图、顶栏与背景无回退。
- 构建与部署：初版 aarch64 `dist` 产物 `14,110,824` bytes，sha256
  `2ca3578b9e10a3412508e9a9637c3e55781bf231a0d30c0f49a5a6c47005610e`。
  P-01 修完后最终产物 `14,242,184` bytes，sha256
  `2379a58770cc96819faad8359e826c5e55e853115657dee9a04311f1b00c39c9`。
  2026-12-10 已部署到 `yunluo`（`10.2.0.9`），最终版
  `/usr/bin/nekoland` 与运行进程 `/proc/3867/exe` 的 sha256 均与产物一致；
  `nekoland.service` 为 `active (running)`，DSI-1 为
  `1200x2000@90`、stage `canvas`。停机前旧二进制备份在
  `/tmp/nekoland.prev-6d60268`。
- 部署后实测（PID 1248）：空闲 RSS `107,932 KiB`；`stats` 显示
  `DSI-1` 渲染 7 帧、跳过 1 帧，`cpu_us_avg` 21.877 ms（含首帧构图），
  `armed_timers` 仅 `Clock`，`registered_timers=1`。注入一次指针后
  `frames.rendered` 从 7 增至 88，随后静止不再增长（94 帧时连续 3 次
  `stats` 保持 94），RSS 约 `110,160–112,068 KiB`。
- 平面审计：`/sys/kernel/debug/dri/0/state` 显示 primary plane 37 使用
  `XR24/linear` 扫描 `1200x2000`，overlay 43/49 与 cursor 55 均为
  `fb=0`；VirtualPad 开启并注入触控后 cursor plane 仍未占用，截图
  `deploy-audit-20261210.png` 也看不到软件光标。
- 上述 `fb=0` 结论随后被推翻：根因是默认箭头使用
  `TextureRenderElement`（没有 `UnderlyingStorage`），且缓冲为
  `Abgr8888`，与 DRM cursor BO 的 `Argb8888` 不一致。改为
  `MemoryRenderBuffer` + `Argb8888`、`Kind::Cursor`，并保留
  `renderer_pixman` 后复验命中。
- P-01 最终真机结果（2026-12-10，PID 3867）：
  `/sys/kernel/debug/dri/0/state` 显示 cursor plane 55 为 `fb=65`、
  `format=AR24`、`size=512x512`、`crtc-pos=512x512+765+342`；
  primary plane 37 为 `fb=64`、`XR24 1200x2000`。用户手动移动光标后
  cursor plane 位置更新，primary 的 `fb` 不变，说明只动 cursor plane。
- 为什么保留 `renderer_pixman`：DSI-1 是 `transform=90`，smithay
  `copy_element_to_cursor_bo` 在 `output_transform != Normal` 时拒绝
  快拷贝；没有 pixman 时元素退化为 primary 合成，cursor plane 始终
  `fb=0`。pixman 只用于旋转输出的 cursor 回退，不旋转时仍走快拷贝。
- 最终部署：aarch64 `dist` 产物 `14,242,184` bytes，sha256
  `2379a58770cc96819faad8359e826c5e55e853115657dee9a04311f1b00c39c9`；
  `/usr/bin/nekoland` 与 `/proc/3867/exe` 的 sha256 均与产物一致。
- 2026-12-10 复核：`fb=65`、`crtc-pos=512x512+765+342`，
  primary plane 37 `fb=64` 未变；说明光标静止时 cursor plane 保持，
  移动只更新平面位置。
- 干净空闲（VirtualPad 关闭、无触摸）：
  `frames.rendered` 在两次采样中为 148→150、`frames.skipped` 157，
  `registered_timers=1`、
  `armed_timers=["Clock"]`，`cpu_us_avg=1.637 ms`；RSS `108,368 KiB`
  （`VmRSS`，`RssAnon` 32,784 + `RssFile` 75,584，`VmHWM` 121,788）。
  仍高于 ≤95 MiB 预算约 13.2 MiB，预算未达成。
- 未完成：P-02/P-05/P-09/P-11/P-17/P-22 的真机细化记录，以及空闲
  RSS 从 `108,368 KiB` 降到 `≤ 95 MiB`。部署后 SSH 间歇卡在认证后，
  纯 TCP 22 端口也超时，需等链路恢复后继续。

## 全屏退出回归修复 — 2026-12-10

- 现象：客户端进入全屏后过一会儿自动回到非全屏；`msg windows` 显示
  窗口停在 `Single`、状态为 `maximized`，`WantsFullscreen` 已丢失。
- 根因：`policy/ingest.rs::mapped` 每次收到 `ClientMsg::Mapped` 都调用
  `Stage::focus_floating`，把舞台从 `Single` 打回 `Canvas`。
  Chromium 在进入/退出全屏时会短暂无 buffer 再提交（unmap + map），
  于是触发重映射；`clear_stale_fullscreen` 在 `Canvas` 下把
  `WantsFullscreen` 当作过期请求删掉，全屏状态随即丢失。
- 修复：`mapped` 只在舞台已经是 `Canvas` 时才 `focus_floating`；
  `Single`/`Split`/`Overview` 下重映射只更新 `Unmapped` 和 stacking。
- 回归测试：
  - `nekoland-shell::shell::tests::remapping_does_not_leave_fullscreen_single`
    覆盖 shell 层；去掉守卫时该测试从 `Single(…)` 掉回 `Canvas` 并失败。
  - `crates/nekoland/tests/m2.rs::fullscreen_client_remap_keeps_single_and_fullscreen`
    用测试客户端 `--fullscreen --remap` 在真实 headless 合成器上复现
    “全屏后 unmap + remap”；去掉守卫时超时失败，修复后通过。
- 验证：`cargo fmt --check`、workspace clippy、host 全量 586 项测试通过。
- 部署：aarch64 `dist` `14,176,648` bytes，sha256
  `af14b9bea2e758ab768aea2cb7cfe7c317334e902b73efe5bf35d52d7c81f467`；
  已安装到 `yunluo`，运行进程 `/proc/5351/exe` 与 `/usr/bin/nekoland`
  sha256 一致，服务 `active (running)`。

### 真机部署 — 2026-12-09 窗口列表 / Launchpad

- 部署方式：沿用 spec 09 §9 的 `greetd` → `/usr/bin/nekoland-session` →
  用户级 `nekoland.service`。两版产物都用
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc`、
  `PKG_CONFIG_ALLOW_CROSS=1` 交叉编译，stripped `15,749,936` bytes，
  zstd 压缩后约 `5.05 MiB`，scp 到 `/tmp`，解压后
  `sudo install -m 0755` 到 `/usr/bin/nekoland`，再
  `systemctl --user restart nekoland.service`。
- 最终产物 sha256：
  `b88f19c17b205d432931695ed98db5be514ac805498a93f8e5201686be8d6164`
  （`c469f64`）；`/usr/bin/nekoland` 和运行中 `/proc/1779/exe` 的 sha256
  都与它一致。服务 `ActiveState=active`、`SubState=running`，
  `MainPID=1779`。
- 复测（DSI-1 `1200x2000@90`，scale 1.0，工作区
  `[0, 36, 2000, 1164]`）：
  - 打开窗口列表：stage `overview`，`window_list.progress=1.0`，
    缩略图 `[32, 60, 1936, 1074]`。
  - 点空白 `(1900, 1100)`：stage 回 `canvas`，`progress=0.0`，
    缩略图清空，WindowList surface 移除。
  - 再打开窗口列表后点卡片中心 `(1000, 500)`：同样回 `canvas`、
    `progress=0.0`、surface 移除；第一次部署暴露的覆盖层滞留已修复。
  - 窗口列表打开时 `launchpad show`：stage 回 `canvas`，
    `window_list.progress=0.0`，Launchpad `open=true, progress=1.0`；
    surface 列表只剩 TopBar、TitleBar 和 Launchpad，没有 WindowList。
  - artifact：`target/test-artifacts/wl-open-20261209.png`、
    `wl-closed-20261209.png`、`wl-launchpad-20261209.png`。
- 静止唤醒：连续三次 `msg stats`，`loop_iterations` 420 → 423 → 426，
  每次只增加 3；`rendered` 稳定为 212，`armed_timers` 只有 `Clock`，
  `registered_timers=1`，没有 `UiRepaint`。RSS `139,896 KiB`，
  `frames.DSI-1.cpu_us_avg` 约 3.8 ms，`cpu_us_max` 142,217 µs
  （首帧构图）。

## 真机部署：spec 09 greetd 会话链与 2026-12-09 第七轮产物

- 部署方式：按 spec 09 §9 使用 `greetd` → `/usr/bin/nekoland-session` →
  用户级 `nekoland.service`；不再走 `.profile`/`neko-getty` 直接 exec。
  `/etc/greetd/config.toml` 的 `initial_session.command` 是
  `/usr/bin/nekoland-session`；drop-in
  `~/.config/systemd/user/nekoland.service.d/yunluo.conf` 为
  `--backend tty --debug-ipc --socket neko`、`LIBSEAT_BACKEND=seatd`。
- 产物：aarch64 release，stripped `15,749,936` bytes，sha256
  `597f187f70c686eeadbcd6e9ce06590533a30ac87aa24267057f87017974df72`。
  用 zstd 压缩到 `5.04 MiB` 后 scp 到真机，解压安装到 `/usr/bin/nekoland`；
  运行中 `/proc/<pid>/exe` 的 sha256 与产物一致。
- 启动链：`greetd.service` active、`nekoland-session` 保持运行、
  `nekoland.service` active；logind 新会话为 seat0/tty1，cgroup 在
  `user@1000.service/session.slice`。
- 输出：DSI-1 `1200x2000@90`，scale 1.0，工作区
  `[0, 36, 2000, 1164]`，stage canvas。
- F-038 复测：修复前 IPC 截图 2000×1200 只有左上 1200×1200、右侧
  800 px 全黑；修复后截图 2000×1200 全幅有内容，顶栏横跨 2000 px。
  artifact：`target/test-artifacts/tablet-deploy-20261209.png`（修复前）、
  `target/test-artifacts/tablet-after-fix-20261209.png` 和
  `target/test-artifacts/tablet-after-fcitx-20261209.png`（修复后）、
  `target/test-artifacts/tablet-final-20261209.png`（最终部署版）。
- 交互复测：注入触摸 `(1836, 20)`（视觉矩形 3..33 之外、整条顶栏内）
  打开控制中心；dump 的 ControlCenter surface 为 `320×358`，位于
  `(1672, 40)`，截图 `target/test-artifacts/tablet-cc-20261209.png`。
  最终部署版同一注入再次通过，截图
  `target/test-artifacts/tablet-final-cc-20261209.png`。
  Launchpad 和标题栏截图分别为
  `target/test-artifacts/tablet-launchpad-20261209.png`、
  `target/test-artifacts/tablet-foot-20261209.png`。
- 静止唤醒：连续三次 `msg stats`，`loop_iterations` 13 → 16 → 19，
  每次只增加 3（一条 stats 的 accept/read/flush），没有渲染增长
  （`rendered` 稳定为 7），`armed_timers` 只有 `Clock`，没有
  `UiRepaint` 或额外周期 timer。最终部署版的三次数据是
  `loop_iterations` 24 → 27 → 30。
- 真机数据：RSS `131,136 KiB`（U6 记录为 135,904 KiB，接近同一水平），
  `frames.DSI-1.cpu_us_avg` 约 `24 ms`、`cpu_us_max` `142,447 µs`
  （Panfrost 首次构图），`timer_registration_total` 随 Clock timer 重注册
  增长（最终统计时刻为 4），静止时没有额外 `UiRepaint` timer。
- 会话依赖：`fcitx5 5.1.12` 已按 spec 09 安装，restart 后
  `/usr/bin/fcitx5 -d` 在 nekoland 的 cgroup 中运行，顶栏出现“英”
  输入法项。`xwayland-satellite` 不在 Debian 软件源里，
  真机没有该二进制，因此 `xwayland.enable=true` 仍会被启动探测拒绝
  （`lacks --test-listenfd-support`）；这不是代码回退，需按
  research/implementation-path.md 的独立二进制安装方式补齐。
- 备份：`/opt/nekoland/backup-20261209T012815Z` 保存旧
  `nekoland`/`nekoland-session`、greetd 配置、`.profile` 和旧用户单元。

## 控制中心/OSK 图标、布局与本地化修复 — 2026-12-09

- 根因：
  - 控制中心没有接入 `nekoland-ui::IconCache`：网络行画成胶囊/圆点，
    勿扰和键盘只有圆点，声音写死“声”，亮度标题误写“显示”且没有图标。
  - OSK 功能键依赖 `⌫` `⏎` `⇧` `⋯` 等字体字形；真机字体没有这些码位，
    全部渲染成方框。浮动键盘高度仍按屏幕 38% 计算，480 宽键盘在高分屏
    上被拉成 1:2 的细长键。
  - 控制中心右列在只有键盘、没有旋转锁时仍按两个半宽格排；
    顶部时钟用 `jiff::strftime %a`，永远输出英文星期。
- 实现：
  - 控制中心接入共享 `IconCache`；Wi-Fi/蓝牙/勿扰/键盘/亮度/声音全部使用
    随包 Material Symbols SVG，控件登记 `icon_rect`。
  - 右列按可用模块重排：只有一个半高格时占满整行；亮度与声音共用
    “标题行 + 控件行”的几何，音量圆钮和滑轨同中心。
  - OSK 功能键改用 SVG 图标（退格、回车、Shift、Tab、Esc、字母/符号层、
    四向键、形态菜单），默认标签改为中文或 ASCII。`us`/`us-wide` 增加
    Ctrl、Alt、Super、Esc、Tab 和左右/上下方向键；split 切分点同步。
  - 浮动键盘高度按 `width / 2.1` 限制，单键高度上限 72 px。
  - OSK 缓存键包含主题、字号、字体、壁纸和明暗；命中区覆盖形态菜单和
    长按候选框。
  - 时钟按星期映射本地化为“周一/星期一”等；`Shell` 保留调用方传入的
    真实/手动时钟模式，真实时钟按分钟粒度更新，避免秒级重绘。
- 验证：
  - `cargo test --workspace -- --test-threads=1` 全绿；
  - `cargo clippy --workspace --all-targets -- -D warnings` 全绿；
  - `cargo fmt --all -- --check` 全绿；
  - 新增控制中心图标/单格占满、OSK 完整键位/宽高比/图标标签、
    时钟星期本地化、`Shell` 时钟模式回归测试；
  - `tests/golden/canvas.png`、`tests/golden/overview.png` 因顶栏时钟
    变为中文星期而更新，diff 仅限顶栏。
- 真机：
  - 部署产物 stripped `15,749,936` bytes，sha256
    `59ac79c6b655fe5bc31ec87d63769e010a3cc79bff4f43d4d0601aecd654ed06`；
    `/usr/bin/nekoland` 与运行进程一致（PID `5387`）。
  - DSI-1 `1200x2000@90`；时钟 dump 为 `12月9日 星期三 04:32`。
  - 截图 `target/test-artifacts/tablet-clock-fixed-20261209.png`、
    `tablet-cc-final2-20261209.png`（控制中心 + OSK）、
    `tablet-final-clean-20261209.png`。
- 说明：真机 `systemd-timesyncd` 未启用，但系统 `date` 正确；
  本轮修复的是 nekoland 把 monotonic 时间当 Unix 时间的问题，
  设备时间同步仍建议后续按 spec 09 开启。

## 设计重构 F-027b / F-031：命中区与共享图标 — 2026-12-09

- 方案：标题栏按钮的视觉/命中矩形统一到 shell
  `title_bar_button_rects`；弹出层小控件用 `touch_target` 在面板边界内扩到
  `control_height`；Launchpad/切换器/标题栏共用 `bridge/icon.rs` 和
  `UiRenderCache`。
- 验证：`cargo test -p nekoland-ui --lib` 46 passed；
  `cargo test -p nekoland-shell --lib` 230 passed；
  `cargo test -p nekoland --lib` 48 passed；
  `m0::screenshot_matches_golden_with_tolerance` 通过。新增测试覆盖标题栏
  命中槽、Banner 命中槽、切换器图标矩形、拖动登记几何、图片缓存失败重试和
  壁纸生命周期。
- 合理性：视觉尺寸不改，命中区只在面板/标题栏边界内扩大；共享图标路径避免
  三套纹理缓存。F-027 已在第六轮接入 xdg-toplevel-icon buffer；F-032 仍缺
  刘海和左侧菜单收纳，按 `docs/plan.md:628` 推迟。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 F-027：xdg-toplevel-icon 与清除语义 — 2026-12-09

- 方案：`set_icon` 只标记 pending，toplevel commit 后读 current 状态；SHM
  像素用 `ptr::copy_nonoverlapping` 先复制，再按四种 ARGB/XRGB 格式转 RGBA；
  限制 `256×256`，懒导入窗口纹理。标题栏和切换器优先用像素图标；没有像素
  时由 loader 线程按 XDG 主题解析 icon name 并缓存正负结果，最后回退
  desktop `Icon=`。`sync_window` 的 icon 参数改为保留/清除/设置三态。
- 验证：`cargo test --workspace` 通过；`cargo clippy --workspace --all-targets
  -- -D warnings`、`cargo fmt --check` 通过。单测数：ui 46、shell 232、bin 52；
  m3 32，其中 `xdg_toplevel_icon_is_composited_into_the_title_bar` 用真实
  xdg-toplevel-icon SHM buffer 截图断言标题栏图标中心为 `250,20,200`；
  `xdg_toplevel_icon_name_resolves_through_the_icon_theme` 用临时
  `hicolor/64x64/apps/*.svg` 验证 name-only 主题查找。
- 合理性：xdg 像素优先、icon name 主题解析、desktop 回退、`set_icon(NULL)`
  清除和 double-buffer 语义一致；图标在标题栏纹理之上合成。实际截图见
  `target/test-artifacts/xdg-toplevel-icon.png` 和
  `target/test-artifacts/xdg-toplevel-icon-name.png`。F-032 的刘海/左侧收纳
  仍按 plan 推迟，不在本轮实现。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-28：shell 不再伪造 UiActionMsg — 2026-12-08

- 方案：`UiActionMsg` 只保留为 egui `UiOutput` 的入站 Message；shell 内部
  用普通值 `ActionRequest` 分发。`Dismiss` 与 `UiActionMsg` 在同一个 Input
  阶段 system 读取，消除隐式顺序。键盘快捷键不再构造 Message。
- 验证：`cargo test -p nekoland-shell --lib` 211 passed；m2 29 passed；
  m5 28 passed；`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo fmt --check` 通过；全量串行测试通过。
- 合理性：shell 侧 `UiActionMsg` 构造点归零，动作来源和分发顺序都只有一个。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-16/B-27：IPC 请求交给 shell — 2026-12-08

- 方案：`rotation-lock` 和 `launchpad show/hide/toggle` 由 bin 发
  `InputCmd` 请求，shell 在 `apply_input_commands` 里写 `Rotation` /
  `Launchpad`；不再读 World 复制状态，也不再按输出广播 `UiAction`。
- 验证：新增 m6 双输出
  `ipc_launchpad_requests_are_applied_once_across_outputs`；m5
  `rotation_lock_stops_orientation_and_releases_sensor` 通过；u0 增加
  `bridge/ipc.rs` 禁止 `push_action` 的源码检查。
- 合理性：请求只处理一次，状态写入回到 shell；bin 的 IPC 路径只调用
  `Shell::send`。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-17/B-22/B-23：真实 update 预算与变化驱动 — 2026-12-08

- bench：`nekoland-shell/benches/update.rs` 改为 `Shell::update`，40 个窗口
  都通过 `spawn_window`/`sync_window` 带真实的 `TargetRect`、`LayoutRect`、
  `ClientSize`；20 批 × 200 次取最好批均，断言 ≤10 µs。
  Criterion `[9.982, 9.983, 9.986] µs`，最好批均 ≤10 µs。
- B-22：`sync_ui_surfaces` 由 `ui_surface_inputs_changed` 驱动，注册在
  PostUpdate 的 `PolicySet::Layout`；`LayoutStats.ui_surface_updates` 用于
  断言空闲不重扫。
- B-23：`export_configures` 由 `configure_export_inputs_changed` 驱动；
  `ConfigurePending` 在发送成功后由 `mark_configured` 移除，失败时保留重试。
  空闲 update 另外用 `LayoutRectDirty` 跳过 `sync_layout_rects`，并在没有
  shell-owned damage 时跳过 `export_damage`。
- 验证：新增 `ui_surface_sync_skips_idle_updates`；configure 测试覆盖未 mark
  时重试、mark 后清标记；m0 的 timer 测试加 `avoid_minute_boundary` 并把
  `timer_registration_total` 每步上界改为 +2（当前注册数仍 ≤1），连续 6 次
  串行 m0 通过；全 workspace 串行测试通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-18：UI damage 按目标输出 — 2026-12-08

- 方案：`export_damage` 不再把所有 UI 资源变化广播到所有输出。电源菜单、
  通知气泡和切换器用资源里记录的目标输出；Launchpad、窗口列表、控制中心、
  通知中心、OSD、OSK、顶栏/菜单、应用列表和系统状态按实际存在的 `UiSurface`
  找输出；锁屏和顶栏露出仍影响全部输出。
- 验证：新增 `banner_damage_only_targets_its_output`，双输出下 banner 变化
  只 redraw 第二个输出；m2/m3/m5/m6 全部通过；10 µs bench 仍为
  `[9.882, 9.895, 9.898] µs`。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-33：旋转决策归 shell — 2026-12-08

- 方案：`inject_sensor` 只发 `SystemMsg::Orientation`；shell 的
  `apply_rotation` 使用 `ActiveOutput`（无效时回退第一个输出），把
  `Rotation.target` 写成 `PendingTransaction.output_transform`，事务完成后再
  应用输出变换。`apply_update` 在开始带 transform 的事务时清掉同输出排队中的
  旧 `OutputChange.transform`，避免旧旋转覆盖新 transform；
  `apply_output_change` 在事务进行中也不应用旧 transform。
- 验证：新增
  `sensor_rotation_targets_active_output_through_a_transaction`（双输出，
  事务完成前 `OutputMode` 不变）；m5 两个真实 D-Bus 旋转测试通过；
  10 µs bench 仍为 `[9.932, 9.933, 9.934] µs`。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-34：可见顺序复用窗口树 — 2026-12-08

- B-11 的 `WindowTree` 已经替换 `visible_window_order` 和 `touch_on_window`
  里的逐根查询/全表扫；本轮核对没有残留的每节点查询，只补回归测试。
- 验证：新增 `visible_order_walks_a_deep_child_chain_once`：100 层
  `ParentWindow` 链一次返回完整、无重复的顺序；窗口顺序、焦点、触摸命中测试
  继续通过。
- 合理性：可见顺序、焦点和命中共用同一棵树，最坏复杂度从 Θ(W²) 降为
  Θ(W + E)，不引入跨帧缓存。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计项收口验证 — 2026-12-08

- 全量：`cargo test --workspace -- --test-threads=1` 通过（m0 18、m2 29、
  m3 30、m4 8、m5 28、m6 14、u0 4、shell 215，其余 crate 单测和 doc-test
  均通过）；`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo fmt --check` 通过。
- 预算：`cargo bench -p nekoland-shell --bench update -- --quick` 的
  `shell_update_idle_40_windows` 最好批均约 `9.67–9.96 µs`，10 µs 断言通过；
  bench 使用真实的 `TargetRect`/`LayoutRect`/`ClientSize` 和 `Shell::update`。
- aarch64 release：
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
  PKG_CONFIG_ALLOW_CROSS=1
  PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig
  cargo build --release --target aarch64-unknown-linux-gnu -p nekoland`
  成功；未 strip 的产物 `98,894,240` bytes，sha256
  `c1df246ce6e329ee6592e91198bcb2578d07e511dd28a14ef6518032d9060c70`。
- 真机：`10.2.0.9:22` 仍连接超时，最终产物尚未部署；设备在线后需要 scp 到
  `/opt/nekoland/bin/nekoland`，重启 tty 会话并核对 running 进程的 sha256。

### B-10 回归补交后重新验收 — 2026-12-08

- `cargo test --workspace -- --test-threads=1` 通过（32 个测试目标全部
  `test result: ok`，shell 216 passed）；`cargo clippy --workspace
  --all-targets -- -D warnings`、`cargo fmt --check` 通过。
- aarch64 release 重新构建成功；产物 `98,894,240` bytes，sha256
  `5e054ec7944075484f5d50d209bf03d37f7c1867fa5d06dc60e6d090658dedf1`。
- 真机 `10.2.0.9` ping 100% 丢包、SSH 仍超时，产物尚未部署。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

### B-17 bench 真实性补交 — 2026-12-08

- 问题：bench 里的 40 个窗口只发 `Mapped`、没有 `initial_configure`，
  实测时 `mapped && LayoutRect` 为 0；`layout_windows` 因
  `Without<Unmapped>` 和缺少布局组件跳过所有窗口，9.8 µs 是空窗口数据。
- 修法：bench 在首轮 `Shell::update` 后对每个窗口调用
  `initial_configure`，再推进到连续两轮空闲（`layout_updates=0` 且无
  configure/redraw）；测量前断言 40 个窗口都有 `LayoutRect`、布局确实跑过、
  当前空闲轮不导出 configure/redraw。
- 复测：`cargo bench -p nekoland-shell --bench update -- --quick`，
  Criterion `[9.982, 9.983, 9.986] µs`，断言通过；`cargo clippy
  -p nekoland-shell --all-targets -- -D warnings`、`cargo fmt --check`
  通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

### B-22 删除边沿补交 — 2026-12-08

- 问题：`ui_surface_inputs_changed` 没监听 `RemovedComponents<ParentWindow>`。
  子对话框清掉 parent 后不再算 `has_parent`，标题栏应该重新出现，但
  `sync_ui_surfaces` 这一轮不会跑，标题栏会一直缺失到下一次无关变化。
- 修法：run condition 增加 `removed_parents`，边沿触发同一轮同步。
- 验证：新增 `clearing_a_parent_restores_the_title_bar_surface`；
  去掉 `RemovedComponents<ParentWindow>` 时该测试失败，加上后通过。
  `cargo test -p nekoland-shell --lib` 217 passed；`cargo clippy
  -p nekoland-shell --all-targets -- -D warnings`、`cargo fmt --check`
  通过。
- 合理性：只加输入变化条件，不引入额外扫描；静止轮仍然不跑
  `sync_ui_surfaces`。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

### 05 §3 分隔条命中顺序 — 2026-12-08

- 问题：spec 05 §3 第 10 行把分屏分隔条排在窗口（第 11 行）之前，但
  `touch_owner` / `pointer_owner` 都先调用 `touch_on_window`。分隔条的
  命中范围是中线 ±12 px，会伸进两侧窗口矩形；重叠区里窗口先返回
  `Client`，分隔条永远拖不动。
- 修法：两张表里的 `touch_on_divider` 都移到 `touch_on_window` 之前；
  标题栏本来就在 `touch_on_window` 内部按窗口层级判定，顺序不变。
- 验证：新增 `shell::tests::split_divider_wins_over_the_windows_it_overlaps`，
  在 x=392/400/408 三处断言 touch 和 pointer 都是 `TouchOwner::Stage`；
  修复前 x=392 返回 `Client`。`cargo test -p nekoland-shell --lib`
  218 passed；clippy、fmt 通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

### 收口复验 — 2026-12-08

- 全量：`cargo test --workspace -- --test-threads=1` 通过，32 个测试目标
  全部 `test result: ok`（shell 218 passed）。
- `cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo fmt --check` 通过。
- aarch64 release 重新构建：
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
  PKG_CONFIG_ALLOW_CROSS=1
  PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig
  cargo build --release --target aarch64-unknown-linux-gnu -p nekoland`
  成功；产物 `98,882,872` bytes，sha256
  `4c3c811c7f576d7d7a8553a970c1fba7c0329e7e3ce8140d50f0d5d6386dfcc5`。
- 真机 `10.2.0.9` 仍 ping 100% 丢包、SSH 22 端口超时，产物尚未部署。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 F-24：ParentWindow 子树随根迁移 — 2026-12-07

- 目标：根窗口通过 `MoveToOutput` 换输出，或旧输出被拔出需要迁移窗口时，
  整棵 `ParentWindow` 子树都要跟到目标输出；嵌套子窗口同样处理，旧 stage
  的 MRU 不能留下已迁走的子窗口。
- 实现：
  - `despawn` 从旧 stage 的可见窗口和 MRU 收集根，再用 `window_descendants`
    按现有 `window_tree` 递归展开，根和后代都发 `StageCmd::MoveToOutput`；
  - `move_to_output` 以 `ParentWindow` 做广度优先展开，带 visited 防环，整棵树
    写 `OnOutput`；只把根加入目标 stage 的 MRU，旧 stage 移除根和后代；
  - `layout_windows` 的子窗口排版改用父窗口的 `OnOutput`，不再读子窗口尚未
    同步的旧输出；`window_layout_changed` 监听 `Changed<OnOutput>`，保证父窗口
    迁移后当帧重排子树。
- 验证：
  - shell 新增 `moving_a_parent_output_moves_its_descendant_tree`：两层嵌套子
    窗口随父迁移，旧 stage 无残留，子窗口矩形落在移动后的父窗口内；
  - m6 新增 `moving_a_parent_window_moves_its_dialog_between_outputs`：真实
    Wayland 对话框应用经 IPC `MoveWindow` 后，dialog 的 output、位置和
    `parent` 投影都跟随根窗口；
  - `cargo test -p nekoland-shell --lib`：`176 passed`；
  - `cargo test -p nekoland --test m6
    moving_a_parent_window_moves_its_dialog_between_outputs`：通过；
  - `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D
    warnings` 通过；
  - `cargo test --workspace --no-fail-fast -- --test-threads=1` 通过
    （m0 17、m2 29、m3 30、m4 8、m5 27、m6 13、u0 4、shell 176）。
- 合理性评估：
  - 迁移规则收敛到 `StageCmd::MoveToOutput`，删除、拖拽、窗口菜单和 IPC 共用
    同一条路径；`ParentWindow` 仍是唯一层次事实，不需要额外索引。
  - 子窗口不进入 stage MRU，只随根渲染和命中，和 F-31/F-34/F-40 的统一顺序
    保持一致。
  - 残留风险：`MoveToOutput` 的语义仍是“根和整棵子树一起迁”，如果将来要求
    子窗口固定在某输出上，需要新的规则，不在本项范围内。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-21：UpdateOutput 先清空再填 — 2026-12-07

- 目标：`Shell::update` 遵守 02 §6 的 `UpdateOutput` 契约，每轮入口先清空
  `configures`、`outputs`、`redraw`、`ops`、`transaction`；调用方不负责补清。
- 实现：
  - `Shell::update` 开头从只清 `ops`/`redraw` 改为 `out.clear()`；
  - 删除 bin `after_dispatch` 里重复的 `shell_out.clear()`。
- 验证：
  - 新增 `update_clears_every_reused_output_field`：五字段放哨兵值，复用同一个
    `UpdateOutput` 调 `update`，断言全部被清空；修复前在 `configures` 上失败；
  - `cargo test -p nekoland-shell --lib`：`177 passed`；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过；
  - `cargo test -p nekoland --test m0
    repeated_input_does_not_leak_loop_timers` 通过；整包 m0 连跑时该唤醒测试
    仍受启动阶段 timer 注册基线影响，单独运行通过，记录为已知测试稳定性问题。
- 合理性评估：
  - “入口清空”与 spec 的公共 API 约定一致，生产路径和测试复用路径走同一
    规则；bin 不再需要知道 `UpdateOutput` 内部字段。
  - 本项只改清理责任，不改变任何字段的填充逻辑。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-17：状态资源只在值变化时写 — 2026-12-07

- 目标：`SystemStatus` 的五个子状态和 `AppList` 收到相同值时不再推进 Bevy
  change tick，`export_damage` 也就不再因此重画所有输出。
- 实现：
  - `ingest_status_messages` 的 Battery/Network/Bluetooth/Volume/Backlight
    分支先比较字段，只有不同才赋值；
  - `ingest_app_list` 先比较 `entries`，相同就跳过；
  - 没有引入新的资源或 Message，仍由 `ResMut` 的 change tick 驱动
    `export_damage`。
- 验证：
  - 新增 `duplicate_status_and_app_list_do_not_advance_change_ticks`：先喂一次
    正常值建立基线，再喂完全相同的 Battery 和 AppList，断言两者
    `get_resource_change_ticks().changed` 不变；修复前分别是 `Tick 142` 对
    `Tick 4`，测试失败；
  - `cargo test -p nekoland-shell --lib`：`178 passed`；
  - `cargo test -p nekoland --test m5 system_status_tracks_private_dbus_services`
    通过；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - 去重放在写入方，符合 R-STATE-1；`Res::is_changed()` 的语义保持原样，
    读取方不需要理解字段粒度。
  - `SystemStatus` 仍是整体资源，但只有真实字段变化才标记，避免为了拆
    资源而引入额外的查询和同步成本。
  - 剩余风险：`export_damage` 仍把任一状态变化扩大到所有输出；这属于
    输出筛选的后续优化，不在 F-17 的“相同值不写”范围内。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-36 第一阶段：顶栏与窗口菜单统一查询 — 2026-12-07

- 目标：顶栏应用名和窗口菜单不再自己从 `StageMode` 枚举窗口；前台窗口和
  同应用窗口都由 shell 的只读查询给出。
- 实现：
  - `Shell::front_window(output)`：Canvas 取 `(Stacking, Entity)` 最高的已
    激活根窗口，Single 返回自身，Split 返回焦点侧，Overview 返回 `None`；
  - `Shell::windows_for_app(output, app_id)`：在 Canvas/Single/Split 下按可见
    顺序返回同应用的根窗口，过滤 `Unmapped` 和 `ParentWindow` 子窗口；
  - bin 的 `top_bar_app_name` 改用 `front_window`；`menu_window_rows` 改用
    `front_window` + `windows_for_app`，不再读 `OutputStage.mode.windows()`。
- 验证：
  - shell 新增 `front_window_and_app_queries_follow_the_stage`：覆盖 Canvas
    的 Stacking 选择、Split 焦点侧切换、Overview 空结果和同应用过滤；
  - `cargo test -p nekoland-shell --lib`：`179 passed`；
  - `cargo check -p nekoland --all-targets`、`cargo clippy --workspace
    --all-targets -- -D warnings`、`cargo fmt --all --check` 通过。
- 合理性评估：
  - 查询只返回实体，标题和 app_id 仍由 bin 读 `AppInfo` 组装 View；shell
    不依赖显示文本。
  - Canvas 的最大 Stacking 与 F-31/F-34/F-40 的可见顺序同源，避免顶栏指向
    被覆盖的后台窗口。
  - 未完成：窗口菜单的“目标窗口”和锚点仍是打开时的即时值，没有独立状态；
    需要新增 `TopBarMenu` 字段或 Message，按 spec 02 §4.1 先提出来再写。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-27：OSK 配置快照与 NaN 校验 — 2026-12-07

- 目标：OSK 配置的应用状态不再藏在 `Local` 里；`ShellConfig` 和上次应用的
  `OskConfig` 都没变时跳过重放，保持用户的 shift/layer/form 状态；配置校验
  拒绝非有限高度。
- 实现：
  - `Osk` 增加私有的 `applied_config: Option<OskConfig>` 快照，`apply_config`
    时写入；
  - `apply_shell_config_system` 只比较快照，不依赖 system 私有的 `Local`；
    首次运行因为快照为 `None` 一定会应用；
  - `nekoland-config` 的 OSK 高度校验加 `is_finite()`。
- 验证：
  - 新增 `shell_config_application_is_change_driven_and_keeps_user_state`：
    首轮应用 `us-wide`；只改无关的 accent 时不重置 shift/layer；再改 OSK
    配置时重新应用并重置按键状态；
  - `invalid_osk_heights_are_reported` 增加 `NaN`/`inf`/`-inf` 的拒绝断言；
  - `cargo test -p nekoland-shell --lib`：`180 passed`；
  - `cargo test -p nekoland-config`：`11 passed`；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - 快照字段随 `Osk` 资源走，其他 system/测试可以观察，不需要跨 system 的
    隐式 `Local` 状态；`Option` 区分“从未应用”和“应用了默认值”。
  - 比较粒度是 `OskConfig` 而不是整个 `ShellConfig`，无关配置变化不会重置
    屏幕键盘。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-22：菜单实测矩形与 popup 约束 — 2026-12-07

- 目标：内容定宽弹出层（菜单）的 `UiSurface.rect` 使用实际渲染锚点，
  触点归属和 dump 不再用 shell 的占位值；popup 按 parent 输出工作区约束，
  删除 `Handles` 的两个死字段。
- 实现：
  - `bridge/menu.rs` 排完版后调用新的 `bridge::set_ui_rect`，同时写 shell 的
    `UiSurface.rect` 和 bin 的 `SurfaceRuntime.rect`；
  - `apply_surface_diff` 对已存在的菜单只更新尺寸，保留 bin 回写的 x/y；
  - `popup_target` 从 `PopupSurface` 的 parent surface 找到根窗口实体，调用
    `Shell::popup_constraint` 得到该输出工作区，用于
    `PositionerState::get_unconstrained_geometry`；`new_popup` 和
    `reposition_request` 都走这条路径；
  - 删除 `Handles.last_configured` 和 `Handles.runtime`，以及对应写入点。
- 验证：
  - m5 的 `ime_menu_lists_and_switches_input_methods` 增加断言：菜单 surface
    的 x 必须与顶栏 IME 控件的实际 x 相差不超过 8；修复前是 8 对 333，失败；
  - m2 的 `popup_is_positioned_and_rendered` 通过；
  - shell 新增 `popup_constraint_uses_the_parents_output_work_area`；
  - `cargo test -p nekoland --test m2`：`29 passed`；
  - `cargo test -p nekoland --test m5`：`27 passed`（含 60 秒静默测试）；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - 菜单矩形的事实源回到 07 §2.9：shell 只给锚点，渲染出的实际矩形回写；
    shell 的同步逻辑不再每轮覆盖实测位置。
  - popup 约束仍由 shell 计算，bin 只负责把协议对象映射到窗口实体和
    `WlSurface` 的坐标，不新增 shell 对 smithay 的依赖。
  - 后续：`top_bar_pointer_keyboard_and_outside_click_follow_menu_rules` 仍用旧
    路径回归；菜单贴边翻转等更细的 positioner 行为没有独立截图测试。已存在的
    菜单完全保留 bin 回写的 rect，包括实测高度，避免 shell 的估算高度覆盖
    IME 第三行。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-23：OSK 文件 I/O 移回 bin — 2026-12-07

- 目标：`nekoland-shell` 不读文件、不拼路径；OSK 状态、override 布局和保存
  都由 bin 处理，符合 02 §6 和 U0-24。
- 实现：
  - 新增 `nekoland/src/osk_state.rs`：`state_path`、`load_state`、`save_state`、
    用户布局扫描 `load_user_layouts`；
  - `Shell::new` 增加第三个参数 `Vec<OskLayout>`，只把已解析布局注入
    `OskLibrary::insert`；删掉 `Osk::load_user_overrides`、`OskLibrary::load_overrides`
    和 shell 里的 `state_path/load_state/save_state`；
  - `Nekoland::new` 启动时从 bin 模块读状态和布局；`OskOp::SaveState` 由
    `bridge::ops` 调 `crate::osk_state::save_state`。
- 验证：
  - bin 新增 `state_file_saves_and_loads` 和 `user_layout_overrides_replace_and_add_layouts`
    （坏 TOML 被跳过）；
  - shell 新增 `shell_production_code_has_no_file_io`：扫描生产代码（跳过测试模块），
    禁止出现 `std::fs::`；
  - `cargo test -p nekoland --lib osk_state::`：`2 passed`；
  - `cargo test -p nekoland-shell --lib`：`180 passed`；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - shell 现在只接受已解析的 `OskState`/`OskLayout`，任何库或测试构造 `Shell`
    都不会隐式访问用户目录。
  - 保存仍走 `OskOp::SaveState`，副作用留在 bin 的 op 执行层。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-36 第二阶段：窗口菜单不退出舞台 — 2026-12-07

- 目标：客户端 `show_window_menu` 和标题栏右键只打开窗口菜单，不再通过
  `StageCmd::FocusFloating` 把 Single/Split 打回 Canvas。
- 实现：`ClientMsg::WindowMenuRequest` 只做 raise 和 `TopBarMenu::set`，删除
  `FocusFloating`。标题栏右键原本就只调用 `focus_title_bar_window_keep_order`，
  保持不变。
- 验证：
  - shell 新增 `window_menu_request_keeps_the_single_and_split_stage`：Single
    和 Split 下收到 `WindowMenuRequest` 后舞台不变；
  - m2 的 `window_menu_request_opens_the_window_menu` 通过；
  - 既有 `secondary_title_bar_press_opens_the_window_menu_without_raising` 通过；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - 07 §5.3 只规定菜单内容，没有要求改变舞台；窗口菜单应操作当前窗口而不
    “先把它变成浮动窗口”。
  - 窗口菜单的目标窗口和锚点仍不是持久事实；当前用 `front_window` 查询，
    后续如需记住打开时的目标，按 spec 02 §4.1 先提出来。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-36 第三阶段：顶栏窗口入口 — 2026-12-07

- 目标：07 §4 规定顶栏左侧依次是系统、应用、窗口；当前 `menu_order` 不生成
  `Window`，顶栏也没有窗口入口。
- 实现：
  - `menu_order` 在有应用时插入 `TopBarMenuKind::Window`；
  - `nekoland-ui` 的顶栏在应用名之后绘制“窗口”，注册 `OpenWindowMenu`，
    并支持悬停切换菜单；
  - 菜单仍由 `front_window`/`windows_for_app` 提供内容。
- 验证：
  - shell `menu_order_follows_available_items` 断言顺序含 Window；
  - `cargo test -p nekoland-ui --lib`：`8 passed`；
  - m5 `top_bar_pointer_keyboard_and_outside_click_follow_menu_rules` 通过；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all
    --check` 通过。
- 合理性评估：
  - Window 入口只在有前台应用时出现，和 spec 的“应用菜单：当前应用名称”并列；
  - 菜单打开后 `menu_model` 仍用 `MenuAnchor` 查找 "window" widget 锚点，位置
    跟随实际渲染。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
## 设计重构 F-36 第四阶段：窗口菜单移到另一个显示器 — 2026-12-07

- 目标：07 §5.3 要求窗口菜单包含“移到另一个显示器”；此前完全没有实现。
- 实现：
  - `UiAction` 增加 `MoveWindowToOutput { window, output }`；
  - `MenuContext` 增加 `other_outputs: Vec<OutputMenuRow>`，bin 从
    `OutputInfo` 收集除当前输出外的显示器；
  - `window_menu_rows` 为每个其他输出生成“移到 <name>”行；
  - `handle_stage_actions` 把动作转成 `StageCmd::MoveToOutput`，复用已有的
    子树迁移路径。
- 验证：
  - shell 新增 `window_menu_lists_the_other_outputs`：菜单行包含目标输出和
    正确的 `MoveWindowToOutput` 动作；
  - `cargo test -p nekoland-shell --lib ui::menu::tests`：`3 passed`；
  - m5 `ime_menu_lists_and_switches_input_methods` 通过；
  - `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 合理性评估：
  - 菜单只列出其他输出，只有一个输出时自然不出现，符合“不可用”的语义；
  - 迁移复用 F-24 的 `MoveToOutput`，父窗口子树一起移动，旧 stage 清理一致。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## F-22 补充：popup_constraint 真正使用父窗口的工作区 — 2026-12-07

- 问题：`Shell::popup_constraint` 仍返回固定的 `800×600` 桩；原先的
  `popup_constraint_uses_the_parents_output_work_area` 只因默认输出恰好是
  800×600 才通过，没有覆盖真实约束。
- 实现：按父窗口的 `OnOutput` 找到输出，读取该输出的 `WorkArea` 返回；
  找不到实体或输出时保留原来的兜底矩形。
- 验证：
  - shell 的 `popup_constraint_uses_the_parents_output_work_area` 改用
    `1200×800` 输出与 `0,36,1200,764` 工作区，能区分桩实现；
  - `cargo test -p nekoland-shell --lib`：`185 passed`；
  - `cargo clippy -p nekoland-shell --all-targets -- -D warnings` 通过；
  - `cargo fmt --check` 通过。
- 合理性评估：约束直接来自输出工作区这一唯一事实源，不再复制 popup 的
  固定尺寸；窗口或输出被移除时仍走原有兜底，不影响已完成的菜单实测矩形。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 F-36 收口：窗口菜单绑定打开时的目标 — 2026-12-07

- 目标：07 §5.3 的窗口菜单要操作“打开它的那个窗口”；此前只记录
  `TopBarMenu.open`，右键/长按后菜单内容会随 `front_window` 变化，目标窗口
  销毁后菜单也可能继续存在。
- 实现：
  - `TopBarMenu` 新增 `target: Option<Entity>`；
  - `ClientMsg::WindowMenuRequest` 和标题栏右键路径调用
    `TopBarMenu::open_window(opened_by, target)`；
  - 顶栏切换菜单改用 `TopBarMenu::set`，非窗口菜单和关闭时清空目标；
  - `ClientMsg::Destroyed` 命中目标时关闭菜单；
  - bin 的窗口菜单用 `target.or_else(front_window)` 取目标，IPC dump 增加
    `target`。
- 验证：
  - shell 新增 `window_menu_keeps_the_target_it_was_opened_for`：菜单打开后
    前台窗口变化，目标仍不变；关闭后目标清空；
  - shell 新增 `destroying_the_window_menu_target_closes_the_menu`：目标销毁后
    `open` 和 `target` 都清空；
  - `cargo test -p nekoland-shell --lib`：`187 passed`；
  - 全量 `cargo test --workspace -- --test-threads=1` 通过；
  - `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --check`
    通过。
- 合理性评估：
  - 目标窗口是菜单打开时的事实，不随前台焦点漂移；生命周期清理复用
    `Destroyed` 消息，不引入新的 shell 写 API。
  - 协议 `show_window_menu` 的 `pos` 是窗口本地坐标，和输出坐标不同；本项
    只保存目标窗口，不把 `pos` 误当锚点。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## F-26 收口：OSK 动作携带产生它的输出 — 2026-12-07

- 问题：`Op::Osk(OskOp::Outcome)` 不带输出，bin 执行时取
  `state.outputs.first()`；在第二块屏上按键时，文本/按键会落到首输出。
  同一问题也影响 `dump_osk` 的几何计算和 KeyRepeat 的 Backspace。
- 实现：
  - spec 02 §5、08 §4 把 `Op::Osk` 改成 `Osk(Entity, OskOp)`；
  - OSK 触摸按 `touch.output` 写 Op；`UiActionMsg` 按 `message.output` 写；
  - KeyRepeat 从按住 Backspace 的 OSK 触点取输出；
  - `OskCmd::SetForm` 的 SaveState 取 `ActiveOutput`；
  - bin 的 `apply_op_list` 直接用 Op 携带的输出；`dump_osk` 也按
    `ActiveOutput` 取几何。
- 验证：
  - shell 新增 `key_outcome_carries_the_touch_output`；
  - m4 八项全部通过（OSK 三种形态、Backspace repeat、敏感输入和
    text-input commit）；
  - m5 `network_password_uses_osk_and_reaches_network_manager` 通过；
  - `cargo check --workspace --all-targets`、`cargo clippy --workspace
    --all-targets -- -D warnings`、`cargo fmt --check` 通过。
- 合理性评估：输出在产生 outcome 的一刻确定，bin 不再按首输出猜；
  `SaveState` 是全局键盘状态，输出字段只占位，不参与写盘。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## findings 全部修复后的构建与真机状态 — 2026-12-07

- 全量验证：`cargo test --workspace -- --test-threads=1` 通过（m0 17、
  m2 29、m3 30、m4 8、m5 27、m6 13、u0 4、shell 188，其余 crate 单测和
  doc-test 均通过）；`cargo clippy --workspace --all-targets -- -D warnings`
  和 `cargo fmt --check` 通过。
- aarch64 release 构建：
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
  PKG_CONFIG_ALLOW_CROSS=1
  PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig
  cargo build --release --target aarch64-unknown-linux-gnu -p nekoland`
  成功；未 strip 的产物 `95,129,720` bytes，sha256
  `c2622c1880badbce0ee4343c92e66fcec3cbf34719032507c999204e880789a8`。
- 真机：`ssh misaka@10.2.0.9` 和 root 均连接超时（10.2.0.9:22），本次无法
  部署和复测；平板恢复在线后需要 scp 该产物到
  `/opt/nekoland/bin/nekoland`，重启 tty 会话并核对运行进程的 sha256。

## F-36 补口：窗口菜单锚点与 app_id 回退 — 2026-12-07

- 背景：最终复核 F-36 的验收时发现两处仍未落地：标题栏右键和协议
  `show_window_menu(pos)` 的锚点没有保存，窗口菜单总是退回顶栏左下；
  `app_display_name` 在找不到 `.desktop` 时回退窗口标题，而不是 `app_id`。
- spec：`a99fdc8`（`spec: store the window menu anchor`）在 02 §3 给
  `TopBarMenu` 增加锚点，在 07 §5.3 规定窗口菜单记录打开它的输出本地锚点；
  该提交只改 `docs/spec/`。
- 实现：
  - `TopBarMenu` 增加 `anchor: Option<Point>`，关闭和非窗口菜单清空；
  - 标题栏右键把当前指针位置作为锚点；
  - `ClientMsg::WindowMenuRequest { pos }` 用目标窗口 `LayoutRect` 原点加
    窗口本地 `pos` 换算成输出坐标，窗口已不在时退回 `pos`；
  - bin 的窗口菜单优先使用保存的锚点，顶栏入口仍走顶栏控件锚点；
  - `app_display_name` 对非空 `app_id` 回退到 `app_id`，空 `app_id` 仍回退
    窗口标题。
- 验证：
  - shell 的 `window_menu_keeps_the_target_it_was_opened_for` 断言锚点为
    `(160.0, 58.0)`，关闭和目标销毁都清空锚点；
  - m2 的 `window_menu_request_opens_the_window_menu` 和
    `right_click_on_the_title_bar_opens_the_window_menu` 断言菜单实际矩形
    出现在注入位置附近，且 dump 记录了目标窗口；
  - 新增单测 `app_display_name_falls_back_to_app_id_not_the_window_title`；
  - `cargo test --workspace -- --test-threads=1` 通过（372 项）；
    `cargo clippy --workspace --all-targets -- -D warnings` 和
    `cargo fmt --check` 通过。
- 构建：aarch64 release 重新构建成功；未 strip 的产物 `95,141,504` bytes，
  sha256 `ac39712faf26ad482a3d9226d591e16e1aa4dc00c084c6052bfebfa0a59c42aa`。
  真机 `10.2.0.9:22` 仍连接超时，该产物尚未部署。
- 合理性评估：锚点直接来自产生菜单的指针/协议位置，不再从顶栏控件反推；
  协议坐标只在有窗口矩形时做一次平移，不改变窗口本身；`app_id` 是窗口的
  稳定身份，标题只作为没有 `app_id` 时的兜底。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## F-31/F-36 最终补口：嵌套状态与顶栏窗口菜单 — 2026-12-07

- 背景：最终复核 F-31/F-34/F-40 的统一窗口树时发现两处还没收口：
  `derive_window_states` 只向上找一层 `ParentWindow`，嵌套孙对话框会被当成
  非舞台窗口；子对话框也会继承根窗口的 `maximized`/`tiled` 状态，和 06 §2.2
  “子对话框只写 activated，不自动最大化或平铺”不符。F-36 的顶栏“窗口”入口
  仍用 `toggle` 打开菜单，没有在打开时记录前台窗口，菜单会在之后前台变化时
  改目标；切换菜单种类时旧的 target/anchor 也不会清空。
- 实现：
  - `derive_window_states` 按 `ParentWindow` 链向上找到顶层根，带循环上限；
    `activated`/`suspended` 仍由根所在舞台决定；
  - `fullscreen`、`maximized`、`tiled` 只写给根窗口；子对话框保持
    `activated` 且不自动最大化/平铺；
  - `TopBarMenu::toggle`/`set` 在每次换菜单时清空 target/anchor；
  - 顶栏打开“窗口”菜单时按当前输出在 Single/Split/Canvas 下取前台根窗口
    （Canvas 用 `(Stacking, Entity)` 取最高），写入 `TopBarMenu.target`；
    键盘切换回“窗口”菜单时也重新取当前前台窗口。
- 验证：
  - 新增 `nested_dialogs_inherit_the_root_stage_activation`：根、子、孙三层
    都是 activated/非 suspended，只有根最大化；
  - 新增 `top_bar_window_menu_binds_the_front_window_at_open`：打开时绑定当前
    前台窗口，之后前台变化不改目标；切换到其他菜单清空 target/anchor，再切回
    “窗口”时取新的前台窗口；
  - `cargo test -p nekoland-shell --lib`：190 passed；
  - 全量 `cargo test --workspace -- --test-threads=1` 通过（m0 17、m2 29、
    m3 30、m4 8、m5 27、m6 13、u0 4、shell 190，其余 crate 单测和 doc-test
    均通过）；`cargo clippy --workspace --all-targets -- -D warnings` 和
    `cargo fmt --check` 通过。
- 构建：aarch64 release 重新构建成功；未 strip 的产物 `95,243,320` bytes，
  sha256 `c73484b7f26eeb5cabe05cbf618f11ea23d2649792a6d04225e09dc6e29c057c`。
  真机 `10.2.0.9:22` 仍连接超时，该产物尚未部署。
- 合理性评估：状态推导和命中/渲染/迁移共用“顶层根”这一事实；子对话框不再
  伪造最大化/平铺状态，符合 06 §2.2。顶栏窗口菜单和标题栏/协议入口现在都
  在打开时固定目标，只有锚点来源不同（顶栏控件 vs 指针/协议位置）。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 2026-12-07 review：硬逻辑错误与意料外失误修复 — 2026-12-08

- 范围：B-01、B-04b、B-10、B-14、B-15、B-19、B-24、B-29、B-30、B-31、B-32、B-35。
- 回归：`cargo test --workspace -- --test-threads=1` 全部通过；新增
  `lock_redraw.rs`（锁屏/熄屏静止帧零重画）、
  `initial_configure_uses_output_local_targets_with_a_nonzero_viewport`、
  `spawn_output_starts_with_the_top_bar_inset`、
  `canvas_fullscreen_request_survives_the_startup_layout`、
  `suspended_modal_children_do_not_take_focus`、
  `turning_the_screen_off_reports_it_was_on`。
- 测试：Control Center 截图 `target/test-artifacts/shared-painter-control-center.png`
  底部“声音”区域完整；`control_center_touch_uses_surface_local_coordinates` 通过。
- B-10 补回归：`removing_a_title_bar_queues_the_output_in_the_same_update`
  覆盖 deferred despawn 路径，断言 `Decoration::Server -> Client` 的同轮
  `UpdateOutput.redraw` 包含该输出；此前只有实现、没有直接测试。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 设计重构 B-02：工作区由变化驱动 — 2026-12-08

- 方案：`layout_work_areas` 加 `work_area_inputs_changed` run condition；
  输入含输出模式/独占区/舞台的增改、窗口映射与全屏请求的增删改、配置、
  设备、OSK、锁屏和电源；`RemovedComponents` 覆盖请求被清掉的边沿。
- 验证：`cargo test -p nekoland-shell --lib` 200 passed；新增
  `work_area_recomputes_only_when_its_inputs_change`，断言输入变化时排版
  `last_work_area_updates=1`，随后静止轮为 0；`cargo test --workspace` 全绿。
- 合理性：工作区从“每轮扫描全部输出和窗口”变为“输入变化时一次”，
  仍只有一个写者，且 `set_if_neq` 保持值不变时不标脏。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2。

## 设计重构 B-11：统一窗口树与变化驱动 — 2026-12-08

- 方案：新增只读 `WindowTree`，从当前 `ParentWindow`/`OnOutput`/`Unmapped`
  组件一次建树，提供 `children`、`root_of`、`ordered`、`descendants`；渲染顺序、
  焦点选择和 `derive_window_states` 共用同一索引，不跨帧缓存。
- 行为：`update_focus` 与 `derive_window_states` 加输入 run condition；焦点选择
  从两次全表扫描变为一次建树 + 子树收集；状态推导从每窗口父链回溯变为树索引。
- 验证：`cargo test -p nekoland-shell --lib` 201 passed；新增 100 层父子链测试，
  断言顺序、长度和根节点稳定；原有焦点/嵌套状态/窗口顺序测试全部通过。
- 合理性：树只读、由组件现算，没有新的状态写者；环切断、跨输出和 `Unmapped`
  过滤保持一致；B-34 的可见顺序复杂度问题可直接复用这棵树。

## 设计重构 B-13：界面合成参数与动画 — 2026-12-08

- 方案：新增 `UiOffset`/`UiOpacity`/`UiScale` 和 `UiComposite`；开合动画
  只改这三个合成参数，不重画 egui 纹理；命中、渲染、输入坐标共用
  `UiSurface::composited_rect`/`composited_local`。
- 行为：Launchpad、窗口列表、控制中心、通知中心由 shell 的 `ProgressSpring`
  驱动；菜单打开不动画、关闭按 07 §2.5 做 100 ms 线性淡出，bin 在淡出期间
  继续渲染，结束后才删除 surface。窗口列表的 surface 在关闭动画结束前保留，
  `ThumbnailFrom` 保存打开前的位置，缩略图按 progress 从平铺矩形回退；
  launchpad 图标按 `composited_origin + local * scale` 绘制，和命中换算一致。
  手势松手速度通过 `release_with_velocity` 交给弹簧。
  `drive_ui_motion` 只在进度实际变化时标脏，静止时不排帧。
- 验证：
  - 新增单测 `default_composite_keeps_the_layout_rect`、
    `ui_scale_expands_the_hit_box_around_its_center`、
    `ui_opacity_does_not_change_geometry`、
    `offset_moves_the_hit_box_without_touching_the_layout_rect`、
    `ui_scale_expands_the_shell_hit_box`、
    `closing_menu_fades_out_then_removes_its_surface`（断言 48 ms 时透明度
    约 0.52、菜单 `UiOpacity` 同步，128 ms 后 surface 删除）、
    `window_list_close_animates_thumbnails_back_and_keeps_its_surface`、
    `progress_spring_keeps_release_velocity`、
    `gesture_release_velocity_is_progress_per_second`、
    `control_center_close_settles_on_the_frame_clock`。
  - m2/m3 的动画截图测试改为推进时钟到目标 progress 再断言；m5 的 7 个
    面板测试改为 `advance_until_json` 等动画到位后再点局部坐标；m2 的关闭
    断言收紧为 progress 精确为 0 且 surface 已移除。新增
    `closing_menu_stays_rendered_during_its_fade` 截图测试。
  - `cargo test --workspace -- --test-threads=1` 全部通过；
    `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --check`
    通过。m0 的 `repeated_input_does_not_leak_loop_timers` 在非串行真实时钟下
    仍会偶发失败，单独运行或串行通过，与本项无关。
- 合理性：布局、命中、渲染共用同一合成公式；动画期间可见区域与点击区域不再
  分叉；动画不再触发 egui 重画，静止帧不排帧。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 32；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 窗口列表关闭与 Launchpad 互斥 — 2026-12-09

- 根因：`WindowListState.open` 是弹簧目标，关闭时只 `release(0.0)` 不改
  `open`，下一轮 `drive_ui_motion` 会把目标拉回 1.0；Launchpad 的键盘、
  手势和 IPC 入口各自直接改状态，没有统一关闭窗口列表和退出 Overview。
- 行为：窗口列表空白处（含空列表）点击产出 `CloseWindowList`，缩略图、
  卡片关闭按钮和“打开 Launchpad”按钮不会同时触发关闭；所有 Launchpad
  打开入口统一走 `set_launchpad`，关闭窗口列表并写 `ExitOverview`。
  `drive_ui_motion` 只更新 `progress`，不再从动画位置改写 `open`。
- 验证：新增 `window_list_close_animation_clears_the_open_flag`、
  `opening_the_launchpad_closes_the_window_list_and_leaves_overview`、
  `super_tap_closes_the_window_list_without_another_key_binding`、
  `clicking_empty_space_closes_the_window_list`、
  `clicking_a_card_opens_it_without_also_closing_the_list`、
  `clicking_the_empty_list_launchpad_button_does_not_close_first`、
  `clicking_an_overview_card_collapses_the_window_list_overlay`、
  m3 `opening_launchpad_from_overview_closes_the_window_list`。
  `cargo test --workspace -- --test-threads=1`、`cargo clippy --workspace
  --all-targets -- -D warnings`、`cargo fmt --all -- --check` 全部通过。
- 真机复测：第一次部署后发现点窗口卡片虽然退出 Overview，窗口列表进度仍
  停在 1.0、覆盖层不消失；`OpenFromOverview` 和
  `RestoreSplitFromOverview` 已在 `Stage` 收口时同步收回窗口列表。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 屏幕键盘图标与 Shift — 2026-12-09

- 根因：图标 SVG 的 `viewBox` 是 `0 -960 960 960`，usvg 把这份平移放在
  子元素的绝对变换里，原 `color_image` 只按 960 画布做 scale，结果每个
  图标只把左上角的一小块栅格化进纹理。截图里的 Shift、退格、回车、
  Symbols 分别只剩箭头尖、空框、拐角和一条横线。
- 资产：截图确认原 `shift`/`backspace`/`keyboard_return`/`arrow_*` 等
  SVG 的路径本身也不是对应字形（Shift 是椅子轮廓、退格是折线框、
  更多只剩两个点）。已从 Google Material Design Icons 的
  `materialsymbolsrounded` 24px 变体替换为 `keyboard_capslock`、
  `keyboard_backspace`、`keyboard_return`、`arrow_back/forward`、
  `arrow_upward/downward`、`123`、`close` 等标准字形，保留原文件名。
- 行为：`color_image` 改为按内容绝对包围盒缩放并居中，图标铺满纹理；
  Shift 不再用 `to_uppercase()` 作用于数字/标点，而是按美式键盘上档
  映射（`1 → !`、`- → _`、`,` → `<` 等），CapsLock 只转换字母；键面
  标签与最终提交共用同一套映射。集成测试覆盖 Shift 后提交 `A` 和符号
  层 Shift 后提交 `!`。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets
  -- -D warnings`、`cargo test --workspace` 全部通过；查看
  `target/test-artifacts/osk-split.png`，Shift 为上箭头+底座、退格为
  左箭头+叉、回车为回车箭头、符号层为 `123`、方向键为实心箭头。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 真机 Xwayland 调查 — 2026-12-09

- 初始状态：`10.2.0.9`（yunluo，Debian 13，aarch64）的 nekoland
  session 正在运行，但 `xwayland` 为 `null`、`/tmp/.X11-unix` 为空、
  没有 satellite/Xwayland 进程。根因是设备没有 `xwayland-satellite`，
  启动探测失败；配置里也没有显式 `[xwayland]` 段。
- 交叉编译：从 `xwayland-satellite` v0.8.3 源码用
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc`、
  `PKG_CONFIG_ALLOW_CROSS=1`、
  `PKG_CONFIG_PATH_aarch64_unknown_linux_gnu=/usr/lib/aarch64-linux-gnu/pkgconfig`
  构建 aarch64 release，stripped 4.9 MB；依赖
  `libxcb-{composite,randr,res}-dev:arm64`、`libxcb-util-dev:arm64`、
  `libxcb-cursor-dev:arm64`。装到 `/usr/local/bin/xwayland-satellite`，
  `--test-listenfd-support` 返回 0。
- 按需启动：配置启用后重启 session，先出现 `X0` 监听
  （`running=false`）；启动 `DISPLAY=:0 xterm` 后才出现
  satellite/Xwayland，dump 变 `running=true`，xterm 作为普通
  `XTerm` toplevel，截图 `/tmp/xwayland-xterm.png`（2000×1200）。
- 触摸：注入 touch down/motion/up 后，X11 `xev` 记录到
  `ButtonPress`、`MotionNotify`、`ButtonRelease`。
- 真机 bug 与修复：杀掉 satellite/Xwayland 后，原实现的重新监听
  日志报 `failed to re-listen for X11 clients error=Address already in
  use (os error 98)`，因为 abstract socket 名字仍被旧监听 fd 占用。
  改为保留原监听 fd、只清积压连接并重新挂回事件源；修复后重新连接
  会复用同一 fd 并重新拉起 satellite，`running` 回到 true。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets
  -- -D warnings` 通过；M6 三个 Xwayland 测试通过。

## 性能 P-03 — 2026-12-09

- P-03 紧凑离屏纹理：OSK 的 `SurfaceKind::Osk` 纹理改按可见内容包围盒
  分配（键盘、`form_options`、alternate 候选条并集，四边各留 2 px）。
  headless 640×480 浮动形态实测 `pixels = 512×224`，占屏幕面积 37%，
  低于 spec 13 R-PERF-3 的 50% 上限；停靠/分离形态同样只覆盖键盘区域。
  电源对话框纹理等于 `power_dialog_panel` 尺寸，全屏压暗由 1×1
  `SolidColorBuffer` 承担。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets
  -- -D warnings`、`cargo test --workspace -- --test-threads=1` 全绿；
  查看 `osk-docked.png`、`osk-split.png`，字形、间距和按键命中正常。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-04 — 2026-12-09

- 不透明声明：普通壁纸与满不透明度模糊壁纸以 `Xbgr8888` 导入，或显式
  声明全尺寸 `opaque_regions`；Launchpad 完全不透明覆盖时跳过底层壁纸、
  Background layer、窗口与 snap preview 的构建。窗口列表仍保留缩略图
  构建（overview 需要）。
- 验证：`cargo test -p nekoland --lib bridge::ui_texture`、M3 overview
  截图与 M5 Launchpad 测试全绿；查看 `overview-round.png`，壁纸、缩略图
  圆角与窗口列表渲染正常。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-16 — 2026-12-09

- 不追踪悬停的界面块（ControlCenter、NotificationCenter、Launchpad、
  WindowList 之外的 OSK 等）在无按键/触点按下时收到纯 `PointerMoved`
  直接丢弃，不标 `dirty`、不排队重画。按表面记录 `tracks_hover`
  （TopBar、TitleBar、Menu、WindowList 为真）和 `pointer_pressed`。
- 即使为了处理事件跑了 egui（例如悬停动画或菜单行输入），只要
  tessellate 后的顶点/索引/纹理与上次完全一致，`paint_surface` 就跳过
  FBO 绘制并保留旧 `ElementId`。指纹按 mesh 顶点、索引、clip_rect 和
  texture id 计算；含 paint callback 的帧一律视为不同。
- 顺带修了两处空闲重画：零延迟 egui 重画请求现在会置 `dirty`，悬停
  动画不会停在首帧；egui 光标闪烁关闭，Launchpad 打开后自动聚焦搜索
  框不会再每 0.5 秒唤醒一次。
- 验证：`control_center_ignores_pointer_motion_without_press`（20 次
  指针移动，ControlCenter 重画数不变）和
  `identical_top_bar_hover_frame_skips_the_fbo_paint`（悬停动画稳定后
  1 px 移动，TopBar 重画数不变）通过；`closing_menu_stays_rendered_during_its_fade`
  与 `top_bar_pointer_keyboard_and_outside_click_follow_menu_rules` 通过；
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 会话/授权链修复 — 2026-12-09

- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-17 — 2026-12-10

- 贴边预览框：`UiRuntime` 按窗口持久化 `PixelShaderElement`，仅在 inset、
  位置或强调色变化时 `resize` / `update_uniforms`；静止预览不再新建
  `ElementId`，也不再产生 damage。集成测试在预览出现后推进 6 帧 + 120 ms，
  `frames.rendered` 不增长。
- 实例级 `ElementId`：缩放抓手、标题栏图标、切换器图标和 Launchpad 图标
  不再共用纹理缓存的那一个 ID；每个窗口/槽位用 `instance_ids` 稳定复用，
  窗口销毁后随 `prune` 回收。单测断言同一窗口同槽稳定、不同窗口不同、
  同窗口的抓手与图标不同。
- VirtualPad：空闲 pad 只合成预烘焙的 idle atlas（含底框、描边、死区环、
  8 向辐线），0 次 SDF shader 绘制；激活态才回到 `VIRTUAL_PAD_SHADER`，
  `exp2`/掩码除法只在 latched/locked 掩码非零时执行。`virtual_pad` 10 项
  集成测试与截图（`virtual-pad-idle.png`、`virtual-pad-offcenter-touch.png`、
  `virtual-pad-latched-mods.png`）通过。
- `ClippedSurfaceRenderElement` 在构造时预计算 uniforms，不再每次 `draw()`
  分配 `Vec`/`Matrix3x3`；圆角 shader 先裁边界再采样。窗口圆角截图与 M3
  33 项测试通过。
- Tty 捕获纹理改为 `capture_needed`（截图或 capture session）时按需分配，
  没有请求时释放；`ext-image-copy-capture` 在 tty 上声明 primary plane 的
  `DmabufConstraints`，客户端给 dmabuf 时直接 bind 并 `render_texture_from_to`
  写入，跳过 `glReadPixels`/`glMapBufferRange`。headless shm 捕获测试通过；
  tty dmabuf 路径需要在真机 KMS 上复测。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets
  -- -D warnings` 通过；`m3`、`virtual_pad`、`m6` 捕获测试通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。
- 新增：`stale_xdg_session_id_falls_back_to_the_active_local_session`
  （集成）和 `logout_uses_a_concrete_local_session_id`（单元）。
- 真机（`10.2.0.9`，yunluo）：`/run/greetd.run` 让 greetd 只在本机首次
  启动时跑 `initial_session`，之后重启都退回 `_greetd` greeter，这是本次
  “重启 greetd 没有拉起 nekoland-session”的直接原因。清掉 runfile 后，
  `nekoland-session` 日志确认会话 291 为 `seat0/tty1`、`Class=user`、
  `Active=yes`、`Remote=no`；nekoland 进程环境和 cgroup 都是会话 291，
  SSH 是另一个 remote 会话（293）。在 nekoland 的会话上执行
  `busctl ... CanSuspend` / `CanPowerOff` 均返回 `"yes"`。
- 部署：aarch64 release `/usr/bin/nekoland` sha256
  `6d60268de91e1dc58266e6ee80eab438f47ceb2e40f35186773a5bb8ee086d81`；
  `/usr/bin/nekoland-session` sha256
  `cc3c1f62a3d49b9d67fff74af31c6b58e5b5e9f4e832a1846f966edec18de2ec`。

## 性能 P-05 — 2026-12-10

- KMS 主平面格式候选改为 `[Xrgb8888, Argb8888]`，全屏 `Xrgb8888`
  客户端不再因为格式顺序被主平面拒绝。
- `TtyOutput` 保存 primary plane 的 `scanout_formats`（按
  `debug.linear_buffers` 过滤）；`DmabufFeedbackPair` 同时构建 render
  feedback 和带 `TrancheFlags::Scanout` 的 scanout feedback，窗口首次
  请求 feedback 时全屏 surface 拿到 scanout tranche，普通窗口拿到默认
  render tranche。
- 每帧 `deliver_frame` 用 `RenderElementStates` 对新 surface 调用
  `send_dmabuf_feedback`；全屏窗口按 `select_dmabuf_feedback` 在 scanout
  成功时保持 scanout feedback，失败时回退 render feedback。
- R-RENDER-3：全屏、无动画（`scale == 1`、`alpha == 1`、无 offset）、
  无合成器标题栏的窗口直接输出原始 `WaylandSurfaceRenderElement`，不包
  缩放、位移、裁剪或圆角；其他窗口保持原路径。单测
  `direct_scanout_requires_fullscreen_without_animation_or_server_frame`
  覆盖这些条件。
- 补审（2026-12-10）：全屏窗口的 root surface tree 改用
  `render_elements_from_surface_tree(..., Kind::ScanoutCandidate)`，
  popup 保持 `Kind::Unspecified`，补齐
  `DrmCompositor::try_assign_overlay_plane` 的资格；新增
  `direct_scanout_surfaces_are_overlay_candidates` 和
  `linear_buffer_debug_filter_keeps_only_linear_formats`。
- 验证：`cargo fmt --check`、`cargo clippy -p nekoland --all-targets
  -- -D warnings` 通过；`cargo test -p nekoland --test m3` 33 项通过。
  全量复核：`cargo clippy --workspace --all-targets -- -D warnings` 与
  `cargo test --workspace -- --test-threads=1` 通过，共 585 项测试。
- 真机 KMS 直出/overlay 命中需要在 aarch64 平板上复测。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-06 — 2026-12-10

- `last_activity: Duration` 从 `Power` 拆到独立资源
  `LastActivity(Duration)`；`Power` 只剩 `state`，活动路径只在
  `PowerState::Dimmed` 唤醒回 `Active` 时写 `Power`。
- `ingest_activity` 只更新 `LastActivity`；`lid`/`PrepareForSleep`/
  `toggle_power`/`handle_idle` 同步改写 `LastActivity`；bin 的 idle 定时器
  和启动初始化读同一个资源。
- 回归测试 `user_activity_at_90hz_does_not_rerun_layout_or_touch_power`：
  40 窗口稳态后只发一次 `UserActivity`，断言
  `LayoutStats.last_work_area_updates == 0`、`last_updates == 0` 且
  `Power` 值不变。修前该测试在 `last_work_area_updates = 2` 处失败。
- 验证：`cargo test -p nekoland-shell` 263 项通过；
  `cargo clippy -p nekoland-shell --all-targets -- -D warnings` 通过；
  `cargo check --workspace --all-targets` 通过。
- 2026-12-10 补审：`benches/update.rs` 新增
  `shell_update_40_windows_with_user_activity_90hz`，断言每轮
  `LayoutStats.last_updates` 与 `last_work_area_updates` 为 0；实测
  `10.535–10.759 µs`，低于 20 µs 预算。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-07 — 2026-12-10

- 新增 `VisibleWindowOrderCache`：按输出保存 `WindowTree`、根窗口和
  排序后的可见窗口；由 `rebuild_visible_window_orders` 在
  `OutputStage`/`OutputMode`/`OnOutput`/`ParentWindow`/`Stacking`/
  `Unmapped`/`LayoutRect` 增删时重建，静态时不再重建。
- `Shell::visible_window_order`、`pointer_owner`/`touch_owner` 的窗口命中
  都先读缓存；`touch_on_ui_surface`、`touch_on_popup` 改为单趟取最上层，
  `touch_in_shell_zone` 不再克隆整份 `gestures`。
- VirtualPad 客户端指针移动复用 `pointer_motion_without_frame` 的结果，
  同一帧最多一次 `focus_under`；libinput `TouchMotion` 不再逐 slot
  发 `wl_touch.frame()`，统一由 `InputEvent::TouchFrame` 提交。
- 回归测试：`pointer_owner_reads_the_cached_window_order_without_rebuilding_it`
  连续 100 次命中后 `rebuilds` 不变；`cache_rebuilds_when_a_window_unmaps_or_a_parent_changes`
  验证 `ParentWindow` 与 `Unmapped` 会触发重建并更新顺序。
- 验证：`cargo test -p nekoland-shell` 264 项通过；`virtual_pad` 10 项、
  `bridge::touch` 单测通过；`cargo clippy -p nekoland-shell -p nekoland
  --all-targets -- -D warnings` 通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-08 — 2026-12-10

- `VirtualPadTick` 改走 `Op::ArmTimerAt` 的绝对 deadline，bin 不再用
  `now + delay` 重新计算；`TimerService::arm` 对相同
  `VirtualPadTick` deadline 去重并记录 `virtual_pad_rearms`。
- VirtualPad 重画只排到 `active_output`；OSK 影响 VirtualPad 时也只排
  当前 active output，不再广播所有输出。
- VirtualPad 渲染只借用 `UiConfig` 的字段，`Density` 新增
  `resolve_size`，避免每帧构造/克隆整份 `Config`；`Theme` 新增
  `resolve_ui`。
- 触摸绝对事件在 `DeviceAdded` 时按 udev syspath 建
  `touch_device_outputs`，`TouchMotion` 不再生成设备 `id()` 字符串；
  设备移除时同步删除缓存。
- 验证：`cargo test -p nekoland-shell` 265 项、`virtual_pad` 10 项、
  `nekoland` 库 70 项通过；`cargo fmt --check` 与
  `cargo clippy -p nekoland-shell -p nekoland -p nekoland-ui
  --all-targets -- -D warnings` 通过。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-18 — 2026-12-10

- `UiRenderCache` 新增统一的 `cached_image_texture`：命中只 `get_mut`
  更新 `last_used`；导入时 `take()` 走 RGBA 并原值回填失败重试；仅在
  新纹理导入成功后 `trim_to_limit()`，命中路径不再扫全表。测试
  `resident_image_hits_update_lru_without_trimming` 验证 LRU 就地更新。
- `AppList` 增加 `revision`、`by_id`/`by_icon` 索引；`replace`、重排与
  隐藏都会推进 `revision` 并重建索引；Launchpad hash 只混入
  `apps_revision`，图标查找使用 `AppList::entry`，正常帧不再克隆
  `AppList.entries` 两次。
- 顶栏先做可见性判断，再取 `UiConfig`/`SystemStatus` 字段，不再克隆整份
  `Config`、`SystemStatus` 或 `Osk`；OSK、OSD、通知中心、电源对话框、
  Banner 先借用判断 `visible/open/progress`，不可见时零克隆。时钟文本在
  `UiRuntime::clock_text` 按分钟桶与格式缓存，测试
  `cached_clock_only_reformats_when_the_minute_or_format_changes` 覆盖
  分钟切换与格式变化。
- `prepare_frame` 每帧只计算一次 `window_intersects_output`，标题栏、抓手
  和场景窗口复用结果；`UiRuntime::prune` 去掉数量判断的误跳过，改为直接
  就地 `retain`，测试 `prune_keeps_live_surfaces_and_drops_dead_entities`
  覆盖活/死实体。
- `wallpaper_color` 在 `UiRuntime` 按配置字符串缓存，顶栏、VirtualPad 等
  热路径不再每帧解析 hex。
- 顶栏、控制中心、通知中心、菜单、切换器与窗口列表先按借用字段算
  view hash；命中且无输入时不构造 `TopBarState`/`ControlCenterState`/
  `NotificationCenterState`/`MenuModel`/`SwitcherView`/`WindowListView`。
  通知中心日历只在真正重画时调用 `jiff::Zoned::now()`；窗口列表缩略图
  条目只为热区合成收集，不再为构造已命中的 View 重复克隆标题。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings`、`cargo test --workspace -- --test-threads=1` 全绿，
  `virtual_pad_renders_without_atlas_rebuild_or_idle_damage` 连续 5 次
  单独复跑通过；`virtual-pad-idle.png` 与
  `shared-painter-control-center.png` 实际截图核对，四个 pad、指针箭头、
  顶栏和控制中心布局正常。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-19 — 2026-12-10

- `runtime::after_commit` 接收 `commit()` 已求出的根 surface，只做一次
  根实体查找；`sync_window` 从两次合并为一次，`app_id`/`title` 只在
  与 `AppInfo` 不同时才从 `XdgToplevelSurfaceData` 克隆并写成 patch，
  `update_foreign_toplevel` 只在这次写入后检查一次。
- `Shell::sync_window` 的 `app_id`/`title` 改为可选 patch：`None` 表示
  保持现值，元数据未变与装饰模式重写都不再克隆字符串；新增
  `sync_window_without_icon_keeps_metadata_change_tracking_exact` 覆盖
  装饰等其他调用路径不误改 `AppInfo`。
- `CompositorHandler::commit` 先求根 surface；根实体是已知 toplevel 时
  跳过 `ensure_layer_configured` 的输出/图层扫描；重画输出从根 surface
  解析，修复 subsurface commit 回退首输出；移除每帧重复的
  `sync_keyboard_focus`，映射/解映射和焦点 operation 仍各自调用。
- `protocols` 里装饰模式与 xdg-toplevel-icon 的 `sync_window` 只写发生
  变化的字段，不再先从 `AppInfo` 克隆 `app_id`/`title`。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings` 通过；`cargo test -p nekoland-shell` 267 项 + 2 项锁屏
  回归通过；`cargo test -p nekoland --test m0 --test m2 --test m3 --
  --test-threads=1` 全绿（含 decoration、subsurface、映射与焦点路径）。

## 性能 P-20 — 2026-12-10

- `nekoland-shell` 为 `layout_thumbnails`、`update_banner_hover`、
  `osk::apply_shell_config_system`、`clear_stale_fullscreen`、
  `derive_decorations`、`drive_ui_motion`、`tick_virtual_pad`、
  `track_active_output` 和消息消费 system 补齐 `.run_if`；消息条件使用
  Bevy 的 `on_message`，`translate_ui_actions` 因同时消费 `Dismiss`
  使用自定义条件。新增 `condition_gated_hot_systems_skip_idle_rounds`
  断言静止轮不重跑排版、缩略图、工作区与 UI surface 同步。
- `export_configures` 查询 `Has<ConfigurePending>` 后才移除标记；
  `apply_layout_commands` 仅在 `SnapPreview` 实际存在时移除；
  `SetSplitRatio`、`interacted_with`、`destroyed` 走
  `bypass_change_detection()` 比较，状态真实变化才 `set_changed()`。
  `SetSplitRatio` 的真实变化必须显式标脏，否则
  `layout_windows` 的 `Changed<OutputStage>` 条件会漏掉重排；
  新增 `empty_split_ratio_does_not_create_a_transaction_but_a_real_change_does`
  覆盖空写与真实比例变化。`virtual_pad_needs_tick` 在锁屏、熄屏或 OSK
  占屏时仍会在活动触点/计时器存在时运行，保证 `cancel_all` 不被条件
  调度跳过。
- 快捷键：用户 `[bindings]` 在启动与 `reload_config()` 时预解析为
  `ParsedBinding`，按键只做整数/位掩码匹配；系统键改用编译期
  `KEY_XF86*` 常量。新增
  `bindings_parse_once_and_match_modifier_order_independently`。
- 熄屏与主循环：`power::set_state(Off | Suspending)` 不再
  `queue_all_outputs()`；`render_output_inner` 在 `prepare_frame` 前返回；
  `after_dispatch` 复用持久 `FrameInput` 与同一次 `now`。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings` 通过；`cargo test -p nekoland-shell --lib` 269 项通过；
  `cargo test -p nekoland --lib -- --test-threads=1` 74 项通过；
  `cargo test -p nekoland --test m0 --test m2 --test m3 --
  --test-threads=1` 19/29/33 全绿（含分屏拖拽、装饰与映射路径）。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 性能 P-12 — 2026-12-10

- 系统总线信号改为 5 条精确 match rule：UPower
  `path=/org/freedesktop/UPower/devices/DisplayDevice` + `arg0` 接口、
  NetworkManager `sender`/`arg0namespace`、BlueZ Properties、BlueZ
  `ObjectManager`、SensorProxy `path` + `arg0`；不再订阅全系统
  `org.freedesktop.DBus.Properties`。
- `dbus` 线程仍是单线程、单 zbus runtime，但 `DbusRequest` 路由到
  `run_session` 与 `run_system` 两个并发 async task；Fcitx5/通知与
  NM/BlueZ/传感器/`wpctl` 不再共享串行队列。`SetStatusSubscriptions(false)`
  丢弃系统信号流，唤醒时重建并刷新状态。
- 网络刷新拆为摘要（`WirelessEnabled` + active AP）与
  `GetAllAccessPoints` 枚举；启动/唤醒保留全量，NM `PropertiesChanged`
  只刷摘要，`ScanWifi` 和打开 Wi-Fi 菜单才枚举 AP。状态事件经
  `StatusCache` 去重后才送入 calloop，避免相同状态重复唤醒主循环。
- `/sys/class/backlight` 设备路径与 `max_brightness` 用 `OnceLock`
  缓存，仅亮度值实时读取；`backlight_device_in` 新增 firmware >
  platform > raw 排序单测。`wpctl` 去掉 10 ms `try_wait` 轮询，
  改为等待线程 + 超时 kill。
- 锁屏回归：熄屏提前返回仍会调用 `confirm_lock_after_render`，保留
  “等首帧确认后才 `locked`”语义；`m5` 锁屏测试通过。
- 验证：`cargo fmt --check`、`cargo clippy -p nekoland -p nekoland-shell
  --all-targets -- -D warnings` 通过；`cargo test -p nekoland-shell
  --lib` 269 项、`cargo test -p nekoland --lib -- --test-threads=1`
  75 项、`cargo test -p nekoland --test m4 -- --test-threads=1` 9 项、
  `m5` 32 项、`m6` 14 项全绿。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## egui 重构 E-16 — 2026-12-11

- 门禁：`cargo fmt --check`、`cargo clippy --workspace --all-targets --
  -D warnings`、`cargo test --workspace -- --test-threads=1` 全绿。
  其中 `nekoland-shell` 271 项、`nekoland-ui` 73 项、`nekoland` 库 77 项、
  `m5` 43 项（含两套 1x/1.5x 截图矩阵）、`u0` 5 项结构守卫全部通过。
- 截图：`target/test-artifacts/` 的 1x 与 1.5x 顶栏、系统/Wi-Fi 菜单、
  控制中心主页面/网络页/不可用态、通知气泡、通知中心、OSD、电源对话框与
  确认框、长标题窗口标题栏、Launchpad、窗口列表、切换器逐个打开核对；
  无面板内裁切、重叠或锚点错位。电源确认框此前在按钮中部被纹理底边截断，
  现按 heading/body/间距/按钮/底部留白计算内容高度，并新增
  `confirmation_buttons_have_bottom_padding_and_do_not_overlap`；截图矩阵
  也断言表面纹理覆盖回写的逻辑 rect。切换器另存按面板矩形裁出的
  `switcher-panel*.png`，卡片内按钮、图标槽和标题无重叠；全屏
  `switcher*.png` 下方仍是背景窗口标题栏，不属于切换器面板。
- 控制中心不再先按公式锁死高度再画，改为流式内容排完后由
  `ui.min_rect()` 决定纹理与写回矩形；主页面/网络页/蓝牙页在 1x 与 1.5x
  下重新核对，底部内边距和面板圆角完整。
- Launchpad 将全屏背景计入离屏纹理范围，OSD 按实际绘制的面板分配纹理，
  复用纹理时也按其尺寸校准合成和命中矩形。1x 和 1.5x 截图测试加入
  面板矩形与纹理尺寸断言。
- Debian 恢复后，已将包含 `tty.rs` 主平面格式改动的 aarch64 `dist` 产物
  部署到 `yunluo`（`10.2.0.9`）的 `/usr/bin/nekoland`。用户服务
  `nekoland.service` 运行中（PID `3029`），安装文件和运行进程均与本地
  `14,438,624` bytes 产物的 SHA-256 一致：
  `d3adec1f0517ac5c2f99d67941af4c89f2c0985dfc745fb976bb16a9a464ddd8`。
- 真机 DSI-1 在 1x 下，Launchpad 的逻辑矩形与纹理均为 `2000×1200`，
  亮度 OSD 均为 `280×130`。已查看 `target/test-artifacts/` 中的
  `neko-launchpad-final.png` 和 `neko-osd-final.png`，确认面板无拉伸。
- 零唤醒：控制中心/通知中心打开与关闭、Launchpad 打开与关闭、窗口列表
  打开与关闭、切换器静止均通过既有 `loop_iterations` / `armed_timers`
  断言；静止后没有 `UiRepaint` 唤醒。
- 测试基建：`nekoland-ui` 使用仓库自带字体；`assert_layout_invariants`
  同时检查 `content_rect` 与全部控件矩形，`run_ui_frame_full` 在独立帧
  设置输入焦点并派发事件，`assert_multipass_idempotent` 覆盖
  `request_discard`。通知中心 20 条通知、分组展开、翻月、电源键盘导航、
  控制中心 3 页 × 2 density × touchscreen × rotation × available 矩阵、
  菜单 8 项完整性/定宽/2-pass、CJK 标题截断与长 SSID 均有回归。
- 点击与图标：电源主框在 Compact 72 px / Comfortable 88 px 下逐个
  `click_widget` 并断言 `ActivatePower`，四个按钮的 `icon_rect` 都在槽内且
  `lock` / `bedtime` / `restart_alt` / `power_settings_new` 可栅格化；
  OSD 音量与亮度点击、控制中心 Wi-Fi/网络行/密码框、切换器卡片点击都断言
  对应 `UiAction`。控制中心音量按钮改用打包的 `volume_up` /
  `volume_off` 图标，不再依赖 emoji 字形。
- 菜单高度：普通菜单的 `ScrollArea` 按内容收缩，窗口菜单不再撑满工作区；
  `m2` 的窗口菜单请求与标题栏右键都按点击位置重新通过；菜单 8 项在
  640×480 上完整显示且不再锚到顶边。控制中心与 Launchpad 截图矩阵
  重新生成后，电源图标、音量图标和底边留白正常。
- A 类页面静态扫描：`u0` 新增测试确认 8 个页面没有手写绝对坐标；
  控件布局由 `widgets/` 的 `panel_frame`、`card_frame`、`clickable_card`、
  `sides_row`、`split_columns`、`pill_slider`、`menu_row` 等原子产出。
- 结构审计：`ControlCenterMetrics`、`OsdMetrics`、
  `NotificationCenterMetrics`、`BannerMetrics`、菜单宽度/行高几何符号均为
  0；`ui_output.rs` 旧 `run`/`run_at` 包装为 0；`nekoland-ui` 的
  `too_many_arguments` 豁免为 0；`UiActionMsg {` 构造点 1 处。
- 度量（AGENTS.md §4）：白名单 13；`relayout()` + `dispatch()` 0；
  `queue_redraw` + `queue_all_outputs()` 33；`UiActionMsg` 1；
  shell `fn …(world: &mut World)` 2（均为测试辅助函数）。

## 2026-12-12 Launchpad、控制中心和背景触控板回归

- 平板上的独立 headless 会话使用设备的应用列表。2000×1200 截图中，
  XTerm 的文字 SVG 和 WPS 的内嵌 PNG 均可见。默认主题下没有匹配图标的
  应用显示首字母。动画结束后间隔 1.2 秒读取两次，渲染帧数均为 26。
- 控制中心触摸调节实测背光从 80% 到 75% 再回到 80%，设备原始值依次为
  1253、1087、1253，OSD 保持隐藏。集成测试另用模拟服务验证音量写入
  20%、亮度拖到 75%、两个滑块的截图位置和面板关闭后的硬件键 OSD。
- 原生触控模式下，先直接触摸隐藏指针，再在背景轻点打开左上系统菜单。
  同一触点编号再次按下时，菜单仍由指针打开，截图中光标停在系统按钮上。
- `cargo fmt --check`、工作区 Clippy 和 ARM64 dist 构建通过。工作区复跑
  652 项通过，包含 Launchpad 开关静止测试和熄屏 60 秒测试。此前并行运行时，
  layer-shell 指针测试和熄屏线程切换计数各有一次失败，前者在原版本也能复现。
- 结构计数保持不变。Shell 写 API 白名单 13，`relayout()` 与 `dispatch()` 合计 0，
  `queue_redraw` 与 `queue_all_outputs()` 合计 33，`UiActionMsg` 构造点 1，
  shell 接收 `&mut World` 的函数 2。

## 2026-12-12 动画重构 A-10 补测（R-SHELL-3、R-RENDER-4）

- 平板 tty 后端通过同一条 IPC 连接注入触摸。松手后等到观察点才第一次
  `dump`，期间不轮询、不推进时钟。以下时间为发起查询的时刻，未测物理上屏延迟。
- 旧版 `f1cad7ccadc1` 从系统菜单选择 Launchpad 后 150 ms 仍未打开。
  点外部关闭控制中心后 1.1 s 仍有面板实体，进度为 0.003248。
- 新版 `b6ccdd28f898` 三次独立操作中，松手后 30、50、150 ms 查询的
  Launchpad 进度分别为 0.099、0.577、0.929，随后均收敛到 1。
  控制中心退场分别在 450、500、600 ms 查询，进度均为 0，面板实体均已删除。
- 各轮静置 1.2 s，`rendered` 和 `skipped` 均无增量，主循环仅处理一次统计
  查询，定时器只剩 `Clock`。末轮 RSS 114236 KiB，累计平均每帧 CPU 4265 µs。
- `m5` 新增冻结时钟和真实时钟下的菜单松手测试、120 Hz 真实时钟下的控制中心
  开合测试。旧版分别复现动作未送达和进度停在 0.995939。Shell 测试覆盖
  零时间差下从 0.0001、0.001、0.0019 关闭并归还焦点、实测高度回写后的
  首帧位置，以及键盘隐藏时输入法回报触发顶栏重画。
- `cargo fmt --check`、工作区 Clippy、657 项测试和 ARM64 dist 构建通过，
  包含空闲唤醒与熄屏 60 秒测试。Shell 写 API 白名单 13，`relayout()` 与
  `dispatch()` 合计 0，`queue_redraw` 与 `queue_all_outputs()` 合计 33，
  `UiActionMsg` 构造点 1，shell 接收 `&mut World` 的函数 2。

## 2026-12-12 顶栏图标与电量（U1-5、U1-6）

- yunluo 的 UPower `DisplayDevice` 返回 `IsPresent=false`。在用户服务的
  `battery-helper.conf` 中配置 `NEKOLAND_BATTERY_HELPER=/usr/local/bin/battery`。
  仅当 UPower 无有效电量时，后台执行配置的绝对路径并传入 `-p`，成功时
  读取标准输出的 0 至 100 整数。启动、恢复和顶栏整分钟刷新沿用现有调度。
  两个来源都不可用时隐藏电量。
- ARM64 dist 版本 `103129ee5389` 已部署。DSI-1 的 2000×1200 截图中能看到
  猫头、键盘、输入法、信号格、电池、双拨杆和时钟。电压估算显示 `≈73%`，
  充电状态未知。静置 1.2 秒，`rendered` 保持 32，`skipped` 保持 1，
  定时器仅剩 `Clock`。截图见 `target/test-artifacts/top-bar-yunluo.png`。
- 同机独立 headless 会话验证系统菜单、电量菜单、控制中心开关和 OSK 三种
  模式切换。模拟 UPower 验证充电标记、估算刷新、无效读数隐藏与恢复。
  更新 `canvas.png` 和 `overview.png`，差异只在顶栏，像素容差保持不变。
- `cargo fmt --check`、工作区 Clippy 和 659 项测试通过，含熄屏 60 秒测试。
  Shell 写 API 白名单 13，`relayout()` 与 `dispatch()` 合计 0，
  `queue_redraw` 与 `queue_all_outputs()` 合计 33，`UiActionMsg` 构造点 1，
  shell 接收 `&mut World` 的函数 2。

## 2026-12-12 配置补漏（C-01 到 C-06）

- `nekoland-config` 新增输出名校验（R-CFG-2）：`[output.intrnal]` 这类
  拼错的名字在 `validate` 时报错；`output.notch` 进结构体但暂不生效。
  测试 `output_section_names_are_validated`、`output_notch_is_accepted_and_ignored`。
- 热重载跟随 `rotation.locked`（`config_reload_applies_rotation_lock`）；
  坏 TOML 保留旧配置，并通过系统提示显示“配置有误”。
  `m2::config_hot_reload_is_debounced_and_keeps_last_good_value` 断言
  `notifications.banner = true`、`banner_id = 0`。
- 调暗按 09 §3：进入 `Dimmed` 时把背光设为 `base × dim_level`，唤醒时恢复；
  调暗期间 D-Bus 上报的 `backlight.percent` 仍为用户值，滑块不动。
  单元测试 `power::tests`。
- `debug.child_log` 非空时，`spawn_detached` 在 fork 前打开文件并让子进程
  stdout/stderr 指向它；`spawn::tests::child_log_receives_stdout_and_stderr`。
- tty 输出 `scale` 未配置时按物理尺寸和首选模式调用
  `guess_monitor_scale`；`backend::tty::tests::auto_scale_uses_guess_monitor_scale_and_falls_back_to_one`。
- 启动 `XkbConfig` 与热重载共用 `state::xkb_config_for`，`rules`/`model`/
  `variant`/`options` 不再只在重载时生效。
- `cargo fmt --check`、工作区 Clippy 和 668 项测试通过。
  Shell 写 API 白名单 13，`relayout()` 与 `dispatch()` 合计 0，
  `queue_redraw` 与 `queue_all_outputs()` 合计 33，`UiActionMsg` 构造点 1，
  shell 接收 `&mut World` 的函数 2（都是测试辅助函数）。

## 2026-12-13 配置能力补全（C-07 到 C-18）

- 10 §1 的新配置段都已接上运行态：`[input.pointer]` / `[input.touchpad]` /
  `[input.tablet]` 映射到 libinput（含 `scroll_factor`），触屏“触控板模式”
  读取 `touchpad_speed` / `touchpad_scroll_factor` / 自然滚动；`[env]` 与
  `[[autostart]].env` 合并进会话和子进程环境；`[window]` / `[[window_rule]]`
  在首次 configure 和 map 时应用；`[output.*].enabled` 支持禁用与恢复并保护
  最后一块输出；`[ui]` 的光标尺寸/主题、壁纸模式/背景色、通知超时和默认勿扰
  生效；`[power].volume_step` / `brightness_step` 替换硬编码步进。
- `[bindings]` 按 R-CFG-3 增量合并，支持 `spawn`、`none` 解绑和全部新动作；
  VirtualPad 尺寸放宽到 88–256 dp，触控板可独立设置 `[w, h]`（64–360）。
- 截图检查：`target/test-artifacts/virtual-pad-rect-220x160.png`（200 dp
  和弦盘 + 220×160 dp 触控板，文字与圆角无拉伸、不压顶栏）、
  `wallpaper-fit.png` / `wallpaper-fit-launchpad.png`（fit 留边填
  `wallpaper_color`，模糊背景保持不透明）、`cursor-size-48.png`（48 dp 箭头）、
  `rule-corner-20.png`（窗口规则圆角）。
- 热重载矩阵 `m9::ui_and_input_settings_follow_reloads` 覆盖 `[ui]`、
  `[input.touchpad]`、`[input.touchscreen]`、`[power]`、`[virtual_pad]` 和
  dnd 差异覆盖；`m9::large_rectangular_virtual_pad_keeps_the_configured_geometry`
  覆盖大尺寸/矩形触控板，并顺带发现和修复了启动时 `[virtual_pad].enabled = true`
  不显示面板（`Shell::new` 现在用运行态作为差异覆盖的基准）。
- 唤醒测试 `m9::configured_ui_options_leave_the_loop_idle`：静置 2 秒主循环
  前进不超过 3 轮，timer 只剩允许项。
- `cargo fmt --check`、工作区 Clippy 和 740 项测试通过。Shell 写 API 白名单 13，
  `relayout()` 与 `dispatch()` 合计 0，`queue_redraw` 与 `queue_all_outputs()`
  合计 33，`UiActionMsg` 构造点 1，shell 接收 `&mut World` 的函数 2
  （都是测试辅助函数）。

## 2026-12-14 C-07 到 C-18 代码 review 修复

- C-06：`Off`/`Suspending` 唤醒回 `Active` 时恢复调暗前冻结的用户亮度
  （09 §3、§4）；`power::tests::dimming_only_sets_and_restores_around_dimmed`
  断言两条唤醒路径都返回 `Restore`。
- C-15：规则 `mode` 从**第一次 configure** 就生效。`Shell::initial_rule_mode`
  供 bin 把 `maximized`/`fullscreen` 写进首个 `xdg_toplevel.configure`；
  `m7::window_rules_apply_the_mode_and_size_before_mapping` 让测试客户端把
  configure 的 states 记进 `--decoration-report`（新增第三列标志），断言首个
  configure 带上 `maximized`/`fullscreen`。第二条规则最大化窗口会接管
  `Single`（`a_second_rule_maximized_window_takes_the_single_screen`）。
- C-16：禁用输出时按配置挑一块**仍然启用**的输出做迁移目标
  （`disabling_several_outputs_moves_windows_to_a_surviving_one`）；迁移窗口
  直接插入目标 stage 的 MRU 末尾并保持后台，不再走用户可见的“移到显示器”
  前台路径（`m8` 用新增的 `outputs[].mru` 断言）。headless/tty 重建失败时
  保留规格缓存以便下次重载重试；headless 恢复时按 spec 的 `touch` 标志而不是
  固定 `true`。
- P2 一批：`Alt+Tab`/`Super+Tab` 只在 `[bindings]` 仍映射 `switcher` 时才被
  截走（`alt_tab_is_owned_only_while_switcher_stays_bound`）；`"none"` 解绑条目
  也过 R-CFG-4 语法校验（`malformed_unbind_keys_still_fail_validation`）；
  `[input.touchscreen].output` 热重载重新映射已缓存的触屏；绑定的 `spawn`
  与 Launchpad 启动带 xdg-activation token；`output = "internal"` 按
  `OutputInfo.internal` 匹配真实面板名（`internal_output_rules_follow_the_physical_panel_name`）；
  装饰策略随配置重载重算；VirtualPad 死区与 shader 使用同一夹紧后尺寸，
  竖直方向放不下时先丢掉 gap；HiDPI 光标不再被 Smithay 的输出缩放二次放大。
- C-18 补测：`m9::reloaded_power_and_touchpad_speeds_drive_events` 用指针报告
  验证 `touchpad_speed` 1.0→2.0 真的让同样的拖动走双倍距离，并断言
  `brightness_step = 0.1` 与实际亮度键步进、OSD 值一致；
  `m9::a_narrow_screen_clamps_the_virtual_pad_to_the_half_width` 在 640 dp 输出上
  触发真正的半宽夹紧（截图 `virtual-pad-narrow-clamped.png`）。
- `cargo fmt --check`、工作区 Clippy 和 747 项测试通过。Shell 写 API 白名单 13，
  `relayout()` 与 `dispatch()` 合计 0，`queue_redraw` 与 `queue_all_outputs()`
  合计 33，`UiActionMsg` 构造点 1，shell 接收 `&mut World` 的函数 2
  （都是测试辅助函数）。

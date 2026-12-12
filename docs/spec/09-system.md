# 09 系统集成

## 1. D-Bus 的结构

- 两条 zbus 连接：系统总线一条，会话总线一条。它们跑在哪个线程上，由 M4-7 的评估决定（01 §1）。下面两条规则不管哪种方案都适用：
  - 主线程发请求：`Op::Dbus(DbusRequest)` → `apply_update()` → 非阻塞地交给 D-Bus 那一侧。
  - D-Bus 那一侧回结果：把信号、属性变化和方法返回值整理成 `SystemMsg` 交给主线程（跑在辅助线程上时用 calloop channel），bridge 再写进 World。
- 服务不存在、调用失败时只记日志，对应功能标成不可用。这些错误不能影响合成器的其他部分。
- 测试时可以通过环境变量 `DBUS_SYSTEM_BUS_ADDRESS` 和 `DBUS_SESSION_BUS_ADDRESS` 把两条总线指到私有的 dbus-daemon 上，由 `nekoland-testclient` 提供模拟服务（11 §4）。

**R-SYS-1**：熄屏期间，只为顶栏和控制中心服务的订阅要取消，包括 UPower、NetworkManager 的信号强度和 BlueZ。亮屏时重新订阅，并主动读一次当前值。这样熄屏后这些服务的周期性更新不会唤醒进程。

## 2. 用到的服务

| 服务 | 总线 | 用到的内容 | 用途 |
|---|---|---|---|
| logind `org.freedesktop.login1` | 系统 | `Session.SetBrightness(s, s, u)`，会话路径先用 `Manager.GetSession($XDG_SESSION_ID)` 查，查不到再用 `/org/freedesktop/login1/session/auto`（§9）；`Manager.Suspend` / `PowerOff` / `Reboot`；`Manager.Inhibit("sleep", …, "delay")`；信号 `PrepareForSleep(b)` | 亮度、电源、挂起前的准备 |
| UPower `org.freedesktop.UPower` | 系统 | `/org/freedesktop/UPower/devices/DisplayDevice` 的 `IsPresent`、`Percentage`、`State`、`TimeToEmpty`、`TimeToFull`；`PropertiesChanged` | 电量 |
| NetworkManager `org.freedesktop.NetworkManager` | 系统 | `WirelessEnabled`（可写）、`PrimaryConnection`、无线设备的 `ActiveAccessPoint`、`AccessPoint.Ssid` / `Strength`、`RequestScan`、`GetAllAccessPoints`、`ActivateConnection`、`AddAndActivateConnection` | Wi-Fi |
| BlueZ `org.bluez` | 系统 | `ObjectManager` 找适配器，读写 `Adapter1.Powered` | 蓝牙开关 |
| iio-sensor-proxy `net.hadess.SensorProxy` | 系统 | `HasAccelerometer`、`AccelerometerOrientation`、`ClaimAccelerometer()` / `ReleaseAccelerometer()` | 自动旋转 |
| fcitx5 `org.fcitx.Fcitx5` | 会话 | 见 08 §6 | 中文输入 |
| 通知（M6） | 会话 | 合成器自己实现 `org.freedesktop.Notifications` | 通知 |

- iio-sensor-proxy 的 `ClaimAccelerometer` 需要 polkit 授权 `net.hadess.SensorProxy.claim-sensor`。catacomb 带了一份规则（research 第 6 节），安装说明里要写上。

## 3. 亮度和音量

**亮度**

- 设备：`/sys/class/backlight/*`，按 `type` 的优先级选一个：`firmware` > `platform` > `raw`。读 `max_brightness` 和 `brightness`。
- 映射：滑块给出的是感知亮度 `p`（0–1），换算成原始值是 `raw = max × p^2.2`，最低不低于最大值的 1%，免得把屏幕调黑。
- 写入：通过 logind 的 `SetBrightness`，不需要 root。如果合成器不在 logind 会话里（比如只用了 seatd），就看 sysfs 能不能直接写；也不能写的话，亮度控制标成不可用。
- 亮度键与 `brightness-up` / `brightness-down` 快捷键的单次步进取 `[power].brightness_step`（默认 `0.05`）。
- 调暗（§4）时，把背光设为 `当前亮度 × power.dim_level`；恢复时回到进入 `Dimmed` 前的值。调暗和恢复都不弹亮度 OSD，也不改动 `SystemStatus.backlight.percent` 记录的用户亮度。
- 没有可用的活动亮度基准时（例如进程在熄屏状态下重启），使用 `power.brightness`。

**音量**

- 用 `wpctl` 子进程，不常驻 PipeWire 连接：
  - 调节：单次步进取 `[power].volume_step`（默认 `0.05`），由 shell 按 `(当前音量 ± volume_step).clamp(0, 1)` 算出目标百分比后经 `wpctl set-volume @DEFAULT_AUDIO_SINK@ <目标>%` 设置；静音走 `wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle`；
  - 读取：`wpctl get-volume @DEFAULT_AUDIO_SINK@`，只在打开控制中心和按音量键时读。
- 按住物理音量键时，用 `VolumeRepeat` timer 连续调节：每次触发只 arm 下一次，松开就停（R-LOOP-2）；快捷键绑定的 `volume-up` / `volume-down` 每次按键触发一次步进（不额外起 `VolumeRepeat`）。
- 系统里没有 `wpctl` 时，音量功能标成不可用。

## 4. 电源状态机

```rust
pub enum PowerLevel { On, Dimmed, Off }  // 每个输出一个（OutputPower），由下面的全局状态决定
pub struct Power {
    pub state: PowerState,               // Active | Dimmed | Off | Suspending
    pub inhibited: bool,                 // 有可见的 idle-inhibit
}
pub struct LastActivity(pub Duration);   // 独立资源（13 R-PERF-7），高频输入只写它不标脏 Power
```

| 当前 | 事件 | 新状态 | 动作 |
|---|---|---|---|
| `Active` | 空闲达到 `power.dim_after`，且没有被抑制 | `Dimmed` | 降低亮度 |
| `Dimmed` | 任意输入 | `Active` | 恢复亮度 |
| `Dimmed` | 空闲达到 `power.off_after` | `Off` | 熄屏；`power.lock_on_off` 为真时锁定 |
| `Active` / `Dimmed` | 短按电源键 | `Off` | 同上 |
| `Off` | 电源键、键盘套上的按键、打开盖子 | `Active` | 亮屏；已锁定的话显示锁屏 |
| `Off` | 熄屏时间达到 `power.suspend_after`（大于 0 时） | `Suspending` | 调 logind `Suspend` |
| 任意 | `PrepareForSleep(true)` | `Suspending` | 确保已锁定、已熄屏，然后释放挂起抑制锁 |
| `Suspending` | `PrepareForSleep(false)` | `Active` | 重新申请抑制锁；亮屏，显示锁屏 |

- 熄屏期间触摸不唤醒屏幕，防止在包里误触。
- 空闲计时的做法见 01 §5。被 idle-inhibit 抑制时不 arm `Idle` timer。
- `power.dim_after`、`power.off_after` 和 `power.suspend_after` 默认都是 0，也就是不自动调暗、不自动熄屏、不自动挂起。需要自动熄屏时再按实际设备配置。
- **熄屏时要做的事**：
  - 输出：`DrmCompositor::clear()`；`RedrawState` 回到 `Idle`；
  - 窗口：全部 `suspended`；
  - 光标：隐藏；
  - 触摸屏：用 libinput 的 send-events 配置停用。熄屏后的触摸本来就不处理，停用以后连事件都不会产生，触摸控制器也有机会进入低功耗；亮屏时恢复；
  - 传感器：释放；
  - 顶栏：取消订阅（R-SYS-1），disarm `Clock` timer。
- **R-POWER-1**：熄屏以后不得有任何周期性唤醒，所有线程都算在内。允许挂着的 timer 只有挂起计时（如果开了）和客户端的 ext-idle-notify（R-LOOP-2）。外部事件（电源键、D-Bus 信号、客户端请求）引起的唤醒不受此限。
- **挂起前的准备**：启动时申请一个 delay 类型的 sleep 抑制锁。收到 `PrepareForSleep(true)` 后：
  1. 锁定；
  2. 等锁屏确认（最多 1 秒）；
  3. 熄屏；
  4. 关掉抑制锁的 fd，让系统进入睡眠。

## 5. 锁屏

- 锁屏界面由外部程序提供（配置 `lock.command`，比如 `["gtklock"]`），通过 ext-session-lock 实现。
- 没有配置锁屏程序时，“锁定”相关的选项都不显示，`lock_on_off` 也不生效。
- `Op::StartLocker` 启动锁屏程序。它请求锁定（`SessionLockHandler::lock`）后进入 `Locking`；第一帧只含锁屏内容的画面提交后，调 `lock()`，进入 `Locked`（04 R-RENDER-1）。熄屏时不渲染，直接调 `lock()`；锁屏 surface 等亮屏后才收到帧回调（04 R-RENDER-5）。
- 锁屏 surface（`SessionLockHandler::new_surface`）：
  - 每个输出一个。configure 的尺寸是整个输出，输出尺寸或旋转变化时重新 configure；
  - 键盘焦点给内置输出上的那个锁屏 surface（06 §7）；
  - 锁屏程序还没给某个输出提供 surface 时，这个输出显示全黑。
- 锁定期间：
  - 输入只给锁屏 surface 和屏幕键盘（05 §3）；
  - 系统手势、顶栏、控制中心、电源对话框里的“锁定”都不可用；
  - 电源对话框的其他选项照常可用。
- 锁屏程序在锁定期间崩溃：
  - 保持锁定，画面全黑；
  - 写 `SystemMsg::Lock(LockerDied)`；
  - 短按电源键会重新启动锁屏程序。

## 6. 自动旋转

- 只在以下条件都满足时申请传感器（`ClaimAccelerometer`）：
  - 屏幕亮着；
  - `rotation.auto` 为真；
  - 没有旋转锁定；
  - 处在平板模式，或者没有平板模式开关。
- 任何一条不满足就释放传感器。
- `AccelerometerOrientation` 和变换的对应关系如下表。这张表是按 wl_output 变换的定义（“90 表示逆时针转 90°”）推出来的，没有在设备上验证过。传感器的安装方向因机型而异，真机上不对就用安装方向配置修正：

| 值 | 旋转 |
|---|---|
| `normal` | 0° |
| `bottom-up` | 180° |
| `left-up` | 90° |
| `right-up` | 270° |
| `undefined` | 保持当前 |

- 配置的安装方向（`output.<名称>.transform`）和旋转相组合，得到最终的输出变换（02 §2.1）。
- 旋转的执行流程见 06 §6。

## 7. 启动进程

- `Op::Spawn` 用 `std::process::Command` 启动：
  - `pre_exec` 里 `setsid()`；
  - stdin 接 `/dev/null`；stdout、stderr 默认也接 `/dev/null`。`debug.child_log` 非空时（启动时读一次，重载不生效），合成器在 fork 前以追加方式打开这个文件，子进程的 stdout 和 stderr 都指向这个 fd；文件打不开就回退到 `/dev/null` 并写日志。
  - 用两次 fork，让子进程交给 init 收养，合成器不用处理 SIGCHLD，也不会留下僵尸进程。
- satellite 例外：要等它退出，所以只 fork 一次，用 pidfd 监视（§8）。
- 传给用户主动启动的应用（IPC `spawn`、`[bindings]` 的 `spawn`、`autostart`）的环境变量按优先级叠加：合成器继承环境 < 配置的 `[env]` < 单个 `[[autostart]]` 条目的 `env`（如有）< 合成器强制变量：
  - `WAYLAND_DISPLAY`；
  - `DISPLAY`：启用了 XWayland 时。第一个 X11 应用靠这个变量连到监听
    socket，从而触发 satellite；
  - `XDG_CURRENT_DESKTOP=nekoland`、`XDG_SESSION_TYPE=wayland`；
  - `NEKOLAND_SOCKET`；
  - `XDG_ACTIVATION_TOKEN`、`DESKTOP_STARTUP_ID`：有激活 token 时；
  - 若 `[ui].cursor_theme` 非空且 `[env]` 未显式指定 `XCURSOR_THEME`，补充 `XCURSOR_THEME`；若 `[ui].cursor_size` 已显式配置且 `[env]` 未显式指定 `XCURSOR_SIZE`，补充 `XCURSOR_SIZE`（未配置时不覆写外部环境里已有的 `XCURSOR_SIZE`）。
- 配置的 `[env]` 不得覆写 `WAYLAND_DISPLAY`、`NEKOLAND_SOCKET`、`DISPLAY`（10 R-CFG-4）。热重载 `[env]` 对后续新启动的子进程立即生效。

**在 XWayland 启动前，autostart 和会话总线环境里不能有 `DISPLAY`。** 原因是
fcitx5 这类 Wayland 服务也可能加载 X11 模块：只要 `DISPLAY` 指向已经绑定但
还没有 X server 的 socket，它就会成为“第一个 X11 客户端”，让 satellite 在
用户打开任何 X11 应用之前启动。实现上：

- autostart 启动子进程时显式移除 `DISPLAY`；
- 启动时用 `systemctl --user unset-environment DISPLAY` 清掉 systemd 用户环
  境里的旧值，并给 D-Bus 激活环境设置空值；
- XWayland 真正启动后，再把 `DISPLAY=:N` 发布到 systemd 用户环境和 D-Bus 激
  活环境。

**会话环境**

- Wayland socket 建好以后，把 `[env]` 里配置的键值对写入当前进程或通过命令参数一并发布，启动：
  - `systemctl --user import-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE NEKOLAND_SOCKET [<env 键>...]`；
  - `dbus-update-activation-environment --systemd …`，变量同上，并把 `DISPLAY`
    先设为空；
  - 清掉 `DISPLAY` 的旧值，等 XWayland 启动时再发布 `DISPLAY=:N`。
- 这样，通过 D-Bus 激活启动的服务（portal 等）也能找到显示。两个命令不存在就跳过。
- 平时这几个命令放到后台跑；作为 `Type=notify` 服务运行时要等它们跑完（§9）。
- 然后按顺序启动配置里的 `[[autostart]]` 命令，比如 `fcitx5 -d`。

## 8. XWayland（xwayland-satellite）

照 niri 的 `src/utils/xwayland/` 来实现。

**启动时**（配置 `xwayland.enable = true`）：

1. 用 `xwayland.satellite`（默认 `xwayland-satellite`）`--test-listenfd-support` 探测是否支持按需启动。不支持就记日志，并关闭 XWayland 功能。
2. 从 0 开始找一个空闲的显示号 N：`/tmp/.XN-lock` 不存在，或者里面记录的进程已经不在了。写入自己的 pid 作为锁。
3. 绑定两个 socket：`/tmp/.X11-unix/XN`，以及抽象 socket `@/tmp/.X11-unix/XN`。
4. 子进程的环境里设 `DISPLAY=:N`。

**有 X11 客户端连进来时**（任一 socket 可读）：

1. 从 calloop 移除这两个 socket 的事件源。
2. 启动 `xwayland-satellite :N -listenfd <fd1> -listenfd <fd2>`，环境变量里带上 `WAYLAND_DISPLAY`。
3. 用 pidfd 监视它。
4. 把 `DISPLAY=:N` 发布给 systemd 用户环境和 D-Bus 激活环境，之后再启动的
   服务能正常找到 X11 显示。

**satellite 退出时**：

- 清掉 socket 里积压的连接（niri 的 `clear_out_pending_connections`），重新监听，等下一个 X11 客户端。

**合成器退出时**：删除锁文件和 socket 文件。

- X11 窗口经过 satellite 之后就是普通的 xdg_toplevel，外壳不需要区分它们（03 §2.3）。
- satellite 启动后不会自己退出：它启动 Xwayland 时没加 `-terminate`（research 第 6 节）。v1 接受这一点，用过一次 X11 应用之后它就常驻。

## 9. 会话启动

照 KDE Plasma 和 niri 的做法：登录交给显示管理器，合成器作为 systemd 用户服务运行。相关文件在 `resources/`，移植自 niri。

1. 显示管理器（greetd、SDDM 等）自动登录或让用户登录，通过 PAM 建立 logind 会话（seat0、某个 VT）。
2. 会话命令是 `nekoland-session`，也就是 `nekoland.desktop` 的 `Exec`；greetd 的 `initial_session.command` 直接写它。它会：
   - 通过登录 shell 重新执行自己，拿到 profile 里设的环境变量；
   - 先用 `loginctl show-session` 确认 `XDG_SESSION_ID` 仍是 logind 里活着的会话，再用 `dbus-update-activation-environment --systemd` 把这些会话变量导入 systemd 用户环境和 D-Bus 激活环境；不导入整个 `--all` 环境，避免把已退出会话的旧 id 带进来；
   - 执行 `systemctl --user restart nekoland.service`（linger 可能已经留下一个在旧会话环境里的实例），由服务的 `BindsTo`/`Before` 拉入 `graphical-session.target`；自己留在登录会话里，直到合成器退出；
   - 合成器退出后启动 `nekoland-shutdown.target`，强制停掉 `graphical-session.target`，再清掉 §7 发布的变量。
3. `nekoland.service` 是 `Type=notify`，放在 `session.slice`，`BindsTo` 并排在 `graphical-session.target` 之前。合成器报告就绪以后，`graphical-session.target` 和挂在它下面的服务（比如 foot-server）才启动。
   - 有 `NOTIFY_SOCKET` 时，§7 里发布会话环境的命令改成同步执行，跑完再发 `READY=1`。否则后面的服务可能在环境变量导入之前启动，拿不到 `WAYLAND_DISPLAY`。
   - 不挂 `xdg-desktop-autostart.target`，自动启动只走配置里的 `[[autostart]]`（§7）。
4. 合成器不在登录会话的 cgroup 里，不能用自己的 PID 找会话。需要指定会话的 logind 调用（§2 的 `SetBrightness`）按这个顺序找：
   - `XDG_SESSION_ID` 调 `Manager.GetSession` 成功就用它；
   - 失败时用 `Manager.ListSessions`，按当前 UID 过滤，选 `Seat=seat0`、`Class=user` 的本地会话，优先 `Active=yes`；
   - 再失败才用 `/org/freedesktop/login1/session/auto`。

   `Logout` 不能用最后那个 `auto` 兜底，因为 `auto` 可能解析到调用者所在的远程 SSH 会话。它必须解析出明确的会话 id：先验证 `XDG_SESSION_ID`，再走上面的 `ListSessions` 查找；都失败就报错，不调用 `TerminateSession`。

# 11 测试与度量

开发环境是一台没有 GPU、也没有桌面的虚拟机（plan 第 1 节），真机还没有。所以测试以 headless 后端为主：离屏渲染，通过 IPC 注入输入、读取截图和状态。agent 可以不经过人，自己完成“改代码 → 跑测试 → 看截图”的循环。

## 1. 测试分层

| 层 | 位置 | 内容 | 什么时候跑 |
|---|---|---|---|
| 单元测试 | `nekoland-shell`、`nekoland-config`、`nekoland-ipc` 各自的 `tests` | 舞台转换、布局、手势识别器、弹簧、屏幕键盘布局和命中测试、电源状态机、配置解析 | 每次提交，CI |
| 集成测试 | `crates/nekoland/tests/` | 启动 headless 合成器，接入测试客户端，通过 IPC 断言 | 每次提交，CI |
| 截图测试 | 集成测试的一部分 | 和 `tests/golden/*.png` 比较 | 每次提交，CI |
| 唤醒与性能测试 | 集成测试的一部分 | 见 §5 | 每次提交，CI |
| tty 后端测试 | 手动，在虚拟机控制台上 | DRM/KMS、libinput、VT 切换；uinput 虚拟触摸屏 | 里程碑验收 |
| 真机测试 | 手动 | plan 的 D 阶段 | 有设备以后 |
| aarch64 构建 | CI | 交叉编译；纯逻辑的 crate 在 qemu-aarch64 下跑单元测试 | 每次提交，CI |

- **R-TEST-1**：每个状态机和手势识别器都要有单元测试，包括舞台转换、手势识别器、电源状态机、屏幕键盘状态和事务。识别器的测试要覆盖阈值附近的边界情况，比如 19% 和 21% 的上滑距离。其他 system 按需要写测试，不强求一一对应。
- **R-TEST-2**：每个 bug 修复都要附带一个能复现它的测试。

## 2. headless 集成测试的做法

测试辅助库（`crates/nekoland/tests/common/`）提供一个 `Compositor` 句柄：

```rust
let comp = Compositor::start(&["--output", "1280x800@60", "--clock", "manual"])?;
let client = comp.spawn_client(TestClient::toplevel().app_id("a").color(RED))?;
comp.wait_for(|s| s.windows().iter().any(|w| w.app_id == "a"))?;
comp.msg(Cmd::InjectTouch(Down { slot: 0, x: 640.0, y: 799.0 }))?;
...
comp.msg(Cmd::ClockAdvance(16))?;
let png = comp.screenshot(None)?;
assert_golden(&png, "canvas.png");
```

- 每个测试用一个临时的 `XDG_RUNTIME_DIR` 和随机的 socket 名，合成器作为子进程启动。测试之间互不干扰，可以并行跑。
- 默认把 `DBUS_SESSION_BUS_ADDRESS` 指向不存在的 socket，避免宿主机的
  fcitx5、portal 等会话服务干扰测试；需要 D-Bus 的测试显式传入私有总线地址。
- 默认用手动时钟：动画、timer、模拟 VBlank 都由 `clock advance` 推进，结果完全确定。只有唤醒测试用真实时钟。
- 等待条件用 `wait_for`，轮询 IPC 的间隔为 10 ms，超时 5 秒。这只发生在测试进程里，不影响合成器的唤醒统计。

## 3. 测试客户端（nekoland-testclient）

一个库加几个小程序，都基于 wayland-client：

| 客户端 | 行为 |
|---|---|
| `toplevel` | 建一个 xdg_toplevel，可以指定 app_id、标题、颜色、最小和最大尺寸、父窗口；收到 configure 后按尺寸提交 wl_shm buffer；可以选择故意不响应 configure，用来测事务的截止时间 |
| `idle` | 提交一帧以后什么都不做，用于唤醒测试 |
| `animated` | 每收到一个帧回调就画一帧，统计帧回调的到达间隔 |
| `text-input` | 绑定 text-input-v3，聚焦后发 enable，把收到的 `commit_string`、`preedit_string`、`delete_surrounding_text` 记下来，通过 stdout 报告 |
| `layer` | 建一个 layer surface，可以指定层、锚点和独占区域 |
| `popup` | 在 toplevel 上弹出 xdg_popup，测试约束和 grab |

另外还有：

- `dbus-mock`：基于 zbus，在私有总线上模拟 UPower、NetworkManager、BlueZ、iio-sensor-proxy 和 logind 的一部分接口。状态可以由测试修改（§4）。
- `uinput-touch`：基于 evdev crate，通过 `/dev/uinput` 建一个多点触摸屏，按脚本发送触摸序列，供 tty 后端测试使用。

## 4. 系统服务的测试

- 测试开始时，用 `dbus-daemon --session --print-address` 起一条私有总线，把它的地址同时设成 `DBUS_SYSTEM_BUS_ADDRESS` 和 `DBUS_SESSION_BUS_ADDRESS` 传给合成器。
- `dbus-mock` 在这条总线上注册模拟服务。测试通过它改电量、切 Wi-Fi、发方向变化等，再用 IPC 和截图检查合成器的反应。
- fcitx5 不做模拟。中文输入的验收是在虚拟机上装真的 fcitx5，最终文本要提交到
  GTK4 的 `Gtk.Entry`；text-input 测试客户端只用于协议层回归（plan M4）。

## 5. 唤醒与性能度量

**IPC `stats` 返回的内容**：

```json
{
  "loop_iterations": 1234,
  "armed_timers": ["Idle", "Clock"],
  "registered_timers": 1,
  "frames": {"headless-1": {"rendered": 120, "skipped": 3, "cpu_us_avg": 410, "cpu_us_max": 1900}},
  "rss_kb": 41200,
  "threads": [{"name": "nekoland", "voluntary_ctxt_switches": 3456}, {"name": "loader", "voluntary_ctxt_switches": 12}]
}
```

- `stats` 只在被请求时才计算，读 `/proc/self/statm` 和 `/proc/self/task/*/status`，自身不产生唤醒。
- `registered_timers` 是实际注册在 calloop 里的 timer source 数，正常最多为 1；连续输入后它不得增长。

**唤醒测试**（真实时钟，自动化）：

1. 启动合成器和 `idle` 客户端，等画面稳定：没有动画，输出都处于 `Idle`。
2. 读一次 `stats`，记下 `loop_iterations` 和各线程的 `voluntary_ctxt_switches`。
3. 什么都不做，等 5 秒。
4. 再读一次 `stats`。
   - `loop_iterations` 只能比上次多 1，也就是处理这次 `stats` 请求的那一轮。
   - 主线程的上下文切换只能来自这一次请求（实测确定一个很小的上限，写进测试）。
   - 其他线程的上下文切换次数必须不变。
5. `armed_timers` 里只能出现 R-LOOP-2 允许的那些。
6. 熄屏版本：先 `inject power-button tap` 熄屏，再按同样的方法测，要求 `armed_timers` 为空（R-POWER-1）。

**人工复核**（每个里程碑验收时做一次）：

- `perf trace -s -p <pid> -- sleep 10`：画面静止时，合成器的所有线程都不应该出现系统调用。
- 或者 `strace -f -c -p <pid>`，等 10 秒后看计数。

**性能**：

- `cpu_us_avg` / `cpu_us_max`：每帧在 CPU 上花的时间，包括 `update()`、构建 element 和提交，不含 GPU 执行。
- 初始目标：在虚拟机上，单应用画面平均 ≤ 1 ms。真机目标在 D 阶段定。
- 开启 `profile-with-tracy` feature 后，用 tracy 看每一帧的细节。

**每个里程碑都要记录三项数据**，写进 `docs/metrics.md`：空闲唤醒次数、RSS、每帧 CPU 时间（research 第 8 节）。

## 6. 截图比较

- 截图在 headless 后端上渲染，在同一个 Mesa 版本下基本是确定的。
- 字体会直接影响截图：测试时不扫描系统字体，只加载仓库里自带的测试字体（放在 `crates/nekoland/tests/fonts/`，选开源授权的字体）。CI 和开发虚拟机用同一个 `debian:trixie` 的 Mesa。
- 比较规则：逐像素比较，每个通道允许 ±2 的误差，最多允许 0.1% 的像素超出误差。
- 设置环境变量 `NEKOLAND_UPDATE_GOLDEN=1` 时，测试改为覆盖 golden 文件，不做比较。golden 文件的更新要随相关的代码改动放在同一次提交里。
- 测试失败时，把实际截图和差异图写进 `target/test-artifacts/`，方便人或 agent 直接打开查看。

## 7. CI

GitHub Actions，`debian:trixie` 容器，和开发虚拟机保持一致：

| job | 内容 |
|---|---|
| `check` | `cargo fmt --check`；`cargo clippy --workspace --all-targets -- -D warnings` |
| `test` | 装 Mesa（llvmpipe）和 dbus，然后 `cargo test --workspace` |
| `aarch64` | 装 arm64 的 multiarch 开发包和交叉编译器，`cargo build --target aarch64-unknown-linux-gnu`；纯逻辑的 crate 用 qemu-aarch64 跑单元测试 |
| `bench` | `cargo bench -p nekoland-shell`，检查 02 §7 的 update 开销预算 |

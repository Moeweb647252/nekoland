# nekoland：给 agent 的工作说明

nekoland 是用 bevy_ecs 和 smithay 写的 Wayland 合成器，内置界面用 egui 画，目标是在平板上做出像桌面一样的体验。

## 1. 先读

| 文件 | 内容 |
|---|---|
| `docs/plan.md` | 任务清单。按编号做；§0 是当前进度，§5 是工作约定 |
| `docs/spec/README.md` | 规格的入口：范围、约定、术语、各章目录。硬性要求写成 **R-领域-序号** |
| `docs/spec/*.md` | 任务表「spec」一列里的章节，动手前读完 |
| `docs/metrics.md` | 度量记录 |

- spec 是实现的依据。spec 写的是目标行为，代码还在跟进：代码和 spec 对不上时，先看 plan 里有没有对应的任务，按 spec 改代码。
- 觉得 spec 不合理，先提出修改，不要直接改了就照着写代码（spec README）。做法：
  - spec 的修改单独提交，提交信息以 `spec:` 开头，不和代码混在一个提交里；
  - 在 `docs/plan.md` §0 写一句改了什么、为什么；
  - 等用户确认以后，再写依赖这项修改的代码。
  - 没经确认的修改会被回退，例子见 `docs/spec/proposals/`。为了让验收通过而放宽 spec（比如加豁免、删掉还没实现的 Message），不算合理的修改。
- spec 和 plan 里没有的功能不要顺手加，先提出来（plan §5）。

## 2. 写 smithay、bevy、egui 代码之前先读 skill

这三个库钉在比大多数教程都新的版本上，API 名字和网上的写法对不上。不要凭记忆写，先读对应的 skill，再对着本地源码核对。

| 要动的代码 | 先读 |
|---|---|
| `crates/nekoland` 里的 Wayland handler、后端、渲染、`bridge/` | `.agents/skills/nekoland-smithay/SKILL.md` |
| `crates/nekoland-shell`，或在 `crates/nekoland` 里读写 World | `.agents/skills/nekoland-bevy-ecs/SKILL.md` |
| `crates/nekoland-ui`，`crates/nekoland` 里的 `ui_*.rs` 和界面相关的 `bridge/` | `.agents/skills/nekoland-egui/SKILL.md` |

一个任务常常同时涉及几个库，涉及到的都要读。

## 3. crate

| crate | 职责 |
|---|---|
| `nekoland` | 可执行文件：calloop 主循环、smithay handler、后端、渲染、输入分发、bridge、D-Bus、IPC 服务端；egui 的离屏绘制和输入转换 |
| `nekoland-shell` | 策略，纯 ECS。World 归它私有，对外只有 `Shell` 接口；不依赖 smithay、calloop、wayland-*、egui |
| `nekoland-ui` | 内置界面的主题、控件、各界面块的 View 和绘制函数；不碰 World、GL、smithay |
| `nekoland-config` | 配置结构、默认值、解析、校验 |
| `nekoland-ipc` | IPC 请求和响应类型 |
| `nekoland-testclient` | 测试用的 Wayland 客户端、D-Bus 模拟服务、虚拟触摸屏 |

依赖方向和边界见 spec 01 §2（R-CRATE-1 到 R-CRATE-3）。

## 4. 提交前

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- 改了界面或渲染：打开 `target/test-artifacts/` 里的实际截图看一眼（spec 11 §6）。
- 改了重画、timer 或主循环：跑唤醒测试，静止时不得有唤醒（spec 11 §5，01 R-LOOP-*）。
- 修 bug 要附一个能复现它的测试（R-TEST-2）。
- U0-15 到 U0-27 期间，每个任务结束时把下面几个数记进 `docs/metrics.md`，只许减少（plan U0-15、U0-26）：
  - `shell_write_api` 测试里白名单的长度；
  - bin 里 `relayout()` 和 `dispatch()` 的调用数；
  - bin 里 `queue_redraw` 和 `queue_all_outputs()` 的调用数，两个加起来算；
  - bin 里构造 `UiActionMsg` 的地方数，U0-25 做完应为 1（spec 02 R-ECS-11）；
  - shell 里 `fn …(world: &mut World)` 的个数（spec 02 R-ECS-7）。

  ```sh
  grep -rn "\.relayout()\|\.dispatch()" crates/nekoland/src | wc -l
  grep -rn "queue_redraw\|queue_all_outputs()" crates/nekoland/src | grep -v "fn queue_" | wc -l
  grep -rn "UiActionMsg {" crates/nekoland/src | wc -l
  grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src | wc -l
  ```
- 每轮主循环只跑一次调度，靠结构保证：shell 里的 `self.app.update()` 和 bin 里的 `shell.update(` 各只出现一次，有扫源码的测试（plan U0-26）。
- 删计数器、删测试断言、改验收，和改 spec 一样要先提出来，等用户确认。
- 把策略搬进 shell 时，照 `.agents/skills/nekoland-bevy-ecs/SKILL.md` §9 拆成 system，不要整段搬进一个大 system。
- `Shell` 的写方法以 `shell_write_api` 的白名单为准，只许删不许加；要加先改 spec 02 §6（R-ECS-6）。不要用改名、包一层函数之类的办法让计数下降。

## 5. 约定

- 一个任务一个提交，提交信息带任务编号，相关的话再带需求编号，比如 `U0-13: ui surfaces keyed by entity (R-CRATE-3)`（plan §5）。
- 不为个别应用或个别机型提前写特判，真机上出了问题再修。
- `deprecated` 分支是旧架构，只当反面清单看，不照着它写（research/implementation-path.md 第 0 节）。
- 从 anvil、niri、catacomb 移植的代码，文件头写明出处、原作者和原授权（spec README「约定」）。

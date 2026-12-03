---
name: nekoland-bevy-ecs
description: 在 nekoland 里写或改 bevy_ecs / bevy_app 相关代码时使用：nekoland-shell 里的组件、资源、Message、system 和 SystemSet，`Shell` 接口（update、send、sync_*、spawn_*），以及 nekoland crate 通过 Shell 访问 World 的方式。给出钉死的 bevy 0.20 版本、和旧教程不同的 API 名字、Message 的生命周期、变更检测的陷阱，以及「World 归 shell 私有」的规则。动 crates/nekoland-shell，或在 crates/nekoland 里碰 World 之前先读。
---

# bevy_ecs（nekoland）

版本比大多数教程新，API 名字有变化。写之前先看源码，不要凭记忆。

## 1. 版本和源码

- `bevy_ecs` 和 `bevy_app` 都是 0.20.1，`default-features = false, features = ["std"]`（根 `Cargo.toml`）。
- 本地源码：

  ```
  ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/bevy_ecs-0.20.1/src
  ~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/bevy_app-0.20.1/src
  ```

- 没开 `multi_threaded`，默认执行器是 `SingleThreadedExecutor`（`schedule/executor/mod.rs:48`）。system 一个接一个跑，不会并行：不必为并行调整数据划分，也别指望靠并行提速。
- 只用到 bevy_ecs 和 bevy_app，不要引入别的 bevy crate。要加依赖先说明理由。

## 2. 先读的 spec

| 内容 | 读 |
|---|---|
| 调度顺序、SystemSet、组件、资源、Message | `docs/spec/02-ecs.md` |
| `Shell` 接口（bin 访问 World 的唯一入口） | `docs/spec/02-ecs.md` §6 |
| crate 边界、World 归属 | `docs/spec/01-architecture.md` R-CRATE-1、R-CRATE-2、R-STATE-* |
| 手势识别器写成纯状态机 | `docs/spec/05-input.md` §4 |
| 测试要求 | `docs/spec/11-testing.md` R-TEST-1、R-TEST-2 |

## 3. 本项目的硬规则

- **World 归 `nekoland-shell` 私有**（R-CRATE-2）。`App` 和 `&mut World` 不出 shell。`nekoland` crate 里：
  - 读：`Shell::world()` 拿 `&World`；
  - 写：发 Message（`Shell::send`），或者调 02 §6 表里列出的方法。
- 不要在 `nekoland` 里写 `world_mut()`、`app_mut()`、`app.add_systems`、`app.world_mut().spawn(..)`。过渡期留着的 `#[deprecated] world_mut()` 和 `#[doc(hidden)] app_mut()`（`nekoland-shell/src/shell.rs`）只许减少调用，不许新增（plan U0-10）。
- **现状和目标不一样**：spec 里的 `ExportSet`、`Handles`、`OwnedTouch` 是 plan U0-10、U0-12、U0-14 要做的，代码里可能还搜不到。bin 里现在还有两百多处 `world_mut()`。搜不到 spec 里的名字时，先看 plan 对应的任务，按 spec 实现，不要另起一个名字。
- 要新增一个 `Shell` 写方法，先改 spec（R-ECS-6）。能用 Message 就用 Message。
- 所有 system 和 SystemSet 都由 shell 注册（`IngestSet`、`PolicySet`、`ExportSet`），bin 不往 `App` 里加 system。
- smithay 的对象不进 World（shell 不依赖 smithay，R-CRATE-1；World 不出 shell，R-CRATE-2）。bin 的数据放在 `Handles`，按 `Entity` 索引。
- 策略 system 只读写 shell 定义的组件、资源、Message 和 `PendingOps`（R-ECS-1）。跨 system 传数据用组件、资源或 Message，不要把别的 system 需要看到的状态藏在 `Local` 里（R-ECS-2）。
- 时间只从 `FrameClock` 资源读，不在策略里调 `Instant::now()`。动画按所在输出的 `next_present` 采样（spec 04 §4）。测试用手动时钟，所以这条是确定性的前提。
- 策略不调用 smithay，对外只有两种影响，见 R-STATE-2。
- `PendingOps` 是唯一的出站操作队列，`update()` 结束时移进 `UpdateOutput.ops`，由 bin 按顺序执行（R-ECS-3）。不要另开一条 shell → bin 的通道。
- 高频事件（commit、触摸移动）里不增删组件，只就地改值或写 Message，避免 archetype 迁移（R-ECS-4）。
- **资源也是实体**（bevy 0.19 起）。资源实体带 `IsResource` 组件（`resource.rs:124`），而且它**不在**默认查询过滤里。所以 `Query<Entity>`、`Query<EntityRef>`、`Query<EntityMut>` 这类宽泛查询会把资源也查出来，必须加 `Without<IsResource>`（R-ECS-5；bevy 自己的测试也这么写，见 `schedule/mod.rs:1058`）。带具体组件的查询不受影响。

### 在 `&World` 上读

- `world.query::<D>()` 要 `&mut World`（`world/mod.rs:1864`），拿着 `&World` 用不了。**不要因为这个去调 `world_mut()`**，`bridge/control_center.rs` 的 `network_password_field(&mut World)` 就是这个反例。
- 每帧都要遍历的东西（按层级排好的窗口、layer、界面块），由 shell 提供只读遍历方法（02 §6「读」）。没有就在 shell 里加一个。R-ECS-6 只限制写方法，读方法可以加。
- 偶尔查一次：`world.try_query::<D>()` / `try_query_filtered::<D, F>()` 只要 `&World`，返回 `Option`，组件从没注册过时是 `None`（`world/mod.rs:1939`、`:1966`）。单个值用 `world.get::<T>(entity)`、`world.get_resource::<R>()` 或 `Shell::resource::<R>()`。

## 4. 0.20 里和旧教程不同的名字

以下都已对着源码核实。

| 要做的事 | 0.20 的写法 |
|---|---|
| 缓冲的、可多次读取的通知 | **Message**：`#[derive(Message)]`、`MessageWriter<M>`、`MessageReader<M>`、`Messages<M>`、`App::add_message::<M>()`、`World::write_message(m)`（`world/mod.rs:3041`） |
| 观察者那套 | `Event` / `EntityEvent`（`event/mod.rs`）。bin 发给 shell 的数据不要用它，用 Message |
| 取唯一的实体 | `Query::single()` 返回 `Result`（`system/query.rs:2242`）；也可以用 `Single<D>` 系统参数（`:2995`） |
| 组件被移除的通知 | `RemovedComponents<T>`，`removed.read()`（`lifecycle.rs:578`） |
| 实体 id 存成整数 | `Entity::to_bits()` → `u64`（`entity/mod.rs:566`）；解码用 `Entity::try_from_bits(bits)`，返回 `Option`（`:592`）。`from_bits`（`:578`）遇到无效值会 panic |
| 同一个 Query 里同时可变地拿两个实体 | `query.get_many_mut([a, b])`（`system/query.rs:2004`） |
| 资源实体的标记 | `IsResource`（`resource.rs:124`），见 §3 R-ECS-5 |
| 临时运行一个 system | `World::run_system_cached_with`（`system/system_registry.rs:825`） |
| 清变更标记 | `World::clear_trackers()`（`world/mod.rs:1796`） |
| 主调度顺序 | `First → PreUpdate → Update → PostUpdate → Last`（`bevy_app/src/main_schedule.rs`） |

## 5. Message 的生命周期

- `Messages<M>` 只保留最近两次 `update` 之间写入的内容，没读的第二次 `update` 之后就丢了（`message/messages.rs` 的文档）。
- `add_message::<M>()` 做的事是在 World 里登记 `Messages<M>`（`bevy_app/src/sub_app.rs:391`）；`First` 里的 `message_update_system` 负责滚动这些缓冲（`sub_app.rs:91`）。每个 Message 类型都要用 `add_message` 注册，没注册就没有 `Messages<M>`，读写它的 system 也就没有可用的缓冲。
- 每个 `MessageReader` 各自记游标，同一条消息可以被多个 system 读到。
- 写入方和读取方之间没有顺序约束时，能不能在同一轮读到是不确定的。要保证同一轮处理，就用 `.before()` / `.after()` 或同一个有序的 SystemSet。
- 写 system 时按「每次 `update` 都把它读完」来写，不要依赖「晚一轮也还在」。

## 6. 变更检测的陷阱

- `App::update()` 结束时会调 `World::clear_trackers()`（`bevy_app/src/sub_app.rs:158`）。它做两件事：滚动 `RemovedComponents` 的缓冲，并把 `World` 的 `last_change_tick` 推到当前（`world/mod.rs:1796`）。
- 不在 system 里、直接对 `&World` 做的变更查询，是相对「上一次 `clear_trackers`」判断的（`query/state.rs:387`、`world/mod.rs:2232` 的文档）。`update()` 刚结束时，`Changed<T>`、`Added<T>`、`is_resource_changed` 看到的都是「没变」。
- 所以 bin 拿着 `&World` 判断不出这一轮 `update` 里改了什么。shell 要在 `PostUpdate` 的 `ExportSet` 里把变化整理进 `UpdateOutput`（`configures`、`outputs`、`redraw`、`ops`），bin 只读这个结构（spec 02 §6）。
- 在 system 里，`Changed`、`Ref<T>`、`Res::is_changed()` 都是相对这个 system 上一次运行的，可以正常用。
- 想让别的 system 知道某件事发生了，由写入方显式写 Message，不要让读取方靠比较前后值去猜。

## 7. 写 system 时常见的错误

- 一个 system 里有两个 `Query` 都可变访问同一种组件，system 初始化时就会 panic。办法有两种：加 `Without<…>` 让两个查询不可能匹配到同一个实体；或者把两个查询放进 `ParamSet`，一次只用其中一个。
- 在 system 里 spawn/despawn 用 `Commands`，效果要到同步点才可见。同一个 system 里 spawn 之后马上 `get` 会拿不到。需要立即可见，改成独立的 exclusive system，或者分到两个有顺序的 system。
- 删除实体时同步清掉 bin 的 `Handles` 里对应的项，否则句柄泄漏。通过 `Shell::despawn` 做，不要在两边各删一次。
- 组件放进去之前想清楚「谁写、谁读」，并写进 spec 02 的表里。没有写入方的组件和没有读取方的组件都不要加。
- 不要为了绕过 Message 的延迟，把状态直接塞进 `Resource` 让 bin 去改。

## 8. 测试

- shell 的测试不需要 smithay：建 `Shell`，`send` 若干 Message，`update`，再读 `world()` 或 `UpdateOutput` 断言。策略的集成测试只用 `Shell` 的公开 API，不用 `world_mut()`。
- 手势识别器、舞台转换、电源状态机、屏幕键盘、事务都要有单元测试，覆盖阈值附近的边界（R-TEST-1）。识别器写成纯状态机，喂 `OwnedTouch` 之类的 Message，不碰 World 之外的东西。
- 每个 bug 修复附一个能复现它的测试（R-TEST-2）。
- 提交前：`cargo test -p nekoland-shell`、`cargo clippy --workspace --all-targets -- -D warnings`。
- 每个任务结束时把 `AGENTS.md` §4 列的几个数记进 `docs/metrics.md`，只许减少（plan U0-15）。

## 9. 把策略落成 system（spec 02 R-ECS-7 到 R-ECS-10）

把策略从 bin 搬进 shell，要按数据流拆开，不要整段搬进一个 system，也不要挂成 `Shell` 的方法。以“拖标题栏到左边缘，松手分屏”为例：

1. **bin**：按下时用 `Shell::touch_owner` 判归属；归合成器的触点 `send(OwnedTouch)`。bin 到此为止。
2. **`PolicySet::Input`**：标题栏拖动的 system 用 `MessageReader<OwnedTouch>` 读触点，只处理这个输出上 `OutputGesture::WindowDrag` 分支里的识别器（spec 02 §2.1）。识别器是普通 Rust 类型（R-ECS-10），输出写成内部 Message，比如 `StageCmd::Snap { window, side }`；预览框写进 `SnapPreview` 组件。跟输出、窗口、界面块绑定的状态挂在对应实体上，不放进全局资源（02 §3）。
3. **`PolicySet::Stage`**：用 `MessageReader<StageCmd>` 改 `OutputStage`。合法性检查放在这一步，比如分屏的最小宽度。
4. **`PolicySet::Layout`**：舞台、工作区、`SizeHints` 变了才重算（`Changed<…>` 或 `run_if`），用 `set_if_neq` 写 `TargetRect` 和 `TargetStates`。
5. **`ExportSet::Configure`**：把 `Changed<TargetRect>` 的窗口整理进 `UpdateOutput.configures`。`PolicySet::Animate` 写的 `Visual`，由 `ExportSet::Damage` 换算成重画。

- 系统事件也一样：`SystemMsg` 在 `IngestSet` 里写进资源，值没变就不写；`PolicySet::System` 里的 system 靠 `Changed` 或 `is_changed()` 响应。
- 内置界面：`UiActionMsg` 在 `PolicySet::Input` 里换成 `StageCmd`、`SystemCmd` 之类的内部命令，不在一个 system 里直接改到底。
- 新加的内部 Message、资源、组件，先写进 spec 02 的表（§2 到 §4），写清谁写谁读，再写代码，放在同一个提交里。
- 自查：
  - `grep -rnE "fn [a-z_0-9]+\((world|w): &mut World" crates/nekoland-shell/src` 只剩 spec 02 §1 列出的例外；
  - 上表每个 SystemSet 里至少有一个 system；
  - 没有输入、也没有动画的一轮 `update()`，排版 0 次；
  - shell 里没有超过 100 行的 system 函数。

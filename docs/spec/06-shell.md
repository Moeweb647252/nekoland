# 06 外壳：窗口模型

## 1. 舞台

每个输出有一个 `Stage` 组件：

```rust
#[derive(Component)]
pub struct Stage {
    pub mode: StageMode,
    pub recents: Vec<RecentItem>,      // MRU，最近用过的在前；只包含这个输出上的应用窗口，不含子对话框
    pub transition: Option<Transition>,
}

pub enum RecentItem {
    Single(Entity),
    Split { first: Entity, second: Entity, ratio: Ratio }, // 分屏的一对窗口算一项，窗口列表里是并排的两张缩略图
}

pub enum StageMode {
    Canvas,                                // 自由桌面：所有窗口浮动在可平移的画布上
    Single(Entity),                        // 最大化：一个窗口铺满工作区
    Split { first: Entity, second: Entity, ratio: Ratio, focused: Side }, // 横屏左右分，竖屏上下分
    Overview { from: Box<StageMode> },     // 窗口列表：当前输出上的所有窗口缩小后平铺（07 §10）
}

pub enum Transition {
    Interactive { gesture: GestureKind, progress: Vec2 },       // 跟手阶段
    Animating { from: StageMode, to: StageMode, spring: Spring }, // 松手后的动画
}
```

- 舞台只描述应用窗口。顶栏、弹出层、Launchpad、屏幕键盘这些内置界面各有自己的资源。
- 子对话框跟着父窗口走：父窗口在前台，子对话框就显示在它上面；父窗口去了后台，子对话框也一起隐藏。

## 2. 窗口生命周期

1. **创建**：`new_toplevel` 时 spawn 实体（03 §2.2），这时带 `Unmapped`，`OnOutput` 设为活动输出。活动输出是最近一次明确操作输入所在的输出（05 §1）：触摸按下、指针按键或滚轮、触控板/多指手势开始更新它；普通指针悬停和键盘不更新。
2. **初始 configure 与窗口规则**：客户端第一次 commit 时，先按 `[window]` 全局默认策略再按 `[[window_rule]]` 声明顺序叠加匹配（`app_id` / `title` 支持 `*`、`?` 通配符；零外部依赖），计算 `initial_configure`：
   - 应用窗口：
     - 目标输出：规则指定 `output` 且存在并已启用时使用它，否则沿用活动输出；
     - 装饰偏好：`decoration` 取规则值或 `[window].decoration`，按 03 §2.4 真值表与 `WantsDecoration` 协商（客户端未绑定装饰对象时始终为 `Client`）；
     - 浮动尺寸：规则指定 `size` 时以该外框尺寸为基准并夹紧到工作区，否则按窗口自身尺寸/尺寸提示得到浮动尺寸，居中放进画布视口；
     - 初始模式：取规则 `mode` 或 `[window].default_mode`（默认 `floating`；若为 `maximized` 或 `fullscreen`，首帧直接以对应状态 configure 并在映射时进入 `Single` / 全屏态）。
   - 子对话框：不套用 `mode` / `size` / `output` 规则，尺寸填 0，让客户端自己决定。
   - 状态：`activated`（以及规则/默认策略要求的 `maximized` / `fullscreen`）。
3. **映射**：第一次带 buffer 提交时，去掉 `Unmapped`，写 `ClientMsg::Mapped`。舞台按 §3 处理；若客户端在 `initial_configure` 之后、`Mapped` 之前才补发 `app_id` 或 `title`，允许在首次 `Mapped` 时补匹配并应用一次 `mode`（`size` 与 `decoration` 以首次 configure 为准，避免二次跳变）。命中的 `[[window_rule]]` 的 `mode`/`size`/`output` 只在首次映射时生效，不因配置热重载强行改变既有窗口状态。
4. **运行**：commit、标题变化等按 03 §2.1 同步。
5. **销毁**：`toplevel_destroyed` 时写 `ClientMsg::Destroyed`，然后立刻 despawn。策略收到消息后，从 MRU、舞台和焦点里清掉这个实体。
   - v1 没有关闭动画。窗口列表里的缩略图动画只用缩略图自己的 `Visual`。

**MRU 更新规则**：

- 打开、点击或触摸窗口、在窗口列表或窗口切换器里切过去、激活请求，都会把窗口移到 MRU 最前。
- 底边横滑和四指横滑切换窗口时不立刻改 MRU，否则连续横滑时顺序会乱跳。
- 切过去之后，用户第一次触摸或按键落到这个窗口上（`ClientMsg::InteractedWith`），才把它移到最前。这样不需要任何 timer。

## 3. 舞台转换

| 当前 | 事件 | 结果 |
|---|---|---|
| 任意 | 新应用窗口映射 | 保持 `Canvas`；窗口保持浮动、置顶并放到 MRU 最前。不管是谁开的窗口都切到前台 |
| `Single(w)` | `w` 关闭，或请求最小化 | 切到 MRU 里的下一项；MRU 为空就回 `Canvas` |
| `Split(a, b)` | `a` 关闭，或请求最小化 | `Single(b)` |
| `Canvas` / `Single` / `Split` | 底边上滑后停顿、四指下滑、`Super+W` | `Overview { from: 当前 }`（窗口列表，07 §10） |
| `Canvas` / `Single` / `Split` | 底边横滑、四指横滑、窗口切换器选定 | 切到 MRU 里当前项的前一项、后一项或选中项，规则同下面的“点窗口” |
| `Overview` | 点窗口 | 单个窗口 → 回到 `Canvas`，视口平移到这个窗口并聚焦；分屏的一对 → 恢复那个 `Split` |
| `Overview` | 缩略图上滑，或点它的 × | 关闭那个窗口（`Op::CloseWindow`），其余缩略图重新平铺 |
| `Overview` | 把缩略图拖到左右边缘松手 | `Split { first: 拖动的窗口, second: from 里的前台窗口 }`，拖动的窗口放在拖去的那一侧 |
| `Overview` | Esc、点空白处、四指上滑、再按 `Super+W` | 回到 `from` |
| `Canvas` | 标题栏拖到左右边缘松手、`Super+Shift+←/→`、窗口菜单的“左半屏 / 右半屏” | `Split { first: 这个窗口, second: MRU 里它后面最近的窗口 }`，这个窗口放在对应的一侧。没有别的窗口时不分屏，拖动时也不出现预览框 |
| `Split` | `Super+Shift+←/→`、窗口菜单的“左半屏 / 右半屏” | 聚焦的窗口换到对应的一侧；已经在那一侧就不变 |
| `Canvas` | 标题栏拖到顶栏下方松手、双击标题栏、`Super+↑`、最大化按钮、窗口菜单的“最大化” | `Single(w)` |
| `Single(w)` | 拖标题栏往下拉超过 24 px、双击标题栏、`Super+↓`、最大化按钮、窗口菜单的“还原” | 回到 `Canvas`，`w` 回到它的 `CanvasRect`；拖动时跟着手指 |
| `Split(a, b)` | 拖其中一个的标题栏往下拉超过 24 px | 回到 `Canvas`，两个窗口都回到各自的 `CanvasRect`，被拖的那个跟着手指 |
| `Split` | 分隔条拖到边缘 | `Single(留下的那一侧)` |
| `Canvas` | 窗口菜单的“居中” | 视口平移到让这个窗口居中 |
| `Single(w)` | `w` 请求全屏 | `w` 的 `TargetStates` 加上 fullscreen，顶栏隐藏，工作区变成整个输出 |
| `Split` | 有窗口请求全屏 | 不生效，记一条日志 |
| 任意 | 通过校验的激活请求 | 把目标窗口切到前台，规则同“点窗口” |

- 进入 `Single` 或 `Split` 时不改窗口的 `CanvasRect`，回到 `Canvas` 时窗口按它复位。
- Launchpad 和窗口切换器是内置界面，不是舞台状态；打开它们不改 `StageMode`。
- MRU 里的分屏项：进入分屏时，两个窗口原来的 `Single` 项合并成一个 `Split` 项；退出分屏或其中一个关闭时，拆回 `Single`。
- 进入分屏前要检查尺寸：两侧各自的宽度（竖屏时是高度）都要不小于 `max(窗口的最小尺寸, 320 px)`，不满足就拒绝，弹回原状。
- 分屏的 `ratio` 只能取 1/3、1/2、2/3。

## 4. 布局

**工作区** = 输出的逻辑矩形，依次扣掉：

1. 顶栏：可见且前台没有全屏应用时；
2. layer-shell 的独占区域（`ExclusiveZones`）；
3. 屏幕键盘：可见，且处于“缩小应用”模式时（08 §5）。

**各类窗口的 `TargetRect`**：

| 情况 | TargetRect |
|---|---|
| 画布上的窗口 | `CanvasRect` 减去视口偏移 |
| `Single(w)` | 整个工作区 |
| 全屏的 `Single(w)` | 整个输出 |
| `Split` | 按 `ratio` 切开工作区，中间留 12 px 的分隔条（触摸判定区 24 px） |
| 子对话框 | 尺寸取客户端想要的大小，限制在 `[最小尺寸, 工作区四周各留 32 px]` 之间，居中放在父窗口的 `LayoutRect` 上 |
| 后台窗口 | 尺寸保持上一次的值。状态（比如加上 `suspended`）变化时照常发 configure |
| 窗口列表（`Overview`）中的窗口 | `TargetRect` 不变。缩略图的矩形由平铺布局另外算出，存在 `ThumbnailRect` 组件里（07 §2.9、§10） |

- 由合成器画标题栏的窗口（07 §3.2），`CanvasRect`、`TargetRect`、`LayoutRect` 都指含标题栏的外框；发给客户端的 configure 尺寸扣掉标题栏高度，客户端内容画在标题栏下方。

**TargetRect 和 LayoutRect**：

- **R-SHELL-1**：`TargetRect` 的尺寸变化通过 configure 发给客户端。`LayoutRect` 要等客户端提交了对应那次 configure 的 buffer 才更新；属于事务的，在事务完成时一起更新。只改位置、不改尺寸时，`LayoutRect` 立即更新。
- 客户端提交的尺寸和 `LayoutRect` 对不上时：
  - 偏小：在 `LayoutRect` 里居中，四周补背景色；
  - 偏大：裁剪。v1 不做缩放，因为缩放后输入坐标的映射会变复杂。

**configure 的内容**：`size`、`bounds`（工作区尺寸）和 `states`。用 `send_pending_configure()` 发送，没有变化就不发。

## 5. 事务

一次布局变化要改多个窗口的尺寸时，所有窗口的新画面要在同一帧上屏，不能一个已经变了、另一个还是旧的。

**触发**：旋转、进入或退出分屏、拖动分隔条、屏幕键盘弹出或收起、全屏切换、输出缩放变化。布局 system 遇到这些情况时，设置 `PendingTransaction { reason, output_transform }`。旋转时 `output_transform` 带上新的输出变换，其余情况为 `None`。

**机制**沿用 niri `src/utils/transaction.rs` 的设计：

1. `ExportSet::Configure` 把本轮 `TargetRect` 尺寸发生变化的窗口归进同一个事务，放进 `UpdateOutput`；bin 照着给每个窗口发 configure，并记下 serial。
2. 每个窗口有一个 pre-commit hook：如果这次提交 ack 的是事务里那个 configure，而事务还没完成，就用 `add_blocker` 加一个阻塞，让这次提交先不生效。
3. 所有成员都提交过，或者到了截止时间（300 ms，`TransactionDeadline` timer），事务完成：
   - 解除所有阻塞；
   - 所有成员的 `LayoutRect` 一起更新；
   - `output_transform` 不为空时，bridge 在这时写 `OutputMode.transform` 并同步到 smithay `Output`。策略不得提前改 `OutputMode.transform`，否则变换会比窗口尺寸先生效；
   - 只标脏一次。
4. 事务进行期间，画面继续显示旧的 buffer 和旧的 `LayoutRect`。
5. 成员中途被销毁，就把它从事务里移除。

## 6. 旋转

1. **触发**：传感器（09 §6）、控制中心、IPC。`Rotation.target` 设为新方向。
2. 如果有触点按着，等全部抬起再继续。
3. **快照**：把当前画面渲染成纹理（04 §8）。
4. **布局**：按新方向重新计算工作区和所有可见窗口的 `TargetRect`，发起事务：原因是 `Rotation`，`output_transform` 是新的变换。
5. **事务完成时**：输出变换、窗口尺寸、触摸映射一起切换。
6. **动画**：快照从旧角度转到新角度并淡出，新画面在它下面。

## 7. 焦点和激活

**键盘焦点的优先级**，从高到低：

1. 锁屏 surface；
2. 内置界面（`FocusTarget::Internal`）：打开着的菜单、弹出面板、对话框、Launchpad，以及获得焦点的内置文本框。键盘事件交给 egui（05 §5、07 §2.3），关闭后焦点还给原来的目标；
3. `keyboard_interactivity = Exclusive` 的 layer surface（top 或 overlay 层）；
4. 前台应用最上层的模态子对话框；
5. 前台应用里最近一次被触摸或点击的窗口。分屏时就是 `focused` 那一侧；
6. 被点到的 `OnDemand` layer surface；
7. 没有焦点：`Canvas` 背景和窗口列表时。

- 屏幕键盘永远不拿键盘焦点。
- 焦点变化写 `Op::FocusKeyboard`。text-input 的焦点由 smithay 跟着键盘焦点走。

**激活 token 的校验规则**：

- 客户端申请的 token：有效的条件是，申请时带的 serial 是 seat 最近一次输入的 serial，并且申请者当时拿着焦点。有效期 10 秒。
- 校验不通过的激活请求一律忽略。v1 不做“请求注意”的提示。

## 8. 后台窗口和帧回调

**R-SHELL-2**：不在屏幕上的应用窗口要收到 xdg-shell 的 `suspended` 状态，同时停发帧回调（04 R-RENDER-5）。

“不在屏幕上”包括：

- 不是前台窗口；
- 舞台是窗口列表。缩略图显示的是窗口最后一帧，不让窗口继续渲染；`Canvas` 中可见的窗口继续渲染；
- 输出熄屏；
- 会话锁定。

窗口回到前台时，去掉 `suspended`，并且马上发一次帧回调，让它尽快画出新的一帧。

## 9. 动画

- 统一用弹簧模型（阻尼谐振子，质量取 1），参数是刚度和阻尼比，来自配置 `[animation]`。实现参考 niri 的 `src/animation/spring.rs`。
- 动画没有固定时长。位置和速度都小于阈值时结束；阈值按量纲区分（像素位移 vs 归一化 `0..1` 比例/透明度/进度），不得混用像素阈值判定归一化量。
- 弹簧推进为纯 `dt` 积分，不自持时钟；`has_work()` 与 `is_at_rest()` 必须严格互斥；一旦满足静息条件或收敛到站，必须把位置精确吸附到目标值且速度归零，禁止出现“已到站但仍报告有工作”或停在近零处永不结束的状态。
- 采样时间取 `FrameClock` 里动画实体所在输出的 `next_present(output)`（04 §4），多输出各自独立采样，不得对所有输出取全局最小值；线性淡出（如菜单 100 ms 关闭）亦按所在输出时钟推进，首帧不得吞帧。
- **R-SHELL-3（逻辑与呈现分离）**：
  - 业务资源（`ControlCenter`、`NotificationPanel`、`Launchpad`、`WindowListState`、`TopBarMenu`）只保存逻辑开关与业务状态，不保存动画进度、弹簧或退场克隆字段；过渡动画和退场保活挂在对应实体（`UiSurface` 的 `UiTransition`、窗口的 `VisualAnimation`）上。
  - 输入命中、点外部关闭（`Dismiss`）和键盘焦点只读逻辑开关状态，不得依赖退场动画进度。逻辑关闭发出的当帧，键盘焦点立即归还、点击立即透传给下方窗口，退场动画仅在视觉上继续播放直至收敛后由生命周期 system 删除实体。
  - 离散开合（点击、快捷键、系统事件）以零初速度启动弹簧；仅手势释放（`Commit`）携带限幅初速度；手势取消（`Cancel`）必须清除跟手态并回弹至当前逻辑目标，不得残留 `tracking`。
  - 正在动画时收到新目标必须保留当前位置与速度重定向（retarget），不得忽略或强行重置；所有弹簧均从 `ShellConfig` 取 `[animation]` 参数，配置热重载同步更新活动弹簧。
- 动画只写实体上的呈现组件（`Visual`、`UiOffset`、`UiOpacity`、`UiScale` 及窗口列表缩略图呈现插值），不碰 `TargetRect`；动画进行期间不得每帧标脏业务资源或触发 `PolicySet::Layout` / `PolicySet::Focus`。
- 配置 `animation.slowdown` 可以按比例放慢所有动画，调试用。
- 动画进行时，每轮只向该实体所在输出写 `RedrawRequest`；结束后不再写（04 §3）。

## 10. 多输出（M6）

- 每个输出有自己的 `Stage`。新窗口和没有指定 `wl_output` 的 layer 打开在活动输出上。
- 活动输出失效（输出移除）时，先回退到内置输出（`OutputInfo.internal`），没有内置输出再取第一个输出；没有输出时为 `None`。输出重新出现时不自动抢回，等下一次明确操作输入再更新。
- 输出被拔掉或通过 `[output.*].enabled = false` 禁用时，它上面的窗口移到内置输出（或其余已启用输出），放进 MRU 末尾，处于后台状态；被禁用的输出同时停交帧并从活跃布局与 `ActiveOutput` 摘除，但保留其物理连接器/headless 规格缓存，直到热重载改回 `enabled = true`（重建输出）或物理拔出（清理缓存）。若禁用请求会令系统无任何可用输出，记录告警并忽略该禁用项。
- 把窗口移到另一个输出：窗口菜单的“移到另一个显示器”（07 §5.3）、快捷键 `move-to-next-output`（05 §5），或者 IPC 命令 `move-window`。
- 不做镜像。

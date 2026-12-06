# 08 屏幕键盘

屏幕键盘做进合成器（research 第 10 节）。基础设计见 research 6.1，本文把它细化到可以直接实现的程度。

## 1. 布局文件

布局用 TOML 描述。内置一套默认布局（`include_str!`），用户可以在 `$XDG_CONFIG_HOME/nekoland/osk/` 下放同名文件覆盖。

```toml
name = "us"

[[layer]]
id = "base"
rows = [
  ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
  ["a", "s", "d", "f", "g", "h", "j", "k", "l"],
  [{ key = "shift", width = 1.5 }, "z", "x", "c", "v", "b", "n", "m", { key = "backspace", width = 1.5 }],
  [{ key = "layer:symbols", label = "?123", width = 1.5 }, { key = "ime", label = "中/英" },
   { key = "space", width = 5 }, ".", { key = "enter", width = 1.5 }],
]

[[layer]]
id = "symbols"
rows = [ ... ]

[alternates]           # 长按弹出的候选字符
e = ["é", "è", "ê", "ë"]
```

按键动作：

| 写法 | 含义 |
|---|---|
| 单个字符串，比如 `"a"` | 输入这个字符。大写层自动转换 |
| `shift` | 单击：下一个字符大写。300 ms 内连按两下：大写锁定 |
| `backspace`、`enter`、`tab`、`space`、`left`、`right`、`up`、`down`、`escape` | 对应的按键 |
| `layer:<id>` | 切换到另一层 |
| `ime` | 切换中英文（§6.4）。不在 Fcitx 模式时这个键不显示，它的宽度分给空格键 |
| `hide` | 收起键盘 |
| `keysym:<名称>` | 发送任意 XKB keysym |

默认布局：

- `us`：QWERTY，包括字母层、符号层和数字层。浮动形态和分离形态用它；
- `us-wide`：停靠形态用。比 `us` 多一排数字键，以及 Tab 和方向键（§2）；
- `numbers`：数字键盘；
- `phone`：电话键盘。

**content purpose 对布局的影响**：

| purpose | 效果 |
|---|---|
| `Digits`、`Number` | 用 `numbers` |
| `Phone` | 用 `phone` |
| `Email` | 字母层，逗号换成 `@` |
| `Url` | 字母层，逗号换成 `/`，再加一个 `.com` 键 |
| `Password`，或 hint 带 `SENSITIVE_DATA` | 字母层；不显示按键预览气泡；不经过 fcitx5（§6） |
| 其他 | 字母层 |

- 分离形态把每一行从中间切开。默认切在正中，键数是奇数时左边少一个；布局文件里可以给每一层写 `split = [5, 5, 4, 2]`，逐行指定左半边的键数。

## 2. 形态和外观

只在有触摸屏的设备上提供。键盘有三种形态：

| 形态 | 说明 |
|---|---|
| 浮动（默认） | 宽 480 的键盘浮在画布上，可以拖到任意位置，记住位置。不改任何窗口的尺寸 |
| 停靠 | 全宽，贴着屏幕底边。高度：横屏为输出高度的 38%，竖屏为 30%（`osk.height_landscape`、`osk.height_portrait`）。用 `us-wide` 布局。可以配合“缩小应用”模式（§5） |
| 分离 | 分成两半，分别贴在左下角和右下角，适合双手握持时用拇指打字。候选栏横跨在两半的上沿 |

- **切换形态**：在键盘顶部的拖动条上长按，或者点拖动条旁边的 `⋯`。选择和浮动形态的位置记在状态文件 `$XDG_STATE_HOME/nekoland/osk.toml` 里。
- 键盘不盖住底边手势区：它放在手势区上方，手势区那条带子仍归系统手势（05 §3），所以键盘弹出时照样能从底边打开 Launchpad 和窗口列表。
- 整个键盘是一个界面块（07 §2.1），用 egui 画。触摸不经过 egui，由 §3 的状态机处理（07 §2.3）。候选栏占键盘顶部的 40 px。
- **外观**（颜色名见 07 §2.5）：
  - 键距 6，圆角 8。字母键用 `surface-3`；功能键用 `surface-2`，显示图标；回车键用 `accent`。
  - 空格键上用小字显示当前输入法，例如“拼音”或“English”，名称来自 fcitx5（§6.2）。不在 Fcitx 模式时不显示。
  - 按下时，键上方弹出放大的字符气泡（密码模式下不显示）；长按时，气泡展开成一行候选字符（§3）。

## 3. 触摸处理

- 键盘上的每个触点各自独立，两只手快速交替按也不会互相干扰。
- 按下：高亮手指下面的那个键。手指滑动时，高亮跟着换到当前位置的键。
- 抬起：提交抬起位置的那个键。抬起时已经滑出键盘区域，就什么都不提交。
- 多个触点同时按着时，按抬起的先后顺序提交。
- 长按 350 ms（`LongPress`，时长取 `osk.long_press_ms`），且该键有候选字符：弹出候选条。滑到某个候选上抬起，就提交那个候选。
- 按住 `backspace`：发的是按键事件，重复由客户端自己做（05 §5）。只有内置文本框需要合成器自己重复，用 `KeyRepeat` timer，延迟 400 ms，间隔 60 ms。
- 在键盘上往下滑（超过键盘高度的 30%）：收起键盘。

## 4. 文字往哪送

每次提交一个键，按下面的顺序选第一个适用的路径：

| 顺序 | 条件 | 路径 |
|---|---|---|
| 1 | 内置文本框有焦点 | 直接编辑文本框（07 §2.7） |
| 2 | fcitx5 模式（§6），有激活的 text-input，并且 purpose 不是密码类 | `ProcessKeyEvent` 发给 fcitx5，按下和抬起各一次 |
| 3 | 有激活的 text-input，按的是字符键 | 合成器充当输入法：`commit_string` 再 `done` |
| 4 | 其他情况，包括各种功能键 | 通过 seat 发按键事件（`KeyboardHandle::input`） |

这些动作都是出站操作。`Op::Osk(output, OskOp)` 带产生这个动作的输出，bin 按它
决定按键和文本落到哪块屏；`SaveState` 也带输出，但写盘不看这个字段：

```rust
pub enum OskOp {
    Commit(String),                                  // 路径 3
    Key { keysym: Keysym, pressed: bool },           // 路径 4，bridge 负责换成 keycode 和修饰键
    Fcitx(FcitxRequest),                             // 路径 2，以及选词、翻页、切换输入法
    EditField(Entity, FieldEdit),                    // 路径 1
    SaveState(OskSavedState),                        // 形态或位置变了，由 bin 写进状态文件；启动时 bin 读出来，经 Shell::new 传给 shell（02 §6）
}
```

**路径 3：合成器当输入法**

- 启动时调用 `seat.text_input().set_compositor_input_method(true)`（research 6.1）。
- fcitx5 在的时候，文字由 fcitx5 提交，合成器不再走路径 3。

**路径 4：按键事件**

- keymap 变化时，建一张反查表 `keysym → (keycode, 需要的修饰键)`：遍历布局 0 的所有 keycode 和 level，用 xkbcommon 的 `xkb_keymap_key_get_mods_for_level` 求出每个 level 需要的修饰键。
- 发送时，如果需要 Shift，就在前后补上 Shift 的按下和抬起，让客户端看到的修饰键状态一致。
- 当前 keymap 里找不到的字符，丢弃，只记 debug 日志。没有 text-input 的客户端（比如 X11 应用）因此只能输入 keymap 里有的字符。

## 5. 弹出和收起

`Osk` 资源里的状态：

```rust
pub struct Osk {
    pub mode: OskMode,              // Auto | Always | Never（配置 osk.mode，控制中心可以改）
    pub form: OskForm,              // Floating | Docked | Split（§2）
    pub visible: bool,
    pub reason: Option<ShowReason>, // Auto | Manual
    pub layer: LayerId,
    pub purpose: ContentPurpose,
    pub text_input_active: bool,
    pub focused_has_text_input: bool,
    // 动画进度、各个键的按下状态……
}
```

**自动弹出**：收到 `SystemMsg::TextInput(Activated(content_type))`，并且满足以下任一条件：

- `mode` 是 `Always`；
- `mode` 是 `Auto`，并且没有物理键盘，或者处在平板模式。

**自动收起**：收到 `Deactivated`，并且当初是自动弹出的（`reason == Auto`）。

**手动开关**：

- 入口：顶栏的键盘按钮、输入法菜单的“显示屏幕键盘”、IPC 的 `osk toggle`。接着键盘套时不会自动弹出，但随时可以从这些入口手动打开。
- 手动打开的键盘不会因为焦点变化而自动收起，只能手动关。
- 顶栏的键盘按钮只在有触摸屏的输出上、`focused_has_text_input == false` 时显示。判断方法：焦点客户端有没有任何 text-input 实例，smithay 的 `TextInputHandle::with_focused_text_input` 可以遍历。

**内置文本框**：获得焦点时弹出，失去焦点时收起。

**fcitx5 调用的 `ShowVirtualKeyboard` / `HideVirtualKeyboard`**：只当作提示。Show 只有在有激活的 text-input 时才生效；Hide 等同于自动收起。

**空间模式**有两种模式：

- **覆盖**（默认，`osk.resize_apps = false`）：键盘直接盖在画布上，不改任何窗口的尺寸。浮动和分离形态总是这样。
- **缩小应用**（`osk.resize_apps = true`，只对停靠形态生效）：工作区扣掉键盘高度，前台窗口通过事务（06 §5）换成新尺寸。适用于单应用和分屏。

键盘的滑入和滑出用弹簧动画，从弹出那一刻就开始；窗口尺寸由事务去切换，两者不互相等待。

## 6. 中文：fcitx5

屏幕键盘自己不带输入法，拼音转汉字由 fcitx5 做。键盘把按键发给 fcitx5，显示 fcitx5 发回来的预编辑文字和候选词；没有 fcitx5 时不显示候选栏，按键直接上屏（§4 的路径 3、4）。

接物理键盘时屏幕键盘不出现。候选窗由 fcitx5 自己画，是 input-method-v2 的 popup surface（04 §1 第 9 层）；合成器只负责把它放在 text-input 的光标矩形旁边。

协议细节以 fcitx5 的 `src/ui/virtualkeyboard/virtualkeyboard.cpp` 为准（research 6.1）。

### 6.1 模式

```rust
pub enum ImeMode { Direct, Fcitx }
```

满足下面三个条件时进入 `Fcitx` 模式：

1. 会话总线上有 `org.fcitx.Fcitx5` 这个名字；
2. 合成器拿到了 `org.fcitx.Fcitx5.VirtualKeyboard` 这个名字；
3. fcitx5 已经作为 input-method-v2 客户端连上来了。

任何一条不满足就回到 `Direct` 模式，并清空候选栏。

- 申请 `org.fcitx.Fcitx5.VirtualKeyboard` 时用 `DoNotQueue`。名字已经被别的程序占了（比如用户自己开着 fcitx5-osk），就记一条日志，留在 `Direct` 模式。
- 用 `NameOwnerChanged` 监视 `org.fcitx.Fcitx5`，fcitx5 退出或重启时能及时切换模式。

### 6.2 合成器提供的接口

对象路径 `/org/fcitx/virtualkeyboard/impanel`，接口 `org.fcitx.Fcitx5.VirtualKeyboard1`：

| 方法（fcitx5 调用） | 处理 |
|---|---|
| `ShowVirtualKeyboard()` / `HideVirtualKeyboard()` | 见 §5 |
| `UpdatePreeditArea(s)` / `UpdatePreeditCaret(i)` | 候选栏左侧显示预编辑文字 |
| `UpdateCandidateArea(as, b, b, i, i)` | 依次是：候选词、有没有上一页、有没有下一页、页码、全局高亮下标。刷新候选栏 |
| `NotifyIMActivated(s)` / `NotifyIMDeactivated(s)` | 更新中英文指示 |
| `NotifyIMListChanged()` | 重新读取输入法列表 |

合成器拿到 `org.fcitx.Fcitx5.VirtualKeyboard` 后，还要告诉 fcitx5 何时显示屏幕键盘：

- 服务名 `org.fcitx.Fcitx5`，对象路径 `/virtualkeyboard`，接口
  `org.fcitx.Fcitx.VirtualKeyboard1`；
- 屏幕键盘可见时调用 `ShowVirtualKeyboard()`，隐藏时调用
  `HideVirtualKeyboard()`；
- fcitx5 收到 `ShowVirtualKeyboard()` 后才会切换到虚拟键盘 UI，并创建
  `org.fcitx.Fcitx5.VirtualKeyboardBackend` 服务。它不是启动时就存在的。

`UpdateCandidateArea` 传的是当前一批候选词，可能远多于候选栏可见的数量。候
选栏一次最多显示 9 个，用左右箭头在当前批次里横向滚动；不要假设每个 D-Bus
“页”只包含一屏候选词。

### 6.3 调用 fcitx5

| 用途 | 服务.路径.接口.方法 |
|---|---|
| 发送按键 | `org.fcitx.Fcitx5.VirtualKeyboardBackend`、`/virtualkeyboard`、`org.fcitx.Fcitx5.VirtualKeyboardBackend1.ProcessKeyEvent(keyval, keycode, state, is_release, time)` |
| 选择候选词 | 同一服务/路径/接口的 `SelectCandidate(i)` |
| 翻页 | 同一服务/路径/接口的 `PrevPage()` / `NextPage()` |
| 切换中英文 | `org.fcitx.Fcitx5` 服务、`/controller`、`org.fcitx.Fcitx.Controller1.Toggle()` |
| 读取当前分组的输入法 | 同一服务/路径/接口的 `FullInputMethodGroupInfo("") → (s, s, s, a{sv}, a(sssssssbsa{sv}))`。参数为空表示当前分组；返回分组名、默认输入法、默认布局、空字典和条目列表。每个条目依次是：unique name、显示名、本地名、图标、短标签、语言代码、addon、能否配置、布局、空字典 |
| 切换到某个输入法 | 同一服务/路径/接口的 `SetCurrentIM(s)`，参数是 unique name |
| 读取当前输入法 | 同一服务/路径/接口的 `CurrentInputMethod() → s`，返回 unique name |

- Controller1 的方法以 fcitx5 的 `src/modules/dbus/dbusmodule.cpp` 为准（2026-12-02 对照 master 核对）。
- **输入法列表**：进入 Fcitx 模式时读一次当前分组，收到 `NotifyIMListChanged()` 或 Controller1 的 `InputMethodGroupsChanged` 信号时重读。
- `NotifyIMActivated(s)` 给的是 unique name。用读到的列表查出：
  - 显示名，显示在空格键上；
  - 语言代码，以 `zh` 开头时顶栏显示“中”，否则显示“英”。

`ProcessKeyEvent` 的参数：

- `keyval`：XKB keysym；
- `keycode`：XKB keycode，也就是 evdev 码加 8；
- `state`：修饰键位，和 X11 的定义一致（Shift = 1<<0，Lock = 1<<1，Control = 1<<2，Mod1 = 1<<3……），以 fcitx5 的 `fcitx-utils/keysym.h` 为准；
- `time`：毫秒。

### 6.4 交互

- **候选栏**：横向排列候选词，一次最多显示 9 个，可以左右滑动；先用
  `candidate_offset` 在 `UpdateCandidateArea` 的当前批次里滚动，滚到两端后
  两边的箭头再调用 `PrevPage` / `NextPage`。点击候选就选中
  （`SelectCandidate`）。
- **`ime` 键**：调用 `Toggle()`，键面上显示“中”或“英”。
- **功能键**：`backspace`、`enter`、`space` 在 Fcitx 模式下也发给 fcitx5，这样它能编辑预编辑文字、确认候选词。fcitx5 没有消费的按键，会由它自己通过 virtual-keyboard 转发回来（research 6.1）。
- **没有激活的 text-input 时**：`ProcessKeyEvent` 会被 fcitx5 丢掉，所以按键走 §4 的路径 4。

## 7. 安全

- **R-OSK-1**：密码类输入（purpose 是 `Password`，或 hint 带 `SENSITIVE_DATA`，或内置文本框的 `secret = true`）：
  - 不经过 fcitx5；
  - 不显示按键预览气泡；
  - 内容不进日志（R-LOG-1）。
- 会话锁定时，键盘照常可用（05 §3），但只能输入到锁屏 surface。

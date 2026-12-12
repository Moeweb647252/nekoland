# 03 Wayland 协议

## 1. 全局对象清单

版本一律用 smithay 实现的最高版本。“阶段”指 plan 里开始实现的里程碑。

| 协议 | smithay | 阶段 | 要点 |
|---|---|---|---|
| wl_compositor、wl_subcompositor | `CompositorState` | M0 | commit 的处理见 §2.1 |
| wl_shm | `ShmState` | M0 | |
| xdg_wm_base | `XdgShellState` | M0 | 见 §2.2 |
| wl_seat（键盘、指针、触摸） | `SeatState` | M0 | seat 名 `seat0` |
| wl_output、xdg-output | `OutputManagerState::new_with_xdg_output` | M0 | |
| wl_data_device | `DataDeviceState` | M0 | |
| wp_viewporter | `ViewporterState` | M0 | |
| wp_fractional_scale | `FractionalScaleManagerState` | M0 | 首选缩放取窗口所在输出的缩放 |
| wp_presentation | `PresentationState` | M0 | 时钟 `CLOCK_MONOTONIC` |
| wp_single_pixel_buffer | `SinglePixelBufferState` | M0 | |
| xdg-decoration、KDE server decoration | `XdgDecorationState`、`KdeDecorationState` | M0 | 和客户端协商，照客户端的请求回复，没有偏好时用服务端装饰（§2.4）。服务端装饰的窗口由合成器画标题栏（07 §3.2） |
| linux-dmabuf v4 | `DmabufState` | M1 | feedback 的主设备和 scanout tranche 见 04 §7.3 |
| drm-syncobj | `DrmSyncobjState` | M1 | 设备支持 syncobj eventfd 时才创建 |
| wlr-layer-shell | `WlrLayerShellState` | M2 | 给第三方程序用。内置界面不走 layer-shell |
| xdg-activation | `XdgActivationState` | M2 | 见 06 §7 |
| xdg-dialog | `XdgDialogState` | M2 | `set_modal` → `Modal` 组件 |
| xdg-foreign | `XdgForeignState` | M2 | |
| primary selection | `PrimarySelectionState` | M2 | |
| ext / wlr data-control | `DataControlState` | M2 | 特权 |
| pointer-gestures、relative-pointer、pointer-constraints | `PointerGesturesState`、`RelativePointerManagerState`、`PointerConstraintsState` | M2 | 键盘套上的触控板用 |
| cursor-shape | `CursorShapeManagerState` | M2 | |
| idle-inhibit | `IdleInhibitManagerState` | M2 | 有可见的抑制者时，电源状态机不调暗、不熄屏 |
| ext-idle-notify | `IdleNotifierState` | M2 | |
| keyboard-shortcuts-inhibit | `KeyboardShortcutsInhibitState` | M2 | 只抑制键盘快捷键；电源键和系统手势照常 |
| content-type、alpha-modifier、fifo、commit-timing | `ContentTypeState`、`AlphaModifierState`、`FifoManagerState`、`CommitTimingManagerState` | M2 | |
| xdg-toplevel-icon、xdg-toplevel-tag、xdg-system-bell | 模块 `xdg_toplevel_icon`、`xdg_toplevel_tag`、`XdgSystemBellState` | M2 | 图标给标题栏、窗口列表和窗口切换器用 |
| security-context | `SecurityContextState` | M2 | 沙盒客户端看不到特权协议 |
| ext-foreign-toplevel-list | `ForeignToplevelListState` | M2 | 特权 |
| text-input-v3 | `TextInputManagerState` | M4 | 见 08 |
| input-method-v2 | `InputMethodManagerState` | M4 | 特权，给 fcitx5 用 |
| virtual-keyboard-v1 | `VirtualKeyboardManagerState` | M4 | 特权，给 fcitx5 用 |
| ext-session-lock | `SessionLockManagerState` | M5 | 特权，见 09 §5 |
| ext-image-copy-capture、ext-image-capture-source | `ImageCopyCaptureState`、`ImageCaptureSourceState` | M6 | 特权 |
| tablet-v2 | `TabletManagerState` | M6 | 只支持笔，不支持 pad |

不实现：

- wlr-screencopy、wlr-foreign-toplevel-management；
- wlr-output-management、wlr-output-power-management、wlr-gamma-control；
- drm-lease、virtual-pointer；
- xwayland-shell、xwayland-keyboard-grab（X11 交给 satellite，见 09 §8）；
- ext-background-effect：v1 不做毛玻璃。

**R-PROTO-1**：特权协议只对非沙盒客户端可见，也就是不是通过 security-context 创建的客户端。特权协议包括：data-control、ext-foreign-toplevel-list、input-method-v2、virtual-keyboard-v1、ext-session-lock、ext-image-copy-capture。用 smithay 创建 global 时的 filter 实现。

## 2. handler 职责

### 2.1 commit

`CompositorHandler::commit` 里按顺序做：

1. 调 `on_commit_buffer_handler::<Self>(surface)`。
2. 沿父链找到根 surface，再用 `SurfaceEntity` 找到实体。subsurface 和 popup 不单独建实体。
3. 按根 surface 的角色分别处理：
   - **toplevel**：
     - 还没发过初始 configure 时，先用 `Shell::sync_window` 写入投影，再用 `Shell::initial_configure(entity)` 取尺寸和状态（02 §6），然后发出。
     - 否则：`CommitCount` 加一；`ClientSize` 有变化才写。
     - 第一次带着 buffer 提交时，去掉 `Unmapped`，写 `ClientMsg::Mapped`。
     - app_id、标题的变化同步到 `AppInfo`。
   - **popup**：`PopupManager::commit`；需要的话发初始 configure。
   - **layer surface**：对所在输出的 `LayerMap` 调 `arrange()`，把结果写进 `ExclusiveZones` 和各个 layer 实体的 `LayoutRect`；需要的话发初始 configure。
   - **lock surface**：见 09 §5。
4. 这个 surface 在哪些输出上可见，就把哪些输出标脏（04 §6）。

事务相关的提交阻塞（commit blocker）在 pre-commit hook 里处理，不在 `commit` 里（见 06 §5）。

### 2.2 xdg-shell

| 回调 | 处理 |
|---|---|
| `new_toplevel` | spawn 窗口实体：`Window`、`Toplevel`、`WindowHandle`、`Unmapped`、`CommitCount`、`AppInfo`、`SizeHints`、`OnOutput(活动输出)`；把 `SurfaceEntity` 写进 `data_map` |
| `toplevel_destroyed` | 写 `ClientMsg::Destroyed`，despawn 实体；如果它在某个事务里，从事务中移除 |
| `new_popup` | 交给 `PopupManager` 跟踪；位置用 positioner 按 `popup_constraint` 返回的矩形做约束 |
| `grab` | 用 `PopupManager::grab_popup` 建 popup grab，同时覆盖键盘、指针和触摸 |
| `reposition_request` | 重新约束位置，发 `send_repositioned` |
| `fullscreen_request` / `unfullscreen_request` | 写 `ClientMsg::FullscreenRequest`。是否生效由舞台决定（06 §3） |
| `maximize_request` / `unmaximize_request` | 写 `ClientMsg::MaximizeRequest`，和点合成器标题栏的最大化按钮一样处理，是否生效由舞台决定（06 §3）。客户端自己画装饰时，它的最大化按钮走这条 |
| `minimize_request` | 写 `ClientMsg::MinimizeRequest` |
| `move_request` / `resize_request` | 先校验 serial：必须对应一个还按着的触点或指针按键，否则忽略。通过以后，用 smithay 的 grab 截住这个触点或指针的后续事件，转成 `OwnedTouch` / `OwnedPointer`，并写 `ClientMsg::MoveRequest` / `ResizeRequest`。之后的处理和拖合成器标题栏、拖缩放判定区相同（07 §3.3、§3.4），贴边、分屏、最大化的规则也一样。客户端自己画装饰时，拖它的标题栏走这条 |
| `show_window_menu` | 写 `ClientMsg::WindowMenuRequest`，打开窗口菜单（07 §5.3） |
| `parent_changed` | 更新 `ParentWindow` |
| `app_id_changed` / `title_changed` | 更新 `AppInfo` |
| `ack_configure` | 记下 serial，供事务判断“这次提交对应的是不是事务里的那个 configure” |

### 2.3 seat

- `SeatHandler::KeyboardFocus`、`PointerFocus`、`TouchFocus` 都用 `WlSurface`。不需要别的焦点类型：X11 窗口经过 satellite 之后也是普通的 Wayland surface。
- `focus_changed`：同步 data device 和 primary selection 的焦点。text-input 的焦点由 smithay 自动跟随键盘焦点。
- `cursor_image`：保存 `CursorImageStatus`，标脏光标所在的输出。

### 2.4 其他

| 协议 | 处理 |
|---|---|
| layer-shell `new_layer_surface` | 输出取客户端指定的，没指定就用活动输出；放进 `LayerMap`；spawn layer 实体 |
| layer-shell `layer_destroyed` | 从 `LayerMap` 移除；写 `ClientMsg::LayerDestroyed`；despawn |
| xdg-decoration | 和客户端协商，规则见表下 |
| xdg-activation `request_activation` | 按 06 §7 校验 token，通过的写 `ClientMsg::ActivateRequest` |
| dmabuf `dmabuf_imported` | 用渲染器试导入，失败就拒绝这个 buffer |
| idle-inhibit | 抑制者的 surface 可见时，在 `Power` 里记一笔（09 §4） |
| fractional-scale | 窗口换输出、输出缩放变化时，更新首选缩放 |
| session-lock、text-input、input-method、virtual-keyboard | 分别见 09 §5、08 |

**装饰协商**（xdg-decoration）。bin 把客户端的请求记成 `WantsDecoration`（02 §2.2），shell 结合 `[window].decoration` / 命中的 `[[window_rule]].decoration` 策略（`DecorationPolicy`：默认 `auto`）定下 `Decoration`：

| 客户端做了什么 | `WantsDecoration` | `auto`（默认） | `server` | `client` |
|---|---|---|---|---|
| 没创建装饰对象 | `NoObject` | `Client` | `Client`（协议规定无对象时只能客户端自绘，不得强画双标题栏） | `Client` |
| `new_decoration`，还没指定模式 | `NoPreference` | `Server` | `Server` | `Client` |
| `request_mode(ClientSide)` | `Client` | `Client` | `Server` | `Client` |
| `request_mode(ServerSide)` | `Server` | `Server` | `Server` | `Client` |
| `unset_mode` | `NoPreference` | `Server` | `Server` | `Client` |
| 销毁装饰对象 | `NoObject` | `Client`：协议规定下一次 commit 起回到客户端自己画 |

- 回调里只记请求、调 `sync_window`，不当场发 configure（U0-18）。
  - 首次 configure 之前收到的请求，在首次 configure 里一起回复：`initial_configure` 按 `Decoration` 算尺寸。
  - 之后收到的请求，由 shell 在下一次 `update()` 里放进 `UpdateOutput.configures`，带上新的模式和新的尺寸。
- 模式变了，尺寸也跟着变：`Server` 时 configure 的尺寸扣掉标题栏高度，`Client` 时等于外框（07 §3.2）。外框在画布上的位置和大小不变。
- 全屏窗口不画标题栏，但 `Decoration` 不变，退出全屏后照原样。
- KDE server decoration 同样处理：
  - 默认模式回复 Server；
  - 客户端请求什么就回复什么，记到同一个 `WantsDecoration` 上；
  - 两个协议都用了时，以 xdg-decoration 为准。

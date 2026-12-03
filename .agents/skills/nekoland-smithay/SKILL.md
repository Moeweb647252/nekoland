---
name: nekoland-smithay
description: 在 nekoland 里写或改 smithay 相关代码时使用：Wayland 协议 handler（compositor、xdg-shell、layer-shell、seat、dmabuf、popup 等）、calloop 主循环和 Display 分发、DRM/KMS、libinput、libseat 后端、render element、帧回调和 presentation feedback。给出钉死的版本、本地源码位置、anvil 对照表和已核实的写法。改 crates/nekoland 里的 handlers、protocols、backend、bridge 之前先读。
---

# smithay（nekoland）

先查源码再写代码。这里的 smithay 是钉在某个 git rev 上的版本，docs.rs 和网上的教程多半对不上，不要凭记忆写 API。

## 1. 版本和源码

- 版本：git rev `54cf9c10fe214066f2e69f43784aafde0d921682`（根 `Cargo.toml`），crate 版本 0.7.0。
- 本地源码。先在 shell 里设好变量，下面的命令都用它：

  ```sh
  SMITHAY=~/.cargo/git/checkouts/smithay-312425d48e59d8c8/54cf9c1
  ```

- 找 API：`grep -rn "pub fn 名字" $SMITHAY/src`。找用法：`grep -rn 名字 $SMITHAY/anvil/src $SMITHAY/smallvil/src`。
- 开启的 feature 见根 `Cargo.toml`：`wayland_frontend`、`desktop`、`renderer_gl`、`backend_egl`、`backend_drm`、`backend_gbm`、`backend_libinput`、`backend_udev`、`backend_session_libseat`。没开 `renderer_glow`（原因见 spec 07 §2.2），没开 winit、X11 后端。用到别的 feature 要先改根 `Cargo.toml` 并说明理由。
- 授权：从 anvil（MIT）复制代码，文件头要写出处、原作者和原授权（spec README「授权」）。`$SMITHAY/AI.md` 只约束向 smithay 上游提交的贡献，不限制我们使用。

## 2. 先读的 spec

| 要做的事 | 读 |
|---|---|
| 协议清单、各 handler 干什么 | `docs/spec/03-protocols.md` |
| render element、重画状态机、帧回调、各后端 | `docs/spec/04-render.md` |
| 触点归属、转发给客户端 | `docs/spec/05-input.md` |
| crate 边界、主循环、唤醒规则 | `docs/spec/01-architecture.md`（R-CRATE-*、R-LOOP-*、R-STATE-*） |
| 事务和 commit blocker | `docs/spec/06-shell.md` §5 |

## 3. 本项目和 anvil 不一样的地方

- 先看本项目已有的实现，再看 anvil：`crates/nekoland/src/backend/tty.rs`（`DrmCompositor`、`OutputDamageTracker`）、`backend/headless.rs`、`transaction.rs`、`ui_renderer.rs`、`protocols.rs`。
- smithay 类型只出现在 `nekoland` crate。`nekoland-shell` 不依赖 smithay、calloop、wayland-*（R-CRATE-1）。smithay 的对象存在 bin 自己的 `Handles` 里，按 `Entity` 索引，不进 World（R-CRATE-2、R-STATE-1）。`Handles` 是 plan U0-10 要建的，代码里可能还没有。现在 bin 的 `OutputHandle`、`ToplevelWrap` 等组件还在 World 里，不要再往 World 里加新的 bin 组件。
- 状态只有一个 `Nekoland`，事件循环是 `EventLoop<'static, Nekoland>`，不用 `Rc<RefCell<…>>`。
- 不用 `smithay::desktop::Space` 摆窗口。窗口位置由 shell 的 ECS 决定（spec 06）。anvil 里 `space.map_element`、`element_location` 这类位置逻辑不要照搬。
- 用到的 `smithay::desktop` 部分：`Window`（`new_wayland_window`）、`PopupManager`、`layer_map_for_output`、`OutputPresentationFeedback`、`update_surface_primary_scanout_output`。
- 窗口位置、尺寸、状态的变化，经 `Shell::update` 的 `UpdateOutput` 回到 bin，再由 bin 发 configure（spec 02 §6）。handler 不要直接算布局。
- 输入事件在 libinput 回调里当场转发给客户端，不等 `update()`（R-LOOP-5）。只有归合成器的触点才进 ECS。

## 4. 任务到 anvil 的对照

路径相对 `$SMITHAY/anvil/src/`，行号是这个 rev 上的位置。

| 任务 | 看哪里 |
|---|---|
| `CompositorHandler::commit` | `shell/mod.rs:174` 起，第一件事是 `on_commit_buffer_handler::<Self>(surface)` |
| 初始 configure | `shell/mod.rs:294` `ensure_initial_configure`：toplevel 在 `XdgToplevelSurfaceData.initial_configure_sent` 为假时才 `send_configure` |
| commit blocker | `shell/mod.rs`：`add_pre_commit_hook`:118，和 `add_blocker` / `blocker_cleared` 那段（约 160 行）。nekoland 的事务见 `crates/nekoland/src/transaction.rs` 和 spec 06 §5 |
| xdg toplevel / popup | `shell/xdg.rs`：`new_toplevel`:46、`new_popup`:58、`reposition_request`:70、`ack_configure`:201、`grab`:380 |
| layer-shell | `shell/mod.rs`：`new_layer_surface`:250、`layer_destroyed`:265 |
| 客户端数据 | `state.rs:121` `ClientState`：必须带 `CompositorClientState`，并实现 `ClientData` |
| Display 分发和刷新 | `state.rs:702` 在 calloop source 里 `dispatch_clients`；每轮结束 `flush_clients`（`udev.rs:541`） |
| libseat、udev、libinput | `udev.rs`：`LibSeatSession::new`:226、`UdevBackend::new`:284、`Libinput::new_with_udev`:295 |
| DRM 出帧 | `udev.rs`：`render_frame`:1656 → `queue_frame`:1680 → VBlank 事件里 `frame_submitted`:1291 |
| 帧回调、presentation | `state.rs`：`post_repaint`:952、`take_presentation_feedback`:1192、`update_primary_scanout_output`:1125 |
| dmabuf | `udev.rs`：`DmabufHandler`:165、`DmabufFeedbackBuilder`:452 |
| 最小例子 | `$SMITHAY/smallvil/src/`，先用它理解骨架，再看 anvil 补细节 |

## 5. 已核实的要点

- `commit` 里先调 `on_commit_buffer_handler`，然后才处理 surface 树、popup（`self.popups.commit(surface)`）和光标 surface。顺序见 spec 03 §2.1。
- 每个 wayland 客户端的 `ClientData` 里放一个 `CompositorClientState`，并在 `CompositorHandler::client_compositor_state(&self, client)` 里把它取出来（anvil：`shell/mod.rs:106`、`state.rs:121`）。
- `TextureRenderElement::from_static_texture(id, context_id, location, texture, scale, transform, alpha, src, size, opaque_regions, kind)`（`$SMITHAY/src/backend/renderer/element/texture.rs:536`）。同一块内容要用稳定的 `Id`，内容变了要让 commit counter 加一，damage tracking 才会发现（spec 04 §2）。
- 画 egui 的离屏纹理：`create_buffer` → `bind` → `render` → `frame.with_context`，现成的写法在 `crates/nekoland/src/ui_renderer.rs`。egui 的结果上下颠倒，合成时用 `Transform::Flipped180`。
- 没有 damage 就不提交帧，输出停在 `Idle`，不会再有 VBlank（R-RENDER-4）。不要为了「保险」多提交一帧。

## 6. 照搬 anvil 时要对照的本项目规则

下面这些是 nekoland 自己的规则，anvil 不一定遵守。从 anvil 抄过来的代码要逐条对照。

| 规则 | 内容 | 在哪 |
|---|---|---|
| R-RENDER-1 | 会话锁定期间只渲染锁屏 surface、屏幕键盘、OSD、电源对话框 | 04 §1 |
| R-RENDER-2 | 每帧的 element 列表放进复用的 `Vec`，不每帧重新分配 | 04 §2 |
| R-RENDER-3 | 没有动画时，全屏窗口直接用原始的 `WaylandSurfaceRenderElement`，不包缩放、裁剪、圆角，让 `DrmCompositor` 能直接扫描输出 | 04 §2 |
| R-RENDER-5 | 不可见的 surface 不发帧回调：在后台、窗口列表打开时、输出熄屏、锁屏时锁屏以外的内容 | 04 §5 |
| R-RENDER-6 | `cleanup_texture_cache()` 只在渲染完一帧后调，不每轮循环调 | 04 §10 |
| R-PROTO-1 | 特权协议（data-control、foreign-toplevel-list、input-method 等）对通过 security-context 创建的客户端不可见 | 03 §1 |
| R-INPUT-1 | 所有输入来源都汇入同一个 `process_input_event`，测试注入的事件和真实事件走同一条路径 | 05 §1 |
| R-INPUT-3 | 触点在按下的那一刻判定归属（`Shell::touch_owner`），之后不改 | 05 §3 |
| R-LOG-1 | 日志里不得出现用户输入的文字：按键、屏幕键盘提交的内容、密码、剪贴板 | 01 §6 |
| R-THREAD-1 | 进程里只允许 spec 列出的那几个线程，不随手 `std::thread::spawn` | 01 §1 |

## 7. 不要做

- 不要注册周期性 timer，也不要在 `after_dispatch` 里每轮重新注册 timer（R-LOOP-2、R-LOOP-3）。
- 不要在主线程做阻塞的事：同步读大文件、同步解码图片、同步等 D-Bus（R-LOOP-4）。
- 不要把 `Output`、`WlSurface`、`Window` 之类的 smithay 对象塞进 shell 的组件或资源。
- 不要为了某个具体机型提前写特判。真机出了问题再修（spec README「约定」）。
- 不要因为 anvil 这么写就照抄。先看 spec 有没有规定，spec 和 anvil 冲突时按 spec，spec 不合理先改 spec（找 Claude）。

## 8. 验证

- 逻辑改动：`cargo test -p nekoland-shell`。
- handler、后端、渲染：`cargo test -p nekoland`（headless 集成测试，spec 11 §2）。
- 提交前：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`。
- 改了渲染或界面，要跑截图测试，并看一眼 `target/test-artifacts/` 里的实际截图。
- 每个 bug 修复附一个能复现它的测试（R-TEST-2）。

//! nekoland compositor runtime.

#![warn(clippy::too_many_lines)]

pub mod apps;
pub mod backend;
pub mod bridge;
pub mod cli;
pub mod dbus;
mod dbus_system;
pub mod handlers;
pub mod handles;
pub mod icons;
pub mod ipc;
pub mod ipc_runtime;
pub mod loader;
pub mod loop_timer;
pub mod osk_state;
pub mod power;
pub mod protocols;
pub mod runtime;
pub mod runtime_config;
pub mod services;
pub mod spawn;
pub mod state;
pub mod systemd;
pub mod transaction;
pub mod ui_effects;
mod ui_output;
pub mod ui_renderer;
pub mod ui_runtime;
pub mod virtual_pad_shader;
pub mod xwayland;

pub use state::Nekoland;

smithay::delegate_dispatch2!(Nekoland);

use smithay::reexports::calloop::{EventLoop, LoopSignal};

pub fn run(options: cli::Options) -> anyhow::Result<()> {
    cli::resolve_backend(options.backend).map_err(anyhow::Error::msg)?;
    let mut event_loop: EventLoop<'static, Nekoland> = EventLoop::try_new()?;
    let mut state = Nekoland::new(&mut event_loop, &options)?;
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", state.ipc.wayland_socket.clone());
    }
    let loop_signal: LoopSignal = event_loop.get_signal();
    let _ = loop_signal;
    event_loop.run(None, &mut state, |state| state.after_dispatch())?;
    Ok(())
}

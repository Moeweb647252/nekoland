pub mod headless;
pub mod tty;

use smithay::backend::renderer::gles::GlesRenderer;

use self::{headless::HeadlessBackend, tty::TtyBackend};

/// 06 §10: a physically present output that `[output.*].enabled = false`
/// removed from the active set. Its spec stays cached until a reload turns it
/// back on or the connector is physically removed.
pub struct DisabledOutput {
    pub name: String,
    pub make: String,
    pub model: String,
    pub size_mm: (u32, u32),
    pub internal: bool,
    pub mode: smithay::output::Mode,
    pub scale: f64,
    pub transform: smithay::utils::Transform,
}

pub enum Backend {
    Headless(Box<HeadlessBackend>),
    Tty(Box<TtyBackend>),
}

impl Backend {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        match self {
            Self::Headless(backend) => &mut backend.renderer,
            Self::Tty(backend) => &mut backend.renderer,
        }
    }

    pub fn renderer_ref(&self) -> &GlesRenderer {
        match self {
            Self::Headless(backend) => &backend.renderer,
            Self::Tty(backend) => &backend.renderer,
        }
    }

    pub fn headless(&self) -> Option<&HeadlessBackend> {
        match self {
            Self::Headless(backend) => Some(backend),
            Self::Tty(_) => None,
        }
    }

    pub fn headless_mut(&mut self) -> Option<&mut HeadlessBackend> {
        match self {
            Self::Headless(backend) => Some(backend),
            Self::Tty(_) => None,
        }
    }

    pub fn tty(&self) -> Option<&TtyBackend> {
        match self {
            Self::Headless(_) => None,
            Self::Tty(backend) => Some(backend),
        }
    }

    pub fn tty_mut(&mut self) -> Option<&mut TtyBackend> {
        match self {
            Self::Headless(_) => None,
            Self::Tty(backend) => Some(backend),
        }
    }

    /// 06 §10: power an output down and cache its physical spec.
    pub fn disable_output(&mut self, name: &str) -> bool {
        match self {
            Self::Headless(backend) => backend.disable_output(name),
            Self::Tty(backend) => backend.disable_output(name),
        }
    }

    /// 06 §10: rebuild a cached output from its physical spec. `config` only
    /// supplies the auto-scale fallback for tty outputs. Returns the restored
    /// Wayland output, whether it is an internal panel, and whether it has a
    /// headless touchscreen.
    pub fn restore_output(
        &mut self,
        name: &str,
        config: &nekoland_config::Config,
    ) -> Option<(smithay::output::Output, bool, bool)> {
        match self {
            Self::Headless(backend) => backend
                .enable_output(name)
                .map(|(output, touch)| (output, true, touch)),
            Self::Tty(backend) => backend
                .restore_output(name, config)
                .map(|(output, internal)| (output, internal, false)),
        }
    }

    pub fn disabled_outputs(&self) -> Vec<DisabledOutput> {
        match self {
            Self::Headless(backend) => {
                let make = "nekoland".to_owned();
                let model = "headless".to_owned();
                backend
                    .disabled_specs
                    .iter()
                    .map(|(name, spec)| DisabledOutput {
                        name: name.clone(),
                        make: make.clone(),
                        model: model.clone(),
                        size_mm: spec.size_px,
                        internal: true,
                        mode: smithay::output::Mode {
                            size: smithay::utils::Size::from((
                                spec.size_px.0 as i32,
                                spec.size_px.1 as i32,
                            )),
                            refresh: spec.refresh_mhz as i32,
                        },
                        scale: spec.scale,
                        transform: smithay::utils::Transform::Normal,
                    })
                    .collect()
            }
            Self::Tty(backend) => backend
                .disabled_outputs
                .iter()
                .filter_map(|(name, cached)| {
                    let physical = cached.output.physical_properties();
                    Some(DisabledOutput {
                        name: name.clone(),
                        make: physical.make,
                        model: physical.model,
                        size_mm: (physical.size.w.max(0) as u32, physical.size.h.max(0) as u32),
                        internal: cached.internal,
                        mode: cached.output.current_mode()?,
                        scale: cached.output.current_scale().fractional_scale(),
                        transform: cached.output.current_transform(),
                    })
                })
                .collect(),
        }
    }

    pub fn reset_tty_capture_texture(&mut self, name: &str) {
        if let Self::Tty(backend) = self
            && let Some(output) = backend.output_mut(name)
        {
            output.reset_capture_texture();
        }
    }

    pub fn output_size(
        &self,
        name: &str,
    ) -> Option<smithay::utils::Size<i32, smithay::utils::Physical>> {
        match self {
            Self::Headless(backend) => backend.output(name).map(|output| output.render_size),
            Self::Tty(backend) => backend.output(name).map(|output| output.render_size()),
        }
    }

    pub fn output_texture(
        &self,
        name: &str,
    ) -> Option<smithay::backend::renderer::gles::GlesTexture> {
        match self {
            Self::Headless(backend) => backend
                .output(name)
                .map(|output| output.current_texture().clone()),
            Self::Tty(backend) => backend
                .output(name)
                .and_then(|output| output.capture_texture().cloned()),
        }
    }

    pub fn output_refresh(&self, name: &str) -> Option<std::time::Duration> {
        match self {
            Self::Headless(backend) => backend.output(name).map(|output| output.refresh),
            Self::Tty(backend) => backend.output(name).map(|output| {
                std::time::Duration::from_micros(1_000_000_000 / output.refresh_mhz.max(1) as u64)
            }),
        }
    }
}

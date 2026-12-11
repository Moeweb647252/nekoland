pub mod headless;
pub mod tty;

use smithay::backend::renderer::gles::GlesRenderer;

use self::{headless::HeadlessBackend, tty::TtyBackend};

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

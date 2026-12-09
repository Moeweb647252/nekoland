//! egui_glow offscreen painter sharing the compositor's EGL context (07 §2.2, 13 R-PERF-2).

use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex},
};

use egui::{ClippedPrimitive, TexturesDelta};
use glow::HasContext;
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Offscreen,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    utils::{Buffer as BufferCoord, Size},
};

pub struct UiPainter {
    painter: egui_glow::Painter,
    max_texture_side: usize,
    retired_fbos: Arc<Mutex<Vec<glow::Framebuffer>>>,
}

impl UiPainter {
    pub fn new(renderer: &mut GlesRenderer) -> anyhow::Result<Self> {
        let (painter, max_texture_side) = renderer.with_context(|_| {
            let gl = unsafe {
                glow::Context::from_loader_function(|symbol| {
                    smithay::backend::egl::get_proc_address(symbol)
                })
            };
            let max_texture_side = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) } as usize;
            (
                egui_glow::Painter::new(Arc::new(gl), "", None, false),
                max_texture_side,
            )
        })?;
        let painter = painter.map_err(|error| anyhow::anyhow!("egui painter: {error:?}"))?;
        Ok(Self {
            painter,
            max_texture_side,
            retired_fbos: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn max_texture_side(&self) -> usize {
        self.max_texture_side
    }

    /// Paint primitives into a persistent-FBO offscreen texture using a true
    /// `glClear(COLOR_BUFFER_BIT)` so TBDR GPUs (Panfrost/Asahi) discard old
    /// tile contents without a DRAM readback (spec 13 R-PERF-2).
    pub fn paint(
        &mut self,
        renderer: &mut GlesRenderer,
        texture: &mut UiTexture,
        size: (u32, u32),
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        textures: &mut TexturesDelta,
    ) -> anyhow::Result<()> {
        let width = size.0.max(1);
        let height = size.1.max(1);
        let target_size = (width, height);
        if texture.size != target_size || texture.texture.is_none() {
            texture.retire_fbo();
            texture.texture = Some(renderer.create_buffer(
                Fourcc::Abgr8888,
                Size::<i32, BufferCoord>::from((width as i32, height as i32)),
            )?);
            texture.size = target_size;
        }
        let tex_id = texture
            .texture
            .as_ref()
            .expect("texture created above")
            .tex_id();
        let tex_handle = NonZeroU32::new(tex_id)
            .map(glow::NativeTexture)
            .ok_or_else(|| anyhow::anyhow!("invalid GL texture id 0"))?;
        let needs_fbo = texture.fbo.is_none();
        let retired = Arc::clone(&self.retired_fbos);
        let painter = &mut self.painter;

        let mut fbo_result: anyhow::Result<Option<glow::Framebuffer>> = Ok(None);
        renderer.with_context(|_| {
            let gl = Arc::clone(painter.gl());
            drain_retired_fbos(&gl, &retired);

            let active_fbo = if needs_fbo {
                match create_texture_fbo(&gl, tex_handle) {
                    Ok(fbo) => {
                        fbo_result = Ok(Some(fbo));
                        fbo
                    }
                    Err(error) => {
                        fbo_result = Err(error);
                        return;
                    }
                }
            } else {
                texture.fbo.expect("checked above")
            };

            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(active_fbo));
                gl.disable(glow::SCISSOR_TEST);
                gl.viewport(0, 0, width as i32, height as i32);
                gl.color_mask(true, true, true, true);
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            painter.paint_and_update_textures(
                [width, height],
                pixels_per_point,
                primitives,
                textures,
            );
            unsafe {
                gl.disable(glow::SCISSOR_TEST);
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            }
        })?;

        if let Some(created) = fbo_result? {
            texture.fbo = Some(created);
            texture.retired_fbos = Some(Arc::clone(&self.retired_fbos));
        }
        Ok(())
    }
}

fn drain_retired_fbos(gl: &glow::Context, retired: &Mutex<Vec<glow::Framebuffer>>) {
    let Ok(mut pending) = retired.lock() else {
        return;
    };
    for fbo in pending.drain(..) {
        unsafe {
            gl.delete_framebuffer(fbo);
        }
    }
}

fn create_texture_fbo(
    gl: &glow::Context,
    tex: glow::NativeTexture,
) -> anyhow::Result<glow::Framebuffer> {
    unsafe {
        let fbo = gl
            .create_framebuffer()
            .map_err(|error| anyhow::anyhow!("glCreateFramebuffer failed: {error}"))?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        if status != glow::FRAMEBUFFER_COMPLETE {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.delete_framebuffer(fbo);
            anyhow::bail!("incomplete offscreen UI framebuffer: {status:#x}");
        }
        Ok(fbo)
    }
}

impl Drop for UiPainter {
    fn drop(&mut self) {
        drain_retired_fbos(self.painter.gl(), &self.retired_fbos);
        self.painter.destroy();
    }
}

/// Per-surface offscreen render target with a persistent GL FBO. The egui
/// `Painter` and its texture atlas live on the owning output, so every surface
/// on that output shares the same glyph and icon uploads.
#[derive(Default)]
pub struct UiTexture {
    texture: Option<GlesTexture>,
    fbo: Option<glow::Framebuffer>,
    retired_fbos: Option<Arc<Mutex<Vec<glow::Framebuffer>>>>,
    size: (u32, u32),
}

impl UiTexture {
    pub fn texture(&self) -> Option<&GlesTexture> {
        self.texture.as_ref()
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    fn retire_fbo(&mut self) {
        if let Some(fbo) = self.fbo.take()
            && let Some(retired) = &self.retired_fbos
            && let Ok(mut pending) = retired.lock()
        {
            pending.push(fbo);
        }
    }
}

impl Drop for UiTexture {
    fn drop(&mut self) {
        self.retire_fbo();
    }
}

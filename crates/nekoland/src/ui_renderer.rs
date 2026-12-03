//! egui_glow offscreen painter sharing the compositor's EGL context (07 §2.2).

use std::sync::Arc;

use egui::{ClippedPrimitive, TexturesDelta};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Color32F, Frame, Offscreen, Renderer,
            gles::{GlesRenderer, GlesTexture},
        },
    },
    utils::{Buffer as BufferCoord, Physical, Rectangle, Size, Transform},
};

pub struct UiPainter {
    painter: egui_glow::Painter,
    max_texture_side: usize,
}

impl UiPainter {
    pub fn new(renderer: &mut GlesRenderer) -> anyhow::Result<Self> {
        let (painter, max_texture_side) = renderer.with_context(|_| {
            let gl = unsafe {
                glow::Context::from_loader_function(|symbol| {
                    smithay::backend::egl::get_proc_address(symbol)
                })
            };
            let max_texture_side =
                unsafe { glow::HasContext::get_parameter_i32(&gl, glow::MAX_TEXTURE_SIZE) }
                    as usize;
            (
                egui_glow::Painter::new(Arc::new(gl), "", None, false),
                max_texture_side,
            )
        })?;
        let painter = painter.map_err(|error| anyhow::anyhow!("egui painter: {error:?}"))?;
        Ok(Self {
            painter,
            max_texture_side,
        })
    }

    pub fn max_texture_side(&self) -> usize {
        self.max_texture_side
    }

    /// Paint primitives into an offscreen texture. `pixels_per_point` is the
    /// scale factor from egui points to physical pixels.
    pub fn paint(
        &mut self,
        renderer: &mut GlesRenderer,
        texture: &mut UiTexture,
        size: (u32, u32),
        pixels_per_point: f32,
        primitives: &[ClippedPrimitive],
        textures: &mut TexturesDelta,
    ) -> anyhow::Result<()> {
        if texture.size != size || texture.texture.is_none() {
            texture.texture = Some(renderer.create_buffer(
                Fourcc::Abgr8888,
                Size::<i32, BufferCoord>::from((size.0 as i32, size.1 as i32)),
            )?);
            texture.size = size;
        }
        let target = texture.texture.as_mut().expect("texture created above");
        {
            let mut target = renderer.bind(target)?;
            let mut frame = renderer.render(
                &mut target,
                Size::<i32, Physical>::from((size.0 as i32, size.1 as i32)),
                Transform::Normal,
            )?;
            frame.clear(
                Color32F::TRANSPARENT,
                &[Rectangle::from_size(Size::from((
                    size.0 as i32,
                    size.1 as i32,
                )))],
            )?;
            frame.with_context(|_| {
                self.painter.paint_and_update_textures(
                    [size.0, size.1],
                    pixels_per_point,
                    primitives,
                    textures,
                );
                unsafe {
                    use glow::HasContext;
                    let gl = self.painter.gl();
                    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                }
            })?;
            let _ = frame.finish()?;
        }
        Ok(())
    }
}

impl Drop for UiPainter {
    fn drop(&mut self) {
        self.painter.destroy();
    }
}

/// Per-surface offscreen render target. The egui `Painter` and its texture
/// atlas live on the owning output, so every surface on that output shares the
/// same glyph and icon uploads.
#[derive(Default)]
pub struct UiTexture {
    texture: Option<GlesTexture>,
    size: (u32, u32),
}

impl UiTexture {
    pub fn texture(&self) -> Option<&GlesTexture> {
        self.texture.as_ref()
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }
}

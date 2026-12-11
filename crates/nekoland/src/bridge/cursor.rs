//! Software pointer cursor rendering (Layer 12, spec 04 §1 & 05 §6).
//!
//! Renders either the client-supplied cursor `wl_surface` (offset by its
//! `CursorImageSurfaceData` hotspot) or an analytic SDF anti-aliased default
//! arrow cached once per output scale. Zero per-frame uploads and zero damage
//! when stationary.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind, memory::MemoryRenderBuffer, surface::render_elements_from_surface_tree,
        },
    },
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::Resource,
    utils::{Buffer, Physical, Point, Scale, Size, Transform},
    wayland::compositor::with_states,
};

use super::*;

pub(crate) const CURSOR_LOGICAL_SIZE: f64 = 24.0;
const CURSOR_HOTSPOT_X: f64 = 2.0;
const CURSOR_HOTSPOT_Y: f64 = 2.0;

pub struct CursorTextureCache {
    pub scale_bits: u64,
    pub buffer: MemoryRenderBuffer,
    pub buffer_size: Size<i32, Buffer>,
}

pub(super) fn cursor_elements(
    state: &mut Nekoland,
    output: Entity,
    scale: f64,
) -> Vec<NekoElement> {
    if !state.pointer_visible || state.pointer_output != Some(output) {
        return Vec::new();
    }
    let loc = state.pointer_location;
    let status = state.cursor_image.clone();
    match status {
        CursorImageStatus::Hidden => Vec::new(),
        CursorImageStatus::Surface(surface) if surface.is_alive() => {
            let hotspot = with_states(&surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .and_then(|data| data.lock().ok().map(|attrs| attrs.hotspot))
            })
            .unwrap_or_default();
            let phys_loc = Point::<i32, Physical>::from((
                ((loc.x - f64::from(hotspot.x)) * scale).round() as i32,
                ((loc.y - f64::from(hotspot.y)) * scale).round() as i32,
            ));
            let elems = render_elements_from_surface_tree(
                state.backend.renderer(),
                &surface,
                phys_loc,
                Scale::from(scale),
                1.0,
                Kind::Cursor,
            );
            if !elems.is_empty() {
                return elems.into_iter().map(NekoElement::Surface).collect();
            }
            default_arrow_element(state, loc, scale)
                .into_iter()
                .collect()
        }
        CursorImageStatus::Named(_) | CursorImageStatus::Surface(_) => {
            default_arrow_element(state, loc, scale)
                .into_iter()
                .collect()
        }
    }
}

fn default_arrow_element(state: &mut Nekoland, loc: ShellPoint, scale: f64) -> Option<NekoElement> {
    let scale = scale.max(0.5);
    let scale_bits = scale.to_bits();
    let needs_upload = state
        .ui
        .cursor_texture
        .as_ref()
        .is_none_or(|cache| cache.scale_bits != scale_bits);
    if needs_upload {
        let (width, height, pixels) = rasterize_arrow_cursor(scale);
        let buffer_size = Size::<i32, Buffer>::from((width as i32, height as i32));
        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            buffer_size,
            1,
            Transform::Normal,
            None,
        );
        state.ui.cursor_texture = Some(CursorTextureCache {
            scale_bits,
            buffer,
            buffer_size,
        });
    }
    let cache = state.ui.cursor_texture.as_ref()?;
    let buffer = cache.buffer.clone();
    let buffer_size = cache.buffer_size;
    let dest = ShellRect::new(
        loc.x - CURSOR_HOTSPOT_X,
        loc.y - CURSOR_HOTSPOT_Y,
        CURSOR_LOGICAL_SIZE,
        CURSOR_LOGICAL_SIZE,
    );
    let location = Point::<i32, Physical>::from((
        (dest.x * scale).round() as i32,
        (dest.y * scale).round() as i32,
    ));
    let element = super::ui_texture::cursor_memory_element(
        state.backend.renderer(),
        &buffer,
        buffer_size,
        location,
    )
    .ok()?;
    Some(NekoElement::Cursor(element))
}

const ARROW_POLY: [(f32, f32); 7] = [
    (2.0, 2.0),
    (2.0, 19.2),
    (6.4, 15.1),
    (9.5, 21.4),
    (11.9, 20.2),
    (8.8, 13.9),
    (14.8, 13.9),
];

/// Rasterizes a crisp premultiplied-ARGB8888 default pointer arrow using
/// analytic polygon signed distance (white fill, dark outline, soft drop
/// shadow). The byte order matches the DRM cursor plane's `Argb8888` buffer,
/// so `DrmCompositor` can copy it directly instead of using an offscreen pass.
pub(crate) fn rasterize_arrow_cursor(scale: f64) -> (u32, u32, Vec<u8>) {
    let scale = scale.max(0.5) as f32;
    let size = (CURSOR_LOGICAL_SIZE as f32 * scale).ceil().max(16.0) as u32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let inv_scale = 1.0 / scale;
    let aa = 0.65 * inv_scale;

    for py in 0..size {
        let y = (py as f32 + 0.5) * inv_scale;
        for px in 0..size {
            let x = (px as f32 + 0.5) * inv_scale;
            let sd = polygon_sdf(x, y, &ARROW_POLY);
            let sd_shadow = polygon_sdf(x - 0.9, y - 1.3, &ARROW_POLY);

            // Soft drop shadow behind the dark outline.
            let shadow_a = 0.30 * (1.0 - smoothstep(0.4, 2.6, sd_shadow));
            // Dark charcoal border around the white arrow.
            let outline_a = 1.0 - smoothstep(1.15 - aa, 1.15 + aa, sd);
            // Crisp white interior.
            let fill_a = 1.0 - smoothstep(-aa, aa, sd);

            // Porter-Duff source-over composition in premultiplied RGBA.
            let (mut r, mut g, mut b, mut a) = (0.0_f32, 0.0_f32, 0.0_f32, shadow_a);
            let border = (0.08_f32, 0.09_f32, 0.11_f32, outline_a);
            (r, g, b, a) = over(border, (r, g, b, a));
            let fill = (1.0_f32, 1.0_f32, 1.0_f32, fill_a);
            (r, g, b, a) = over(fill, (r, g, b, a));

            let off = ((py * size + px) * 4) as usize;
            pixels[off] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[off + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[off + 2] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[off + 3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    (size, size, pixels)
}

fn over(src: (f32, f32, f32, f32), dst: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let inv = 1.0 - src.3;
    (
        src.0 * src.3 + dst.0 * inv,
        src.1 * src.3 + dst.1 * inv,
        src.2 * src.3 + dst.2 * inv,
        src.3 + dst.3 * inv,
    )
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn polygon_sdf(px: f32, py: f32, verts: &[(f32, f32)]) -> f32 {
    let mut min_dist_sq = f32::MAX;
    let mut inside = false;
    let n = verts.len();
    for i in 0..n {
        let (ax, ay) = verts[i];
        let (bx, by) = verts[(i + 1) % n];
        let ex = bx - ax;
        let ey = by - ay;
        let wx = px - ax;
        let wy = py - ay;
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-6)).clamp(0.0, 1.0);
        let dx = wx - ex * t;
        let dy = wy - ey * t;
        min_dist_sq = min_dist_sq.min(dx * dx + dy * dy);
        if ((ay > py) != (by > py)) && (px < (bx - ax) * (py - ay) / (by - ay) + ax) {
            inside = !inside;
        }
    }
    let dist = min_dist_sq.sqrt();
    if inside { -dist } else { dist }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_cursor_rasterizes_crisp_premultiplied_argb8888() {
        let (w, h, pixels) = rasterize_arrow_cursor(1.5);
        assert_eq!(w, 36);
        assert_eq!(h, 36);
        assert_eq!(pixels.len(), (w * h * 4) as usize);

        // Interior point near (5, 10) dp -> opaque white; BGR bytes are equal
        // because the fill is neutral.
        let ix = (5.0 * 1.5) as usize;
        let iy = (10.0 * 1.5) as usize;
        let off = (iy * w as usize + ix) * 4;
        assert_eq!(pixels[off + 3], 255);
        assert!(pixels[off] > 240 && pixels[off + 1] > 240 && pixels[off + 2] > 240);

        // Far bottom-right corner -> fully transparent.
        let corner = ((h as usize - 1) * w as usize + (w as usize - 1)) * 4;
        assert_eq!(pixels[corner + 3], 0);
    }
}

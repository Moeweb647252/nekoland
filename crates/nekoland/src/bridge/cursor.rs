//! Software pointer cursor rendering (Layer 12, spec 04 §1 & 05 §6).
//!
//! Renders either the client-supplied cursor `wl_surface` (offset by its
//! `CursorImageSurfaceData` hotspot), an XCursor theme image resolved from
//! `[ui].cursor_theme`/`XCURSOR_THEME`, or an analytic SDF anti-aliased
//! builtin arrow cached once per output scale and effective size. Zero
//! per-frame uploads and zero damage when stationary.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{
            Kind, memory::MemoryRenderBuffer, surface::render_elements_from_surface_tree,
        },
    },
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::Resource,
    utils::{Buffer, Physical, Point, Scale, Size, Transform},
    wayland::compositor::with_states,
};

use super::*;

/// 05 §6: `[ui].cursor_size` wins, then `XCURSOR_SIZE`, then 24 dp.
pub(crate) const DEFAULT_CURSOR_LOGICAL_SIZE: f64 = 24.0;
const CURSOR_HOTSPOT_X: f64 = 2.0;
const CURSOR_HOTSPOT_Y: f64 = 2.0;

pub struct CursorTextureCache {
    /// Cache identity: output scale and the effective logical cursor size.
    /// Either changing = rebuild (05 §6).
    pub scale_bits: u64,
    pub size_bits: u64,
    pub buffer: MemoryRenderBuffer,
    pub buffer_size: Size<i32, Buffer>,
    /// Physical hotspot offset from the buffer origin.
    pub hotspot: Point<f64, Physical>,
}

/// A cursor rasterized from the configured XCursor theme. The buffer is built
/// once at load time; the renderer imports it lazily on first draw, exactly
/// like the SDF arrow.
pub struct ThemeCursor {
    pub buffer: MemoryRenderBuffer,
    pub buffer_size: Size<i32, Buffer>,
    /// Logical size the bitmap is drawn at; theme images may not be exactly
    /// the effective `[ui].cursor_size` (05 §6).
    pub logical_size: Size<i32, Logical>,
    /// Hotspot in logical pixels (scaled from the bitmap by the same factor).
    pub hotspot: Point<f64, Logical>,
}

/// 05 §6: the effective cursor size in logical pixels.
pub(crate) fn effective_cursor_size(state: &Nekoland) -> f64 {
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>();
    if let Some(size) = config.and_then(|config| config.0.ui.cursor_size) {
        return f64::from(size);
    }
    // 09 §3: `[env]` is the session environment the compositor advertises.
    if let Some(value) = config
        .and_then(|config| config.0.env.get("XCURSOR_SIZE"))
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|size| (8..=128).contains(size))
    {
        return f64::from(value);
    }
    if let Ok(value) = std::env::var("XCURSOR_SIZE")
        && let Ok(size) = value.parse::<u32>()
        && (8..=128).contains(&size)
    {
        return f64::from(size);
    }
    DEFAULT_CURSOR_LOGICAL_SIZE
}

/// 05 §6: `[ui].cursor_theme` wins over `XCURSOR_THEME`.
fn effective_cursor_theme(state: &Nekoland) -> Option<String> {
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>();
    let configured = config
        .map(|config| config.0.ui.cursor_theme.clone())
        .unwrap_or_default();
    if !configured.is_empty() {
        return Some(configured);
    }
    if let Some(theme) = config
        .and_then(|config| config.0.env.get("XCURSOR_THEME"))
        .filter(|theme| !theme.is_empty())
    {
        return Some(theme.clone());
    }
    std::env::var("XCURSOR_THEME")
        .ok()
        .filter(|theme| !theme.is_empty())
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
    let size = effective_cursor_size(state);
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
            builtin_arrow_element(state, loc, scale, size)
                .into_iter()
                .collect()
        }
        CursorImageStatus::Named(icon) => {
            if let Some(element) = theme_cursor_element(state, icon, loc, scale, size) {
                return vec![element];
            }
            builtin_arrow_element(state, loc, scale, size)
                .into_iter()
                .collect()
        }
        CursorImageStatus::Surface(_) => builtin_arrow_element(state, loc, scale, size)
            .into_iter()
            .collect(),
    }
}

fn builtin_arrow_element(
    state: &mut Nekoland,
    loc: ShellPoint,
    scale: f64,
    size: f64,
) -> Option<NekoElement> {
    let scale = scale.max(0.5);
    let scale_bits = scale.to_bits();
    let size_bits = size.to_bits();
    let needs_upload = state
        .ui
        .cursor_texture
        .as_ref()
        .is_none_or(|cache| cache.scale_bits != scale_bits || cache.size_bits != size_bits);
    if needs_upload {
        let (width, height, pixels) = rasterize_arrow_cursor(scale, size);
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
            size_bits,
            buffer,
            buffer_size,
            hotspot: Point::<f64, Physical>::from((
                CURSOR_HOTSPOT_X * scale,
                CURSOR_HOTSPOT_Y * scale,
            )),
        });
    }
    let cache = state.ui.cursor_texture.as_ref()?;
    let buffer = cache.buffer.clone();
    let buffer_size = cache.buffer_size;
    let hotspot = cache.hotspot;
    let location = Point::<i32, Physical>::from((
        (loc.x * scale).round() as i32 - hotspot.x.round() as i32,
        (loc.y * scale).round() as i32 - hotspot.y.round() as i32,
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

/// 05 §6: named cursors come from the XCursor theme; load them lazily on the
/// first request and fall back to the builtin arrow when the theme has no
/// image for the name. Theme images are expected at their nominal size and
/// scaled onto the effective logical size.
fn theme_cursor_element(
    state: &mut Nekoland,
    icon: CursorIcon,
    loc: ShellPoint,
    scale: f64,
    size: f64,
) -> Option<NekoElement> {
    let name = icon.name().to_owned();
    let theme = effective_cursor_theme(state)?;
    let target = (size * scale.max(0.5)).round().max(1.0) as u32;
    // (theme, effective size, target physical size) identify the raster.
    let key = (
        name.clone(),
        theme.clone(),
        size.to_bits(),
        (target as f32).to_bits(),
    );
    if state
        .ui
        .cursor_theme
        .as_ref()
        .is_none_or(|cache| cache.key != key)
    {
        let loaded = load_theme_cursor(&theme, &name, target, size);
        state.ui.cursor_theme = Some(LoadedThemeCursor { key, image: loaded });
    }
    let image = state.ui.cursor_theme.as_ref()?.image.as_ref()?;
    let buffer_size = image.buffer_size;
    let logical_size = image.logical_size;
    let buffer = image.buffer.clone();
    let hotspot = image.hotspot;
    let location = Point::<i32, Physical>::from((
        ((loc.x - hotspot.x) * scale).round() as i32,
        ((loc.y - hotspot.y) * scale).round() as i32,
    ));
    let element = super::ui_texture::cursor_memory_element_sized(
        state.backend.renderer(),
        &buffer,
        buffer_size,
        location,
        Some(logical_size),
    )
    .ok()?;
    Some(NekoElement::Cursor(element))
}

/// The globally allocated `CursorTheme`. Loading walks the theme inheritance
/// chain once; per-icon lookups are cheap.
pub struct LoadedThemeCursor {
    pub key: (String, String, u64, u32),
    pub image: Option<ThemeCursor>,
}

fn load_theme_cursor(theme: &str, name: &str, target: u32, size_dp: f64) -> Option<ThemeCursor> {
    let theme = xcursor::CursorTheme::load(theme);
    let path = theme.load_icon(name)?;
    let bytes = std::fs::read(path).ok()?;
    parse_theme_cursor(&bytes, target, size_dp)
}

/// Pick the image closest to `target` physical pixels and build its buffer.
/// `size_dp` is the effective logical size; both the drawn size and the
/// hotspot are expressed in dp so Smithay's `physical_size()` applies the
/// output scale exactly once.
fn parse_theme_cursor(bytes: &[u8], target: u32, size_dp: f64) -> Option<ThemeCursor> {
    let images = xcursor::parser::parse_xcursor(bytes)?;
    let image = images
        .into_iter()
        .min_by_key(|image| u32::abs_diff(image.size, target))?;
    let mut rgba = image.pixels_argb;
    // xcursor stores ARGB as (A, R, G, B) per pixel, while the GL path
    // expects premultiplied (B, G, R, A) for `Fourcc::Argb8888`.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let [alpha, red, green, blue] = *pixel;
        *pixel = [blue, green, red, alpha];
    }
    let buffer_size = Size::<i32, Buffer>::from((image.width as i32, image.height as i32));
    let buffer = MemoryRenderBuffer::from_slice(
        &rgba,
        Fourcc::Argb8888,
        buffer_size,
        1,
        Transform::Normal,
        None,
    );
    // Theme bitmaps are authored in physical pixels for their nominal size.
    // Draw them at the effective logical size so a 32 px image asked for at
    // 48 dp fills 48 dp; keep the bitmap's own aspect for the hotspot.
    let logical = Size::<i32, Logical>::from((
        size_dp.ceil() as i32,
        (size_dp * image.height as f64 / image.width.max(1) as f64).ceil() as i32,
    ));
    let factor = size_dp / f64::from(image.width.max(1));
    Some(ThemeCursor {
        buffer,
        buffer_size,
        logical_size: logical,
        hotspot: Point::<f64, Logical>::from((
            f64::from(image.xhot) * factor,
            f64::from(image.yhot) * factor,
        )),
    })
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
pub(crate) fn rasterize_arrow_cursor(scale: f64, logical_size: f64) -> (u32, u32, Vec<u8>) {
    let scale = scale.max(0.5) as f32;
    let size = (logical_size as f32 * scale).ceil().max(16.0) as u32;
    // 05 §6: the configured size is the arrow's logical size. The polygon is
    // authored at 24 dp; scale it when the configured size differs.
    let poly_scale = (logical_size as f32 / DEFAULT_CURSOR_LOGICAL_SIZE as f32).max(0.01);
    let poly: Vec<(f32, f32)> = ARROW_POLY
        .iter()
        .map(|(x, y)| (x * poly_scale, y * poly_scale))
        .collect();
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let inv_scale = 1.0 / scale;
    let aa = 0.65 * inv_scale;

    for py in 0..size {
        let y = (py as f32 + 0.5) * inv_scale;
        for px in 0..size {
            let x = (px as f32 + 0.5) * inv_scale;
            let sd = polygon_sdf(x, y, &poly);
            let sd_shadow = polygon_sdf(x - 0.9 * poly_scale, y - 1.3 * poly_scale, &poly);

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
        let (w, h, pixels) = rasterize_arrow_cursor(1.5, DEFAULT_CURSOR_LOGICAL_SIZE);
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

    #[test]
    fn theme_cursor_parser_picks_the_nearest_nominal_size() {
        // A minimal XCursor file with two images (8px and 16px) generated
        // from `xcursorgen`-style TOC layout.
        let mut file = Vec::new();
        let push = |file: &mut Vec<u8>, value: u32| file.extend_from_slice(&value.to_le_bytes());
        file.extend_from_slice(b"Xcur");
        push(&mut file, 16); // header size
        push(&mut file, 0x0001_0000); // version
        push(&mut file, 2); // two TOC entries
        let image_pos = 16 + 2 * 12;
        // TOC entries: image chunks at `image_pos` and after the first image.
        push(&mut file, 0xfffd_0002);
        push(&mut file, 8);
        push(&mut file, image_pos as u32);
        push(&mut file, 0xfffd_0002);
        push(&mut file, 16);
        push(&mut file, 0);
        let image_size = 36 + 8 * 8 * 4;
        let second_pos = image_pos + image_size;
        // Patch second TOC position.
        let second = 16 + 12 + 8;
        file[second..second + 4].copy_from_slice(&(second_pos as u32).to_le_bytes());
        for (index, size) in [(0, 8u32), (1, 16u32)] {
            push(&mut file, 36); // chunk header
            push(&mut file, 0xfffd_0002); // chunk type: image
            push(&mut file, size);
            push(&mut file, 1); // image version
            push(&mut file, size); // width
            push(&mut file, size); // height
            push(&mut file, 0); // xhot
            push(&mut file, 0); // yhot
            push(&mut file, 0); // delay
            for _ in 0..(size * size) {
                file.extend_from_slice(&[0, 0, 0, 255]);
            }
            let _ = index;
        }
        let image = parse_theme_cursor(&file, 16, 24.0).expect("theme image parses");
        assert_eq!(image.buffer_size, Size::<i32, Buffer>::from((16, 16)));
        // 05 §6: the element's logical size stays in dp; at output scale 2 a
        // 24 dp cursor must become 48 physical pixels, not 96.
        assert_eq!(
            image.logical_size,
            Size::<i32, Logical>::from((24, 24)),
            "theme out: {:?}",
            image.logical_size
        );
    }

    #[test]
    fn configured_cursor_size_scales_the_builtin_arrow() {
        // 05 §6: the SDF arrow's logical size follows `cursor_size`.
        let (w, _h, _pixels) = rasterize_arrow_cursor(1.0, 48.0);
        assert_eq!(w, 48);
        let (w, _h, _pixels) = rasterize_arrow_cursor(2.0, 24.0);
        assert_eq!(w, 48);
    }
}

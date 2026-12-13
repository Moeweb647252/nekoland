//! Build `TextureRenderElement`s for compositor-owned textures that are already
//! rastered in physical pixels (07 §2.2).
//!
//! `TextureRenderElement` treats its `src`/`size` as logical and converts them
//! to buffer coordinates with its own integer `scale`. A 1.5x output cannot be
//! represented by that integer. The supported composition is:
//!
//! - inner element: the full physical texture size as its logical size,
//!   `scale = 1`, so its `src` covers every texel;
//! - outer `RescaleRenderElement`: the ratio between the destination logical
//!   size and the physical texture size, so its geometry lands on the requested
//!   physical rectangle.
//!
//! Passing `scale = 1` with the UI's *logical* rectangle instead only samples
//! the top-left logical fragment.

use smithay::{
    backend::renderer::{
        ContextId, Texture,
        element::{
            Id, Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            texture::TextureRenderElement,
            utils::RescaleRenderElement,
        },
        gles::{GlesError, GlesRenderer, GlesTexture},
    },
    utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

pub(crate) type UiTextureElement = RescaleRenderElement<TextureRenderElement<GlesTexture>>;

/// Composite a rastered physical texture into an output-logical destination
/// rectangle.
pub(crate) fn ui_surface_element(
    id: Id,
    context_id: ContextId<GlesTexture>,
    texture: GlesTexture,
    dest: nekoland_shell::geometry::Rect,
    output_scale: f64,
    alpha: f32,
    transform: Transform,
) -> UiTextureElement {
    composited_texture(
        id,
        context_id,
        texture,
        dest,
        output_scale,
        alpha,
        transform,
        None,
        Kind::Unspecified,
    )
}

/// Composite an opaque compositor texture (wallpaper or fully opaque panel)
/// and declare its whole surface as opaque so damage tracking can skip
/// blending and occluded content (13 R-PERF-3).
pub(crate) fn ui_opaque_surface_element(
    id: Id,
    context_id: ContextId<GlesTexture>,
    texture: GlesTexture,
    dest: nekoland_shell::geometry::Rect,
    output_scale: f64,
    transform: Transform,
) -> UiTextureElement {
    let opaque = Rectangle::from_size(Size::<i32, Buffer>::from((
        texture.size().w.max(1),
        texture.size().h.max(1),
    )));
    composited_texture(
        id,
        context_id,
        texture,
        dest,
        output_scale,
        1.0,
        transform,
        Some(vec![opaque]),
        Kind::Unspecified,
    )
}

/// Build a software cursor element directly over its CPU-side buffer. The
/// element exposes `UnderlyingStorage::Memory`, which lets `DrmCompositor`
/// promote it onto the hardware cursor plane while keeping the same GPU draw
/// path for headless/backends without a cursor plane (13 R-PERF-1).
pub(crate) fn cursor_memory_element(
    renderer: &mut GlesRenderer,
    buffer: &MemoryRenderBuffer,
    buffer_size: Size<i32, Buffer>,
    location: Point<i32, Physical>,
) -> Result<MemoryRenderBufferRenderElement<GlesRenderer>, GlesError> {
    cursor_memory_element_sized(renderer, buffer, buffer_size, location, None)
}

/// Same as [`cursor_memory_element`] with an explicit logical size, used by
/// theme cursors whose bitmap resolution differs from the logical size
/// (`[ui].cursor_size`, 05 §6).
pub(crate) fn cursor_memory_element_sized(
    renderer: &mut GlesRenderer,
    buffer: &MemoryRenderBuffer,
    buffer_size: Size<i32, Buffer>,
    location: Point<i32, Physical>,
    logical: Option<Size<i32, Logical>>,
) -> Result<MemoryRenderBufferRenderElement<GlesRenderer>, GlesError> {
    let logical = logical.unwrap_or_else(|| buffer_size.to_logical(1, Transform::Normal));
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        Point::<f64, Physical>::from((f64::from(location.x), f64::from(location.y))),
        buffer,
        None,
        None,
        Some(logical),
        Kind::Cursor,
    )
}

/// Composite a physical sub-rectangle (in top-down coordinates) of a shared
/// offscreen texture atlas into an output-logical destination rectangle.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui_texture_subrect_element(
    id: Id,
    context_id: ContextId<GlesTexture>,
    texture: GlesTexture,
    src_top_down: nekoland_shell::geometry::Rect,
    dest: nekoland_shell::geometry::Rect,
    output_scale: f64,
    alpha: f32,
    transform: Transform,
) -> UiTextureElement {
    composited_subrect(
        id,
        context_id,
        texture,
        src_top_down,
        dest,
        output_scale,
        alpha,
        transform,
    )
}

/// The unwrapped inner element for callers that apply their own outer scaling
/// or relocation (window title bars).
pub(crate) fn ui_texture_inner(
    id: Id,
    context_id: ContextId<GlesTexture>,
    texture: GlesTexture,
    location: Point<i32, Physical>,
    transform: Transform,
    alpha: f32,
) -> TextureRenderElement<GlesTexture> {
    let texture_size = texture.size();
    TextureRenderElement::from_static_texture(
        id,
        context_id,
        Point::<f64, Physical>::from((f64::from(location.x), f64::from(location.y))),
        texture,
        1,
        transform,
        Some(alpha),
        None,
        Some(Size::<i32, Logical>::from((
            texture_size.w.max(1),
            texture_size.h.max(1),
        ))),
        None,
        Kind::Unspecified,
    )
}

#[allow(clippy::too_many_arguments)]
fn composited_texture<T: Texture>(
    id: Id,
    context_id: ContextId<T>,
    texture: T,
    dest: nekoland_shell::geometry::Rect,
    output_scale: f64,
    alpha: f32,
    transform: Transform,
    opaque_regions: Option<Vec<Rectangle<i32, Buffer>>>,
    kind: Kind,
) -> RescaleRenderElement<TextureRenderElement<T>> {
    let texture_size = texture.size();
    let texture_width = texture_size.w.max(1);
    let texture_height = texture_size.h.max(1);
    let inner_size = Size::<i32, Logical>::from((texture_width, texture_height));
    let x = (dest.x * output_scale).round();
    let y = (dest.y * output_scale).round();
    let location = Point::<i32, Physical>::from((x as i32, y as i32));
    let width = (dest.width * output_scale).round().max(1.0);
    let height = (dest.height * output_scale).round().max(1.0);
    let inner = TextureRenderElement::from_static_texture(
        id,
        context_id,
        Point::<f64, Physical>::from((x, y)),
        texture,
        1,
        transform,
        Some(alpha),
        None,
        Some(inner_size),
        opaque_regions,
        kind,
    );
    let scale = Scale::<f64>::from((
        width / f64::from(texture_width) / output_scale,
        height / f64::from(texture_height) / output_scale,
    ));
    RescaleRenderElement::from_element(inner, location, scale)
}

#[allow(clippy::too_many_arguments)]
fn composited_subrect<T: Texture>(
    id: Id,
    context_id: ContextId<T>,
    texture: T,
    src_top_down: nekoland_shell::geometry::Rect,
    dest: nekoland_shell::geometry::Rect,
    output_scale: f64,
    alpha: f32,
    transform: Transform,
) -> RescaleRenderElement<TextureRenderElement<T>> {
    let atlas_height = f64::from(texture.size().h.max(1));
    let src_w = src_top_down.width.round().max(1.0) as i32;
    let src_h = src_top_down.height.round().max(1.0) as i32;
    let inner_size = Size::<i32, Logical>::from((src_w, src_h));
    // `TextureRenderElement::src()` transforms `src` inside `inner_size`
    // rather than `texture.size()`. For `Transform::Flipped180` it computes
    // `buf_y = inner_size.h - src.loc.y - src.size.h = -src.loc.y`, whereas
    // the GL FBO stores top-down `y` at `atlas_height - y - h`.
    let src_y = match transform {
        Transform::Flipped180 => -(atlas_height - src_top_down.y - src_top_down.height),
        _ => src_top_down.y,
    };
    let src = smithay::utils::Rectangle::<f64, Logical>::new(
        Point::from((src_top_down.x, src_y)),
        Size::from((f64::from(src_w), f64::from(src_h))),
    );
    let x = (dest.x * output_scale).round();
    let y = (dest.y * output_scale).round();
    let location = Point::<i32, Physical>::from((x as i32, y as i32));
    let width = (dest.width * output_scale).round().max(1.0);
    let height = (dest.height * output_scale).round().max(1.0);
    let inner = TextureRenderElement::from_static_texture(
        id,
        context_id,
        Point::<f64, Physical>::from((x, y)),
        texture,
        1,
        transform,
        Some(alpha),
        Some(src),
        Some(inner_size),
        None,
        Kind::Unspecified,
    );
    let scale = Scale::<f64>::from((
        width / f64::from(src_w) / output_scale,
        height / f64::from(src_h) / output_scale,
    ));
    RescaleRenderElement::from_element(inner, location, scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::{
        backend::{allocator::Fourcc, renderer::element::Element},
        utils::Rectangle,
    };

    #[derive(Clone, Debug)]
    struct FakeTexture {
        width: u32,
        height: u32,
    }

    impl Texture for FakeTexture {
        fn width(&self) -> u32 {
            self.width
        }

        fn height(&self) -> u32 {
            self.height
        }

        fn format(&self) -> Option<Fourcc> {
            None
        }
    }

    #[test]
    fn physical_texture_composites_to_the_full_destination_rectangle() {
        for output_scale in [1.0_f64, 1.5, 2.0] {
            let dest = nekoland_shell::geometry::Rect::new(
                0.0,
                0.0,
                2000.0 / output_scale,
                54.0 / output_scale,
            );
            let element = composited_texture(
                Id::new(),
                ContextId::<FakeTexture>::new(),
                FakeTexture {
                    width: 2000,
                    height: 54,
                },
                dest,
                output_scale,
                1.0,
                Transform::Flipped180,
                None,
                Kind::Unspecified,
            );
            let geometry = element.geometry(Scale::from(output_scale));
            assert_eq!(
                geometry,
                Rectangle::new(
                    Point::<i32, Physical>::from((0, 0)),
                    Size::<i32, Physical>::from((2000, 54)),
                ),
                "output scale {output_scale} must preserve the full physical texture",
            );
            assert_eq!(
                element.src(),
                Rectangle::new(
                    Point::<f64, smithay::utils::Buffer>::from((0.0, 0.0)),
                    Size::<f64, smithay::utils::Buffer>::from((2000.0, 54.0)),
                ),
                "output scale {output_scale} must sample the whole physical texture",
            );
        }
    }

    #[test]
    fn treating_the_ui_logical_rect_as_texture_size_only_samples_the_top_left() {
        let element = TextureRenderElement::from_static_texture(
            Id::new(),
            ContextId::<FakeTexture>::new(),
            Point::<f64, Physical>::from((0.0, 0.0)),
            FakeTexture {
                width: 2000,
                height: 54,
            },
            1,
            Transform::Flipped180,
            None,
            None,
            Some(Size::<i32, Logical>::from((1333, 36))),
            None,
            Kind::Unspecified,
        );
        assert_eq!(
            element.src(),
            Rectangle::new(
                Point::<f64, smithay::utils::Buffer>::from((0.0, 0.0)),
                Size::<f64, smithay::utils::Buffer>::from((1333.0, 36.0)),
            ),
            "the old scale=1/logical-size call is the bug, not TextureRenderElement itself",
        );
    }

    #[test]
    fn subrect_crop_flips_rows_accurately_inside_atlas_at_fractional_scales() {
        for output_scale in [1.0_f64, 1.5, 2.0] {
            let cell_px = (128.0 * output_scale).ceil() as u32;
            let atlas_w = cell_px * 4;
            let atlas_h = cell_px * 5;
            for row in 0..5u32 {
                for col in 0..4u32 {
                    let src_top_down = nekoland_shell::geometry::Rect::new(
                        f64::from(col * cell_px),
                        f64::from(row * cell_px),
                        f64::from(cell_px),
                        f64::from(cell_px),
                    );
                    let dest = nekoland_shell::geometry::Rect::new(12.0, 200.0, 128.0, 128.0);
                    let element = composited_subrect(
                        Id::new(),
                        ContextId::<FakeTexture>::new(),
                        FakeTexture {
                            width: atlas_w,
                            height: atlas_h,
                        },
                        src_top_down,
                        dest,
                        output_scale,
                        1.0,
                        Transform::Flipped180,
                    );
                    let expected_buf_y = f64::from(atlas_h - (row + 1) * cell_px);
                    assert_eq!(
                        element.src(),
                        Rectangle::new(
                            Point::<f64, smithay::utils::Buffer>::from((
                                f64::from(col * cell_px),
                                expected_buf_y
                            )),
                            Size::<f64, smithay::utils::Buffer>::from((
                                f64::from(cell_px),
                                f64::from(cell_px)
                            )),
                        )
                    );
                    let geo = element.geometry(Scale::from(output_scale));
                    assert_eq!(
                        geo.size,
                        Size::<i32, Physical>::from((
                            (128.0 * output_scale).round() as i32,
                            (128.0 * output_scale).round() as i32
                        ))
                    );
                }
            }
        }
    }

    #[test]
    fn cursor_texture_element_reports_kind_cursor() {
        let element = composited_texture(
            Id::new(),
            ContextId::<FakeTexture>::new(),
            FakeTexture {
                width: 36,
                height: 36,
            },
            nekoland_shell::geometry::Rect::new(10.0, 20.0, 24.0, 24.0),
            1.5,
            1.0,
            Transform::Normal,
            None,
            Kind::Cursor,
        );
        assert_eq!(element.kind(), Kind::Cursor);
    }

    #[test]
    fn opaque_wallpaper_covers_the_whole_output_physical_rect() {
        let texture = FakeTexture {
            width: 1920,
            height: 1080,
        };
        let opaque = Rectangle::from_size(Size::<i32, Buffer>::from((
            texture.width as i32,
            texture.height as i32,
        )));
        let element = composited_texture(
            Id::new(),
            ContextId::<FakeTexture>::new(),
            texture.clone(),
            nekoland_shell::geometry::Rect::new(0.0, 0.0, 1280.0, 720.0),
            1.5,
            1.0,
            Transform::Normal,
            Some(vec![opaque]),
            Kind::Unspecified,
        );
        let opaque = element.opaque_regions(Scale::from(1.5));
        assert_eq!(
            opaque.into_iter().collect::<Vec<_>>(),
            vec![Rectangle::new(
                Point::<i32, Physical>::from((0, 0)),
                Size::<i32, Physical>::from((1920, 1080)),
            )],
        );
        assert_eq!(
            element.geometry(Scale::from(1.5)),
            Rectangle::new(
                Point::<i32, Physical>::from((0, 0)),
                Size::<i32, Physical>::from((1920, 1080)),
            )
        );
    }
}

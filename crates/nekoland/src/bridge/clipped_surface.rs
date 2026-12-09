//! Rounded-corner clipping for window surfaces (04 §9, 07 §3.4).
//!
//! Adapted from niri's `src/render_helpers/clipped_surface.rs`.
//! Copyright (C) YaLTeR and the niri contributors, GPL-3.0-or-later.

use glam::{Mat3, Vec2};
use smithay::backend::renderer::buffer_y_inverted;
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::element::{Element, Id, Kind, RenderElement, UnderlyingStorage};
use smithay::backend::renderer::gles::{
    GlesError, GlesFrame, GlesRenderer, GlesTexProgram, Uniform, UniformValue,
};
use smithay::backend::renderer::utils::{CommitCounter, DamageSet, OpaqueRegions};
use smithay::utils::user_data::UserDataMap;
use smithay::utils::{Buffer, Logical, Physical, Point, Rectangle, Scale, Size, Transform};

#[derive(Debug)]
pub(crate) struct ClippedSurfaceRenderElement {
    inner: WaylandSurfaceRenderElement<GlesRenderer>,
    program: GlesTexProgram,
    corner_radius: [f32; 4],
    geometry: Rectangle<f64, Logical>,
    scale: f32,
    uniforms: Vec<Uniform<'static>>,
}

impl ClippedSurfaceRenderElement {
    pub(crate) fn new(
        inner: WaylandSurfaceRenderElement<GlesRenderer>,
        scale: Scale<f64>,
        geometry: Rectangle<f64, Logical>,
        program: GlesTexProgram,
        corner_radius: [f32; 4],
    ) -> Self {
        let mut element = Self {
            inner,
            program,
            corner_radius,
            geometry,
            scale: scale.x as f32,
            uniforms: Vec::new(),
        };
        element.uniforms = element.compute_uniforms();
        element
    }

    fn compute_uniforms(&self) -> Vec<Uniform<'static>> {
        vec![
            Uniform::new("render_scale", self.scale),
            Uniform::new(
                "geo_size",
                (self.geometry.size.w as f32, self.geometry.size.h as f32),
            ),
            Uniform::new("corner_radius", self.corner_radius),
            Uniform::new(
                "input_to_geo",
                UniformValue::Matrix3x3 {
                    matrices: vec![self.input_to_geo().to_cols_array()],
                    transpose: false,
                },
            ),
        ]
    }

    fn input_to_geo(&self) -> Mat3 {
        let scale = Scale::from(f64::from(self.scale));
        let elem_geo = self.inner.geometry(scale);

        let elem_geo_loc = Vec2::new(elem_geo.loc.x as f32, elem_geo.loc.y as f32);
        let elem_geo_size = Vec2::new(elem_geo.size.w as f32, elem_geo.size.h as f32);

        let geo: Rectangle<i32, Physical> = self.geometry.to_physical_precise_round(scale);
        let geo_loc = Vec2::new(geo.loc.x as f32, geo.loc.y as f32);
        let geo_size = Vec2::new(geo.size.w as f32, geo.size.h as f32);

        let buf_size = self.inner.buffer_size();
        let buf_size = Vec2::new(buf_size.w as f32, buf_size.h as f32);

        let view = self.inner.view();
        let src_loc = Vec2::new(view.src.loc.x as f32, view.src.loc.y as f32);
        let src_size = Vec2::new(view.src.size.w as f32, view.src.size.h as f32);

        let transform = self.inner.transform();
        // Matches niri: flipped variants already line up, 90/270 need swapping.
        let transform = match transform {
            Transform::_90 => Transform::_270,
            Transform::_270 => Transform::_90,
            other => other,
        };
        let transform = affine_to_mat3(transform.matrix());
        let transform = Mat3::from_translation(Vec2::new(0.5, 0.5))
            * transform
            * Mat3::from_translation(Vec2::new(-0.5, -0.5));

        let y_invert = if buffer_y_inverted(self.inner.buffer()).unwrap_or(false) {
            Mat3::from_translation(Vec2::new(0.0, 1.0)) * Mat3::from_scale(Vec2::new(1.0, -1.0))
        } else {
            Mat3::IDENTITY
        };

        transform
            * Mat3::from_scale(elem_geo_size / geo_size)
            * Mat3::from_translation((elem_geo_loc - geo_loc) / elem_geo_size)
            * Mat3::from_scale(buf_size / src_size)
            * Mat3::from_translation(-src_loc / buf_size)
            * y_invert
    }

    fn rounded_corners(
        geometry: Rectangle<f64, Logical>,
        radius: [f32; 4],
    ) -> [Rectangle<f64, Logical>; 4] {
        let [top_left, top_right, bottom_right, bottom_left] = radius.map(f64::from);
        [
            Rectangle::new(geometry.loc, Size::from((top_left, top_left))),
            Rectangle::new(
                Point::from((geometry.loc.x + geometry.size.w - top_right, geometry.loc.y)),
                Size::from((top_right, top_right)),
            ),
            Rectangle::new(
                Point::from((
                    geometry.loc.x + geometry.size.w - bottom_right,
                    geometry.loc.y + geometry.size.h - bottom_right,
                )),
                Size::from((bottom_right, bottom_right)),
            ),
            Rectangle::new(
                Point::from((
                    geometry.loc.x,
                    geometry.loc.y + geometry.size.h - bottom_left,
                )),
                Size::from((bottom_left, bottom_left)),
            ),
        ]
    }
}

fn affine_to_mat3(affine: glam::Affine2) -> Mat3 {
    Mat3::from_cols(
        affine.matrix2.x_axis.extend(0.0),
        affine.matrix2.y_axis.extend(0.0),
        affine.translation.extend(1.0),
    )
}

impl Element for ClippedSurfaceRenderElement {
    fn id(&self) -> &Id {
        self.inner.id()
    }

    fn current_commit(&self) -> CommitCounter {
        self.inner.current_commit()
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.inner.geometry(scale)
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        self.inner.src()
    }

    fn transform(&self) -> Transform {
        self.inner.transform()
    }

    fn damage_since(
        &self,
        scale: Scale<f64>,
        commit: Option<CommitCounter>,
    ) -> DamageSet<i32, Physical> {
        let damage = self.inner.damage_since(scale, commit);

        let mut geometry: Rectangle<i32, Physical> = self.geometry.to_physical_precise_round(scale);
        geometry.loc -= self.geometry(scale).loc;
        damage
            .into_iter()
            .filter_map(|rect| rect.intersection(geometry))
            .collect()
    }

    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        let regions = self.inner.opaque_regions(scale);

        let mut geometry: Rectangle<i32, Physical> = self.geometry.to_physical_precise_round(scale);
        geometry.loc -= self.geometry(scale).loc;
        let regions = regions
            .into_iter()
            .filter_map(|rect| rect.intersection(geometry));

        if self.corner_radius == [0.0; 4] {
            regions.collect()
        } else {
            let corners = Self::rounded_corners(self.geometry, self.corner_radius);
            let element_loc = self.geometry(scale).loc;
            let corners = corners.into_iter().map(|rect| {
                let mut rect = rect.to_physical_precise_up(scale);
                rect.loc -= element_loc;
                rect
            });

            OpaqueRegions::from_slice(&Rectangle::subtract_rects_many(regions, corners))
        }
    }

    fn alpha(&self) -> f32 {
        self.inner.alpha()
    }

    fn kind(&self) -> Kind {
        self.inner.kind()
    }
}

impl RenderElement<GlesRenderer> for ClippedSurfaceRenderElement {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
        cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        frame.override_default_tex_program(self.program.clone(), self.uniforms.clone());
        let result = RenderElement::<GlesRenderer>::draw(
            &self.inner,
            frame,
            src,
            dst,
            damage,
            opaque_regions,
            cache,
        );
        frame.clear_tex_program_override();
        result
    }

    fn underlying_storage(&self, _renderer: &mut GlesRenderer) -> Option<UnderlyingStorage<'_>> {
        None
    }
}

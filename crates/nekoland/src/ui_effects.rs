//! Window shadow and snap-preview SDF shaders (04 §9).

use smithay::backend::renderer::{
    Color32F,
    gles::{GlesPixelProgram, GlesRenderer, GlesTexProgram, Uniform, UniformName, UniformType},
};

// Adapted from niri's `src/render_helpers/shaders/clipped_surface.frag` and
// `rounding_alpha.frag`.
// Copyright (C) YaLTeR and the niri contributors, GPL-3.0-or-later.
const CLIPPED_SURFACE_SHADER: &str = r#"
#version 100

//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

uniform float render_scale;
uniform vec2 geo_size;
uniform vec4 corner_radius;
uniform mat3 input_to_geo;

float rounding_alpha(vec2 coords, vec2 size, vec4 radius) {
    vec2 center;
    float r;

    if (coords.x < radius.x && coords.y < radius.x) {
        r = radius.x;
        center = vec2(r, r);
    } else if (size.x - radius.y < coords.x && coords.y < radius.y) {
        r = radius.y;
        center = vec2(size.x - r, r);
    } else if (size.x - radius.z < coords.x && size.y - radius.z < coords.y) {
        r = radius.z;
        center = vec2(size.x - r, size.y - r);
    } else if (coords.x < radius.w && size.y - radius.w < coords.y) {
        r = radius.w;
        center = vec2(r, size.y - r);
    } else {
        return 1.0;
    }

    float dist = distance(coords, center);
    float t = clamp((dist - r) * render_scale + 0.5, 0.0, 1.0);
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

void main() {
    vec3 coords_geo = input_to_geo * vec3(v_coords, 1.0);

    if (coords_geo.x < 0.0 || 1.0 < coords_geo.x || coords_geo.y < 0.0 || 1.0 < coords_geo.y) {
        gl_FragColor = vec4(0.0);
        return;
    }

    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif

    color = color * rounding_alpha(coords_geo.xy * geo_size, geo_size, corner_radius);

    color = color * alpha;

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif

    gl_FragColor = color;
}
"#;

const PREVIEW_SHADER: &str = r#"
precision highp float;
uniform vec2 size;
uniform float alpha;
uniform vec4 color;
uniform float radius;
uniform float border;
uniform vec2 origin;

void main() {
    vec2 pixel = gl_FragCoord.xy - origin;
    vec2 half_size = size * 0.5;
    vec2 q = abs(pixel - half_size) - (half_size - vec2(radius));
    float sd = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    float inside = 1.0 - smoothstep(0.0, 1.5, sd);
    float ring = (1.0 - smoothstep(0.0, border, abs(sd))) * inside;
    vec3 rgb = color.rgb;
    float fill_alpha = alpha * 0.18 * (1.0 - ring);
    float border_alpha = alpha * ring;
    float total_alpha = fill_alpha + border_alpha;
    gl_FragColor = vec4(rgb * total_alpha, total_alpha);
}
"#;

pub struct UiEffects {
    preview: GlesPixelProgram,
    virtual_pad: GlesPixelProgram,
    clipped_surface: Option<GlesTexProgram>,
}

impl UiEffects {
    pub fn new(renderer: &mut GlesRenderer) -> anyhow::Result<Self> {
        let preview = renderer.compile_custom_pixel_shader(
            PREVIEW_SHADER,
            &[
                UniformName::new("color", UniformType::_4f),
                UniformName::new("radius", UniformType::_1f),
                UniformName::new("border", UniformType::_1f),
                UniformName::new("origin", UniformType::_2f),
            ],
        )?;
        let virtual_pad = crate::virtual_pad_shader::compile_virtual_pad_shader(renderer)?;
        let clipped_surface = renderer
            .compile_custom_texture_shader(
                CLIPPED_SURFACE_SHADER,
                &[
                    UniformName::new("render_scale", UniformType::_1f),
                    UniformName::new("geo_size", UniformType::_2f),
                    UniformName::new("corner_radius", UniformType::_4f),
                    UniformName::new("input_to_geo", UniformType::Matrix3x3),
                ],
            )
            .map_err(|error| {
                tracing::warn!(%error, "failed to compile the rounded-corner shader");
                error
            })
            .ok();
        Ok(Self {
            preview,
            virtual_pad,
            clipped_surface,
        })
    }

    pub fn preview(&self) -> &GlesPixelProgram {
        &self.preview
    }

    pub fn virtual_pad(&self) -> &GlesPixelProgram {
        &self.virtual_pad
    }

    pub fn clipped_surface(&self) -> Option<&GlesTexProgram> {
        self.clipped_surface.as_ref()
    }

    pub fn preview_uniforms(
        color: Color32F,
        radius: f32,
        border: f32,
        origin: (f32, f32),
    ) -> Vec<Uniform<'static>> {
        vec![
            Uniform::new("color", (color.r(), color.g(), color.b(), 1.0)),
            Uniform::new("radius", radius),
            Uniform::new("border", border),
            Uniform::new("origin", origin),
        ]
    }
}

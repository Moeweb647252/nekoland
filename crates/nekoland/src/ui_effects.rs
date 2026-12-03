//! Window shadow and snap-preview SDF shaders (04 §9).

use smithay::backend::renderer::{
    Color32F,
    gles::{GlesPixelProgram, GlesRenderer, Uniform, UniformName, UniformType},
};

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
        Ok(Self { preview })
    }

    pub fn preview(&self) -> &GlesPixelProgram {
        &self.preview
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

use smithay::{
    backend::renderer::{
        Texture,
        element::{Element, Id, RenderElement},
        gles::{
            GlesError, GlesFrame, GlesRenderer, GlesTexProgram, GlesTexture, Uniform, UniformName,
            UniformType,
        },
        utils::CommitCounter,
    },
    utils::{Buffer, Physical, Rectangle, Scale, Transform, user_data::UserDataMap},
};

use nekoland_shell::geometry::Size;

const SHADER: &str = r#"
#version 100
//_DEFINES_
#ifdef EXTERNAL
#extension GL_OES_EGL_image_external : require
#endif
precision highp float;
#ifdef EXTERNAL
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif
varying vec2 v_coords;
uniform float alpha;
uniform vec2 rotation;
uniform vec2 source_size;
uniform vec2 destination_size;
#ifdef DEBUG_FLAGS
uniform float tint;
#endif

void main() {
    vec2 point = v_coords * destination_size;
    vec2 source =
        mat2(rotation.x, -rotation.y, rotation.y, rotation.x)
            * (point - destination_size * 0.5)
        + destination_size * 0.5;
    vec2 uv = source / destination_size;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) {
        gl_FragColor = vec4(0.0);
        return;
    }
    vec4 pixel = texture2D(tex, uv);
#ifdef NO_ALPHA
    pixel.a = 1.0;
#endif
    pixel *= alpha;
#ifdef DEBUG_FLAGS
    pixel = mix(pixel, vec4(0.0, 0.2, 0.0, 0.2), tint);
#endif
    gl_FragColor = pixel;
}
"#;

pub(crate) fn compile(renderer: &mut GlesRenderer) -> Result<GlesTexProgram, GlesError> {
    renderer.compile_custom_texture_shader(
        SHADER,
        &[
            UniformName::new("rotation", UniformType::_2f),
            UniformName::new("source_size", UniformType::_2f),
            UniformName::new("destination_size", UniformType::_2f),
        ],
    )
}

pub(crate) struct RotationElement {
    pub(super) texture: GlesTexture,
    pub(super) id: Id,
    pub(super) commit: CommitCounter,
    pub(super) program: GlesTexProgram,
    pub(super) destination: Size,
    pub(super) angle: f64,
    pub(super) opacity: f32,
}

impl Element for RotationElement {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, Buffer> {
        Rectangle::from_size(self.texture.size().to_f64())
    }

    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        Rectangle::from_size(
            (
                (self.destination.width * scale.x).round().max(1.0) as i32,
                (self.destination.height * scale.y).round().max(1.0) as i32,
            )
                .into(),
        )
    }

    fn alpha(&self) -> f32 {
        self.opacity
    }
}

impl RenderElement<GlesRenderer> for RotationElement {
    fn draw(
        &self,
        frame: &mut GlesFrame<'_, '_>,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque: &[Rectangle<i32, Physical>],
        _cache: Option<&UserDataMap>,
    ) -> Result<(), GlesError> {
        let (sin, cos) = self.angle.sin_cos();
        frame.render_texture_from_to(
            &self.texture,
            src,
            dst,
            damage,
            opaque,
            Transform::Normal,
            self.opacity,
            Some(&self.program),
            &[
                Uniform::new("rotation", (cos as f32, sin as f32)),
                Uniform::new("source_size", (src.size.w as f32, src.size.h as f32)),
                Uniform::new("destination_size", (dst.size.w as f32, dst.size.h as f32)),
            ],
        )
    }
}

//! GLES2 SDF shader and per-output persistent render cache for Virtual Pad (SPEC §4).

use nekoland_shell::{
    config::Theme as ConfigTheme,
    geometry::Rect as ShellRect,
    virtual_pad::{AtlasCell, CHORD_DEADZONE_DP, CORNER_RADIUS_DP, PadMode, PadVisualState},
};
use smithay::{
    backend::renderer::{
        element::{Id as ElementId, Kind},
        gles::{
            GlesPixelProgram, GlesRenderer, GlesTexture, Uniform, UniformName, UniformType,
            element::PixelShaderElement,
        },
    },
    utils::{Logical, Point, Rectangle, Size},
};

use crate::ui_renderer::UiTexture;

const VIRTUAL_PAD_SHADER: &str = r#"
precision highp float;

varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;

uniform float u_mode;
uniform float u_radius;
uniform float u_deadzone;
uniform vec2 u_touch_pos;
uniform vec2 u_touch_origin;
uniform float u_active_sector;
uniform float u_latched_mask;
uniform float u_locked_mask;
uniform float u_center_accent;
uniform float u_ring_progress;
uniform vec4 u_base_color;
uniform vec4 u_accent_color;
uniform float u_scale;

const float PI = 3.14159265359;
const float HALF_PI = 1.57079632679;
const float QUARTER_PI = 0.78539816339;
const float EIGHTH_PI = 0.39269908169;
const float TWO_PI = 6.28318530718;

float sd_rounded_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

float north_angle(vec2 v) {
    return mod(atan(v.y, v.x) + HALF_PI + TWO_PI, TWO_PI);
}

void main() {
    vec2 phys_size = max(size * u_scale, vec2(1.0));
    vec2 p = v_coords * phys_size;
    vec2 half_size = phys_size * 0.5;

    float d_box = sd_rounded_box(p - half_size, half_size - vec2(1.0), u_radius);
    float box_mask = 1.0 - smoothstep(-0.75, 0.75, d_box);

    vec3 col = u_base_color.rgb;
    float out_a = u_base_color.a;

    // Subtle crisp outline on the rounded square.
    float border_w = max(1.0, 1.15 * u_scale);
    float border_mask = (1.0 - smoothstep(0.0, border_w, abs(d_box))) * box_mask;
    vec3 border_col = mix(vec3(1.0), u_accent_color.rgb, 0.22);
    col = mix(col, border_col, border_mask * 0.45);
    out_a = max(out_a, border_mask * min(1.0, u_base_color.a + 0.25));

    if (u_mode > 0.5) {
        // Keep all chord wheel geometry (deadzone ring, 8 spokes, and active /
        // latched / locked sector wedges) anchored to the pad center so every
        // highlight aligns 1:1 with the static label atlas and never renders
        // twice (once from center and once from touch origin).
        vec2 pad_v = p - half_size;
        float pad_dist = length(pad_v);

        // Center deadzone ring (accent-highlighted when a modifier is active).
        float dz_ring = 1.0 - smoothstep(0.0, max(1.0, 1.25 * u_scale), abs(pad_dist - u_deadzone));
        if (u_center_accent > 0.5) {
            float dz_fill = 1.0 - smoothstep(u_deadzone - 0.75, u_deadzone + 0.75, pad_dist);
            col = mix(col, u_accent_color.rgb, dz_fill * 0.42);
            out_a = max(out_a, dz_fill * 0.58);
            col = mix(col, u_accent_color.rgb, dz_ring * 0.85);
            out_a = max(out_a, dz_ring * 0.85);
        } else {
            col = mix(col, border_col, dz_ring * 0.35);
            out_a = max(out_a, dz_ring * (u_base_color.a + 0.14));
        }

        // Single-pass 8-sector spokes and unified active/latched/locked wedge.
        if (pad_dist > u_deadzone) {
            float pad_theta = north_angle(pad_v);
            float sector_phase = mod(pad_theta + EIGHTH_PI, QUARTER_PI);
            float dist_to_spoke = min(sector_phase, QUARTER_PI - sector_phase) * pad_dist;
            float spoke = 1.0 - smoothstep(0.0, max(0.9, 0.9 * u_scale), dist_to_spoke);
            col = mix(col, border_col, spoke * 0.24);
            out_a = max(out_a, spoke * (u_base_color.a + 0.08));

            float sec_idx = mod(floor(mod(pad_theta + EIGHTH_PI, TWO_PI) / QUARTER_PI), 8.0);
            float is_active =
                (u_active_sector >= -0.5 && abs(sec_idx - u_active_sector) < 0.5) ? 1.0 : 0.0;
            float highlight = is_active;
            float is_locked = 0.0;
            float is_latched = 0.0;
            if (u_latched_mask + u_locked_mask > 0.5) {
                float bit_div = exp2(sec_idx);
                is_latched = mod(floor(u_latched_mask / bit_div + 0.001), 2.0);
                is_locked = mod(floor(u_locked_mask / bit_div + 0.001), 2.0);
                highlight = is_locked > 0.5 || is_latched > 0.5 ? 1.0 : highlight;
            }

            if (highlight > 0.5) {
                float sec_center = sec_idx * QUARTER_PI;
                float sec_diff = abs(mod(pad_theta - sec_center + PI, TWO_PI) - PI);
                float sec_edge_px = (EIGHTH_PI - sec_diff) * pad_dist;
                float sec_wedge = smoothstep(-0.75, 0.75, sec_edge_px)
                    * smoothstep(u_deadzone - 0.75, u_deadzone + 0.75, pad_dist);
                if (is_locked > 0.5) {
                    col = mix(col, u_accent_color.rgb, sec_wedge * 0.88);
                    out_a = max(out_a, sec_wedge * 0.90);
                    float rim = (1.0 - smoothstep(0.0, max(2.0, 2.2 * u_scale), abs(d_box))) * sec_wedge;
                    col = mix(col, vec3(1.0), rim * 0.45);
                } else {
                    float fill_w = is_active > 0.5 ? 0.76 : 0.72;
                    float alpha_w =
                        is_active > 0.5 ? min(0.88, max(0.78, u_base_color.a + 0.28)) : 0.78;
                    col = mix(col, u_accent_color.rgb, sec_wedge * fill_w);
                    out_a = max(out_a, sec_wedge * alpha_w);
                }
            }
        }

        // Subtle origin anchor dot + live touch point dot.
        if (u_touch_origin.x >= 0.0 && u_touch_pos.x >= 0.0) {
            float od = length(p - u_touch_origin * phys_size);
            float orig_r = 3.0 * u_scale;
            float orig_mask = 1.0 - smoothstep(orig_r - 0.75, orig_r + 0.75, od);
            col = mix(col, border_col, orig_mask * 0.35);
            out_a = max(out_a, orig_mask * 0.35);
        }
        if (u_touch_pos.x >= 0.0) {
            float td = length(p - u_touch_pos * phys_size);
            float dot_r = 7.0 * u_scale;
            float dot_mask = 1.0 - smoothstep(dot_r - 1.0, dot_r + 1.0, td);
            col = mix(col, u_accent_color.rgb, dot_mask * 0.85);
            out_a = max(out_a, dot_mask * 0.85);
        }
    } else {
        // Touchpad mode: soft touch glow + clockwise long-press progress ring.
        if (u_touch_pos.x >= 0.0) {
            vec2 tp = u_touch_pos * phys_size;
            vec2 v = p - tp;
            float td = length(v);
            float glow_r = 26.0 * u_scale;
            float glow = (1.0 - smoothstep(0.0, glow_r, td)) * 0.45;
            col = mix(col, u_accent_color.rgb, glow);
            out_a = max(out_a, glow * 0.65);

            if (u_ring_progress > 0.005) {
                float ring_r = 22.0 * u_scale;
                float half_thick = 2.0 * u_scale;
                float ring_band = 1.0 - smoothstep(half_thick - 0.75, half_thick + 0.75, abs(td - ring_r));
                float track_a = ring_band * 0.30;
                col = mix(col, vec3(1.0), track_a);
                out_a = max(out_a, track_a);

                if (td > 0.001) {
                    float theta = north_angle(v);
                    float sweep = u_ring_progress * TWO_PI;
                    float arc_mask = ring_band * (1.0 - smoothstep(sweep - 0.04, sweep + 0.04, theta));
                    col = mix(col, u_accent_color.rgb, arc_mask * 0.95);
                    out_a = max(out_a, arc_mask * 0.92);
                }
            }
        }
    }

    float final_alpha = clamp(out_a * alpha, 0.0, 1.0) * box_mask;
    gl_FragColor = vec4(col * final_alpha, final_alpha);
}
"#;

pub fn compile_virtual_pad_shader(renderer: &mut GlesRenderer) -> anyhow::Result<GlesPixelProgram> {
    Ok(renderer.compile_custom_pixel_shader(
        VIRTUAL_PAD_SHADER,
        &[
            UniformName::new("u_mode", UniformType::_1f),
            UniformName::new("u_radius", UniformType::_1f),
            UniformName::new("u_deadzone", UniformType::_1f),
            UniformName::new("u_touch_pos", UniformType::_2f),
            UniformName::new("u_touch_origin", UniformType::_2f),
            UniformName::new("u_active_sector", UniformType::_1f),
            UniformName::new("u_latched_mask", UniformType::_1f),
            UniformName::new("u_locked_mask", UniformType::_1f),
            UniformName::new("u_center_accent", UniformType::_1f),
            UniformName::new("u_ring_progress", UniformType::_1f),
            UniformName::new("u_base_color", UniformType::_4f),
            UniformName::new("u_accent_color", UniformType::_4f),
            UniformName::new("u_scale", UniformType::_1f),
        ],
    )?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasKey {
    pub chord_px: u32,
    pub scale_bits: u32,
    pub theme: ConfigTheme,
    pub dark_bar: bool,
    pub accent: String,
    pub font: String,
    pub font_cjk: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadUniformSnapshot {
    pub mode: u8,
    pub deadzone_dp_q: u32,
    pub logical_size: (i32, i32),
    pub scale_q: u32,
    pub radius_q: u32,
    pub deadzone_q: u32,
    pub touch_pos_q: Option<(i32, i32)>,
    pub touch_origin_q: Option<(i32, i32)>,
    pub active_sector: i8,
    pub latched_sectors: u8,
    pub locked_sectors: u8,
    pub center_accent: bool,
    pub ring_progress_q: u16,
    pub alpha_q: u16,
    pub base_rgb: [u8; 3],
    pub accent_rgb: [u8; 3],
}

impl PadUniformSnapshot {
    pub fn from_visual(
        visual: &PadVisualState,
        scale: f64,
        base_rgb: [u8; 3],
        accent_rgb: [u8; 3],
    ) -> Self {
        let phys_w = (visual.rect.width * scale).max(1.0);
        let phys_h = (visual.rect.height * scale).max(1.0);
        let quantize_norm = |opt: Option<[f32; 2]>| {
            opt.map(|[nx, ny]| {
                (
                    (f64::from(nx) * phys_w * 2.0).round() as i32,
                    (f64::from(ny) * phys_h * 2.0).round() as i32,
                )
            })
        };
        let effective_side = visual.rect.width.min(visual.rect.height).max(1.0);
        // 12 §3.3: the drawn deadzone uses the same size-based formula the
        // shell's input path uses, so the ring always matches the threshold.
        let deadzone_dp = if visual.mode == PadMode::Chord {
            (effective_side * 0.125).clamp(12.0, 24.0)
        } else {
            CHORD_DEADZONE_DP
        };
        Self {
            mode: match visual.mode {
                PadMode::Touchpad => 0,
                PadMode::Chord => 1,
            },
            deadzone_dp_q: (deadzone_dp * 100.0).round() as u32,
            logical_size: (
                visual.rect.width.round().max(1.0) as i32,
                visual.rect.height.round().max(1.0) as i32,
            ),
            scale_q: (scale * 100.0).round().max(1.0) as u32,
            radius_q: (CORNER_RADIUS_DP * scale * 2.0).round().max(0.0) as u32,
            deadzone_q: (CHORD_DEADZONE_DP * scale * 2.0).round().max(0.0) as u32,
            touch_pos_q: quantize_norm(visual.touch_pos),
            touch_origin_q: quantize_norm(visual.touch_origin),
            active_sector: visual.active_sector.map_or(-1, |s| s as i8),
            latched_sectors: visual.latched_sectors,
            locked_sectors: visual.locked_sectors,
            center_accent: visual.center_accent,
            ring_progress_q: (visual.ring_progress.clamp(0.0, 1.0) * 100.0).round() as u16,
            alpha_q: (visual.alpha.clamp(0.0, 1.0) * 100.0).round() as u16,
            base_rgb,
            accent_rgb,
        }
    }

    pub fn to_uniforms(
        &self,
        visual: &PadVisualState,
        scale: f64,
        deadzone_dp: f64,
    ) -> Vec<Uniform<'static>> {
        let radius_dp = CORNER_RADIUS_DP.min(visual.rect.width.min(visual.rect.height) * 0.5);
        let scale_f = scale as f32;
        let touch_pos = visual.touch_pos.unwrap_or([-1.0, -1.0]);
        let touch_origin = visual.touch_origin.unwrap_or([-1.0, -1.0]);
        let alpha = f32::from(self.alpha_q) / 100.0;
        let ring = f32::from(self.ring_progress_q) / 100.0;
        vec![
            Uniform::new("u_mode", f32::from(self.mode)),
            Uniform::new("u_radius", (radius_dp * scale) as f32),
            Uniform::new("u_deadzone", (deadzone_dp * scale) as f32),
            Uniform::new("u_touch_pos", (touch_pos[0], touch_pos[1])),
            Uniform::new("u_touch_origin", (touch_origin[0], touch_origin[1])),
            Uniform::new("u_active_sector", f32::from(self.active_sector)),
            Uniform::new("u_latched_mask", f32::from(self.latched_sectors)),
            Uniform::new("u_locked_mask", f32::from(self.locked_sectors)),
            Uniform::new(
                "u_center_accent",
                if self.center_accent { 1.0f32 } else { 0.0f32 },
            ),
            Uniform::new("u_ring_progress", ring),
            Uniform::new(
                "u_base_color",
                (
                    f32::from(self.base_rgb[0]) / 255.0,
                    f32::from(self.base_rgb[1]) / 255.0,
                    f32::from(self.base_rgb[2]) / 255.0,
                    alpha,
                ),
            ),
            Uniform::new(
                "u_accent_color",
                (
                    f32::from(self.accent_rgb[0]) / 255.0,
                    f32::from(self.accent_rgb[1]) / 255.0,
                    f32::from(self.accent_rgb[2]) / 255.0,
                    1.0f32,
                ),
            ),
            Uniform::new("u_scale", scale_f),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OverlaySnapshot {
    cell: AtlasCell,
    dest_phys: (i32, i32, i32, i32),
    alpha_q: u16,
    atlas_gen: u64,
}

pub struct VirtualPadOutputRenderState {
    shaders: [Option<PixelShaderElement>; 4],
    snapshots: [Option<PadUniformSnapshot>; 4],
    overlay_ids: [ElementId; 4],
    overlay_snapshots: [Option<OverlaySnapshot>; 4],
    pub atlas_key: Option<AtlasKey>,
    pub atlas_texture: UiTexture,
    pub atlas_gen: u64,
    pub idle_atlas_texture: UiTexture,
    pub idle_atlas_gen: u64,
    pub touchpad_key: Option<nekoland_ui::TouchpadKey>,
    pub touchpad_texture: UiTexture,
    pub touchpad_gen: u64,
    pub touchpad_idle_texture: UiTexture,
    pub touchpad_idle_gen: u64,
}

impl Default for VirtualPadOutputRenderState {
    fn default() -> Self {
        Self {
            shaders: [None, None, None, None],
            snapshots: [None; 4],
            overlay_ids: [
                ElementId::new(),
                ElementId::new(),
                ElementId::new(),
                ElementId::new(),
            ],
            overlay_snapshots: [None; 4],
            atlas_key: None,
            atlas_texture: UiTexture::default(),
            atlas_gen: 0,
            idle_atlas_texture: UiTexture::default(),
            idle_atlas_gen: 0,
            touchpad_key: None,
            touchpad_texture: UiTexture::default(),
            touchpad_gen: 0,
            touchpad_idle_texture: UiTexture::default(),
            touchpad_idle_gen: 0,
        }
    }
}

impl VirtualPadOutputRenderState {
    pub fn atlas_needs_bake(&self, key: &AtlasKey) -> bool {
        self.atlas_key.as_ref() != Some(key) || self.atlas_texture.texture().is_none()
    }

    pub fn mark_atlas_baked(&mut self, key: AtlasKey) {
        self.atlas_key = Some(key);
        self.atlas_gen = self.atlas_gen.saturating_add(1);
    }

    pub fn atlas_texture(&self) -> Option<&GlesTexture> {
        self.atlas_texture.texture()
    }

    pub fn idle_atlas_needs_bake(&self) -> bool {
        self.idle_atlas_texture.texture().is_none()
    }

    pub fn mark_idle_atlas_baked(&mut self) {
        self.idle_atlas_gen = self.idle_atlas_gen.saturating_add(1);
    }

    pub fn idle_atlas_texture(&self) -> Option<&GlesTexture> {
        self.idle_atlas_texture.texture()
    }

    pub fn touchpad_needs_bake(&self, key: nekoland_ui::TouchpadKey) -> bool {
        self.touchpad_key != Some(key) || self.touchpad_texture.texture().is_none()
    }

    pub fn mark_touchpad_baked(&mut self, key: nekoland_ui::TouchpadKey) {
        self.touchpad_key = Some(key);
        self.touchpad_gen = self.touchpad_gen.saturating_add(1);
    }

    pub fn touchpad_texture(&self) -> Option<&GlesTexture> {
        self.touchpad_texture.texture()
    }

    pub fn touchpad_idle_needs_bake(&self) -> bool {
        self.touchpad_idle_texture.texture().is_none()
    }

    pub fn mark_touchpad_idle_baked(&mut self) {
        self.touchpad_idle_gen = self.touchpad_idle_gen.saturating_add(1);
    }

    pub fn touchpad_idle_texture(&self) -> Option<&GlesTexture> {
        self.touchpad_idle_texture.texture()
    }

    /// Return a persistent `PixelShaderElement` for `slot_idx`, updating its
    /// uniforms ONLY when the quantized snapshot changes (0 damage when idle).
    pub fn shader_element(
        &mut self,
        slot_idx: usize,
        program: &GlesPixelProgram,
        visual: &PadVisualState,
        scale: f64,
        base_rgb: [u8; 3],
        accent_rgb: [u8; 3],
    ) -> PixelShaderElement {
        let snap = PadUniformSnapshot::from_visual(visual, scale, base_rgb, accent_rgb);
        let deadzone_dp = f64::from(snap.deadzone_dp_q) / 100.0;
        let area =
            Rectangle::<i32, Logical>::new(Point::from((0, 0)), Size::from(snap.logical_size));
        if let Some(existing) = self.shaders[slot_idx].as_mut() {
            if self.snapshots[slot_idx] != Some(snap) {
                existing.resize(area, None);
                existing.update_uniforms(snap.to_uniforms(visual, scale, deadzone_dp));
                self.snapshots[slot_idx] = Some(snap);
            }
            return existing.clone();
        }
        let created = PixelShaderElement::new(
            program.clone(),
            area,
            None,
            1.0,
            snap.to_uniforms(visual, scale, deadzone_dp),
            Kind::Unspecified,
        );
        self.shaders[slot_idx] = Some(created.clone());
        self.snapshots[slot_idx] = Some(snap);
        created
    }

    /// Return a stable `ElementId` for `slot_idx`'s text overlay, generating a
    /// fresh id only when its atlas cell, geometry, alpha, or atlas generation
    /// changes.
    pub fn overlay_element_id(
        &mut self,
        slot_idx: usize,
        cell: AtlasCell,
        dest: ShellRect,
        scale: f64,
        text_alpha: f32,
        atlas_gen: u64,
    ) -> ElementId {
        let snap = OverlaySnapshot {
            cell,
            dest_phys: (
                (dest.x * scale).round() as i32,
                (dest.y * scale).round() as i32,
                (dest.width * scale).round().max(1.0) as i32,
                (dest.height * scale).round().max(1.0) as i32,
            ),
            alpha_q: (text_alpha.clamp(0.0, 1.0) * 100.0).round() as u16,
            atlas_gen,
        };
        if self.overlay_snapshots[slot_idx] != Some(snap) {
            self.overlay_ids[slot_idx] = ElementId::new();
            self.overlay_snapshots[slot_idx] = Some(snap);
        }
        self.overlay_ids[slot_idx].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::virtual_pad::PadSlot;

    fn sample_visual(alpha: f32, touch_pos: Option<[f32; 2]>, cell: AtlasCell) -> PadVisualState {
        PadVisualState {
            slot: PadSlot::RightTop,
            rect: ShellRect::new(1140.0, 502.0, 128.0, 128.0),
            mode: PadMode::Chord,
            alpha,
            touch_pos,
            touch_origin: touch_pos,
            active_sector: None,
            latched_sectors: 0,
            locked_sectors: 0,
            center_accent: false,
            ring_progress: 0.0,
            atlas_cell: cell,
        }
    }

    #[test]
    fn subpixel_jitter_under_half_pixel_produces_identical_snapshot() {
        let a = sample_visual(0.24, Some([0.5000, 0.5000]), AtlasCell::RightLower(0));
        // 0.0005 * 128px = 0.064 px -> quantizes to identical 0.5px bucket
        let b = sample_visual(0.241, Some([0.5005, 0.5005]), AtlasCell::RightLower(0));
        let sa = PadUniformSnapshot::from_visual(&a, 1.0, [28, 30, 34], [47, 111, 224]);
        let sb = PadUniformSnapshot::from_visual(&b, 1.0, [28, 30, 34], [47, 111, 224]);
        assert_eq!(sa, sb);
    }

    #[test]
    fn overlay_id_stays_stable_when_unchanged_and_bumps_only_on_cell_change() {
        let mut cache = VirtualPadOutputRenderState::default();
        let rect = ShellRect::new(1140.0, 502.0, 128.0, 128.0);
        let id1 = cache.overlay_element_id(2, AtlasCell::RightLower(0), rect, 1.5, 0.7, 1);
        let id2 = cache.overlay_element_id(2, AtlasCell::RightLower(0), rect, 1.5, 0.7, 1);
        assert_eq!(id1, id2);

        let id3 = cache.overlay_element_id(2, AtlasCell::RightLower(3), rect, 1.5, 0.7, 1);
        assert_ne!(id2, id3);
    }
}

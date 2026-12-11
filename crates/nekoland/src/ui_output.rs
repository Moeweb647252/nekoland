//! Per-output egui context shared by every compositor-drawn surface.

use std::{collections::HashMap, time::Duration};

use bevy_ecs::prelude::Entity;
use egui::{ClippedPrimitive, Pos2, RawInput, Rect, TexturesDelta, Vec2, ViewportId, ViewportInfo};
use nekoland_shell::{
    UiAction,
    ui::{Density, SurfaceKind},
};

use crate::{ui_renderer::UiPainter, ui_runtime::SurfaceKey};

pub struct PaintResult {
    pub rect: Rect,
    pub pixels: (u32, u32),
    pub pixels_per_point: f32,
    pub primitives: Vec<ClippedPrimitive>,
    pub textures_delta: TexturesDelta,
    pub repaint_delay: Duration,
    pub widgets: Vec<nekoland_ui::Widget>,
}

pub const MAX_UI_ATLAS_SIDE: usize = 2048;

/// Clamp `egui`'s `max_texture_side` to avoid 16K-wide RGBA font atlases on
/// UMA GPUs (spec 13 R-PERF-6), honoring `debug.text_cache_mb`.
pub(crate) fn clamp_ui_atlas_side(gl_max: usize, text_cache_mb: u32) -> usize {
    let gl_capped = gl_max.clamp(512, MAX_UI_ATLAS_SIDE);
    if text_cache_mb == 0 {
        return gl_capped;
    }
    // Budget for CPU + GPU UMA copies at up to 512 px height (4 B/px * 2 copies):
    // side * 512 * 4 * 2 = side * 4096 bytes => side <= text_cache_mb * 256.
    let budget_side = (usize::try_from(text_cache_mb).unwrap_or(usize::MAX))
        .saturating_mul(256)
        .clamp(512, MAX_UI_ATLAS_SIDE);
    let pow2 = 1usize << (usize::BITS - 1 - budget_side.leading_zeros());
    gl_capped.min(pow2.max(512))
}

pub struct OutputUi {
    ctx: egui::Context,
    painter: Option<UiPainter>,
    fonts: nekoland_ui::FontSet,
    icons: nekoland_ui::IconCache,
    system_theme: egui::Theme,
    mutation: u64,
    density: Density,
    theme: nekoland_ui::Theme,
    time: f64,
    gl_max_texture_side: usize,
    max_texture_side: usize,
    title_bar_slots: HashMap<Entity, u32>,
    free_title_bar_slots: Vec<u32>,
    next_title_bar_slot: u32,
    #[cfg(test)]
    last_viewport_count: usize,
}

impl OutputUi {
    pub fn new(painter: UiPainter, text_cache_mb: u32) -> Self {
        let gl_max_texture_side = painter.max_texture_side().max(512);
        let max_texture_side = clamp_ui_atlas_side(gl_max_texture_side, text_cache_mb);
        Self {
            ctx: egui::Context::default(),
            painter: Some(painter),
            fonts: nekoland_ui::FontSet::default(),
            icons: nekoland_ui::IconCache::default(),
            system_theme: egui::Theme::Dark,
            mutation: 0,
            density: Density::Compact,
            theme: nekoland_ui::Theme::resolve(&Default::default(), true),
            time: 0.0,
            gl_max_texture_side,
            max_texture_side,
            title_bar_slots: HashMap::new(),
            free_title_bar_slots: Vec::new(),
            next_title_bar_slot: 0,
            #[cfg(test)]
            last_viewport_count: 0,
        }
    }

    pub fn release_title_bar(&mut self, window: Entity) {
        if let Some(slot) = self.title_bar_slots.remove(&window) {
            self.free_title_bar_slots.push(slot);
        }
    }

    fn viewport_id_for(&mut self, key: SurfaceKey) -> ViewportId {
        match key.kind {
            SurfaceKind::TitleBar(window) => {
                let slot = *self.title_bar_slots.entry(window).or_insert_with(|| {
                    self.free_title_bar_slots.pop().unwrap_or_else(|| {
                        let slot = self.next_title_bar_slot;
                        self.next_title_bar_slot = self.next_title_bar_slot.saturating_add(1);
                        slot
                    })
                });
                ViewportId::from_hash_of(("title-bar-slot", key.output, slot))
            }
            _ => ViewportId::from_hash_of(key),
        }
    }

    pub fn set_text_cache_limit_mb(&mut self, text_cache_mb: u32) {
        self.max_texture_side = clamp_ui_atlas_side(self.gl_max_texture_side, text_cache_mb);
    }

    pub fn max_texture_side(&self) -> usize {
        self.max_texture_side
    }

    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_surface(
        &mut self,
        key: SurfaceKey,
        constraint: Vec2,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
        mut paint: impl FnMut(&mut egui::Ui, &mut nekoland_ui::IconCache, &mut nekoland_ui::UiOutput),
    ) -> (PaintResult, nekoland_ui::UiOutput) {
        self.set_theme(theme, density);
        let viewport = self.viewport_id_for(key);
        let mut raw = RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, constraint)),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: std::mem::take(events),
            max_texture_side: Some(self.max_texture_side),
            ..Default::default()
        };
        raw.viewports.insert(
            viewport,
            ViewportInfo {
                native_pixels_per_point: Some(scale.max(0.1)),
                inner_rect: Some(Rect::from_min_size(Pos2::ZERO, constraint)),
                ..Default::default()
            },
        );
        let mut icons = std::mem::take(&mut self.icons);
        let mut out = nekoland_ui::UiOutput::default();
        let full = self.ctx.run_ui(raw, |ui| {
            out.clear();
            paint(ui, &mut icons, &mut out);
        });
        self.icons = icons;
        #[cfg(test)]
        {
            self.last_viewport_count = full.viewport_output.len();
        }
        let repaint_delay = full
            .viewport_output
            .get(&viewport)
            .map_or(Duration::MAX, |output| output.repaint_delay);
        let actual_size = if out.content_rect.is_positive()
            && out.content_rect.width() > 0.0
            && out.content_rect.height() > 0.0
        {
            out.content_rect.size()
        } else {
            constraint
        };
        let pixels = (
            (actual_size.x * full.pixels_per_point).ceil().max(1.0) as u32,
            (actual_size.y * full.pixels_per_point).ceil().max(1.0) as u32,
        );
        let primitives = self.ctx.tessellate(full.shapes, full.pixels_per_point);
        let paint = PaintResult {
            rect: Rect::from_min_size(Pos2::ZERO, actual_size),
            pixels,
            pixels_per_point: full.pixels_per_point,
            primitives,
            textures_delta: full.textures_delta,
            repaint_delay,
            widgets: out.widgets.clone(),
        };
        (paint, out)
    }

    pub fn painter_mut(&mut self) -> &mut UiPainter {
        self.painter.as_mut().expect("output has an egui painter")
    }

    /// Rasterize common status/panel icons ahead of the first visible frame.
    /// `resvg` then never runs inside a composited frame for these glyphs.
    pub fn prewarm_icons(&mut self) {
        if !self.fonts.any() {
            return;
        }
        const PREWARM: &[&str] = &[
            "wifi",
            "wifi_off",
            "bluetooth",
            "bluetooth_disabled",
            "volume_up",
            "volume_off",
            "battery_full",
            "keyboard",
            "keyboard_hide",
            "backspace",
            "keyboard_return",
            "shift",
            "tab",
            "escape",
            "numbers",
            "text_fields",
            "chevron_left",
            "more_horiz",
        ];
        self.icons.prewarm(&self.ctx, PREWARM, 32);
    }

    #[cfg(test)]
    pub(crate) fn new_without_painter() -> Self {
        Self {
            ctx: egui::Context::default(),
            painter: None,
            fonts: nekoland_ui::FontSet::default(),
            icons: nekoland_ui::IconCache::default(),
            system_theme: egui::Theme::Dark,
            mutation: 0,
            density: Density::Compact,
            theme: nekoland_ui::Theme::resolve(&Default::default(), true),
            time: 0.0,
            gl_max_texture_side: MAX_UI_ATLAS_SIDE,
            max_texture_side: MAX_UI_ATLAS_SIDE,
            title_bar_slots: HashMap::new(),
            free_title_bar_slots: Vec::new(),
            next_title_bar_slot: 0,
            last_viewport_count: 0,
        }
    }

    pub fn set_fonts(&mut self, fonts: nekoland_ui::FontSet) {
        if self.fonts == fonts {
            return;
        }
        self.fonts = fonts;
        self.mutation = self.mutation.saturating_add(1);
        if self.fonts.any() {
            self.ctx.set_fonts(self.fonts.definitions());
        }
        self.prewarm_icons();
    }

    pub fn mutation(&self) -> u64 {
        self.mutation
    }

    pub fn set_system_theme(&mut self, theme: egui::Theme) {
        if self.system_theme == theme {
            return;
        }
        self.system_theme = theme;
        self.mutation = self.mutation.saturating_add(1);
    }

    pub fn set_theme(&mut self, theme: nekoland_ui::Theme, density: Density) {
        if self.theme == theme && self.density == density {
            return;
        }
        self.theme = theme;
        self.density = density;
        let egui_theme = if theme.surface_1.r() > 180 {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        self.ctx.set_theme(egui_theme);
        self.ctx
            .set_style_of(egui_theme, nekoland_ui::theme_style(theme, density));
    }

    pub fn set_time(&mut self, time: Duration) {
        self.time = time.as_secs_f64();
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        key: SurfaceKey,
        size: Vec2,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
        track_hover: bool,
        mut paint: impl FnMut(
            &mut egui::Ui,
            Density,
            nekoland_ui::Theme,
            &mut Vec<nekoland_ui::Widget>,
            &mut Vec<UiAction>,
            &mut nekoland_ui::IconCache,
            bool,
        ),
    ) -> (PaintResult, Vec<UiAction>) {
        let (layout, out) = self.run_surface(
            key,
            size,
            density,
            theme,
            scale,
            events,
            |ui, icons, out| {
                paint(
                    ui,
                    density,
                    theme,
                    &mut out.widgets,
                    &mut out.actions,
                    icons,
                    track_hover,
                );
            },
        );
        (layout, out.actions)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_at(
        &mut self,
        viewport: ViewportId,
        size: Vec2,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
        track_hover: bool,
        mut paint: impl FnMut(
            &mut egui::Ui,
            Density,
            nekoland_ui::Theme,
            &mut Vec<nekoland_ui::Widget>,
            &mut Vec<UiAction>,
            &mut nekoland_ui::IconCache,
            bool,
        ),
    ) -> (PaintResult, Vec<UiAction>) {
        self.set_theme(theme, density);
        let mut raw = RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: std::mem::take(events),
            max_texture_side: Some(self.max_texture_side),
            ..Default::default()
        };
        raw.viewports.insert(
            viewport,
            ViewportInfo {
                native_pixels_per_point: Some(scale.max(0.1)),
                inner_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            },
        );
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        let mut icons = std::mem::take(&mut self.icons);
        let out = self.ctx.run_ui(raw, |ui| {
            widgets.clear();
            clicked.clear();
            paint(
                ui,
                density,
                theme,
                &mut widgets,
                &mut clicked,
                &mut icons,
                track_hover,
            )
        });
        self.icons = icons;
        #[cfg(test)]
        {
            self.last_viewport_count = out.viewport_output.len();
        }
        let repaint_delay = out
            .viewport_output
            .get(&viewport)
            .map(|output| output.repaint_delay)
            .unwrap_or(Duration::MAX);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        (
            PaintResult {
                rect: Rect::from_min_size(Pos2::ZERO, size),
                pixels: (
                    (size.x * out.pixels_per_point).ceil() as u32,
                    (size.y * out.pixels_per_point).ceil() as u32,
                ),
                pixels_per_point: out.pixels_per_point,
                primitives,
                textures_delta: out.textures_delta,
                repaint_delay,
                widgets,
            },
            clicked,
        )
    }

    pub fn top_bar(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::TopBarState,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let height = nekoland_ui::top_bar_height(view, self.density);
        let track_hover = events
            .iter()
            .any(|event| matches!(event, egui::Event::PointerMoved(_)));
        self.run(
            key,
            Vec2::new(view.width, height),
            self.density,
            self.theme,
            scale,
            events,
            track_hover,
            |ui, density, theme, widgets, clicked, icons, track_hover| {
                nekoland_ui::paint_top_bar(
                    ui,
                    view,
                    density,
                    theme,
                    widgets,
                    clicked,
                    track_hover,
                    icons,
                );
            },
        )
    }

    pub fn control_center(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::ControlCenterState,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, density, theme, widgets, clicked, icons, _track_hover| {
                nekoland_ui::paint_control_center(
                    ui, view, density, theme, widgets, clicked, false, icons,
                );
            },
        )
    }

    pub fn notification_center(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::NotificationCenterState,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_notification_center(
                    ui, view, density, theme, widgets, clicked, false,
                );
            },
        )
    }

    pub fn menu(
        &mut self,
        key: SurfaceKey,
        model: &nekoland_shell::ui::MenuModel,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(model.width(), model.height().max(1.0));
        self.run(
            key,
            size,
            model.density,
            theme,
            scale,
            events,
            false,
            |ui, _density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_menu(ui, model, theme, widgets, clicked);
            },
        )
    }

    pub fn osd(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::OsdView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, _density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_osd(ui, view, theme, widgets, clicked);
            },
        )
    }

    pub fn banner(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::BannerView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_banner(ui, view, density, theme, widgets, clicked);
            },
        )
    }

    pub fn power_dialog(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::PowerDialogView,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            view.density,
            theme,
            scale,
            events,
            false,
            |ui, _density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_power_dialog(ui, view, theme, widgets, clicked);
            },
        )
    }

    pub fn title_bar(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::TitleBarView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            true,
            |ui, density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_title_bar(ui, view, density, theme, widgets, clicked);
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn launchpad(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::LaunchpadState,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        drag: &mut nekoland_ui::LaunchpadDrag,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_launchpad(ui, view, density, theme, drag, widgets, clicked);
            },
        )
    }

    pub fn window_list(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::WindowListView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            true,
            |ui, density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_window_list(ui, view, density, theme, widgets, clicked);
            },
        )
    }

    pub fn switcher(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::SwitcherView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, _density, theme, widgets, clicked, _icons, _track_hover| {
                nekoland_ui::paint_switcher(ui, view, theme, widgets, clicked);
            },
        )
    }

    pub fn osk(
        &mut self,
        key: SurfaceKey,
        view: &nekoland_ui::OskView,
        density: Density,
        theme: nekoland_ui::Theme,
        scale: f32,
        events: &mut Vec<egui::Event>,
    ) -> (PaintResult, Vec<UiAction>) {
        let size = Vec2::new(view.width, view.height);
        self.run(
            key,
            size,
            density,
            theme,
            scale,
            events,
            false,
            |ui, density, theme, widgets, clicked, icons, _track_hover| {
                nekoland_ui::paint_osk(ui, view, density, theme, widgets, clicked, icons);
            },
        )
    }

    pub fn virtual_pad_atlas(
        &mut self,
        output: nekoland_shell::bevy_ecs::prelude::Entity,
        spec: nekoland_ui::VirtualPadAtlasSpec,
        theme: nekoland_ui::Theme,
        idle: bool,
    ) -> PaintResult {
        let mut events = Vec::new();
        let (paint, _) = self.run_at(
            ViewportId::from_hash_of(("virtual-pad-atlas", output, idle)),
            spec.atlas_logical_size(),
            self.density,
            theme,
            spec.scale,
            &mut events,
            false,
            |ui, _density, theme, _widgets, _clicked, _icons, _track_hover| {
                if idle {
                    nekoland_ui::paint_virtual_pad_idle_atlas(ui, spec, theme);
                } else {
                    nekoland_ui::paint_virtual_pad_atlas(ui, spec, theme);
                }
            },
        );
        paint
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::UiAction;
    use nekoland_shell::ui::SurfaceKind;

    #[test]
    fn first_frame_after_scale_change_uses_new_layout_size() {
        let mut output = OutputUi::new_without_painter();
        let key = SurfaceKey {
            output: nekoland_shell::bevy_ecs::prelude::Entity::PLACEHOLDER,
            kind: SurfaceKind::TopBar,
        };
        let mut first_rect = None;
        for scale in [1.0, 1.5] {
            let mut events = Vec::new();
            let (mut paint, _) = output.run_surface(
                key,
                Vec2::new(320.0, 28.0),
                Density::Comfortable,
                nekoland_ui::Theme::resolve(&Default::default(), true),
                scale,
                &mut events,
                |ui, _icons, out| {
                    first_rect = Some(ui.available_rect_before_wrap());
                    out.content_rect =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(320.0, 28.0));
                },
            );
            paint.textures_delta.clear();
            assert_eq!(
                paint.pixels,
                if scale == 1.0 { (320, 28) } else { (480, 42) }
            );
        }
        let space = first_rect.unwrap().size();
        assert!(
            (space.x - 320.0).abs() < 0.5,
            "first layout after 1.5 was {space:?}"
        );
        assert!(
            (space.y - 28.0).abs() < 0.5,
            "first layout after 1.5 was {space:?}"
        );
    }

    #[test]
    fn a_discarded_pass_does_not_duplicate_widgets_or_actions() {
        let mut output = OutputUi::new_without_painter();
        let key = SurfaceKey {
            output: nekoland_shell::bevy_ecs::prelude::Entity::PLACEHOLDER,
            kind: SurfaceKind::TopBar,
        };
        let mut events = Vec::new();
        let (paint, ui_out) = output.run_surface(
            key,
            Vec2::new(320.0, 28.0),
            Density::Comfortable,
            nekoland_ui::Theme::resolve(&Default::default(), true),
            1.0,
            &mut events,
            |ui, _icons, out| {
                let rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(100.0, 28.0));
                ui.interact(
                    rect,
                    egui::Id::unique("discard-widget"),
                    egui::Sense::click(),
                );
                out.register(nekoland_ui::Widget {
                    action: UiAction::ToggleWifi,
                    action_label: "discard",
                    text: "discard".to_owned(),
                    rect,
                    icon_rect: None,
                });
                out.actions.push(UiAction::ToggleWifi);
                ui.ctx().request_discard("multi-pass regression");
            },
        );
        let mut paint = paint;
        paint.textures_delta.clear();
        assert_eq!(
            paint.widgets.len(),
            1,
            "widget registry was duplicated across passes"
        );
        assert_eq!(
            ui_out.actions,
            vec![UiAction::ToggleWifi],
            "actions were duplicated across passes"
        );
    }

    #[test]
    fn light_visuals_are_written_to_the_active_light_slot() {
        let mut output = OutputUi::new_without_painter();
        let mut events = Vec::new();
        let key = SurfaceKey {
            output: nekoland_shell::bevy_ecs::prelude::Entity::PLACEHOLDER,
            kind: SurfaceKind::TopBar,
        };
        let (mut paint, _) = output.run_surface(
            key,
            Vec2::new(320.0, 28.0),
            Density::Comfortable,
            nekoland_ui::Theme::resolve(
                &nekoland_shell::config::Config {
                    ui: nekoland_shell::config::UiConfig {
                        theme: nekoland_shell::config::Theme::Light,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                false,
            ),
            1.0,
            &mut events,
            |_, _, out| {
                out.content_rect =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(320.0, 28.0));
            },
        );
        paint.textures_delta.clear();
        assert_eq!(output.ctx.theme(), egui::Theme::Light);
        assert!(!output.ctx.style_of(egui::Theme::Light).visuals.dark_mode);
    }

    #[test]
    fn ui_atlas_side_is_clamped_for_large_gpu_limits_and_text_cache_budget() {
        assert_eq!(clamp_ui_atlas_side(16_384, 8), 2048);
        assert_eq!(clamp_ui_atlas_side(16_384, 32), 2048);
        assert_eq!(clamp_ui_atlas_side(16_384, 4), 1024);
        assert_eq!(clamp_ui_atlas_side(16_384, 2), 512);
        assert_eq!(clamp_ui_atlas_side(1024, 8), 1024);
        assert_eq!(clamp_ui_atlas_side(256, 8), 512);
    }

    #[test]
    fn closed_title_bars_reuse_pooled_egui_viewports_without_leaking() {
        let mut world = bevy_ecs::prelude::World::new();
        let output_entity = world.spawn_empty().id();
        let mut output = OutputUi::new_without_painter();
        let theme = nekoland_ui::Theme::resolve(&Default::default(), true);

        for index in 0..80 {
            let window = world.spawn_empty().id();
            let key = SurfaceKey {
                output: output_entity,
                kind: SurfaceKind::TitleBar(window),
            };
            let view = nekoland_ui::TitleBarView {
                window,
                width: 400.0,
                height: 36.0,
                title: format!("Window {index}"),
                icon: None,
                icon_path: None,
                focused: true,
                maximized: false,
            };
            let mut events = Vec::new();
            let (mut paint, _) =
                output.title_bar(key, &view, Density::Comfortable, theme, 1.0, &mut events);
            paint.textures_delta.clear();
            output.release_title_bar(window);
        }

        // ROOT (implicit in egui) + 1 reused title bar slot = at most 2 viewports, never 80+.
        assert!(
            output.last_viewport_count <= 2,
            "closing 80 title bars leaked {} egui viewports",
            output.last_viewport_count,
        );
    }
}

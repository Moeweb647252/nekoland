//! Runtime scheduling for compositor-drawn UI surfaces (07 §2.1).

use std::collections::HashMap;

use bevy_ecs::prelude::Entity;
use nekoland_shell::{
    UiAction,
    geometry::Rect,
    ui::{Density, InputKind, SurfaceKind, UiSurface},
};
use smithay::backend::renderer::{
    Color32F,
    element::{Id as ElementId, solid::SolidColorBuffer},
    gles::{GlesRenderer, GlesTexture},
};

use crate::{
    bridge::UiRenderCache,
    ui_output::OutputUi,
    ui_renderer::{UiPainter, UiTexture},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SurfaceKey {
    pub output: Entity,
    pub kind: SurfaceKind,
}

pub struct RenderedSurface {
    pub dirty: bool,
    pub view_hash: Option<u64>,
    pub widgets: Vec<nekoland_ui::Widget>,
    pub repaints: u64,
    pub paint_us_total: u64,
    pub paint_us_max: u64,
    pub last_repaint_iteration: u64,
    pub physical_size: (u32, u32),
    pub texture_size: (u32, u32),
}

impl Default for RenderedSurface {
    fn default() -> Self {
        Self {
            dirty: true,
            view_hash: None,
            widgets: Vec::new(),
            repaints: 0,
            paint_us_total: 0,
            paint_us_max: 0,
            last_repaint_iteration: 0,
            physical_size: (0, 0),
            texture_size: (0, 0),
        }
    }
}

pub struct SurfaceRuntime {
    pub entity: Entity,
    pub output: Entity,
    pub key: SurfaceKey,
    pub texture: UiTexture,
    pub rendered: RenderedSurface,
    pub pending_redraw: bool,
    pub element_id: ElementId,
    pub rect: Rect,
    pub hit_rect: Option<Rect>,
    pub density: Density,
    pub opened_by: InputKind,
    pub progress: f64,
    pub progress_velocity: f64,
    pub progress_last: std::time::Duration,
    events: Vec<egui::Event>,
    last_input: InputKind,
}

impl SurfaceRuntime {
    pub fn texture(&self) -> Option<&GlesTexture> {
        self.texture.texture()
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        let rect = self.hit_rect.unwrap_or(self.rect);
        x >= rect.x && y >= rect.y && x < rect.x + rect.width && y < rect.y + rect.height
    }

    pub fn local(&self, x: f64, y: f64) -> egui::Pos2 {
        egui::pos2((x - self.rect.x) as f32, (y - self.rect.y) as f32)
    }

    pub fn has_input(&self) -> bool {
        !self.events.is_empty()
    }

    pub fn events_mut(&mut self) -> &mut Vec<egui::Event> {
        &mut self.events
    }

    pub fn set_last_input(&mut self, input: InputKind) {
        self.last_input = input;
    }

    pub fn last_input(&self) -> InputKind {
        self.last_input
    }

    pub fn record_paint(&mut self, elapsed_us: u64, iteration: u64) {
        self.element_id = ElementId::new();
        self.rendered.repaints = self.rendered.repaints.saturating_add(1);
        self.rendered.paint_us_total = self.rendered.paint_us_total.saturating_add(elapsed_us);
        self.rendered.paint_us_max = self.rendered.paint_us_max.max(elapsed_us);
        self.rendered.last_repaint_iteration = iteration;
    }

    pub fn advance_progress(&mut self, now: std::time::Duration, target: f64) -> bool {
        if self.progress_last.is_zero() {
            self.progress_last = now;
        }
        let dt = now.saturating_sub(self.progress_last).as_secs_f64();
        self.progress_last = now;
        if dt <= 0.0 {
            return (self.progress - target).abs() > 0.001;
        }
        let stiffness = 900.0;
        let damping = 42.0;
        let displacement = self.progress - target;
        let acceleration = -stiffness * displacement - damping * self.progress_velocity;
        self.progress_velocity += acceleration * dt;
        self.progress += self.progress_velocity * dt;
        if (self.progress - target).abs() < 0.002 && self.progress_velocity.abs() < 0.02 {
            self.progress = target;
            self.progress_velocity = 0.0;
            false
        } else {
            true
        }
    }
}

pub struct UiRuntime {
    pub cache: UiRenderCache,
    pub effects: Option<crate::ui_effects::UiEffects>,
    pub fonts: nekoland_ui::FontSet,
    pub font_selection: nekoland_ui::FontSelection,
    pub fonts_loaded: bool,
    pub modal_dim_buffer: SolidColorBuffer,
    pub lock_buffer: SolidColorBuffer,
    app_names: HashMap<String, String>,
    outputs: HashMap<Entity, OutputUi>,
    surfaces: HashMap<Entity, SurfaceRuntime>,
    surface_by_kind: HashMap<(Entity, SurfaceKind), Entity>,
    pending_actions: Vec<(Entity, UiAction)>,
}

impl Default for UiRuntime {
    fn default() -> Self {
        Self {
            cache: UiRenderCache::default(),
            effects: None,
            fonts: nekoland_ui::FontSet::default(),
            font_selection: nekoland_ui::FontSelection::default(),
            fonts_loaded: false,
            modal_dim_buffer: SolidColorBuffer::new((1, 1), Color32F::new(0.0, 0.0, 0.0, 0.4)),
            lock_buffer: SolidColorBuffer::new((1, 1), Color32F::new(0.0, 0.0, 0.0, 1.0)),
            app_names: HashMap::new(),
            outputs: HashMap::new(),
            surfaces: HashMap::new(),
            surface_by_kind: HashMap::new(),
            pending_actions: Vec::new(),
        }
    }
}

impl UiRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_surface(
        &mut self,
        world: &bevy_ecs::prelude::World,
        renderer: &mut GlesRenderer,
        output: Entity,
        kind: SurfaceKind,
    ) -> anyhow::Result<Option<Entity>> {
        self.prune_surfaces(world);
        if let std::collections::hash_map::Entry::Vacant(entry) = self.outputs.entry(output) {
            let painter = UiPainter::new(renderer)?;
            let mut ui = OutputUi::new(painter);
            ui.set_fonts(self.fonts.clone());
            entry.insert(ui);
        }
        let values = world
            .try_query::<(Entity, &UiSurface)>()
            .and_then(|mut query| {
                query
                    .iter(world)
                    .find(|(_, surface)| surface.output == output && surface.kind == kind)
                    .map(|(entity, surface)| (entity, surface.clone()))
            });
        let Some((entity, surface)) = values else {
            return Ok(None);
        };
        if let std::collections::hash_map::Entry::Vacant(entry) = self.surfaces.entry(entity) {
            entry.insert(SurfaceRuntime {
                entity,
                output,
                key: SurfaceKey { output, kind },
                texture: UiTexture::default(),
                rendered: RenderedSurface::default(),
                pending_redraw: false,
                element_id: ElementId::new(),
                rect: surface.rect,
                hit_rect: None,
                density: surface.density,
                opened_by: surface.opened_by,
                progress: 0.0,
                progress_velocity: 0.0,
                progress_last: std::time::Duration::ZERO,
                events: Vec::new(),
                last_input: InputKind::Touch,
            });
            self.surface_by_kind.insert((output, kind), entity);
        }
        let state = self.surfaces.get_mut(&entity).expect("surface inserted");
        let size_changed =
            state.rect.width != surface.rect.width || state.rect.height != surface.rect.height;
        if size_changed || state.density != surface.density || state.opened_by != surface.opened_by
        {
            state.rect = surface.rect;
            state.density = surface.density;
            state.opened_by = surface.opened_by;
            state.rendered.dirty = true;
        } else {
            state.rect = surface.rect;
        }
        Ok(Some(entity))
    }

    fn prune_surfaces(&mut self, world: &bevy_ecs::prelude::World) {
        let valid: Vec<Entity> = world
            .try_query::<(Entity, &UiSurface)>()
            .map(|mut query| query.iter(world).map(|(entity, _)| entity).collect())
            .unwrap_or_default();
        self.surfaces.retain(|entity, _| valid.contains(entity));
        self.surface_by_kind
            .retain(|_, entity| valid.contains(entity));
    }

    pub fn surface(&self, entity: Entity) -> Option<&SurfaceRuntime> {
        self.surfaces.get(&entity)
    }

    pub fn surface_mut(&mut self, entity: Entity) -> Option<&mut SurfaceRuntime> {
        self.surfaces.get_mut(&entity)
    }

    pub fn surface_for(&self, output: Entity, kind: SurfaceKind) -> Option<&SurfaceRuntime> {
        let entity = self.surface_by_kind.get(&(output, kind))?;
        self.surfaces.get(entity)
    }

    pub fn surface_for_mut(
        &mut self,
        output: Entity,
        kind: SurfaceKind,
    ) -> Option<&mut SurfaceRuntime> {
        let entity = *self.surface_by_kind.get(&(output, kind))?;
        self.surfaces.get_mut(&entity)
    }

    pub fn top_bar(&self, output: Entity) -> Option<&SurfaceRuntime> {
        self.surface_for(output, SurfaceKind::TopBar)
    }

    pub fn top_bar_mut(&mut self, output: Entity) -> Option<&mut SurfaceRuntime> {
        self.surface_for_mut(output, SurfaceKind::TopBar)
    }

    pub fn control_center(&self, output: Entity) -> Option<&SurfaceRuntime> {
        self.surface_for(output, SurfaceKind::ControlCenter)
    }

    pub fn control_center_mut(&mut self, output: Entity) -> Option<&mut SurfaceRuntime> {
        self.surface_for_mut(output, SurfaceKind::ControlCenter)
    }

    pub fn output_ui(&self, output: Entity) -> Option<&OutputUi> {
        self.outputs.get(&output)
    }

    pub fn output_ui_mut(&mut self, output: Entity) -> Option<&mut OutputUi> {
        self.outputs.get_mut(&output)
    }

    /// Paints one surface's primitives into its texture using the Painter that
    /// belongs to the surface's output, so all surfaces on that output share
    /// the egui glyph and icon atlas.
    pub fn paint_surface(
        &mut self,
        renderer: &mut GlesRenderer,
        entity: Entity,
        size: (u32, u32),
        pixels_per_point: f32,
        primitives: &[egui::ClippedPrimitive],
        textures: &mut egui::TexturesDelta,
    ) -> anyhow::Result<u64> {
        let output = self
            .surfaces
            .get(&entity)
            .map(|surface| surface.output)
            .ok_or_else(|| anyhow::anyhow!("unknown UI surface"))?;
        let start = std::time::Instant::now();
        let (surface, ui) = self
            .surfaces
            .get_mut(&entity)
            .zip(self.outputs.get_mut(&output))
            .ok_or_else(|| anyhow::anyhow!("UI output missing"))?;
        surface.rendered.physical_size = size;
        ui.painter_mut().paint(
            renderer,
            &mut surface.texture,
            size,
            pixels_per_point,
            primitives,
            textures,
        )?;
        surface.rendered.texture_size = surface.texture.size();
        Ok(start.elapsed().as_micros().min(u64::MAX as u128) as u64)
    }

    pub fn queue_events(
        &mut self,
        entity: Entity,
        events: impl IntoIterator<Item = egui::Event>,
        input: InputKind,
    ) -> bool {
        let Some(surface) = self.surfaces.get_mut(&entity) else {
            return false;
        };
        let mut any = false;
        for event in events {
            any = true;
            surface.events.push(event);
        }
        if any {
            surface.last_input = input;
            surface.rendered.dirty = true;
            surface.pending_redraw = true;
        }
        any
    }

    pub fn take_dirty_outputs(&mut self) -> Vec<Entity> {
        let mut outputs = Vec::new();
        for surface in self.surfaces.values_mut() {
            if std::mem::take(&mut surface.pending_redraw) && !outputs.contains(&surface.output) {
                outputs.push(surface.output);
            }
        }
        outputs
    }

    pub fn request_redraw(&mut self, entity: Entity) {
        if let Some(surface) = self.surfaces.get_mut(&entity) {
            surface.pending_redraw = true;
        }
    }

    pub fn queue_events_for(
        &mut self,
        output: Entity,
        kind: SurfaceKind,
        events: impl IntoIterator<Item = egui::Event>,
        input: InputKind,
    ) -> bool {
        let Some(entity) = self.surface_by_kind.get(&(output, kind)).copied() else {
            return false;
        };
        self.queue_events(entity, events, input)
    }

    pub fn last_input(&self, output: Entity) -> InputKind {
        self.surface_for(output, SurfaceKind::TopBar)
            .map_or(InputKind::Touch, SurfaceRuntime::last_input)
    }

    pub fn widget_at(&self, entity: Entity, x: f64, y: f64) -> Option<UiAction> {
        let surface = self.surfaces.get(&entity)?;
        if !surface.contains(x, y) {
            return None;
        }
        let point = surface.local(x, y);
        surface
            .rendered
            .widgets
            .iter()
            .rev()
            .find_map(|widget| widget.rect.contains(point).then(|| widget.action.clone()))
    }

    pub fn widget_at_kind(
        &self,
        output: Entity,
        kind: SurfaceKind,
        x: f64,
        y: f64,
    ) -> Option<UiAction> {
        let runtime = self.surface_for(output, kind)?;
        self.widget_at(runtime.entity, x, y)
    }

    pub fn contains_surface(&self, entity: Entity, x: f64, y: f64) -> bool {
        self.surfaces
            .get(&entity)
            .is_some_and(|surface| surface.contains(x, y))
    }

    pub fn contains(&self, output: Entity, x: f64, y: f64) -> bool {
        self.top_bar(output)
            .is_some_and(|surface| surface.contains(x, y))
    }

    /// Topmost compositor-drawn surface (egui block) at a screen point.
    pub fn surface_at(&self, output: Entity, x: f64, y: f64) -> Option<Entity> {
        let mut found: Option<(u8, Entity)> = None;
        for surface in self
            .surfaces
            .values()
            .filter(|surface| surface.output == output && surface.contains(x, y))
        {
            let priority = match surface.key.kind {
                SurfaceKind::Menu(_) => 3,
                SurfaceKind::ControlCenter
                | SurfaceKind::NotificationCenter
                | SurfaceKind::Launchpad
                | SurfaceKind::WindowList => 2,
                SurfaceKind::Switcher => 4,
                SurfaceKind::Banner => 5,
                SurfaceKind::PowerDialog => 6,
                SurfaceKind::Osd => 4,
                SurfaceKind::TitleBar(_) => 0,
                SurfaceKind::Osk => 7,
                SurfaceKind::TopBar => 1,
            };
            if found.is_none_or(|(best, _)| priority > best) {
                found = Some((priority, surface.entity));
            }
        }
        found.map(|(_, entity)| entity)
    }

    pub fn widget_action_at(&self, output: Entity, x: f64, y: f64) -> Option<UiAction> {
        let surface = self.surface_at(output, x, y)?;
        self.widget_at(surface, x, y)
    }

    pub fn contains_control_center(&self, output: Entity, x: f64, y: f64) -> bool {
        self.control_center(output)
            .is_some_and(|surface| surface.contains(x, y))
    }

    pub fn contains_kind(&self, output: Entity, kind: SurfaceKind, x: f64, y: f64) -> bool {
        self.surface_for(output, kind)
            .is_some_and(|surface| surface.contains(x, y))
    }

    pub fn rect(&self, output: Entity) -> Option<Rect> {
        self.surface_for(output, SurfaceKind::TopBar)
            .map(|surface| surface.rect)
    }

    pub fn push_action(&mut self, output: Entity, action: UiAction) {
        self.pending_actions.push((output, action));
    }

    pub fn take_actions(&mut self) -> Vec<(Entity, UiAction)> {
        std::mem::take(&mut self.pending_actions)
    }

    pub fn remove_output(&mut self, output: Entity) {
        self.outputs.remove(&output);
        self.surfaces.retain(|_, surface| surface.output != output);
        self.surface_by_kind
            .retain(|(surface_output, _), _| *surface_output != output);
    }

    pub fn widgets(&self) -> impl Iterator<Item = (SurfaceKind, &nekoland_ui::Widget)> {
        self.surfaces.values().flat_map(|surface| {
            surface
                .rendered
                .widgets
                .iter()
                .map(|widget| (surface.key.kind, widget))
        })
    }

    pub fn widget_count(&self) -> usize {
        self.surfaces
            .values()
            .map(|surface| surface.rendered.widgets.len())
            .sum()
    }

    pub fn paint_stats(&self) -> Vec<(Entity, SurfaceKind, u64, u64, u64, u64)> {
        self.surfaces
            .values()
            .map(|surface| {
                (
                    surface.output,
                    surface.key.kind,
                    surface.rendered.repaints,
                    surface.rendered.paint_us_total,
                    surface.rendered.paint_us_max,
                    surface.rendered.last_repaint_iteration,
                )
            })
            .collect()
    }

    pub fn surface_stats(&self) -> Vec<(Entity, Entity, SurfaceKind, Rect)> {
        self.surfaces
            .values()
            .map(|surface| {
                (
                    surface.entity,
                    surface.output,
                    surface.key.kind,
                    surface.rect,
                )
            })
            .collect()
    }

    pub fn top_bar_rects(&self) -> Vec<(Entity, Rect)> {
        self.surfaces
            .values()
            .filter(|surface| surface.key.kind == SurfaceKind::TopBar)
            .map(|surface| (surface.output, surface.rect))
            .collect()
    }

    pub fn top_bar_pixels(&self) -> Vec<(Entity, (u32, u32))> {
        self.surfaces
            .values()
            .filter(|surface| surface.key.kind == SurfaceKind::TopBar)
            .map(|surface| (surface.output, surface.rendered.physical_size))
            .collect()
    }

    pub fn top_bar_texture_sizes(&self) -> Vec<(Entity, (u32, u32))> {
        self.surfaces
            .values()
            .filter(|surface| surface.key.kind == SurfaceKind::TopBar)
            .map(|surface| (surface.output, surface.rendered.texture_size))
            .collect()
    }

    pub fn retain_menu_widgets(
        &mut self,
        output: Entity,
        active: Option<nekoland_shell::ui::TopBarMenuKind>,
    ) {
        for surface in self.surfaces.values_mut() {
            if surface.output != output {
                continue;
            }
            if let SurfaceKind::Menu(kind) = surface.key.kind
                && Some(kind) != active
            {
                surface.rendered.widgets.clear();
                surface.rendered.view_hash = None;
                surface.rendered.dirty = true;
            }
        }
    }

    pub fn set_fonts(&mut self, fonts: nekoland_ui::FontSet) {
        self.fonts = fonts.clone();
        self.fonts_loaded = true;
        for output in self.outputs.values_mut() {
            output.set_fonts(fonts.clone());
        }
        for surface in self.surfaces.values_mut() {
            surface.rendered.dirty = true;
        }
    }

    pub fn app_display_name(&mut self, app_id: &str, fallback: &str) -> String {
        if app_id.is_empty() {
            return fallback.to_owned();
        }
        if let Some(name) = self.app_names.get(app_id) {
            return name.clone();
        }
        let name = desktop_name(app_id).unwrap_or_else(|| {
            if fallback.is_empty() {
                app_id.to_owned()
            } else {
                fallback.to_owned()
            }
        });
        self.app_names.insert(app_id.to_owned(), name.clone());
        name
    }
}

fn desktop_name(app_id: &str) -> Option<String> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(std::path::PathBuf::from(home).join(".local/share/applications"));
    }
    if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS") {
        roots.extend(std::env::split_paths(&dirs).map(|path| path.join("applications")));
    } else {
        roots.push(std::path::PathBuf::from("/usr/local/share/applications"));
        roots.push(std::path::PathBuf::from("/usr/share/applications"));
    }
    for root in roots {
        let path = root.join(format!("{app_id}.desktop"));
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Some(name) = text.lines().find_map(|line| {
            line.strip_prefix("Name=")
                .map(str::trim)
                .filter(|name| !name.is_empty())
        }) {
            return Some(name.to_owned());
        }
    }
    None
}

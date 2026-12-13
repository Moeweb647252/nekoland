//! Runtime scheduling for compositor-drawn UI surfaces (07 §2.1).

use std::collections::HashMap;
use std::time::Duration;

use bevy_ecs::prelude::Entity;
use nekoland_shell::{
    UiAction,
    geometry::Rect,
    gesture::TouchSlot,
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

/// Stable per-window/surface element slots. Sharing one texture across several
/// windows must not share one `ElementId`, or moving one instance drags damage
/// for all of them (13 R-PERF-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstanceSlot {
    Grip,
    TitleBarIcon,
    SwitcherIcon,
    LaunchpadIcon(u64),
}

#[derive(Clone)]
pub struct UiTouch {
    pub entity: Entity,
    pub output: Entity,
    pub action: UiAction,
    pub kind: nekoland_shell::ui::HitKind,
    pub slider_track: Option<Rect>,
    pub start: nekoland_shell::geometry::Point,
    pub last: nekoland_shell::geometry::Point,
    pub start_time: Duration,
    pub valid: bool,
    pub popup: bool,
}

pub struct RenderedSurface {
    pub dirty: bool,
    pub view_hash: Option<u64>,
    /// Scale used by the last painted view. A changed scale can reuse the
    /// same view hash and only re-compose, but only if the caller keeps
    /// scale out of the view content (13 R-PERF-10).
    pub view_scale: Option<u64>,
    /// Fingerprint of the recently painted tessellated output. When the
    /// next frame's primitives and texture deltas are identical, the GPU
    /// paint and the `ElementId` change are skipped (13 R-PERF-4).
    pub paint_hash: Option<u64>,
    pub widgets: Vec<nekoland_ui::Widget>,
    pub slots: Vec<nekoland_ui::SwitcherSlot>,
    pub repaints: u64,
    pub paint_us_total: u64,
    pub paint_us_max: u64,
    pub last_repaint_iteration: u64,
    pub physical_size: (u32, u32),
    pub texture_size: (u32, u32),
}

pub struct SurfaceStats {
    pub entity: Entity,
    pub output: Entity,
    pub kind: SurfaceKind,
    pub rect: Rect,
    pub pixels: (u32, u32),
}

pub fn surface_tracks_hover(kind: SurfaceKind) -> bool {
    matches!(
        kind,
        SurfaceKind::TopBar
            | SurfaceKind::TitleBar(_)
            | SurfaceKind::Menu(_)
            | SurfaceKind::Banner
            | SurfaceKind::WindowList
    )
}

impl Default for RenderedSurface {
    fn default() -> Self {
        Self {
            dirty: true,
            view_hash: None,
            view_scale: None,
            paint_hash: None,
            widgets: Vec::new(),
            slots: Vec::new(),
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
    /// True for blocks that paint a hover state (top bar, title bar, menu,
    /// window list). Other blocks ignore `PointerMoved` when nothing is pressed.
    pub tracks_hover: bool,
    pub pointer_pressed: bool,
    events: Vec<egui::Event>,
    last_input: InputKind,
    pub launchpad_drag: nekoland_ui::LaunchpadDrag,
}

impl SurfaceRuntime {
    pub fn texture(&self) -> Option<&GlesTexture> {
        self.texture.texture()
    }

    pub fn contains(&self, composite: nekoland_shell::ui::UiComposite, x: f64, y: f64) -> bool {
        let rect = self
            .hit_rect
            .map(|rect| nekoland_shell::ui::UiSurface::composited_rect(rect, composite))
            .unwrap_or_else(|| {
                nekoland_shell::ui::UiSurface::composited_rect(self.rect, composite)
            });
        x >= rect.x && y >= rect.y && x < rect.x + rect.width && y < rect.y + rect.height
    }

    pub fn local(&self, composite: nekoland_shell::ui::UiComposite, x: f64, y: f64) -> egui::Pos2 {
        let local = nekoland_shell::ui::UiSurface::composited_local(
            self.rect,
            nekoland_shell::geometry::Point::new(x, y),
            composite,
        );
        egui::pos2(local.x as f32, local.y as f32)
    }

    pub fn has_input(&self) -> bool {
        !self.events.is_empty()
    }

    pub fn set_tracks_hover(&mut self, tracks_hover: bool) {
        self.tracks_hover = tracks_hover;
    }

    pub fn events_mut(&mut self) -> &mut Vec<egui::Event> {
        &mut self.events
    }

    pub fn launchpad_drag(&mut self) -> &mut nekoland_ui::LaunchpadDrag {
        &mut self.launchpad_drag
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

    /// Record a `paint_surface` result: `Some(us)` means the FBO was painted,
    /// `None` means the exact same primitives were already there.
    pub fn record_paint_result(&mut self, elapsed_us: Option<u64>, iteration: u64) {
        if let Some(elapsed_us) = elapsed_us {
            self.record_paint(elapsed_us, iteration);
        }
    }
}

/// Exact fingerprint of a tessellated egui frame. It hashes the generated
/// vertex/index data and texture bindings rather than higher-level `Shape`
/// values, so a hit proves the raster result is byte-identical (13 R-PERF-4).
fn paint_fingerprint(
    primitives: &[egui::ClippedPrimitive],
    _textures: &egui::TexturesDelta,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    primitives.len().hash(&mut hasher);
    for primitive in primitives {
        let (min_x, min_y, max_x, max_y) = (
            primitive.clip_rect.min.x,
            primitive.clip_rect.min.y,
            primitive.clip_rect.max.x,
            primitive.clip_rect.max.y,
        );
        min_x.to_bits().hash(&mut hasher);
        min_y.to_bits().hash(&mut hasher);
        max_x.to_bits().hash(&mut hasher);
        max_y.to_bits().hash(&mut hasher);
        match &primitive.primitive {
            egui::epaint::Primitive::Mesh(mesh) => {
                mesh.indices.hash(&mut hasher);
                for vertex in &mesh.vertices {
                    vertex.pos.x.to_bits().hash(&mut hasher);
                    vertex.pos.y.to_bits().hash(&mut hasher);
                    vertex.uv.x.to_bits().hash(&mut hasher);
                    vertex.uv.y.to_bits().hash(&mut hasher);
                    (
                        vertex.color.r(),
                        vertex.color.g(),
                        vertex.color.b(),
                        vertex.color.a(),
                    )
                        .hash(&mut hasher);
                }
                match mesh.texture_id {
                    egui::TextureId::Managed(id) => {
                        0u8.hash(&mut hasher);
                        id.hash(&mut hasher);
                    }
                    egui::TextureId::User(id) => {
                        1u8.hash(&mut hasher);
                        id.hash(&mut hasher);
                    }
                }
            }
            // Raw callbacks do their own drawing; a std hasher cannot
            // introspect them, so always treat a callback frame as unique.
            egui::epaint::Primitive::Callback(_) => return u64::MAX,
        }
    }
    hasher.finish()
}

pub struct UiRuntime {
    pub cache: UiRenderCache,
    pub effects: Option<crate::ui_effects::UiEffects>,
    pub snap_previews: HashMap<Entity, SnapPreviewElement>,
    pub fonts: nekoland_ui::FontSet,
    pub font_selection: nekoland_ui::FontSelection,
    pub fonts_loaded: bool,
    pub modal_dim_buffer: SolidColorBuffer,
    pub power_dim_buffer: SolidColorBuffer,
    pub lock_buffer: SolidColorBuffer,
    pub cursor_texture: Option<crate::bridge::cursor::CursorTextureCache>,
    pub cursor_theme: Option<crate::bridge::cursor::LoadedThemeCursor>,
    app_names: HashMap<String, String>,
    text_cache_limit_mb: u32,
    outputs: HashMap<Entity, OutputUi>,
    virtual_pads: HashMap<Entity, crate::virtual_pad_shader::VirtualPadOutputRenderState>,
    surfaces: HashMap<Entity, SurfaceRuntime>,
    ui_touches: HashMap<Entity, HashMap<TouchSlot, UiTouch>>,
    surface_by_kind: HashMap<(Entity, SurfaceKind), Entity>,
    instance_ids: HashMap<(Entity, InstanceSlot), ElementId>,
    pending_actions: Vec<(Entity, Entity, UiAction)>,
    cached_clock: Option<CachedClock>,
    wallpaper_color_cache: Option<(String, Color32F)>,
}

struct CachedClock {
    minute: i64,
    format: String,
    text: String,
}

pub struct SnapPreviewElement {
    pub area: smithay::utils::Rectangle<i32, smithay::utils::Logical>,
    pub location: smithay::utils::Point<i32, smithay::utils::Physical>,
    pub inset: (f64, f64, f64, f64),
    pub accent: [u8; 3],
    pub element: smithay::backend::renderer::gles::element::PixelShaderElement,
}

impl Default for UiRuntime {
    fn default() -> Self {
        Self {
            cache: UiRenderCache::default(),
            effects: None,
            snap_previews: HashMap::new(),
            fonts: nekoland_ui::FontSet::default(),
            font_selection: nekoland_ui::FontSelection::default(),
            fonts_loaded: false,
            modal_dim_buffer: SolidColorBuffer::new((1, 1), Color32F::new(0.0, 0.0, 0.0, 0.4)),
            power_dim_buffer: SolidColorBuffer::new(
                (1, 1),
                Color32F::new(0.0, 0.0, 0.0, 150.0 / 255.0),
            ),
            lock_buffer: SolidColorBuffer::new((1, 1), Color32F::new(0.0, 0.0, 0.0, 1.0)),
            cursor_texture: None,
            cursor_theme: None,
            app_names: HashMap::new(),
            text_cache_limit_mb: nekoland_config::DebugConfig::default().text_cache_mb,
            outputs: HashMap::new(),
            virtual_pads: HashMap::new(),
            surfaces: HashMap::new(),
            ui_touches: HashMap::new(),
            surface_by_kind: HashMap::new(),
            instance_ids: HashMap::new(),
            pending_actions: Vec::new(),
            cached_clock: None,
            wallpaper_color_cache: None,
        }
    }
}

impl UiRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn set_icon_cache_limit_mb(&mut self, icon_limit_mb: u32) {
        self.cache.set_limit_mb(icon_limit_mb);
    }

    pub fn set_text_cache_limit_mb(&mut self, text_limit_mb: u32) {
        self.text_cache_limit_mb = text_limit_mb;
        for output in self.outputs.values_mut() {
            output.set_text_cache_limit_mb(text_limit_mb);
        }
    }

    pub fn text_cache_limit_mb(&self) -> u32 {
        self.text_cache_limit_mb
    }

    pub fn prewarm_icons(&mut self) {
        for output in self.outputs.values_mut() {
            output.prewarm_icons();
        }
    }

    pub fn ensure_surface(
        &mut self,
        world: &bevy_ecs::prelude::World,
        renderer: &mut GlesRenderer,
        output: Entity,
        kind: SurfaceKind,
    ) -> anyhow::Result<Option<Entity>> {
        if let std::collections::hash_map::Entry::Vacant(entry) = self.outputs.entry(output) {
            let painter = UiPainter::new(renderer)?;
            let mut ui = OutputUi::new(painter, self.text_cache_limit_mb);
            ui.set_fonts(self.fonts.clone());
            entry.insert(ui);
        }
        let cached = self
            .surface_by_kind
            .get(&(output, kind))
            .copied()
            .and_then(|entity| {
                world
                    .get::<UiSurface>(entity)
                    .filter(|surface| surface.output == output && surface.kind == kind)
                    .map(|surface| (entity, surface.clone()))
            });
        let values = cached.or_else(|| {
            world
                .try_query::<(Entity, &UiSurface)>()
                .and_then(|mut query| {
                    query
                        .iter(world)
                        .find(|(_, surface)| surface.output == output && surface.kind == kind)
                        .map(|(entity, surface)| (entity, surface.clone()))
                })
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
                tracks_hover: surface_tracks_hover(surface.kind),
                pointer_pressed: false,
                events: Vec::new(),
                last_input: InputKind::Touch,
                launchpad_drag: nekoland_ui::LaunchpadDrag::default(),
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
        let UiRuntime {
            surfaces,
            ui_touches,
            surface_by_kind,
            instance_ids,
            outputs,
            ..
        } = self;
        surfaces.retain(|entity, surface| {
            let keep = world.get::<UiSurface>(*entity).is_some();
            if !keep
                && let SurfaceKind::TitleBar(window) = surface.key.kind
                && let Some(output_ui) = outputs.get_mut(&surface.output)
            {
                output_ui.release_title_bar(window);
            }
            keep
        });
        instance_ids.retain(|(entity, _), _| {
            world.get::<UiSurface>(*entity).is_some()
                || world
                    .get::<nekoland_shell::components::OnOutput>(*entity)
                    .is_some()
        });
        ui_touches.retain(|entity, _| surfaces.contains_key(entity));
        surface_by_kind.retain(|_, entity| surfaces.contains_key(entity));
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

    pub fn insert_output_ui(&mut self, output: Entity, ui: OutputUi) {
        self.outputs.insert(output, ui);
    }

    pub fn virtual_pad(
        &self,
        output: Entity,
    ) -> Option<&crate::virtual_pad_shader::VirtualPadOutputRenderState> {
        self.virtual_pads.get(&output)
    }

    pub fn virtual_pad_mut(
        &mut self,
        output: Entity,
    ) -> &mut crate::virtual_pad_shader::VirtualPadOutputRenderState {
        self.virtual_pads.entry(output).or_default()
    }

    pub fn take_virtual_pad(
        &mut self,
        output: Entity,
    ) -> Option<crate::virtual_pad_shader::VirtualPadOutputRenderState> {
        self.virtual_pads.remove(&output)
    }

    pub fn put_virtual_pad(
        &mut self,
        output: Entity,
        state: crate::virtual_pad_shader::VirtualPadOutputRenderState,
    ) {
        self.virtual_pads.insert(output, state);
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
    ) -> anyhow::Result<Option<u64>> {
        let output = self
            .surfaces
            .get(&entity)
            .map(|surface| surface.output)
            .ok_or_else(|| anyhow::anyhow!("unknown UI surface"))?;
        let paint_hash = paint_fingerprint(primitives, textures);
        if textures.is_empty()
            && self.surfaces.get(&entity).is_some_and(|surface| {
                surface.texture.texture().is_some()
                    && surface.rendered.physical_size == size
                    && surface.rendered.paint_hash == Some(paint_hash)
            })
        {
            return Ok(None);
        }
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
        surface.rendered.paint_hash = Some(paint_hash);
        Ok(Some(
            start.elapsed().as_micros().min(u64::MAX as u128) as u64
        ))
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
        let events: Vec<egui::Event> = events.into_iter().collect();
        let only_pointer_moved = !surface.tracks_hover
            && !surface.pointer_pressed
            && !events.is_empty()
            && events
                .iter()
                .all(|event| matches!(event, egui::Event::PointerMoved(_)));
        if only_pointer_moved {
            return false;
        }
        let mut any = false;
        for event in events {
            if let egui::Event::PointerButton { pressed, .. } = event {
                surface.pointer_pressed = pressed;
            }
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

    pub(crate) fn needs_frame(&self, world: &bevy_ecs::prelude::World, output: Entity) -> bool {
        self.surfaces.values().any(|surface| {
            surface.output == output
                && (surface.pending_redraw
                    || world
                        .get::<nekoland_shell::ui::UiTransition>(surface.entity)
                        .is_some_and(|transition| transition.driver.is_animating()))
        })
    }

    pub fn request_redraw(&mut self, entity: Entity) {
        if let Some(surface) = self.surfaces.get_mut(&entity) {
            surface.pending_redraw = true;
        }
    }

    /// Stable `ElementId` for one instance of a shared texture, created on
    /// first use and reused for the lifetime of the entity.
    pub fn instance_element_id(&mut self, entity: Entity, slot: InstanceSlot) -> ElementId {
        self.instance_ids
            .entry((entity, slot))
            .or_insert_with(ElementId::new)
            .clone()
    }

    /// Zero-delay egui repaints are animation frames: rerun egui next round.
    /// Finite delays already re-enter through the `UiRepaint` timer.
    pub fn request_animation_redraw(&mut self, entity: Entity) {
        if let Some(surface) = self.surfaces.get_mut(&entity) {
            surface.rendered.dirty = true;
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

    pub fn last_input_of(&self, surface: Entity, output: Entity) -> InputKind {
        self.surfaces
            .get(&surface)
            .map_or_else(|| self.last_input(output), SurfaceRuntime::last_input)
    }

    pub fn contains_surface(
        &self,
        world: &bevy_ecs::prelude::World,
        entity: Entity,
        x: f64,
        y: f64,
    ) -> bool {
        let composite = nekoland_shell::ui::UiComposite::of(world, entity);
        self.surfaces
            .get(&entity)
            .is_some_and(|surface| surface.contains(composite, x, y))
    }

    pub fn contains(
        &self,
        world: &bevy_ecs::prelude::World,
        output: Entity,
        x: f64,
        y: f64,
    ) -> bool {
        self.top_bar(output).is_some_and(|surface| {
            let composite = nekoland_shell::ui::UiComposite::of(world, surface.entity);
            surface.contains(composite, x, y)
        })
    }

    /// Topmost compositor-drawn surface (egui block) at a screen point.
    pub fn surface_at(
        &self,
        world: &bevy_ecs::prelude::World,
        output: Entity,
        x: f64,
        y: f64,
    ) -> Option<Entity> {
        let mut found: Option<(u8, Entity)> = None;
        let open_menu = world
            .get_resource::<nekoland_shell::ui::TopBarMenu>()
            .and_then(|menu| menu.open);
        for surface in self.surfaces.values().filter(|surface| {
            let composite = nekoland_shell::ui::UiComposite::of(world, surface.entity);
            let accepts_input = match surface.key.kind {
                SurfaceKind::Menu(kind) => open_menu == Some(kind),
                _ => true,
            };
            surface.output == output && accepts_input && surface.contains(composite, x, y)
        }) {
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

    pub fn contains_control_center(
        &self,
        world: &bevy_ecs::prelude::World,
        output: Entity,
        x: f64,
        y: f64,
    ) -> bool {
        self.control_center(output).is_some_and(|surface| {
            let composite = nekoland_shell::ui::UiComposite::of(world, surface.entity);
            surface.contains(composite, x, y)
        })
    }

    pub fn contains_kind(
        &self,
        world: &bevy_ecs::prelude::World,
        output: Entity,
        kind: SurfaceKind,
        x: f64,
        y: f64,
    ) -> bool {
        self.surface_for(output, kind).is_some_and(|surface| {
            let composite = nekoland_shell::ui::UiComposite::of(world, surface.entity);
            surface.contains(composite, x, y)
        })
    }

    pub fn rect(&self, output: Entity) -> Option<Rect> {
        self.surface_for(output, SurfaceKind::TopBar)
            .map(|surface| surface.rect)
    }

    pub fn push_action(&mut self, output: Entity, surface: Entity, action: UiAction) {
        self.pending_actions.push((output, surface, action));
    }

    pub fn begin_ui_touch(&mut self, slot: TouchSlot, touch: UiTouch) {
        self.ui_touches
            .entry(touch.entity)
            .or_default()
            .insert(slot, touch);
    }

    pub fn ui_touch(&self, slot: TouchSlot) -> Option<(Entity, UiTouch)> {
        self.ui_touches
            .iter()
            .find_map(|(entity, touches)| touches.get(&slot).map(|touch| (*entity, touch.clone())))
    }

    pub fn ui_touch_mut(&mut self, slot: TouchSlot) -> Option<(Entity, &mut UiTouch)> {
        for (entity, touches) in &mut self.ui_touches {
            if let Some(touch) = touches.get_mut(&slot) {
                return Some((*entity, touch));
            }
        }
        None
    }

    pub fn take_ui_touch(&mut self, slot: TouchSlot) -> Option<(Entity, UiTouch)> {
        let entity = self
            .ui_touches
            .iter()
            .find_map(|(entity, touches)| touches.contains_key(&slot).then_some(*entity))?;
        let touch = self.ui_touches.get_mut(&entity)?.remove(&slot);
        if self.ui_touches.get(&entity).is_some_and(HashMap::is_empty) {
            self.ui_touches.remove(&entity);
        }
        touch.map(|touch| (entity, touch))
    }

    pub fn ui_touch_entity(&self, slot: TouchSlot) -> Option<Entity> {
        self.ui_touch(slot).map(|(entity, _)| entity)
    }

    pub fn clear_ui_touches(&mut self) {
        self.ui_touches.clear();
    }

    pub fn release_pointer_buttons(&mut self) {
        for surface in self.surfaces.values_mut() {
            if surface.pointer_pressed {
                surface.pointer_pressed = false;
                surface.rendered.dirty = true;
                surface.pending_redraw = true;
                surface.events.push(egui::Event::PointerButton {
                    pos: egui::Pos2::ZERO,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                });
            }
        }
    }

    pub fn ui_touches(&self) -> impl Iterator<Item = (TouchSlot, Entity, UiTouch)> + '_ {
        self.ui_touches.iter().flat_map(|(entity, touches)| {
            touches
                .iter()
                .map(move |(slot, touch)| (*slot, *entity, touch.clone()))
        })
    }

    pub fn take_actions(&mut self) -> Vec<(Entity, Entity, UiAction)> {
        std::mem::take(&mut self.pending_actions)
    }

    pub fn prune(&mut self, world: &bevy_ecs::prelude::World) {
        let needs_prune = self
            .surfaces
            .keys()
            .any(|entity| world.get::<UiSurface>(*entity).is_none())
            || self.instance_ids.keys().any(|(entity, _)| {
                world.get::<UiSurface>(*entity).is_none()
                    && world
                        .get::<nekoland_shell::components::OnOutput>(*entity)
                        .is_none()
            });
        if needs_prune {
            self.prune_surfaces(world);
        }
    }

    pub fn remove_output(&mut self, output: Entity) {
        self.outputs.remove(&output);
        self.virtual_pads.remove(&output);
        let surfaces: Vec<Entity> = self
            .surfaces
            .values()
            .filter(|surface| surface.output == output)
            .map(|surface| surface.entity)
            .collect();
        self.ui_touches
            .retain(|entity, _| !surfaces.contains(entity));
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

    pub fn surface_stats(&self) -> Vec<SurfaceStats> {
        self.surfaces
            .values()
            .map(|surface| SurfaceStats {
                entity: surface.entity,
                output: surface.output,
                kind: surface.key.kind,
                rect: surface.rect,
                pixels: surface.rendered.physical_size,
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
                surface.rendered.view_scale = None;
                surface.rendered.dirty = true;
            }
        }
    }

    pub fn set_fonts(&mut self, fonts: nekoland_ui::FontSet) {
        if !fonts.any() {
            return;
        }
        self.fonts = fonts.clone();
        self.fonts_loaded = true;
        for output in self.outputs.values_mut() {
            output.set_fonts(fonts.clone());
        }
        for surface in self.surfaces.values_mut() {
            surface.rendered.dirty = true;
        }
        self.prewarm_icons();
    }

    pub fn app_display_name(&self, app_id: &str, fallback: &str) -> String {
        if app_id.is_empty() {
            return fallback.to_owned();
        }
        if let Some(name) = self.app_names.get(app_id) {
            return name.clone();
        }
        app_id.to_owned()
    }

    /// Format the clock only when the minute bucket or format changes
    /// (13 R-PERF-10). Manual-clock test runs use the logical clock seconds.
    pub fn clock_text(
        &mut self,
        kind: crate::cli::ClockKind,
        now: Duration,
        format: &str,
    ) -> String {
        let minute = match kind {
            crate::cli::ClockKind::Manual => i64::try_from(now.as_secs() / 60).unwrap_or(0),
            crate::cli::ClockKind::Real => jiff::Zoned::now().timestamp().as_second() / 60,
        };
        if let Some(cached) = &self.cached_clock
            && cached.minute == minute
            && cached.format == format
        {
            return cached.text.clone();
        }
        let timestamp = match kind {
            crate::cli::ClockKind::Manual => {
                jiff::Zoned::UNIX_EPOCH + jiff::SignedDuration::from_secs(minute.saturating_mul(60))
            }
            crate::cli::ClockKind::Real => crate::bridge::minute_precision(jiff::Zoned::now()),
        };
        let text = crate::bridge::format_clock(&timestamp, format);
        self.cached_clock = Some(CachedClock {
            minute,
            format: format.to_owned(),
            text: text.clone(),
        });
        text
    }

    /// Resolve the configured wallpaper color once per configuration value
    /// (13 R-PERF-10).
    pub fn wallpaper_color(&mut self, configured: &str) -> Color32F {
        let configured = configured.to_owned();
        if let Some((value, color)) = &self.wallpaper_color_cache
            && *value == configured
        {
            return *color;
        }
        let color = nekoland_ui::parse_hex_color(&configured).unwrap_or_else(|| {
            nekoland_ui::parse_hex_color("#202124").expect("valid default color")
        });
        let color32 = Color32F::new(
            color.r() as f32 / 255.0,
            color.g() as f32 / 255.0,
            color.b() as f32 / 255.0,
            1.0,
        );
        self.wallpaper_color_cache = Some((configured, color32));
        color32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_ecs::prelude::World;

    fn touch(entity: Entity, output: Entity) -> UiTouch {
        UiTouch {
            entity,
            output,
            action: UiAction::Consume,
            kind: nekoland_shell::ui::HitKind::Tap,
            slider_track: None,
            start: nekoland_shell::geometry::Point::ZERO,
            last: nekoland_shell::geometry::Point::ZERO,
            start_time: Duration::ZERO,
            valid: true,
            popup: false,
        }
    }

    #[test]
    fn ui_touches_are_scoped_to_the_surface_entity() {
        let mut world = World::new();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let output = world.spawn_empty().id();
        let mut ui = UiRuntime::default();
        ui.begin_ui_touch(TouchSlot(1), touch(first, output));
        ui.begin_ui_touch(TouchSlot(2), touch(second, output));

        assert_eq!(ui.ui_touch_entity(TouchSlot(1)), Some(first));
        assert_eq!(ui.ui_touch_entity(TouchSlot(2)), Some(second));
        assert_eq!(
            ui.take_ui_touch(TouchSlot(1)).map(|(entity, _)| entity),
            Some(first)
        );
        assert_eq!(ui.ui_touch_entity(TouchSlot(1)), None);
        assert_eq!(ui.ui_touch_entity(TouchSlot(2)), Some(second));

        ui.clear_ui_touches();
        assert_eq!(ui.ui_touch_entity(TouchSlot(2)), None);
    }

    #[test]
    fn instance_element_ids_are_stable_per_window_and_slot() {
        let mut ui = UiRuntime::default();
        let mut world = World::new();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let grip = ui.instance_element_id(first, InstanceSlot::Grip);
        assert_eq!(grip, ui.instance_element_id(first, InstanceSlot::Grip));
        assert_ne!(
            grip,
            ui.instance_element_id(second, InstanceSlot::Grip),
            "two windows must not share one grip ElementId"
        );
        assert_ne!(
            grip,
            ui.instance_element_id(first, InstanceSlot::TitleBarIcon),
            "the same window's icon and grip are distinct elements"
        );
    }

    #[test]
    fn app_display_name_falls_back_to_app_id_not_the_window_title() {
        let ui = UiRuntime::default();
        assert_eq!(
            ui.app_display_name("org.example.tool", "Tool — a document"),
            "org.example.tool"
        );
        assert_eq!(
            ui.app_display_name("", "Tool — a document"),
            "Tool — a document"
        );
    }

    #[test]
    fn cached_clock_only_reformats_when_the_minute_or_format_changes() {
        let mut ui = UiRuntime::default();
        let format = "%-m月%-d日 %A %H:%M";
        let first = ui.clock_text(
            crate::cli::ClockKind::Manual,
            Duration::from_secs(12 * 60),
            format,
        );
        let same_minute = ui.clock_text(
            crate::cli::ClockKind::Manual,
            Duration::from_secs(12 * 60 + 59),
            format,
        );
        assert_eq!(same_minute, first);
        let next_minute = ui.clock_text(
            crate::cli::ClockKind::Manual,
            Duration::from_secs(13 * 60),
            format,
        );
        assert_ne!(next_minute, first);
        assert_eq!(
            ui.clock_text(
                crate::cli::ClockKind::Manual,
                Duration::from_secs(13 * 60),
                "%H:%M",
            ),
            crate::bridge::format_clock(
                &(jiff::Zoned::UNIX_EPOCH + jiff::SignedDuration::from_secs(13 * 60)),
                "%H:%M",
            )
        );
    }

    #[test]
    fn prune_keeps_live_surfaces_and_drops_dead_entities() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let live = world
            .spawn(UiSurface {
                output,
                kind: SurfaceKind::TopBar,
                rect: Rect::default(),
                density: Density::Compact,
                opened_by: InputKind::Pointer,
            })
            .id();
        let dead = world.spawn_empty().id();
        let mut ui = UiRuntime::default();
        ui.surfaces.insert(
            live,
            SurfaceRuntime {
                entity: live,
                output,
                key: SurfaceKey {
                    output,
                    kind: SurfaceKind::TopBar,
                },
                texture: Default::default(),
                rendered: Default::default(),
                pending_redraw: false,
                element_id: ElementId::new(),
                rect: Rect::default(),
                hit_rect: None,
                density: Density::Compact,
                opened_by: InputKind::Pointer,
                tracks_hover: true,
                pointer_pressed: false,
                events: Vec::new(),
                last_input: InputKind::Pointer,
                launchpad_drag: nekoland_ui::LaunchpadDrag::default(),
            },
        );
        ui.surfaces.insert(
            dead,
            SurfaceRuntime {
                entity: dead,
                output,
                key: SurfaceKey {
                    output,
                    kind: SurfaceKind::Banner,
                },
                texture: Default::default(),
                rendered: Default::default(),
                pending_redraw: false,
                element_id: ElementId::new(),
                rect: Rect::default(),
                hit_rect: None,
                density: Density::Compact,
                opened_by: InputKind::Pointer,
                tracks_hover: false,
                pointer_pressed: false,
                events: Vec::new(),
                last_input: InputKind::Pointer,
                launchpad_drag: nekoland_ui::LaunchpadDrag::default(),
            },
        );
        ui.prune(&world);
        assert!(ui.surface(live).is_some());
        assert!(ui.surface(dead).is_none());
    }

    #[test]
    fn an_opening_action_uses_the_surface_input_not_the_top_bar() {
        let mut world = World::new();
        let output = world.spawn_empty().id();
        let top_bar = world.spawn_empty().id();
        let window_list = world.spawn_empty().id();
        let mut ui = UiRuntime::default();
        ui.surfaces.insert(
            top_bar,
            SurfaceRuntime {
                entity: top_bar,
                output,
                key: SurfaceKey {
                    output,
                    kind: SurfaceKind::TopBar,
                },
                texture: Default::default(),
                rendered: Default::default(),
                pending_redraw: false,
                element_id: ElementId::new(),
                rect: Rect::default(),
                hit_rect: None,
                density: Density::Comfortable,
                opened_by: InputKind::Touch,
                tracks_hover: true,
                pointer_pressed: false,
                events: Vec::new(),
                last_input: InputKind::Pointer,
                launchpad_drag: nekoland_ui::LaunchpadDrag::default(),
            },
        );
        ui.surfaces.insert(
            window_list,
            SurfaceRuntime {
                entity: window_list,
                output,
                key: SurfaceKey {
                    output,
                    kind: SurfaceKind::WindowList,
                },
                texture: Default::default(),
                rendered: Default::default(),
                pending_redraw: false,
                element_id: ElementId::new(),
                rect: Rect::default(),
                hit_rect: None,
                density: Density::Comfortable,
                opened_by: InputKind::Pointer,
                tracks_hover: false,
                pointer_pressed: false,
                events: Vec::new(),
                last_input: InputKind::Touch,
                launchpad_drag: nekoland_ui::LaunchpadDrag::default(),
            },
        );
        assert_eq!(ui.last_input_of(top_bar, output), InputKind::Pointer);
        assert_eq!(ui.last_input_of(window_list, output), InputKind::Touch);
    }

    #[test]
    fn an_empty_font_set_does_not_mark_fonts_as_loaded() {
        let mut ui = UiRuntime::default();
        ui.set_fonts(nekoland_ui::FontSet::default());
        assert!(!ui.fonts_loaded);
        assert!(!ui.fonts.any());
    }
}

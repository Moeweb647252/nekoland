use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::prelude::*;

use crate::{
    geometry::{Point, Rect, Scale120, Size},
    stage::Stage,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerLevel {
    #[default]
    Background,
    Bottom,
    Top,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardInteractivity {
    #[default]
    None,
    Exclusive,
    OnDemand,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct LayerInfo {
    pub namespace: String,
    pub level: LayerLevel,
    pub keyboard: KeyboardInteractivity,
}

/// Opaque smithay handle stored by the runtime. The shell only needs its
/// identity and never inspects it, which keeps R-CRATE-1 intact.
#[derive(Component, Debug, Clone, PartialEq, Eq, Default)]
pub struct RuntimeHandle(pub u64);

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    pub name: String,
    pub make: String,
    pub model: String,
    pub size_mm: (u32, u32),
    pub internal: bool,
}

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActiveOutput(pub Option<Entity>);

impl ActiveOutput {
    pub fn entity(self) -> Option<Entity> {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TouchMode {
    #[default]
    Mixed,
    Touchpad,
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct InputDevices {
    pub touchscreens: BTreeMap<String, Entity>,
    pub keyboards: BTreeSet<String>,
    pub pointer: bool,
    pub tablet_tools: BTreeSet<String>,
    pub tablet_mode: bool,
    pub lid_closed: bool,
    pub touch_mode: TouchMode,
}

impl InputDevices {
    pub fn has_touchscreen(&self) -> bool {
        !self.touchscreens.is_empty()
    }

    pub fn has_physical_keyboard(&self) -> bool {
        !self.keyboards.is_empty()
    }
}

#[derive(Component, Debug, Clone, PartialEq)]
pub struct OutputMode {
    pub size_px: Size,
    pub refresh_mhz: u32,
    pub scale: Scale120,
    pub transform: nekoland_config::Transform,
}

impl OutputMode {
    pub fn transformed_size_px(&self) -> crate::geometry::Size {
        self.transformed_size_for(self.transform)
    }

    pub fn transformed_size_for(
        &self,
        transform: nekoland_config::Transform,
    ) -> crate::geometry::Size {
        match transform {
            nekoland_config::Transform::Normal
            | nekoland_config::Transform::Rotate180
            | nekoland_config::Transform::Flipped
            | nekoland_config::Transform::Flipped180 => self.size_px,
            nekoland_config::Transform::Rotate90
            | nekoland_config::Transform::Rotate270
            | nekoland_config::Transform::Flipped90
            | nekoland_config::Transform::Flipped270 => {
                crate::geometry::Size::new(self.size_px.height, self.size_px.width)
            }
        }
    }

    pub fn logical_size(&self) -> crate::geometry::Size {
        self.logical_size_for(self.transform)
    }

    pub fn logical_size_for(&self, transform: nekoland_config::Transform) -> crate::geometry::Size {
        let scale = self.scale.to_f64();
        let size = self.transformed_size_for(transform);
        crate::geometry::Size::new(size.width / scale, size.height / scale)
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct OutputPosition(pub Point);

#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct CanvasViewport {
    pub x: f64,
    pub y: f64,
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct WorkArea(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ExclusiveZones(pub Rect);

#[derive(Component, Debug, Clone, PartialEq)]
pub struct OutputStage(pub Stage);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerLevel {
    On,
    Dimmed,
    Off,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputPower(pub PowerLevel);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Window;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[component(summary_tick)]
pub struct Unmapped;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommitCount(pub u64);

#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct AppInfo {
    pub app_id: String,
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
#[component(summary_tick)]
pub struct SizeHints {
    pub min: Size,
    pub max: Size,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[component(summary_tick)]
pub struct OnOutput(pub Entity);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct ClientSize(pub Size);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct TargetRect(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct LayoutRect(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct ThumbnailRect(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct ThumbnailFrom(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct CanvasRect(pub Rect);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FloatingWindow;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
#[component(summary_tick)]
pub struct Stacking(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TiledEdges {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl TiledEdges {
    pub fn any(self) -> bool {
        self.top || self.bottom || self.left || self.right
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[component(summary_tick)]
pub struct TargetStates {
    pub activated: bool,
    pub fullscreen: bool,
    pub maximized: bool,
    pub tiled: TiledEdges,
    pub suspended: bool,
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LastConfigured {
    pub size: Size,
    pub states: TargetStates,
    pub decoration: Decoration,
    pub bounds: Size,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConfigurePending;

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct Visual {
    pub offset: Point,
    pub scale: f64,
    pub alpha: f64,
    pub corner_radius: f64,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
#[component(summary_tick)]
pub struct UiOffset(pub Point);

impl UiOffset {
    pub const ZERO: Self = Self(Point::ZERO);
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct UiOpacity(pub f32);

impl Default for UiOpacity {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[component(summary_tick)]
pub struct UiScale(pub f32);

impl Default for UiScale {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct SnapPreview {
    pub window: Entity,
    pub left: bool,
    pub maximized: bool,
}

impl Default for Visual {
    fn default() -> Self {
        Self {
            offset: Point::ZERO,
            scale: 1.0,
            alpha: 1.0,
            corner_radius: 0.0,
        }
    }
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[component(summary_tick)]
pub struct WantsFullscreen(pub bool);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WantsDecoration {
    #[default]
    NoObject,
    NoPreference,
    Client,
    Server,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[component(summary_tick)]
pub enum Decoration {
    #[default]
    Client,
    Server,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivationToken(pub u64);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[component(summary_tick)]
pub struct ParentWindow(pub Entity);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParentChange {
    #[default]
    Keep,
    Clear,
    Set(Entity),
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modal;

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rotation {
    pub auto: bool,
    pub locked: bool,
    pub sensor: Option<nekoland_config::Transform>,
    pub target: Option<nekoland_config::Transform>,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct WindowListState {
    pub open: bool,
    pub progress: f64,
    pub motion: crate::animation::ProgressSpring,
    pub opened_by: crate::ui::InputKind,
}

impl Default for WindowListState {
    fn default() -> Self {
        Self {
            open: false,
            progress: 0.0,
            motion: crate::animation::ProgressSpring::default(),
            opened_by: crate::ui::InputKind::Touch,
        }
    }
}

impl WindowListState {
    pub fn set_progress(&mut self, progress: f64) {
        self.open = progress >= 0.5;
        self.progress = progress.clamp(0.0, 1.0);
        self.motion.track(self.progress);
    }

    pub fn snap_progress(&mut self, progress: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.open = progress >= 0.5;
        self.motion.snap(self.progress);
    }

    pub fn release_progress(&mut self, progress: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.open = progress >= 0.5;
        self.motion
            .release(self.progress, crate::animation::SpringConfig::default());
    }

    pub fn release_progress_with_velocity(&mut self, progress: f64, velocity: f64) {
        self.progress = progress.clamp(0.0, 1.0);
        self.open = progress >= 0.5;
        self.motion.release_with_velocity(
            self.progress,
            crate::animation::SpringConfig::default(),
            velocity,
        );
    }
}

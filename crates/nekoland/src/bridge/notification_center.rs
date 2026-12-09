use super::*;
use nekoland_ui::NotificationCenterState;
use std::hash::{Hash, Hasher};

pub(super) struct NotificationCenterFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct NotificationCenterInput {
    view: NotificationCenterState,
    hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_notification_center(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<NotificationCenterFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let panel_visible = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    if !panel_visible {
        return None;
    }
    let panel = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .cloned()
        .unwrap_or_default();
    let density = notification_center_density(state, output, panel.opened_by);
    let hash = notification_center_hash(state, output, display_size, density, &panel, scale);
    let entity = {
        let Nekoland {
            shell,
            backend,
            runtime,
            ..
        } = state;
        match runtime.ui.ensure_surface(
            shell.world(),
            backend.renderer(),
            output,
            nekoland_shell::ui::SurfaceKind::NotificationCenter,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize notification center");
                return None;
            }
        }
    };
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    let input = if needs_ui {
        let ui = state
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.ui.clone())
            .unwrap_or_default();
        let view = notification_center_view(state, output, display_size, density, &panel);
        let theme = nekoland_ui::Theme::resolve_ui(
            &ui,
            nekoland_ui::parse_hex_color(&ui.wallpaper_color)
                .is_none_or(nekoland_ui::is_dark_color),
        );
        Some(NotificationCenterInput {
            view,
            hash,
            density,
            scale,
            theme,
        })
    } else {
        None
    };
    if let Some(input) = &input {
        refresh_notification_center(state, output, entity, input);
    }
    notification_center_elements(state, entity, display_size, scale)
}

fn notification_center_density(
    state: &Nekoland,
    output: Entity,
    opened_by: nekoland_shell::ui::InputKind,
) -> nekoland_shell::ui::Density {
    let world = state.shell.world();
    let size = world
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.size)
        .unwrap_or_default();
    let touchscreen = world.get_resource::<InputDevices>().is_some_and(|devices| {
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output)
    });
    nekoland_shell::ui::Density::resolve_popup_size(
        size,
        opened_by == nekoland_shell::ui::InputKind::Touch && touchscreen,
    )
}

fn notification_center_hash(
    state: &Nekoland,
    output: Entity,
    display_size: ShellSize,
    density: nekoland_shell::ui::Density,
    panel: &nekoland_shell::system::NotificationPanel,
    scale: f64,
) -> u64 {
    let world = state.shell.world();
    let ui = world
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| &config.0.ui);
    let default_ui;
    let ui = if let Some(ui) = ui {
        ui
    } else {
        default_ui = nekoland_shell::config::UiConfig::default();
        &default_ui
    };
    let notifications = world.get_resource::<nekoland_shell::system::NotificationCenter>();
    let system = world.get_resource::<nekoland_shell::system::SystemStatus>();
    let width =
        nekoland_ui::NOTIFICATION_CENTER_WIDTH.min((display_size.width - 16.0).max(1.0) as f32);
    let bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(density).bar_height as f64);
    let height = nekoland_shell::ui::notification_center_surface_height(
        display_size.height,
        bar_height,
        density,
    ) as f32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (width as f64).to_bits().hash(&mut hasher);
    (height as f64).to_bits().hash(&mut hasher);
    density.hash(&mut hasher);
    notifications.map(|items| &items.items).hash(&mut hasher);
    system
        .is_some_and(|system| system.do_not_disturb)
        .hash(&mut hasher);
    panel.calendar_month_offset.hash(&mut hasher);
    panel.expanded_app.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    ui.theme.hash(&mut hasher);
    ui.size.hash(&mut hasher);
    ui.accent.hash(&mut hasher);
    ui.wallpaper_color.hash(&mut hasher);
    hasher.finish()
}

fn notification_center_view(
    state: &Nekoland,
    output: Entity,
    display_size: ShellSize,
    density: nekoland_shell::ui::Density,
    panel: &nekoland_shell::system::NotificationPanel,
) -> NotificationCenterState {
    let notifications = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationCenter>()
        .cloned()
        .unwrap_or_default();
    let system = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .cloned()
        .unwrap_or_default();
    let width =
        nekoland_ui::NOTIFICATION_CENTER_WIDTH.min((display_size.width - 16.0).max(1.0) as f32);
    let bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(density).bar_height as f64);
    let height = nekoland_shell::ui::notification_center_surface_height(
        display_size.height,
        bar_height,
        density,
    ) as f32;
    NotificationCenterState {
        width,
        height,
        density,
        items: notifications.items,
        do_not_disturb: system.do_not_disturb,
        calendar: Some(calendar_view(panel.calendar_month_offset)),
        expanded_app: panel.expanded_app.clone(),
    }
}

fn calendar_view(month_offset: i32) -> nekoland_ui::CalendarView {
    let now = jiff::Zoned::now();
    let date = now.date();
    let mut year = date.year() as i32;
    let mut month = date.month() as i32 + month_offset;
    while month > 12 {
        month -= 12;
        year += 1;
    }
    while month < 1 {
        month += 12;
        year -= 1;
    }
    let first = jiff::civil::Date::new(year as i16, month as i8, 1).unwrap_or(date);
    let today = year == date.year() as i32 && month == date.month() as i32;
    nekoland_ui::CalendarView {
        year: first.year(),
        month: first.month(),
        day: if today { date.day() } else { 0 },
        first_weekday: first.weekday().to_monday_zero_offset(),
        days: first.days_in_month(),
    }
}

fn refresh_notification_center(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &NotificationCenterInput,
) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = {
        let Some(surface) = state.ui.surface_mut(entity) else {
            return;
        };
        surface.rendered.dirty
            || surface.rendered.view_hash != Some(input.hash)
            || surface.has_input()
    };
    if !dirty {
        return;
    }
    let mut events = {
        let Some(surface) = state.ui.surface_mut(entity) else {
            return;
        };
        std::mem::take(surface.events_mut())
    };
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(input.theme, input.density);
    ui_output.set_time(now);
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::NotificationCenter,
    };
    let (mut layout, actions) = ui_output.notification_center(
        key,
        &input.view,
        input.density,
        input.theme,
        input.scale as f32,
        &mut events,
    );
    let repaint_delay = layout.repaint_delay;
    {
        let Nekoland {
            backend, runtime, ..
        } = state;
        let backend = backend.renderer();
        let paint_us = match runtime.ui.paint_surface(
            backend,
            entity,
            layout.pixels,
            layout.pixels_per_point,
            &layout.primitives,
            &mut layout.textures_delta,
        ) {
            Ok(paint_us) => paint_us,
            Err(error) => {
                tracing::warn!(%error, "notification center render failed");
                if let Some(surface) = runtime.ui.surface_mut(entity) {
                    surface.rendered.dirty = true;
                }
                return;
            }
        };
        let Some(surface) = runtime.ui.surface_mut(entity) else {
            return;
        };
        surface.record_paint_result(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(input.hash);
        surface.rendered.widgets = layout.widgets;
    }
    for action in actions {
        state.ui.push_action(output, entity, action);
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(entity);
    if repaint_delay.is_zero() {
        state.ui.request_animation_redraw(entity);
    } else if repaint_delay != std::time::Duration::MAX {
        state.arm_timer_after(key, repaint_delay);
    } else {
        state.timers.disarm(&key);
    }
}

fn notification_center_elements(
    state: &mut Nekoland,
    entity: Entity,
    display_size: ShellSize,
    scale: f64,
) -> Option<NotificationCenterFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let id = surface.element_id.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(surface.rect, composite);
    let element = super::ui_texture::ui_surface_element(
        id,
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    let _ = display_size;
    Some(NotificationCenterFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}

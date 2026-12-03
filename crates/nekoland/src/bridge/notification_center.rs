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
    progress: f64,
    theme: nekoland_ui::Theme,
}

#[derive(Hash)]
struct NotificationCenterKey<'a> {
    view: &'a NotificationCenterState,
    scale_bits: u64,
    theme: nekoland_shell::config::Theme,
    size: nekoland_shell::config::UiSize,
    accent: &'a str,
    wallpaper_color: &'a str,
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
    let panel = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .cloned()
        .unwrap_or_default();
    if !panel.open && panel.progress <= 0.0 {
        return None;
    }
    let config = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.clone())
        .unwrap_or_default();
    let touchscreen = state
        .shell
        .world()
        .get_resource::<InputDevices>()
        .is_some_and(|devices| {
            devices
                .touchscreens
                .values()
                .any(|mapped| *mapped == output)
        });
    let density = nekoland_shell::ui::Density::resolve_popup(
        &config,
        panel.opened_by == nekoland_shell::ui::InputKind::Touch && touchscreen,
    );
    let view = notification_center_view(state, output, display_size, density, &panel);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    NotificationCenterKey {
        view: &view,
        scale_bits: scale.to_bits(),
        theme: config.ui.theme,
        size: config.ui.size,
        accent: &config.ui.accent,
        wallpaper_color: &config.ui.wallpaper_color,
    }
    .hash(&mut hasher);
    let hash = hasher.finish();
    let theme = nekoland_ui::Theme::resolve(
        &config,
        nekoland_ui::parse_hex_color(&config.ui.wallpaper_color)
            .is_none_or(nekoland_ui::is_dark_color),
    );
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
    let input = NotificationCenterInput {
        view,
        hash,
        density,
        scale,
        progress: panel.progress.clamp(0.0, 1.0),
        theme,
    };
    refresh_notification_center(state, output, entity, &input);
    notification_center_elements(state, entity, display_size, scale, input.progress)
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
    let height = (display_size.height - bar_height - 16.0).max(180.0) as f32;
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
        surface.record_paint(paint_us, iteration);
        surface.rendered.dirty = false;
        surface.rendered.view_hash = Some(input.hash);
        surface.rendered.widgets = layout.widgets;
    }
    for action in actions {
        state.ui.push_action(output, action);
    }
    let key = nekoland_shell::ops::TimerKey::UiRepaint(entity);
    if repaint_delay.is_zero() {
        state.ui.request_redraw(entity);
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
    progress: f64,
) -> Option<NotificationCenterFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let id = surface.element_id.clone();
    let rect = surface.rect;
    let slide = (1.0 - progress) * rect.width;
    let logical_size = Size::<i32, Logical>::from((
        rect.width.round().max(1.0) as i32,
        rect.height.round().max(1.0) as i32,
    ));
    let element = TextureRenderElement::from_static_texture(
        id,
        context_id,
        Point::<f64, Physical>::from((
            ((rect.x + slide) * scale).round(),
            (rect.y * scale).round(),
        )),
        texture,
        1,
        Transform::Flipped180,
        None,
        None,
        Some(logical_size),
        None,
        smithay::backend::renderer::element::Kind::Unspecified,
    );
    let _ = display_size;
    Some(NotificationCenterFrame {
        elements: vec![NekoElement::Texture(element)],
    })
}

pub(super) fn dismiss_notification_center(state: &mut Nekoland, output: Entity) -> bool {
    let open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .is_some_and(|panel| panel.open || panel.progress > 0.0);
    if open {
        let opened_by = state.ui.last_input(output);
        state.shell.send(nekoland_shell::policy::UiActionMsg {
            output,
            surface: None,
            opened_by,
            action: ui::UiAction::CloseNotificationCenter,
        });
    }
    open
}

pub(super) fn dismiss_notification_center_at(
    state: &mut Nekoland,
    output: Entity,
    x: f64,
    y: f64,
) -> bool {
    let open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::NotificationPanel>()
        .is_some_and(|panel| panel.open);
    if !open || state.ui.surface_at(output, x, y).is_some() {
        return false;
    }
    dismiss_notification_center(state, output)
}

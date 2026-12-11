use super::*;
use egui::Vec2;
use nekoland_ui::NotificationCenterState;

pub(super) struct NotificationCenterFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct NotificationCenterInput {
    view: NotificationCenterState,
    view_height: f32,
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
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default();
    let color = nekoland_ui::parse_hex_color(&ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    let view = notification_center_view(state, output, display_size, density, &panel);
    let hash = super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &view,
        scale_bits: scale.to_bits(),
        dark_bar,
        style: super::ui_pipeline::UiStyleKey::new(&ui),
    });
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
        let theme = nekoland_ui::Theme::resolve_ui(&ui, dark_bar);
        let view_height = notification_center_view_height(state, output, display_size, density);
        Some(NotificationCenterInput {
            view,
            view_height,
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

fn notification_center_view_height(
    state: &Nekoland,
    output: Entity,
    display_size: ShellSize,
    density: nekoland_shell::ui::Density,
) -> f32 {
    let bar_height = state
        .ui
        .rect(output)
        .map(|rect| rect.height)
        .unwrap_or_else(|| nekoland_shell::ui::UiMetrics::of(density).bar_height as f64);
    (display_size.height - bar_height - 8.0).max(180.0) as f32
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

fn notification_center_view(
    state: &Nekoland,
    _output: Entity,
    _display_size: ShellSize,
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
    NotificationCenterState {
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
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::NotificationCenter,
    };
    let Some(_result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: Vec2::new(nekoland_ui::NOTIFICATION_CENTER_WIDTH, input.view_height),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "notification center",
        },
        |ui, _icons, out| {
            nekoland_ui::paint_notification_center(ui, &input.view, input.theme, out);
        },
    ) else {
        return;
    };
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

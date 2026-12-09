use super::touch::output_is_fullscreen;
use super::*;
use std::hash::{Hash, Hasher};

pub(super) struct TopBarFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct TopBarStateInput {
    bar: nekoland_ui::TopBarState,
    view_hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    height: f64,
    theme: nekoland_ui::Theme,
}

struct TopBarContext {
    ui: nekoland_shell::config::UiConfig,
    touchscreen: bool,
    network_available: bool,
    network_enabled: bool,
    network_strength: u8,
    network_connected: Option<String>,
    battery_present: bool,
    battery_percent: f64,
    osk_item: bool,
    ime_language_zh: bool,
    density: nekoland_shell::ui::Density,
    open_menu: Option<nekoland_shell::ui::TopBarMenuKind>,
    ime_available: bool,
}

pub(super) fn build_top_bar(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> TopBarFrame {
    let visible = {
        let world = state.shell.world();
        let power_off = world
            .get_resource::<nekoland_shell::system::Power>()
            .is_some_and(|power| {
                matches!(
                    power.state,
                    nekoland_shell::system::PowerState::Off
                        | nekoland_shell::system::PowerState::Suspending
                )
            });
        let reveal = world
            .get_resource::<nekoland_shell::system::StatusBarReveal>()
            .is_some_and(|reveal| reveal.visible);
        let fullscreen = output_is_fullscreen(state, output);
        nekoland_shell::ui::top_bar_visible(locked, power_off, fullscreen, reveal)
    };
    if !visible {
        if let Some(bar) = state.ui.top_bar_mut(output) {
            bar.rendered.widgets.clear();
            bar.rendered.view_hash = None;
            bar.rendered.view_scale = None;
            bar.rect = ShellRect::new(0.0, 0.0, display_size.width, 0.0);
        }
        return TopBarFrame {
            elements: Vec::new(),
        };
    }
    if !state.ui.fonts_loaded {
        return TopBarFrame {
            elements: Vec::new(),
        };
    }
    let hash = top_bar_hash_input(state, output, display_size, scale);
    let input = top_bar_input(state, output, display_size, scale, locked);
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
            nekoland_shell::ui::SurfaceKind::TopBar,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => {
                return TopBarFrame {
                    elements: Vec::new(),
                };
            }
            Err(error) => {
                tracing::warn!(%error, "failed to initialize top bar");
                return TopBarFrame {
                    elements: Vec::new(),
                };
            }
        }
    };
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if needs_ui {
        refresh_top_bar_texture(state, output, entity, &input);
    }
    top_bar_elements(state, entity, display_size, scale, input.height)
}

fn top_bar_hash_input(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
) -> u64 {
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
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
    let system = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .cloned()
        .unwrap_or_default();
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .cloned()
        .unwrap_or_default();
    let menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .copied()
        .unwrap_or_default();
    let control_center_open = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .is_some_and(|settings| settings.open);
    let ime_available = state.ime.fcitx_online && state.ime.fcitx_service_owned;
    let ime_label = ime_available.then(|| {
        if osk.ime_language.starts_with("zh") {
            "中".to_owned()
        } else {
            "英".to_owned()
        }
    });
    let state_for_bar = nekoland_ui::TopBarState {
        width: display_size.width as f32,
        app_name: top_bar_app_name(state, output),
        clock: {
            let now = state.clock_now();
            let kind = state.clock.kind;
            state.ui.clock_text(kind, now, &ui.clock_format)
        },
        touchscreen,
        osk_item: touchscreen && !osk.focused_has_text_input,
        ime_label,
        wifi: system
            .network
            .available
            .then_some(if system.network.enabled {
                system.network.strength
            } else {
                0
            }),
        wifi_connected: system.network.connected,
        battery: system
            .battery
            .present
            .then_some(system.battery.percent.clamp(0.0, 100.0) as u8),
        control_center_open,
        system_menu_open: menu.open == Some(nekoland_shell::ui::TopBarMenuKind::System),
        app_menu_open: menu.open == Some(nekoland_shell::ui::TopBarMenuKind::App),
        open_menu: menu.open,
    };
    let linear = state.runtime.ui.wallpaper_color(&ui.wallpaper_color);
    let color = egui::Color32::from_rgb(
        (linear.r() * 255.0) as u8,
        (linear.g() * 255.0) as u8,
        (linear.b() * 255.0) as u8,
    );
    let dark_bar = if ui.wallpaper.as_os_str().is_empty() {
        nekoland_ui::is_dark_color(color)
    } else {
        state
            .ui
            .cache
            .wallpaper_luma(&ui.wallpaper)
            .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140)
    };
    top_bar_view_hash(&ui, &state_for_bar, scale, dark_bar)
}

fn top_bar_input(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> TopBarStateInput {
    let ctx = top_bar_context(state, output, display_size, locked);
    let clock = top_bar_clock(state, &ctx.ui);
    let app_name = top_bar_app_name(state, output);
    let ime_label = ctx.ime_available.then(|| {
        if ctx.ime_language_zh {
            "中".to_owned()
        } else {
            "英".to_owned()
        }
    });
    let state_for_bar = nekoland_ui::TopBarState {
        width: display_size.width as f32,
        app_name,
        clock,
        touchscreen: ctx.touchscreen,
        osk_item: ctx.touchscreen && ctx.osk_item,
        ime_label,
        wifi: ctx.network_available.then_some(if ctx.network_enabled {
            ctx.network_strength
        } else {
            0
        }),
        wifi_connected: ctx.network_connected,
        battery: ctx
            .battery_present
            .then_some(ctx.battery_percent.clamp(0.0, 100.0) as u8),
        control_center_open: state
            .shell
            .world()
            .get_resource::<nekoland_shell::ControlCenter>()
            .is_some_and(|settings| settings.open),
        system_menu_open: ctx.open_menu == Some(nekoland_shell::ui::TopBarMenuKind::System),
        app_menu_open: ctx.open_menu == Some(nekoland_shell::ui::TopBarMenuKind::App),
        open_menu: ctx.open_menu,
    };
    let height = (nekoland_ui::top_bar_height(&state_for_bar, ctx.density) as f64)
        .min(display_size.height)
        .max(1.0);
    let wallpaper_linear = state.runtime.ui.wallpaper_color(&ctx.ui.wallpaper_color);
    let color = egui::Color32::from_rgb(
        (wallpaper_linear.r() * 255.0) as u8,
        (wallpaper_linear.g() * 255.0) as u8,
        (wallpaper_linear.b() * 255.0) as u8,
    );
    let bar_dark = if ctx.ui.wallpaper.as_os_str().is_empty() {
        nekoland_ui::is_dark_color(color)
    } else {
        state
            .ui
            .cache
            .wallpaper_luma(&ctx.ui.wallpaper)
            .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140)
    };
    let view_hash = top_bar_view_hash(&ctx.ui, &state_for_bar, scale, bar_dark);
    TopBarStateInput {
        bar: state_for_bar,
        view_hash,
        density: ctx.density,
        scale,
        height,
        theme: nekoland_ui::Theme::resolve_ui(&ctx.ui, bar_dark),
    }
}

fn top_bar_context(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    _locked: bool,
) -> TopBarContext {
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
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
    let system = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>();
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>();
    let menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .copied()
        .unwrap_or_default();
    let density = nekoland_shell::ui::Density::resolve_size(ui.size, touchscreen);
    let _ = display_size;
    TopBarContext {
        ui,
        touchscreen,
        network_available: system.is_some_and(|system| system.network.available),
        network_enabled: system.is_some_and(|system| system.network.enabled),
        network_strength: system.map_or(0, |system| system.network.strength),
        network_connected: system.and_then(|system| system.network.connected.clone()),
        battery_present: system.is_some_and(|system| system.battery.present),
        battery_percent: system.map_or(0.0, |system| system.battery.percent),
        osk_item: osk.is_none_or(|osk| !osk.focused_has_text_input),
        ime_language_zh: osk.is_some_and(|osk| osk.ime_language.starts_with("zh")),
        density,
        open_menu: menu.open,
        ime_available: state.ime.fcitx_online && state.ime.fcitx_service_owned,
    }
}

pub(super) fn format_duration(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let hours = minutes / 60;
    let minutes = minutes % 60;
    if hours > 0 {
        format!("{hours} 小时 {minutes} 分钟")
    } else {
        format!("{minutes} 分钟")
    }
}

fn top_bar_clock(state: &mut Nekoland, ui: &nekoland_shell::config::UiConfig) -> String {
    let now = state.clock_now();
    let kind = state.clock.kind;
    state.ui.clock_text(kind, now, &ui.clock_format)
}

pub(crate) fn minute_precision(timestamp: jiff::Zoned) -> jiff::Zoned {
    timestamp
        .with()
        .second(0)
        .millisecond(0)
        .microsecond(0)
        .nanosecond(0)
        .build()
        .unwrap_or(timestamp)
}

pub(crate) fn format_clock(timestamp: &jiff::Zoned, format: &str) -> String {
    let english = timestamp.strftime("%a").to_string();
    let full = timestamp.strftime("%A").to_string();
    let (weekday, weekday_full) = match english.as_str() {
        "Mon" => ("周一", "星期一"),
        "Tue" => ("周二", "星期二"),
        "Wed" => ("周三", "星期三"),
        "Thu" => ("周四", "星期四"),
        "Fri" => ("周五", "星期五"),
        "Sat" => ("周六", "星期六"),
        "Sun" => ("周日", "星期日"),
        _ => return timestamp.strftime(format).to_string(),
    };
    timestamp
        .strftime(format)
        .to_string()
        .replace(&full, weekday_full)
        .replace(&english, weekday)
}

#[cfg(test)]
mod tests {
    use super::format_clock;

    #[test]
    fn clock_weekdays_are_localized_for_both_strftime_directives() {
        let timestamp = jiff::civil::date(2026, 12, 10)
            .at(12, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .expect("UTC date");
        assert_eq!(
            format_clock(&timestamp, "%-m月%-d日 %a %H:%M"),
            "12月10日 周四 12:00"
        );
        assert_eq!(
            format_clock(&timestamp, "%-m月%-d日 %A %H:%M"),
            "12月10日 星期四 12:00"
        );
    }
}

pub(super) fn top_bar_app_name(state: &Nekoland, output: Entity) -> Option<String> {
    let window = state.shell.front_window(output)?;
    let (app_id, fallback) = {
        let world = state.shell.world();
        let info = world.get::<AppInfo>(window)?;
        (info.app_id.clone(), info.title.clone())
    };
    let scanned = state
        .shell
        .world()
        .get_resource::<nekoland_shell::apps::AppList>()
        .and_then(|list| list.entry(&app_id))
        .map(|entry| entry.name.clone());
    let name = scanned.unwrap_or_else(|| state.ui.app_display_name(&app_id, &fallback));
    Some(name).filter(|name| !name.is_empty())
}

#[derive(Hash)]
struct TopBarRenderKey<'a> {
    view: &'a nekoland_ui::TopBarState,
    scale_bits: u64,
    dark_bar: bool,
    theme: nekoland_shell::config::Theme,
    size: nekoland_shell::config::UiSize,
    accent: &'a str,
    font: &'a str,
    font_cjk: &'a str,
    wallpaper: &'a std::path::Path,
}

fn top_bar_view_hash(
    config: &nekoland_shell::config::UiConfig,
    state_for_bar: &nekoland_ui::TopBarState,
    scale: f64,
    bar_dark: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    TopBarRenderKey {
        view: state_for_bar,
        scale_bits: scale.to_bits(),
        dark_bar: bar_dark,
        theme: config.theme,
        size: config.size,
        accent: &config.accent,
        font: &config.font,
        font_cjk: &config.font_cjk,
        wallpaper: &config.wallpaper,
    }
    .hash(&mut hasher);
    hasher.finish()
}

fn refresh_top_bar_texture(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &TopBarStateInput,
) {
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let dirty = {
        let Some(bar) = state.ui.surface(entity) else {
            return;
        };
        bar.rendered.dirty || bar.rendered.view_hash != Some(input.view_hash) || bar.has_input()
    };
    if !dirty {
        return;
    }
    let mut events = {
        let Some(bar) = state.ui.surface_mut(entity) else {
            return;
        };
        std::mem::take(bar.events_mut())
    };
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::TopBar,
    };
    let Some(ui_output) = state.ui.output_ui_mut(output) else {
        return;
    };
    ui_output.set_theme(input.theme, input.density);
    ui_output.set_time(now);
    let (mut layout, actions) = ui_output.top_bar(key, &input.bar, input.scale as f32, &mut events);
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
                tracing::warn!(%error, "top bar render failed");
                if let Some(bar) = runtime.ui.surface_mut(entity) {
                    bar.rendered.dirty = true;
                }
                return;
            }
        };
        let Some(bar) = runtime.ui.surface_mut(entity) else {
            return;
        };
        if let Some(paint_us) = paint_us {
            bar.record_paint(paint_us, iteration);
        }
        bar.rendered.dirty = false;
        bar.rendered.view_hash = Some(input.view_hash);
        bar.rendered.widgets = layout.widgets;
    }
    if !actions.is_empty() {
        for action in actions {
            state.ui.push_action(output, entity, action);
        }
        state.ui.request_redraw(entity);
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

fn top_bar_elements(
    state: &mut Nekoland,
    entity: Entity,
    display_size: ShellSize,
    scale: f64,
    height: f64,
) -> TopBarFrame {
    let context_id = state.backend.renderer_ref().context_id();
    let Some(bar) = state.ui.surface(entity) else {
        return TopBarFrame {
            elements: Vec::new(),
        };
    };
    let Some(texture) = bar.texture().cloned() else {
        return TopBarFrame {
            elements: Vec::new(),
        };
    };
    let id = bar.element_id.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(
        ShellRect::new(0.0, 0.0, display_size.width, height),
        composite,
    );
    let element = super::ui_texture::ui_surface_element(
        id,
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    let elements = vec![NekoElement::UiTexture(element)];
    TopBarFrame { elements }
}

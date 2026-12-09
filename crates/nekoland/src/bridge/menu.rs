use super::top_bar::{format_duration, top_bar_app_name};
use super::*;
use nekoland_shell::ui::{
    InputKind, MenuAnchor, MenuContext, MenuModel, SurfaceKind, TopBarMenuKind, UiMetrics,
    menu_model,
};
use std::hash::{Hash, Hasher};

pub(super) struct MenuFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct MenuInput {
    model: MenuModel,
    hash: u64,
    scale: f64,
    theme: nekoland_ui::Theme,
}

pub(super) fn build_menu(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<MenuFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let menu = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::TopBarMenu>()
        .copied()
        .unwrap_or_default();
    let kind = menu.open.or(menu.closing)?;
    if menu.open.is_none()
        && let Some((entity, rect)) = state
            .ui
            .surface_for(output, SurfaceKind::Menu(kind))
            .filter(|surface| surface.texture().is_some())
            .map(|surface| (surface.entity, surface.rect))
    {
        if let Some(surface) = state.ui.surface_mut(entity) {
            surface.rendered.widgets.clear();
        }
        return menu_elements(state, entity, rect, scale);
    }
    let density = menu_popup_density(state, menu.opened_by);
    let anchor = if kind == TopBarMenuKind::Window {
        menu.anchor
            .map(|anchor| MenuAnchor {
                x: anchor.x as f32,
                y: anchor.y as f32,
            })
            .or_else(|| menu_anchor(state, output, kind, density))
    } else {
        menu_anchor(state, output, kind, density)
    }
    .unwrap_or(MenuAnchor {
        x: 8.0,
        y: UiMetrics::of(density).bar_height + 4.0,
    });
    let target = menu.target.or(menu.closing_for);
    let context = menu_context(state, output, target);
    let model = menu_model(kind, &context, anchor, density, menu.opened_by);
    if model.height() <= 1.0 || (model.rows.is_empty() && model.detail.is_none()) {
        return None;
    }
    let rect = ShellRect::new(
        (anchor.x as f64).clamp(0.0, (display_size.width - model.width() as f64).max(0.0)),
        (anchor.y as f64).clamp(0.0, display_size.height),
        model.width() as f64,
        model.height() as f64,
    );
    let hash = menu_hash(&menu_ui_config(state), &model, scale);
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
            SurfaceKind::Menu(kind),
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize menu");
                return None;
            }
        }
    };
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    let input = needs_ui.then(|| MenuInput {
        model,
        hash,
        scale,
        theme: nekoland_ui::Theme::resolve_ui(&menu_ui_config(state), true),
    });
    if let Some(input) = &input {
        refresh_menu(state, output, entity, input);
    }
    if menu.open.is_none()
        && let Some(surface) = state.ui.surface_mut(entity)
    {
        surface.rendered.widgets.clear();
    }
    crate::bridge::set_ui_rect(state, entity, rect);
    menu_elements(state, entity, rect, scale)
}

fn menu_popup_density(state: &Nekoland, opened_by: InputKind) -> nekoland_shell::ui::Density {
    let size = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.size)
        .unwrap_or_default();
    nekoland_shell::ui::Density::resolve_popup_size(size, opened_by == InputKind::Touch)
}

fn menu_ui_config(state: &Nekoland) -> nekoland_shell::config::UiConfig {
    state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default()
}

fn menu_anchor(
    state: &Nekoland,
    output: Entity,
    kind: TopBarMenuKind,
    density: nekoland_shell::ui::Density,
) -> Option<MenuAnchor> {
    let bar = state.ui.top_bar(output)?;
    let action = match kind {
        TopBarMenuKind::System => "system",
        TopBarMenuKind::App => "app",
        TopBarMenuKind::Window => "window",
        TopBarMenuKind::Ime => "ime",
        TopBarMenuKind::Battery => "battery",
        TopBarMenuKind::Wifi => "wifi",
    };
    let widget = bar
        .rendered
        .widgets
        .iter()
        .find(|widget| widget.action_label == action)?;
    Some(MenuAnchor {
        x: widget.rect.left().max(8.0),
        y: UiMetrics::of(density).bar_height + 4.0,
    })
}

fn menu_context(state: &mut Nekoland, output: Entity, target: Option<Entity>) -> MenuContext {
    let osk = state
        .shell
        .world()
        .get_resource::<nekoland_shell::osk::Osk>()
        .cloned()
        .unwrap_or_default();
    let system = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .cloned()
        .unwrap_or_default();
    let app_name = top_bar_app_name(state, output);
    let password_key = system
        .password_ssid
        .as_ref()
        .map(|ssid| format!("network-password:{ssid}"));
    let password = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ui::UiPasswordDraft>()
        .filter(|draft| password_key.as_ref() == Some(&draft.key))
        .map(|draft| draft.value.clone())
        .unwrap_or_default();
    let wifi = nekoland_shell::ui::WifiMenuState {
        available: system.network.available,
        enabled: system.network.enabled,
        scanning: system.network.scanning,
        connecting: system.network.connecting.clone(),
        error: system.network.error.clone(),
        rows: system
            .network
            .networks
            .iter()
            .map(|network| nekoland_shell::ui::WifiMenuRow {
                ssid: network.ssid.clone(),
                strength: network.strength,
                secured: network.secured,
                saved: network.saved,
                connected: system.network.connected.as_deref() == Some(&network.ssid),
            })
            .collect(),
        password_ssid: system.password_ssid.clone(),
        password,
    };
    let (focused_window, windows) = menu_window_rows(state, output, target);
    let other_outputs = state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::components::OutputInfo)>()
        .map(|mut query| {
            query
                .iter(state.shell.world())
                .filter(|(candidate, _)| *candidate != output)
                .map(|(candidate, info)| nekoland_shell::ui::OutputMenuRow {
                    output: candidate,
                    name: info.name.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    MenuContext {
        app_name,
        locker_available: locker_configured(state),
        ime_items: if state.ime.fcitx_online && state.ime.fcitx_service_owned {
            osk.ime_group.clone()
        } else {
            Vec::new()
        },
        current_ime: (!osk.current_ime.is_empty()).then(|| osk.current_ime.clone()),
        touchscreen: state
            .shell
            .world()
            .get_resource::<InputDevices>()
            .is_some_and(|devices| {
                devices
                    .touchscreens
                    .values()
                    .any(|mapped| *mapped == output)
            }),
        battery_present: system.battery.present,
        battery_percent: system
            .battery
            .present
            .then_some(system.battery.percent.clamp(0.0, 100.0) as u8),
        battery_state: system
            .battery
            .present
            .then(|| format!("{:?}", system.battery.state)),
        battery_time: system
            .battery
            .time_to_full
            .or(system.battery.time_to_empty)
            .map(format_duration),
        wifi,
        focused_window,
        windows,
        other_outputs,
    }
}

fn menu_window_rows(
    state: &Nekoland,
    output: Entity,
    target: Option<Entity>,
) -> (Option<Entity>, Vec<nekoland_shell::ui::WindowMenuRow>) {
    let focused_window = target.or_else(|| state.shell.front_window(output));
    let app_id = focused_window
        .and_then(|window| state.shell.world().get::<AppInfo>(window))
        .map(|info| info.app_id.clone());
    let windows = app_id
        .map(|app_id| {
            state
                .shell
                .windows_for_app(output, &app_id)
                .into_iter()
                .filter_map(|window| {
                    state.shell.world().get::<AppInfo>(window).map(|info| {
                        nekoland_shell::ui::WindowMenuRow {
                            window,
                            title: if info.title.is_empty() {
                                info.app_id.clone()
                            } else {
                                info.title.clone()
                            },
                            focused: focused_window == Some(window),
                        }
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    (focused_window, windows)
}

#[derive(Hash)]
struct MenuRenderKey<'a> {
    model: &'a MenuModel,
    scale_bits: u64,
    theme: nekoland_shell::config::Theme,
    accent: &'a str,
}

fn menu_hash(config: &nekoland_shell::config::UiConfig, model: &MenuModel, scale: f64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    MenuRenderKey {
        model,
        scale_bits: scale.to_bits(),
        theme: config.theme,
        accent: &config.accent,
    }
    .hash(&mut hasher);
    hasher.finish()
}

fn refresh_menu(state: &mut Nekoland, output: Entity, entity: Entity, input: &MenuInput) {
    let dirty = state.ui.surface(entity).is_some_and(|surface| {
        surface.rendered.dirty
            || surface.rendered.view_hash != Some(input.hash)
            || surface.has_input()
    });
    if !dirty {
        return;
    }
    let mut events = state
        .ui
        .surface_mut(entity)
        .map(|surface| std::mem::take(surface.events_mut()))
        .unwrap_or_default();
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: SurfaceKind::Menu(input.model.kind),
    };
    let now = state.clock_now();
    let iteration = state.debug.stats.loop_iterations;
    let (mut layout, actions) = {
        let Some(ui) = state.ui.output_ui_mut(output) else {
            return;
        };
        ui.set_time(now);
        ui.menu(
            key,
            &input.model,
            input.theme,
            input.scale as f32,
            &mut events,
        )
    };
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
                tracing::warn!(%error, "menu render failed");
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

fn menu_elements(
    state: &mut Nekoland,
    entity: Entity,
    rect: ShellRect,
    scale: f64,
) -> Option<MenuFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let surface = state.ui.surface(entity)?;
    let texture = surface.texture()?.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
    let element = super::ui_texture::ui_surface_element(
        surface.element_id.clone(),
        context_id,
        texture,
        rect,
        scale,
        composite.opacity.0.clamp(0.0, 1.0),
        Transform::Flipped180,
    );
    Some(MenuFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}

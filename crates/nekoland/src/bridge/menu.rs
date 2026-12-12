use super::top_bar::{format_duration, top_bar_app_name};
use super::*;
use nekoland_shell::UiAction;
use nekoland_shell::ui::{
    InputKind, MenuAnchor, MenuContext, MenuModel, SurfaceKind, TopBarMenu, TopBarMenuKind,
    UiMetrics, UiSurface, UiTransition, menu_model,
};
use std::hash::Hash;

pub(super) struct MenuFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct MenuInput {
    model: MenuModel,
    hash: u64,
    scale: f64,
    theme: nekoland_ui::Theme,
    display_size: ShellSize,
    anchor: MenuAnchor,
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
        .get_resource::<TopBarMenu>()
        .copied()
        .unwrap_or_default();
    let mut elements = Vec::new();
    let world = state.shell.world();
    if let Some(mut query) = world.try_query::<(Entity, &UiSurface, &UiTransition)>() {
        elements.extend(
            query
                .iter(world)
                .filter_map(|(entity, surface, transition)| {
                    (surface.output == output
                        && matches!(surface.kind, SurfaceKind::Menu(_))
                        && !transition.logical_open)
                        .then(|| menu_element(state, entity, surface.rect, scale))
                        .flatten()
                }),
        );
    }
    if let Some(kind) = menu.open
        && let Some(element) = build_open_menu(state, output, display_size, scale, menu, kind)
    {
        elements.push(element);
    }
    (!elements.is_empty()).then_some(MenuFrame { elements })
}

fn build_open_menu(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    menu: TopBarMenu,
    kind: TopBarMenuKind,
) -> Option<NekoElement> {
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
    let context = menu_context(state, output, menu.target);
    let model = menu_model(kind, &context, anchor, density, menu.opened_by);
    if model.rows.is_empty() && model.detail.is_none() {
        return None;
    }
    let menu_width = menu_placeholder_width(kind, display_size);
    let menu_height =
        (display_size.height - UiMetrics::of(density).bar_height as f64 - 12.0).max(1.0);
    let mut rect = ShellRect::new(
        (anchor.x as f64).clamp(0.0, (display_size.width - menu_width).max(0.0)),
        (anchor.y as f64).clamp(0.0, display_size.height),
        menu_width,
        menu_height,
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
        display_size,
        anchor,
    });
    if let Some(input) = &input {
        refresh_menu(state, output, entity, input);
    }
    if let Some(surface) = state.ui.surface(entity) {
        rect = surface.rect;
    }
    menu_element(state, entity, rect, scale)
}

fn menu_placeholder_width(kind: TopBarMenuKind, display_size: ShellSize) -> f64 {
    let width = match kind {
        TopBarMenuKind::Wifi => f64::from(nekoland_ui::WIFI_MENU_WIDTH),
        _ => f64::from(nekoland_ui::MENU_DEFAULT_WIDTH),
    };
    width.min((display_size.width - 16.0).max(1.0))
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
        TopBarMenuKind::System => UiAction::OpenSystemMenu,
        TopBarMenuKind::App => UiAction::OpenAppMenu,
        TopBarMenuKind::Window => UiAction::OpenWindowMenu,
        TopBarMenuKind::Ime => UiAction::OpenImeMenu,
        TopBarMenuKind::Battery => UiAction::OpenBatteryMenu,
        TopBarMenuKind::Wifi => UiAction::OpenWifiMenu,
    };
    let widget = bar
        .rendered
        .widgets
        .iter()
        .find(|widget| widget.action == action)?;
    Some(MenuAnchor {
        x: widget.rect.left().max(8.0),
        y: UiMetrics::of(density).bar_height + 4.0,
    })
}

fn battery_status(info: &nekoland_shell::system::BatteryInfo) -> &'static str {
    use nekoland_shell::system::BatteryState;
    match info.state {
        BatteryState::Charging => "充电中",
        BatteryState::Discharging => "使用电池",
        BatteryState::Empty => "电量耗尽",
        BatteryState::Full => "已充满",
        BatteryState::Unknown => "充电状态未知",
    }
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
        battery_percent: nekoland_ui::BatteryDisplay::from_info(&system.battery)
            .map(|battery| battery.label()),
        battery_state: system
            .battery
            .present
            .then(|| battery_status(&system.battery).to_owned()),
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
    style: super::ui_pipeline::UiStyleKey<'a>,
}

fn menu_hash(config: &nekoland_shell::config::UiConfig, model: &MenuModel, scale: f64) -> u64 {
    let key = MenuRenderKey {
        model,
        scale_bits: scale.to_bits(),
        style: super::ui_pipeline::UiStyleKey::new(config),
    };
    super::ui_pipeline::surface_hash(key)
}

fn refresh_menu(state: &mut Nekoland, output: Entity, entity: Entity, input: &MenuInput) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: SurfaceKind::Menu(input.model.kind),
    };
    let Some(result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: egui::Vec2::new(
                (input.display_size.width as f32 - 16.0).max(1.0),
                (input.display_size.height as f32
                    - UiMetrics::of(input.model.density).bar_height
                    - 12.0)
                    .max(1.0),
            ),
            density: input.model.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.hash,
            label: "menu",
        },
        |ui, icons, out| {
            nekoland_ui::paint_menu(ui, &input.model, input.theme, icons, out);
        },
    ) else {
        return;
    };
    let content = result.content;
    let content_width = content.width().max(1.0) as f64;
    let content_height = content.height().max(1.0) as f64;
    let max_x = (input.display_size.width - 16.0).max(0.0) - content_width;
    let max_y =
        (input.display_size.height - UiMetrics::of(input.model.density).bar_height as f64 - 12.0)
            .max(0.0)
            - content_height;
    let actual = ShellRect::new(
        (input.anchor.x as f64).clamp(0.0, max_x.max(0.0)),
        (input.anchor.y as f64).clamp(0.0, max_y.max(0.0)),
        content_width,
        content_height,
    );
    crate::bridge::set_ui_rect(state, entity, actual);
    if let Some(surface) = state.ui.surface_mut(entity) {
        surface.rect = actual;
    }
}

fn menu_element(
    state: &Nekoland,
    entity: Entity,
    rect: ShellRect,
    scale: f64,
) -> Option<NekoElement> {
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
    Some(NekoElement::UiTexture(element))
}

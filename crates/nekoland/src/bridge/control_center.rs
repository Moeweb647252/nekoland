use super::*;
use egui::Vec2;
use nekoland_shell::UiAction;
use nekoland_ui::{CONTROL_CENTER_WIDTH, ControlCenterState};
use std::hash::Hash;

pub(super) struct ControlCenterFrame {
    pub(super) elements: Vec<NekoElement>,
}

struct ControlCenterInput {
    view: ControlCenterState,
    view_hash: u64,
    density: nekoland_shell::ui::Density,
    scale: f64,
    anchor: ShellRect,
    display_size: ShellSize,
    bar_height: f64,
    theme: nekoland_ui::Theme,
}

struct ControlCenterHashKey<'a> {
    page: nekoland_shell::system::QuickPage,
    density: nekoland_shell::ui::Density,
    battery_present: bool,
    battery_percent: nekoland_ui::HashF32,
    battery_state: nekoland_shell::system::BatteryState,
    network: &'a nekoland_shell::system::NetworkInfo,
    bluetooth: &'a nekoland_shell::system::BluetoothInfo,
    volume_available: bool,
    volume_percent: nekoland_ui::HashF32,
    volume_muted: bool,
    backlight_available: bool,
    backlight_percent: nekoland_ui::HashF32,
    password_ssid: &'a Option<String>,
    do_not_disturb: bool,
    rotation_available: bool,
    rotation_locked: bool,
    touchscreen: bool,
    osk_mode: nekoland_shell::config::OskMode,
    touch_mode: nekoland_shell::components::TouchMode,
    virtual_pad_enabled: bool,
    password: &'a str,
    focus: usize,
    focus_visible: bool,
}

impl Hash for ControlCenterHashKey<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.page.hash(state);
        self.density.hash(state);
        self.battery_present.hash(state);
        self.battery_percent.hash(state);
        self.battery_state.hash(state);
        self.network.hash(state);
        self.bluetooth.hash(state);
        self.volume_available.hash(state);
        self.volume_percent.hash(state);
        self.volume_muted.hash(state);
        self.backlight_available.hash(state);
        self.backlight_percent.hash(state);
        self.password_ssid.hash(state);
        self.do_not_disturb.hash(state);
        self.rotation_available.hash(state);
        self.rotation_locked.hash(state);
        self.touchscreen.hash(state);
        self.osk_mode.hash(state);
        self.touch_mode.hash(state);
        self.virtual_pad_enabled.hash(state);
        self.password.hash(state);
        self.focus.hash(state);
        self.focus_visible.hash(state);
    }
}

pub(super) fn build_control_center(
    state: &mut Nekoland,
    output: Entity,
    display_size: ShellSize,
    scale: f64,
    locked: bool,
) -> Option<ControlCenterFrame> {
    if locked || !state.ui.fonts_loaded {
        return None;
    }
    let panel_state = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ControlCenter>()
        .copied()
        .unwrap_or_default();
    let power_off = state
        .shell
        .world()
        .get_resource::<nekoland_shell::system::Power>()
        .is_some_and(|power| {
            matches!(
                power.state,
                nekoland_shell::system::PowerState::Off
                    | nekoland_shell::system::PowerState::Suspending
            )
        });
    if !nekoland_shell::ui::control_center_visible(panel_state, locked, power_off) {
        return None;
    }
    let surface_rect = control_center_surface_rect(state, output);
    let density = surface_rect.map_or_else(
        || control_center_fallback_density(state, panel_state),
        |(_, density)| density,
    );
    let anchor = control_center_anchor(state, output, display_size, panel_state, density);
    let rect = surface_rect.map_or(anchor, |(rect, _)| clamp_control_center(rect, display_size));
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
            nekoland_shell::ui::SurfaceKind::ControlCenter,
        ) {
            Ok(Some(entity)) => entity,
            Ok(None) => return None,
            Err(error) => {
                tracing::warn!(%error, "failed to initialize control center");
                return None;
            }
        }
    };
    let ui = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.clone())
        .unwrap_or_default();
    let view = control_center_view(state, output, panel_state, density);
    let hash = control_center_hash(state, &ui, &view, scale);
    let needs_ui = state.ui.surface(entity).is_none_or(|surface| {
        surface.rendered.dirty || surface.rendered.view_hash != Some(hash) || surface.has_input()
    });
    if needs_ui {
        let input = control_center_input(state, output, view, display_size, anchor, scale, hash);
        refresh_control_center_texture(state, output, entity, &input);
        if let Some(surface) = state.ui.surface(entity) {
            control_center_elements(state, entity, surface.rect, display_size, scale)
        } else {
            control_center_elements(state, entity, rect, display_size, scale)
        }
    } else {
        control_center_elements(state, entity, rect, display_size, scale)
    }
}

fn control_center_fallback_density(
    state: &Nekoland,
    panel_state: nekoland_shell::ControlCenter,
) -> nekoland_shell::ui::Density {
    let size = state
        .shell
        .world()
        .get_resource::<nekoland_shell::ShellConfig>()
        .map(|config| config.0.ui.size)
        .unwrap_or_default();
    nekoland_shell::ui::Density::resolve_popup_size(
        size,
        panel_state.opened_by == nekoland_shell::ui::InputKind::Touch,
    )
}

fn control_center_hash(
    state: &Nekoland,
    ui: &nekoland_shell::config::UiConfig,
    view: &ControlCenterState,
    scale: f64,
) -> u64 {
    let color = nekoland_ui::parse_hex_color(&ui.wallpaper_color)
        .unwrap_or_else(|| nekoland_ui::parse_hex_color("#202124").expect("valid color"));
    let dark_bar = state
        .ui
        .cache
        .wallpaper_luma(&ui.wallpaper)
        .map_or_else(|| nekoland_ui::is_dark_color(color), |luma| luma < 140);
    super::ui_pipeline::surface_hash(super::ui_pipeline::SurfaceViewKey {
        view: &ControlCenterHashKey {
            page: view.page,
            density: view.density,
            battery_present: view.system.battery.present,
            battery_percent: nekoland_ui::HashF32(view.system.battery.percent as f32),
            battery_state: view.system.battery.state,
            network: &view.system.network,
            bluetooth: &view.system.bluetooth,
            volume_available: view.system.volume.available,
            volume_percent: nekoland_ui::HashF32(view.system.volume.percent as f32),
            volume_muted: view.system.volume.muted,
            backlight_available: view.system.backlight.available,
            backlight_percent: nekoland_ui::HashF32(view.system.backlight.percent as f32),
            password_ssid: &view.password_ssid,
            do_not_disturb: view.system.do_not_disturb,
            rotation_available: view.rotation_available,
            rotation_locked: view.rotation_locked,
            touchscreen: view.touchscreen,
            osk_mode: view.osk_mode,
            touch_mode: view.touch_mode,
            virtual_pad_enabled: view.virtual_pad_enabled,
            password: &view.password,
            focus: view.focus,
            focus_visible: view.focus_visible,
        },
        scale_bits: scale.to_bits(),
        dark_bar,
        style: super::ui_pipeline::UiStyleKey::new(ui),
    })
}

fn control_center_surface_rect(
    state: &Nekoland,
    output: Entity,
) -> Option<(ShellRect, nekoland_shell::ui::Density)> {
    state
        .shell
        .world()
        .try_query::<(Entity, &nekoland_shell::ui::UiSurface)>()
        .and_then(|mut query| {
            query
                .iter(state.shell.world())
                .find(|(_, surface)| {
                    surface.output == output
                        && surface.kind == nekoland_shell::ui::SurfaceKind::ControlCenter
                })
                .map(|(_, surface)| (surface.rect, surface.density))
        })
}

fn control_center_anchor(
    state: &Nekoland,
    output: Entity,
    display_size: ShellSize,
    _panel_state: nekoland_shell::ControlCenter,
    density: nekoland_shell::ui::Density,
) -> ShellRect {
    let bar_height = state.ui.rect(output).map_or_else(
        || nekoland_shell::ui::UiMetrics::of(density).bar_height as f64,
        |rect| rect.height,
    );
    let right = state
        .ui
        .top_bar(output)
        .and_then(|bar| {
            bar.rendered
                .widgets
                .iter()
                .find(|widget| widget.action == UiAction::ToggleControlCenter)
                .map(|widget| f64::from(widget.rect.right()))
        })
        .unwrap_or(display_size.width - 8.0);
    let width = CONTROL_CENTER_WIDTH as f64;
    let x = (right - width).clamp(0.0, (display_size.width - width).max(0.0));
    ShellRect::new(
        x,
        (bar_height + 4.0).min(display_size.height),
        width,
        (display_size.height - bar_height - 12.0).max(1.0),
    )
}

fn control_center_view(
    state: &Nekoland,
    output: Entity,
    panel_state: nekoland_shell::ControlCenter,
    density: nekoland_shell::ui::Density,
) -> ControlCenterState {
    let world = state.shell.world();
    let touchscreen = world.get_resource::<InputDevices>().is_some_and(|devices| {
        devices
            .touchscreens
            .values()
            .any(|mapped| *mapped == output)
    });
    let system = world
        .get_resource::<nekoland_shell::system::SystemStatus>()
        .cloned()
        .unwrap_or_default();
    let rotation = world
        .get_resource::<nekoland_shell::Rotation>()
        .copied()
        .unwrap_or_default();
    let osk_mode = world
        .get_resource::<nekoland_shell::osk::Osk>()
        .map_or_else(Default::default, |osk| osk.mode);
    let virtual_pad_enabled = world
        .get_resource::<nekoland_shell::virtual_pad::VirtualPad>()
        .is_some_and(|pad| pad.enabled);
    let touch_mode = world
        .get_resource::<InputDevices>()
        .map_or(TouchMode::default(), |devices| devices.touch_mode);
    let (password_ssid, password) = network_password_field(world);
    let draft = world
        .get_resource::<nekoland_shell::ui::UiPasswordDraft>()
        .filter(|draft| {
            password_ssid
                .as_deref()
                .is_some_and(|ssid| draft.key == format!("network-password:{ssid}"))
        })
        .map(|draft| draft.value.clone());
    ControlCenterState {
        page: panel_state.page,
        density,
        system,
        rotation_available: rotation.sensor.is_some(),
        rotation_locked: rotation.locked,
        touchscreen,
        osk_mode,
        touch_mode,
        virtual_pad_enabled,
        password_ssid,
        password: draft.unwrap_or(password),
        focus: panel_state.focus,
        focus_visible: panel_state.focus_visible,
    }
}

fn control_center_input(
    state: &mut Nekoland,
    output: Entity,
    view: ControlCenterState,
    display_size: ShellSize,
    anchor: ShellRect,
    scale: f64,
    view_hash: u64,
) -> ControlCenterInput {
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
    let theme = nekoland_ui::Theme::resolve_ui(&ui, dark_bar);
    let density = view.density;
    ControlCenterInput {
        density,
        view,
        view_hash,
        scale,
        anchor,
        display_size,
        bar_height: state.ui.rect(output).map_or_else(
            || nekoland_shell::ui::UiMetrics::of(density).bar_height as f64,
            |rect| rect.height,
        ),
        theme,
    }
}

pub(super) fn network_password_field(world: &bevy_ecs::prelude::World) -> (Option<String>, String) {
    let field = world.try_query::<&ui::UiTextField>().and_then(|mut query| {
        query.iter(world).find(|field| {
            field
                .key
                .strip_prefix("network-password:")
                .is_some_and(|ssid| !ssid.is_empty())
        })
    });
    field
        .map(|field| {
            (
                Some(
                    field
                        .key
                        .strip_prefix("network-password:")
                        .unwrap_or_default()
                        .to_owned(),
                ),
                field.value.clone(),
            )
        })
        .unwrap_or((None, String::new()))
}

fn refresh_control_center_texture(
    state: &mut Nekoland,
    output: Entity,
    entity: Entity,
    input: &ControlCenterInput,
) {
    let key = crate::ui_runtime::SurfaceKey {
        output,
        kind: nekoland_shell::ui::SurfaceKind::ControlCenter,
    };
    let Some(result) = super::ui_pipeline::paint_surface(
        state,
        super::ui_pipeline::SurfacePaint {
            output,
            entity,
            key,
            constraint: Vec2::new(
                CONTROL_CENTER_WIDTH,
                (input.display_size.height as f32 - input.bar_height as f32 - 12.0).max(1.0),
            ),
            density: input.density,
            theme: input.theme,
            scale: input.scale,
            hash: input.view_hash,
            label: "control center",
        },
        |ui, icons, out| {
            nekoland_ui::paint_control_center(ui, &input.view, icons, input.theme, out);
        },
    ) else {
        return;
    };
    let content = result.content;
    let width = CONTROL_CENTER_WIDTH as f64;
    let max_height = (input.display_size.height - input.bar_height - 12.0).max(1.0);
    let height = (content.height().max(1.0) as f64).min(max_height);
    let actual = ShellRect::new(
        input
            .anchor
            .x
            .clamp(0.0, (input.display_size.width - width).max(0.0)),
        input
            .anchor
            .y
            .clamp(0.0, (input.display_size.height - height).max(0.0)),
        width,
        height,
    );
    crate::bridge::set_ui_rect(state, entity, actual);
}

fn clamp_control_center(rect: ShellRect, display_size: ShellSize) -> ShellRect {
    let width = CONTROL_CENTER_WIDTH as f64;
    ShellRect::new(
        rect.x.clamp(0.0, (display_size.width - width).max(0.0)),
        rect.y
            .clamp(0.0, (display_size.height - rect.height).max(0.0)),
        width,
        rect.height.min(display_size.height),
    )
}

fn control_center_elements(
    state: &mut Nekoland,
    entity: Entity,
    rect: ShellRect,
    display_size: ShellSize,
    scale: f64,
) -> Option<ControlCenterFrame> {
    let context_id = state.backend.renderer_ref().context_id();
    let panel = state.ui.surface(entity)?;
    let texture = panel.texture()?.clone();
    let id = panel.element_id.clone();
    let composite = nekoland_shell::ui::UiComposite::of(state.shell.world(), entity);
    let rect = nekoland_shell::ui::UiSurface::composited_rect(rect, composite);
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
    Some(ControlCenterFrame {
        elements: vec![NekoElement::UiTexture(element)],
    })
}

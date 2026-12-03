use bevy_ecs::prelude::*;

use super::{InputKind, TopBarMenu, TopBarMenuKind, UiAction};
use crate::ControlCenter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiActionOutcome {
    Unhandled,
    StateOnly,
    RotationChanged,
    OskModeChanged,
    WifiScan,
    HideNotification,
}

pub fn apply_state_action(
    world: &mut World,
    action: &UiAction,
    opened_by: InputKind,
    output: Entity,
) -> UiActionOutcome {
    match action {
        UiAction::CloseControlCenter => {
            if let Some(mut panel) = world.get_resource_mut::<ControlCenter>() {
                panel.open = false;
                panel.progress = 0.0;
            }
            if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
                menu.open = None;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::ToggleControlCenter => {
            if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
                menu.open = None;
            }
            if let Some(mut panel) = world.get_resource_mut::<ControlCenter>() {
                panel.open = !panel.open;
                panel.progress = if panel.open { 1.0 } else { 0.0 };
                if panel.open {
                    panel.opened_by = opened_by;
                    panel.focus = 0;
                }
            }
            UiActionOutcome::StateOnly
        }
        UiAction::OpenSystemMenu => menu_action(world, TopBarMenuKind::System, opened_by),
        UiAction::OpenAppMenu => menu_action(world, TopBarMenuKind::App, opened_by),
        UiAction::OpenWindowMenu => menu_action(world, TopBarMenuKind::Window, opened_by),
        UiAction::OpenImeMenu => menu_action(world, TopBarMenuKind::Ime, opened_by),
        UiAction::OpenBatteryMenu => menu_action(world, TopBarMenuKind::Battery, opened_by),
        UiAction::OpenWifiMenu => menu_action(world, TopBarMenuKind::Wifi, opened_by),
        UiAction::OpenNotificationCenter => {
            if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
                menu.open = None;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::CloseTopBarMenu => {
            if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
                menu.open = None;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::NetworkPage => {
            if let Some(mut panel) = world.get_resource_mut::<ControlCenter>() {
                panel.page = crate::system::QuickPage::Network;
                panel.open = true;
                panel.progress = 1.0;
                panel.opened_by = opened_by;
                panel.focus = 0;
            }
            UiActionOutcome::WifiScan
        }
        UiAction::BluetoothPage => {
            if let Some(mut panel) = world.get_resource_mut::<ControlCenter>() {
                panel.page = crate::system::QuickPage::Bluetooth;
                panel.open = true;
                panel.progress = 1.0;
                panel.opened_by = opened_by;
                panel.focus = 0;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::NetworkBack => {
            if let Some(mut panel) = world.get_resource_mut::<ControlCenter>() {
                panel.page = crate::system::QuickPage::Main;
            }
            if let Some(mut system) = world.get_resource_mut::<crate::system::SystemStatus>() {
                system.password_ssid = None;
                system.network.error = None;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::ToggleDoNotDisturb => {
            if let Some(mut system) = world.get_resource_mut::<crate::system::SystemStatus>() {
                system.do_not_disturb = !system.do_not_disturb;
            }
            UiActionOutcome::HideNotification
        }
        UiAction::CalendarPrevious | UiAction::CalendarNext => {
            if let Some(mut panel) = world.get_resource_mut::<crate::system::NotificationPanel>() {
                let delta = if matches!(action, UiAction::CalendarPrevious) {
                    -1
                } else {
                    1
                };
                panel.calendar_month_offset =
                    (panel.calendar_month_offset + delta).clamp(-120, 120);
            }
            UiActionOutcome::StateOnly
        }
        UiAction::ToggleNotificationGroup(app) => {
            if let Some(mut panel) = world.get_resource_mut::<crate::system::NotificationPanel>() {
                panel.expanded_app = if panel.expanded_app.as_deref() == Some(app.as_str()) {
                    None
                } else {
                    Some(app.clone())
                };
            }
            UiActionOutcome::StateOnly
        }
        UiAction::ToggleRotationLock => {
            if let Some(mut rotation) = world.get_resource_mut::<crate::components::Rotation>() {
                rotation.locked = !rotation.locked;
            }
            UiActionOutcome::RotationChanged
        }
        UiAction::CycleOsk => {
            if let Some(mut osk) = world.get_resource_mut::<crate::osk::Osk>() {
                osk.cycle_mode();
            }
            UiActionOutcome::OskModeChanged
        }
        UiAction::ClosePowerMenu => {
            if let Some(mut menu) = world.get_resource_mut::<crate::ui::PowerMenu>() {
                menu.open = false;
            }
            UiActionOutcome::StateOnly
        }
        UiAction::CloseOsd => {
            if let Some(mut osd) = world.get_resource_mut::<crate::ui::Osd>() {
                osd.visible = false;
            }
            UiActionOutcome::StateOnly
        }
        _ => {
            let _ = output;
            UiActionOutcome::Unhandled
        }
    }
}

pub fn switch_menu(world: &mut World, output: Entity, delta: isize) -> bool {
    let Some(open) = world
        .get_resource::<TopBarMenu>()
        .and_then(|menu| menu.open)
    else {
        return false;
    };
    let menus = super::menu_order_for_output(world, output);
    if menus.is_empty() {
        return false;
    }
    let index = menus.iter().position(|menu| *menu == open).unwrap_or(0) as isize;
    let next = (index + delta).rem_euclid(menus.len() as isize) as usize;
    if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
        menu.open = Some(menus[next]);
    }
    true
}

pub fn dismiss_menu(world: &mut World) -> bool {
    let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() else {
        return false;
    };
    if menu.open.is_none() {
        return false;
    }
    menu.open = None;
    true
}

fn menu_action(world: &mut World, kind: TopBarMenuKind, opened_by: InputKind) -> UiActionOutcome {
    if let Some(mut menu) = world.get_resource_mut::<TopBarMenu>() {
        menu.toggle(kind, opened_by);
        if menu.open.is_some()
            && let Some(mut panel) = world.get_resource_mut::<ControlCenter>()
        {
            panel.open = false;
            panel.progress = 0.0;
        }
    }
    UiActionOutcome::StateOnly
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell_app;

    #[test]
    fn panel_state_is_applied_in_shell() {
        let mut app = shell_app();
        app.finish();
        app.cleanup();
        let outcome = apply_state_action(
            app.world_mut(),
            &UiAction::ToggleControlCenter,
            InputKind::Touch,
            Entity::PLACEHOLDER,
        );
        assert_eq!(outcome, UiActionOutcome::StateOnly);
        let panel = app.world().resource::<ControlCenter>();
        assert!(panel.open);
        assert_eq!(panel.opened_by, InputKind::Touch);
    }
}

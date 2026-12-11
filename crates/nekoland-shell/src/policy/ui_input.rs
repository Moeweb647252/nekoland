//! Handles `UiActionMsg` in the Input stage (02 §1, §4.1).
//!
//! Built-in interface state is changed here directly. Only operations that
//! need the backend leave through `StageCmd`, `SystemCmd`, `OskCmd`,
//! `InputCmd`, or `PendingOps`.

use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;

use crate::{
    ControlCenter,
    apps::{AppList, Launchpad},
    components::{
        InputDevices, OnOutput, OutputStage, ParentWindow, Rotation, Stacking, TargetStates,
        TouchMode, Unmapped, Window, WindowListState,
    },
    ops::{DbusRequest, FcitxOp, Op, PendingOps, TimerKey},
    system::{
        InternalFocus, Notification, NotificationBanner, NotificationCenter, NotificationPanel,
        StatusBarReveal, SystemStatus,
    },
    ui::{
        InputKind, Osd, OsdKind, PowerAction, PowerMenu, TopBarMenu, TopBarMenuKind, UiAction,
        UiPasswordDraft, UiTextField,
    },
};

use super::{InputCmd, OskCmd, StageCmd, SystemCmd, UiActionMsg};

type RootWindowQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static OnOutput,
        Option<&'static ParentWindow>,
        Option<&'static Stacking>,
    ),
    (With<Window>, Without<Unmapped>),
>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ActionRequest {
    pub output: Entity,
    pub surface: Option<Entity>,
    pub opened_by: InputKind,
    pub action: UiAction,
}

impl From<UiActionMsg> for ActionRequest {
    fn from(message: UiActionMsg) -> Self {
        Self {
            output: message.output,
            surface: message.surface,
            opened_by: message.opened_by,
            action: message.action,
        }
    }
}

#[derive(SystemParam)]
pub struct UiActionParams<'w, 's> {
    actions: MessageReader<'w, 's, UiActionMsg>,
    dismissals: MessageReader<'w, 's, super::Dismiss>,
    stage: MessageWriter<'w, StageCmd>,
    system: MessageWriter<'w, SystemCmd>,
    osk_cmd: MessageWriter<'w, OskCmd>,
    devices: ResMut<'w, InputDevices>,
    virtual_pad_cmd: MessageWriter<'w, super::VirtualPadCmd>,
    input: MessageWriter<'w, InputCmd>,
    control: ResMut<'w, ControlCenter>,
    notification_panel: ResMut<'w, NotificationPanel>,
    menu: ResMut<'w, TopBarMenu>,
    launchpad: ResMut<'w, Launchpad>,
    app_list: ResMut<'w, AppList>,
    window_list: ResMut<'w, WindowListState>,
    switcher: ResMut<'w, crate::switcher::Switcher>,
    osd: ResMut<'w, Osd>,
    power_menu: ResMut<'w, PowerMenu>,
    reveal: ResMut<'w, StatusBarReveal>,
    notifications: ResMut<'w, NotificationCenter>,
    banner: ResMut<'w, NotificationBanner>,
    internal_focus: ResMut<'w, InternalFocus>,
    password_draft: ResMut<'w, UiPasswordDraft>,
    status: ResMut<'w, SystemStatus>,
    rotation: ResMut<'w, Rotation>,
    osk: ResMut<'w, crate::osk::Osk>,
    ops: ResMut<'w, PendingOps>,
    fields: Query<'w, 's, (Entity, &'static mut UiTextField)>,
    ui_surfaces: Query<'w, 's, &'static crate::ui::UiSurface>,
    stages: Query<'w, 's, &'static OutputStage>,
    window_states: Query<'w, 's, &'static TargetStates>,
    windows: RootWindowQuery<'w, 's>,
    commands: Commands<'w, 's>,
}

impl UiActionParams<'_, '_> {
    fn take_actions(&mut self) -> Vec<ActionRequest> {
        self.actions
            .read()
            .cloned()
            .map(ActionRequest::from)
            .collect()
    }

    fn take_dismissals(&mut self) -> Vec<ActionRequest> {
        let dismissals: Vec<super::Dismiss> = self.dismissals.read().cloned().collect();
        dismissals
            .into_iter()
            .filter_map(|dismissal| {
                let surface = self.ui_surfaces.get(dismissal.surface).ok()?;
                let action = match surface.kind {
                    crate::ui::SurfaceKind::Menu(_) => crate::ui::UiAction::CloseTopBarMenu,
                    crate::ui::SurfaceKind::ControlCenter => {
                        crate::ui::UiAction::CloseControlCenter
                    }
                    crate::ui::SurfaceKind::NotificationCenter => {
                        crate::ui::UiAction::CloseNotificationCenter
                    }
                    crate::ui::SurfaceKind::Launchpad => crate::ui::UiAction::CloseLaunchpad,
                    crate::ui::SurfaceKind::PowerDialog => crate::ui::UiAction::ClosePowerMenu,
                    crate::ui::SurfaceKind::Switcher => crate::ui::UiAction::CloseSwitcher,
                    _ => return None,
                };
                Some(ActionRequest {
                    output: dismissal.output,
                    surface: Some(dismissal.surface),
                    opened_by: dismissal.opened_by,
                    action,
                })
            })
            .collect()
    }

    fn dispatch_stage_and_panel(&mut self, message: &ActionRequest) -> bool {
        let output = message.output;
        let opened_by = message.opened_by;
        if handle_stage_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.switcher,
            &mut self.ops,
            &mut self.stage,
            &mut self.input,
        ) {
            return true;
        }
        handle_panel_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.control,
            &mut self.notification_panel,
            &mut self.menu,
            &mut self.internal_focus,
            &mut self.status,
            &mut self.osk,
            &mut self.ops,
            &self.stages,
            &self.window_states,
            &self.windows,
        )
    }

    fn dispatch_system(&mut self, message: &ActionRequest) -> bool {
        let output = message.output;
        let opened_by = message.opened_by;
        if handle_network_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.control,
            &mut self.internal_focus,
            &mut self.password_draft,
            &mut self.status,
            &mut self.osk,
            &mut self.ops,
            &self.fields,
            &mut self.commands,
        ) {
            return true;
        }
        if handle_system_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.osd,
            &mut self.banner,
            &mut self.status,
            &mut self.rotation,
            &mut self.osk,
            &mut self.ops,
            &mut self.system,
            &mut self.devices,
            &mut self.virtual_pad_cmd,
        ) {
            return true;
        }
        handle_notification_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.notifications,
            &mut self.banner,
            &mut self.ops,
        )
    }

    fn dispatch_overlays(&mut self, message: &ActionRequest) -> bool {
        let output = message.output;
        let opened_by = message.opened_by;
        if handle_launchpad_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.stage,
            &mut self.control,
            &mut self.notification_panel,
            &mut self.menu,
            &mut self.launchpad,
            &mut self.app_list,
            &mut self.window_list,
            &mut self.ops,
            &mut self.internal_focus,
            &mut self.osk,
        ) {
            return true;
        }
        if handle_power_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.power_menu,
            &mut self.system,
        ) {
            return true;
        }
        if handle_osk_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.osd,
            &mut self.osk,
            &mut self.ops,
            &mut self.osk_cmd,
        ) {
            return true;
        }
        handle_osd_actions(
            message.clone(),
            output,
            opened_by,
            &mut self.osd,
            &mut self.reveal,
            &mut self.ops,
        )
    }
}

pub fn translate_ui_actions(mut params: UiActionParams) {
    let mut requests = params.take_dismissals();
    requests.extend(params.take_actions());
    for message in requests {
        if params.dispatch_stage_and_panel(&message) {
            continue;
        }
        if params.dispatch_system(&message) {
            continue;
        }
        let _ = params.dispatch_overlays(&message);
    }
}

pub fn ui_action_inputs_present(
    actions: Res<Messages<super::UiActionMsg>>,
    dismissals: Res<Messages<super::Dismiss>>,
) -> bool {
    !actions.is_empty() || !dismissals.is_empty()
}

fn handle_stage_actions(
    message: ActionRequest,
    output: Entity,
    _opened_by: InputKind,
    switcher: &mut ResMut<crate::switcher::Switcher>,
    ops: &mut ResMut<PendingOps>,
    stage: &mut MessageWriter<StageCmd>,
    input: &mut MessageWriter<InputCmd>,
) -> bool {
    match message.action.clone() {
        UiAction::OpenWindow(window) => {
            stage.write(StageCmd::OpenFromOverview { output, window });
            true
        }
        UiAction::RestoreSplit {
            first,
            second,
            ratio,
            focused,
        } => {
            stage.write(StageCmd::RestoreSplitFromOverview {
                output,
                first,
                second,
                ratio,
                focused,
            });
            true
        }
        UiAction::Overview => {
            stage.write(StageCmd::ShowOverview { output });
            true
        }
        UiAction::CloseWindowList => {
            stage.write(StageCmd::ExitOverview { output });
            true
        }
        UiAction::FocusWindow(window) => {
            stage.write(StageCmd::FocusFloating { output, window });
            true
        }
        UiAction::MaximizeWindow(window) => {
            stage.write(StageCmd::ToggleMaximize { output, window });
            true
        }
        UiAction::SnapWindow(window, left) => {
            stage.write(StageCmd::Snap {
                output,
                window,
                side: if left {
                    crate::stage::Side::First
                } else {
                    crate::stage::Side::Second
                },
            });
            true
        }
        UiAction::CenterWindow(window) => {
            stage.write(StageCmd::CenterWindow { output, window });
            true
        }
        UiAction::MoveWindowToOutput { window, output } => {
            stage.write(StageCmd::MoveToOutput { window, output });
            true
        }
        UiAction::CloseWindow(window) => {
            input.write(InputCmd::Op(Op::CloseWindow(window)));
            true
        }
        UiAction::SwitcherSelect(window) => {
            stage.write(StageCmd::SwitcherSelect { output, window });
            true
        }
        UiAction::CloseSwitcher => {
            switcher.reset();
            ops.push(Op::DisarmTimer(TimerKey::SwitcherShow));
            true
        }
        _ => false,
    }
}

fn handle_panel_actions(
    message: ActionRequest,
    output: Entity,
    opened_by: InputKind,
    control: &mut ResMut<ControlCenter>,
    notification_panel: &mut ResMut<NotificationPanel>,
    menu: &mut ResMut<TopBarMenu>,
    internal_focus: &mut ResMut<InternalFocus>,
    status: &mut ResMut<SystemStatus>,
    osk: &mut ResMut<crate::osk::Osk>,
    ops: &mut ResMut<PendingOps>,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) -> bool {
    if let Some(kind) = open_menu_kind(&message.action) {
        open_menu_from_action(
            kind,
            opened_by,
            output,
            menu,
            control,
            stages,
            window_states,
            windows,
        );
        if kind == TopBarMenuKind::Wifi {
            ops.push(Op::Dbus(DbusRequest::ScanWifi));
            ops.push(Op::Dbus(DbusRequest::SetWifiListVisible(true)));
        }
        return true;
    }
    if handle_center_actions(
        &message,
        opened_by,
        control,
        notification_panel,
        menu,
        internal_focus,
        osk,
        ops,
    ) {
        return true;
    }
    if handle_calendar_actions(&message, notification_panel) {
        return true;
    }
    handle_menu_switch_actions(
        &message,
        output,
        menu,
        osk,
        internal_focus,
        status,
        ops,
        stages,
        window_states,
        windows,
    )
}

fn open_menu_from_action(
    kind: TopBarMenuKind,
    opened_by: InputKind,
    output: Entity,
    menu: &mut ResMut<TopBarMenu>,
    control: &mut ResMut<ControlCenter>,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) {
    open_top_bar_menu(
        kind,
        opened_by,
        output,
        menu,
        control,
        stages,
        window_states,
        windows,
    );
}

fn handle_center_actions(
    message: &ActionRequest,
    opened_by: InputKind,
    control: &mut ResMut<ControlCenter>,
    notification_panel: &mut ResMut<NotificationPanel>,
    menu: &mut ResMut<TopBarMenu>,
    internal_focus: &mut ResMut<InternalFocus>,
    osk: &mut ResMut<crate::osk::Osk>,
    ops: &mut ResMut<PendingOps>,
) -> bool {
    match message.action.clone() {
        UiAction::CloseControlCenter => {
            control
                .motion
                .release(0.0, crate::animation::SpringConfig::default());
            control.set_if_neq(ControlCenter {
                open: false,
                ..**control
            });
            clear_internal_text_focus(internal_focus, osk);
            true
        }
        UiAction::ControlCenterFocus(focus) => {
            control.focus = focus;
            control.focus_visible = true;
            true
        }
        UiAction::ControlCenterFocusVisible(visible) => {
            if control.focus_visible != visible {
                control.focus_visible = visible;
            }
            true
        }
        UiAction::ToggleControlCenter => {
            let open = !control.open;
            control.motion.release(
                if open { 1.0 } else { 0.0 },
                crate::animation::SpringConfig::default(),
            );
            control.set_if_neq(ControlCenter {
                open,
                opened_by: if open { opened_by } else { control.opened_by },
                focus: if open { 0 } else { control.focus },
                focus_visible: open && opened_by == InputKind::Keyboard,
                ..**control
            });
            if open {
                menu.close();
                notification_panel.open = false;
                notification_panel
                    .motion
                    .release(0.0, crate::animation::SpringConfig::default());
                notification_panel.set_if_neq(NotificationPanel {
                    open: false,
                    ..notification_panel.clone()
                });
                ops.push(Op::Dbus(DbusRequest::RefreshNetwork));
            } else {
                clear_internal_text_focus(internal_focus, osk);
            }
            true
        }
        UiAction::OpenNotificationCenter => {
            notification_panel
                .motion
                .release(1.0, crate::animation::SpringConfig::default());
            notification_panel.set_if_neq(NotificationPanel {
                open: true,
                opened_by,
                ..notification_panel.clone()
            });
            control.open = false;
            control
                .motion
                .release(0.0, crate::animation::SpringConfig::default());
            control.set_if_neq(ControlCenter {
                open: false,
                ..**control
            });
            menu.close();
            true
        }
        UiAction::CloseNotificationCenter => {
            notification_panel
                .motion
                .release(0.0, crate::animation::SpringConfig::default());
            notification_panel.set_if_neq(NotificationPanel {
                open: false,
                ..notification_panel.clone()
            });
            true
        }
        _ => false,
    }
}

fn handle_calendar_actions(
    message: &ActionRequest,
    notification_panel: &mut ResMut<NotificationPanel>,
) -> bool {
    match message.action {
        UiAction::CalendarPrevious | UiAction::CalendarNext => {
            let delta = if matches!(message.action, UiAction::CalendarPrevious) {
                -1
            } else {
                1
            };
            notification_panel.calendar_month_offset =
                (notification_panel.calendar_month_offset + delta).clamp(-120, 120);
            true
        }
        UiAction::ToggleNotificationGroup(ref app) => {
            notification_panel.expanded_app =
                if notification_panel.expanded_app.as_deref() == Some(app.as_str()) {
                    None
                } else {
                    Some(app.clone())
                };
            true
        }
        _ => false,
    }
}

fn handle_menu_switch_actions(
    message: &ActionRequest,
    output: Entity,
    menu: &mut ResMut<TopBarMenu>,
    osk: &mut ResMut<crate::osk::Osk>,
    internal_focus: &mut ResMut<InternalFocus>,
    status: &ResMut<SystemStatus>,
    ops: &mut ResMut<PendingOps>,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) -> bool {
    match message.action {
        UiAction::CloseTopBarMenu => {
            if menu.open == Some(TopBarMenuKind::Wifi) {
                ops.push(Op::Dbus(DbusRequest::SetWifiListVisible(false)));
            }
            if menu.open == Some(TopBarMenuKind::Wifi) && internal_focus.0.is_some() {
                internal_focus.0 = None;
                osk.internal_deactivated();
            }
            menu.close();
            true
        }
        UiAction::SwitchTopBarMenu(delta) => {
            switch_top_bar_menu(
                delta,
                output,
                menu,
                osk,
                status,
                stages,
                window_states,
                windows,
            );
            true
        }
        _ => false,
    }
}

fn open_menu_kind(action: &UiAction) -> Option<TopBarMenuKind> {
    match action {
        UiAction::OpenSystemMenu => Some(TopBarMenuKind::System),
        UiAction::OpenAppMenu => Some(TopBarMenuKind::App),
        UiAction::OpenWindowMenu => Some(TopBarMenuKind::Window),
        UiAction::OpenImeMenu => Some(TopBarMenuKind::Ime),
        UiAction::OpenBatteryMenu => Some(TopBarMenuKind::Battery),
        UiAction::OpenWifiMenu => Some(TopBarMenuKind::Wifi),
        _ => None,
    }
}

fn open_top_bar_menu(
    kind: TopBarMenuKind,
    opened_by: InputKind,
    output: Entity,
    menu: &mut ResMut<TopBarMenu>,
    control: &mut ResMut<ControlCenter>,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) {
    let target = menu_target(kind, output, stages, window_states, windows);
    menu.toggle(kind, opened_by);
    if menu.open.is_some() {
        menu.target = target;
        control.open = false;
        control
            .motion
            .release(0.0, crate::animation::SpringConfig::default());
    }
}

fn menu_target(
    kind: TopBarMenuKind,
    output: Entity,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) -> Option<Entity> {
    if kind != TopBarMenuKind::Window {
        return None;
    }
    let stage = stages.get(output).ok()?;
    match &stage.0.mode {
        crate::stage::StageMode::Single(window) => Some(*window),
        crate::stage::StageMode::Split {
            first,
            second,
            focused,
            ..
        } => Some(match focused {
            crate::stage::Side::First => *first,
            crate::stage::Side::Second => *second,
        }),
        crate::stage::StageMode::Canvas => windows
            .iter()
            .filter(|(_, on, parent, _)| on.0 == output && parent.is_none())
            .filter(|(entity, ..)| {
                window_states
                    .get(*entity)
                    .is_ok_and(|states| states.activated)
            })
            .max_by_key(|(entity, _, _, stacking)| {
                (stacking.map(|stacking| stacking.0).unwrap_or(0), *entity)
            })
            .map(|(entity, ..)| entity),
        crate::stage::StageMode::Overview { .. } => None,
    }
}

fn switch_top_bar_menu(
    delta: isize,
    output: Entity,
    menu: &mut ResMut<TopBarMenu>,
    osk: &mut ResMut<crate::osk::Osk>,
    status: &ResMut<SystemStatus>,
    stages: &Query<'_, '_, &'static OutputStage>,
    window_states: &Query<'_, '_, &'static TargetStates>,
    windows: &RootWindowQuery<'_, '_>,
) {
    let Some(open) = menu.open else {
        return;
    };
    let has_app = stages.get(output).is_ok_and(|stage| {
        stage.0.mode.windows().iter().any(|window| {
            window_states
                .get(*window)
                .is_ok_and(|states| states.activated)
        })
    });
    let ordering = crate::ui::menu_order(
        has_app,
        osk.fcitx_available || !osk.ime_group.is_empty(),
        status.battery.present,
    );
    if ordering.is_empty() {
        return;
    }
    let index = ordering.iter().position(|kind| *kind == open).unwrap_or(0) as isize;
    let next = (index + delta).rem_euclid(ordering.len() as isize) as usize;
    let opened_by = menu.opened_by;
    menu.set(Some(ordering[next]), opened_by);
    if menu.open == Some(TopBarMenuKind::Window) {
        menu.target = menu_target(
            TopBarMenuKind::Window,
            output,
            stages,
            window_states,
            windows,
        );
    }
}

fn handle_network_actions(
    message: ActionRequest,
    _output: Entity,
    opened_by: InputKind,
    control: &mut ResMut<ControlCenter>,
    internal_focus: &mut ResMut<InternalFocus>,
    password_draft: &mut ResMut<UiPasswordDraft>,
    status: &mut ResMut<SystemStatus>,
    osk: &mut ResMut<crate::osk::Osk>,
    ops: &mut ResMut<PendingOps>,
    fields: &Query<'_, '_, (Entity, &'static mut UiTextField)>,
    commands: &mut Commands<'_, '_>,
) -> bool {
    match message.action.clone() {
        UiAction::NetworkPage => {
            control
                .motion
                .release(1.0, crate::animation::SpringConfig::default());
            control.set_if_neq(ControlCenter {
                open: true,
                page: crate::system::QuickPage::Network,
                focus: 0,
                focus_visible: opened_by == InputKind::Keyboard,
                opened_by,
                ..**control
            });
            ops.push(Op::Dbus(DbusRequest::ScanWifi));
            true
        }
        UiAction::BluetoothPage => {
            open_bluetooth_page(control, opened_by);
            true
        }
        UiAction::NetworkBack => {
            control.page = crate::system::QuickPage::Main;
            control.focus = 0;
            status.password_ssid = None;
            status.network.error = None;
            clear_internal_text_focus(internal_focus, osk);
            true
        }
        UiAction::NetworkScan => {
            ops.push(Op::Dbus(DbusRequest::ScanWifi));
            true
        }
        UiAction::ConnectNetwork(ssid) => {
            connect_network(
                ssid,
                status,
                fields,
                password_draft,
                ops,
                internal_focus,
                osk,
                commands,
            );
            true
        }
        UiAction::ConnectBluetooth(address) => {
            ops.push(Op::Dbus(DbusRequest::ConnectBluetooth(address)));
            true
        }
        UiAction::SubmitNetworkPassword => {
            let Some(ssid) = status.password_ssid.clone() else {
                return true;
            };
            let key = format!("network-password:{ssid}");
            let password = if password_draft.key == key {
                password_draft.value.clone()
            } else {
                fields
                    .iter()
                    .find(|(_, field)| field.key == key)
                    .map(|(_, field)| field.value.clone())
                    .unwrap_or_default()
            };
            status.network.connecting = Some(ssid.clone());
            status.password_ssid = None;
            clear_internal_text_focus(internal_focus, osk);
            ops.push(Op::Dbus(DbusRequest::ConnectWifi {
                ssid,
                password: Some(password),
            }));
            true
        }
        UiAction::FocusPassword => {
            let entity = fields
                .iter()
                .find(|(_, field)| field.key.starts_with("network-password:"))
                .map(|(entity, _)| entity);
            internal_focus.0 = entity;
            if let Some((_, field)) = fields
                .iter()
                .find(|(_, field)| field.key.starts_with("network-password:"))
            {
                osk.internal_activated(field.secret);
            }
            true
        }
        UiAction::SetNetworkPassword(value) => {
            password_draft.value = value;
            true
        }
        _ => false,
    }
}

fn open_bluetooth_page(control: &mut ResMut<ControlCenter>, opened_by: InputKind) {
    control
        .motion
        .release(1.0, crate::animation::SpringConfig::default());
    control.set_if_neq(ControlCenter {
        open: true,
        page: crate::system::QuickPage::Bluetooth,
        focus: 0,
        focus_visible: opened_by == InputKind::Keyboard,
        opened_by,
        ..**control
    });
}

fn connect_network(
    ssid: String,
    status: &mut ResMut<SystemStatus>,
    fields: &Query<'_, '_, (Entity, &'static mut UiTextField)>,
    password_draft: &mut ResMut<UiPasswordDraft>,
    ops: &mut ResMut<PendingOps>,
    internal_focus: &mut ResMut<InternalFocus>,
    osk: &mut ResMut<crate::osk::Osk>,
    commands: &mut Commands<'_, '_>,
) {
    let network = status
        .network
        .networks
        .iter()
        .find(|network| network.ssid == ssid)
        .cloned();
    let Some(network) = network else {
        return;
    };
    if network.secured && !network.saved {
        let key = format!("network-password:{ssid}");
        status.password_ssid = Some(ssid.clone());
        password_draft.key = key.clone();
        password_draft.value.clear();
        if !fields.iter().any(|(_, field)| field.key == key) {
            let entity = commands
                .spawn(UiTextField {
                    key,
                    value: String::new(),
                    secret: true,
                    placeholder: format!("{ssid} 的密码"),
                })
                .id();
            internal_focus.0 = Some(entity);
            osk.internal_activated(true);
        }
    } else {
        ops.push(Op::Dbus(DbusRequest::ConnectWifi {
            ssid,
            password: None,
        }));
    }
}

fn handle_system_actions(
    message: ActionRequest,
    _output: Entity,
    _opened_by: InputKind,
    osd: &mut ResMut<Osd>,
    banner: &mut ResMut<NotificationBanner>,
    status: &mut ResMut<SystemStatus>,
    rotation: &mut ResMut<Rotation>,
    osk: &mut ResMut<crate::osk::Osk>,
    ops: &mut ResMut<PendingOps>,
    system: &mut MessageWriter<SystemCmd>,
    devices: &mut ResMut<InputDevices>,
    virtual_pad_cmd: &mut MessageWriter<super::VirtualPadCmd>,
) -> bool {
    match message.action.clone() {
        UiAction::ToggleWifi => {
            system.write(SystemCmd::SetWifi(!status.network.enabled));
            true
        }
        UiAction::ToggleBluetooth => {
            system.write(SystemCmd::SetBluetooth(!status.bluetooth.enabled));
            true
        }
        UiAction::ToggleMute => {
            system.write(SystemCmd::ToggleMute);
            true
        }
        UiAction::ToggleDoNotDisturb => {
            status.do_not_disturb = !status.do_not_disturb;
            banner.visible = false;
            banner.notification = None;
            ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            true
        }
        UiAction::ToggleRotationLock => {
            rotation.set_if_neq(Rotation {
                locked: !rotation.locked,
                ..**rotation
            });
            true
        }
        UiAction::SetRotationLock(locked) => {
            rotation.set_if_neq(Rotation {
                locked,
                ..**rotation
            });
            true
        }
        UiAction::CycleOsk => {
            osk.cycle_mode();
            osd.visible = true;
            osd.text = match osk.mode {
                nekoland_config::OskMode::Auto => "屏幕键盘：自动",
                nekoland_config::OskMode::Always => "屏幕键盘：总是",
                nekoland_config::OskMode::Never => "屏幕键盘：关闭",
            }
            .to_owned();
            osd.value = None;
            osd.kind = OsdKind::Info;
            ops.push(Op::ArmTimer(
                TimerKey::OsdHide,
                std::time::Duration::from_millis(1500),
            ));
            true
        }
        UiAction::ToggleTouchMode => {
            let touch_mode = match devices.touch_mode {
                TouchMode::Mixed => TouchMode::Touchpad,
                TouchMode::Touchpad => TouchMode::Mixed,
            };
            devices.touch_mode = touch_mode;
            true
        }
        UiAction::ToggleVirtualPad => {
            virtual_pad_cmd.write(super::VirtualPadCmd::Toggle);
            true
        }
        UiAction::SliderBrightness | UiAction::SliderVolume => true,
        UiAction::SetBrightness(value) => {
            system.write(SystemCmd::SetBacklight(value as f32 / 100.0));
            true
        }
        UiAction::SetVolume(value) => {
            system.write(SystemCmd::SetVolume(value as f32 / 100.0));
            true
        }
        _ => false,
    }
}

fn handle_notification_actions(
    message: ActionRequest,
    _output: Entity,
    _opened_by: InputKind,
    notifications: &mut ResMut<NotificationCenter>,
    banner: &mut ResMut<NotificationBanner>,
    ops: &mut ResMut<PendingOps>,
) -> bool {
    match message.action.clone() {
        UiAction::ClearNotifications => {
            for notification in &notifications.items {
                ops.push(Op::Dbus(DbusRequest::NotificationClose {
                    id: notification.id,
                    reason: 2,
                }));
            }
            consume_banner(&notifications.items, banner, ops);
            notifications.items.clear();
            true
        }
        UiAction::ClearNotification(id) => {
            notifications
                .items
                .retain(|notification| notification.id != id);
            let removed = [Notification {
                id,
                ..Notification::default()
            }];
            consume_banner(&removed, banner, ops);
            ops.push(Op::Dbus(DbusRequest::NotificationClose { id, reason: 2 }));
            true
        }
        UiAction::NotificationDefault(id) => {
            let action = notifications
                .items
                .iter()
                .find(|notification| notification.id == id)
                .and_then(|notification| notification.default_action())
                .map(str::to_owned);
            if let Some(action) = action {
                ops.push(Op::Dbus(DbusRequest::NotificationAction { id, action }));
            }
            let removed = notifications
                .items
                .iter()
                .filter(|notification| notification.id == id)
                .cloned()
                .collect::<Vec<_>>();
            ops.push(Op::Dbus(DbusRequest::NotificationClose { id, reason: 2 }));
            notifications
                .items
                .retain(|notification| notification.id != id);
            consume_banner(&removed, banner, ops);
            true
        }
        UiAction::NotificationAction(key) => {
            if let Some(notification) = banner.notification.as_ref() {
                if notification.action_label(&key).is_some() {
                    ops.push(Op::Dbus(DbusRequest::NotificationAction {
                        id: notification.id,
                        action: key,
                    }));
                }
                ops.push(Op::Dbus(DbusRequest::NotificationClose {
                    id: notification.id,
                    reason: 2,
                }));
                let removed = [notification.clone()];
                notifications
                    .items
                    .retain(|item| item.id != notification.id);
                consume_banner(&removed, banner, ops);
            }
            true
        }
        UiAction::DismissNotification | UiAction::DismissBanner => {
            banner.visible = false;
            banner.notification = None;
            ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
            true
        }
        _ => false,
    }
}

fn consume_banner(removed: &[Notification], banner: &mut NotificationBanner, ops: &mut PendingOps) {
    let Some(id) = banner
        .notification
        .as_ref()
        .map(|notification| notification.id)
    else {
        return;
    };
    if removed.iter().any(|notification| notification.id == id) {
        banner.visible = false;
        banner.notification = None;
        banner.output = None;
        ops.push(Op::DisarmTimer(TimerKey::NotificationHide));
    }
}

fn handle_launchpad_actions(
    message: ActionRequest,
    output: Entity,
    opened_by: InputKind,
    stage: &mut MessageWriter<StageCmd>,
    control: &mut ResMut<ControlCenter>,
    notification_panel: &mut ResMut<NotificationPanel>,
    menu: &mut ResMut<TopBarMenu>,
    launchpad: &mut ResMut<Launchpad>,
    app_list: &mut ResMut<AppList>,
    window_list: &mut ResMut<WindowListState>,
    ops: &mut ResMut<PendingOps>,
    internal_focus: &mut ResMut<InternalFocus>,
    osk: &mut ResMut<crate::osk::Osk>,
) -> bool {
    if handle_launchpad_toggle(
        &message,
        opened_by,
        output,
        stage,
        control,
        notification_panel,
        menu,
        launchpad,
        window_list,
        internal_focus,
        osk,
    ) {
        return true;
    }
    handle_launchpad_list(&message, launchpad, app_list, ops)
}

fn handle_launchpad_toggle(
    message: &ActionRequest,
    opened_by: InputKind,
    output: Entity,
    stage: &mut MessageWriter<StageCmd>,
    control: &mut ResMut<ControlCenter>,
    notification_panel: &mut ResMut<NotificationPanel>,
    menu: &mut ResMut<TopBarMenu>,
    launchpad: &mut ResMut<Launchpad>,
    window_list: &mut ResMut<WindowListState>,
    internal_focus: &mut ResMut<InternalFocus>,
    osk: &mut ResMut<crate::osk::Osk>,
) -> bool {
    match message.action.clone() {
        UiAction::OpenLaunchpad => {
            toggle_launchpad(
                opened_by,
                control,
                notification_panel,
                menu,
                launchpad,
                window_list,
                stage,
                output,
                internal_focus,
                osk,
            );
            true
        }
        UiAction::CloseLaunchpad => {
            close_launchpad(launchpad);
            clear_internal_text_focus(internal_focus, osk);
            true
        }
        _ => false,
    }
}

pub(crate) fn toggle_launchpad(
    opened_by: InputKind,
    control: &mut ControlCenter,
    notification_panel: &mut NotificationPanel,
    menu: &mut TopBarMenu,
    launchpad: &mut Launchpad,
    window_list: &mut WindowListState,
    stage: &mut MessageWriter<StageCmd>,
    output: Entity,
    internal_focus: &mut InternalFocus,
    osk: &mut crate::osk::Osk,
) {
    let open = !launchpad.open;
    set_launchpad(
        open,
        opened_by,
        control,
        notification_panel,
        menu,
        launchpad,
        window_list,
        internal_focus,
        osk,
    );
    if open {
        stage.write(StageCmd::ExitOverview { output });
    }
}

pub(crate) fn set_launchpad(
    open: bool,
    opened_by: InputKind,
    control: &mut ControlCenter,
    notification_panel: &mut NotificationPanel,
    menu: &mut TopBarMenu,
    launchpad: &mut Launchpad,
    window_list: &mut WindowListState,
    internal_focus: &mut InternalFocus,
    osk: &mut crate::osk::Osk,
) {
    if launchpad.open == open {
        return;
    }
    launchpad.open = open;
    if open {
        clear_internal_text_focus(internal_focus, osk);
        launchpad
            .motion
            .release(1.0, crate::animation::SpringConfig::default());
        launchpad.opened_by = opened_by;
        launchpad.search_focus = true;
        launchpad.page = 0;
        launchpad.context_app = None;
        control.open = false;
        control
            .motion
            .release(0.0, crate::animation::SpringConfig::default());
        notification_panel.open = false;
        notification_panel
            .motion
            .release(0.0, crate::animation::SpringConfig::default());
        menu.close();
        window_list.release_progress(0.0);
    } else {
        launchpad
            .motion
            .release(0.0, crate::animation::SpringConfig::default());
        launchpad.search_focus = false;
        launchpad.context_app = None;
    }
}

pub(crate) fn close_launchpad(launchpad: &mut Launchpad) {
    launchpad
        .motion
        .release(0.0, crate::animation::SpringConfig::default());
    launchpad.open = false;
    launchpad.search_focus = false;
    launchpad.context_app = None;
}

#[allow(clippy::too_many_arguments)]
fn clear_internal_text_focus(internal_focus: &mut InternalFocus, osk: &mut crate::osk::Osk) {
    internal_focus.0 = None;
    osk.internal_deactivated();
}

fn handle_launchpad_list(
    message: &ActionRequest,
    launchpad: &mut ResMut<Launchpad>,
    app_list: &mut ResMut<AppList>,
    ops: &mut ResMut<PendingOps>,
) -> bool {
    match message.action.clone() {
        UiAction::SetLaunchpadQuery(query) => {
            launchpad.query = query;
            launchpad.page = 0;
            true
        }
        UiAction::SetLaunchpadPage(page) => {
            launchpad.page = page;
            true
        }
        UiAction::NextLaunchpadPage => {
            launchpad.page = launchpad.page.saturating_add(1);
            true
        }
        UiAction::PreviousLaunchpadPage => {
            launchpad.page = launchpad.page.saturating_sub(1);
            true
        }
        UiAction::OpenLaunchpadContext(id) => {
            launchpad.context_app = Some(id);
            true
        }
        UiAction::CloseLaunchpadContext => {
            launchpad.context_app = None;
            true
        }
        UiAction::ReorderLaunchpadApp { id, before } => {
            if launchpad.move_app(app_list, &id, before.as_deref()) {
                save_launchpad(app_list, ops);
            }
            true
        }
        UiAction::HideLaunchpadApp(id) => {
            if launchpad.hide_app(app_list, &id) {
                save_launchpad(app_list, ops);
            }
            true
        }
        UiAction::OpenDesktopFile(id) => {
            if let Some(path) = app_list
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .and_then(|entry| entry.desktop_path.clone())
            {
                ops.push(Op::OpenPath(path));
            }
            launchpad.context_app = None;
            true
        }
        UiAction::LaunchApp(id) => {
            if let Some(app) = app_list.entries.iter().find(|app| app.id == id)
                && !app.exec.is_empty()
            {
                ops.push(Op::Spawn(crate::ops::SpawnRequest::Command {
                    argv: app.exec.clone(),
                    activation_token: None,
                }));
            }
            launchpad
                .motion
                .release(0.0, crate::animation::SpringConfig::default());
            launchpad.open = false;
            launchpad.search_focus = false;
            launchpad.context_app = None;
            true
        }
        _ => false,
    }
}

fn handle_power_actions(
    message: ActionRequest,
    _output: Entity,
    _opened_by: InputKind,
    power_menu: &mut ResMut<PowerMenu>,
    system: &mut MessageWriter<SystemCmd>,
) -> bool {
    match message.action.clone() {
        UiAction::Lock
        | UiAction::Suspend
        | UiAction::Logout
        | UiAction::PowerOff
        | UiAction::Reboot => {
            let action = match message.action {
                UiAction::Lock => PowerAction::Lock,
                UiAction::Suspend => PowerAction::Suspend,
                UiAction::Logout => PowerAction::Logout,
                UiAction::PowerOff => PowerAction::PowerOff,
                _ => PowerAction::Reboot,
            };
            system.write(SystemCmd::Power(action));
            true
        }
        UiAction::ActivatePower(action) => {
            match action {
                PowerAction::Lock | PowerAction::Suspend => {
                    system.write(SystemCmd::Power(action));
                }
                PowerAction::Logout | PowerAction::PowerOff | PowerAction::Reboot => {
                    power_menu.open = true;
                    power_menu.confirm = Some(action);
                    power_menu.focus = 1;
                    power_menu.output = Some(message.output);
                }
            }
            true
        }
        UiAction::ConfirmPower(action) => {
            power_menu.open = false;
            power_menu.confirm = None;
            power_menu.output = None;
            system.write(SystemCmd::Power(action));
            true
        }
        UiAction::CancelPower => {
            power_menu.confirm = None;
            power_menu.focus = 0;
            power_menu.open = false;
            power_menu.output = None;
            true
        }
        UiAction::PowerMenuFocus(delta) => {
            let count = if power_menu.confirm.is_some() { 2 } else { 4 };
            power_menu.focus = (power_menu.focus as isize + delta).rem_euclid(count) as usize;
            true
        }
        UiAction::ClosePowerMenu => {
            power_menu.open = false;
            power_menu.confirm = None;
            power_menu.focus = 0;
            power_menu.output = None;
            true
        }
        _ => false,
    }
}

fn handle_osk_actions(
    message: ActionRequest,
    _output: Entity,
    _opened_by: InputKind,
    osd: &mut ResMut<Osd>,
    osk: &mut ResMut<crate::osk::Osk>,
    ops: &mut ResMut<PendingOps>,
    osk_cmd: &mut MessageWriter<OskCmd>,
) -> bool {
    match message.action.clone() {
        UiAction::CloseOsd => {
            osd.visible = false;
            true
        }
        UiAction::OskKey(key) => {
            let outcome = osk.release_key(key, std::time::Duration::ZERO);
            ops.push(Op::Osk(message.output, crate::ops::OskOp::Outcome(outcome)));
            true
        }
        UiAction::OskAlternate(index) => {
            osk.set_alternate_selected(index);
            if let Some(popup) = osk.alternate.take()
                && let Some(option) = popup.options.get(index)
            {
                ops.push(Op::Osk(
                    message.output,
                    crate::ops::OskOp::Outcome(crate::osk::OskOutcome::Commit(option.clone())),
                ));
            }
            true
        }
        UiAction::OskCandidate(index) => {
            ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SelectCandidate(
                index as i32,
            ))));
            true
        }
        UiAction::OskPagePrevious => {
            ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::PreviousPage)));
            true
        }
        UiAction::OskPageNext => {
            ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::NextPage)));
            true
        }
        UiAction::OskForm(form) => {
            osk_cmd.write(OskCmd::SetForm(form));
            true
        }
        UiAction::OskFormMenu => {
            osk_cmd.write(OskCmd::ToggleFormPicker);
            true
        }
        UiAction::OskDrag => true,
        _ => false,
    }
}

fn handle_osd_actions(
    message: ActionRequest,
    _output: Entity,
    _opened_by: InputKind,
    osd: &mut ResMut<Osd>,
    reveal: &mut ResMut<StatusBarReveal>,
    ops: &mut ResMut<PendingOps>,
) -> bool {
    match message.action.clone() {
        UiAction::SetInputMethod(name) => {
            ops.push(Op::Dbus(DbusRequest::Fcitx(FcitxOp::SetInputMethod(name))));
            true
        }
        UiAction::RevealStatusBar => {
            reveal.visible = true;
            ops.push(Op::ArmTimer(
                TimerKey::StatusBarReveal,
                std::time::Duration::from_secs(3),
            ));
            true
        }
        UiAction::HideStatusBar => {
            reveal.visible = false;
            ops.push(Op::DisarmTimer(TimerKey::StatusBarReveal));
            true
        }
        UiAction::AboutSystem => {
            osd.visible = true;
            osd.text = "nekoland 0.1.0".to_owned();
            osd.value = None;
            osd.kind = OsdKind::Info;
            ops.push(Op::ArmTimer(
                TimerKey::OsdHide,
                std::time::Duration::from_millis(1500),
            ));
            true
        }
        UiAction::AboutApp => {
            osd.visible = true;
            osd.text = "nekoland".to_owned();
            osd.value = None;
            osd.kind = OsdKind::Info;
            ops.push(Op::ArmTimer(
                TimerKey::OsdHide,
                std::time::Duration::from_millis(1500),
            ));
            true
        }
        UiAction::QuitApp | UiAction::Consume => true,
        _ => false,
    }
}

fn save_launchpad(list: &AppList, ops: &mut PendingOps) {
    ops.push(Op::SaveLaunchpadState {
        order: list.entries.iter().map(|entry| entry.id.clone()).collect(),
        hidden: list
            .entries
            .iter()
            .filter(|entry| entry.hidden)
            .map(|entry| entry.id.clone())
            .collect(),
    });
}

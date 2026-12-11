//! Pure shell policy. This crate must not depend on smithay, calloop or any
//! wayland crate (R-CRATE-1).

#![warn(clippy::too_many_lines)]
#![allow(clippy::type_complexity)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::large_enum_variant)]

pub mod animation;
pub mod apps;
pub mod components;
pub mod export;
pub mod focus;
pub mod geometry;
pub mod gesture;
pub mod layout;
pub mod ops;
pub mod osk;
pub mod policy;
mod shell;
pub mod stage;
pub mod switcher;
pub mod system;
pub mod time;
pub mod ui;
pub mod virtual_pad;
pub mod window_tree;

pub use bevy_app;
pub use bevy_ecs;

pub use components::*;
pub use focus::KeyboardFocus;
pub use ops::{PendingOps, PendingTransaction, RedrawRequest};
pub use shell::{
    Configure, FrameInput, KeyModifiers, KeyOwner, OutputChange, Shell, TouchOwner, UpdateOutput,
};
pub use stage::Stage;
pub use ui::*;

pub use nekoland_config as config;

use bevy_app::{App, Plugin};
use bevy_ecs::prelude::Resource;
use bevy_ecs::prelude::on_message;

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct ShellConfig(pub config::Config);

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct ControlCenter {
    pub open: bool,
    pub progress: f64,
    pub motion: animation::ProgressSpring,
    pub page: system::QuickPage,
    pub focus: usize,
    pub focus_visible: bool,
    pub opened_by: ui::InputKind,
}
use bevy_ecs::schedule::{IntoScheduleConfigs, SystemSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum IngestSet {
    Ingest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum PolicySet {
    Input,
    Stage,
    Layout,
    Focus,
    Animate,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, SystemSet)]
pub enum ExportSet {
    Configure,
    Output,
    Damage,
}

pub struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        initialize_resources(app);
        add_messages(app);
        app.add_observer(policy::output_gesture_removed);
        configure_schedule_sets(app);
        add_ingest_systems(app);
        add_update_systems(app);
        add_post_update_systems(app);
    }
}

fn initialize_resources(app: &mut App) {
    app.init_resource::<PendingOps>()
        .init_resource::<ops::PendingConfigures>()
        .init_resource::<ops::PendingOutputChanges>()
        .init_resource::<ShellConfig>()
        .init_resource::<components::ActiveOutput>()
        .init_resource::<RedrawRequest>()
        .init_resource::<PendingTransaction>()
        .init_resource::<ops::LayoutStats>()
        .init_resource::<policy::LayoutRectDirty>()
        .init_resource::<KeyboardFocus>()
        .init_resource::<components::InputDevices>()
        .init_resource::<ControlCenter>()
        .init_resource::<components::Rotation>()
        .init_resource::<system::SystemStatus>()
        .init_resource::<system::Power>()
        .init_resource::<system::LastActivity>()
        .init_resource::<window_tree::VisibleWindowOrderCache>()
        .init_resource::<system::SessionLock>()
        .init_resource::<system::NotificationCenter>()
        .init_resource::<system::NotificationPanel>()
        .init_resource::<system::NotificationBanner>()
        .init_resource::<system::StatusBarReveal>()
        .init_resource::<system::InternalFocus>()
        .init_resource::<policy::SystemInput>()
        .init_resource::<policy::PointerGestures>()
        .init_resource::<policy::TopEdgeDwellArmed>()
        .init_resource::<apps::AppList>()
        .init_resource::<apps::Launchpad>()
        .init_resource::<components::WindowListState>()
        .init_resource::<switcher::Switcher>()
        .init_resource::<ui::Osd>()
        .init_resource::<ui::PowerMenu>()
        .init_resource::<ui::TopBarMenu>()
        .init_resource::<ui::UiPasswordDraft>()
        .init_resource::<osk::Osk>()
        .init_resource::<virtual_pad::VirtualPad>()
        .init_resource::<time::FrameClock>();
}

fn add_messages(app: &mut App) {
    app.add_message::<time::TimerFired>()
        .add_message::<policy::SystemMsg>()
        .add_message::<policy::UiActionMsg>()
        .add_message::<policy::KeyAction>()
        .add_message::<policy::UserActivity>()
        .add_message::<policy::OwnedTouch>()
        .add_message::<policy::OwnedPointer>()
        .add_message::<apps::AppListMsg>()
        .add_message::<switcher::SwitcherMsg>()
        .add_message::<policy::SwipeMsg>()
        .add_message::<policy::ClientMsg>()
        .add_message::<policy::PointerAt>()
        .add_message::<policy::KeyPress>()
        .add_message::<policy::Dismiss>()
        .add_message::<policy::AnimateForeground>()
        .add_message::<policy::StageCmd>()
        .add_message::<policy::UiMotionCmd>()
        .add_message::<policy::SystemCmd>()
        .add_message::<policy::OskCmd>()
        .add_message::<policy::VirtualPadCmd>()
        .add_message::<policy::InputCmd>()
        .add_message::<policy::LayoutCmd>();
}

fn configure_schedule_sets(app: &mut App) {
    app.configure_sets(bevy_app::PreUpdate, IngestSet::Ingest)
        .configure_sets(
            bevy_app::Update,
            (
                PolicySet::Input,
                PolicySet::Stage,
                PolicySet::Layout,
                PolicySet::Focus,
                PolicySet::Animate,
                PolicySet::System,
            )
                .chain(),
        )
        .configure_sets(
            bevy_app::PostUpdate,
            (
                PolicySet::Layout,
                ExportSet::Configure,
                ExportSet::Output,
                ExportSet::Damage,
            )
                .chain(),
        );
}

fn add_ingest_systems(app: &mut App) {
    app.add_systems(
        bevy_app::PreUpdate,
        (
            policy::ingest_power_messages,
            policy::ingest_config_messages,
            policy::ingest_rotation_messages,
            policy::ingest_input_messages,
            policy::ingest_volume_keys,
            policy::ingest_device_messages,
            policy::ingest_status_messages,
            policy::ingest_ui_messages,
            policy::ingest_fcitx_messages,
            policy::ingest_text_input_messages,
            policy::ingest_activity,
            policy::track_active_output.run_if(policy::active_output_inputs_changed),
            policy::ingest_app_list,
            policy::ingest_switcher,
            policy::ingest_client_messages,
        )
            .in_set(IngestSet::Ingest),
    );
}

fn add_update_systems(app: &mut App) {
    add_core_update_systems(app);
    add_input_update_systems(app);
    add_system_update_systems(app);
}

fn add_core_update_systems(app: &mut App) {
    app.add_systems(
        bevy_app::Update,
        (
            (
                policy::apply_rotation.run_if(policy::rotation_needs_application),
                policy::derive_decorations.run_if(policy::decoration_inputs_changed),
                policy::clear_stale_fullscreen.run_if(policy::stale_fullscreen_inputs_changed),
                policy::apply_layout_commands.run_if(on_message::<policy::LayoutCmd>),
                policy::layout_work_areas.run_if(policy::work_area_inputs_changed),
                policy::layout_windows.run_if(policy::window_layout_changed),
                policy::queue_layout_transactions,
                policy::sync_layout_rects.run_if(policy::layout_rect_inputs_changed),
                policy::layout_thumbnails.run_if(policy::thumbnail_layout_inputs_changed),
                policy::derive_window_states.run_if(policy::window_state_inputs_changed),
                window_tree::rebuild_visible_window_orders,
            )
                .chain()
                .in_set(PolicySet::Layout),
            policy::apply_stage_commands
                .run_if(on_message::<policy::StageCmd>)
                .in_set(PolicySet::Stage),
            policy::apply_ui_motion_cmds
                .run_if(on_message::<policy::UiMotionCmd>)
                .after(PolicySet::Stage)
                .before(PolicySet::Layout),
            focus::update_focus
                .run_if(policy::focus_inputs_changed)
                .in_set(PolicySet::Focus),
            (
                policy::begin_foreground_animations,
                animation::advance_visual_animations,
                policy::drive_ui_motion.run_if(policy::ui_motion_needs_tick),
                policy::tick_virtual_pad.run_if(policy::virtual_pad_needs_tick),
            )
                .chain()
                .in_set(PolicySet::Animate),
        ),
    );
}

fn add_input_update_systems(app: &mut App) {
    app.add_systems(
        bevy_app::Update,
        (
            policy::handle_key_actions.run_if(on_message::<policy::KeyAction>),
            policy::handle_key_presses.run_if(on_message::<policy::KeyPress>),
            policy::translate_ui_actions.run_if(policy::ui_action_inputs_present),
            policy::apply_virtual_pad_commands.run_if(on_message::<policy::VirtualPadCmd>),
            policy::suppress_auto_osk_while_virtual_pad_enabled,
        )
            .chain()
            .in_set(PolicySet::Input),
    )
    .add_systems(
        bevy_app::Update,
        (
            policy::process_virtual_pad_touches.run_if(on_message::<policy::OwnedTouch>),
            (policy::begin_osk_touches, policy::update_osk_touches)
                .chain()
                .run_if(on_message::<policy::OwnedTouch>),
            policy::end_thumbnail_gestures.run_if(on_message::<policy::OwnedTouch>),
            (
                policy::record_touch_contacts.before(policy::translate_ui_actions),
                policy::begin_touch_gestures.before(policy::translate_ui_actions),
                policy::update_screen_touchpad.before(policy::translate_ui_actions),
                policy::update_window_drag_touch,
                policy::update_divider_touch,
                policy::update_bottom_edge,
                policy::update_top_edge,
            )
                .chain(),
            (
                policy::update_right_edge.run_if(on_message::<policy::OwnedTouch>),
                policy::update_canvas_pan,
                policy::update_multi_finger_touch,
                policy::update_touchpad_contacts,
                policy::end_touch_gestures,
                policy::ingest_pointer_position.run_if(on_message::<policy::PointerAt>),
                policy::handle_pointer_gestures,
                policy::update_banner_hover.run_if(policy::banner_hover_inputs_changed),
            )
                .chain(),
            policy::end_osk_touches.run_if(on_message::<policy::OwnedTouch>),
            policy::handle_touchpad_swipes.run_if(on_message::<policy::SwipeMsg>),
            policy::apply_input_commands.after(policy::suppress_auto_osk_while_virtual_pad_enabled),
        )
            .chain()
            .in_set(PolicySet::Input),
    );
}

fn add_system_update_systems(app: &mut App) {
    app.add_systems(
        bevy_app::Update,
        (
            osk::apply_shell_config_system.run_if(policy::shell_config_changed),
            policy::handle_pointer_top_edge.run_if(on_message::<policy::PointerAt>),
        )
            .in_set(PolicySet::System),
    )
    .add_systems(
        bevy_app::Update,
        (
            (policy::timer_power, policy::timer_ui).chain(),
            (
                policy::timer_input,
                policy::apply_system_commands,
                policy::apply_osk_commands,
                policy::drive_output_power,
            )
                .chain(),
        )
            .chain()
            .in_set(PolicySet::System),
    );
}

fn add_post_update_systems(app: &mut App) {
    app.add_systems(
        bevy_app::PostUpdate,
        (
            ui::sync_ui_surfaces.run_if(ui::ui_surface_inputs_changed),
            ui::sync_ui_presentation.run_if(ui::ui_presentation_needs_sync),
        )
            .chain()
            .in_set(PolicySet::Layout)
            .before(ExportSet::Configure),
    )
    .add_systems(
        bevy_app::PostUpdate,
        export::export_configures
            .run_if(export::configure_export_inputs_changed)
            .in_set(ExportSet::Configure),
    )
    .add_systems(
        bevy_app::PostUpdate,
        export::export_outputs.in_set(ExportSet::Output),
    )
    .add_systems(
        bevy_app::PostUpdate,
        export::export_damage
            .run_if(export::export_damage_inputs_changed)
            .in_set(ExportSet::Damage),
    );
}

pub fn shell_app() -> App {
    let mut app = App::new();
    app.add_plugins(ShellPlugin);
    app
}

#[cfg(test)]
mod tests {
    #[test]
    fn shell_app_updates_without_external_resources() {
        let mut app = super::shell_app();
        app.finish();
        app.cleanup();
        app.update();
    }
}

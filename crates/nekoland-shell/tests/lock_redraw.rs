use nekoland_shell::{
    FrameInput, Shell, UpdateOutput,
    components::*,
    geometry::{Point, Scale120, Size},
    policy::{ClientMsg, LockMsg, SystemMsg},
};

fn make_shell() -> (Shell, bevy_ecs::entity::Entity, bevy_ecs::entity::Entity) {
    let mut shell = Shell::new(
        nekoland_config::Config::default(),
        nekoland_shell::osk::OskState::default(),
        Vec::new(),
        nekoland_shell::time::ClockMode::Manual,
    );
    let output = shell.spawn_output(
        OutputInfo {
            name: "test".to_owned(),
            make: String::new(),
            model: String::new(),
            size_mm: (0, 0),
            internal: true,
            enabled: true,
        },
        OutputMode {
            size_px: Size::new(800.0, 600.0),
            refresh_mhz: 60_000,
            scale: Scale120::ONE,
            transform: nekoland_config::Transform::Normal,
        },
        Point::ZERO,
    );
    let window = shell.spawn_window();
    shell.send(ClientMsg::Mapped(window));
    (shell, output, window)
}

#[test]
fn locked_canvas_does_not_toggle_suspended_every_frame() {
    let (mut shell, _output, window) = make_shell();
    let mut out = UpdateOutput::default();
    shell.update(&FrameInput::default(), &mut out);
    shell.send(SystemMsg::Lock(LockMsg::Locked));
    shell.update(&FrameInput::default(), &mut out);
    let first: TargetStates = *shell.world().get::<TargetStates>(window).unwrap();
    assert!(first.suspended);
    for _ in 0..4 {
        shell.update(&FrameInput::default(), &mut out);
        let states: TargetStates = *shell.world().get::<TargetStates>(window).unwrap();
        assert_eq!(
            out.redraw,
            Vec::<bevy_ecs::entity::Entity>::new(),
            "locked idle frame queued redraw"
        );
        assert!(states.suspended);
    }
}

#[test]
fn power_off_canvas_does_not_toggle_suspended_every_frame() {
    let (mut shell, _output, window) = make_shell();
    let mut out = UpdateOutput::default();
    shell.update(&FrameInput::default(), &mut out);
    shell.send(SystemMsg::Lid(true));
    shell.update(&FrameInput::default(), &mut out);
    for _ in 0..4 {
        shell.update(&FrameInput::default(), &mut out);
        let states: TargetStates = *shell.world().get::<TargetStates>(window).unwrap();
        assert_eq!(
            out.redraw,
            Vec::<bevy_ecs::entity::Entity>::new(),
            "off idle frame queued redraw"
        );
        assert!(states.suspended);
    }
}

use nekoland_ipc::{Command, Request, Response};

#[test]
fn stage_command_uses_action_tag() {
    let request = Request {
        id: 1,
        cmd: Command::Stage(nekoland_ipc::StageCommand::Split {
            first: 10,
            second: 20,
            ratio: None,
        }),
    };
    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["cmd"], "stage");
    assert_eq!(value["action"], "split");
    assert_eq!(value["first"], 10);
}

#[test]
fn window_targets_do_not_collide_with_request_id() {
    let request = Request {
        id: 1,
        cmd: Command::Stage(nekoland_ipc::StageCommand::Single { id: 42 }),
    };
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(
        text,
        r#"{"id":1,"cmd":"stage","action":"single","window":42}"#
    );
    let decoded: Request = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded, request);
}

#[test]
fn response_result_round_trip() {
    let response = Response::ok(5, serde_json::json!({"version": "0.1.0"}));
    let text = serde_json::to_string(&response).unwrap();
    let decoded: Response = serde_json::from_str(&text).unwrap();
    assert_eq!(decoded, response);
}

#[test]
fn launchpad_and_pointer_swipe_commands_round_trip() {
    let launchpad = Request {
        id: 2,
        cmd: Command::Launchpad {
            action: nekoland_ipc::LaunchpadCommand::Toggle,
        },
    };
    let text = serde_json::to_string(&launchpad).unwrap();
    assert_eq!(text, r#"{"id":2,"cmd":"launchpad","action":"toggle"}"#);
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), launchpad);

    let swipe = Request {
        id: 3,
        cmd: Command::Inject(nekoland_ipc::InjectCommand::Pointer(
            nekoland_ipc::PointerCommand::SwipeBegin { fingers: 4 },
        )),
    };
    let text = serde_json::to_string(&swipe).unwrap();
    assert_eq!(
        text,
        r#"{"id":3,"cmd":"inject","device":"pointer","act":"swipe-begin","fingers":4}"#
    );
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), swipe);
}

#[test]
fn stage_canvas_round_trip() {
    let request = Request {
        id: 4,
        cmd: Command::Stage(nekoland_ipc::StageCommand::Canvas),
    };
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(text, r#"{"id":4,"cmd":"stage","action":"canvas"}"#);
}

use super::*;
use nekoland_shell::geometry::Size as ShellSize;
use smithay::{
    backend::input::{Device as InputDevice, DeviceCapability},
    utils::{Size, Transform},
};

pub(super) fn transform_from_config(transform: nekoland_config::Transform) -> Transform {
    match transform {
        nekoland_config::Transform::Normal => Transform::Normal,
        nekoland_config::Transform::Rotate90 => Transform::_90,
        nekoland_config::Transform::Rotate180 => Transform::_180,
        nekoland_config::Transform::Rotate270 => Transform::_270,
        nekoland_config::Transform::Flipped => Transform::Flipped,
        nekoland_config::Transform::Flipped90 => Transform::Flipped90,
        nekoland_config::Transform::Flipped180 => Transform::Flipped180,
        nekoland_config::Transform::Flipped270 => Transform::Flipped270,
    }
}

fn is_letter_keyboard(device: &smithay::reexports::input::Device) -> bool {
    const KEY_A: u32 = 30;
    letter_keyboard_candidate(
        InputDevice::has_capability(device, DeviceCapability::Keyboard),
        InputDevice::has_capability(device, DeviceCapability::Touch),
        device.keyboard_has_key(KEY_A).unwrap_or(false),
    )
}

fn letter_keyboard_candidate(has_keyboard: bool, has_touch: bool, has_letter_key: bool) -> bool {
    has_keyboard && !has_touch && has_letter_key
}

fn logical_size_i32(size: ShellSize) -> Size<i32, smithay::utils::Logical> {
    Size::from((
        size.width.round().max(1.0) as i32,
        size.height.round().max(1.0) as i32,
    ))
}

fn tablet_axis_frame<B, E>(event: &E) -> smithay::input::tablet::tool::AxisFrame
where
    B: smithay::backend::input::InputBackend,
    E: smithay::backend::input::TabletToolEvent<B>,
{
    smithay::input::tablet::tool::AxisFrame {
        pressure: event.pressure_has_changed().then(|| event.pressure()),
        distance: event.distance_has_changed().then(|| event.distance()),
        tilt: event.tilt_has_changed().then(|| event.tilt()),
        rotation: event.rotation_has_changed().then(|| event.rotation()),
        slider: event.slider_has_changed().then(|| event.slider_position()),
        wheel: event
            .wheel_has_changed()
            .then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
    }
}
impl Nekoland {
    pub fn on_libinput_event(
        &mut self,
        event: smithay::backend::input::InputEvent<
            smithay::backend::libinput::LibinputInputBackend,
        >,
    ) {
        use smithay::backend::input::InputEvent;
        tracing::trace!(
            kind = crate::backend::tty::input_event_kind(&event),
            "libinput event"
        );
        self.note_activity();
        match event {
            InputEvent::DeviceAdded { device } => self.on_device_added(device),
            InputEvent::DeviceRemoved { device } => self.on_device_removed(device),
            InputEvent::Keyboard { event } => self.on_keyboard_event(event),
            InputEvent::PointerMotion { .. }
            | InputEvent::PointerMotionAbsolute { .. }
            | InputEvent::PointerButton { .. }
            | InputEvent::PointerAxis { .. } => self.on_pointer_event(event),
            InputEvent::TouchDown { .. }
            | InputEvent::TouchMotion { .. }
            | InputEvent::TouchUp { .. }
            | InputEvent::TouchCancel { .. }
            | InputEvent::TouchFrame { .. } => self.on_touch_event(event),
            InputEvent::GestureSwipeBegin { event } => self.on_gesture_swipe_begin(&event),
            InputEvent::GestureSwipeUpdate { event } => self.on_gesture_swipe_update(&event),
            InputEvent::GestureSwipeEnd { event } => self.on_gesture_swipe_end(&event),
            InputEvent::GesturePinchBegin { event } => self.on_gesture_pinch_begin(&event),
            InputEvent::GesturePinchUpdate { event } => self.on_gesture_pinch_update(&event),
            InputEvent::GesturePinchEnd { event } => self.on_gesture_pinch_end(&event),
            InputEvent::SwitchToggle { event } => self.on_switch_event(event),
            InputEvent::TabletToolProximity { event } => {
                self.on_tablet_proximity::<smithay::backend::libinput::LibinputInputBackend>(
                    &event,
                );
            }
            InputEvent::TabletToolAxis { event } => {
                self.on_tablet_axis::<smithay::backend::libinput::LibinputInputBackend>(&event);
            }
            InputEvent::TabletToolTip { event } => {
                self.on_tablet_tip::<smithay::backend::libinput::LibinputInputBackend>(&event);
            }
            InputEvent::TabletToolButton { event } => {
                self.on_tablet_button::<smithay::backend::libinput::LibinputInputBackend>(&event);
            }
            _ => {}
        }
    }

    fn config_input(&self) -> nekoland_config::InputConfig {
        self.shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.input.clone())
            .unwrap_or_default()
    }

    /// Resolve `[input.tablet].output`: configured name, then the internal
    /// output, then the first output (05 §8).
    fn tablet_output_for(&self, input: &nekoland_config::InputConfig) -> Option<Entity> {
        self.outputs
            .output_entities
            .get(&input.tablet.output)
            .copied()
            .or_else(|| {
                self.outputs.iter().find_map(|(entity, _)| {
                    self.shell
                        .world()
                        .get::<nekoland_shell::components::OutputInfo>(*entity)
                        .filter(|info| info.internal)
                        .map(|_| *entity)
                })
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
    }

    fn touch_output(&self) -> Option<Entity> {
        let output = self
            .shell
            .world()
            .get_resource::<nekoland_shell::ShellConfig>()
            .map(|config| config.0.input.touchscreen.output.clone())
            .unwrap_or_else(|| "internal".to_owned());
        self.outputs
            .output_entities
            .get(&output)
            .copied()
            .or_else(|| {
                self.outputs.iter().find_map(|(entity, _)| {
                    self.shell
                        .world()
                        .get::<nekoland_shell::components::OutputInfo>(*entity)
                        .filter(|info| info.internal)
                        .map(|_| *entity)
                })
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
    }

    fn on_device_added(&mut self, mut device: smithay::reexports::input::Device) {
        use smithay::backend::input::Device as InputDevice;
        use smithay::reexports::input::DeviceCapability;

        let output = self.touch_output();
        if is_letter_keyboard(&device) {
            self.shell
                .send(nekoland_shell::policy::SystemMsg::InputDevice(
                    nekoland_shell::policy::InputDeviceMsg::KeyboardAdded(device.id()),
                ));
        }
        if device.has_capability(DeviceCapability::Pointer) {
            self.apply_input_device_config(&mut device);
            self.libinput_devices.insert(device.id(), device.clone());
            self.shell
                .send(nekoland_shell::policy::SystemMsg::InputDevice(
                    nekoland_shell::policy::InputDeviceMsg::PointerAdded,
                ));
        }
        if device.has_capability(DeviceCapability::Touch)
            && let Some(output) = output
        {
            if let Some(path) = InputDevice::syspath(&device) {
                self.touch_device_outputs.insert(path, output);
            }
            self.shell
                .send(nekoland_shell::policy::SystemMsg::InputDevice(
                    nekoland_shell::policy::InputDeviceMsg::TouchscreenAdded {
                        device: device.id(),
                        output,
                    },
                ));
        }
        if device.has_capability(DeviceCapability::TabletTool) {
            self.shell
                .send(nekoland_shell::policy::SystemMsg::InputDevice(
                    nekoland_shell::policy::InputDeviceMsg::TabletToolAdded(device.id()),
                ));
            use smithay::input::tablet::{TabletDescriptor, TabletSeatTrait};
            let descriptor = TabletDescriptor::from(&device);
            let seat = self.seat.tablet_seat();
            let tablet = seat.add_wp_tablet(&self.dh.clone(), &descriptor);
            self.tablet_devices.push(tablet);
        }
    }

    fn on_device_removed(&mut self, device: smithay::reexports::input::Device) {
        use smithay::backend::input::Device as InputDevice;
        use smithay::reexports::input::DeviceCapability;

        let touch_output = self
            .shell
            .world()
            .get_resource::<nekoland_shell::components::InputDevices>()
            .and_then(|devices| devices.touchscreens.get(&device.id()).copied());
        self.shell
            .send(nekoland_shell::policy::SystemMsg::InputDevice(
                nekoland_shell::policy::InputDeviceMsg::Removed {
                    device: device.id(),
                    was_touchscreen: touch_output,
                },
            ));
        if let Some(output) = touch_output {
            let _ = output;
        }
        self.libinput_devices.remove(&device.id());
        if let Some(path) = InputDevice::syspath(&device) {
            self.touch_device_outputs.remove(&path);
        }
        if device.has_capability(DeviceCapability::TabletTool) {
            use smithay::input::tablet::TabletSeatTrait;
            self.seat.tablet_seat().clear_tablets();
            self.tablet_devices.clear();
        }
    }

    fn apply_input_device_config(&mut self, device: &mut smithay::reexports::input::Device) {
        let input = self.config_input();
        let kind =
            crate::bridge::PointerKind::from_tap_finger_count(device.config_tap_finger_count());
        apply_device_settings(device, kind, &input);
    }

    fn pointer_scroll_factor(&self, device: &smithay::reexports::input::Device) -> f64 {
        let input = self.config_input();
        let kind =
            crate::bridge::PointerKind::from_tap_finger_count(device.config_tap_finger_count());
        crate::bridge::scroll_factor_for(kind, &input)
    }

    pub(crate) fn apply_libinput_config(&mut self, input: &nekoland_config::InputConfig) {
        let mut devices: Vec<_> = self.libinput_devices.values().cloned().collect();
        for device in &mut devices {
            let kind =
                crate::bridge::PointerKind::from_tap_finger_count(device.config_tap_finger_count());
            apply_device_settings(device, kind, input);
        }
        // 10 §2: `[input.touchscreen].output` also follows a reload for touch
        // events that already have a per-device mapping cached.
        let output = self.touch_output();
        if let Some(output) = output {
            let paths: Vec<std::path::PathBuf> =
                self.touch_device_outputs.keys().cloned().collect();
            for path in paths {
                self.touch_device_outputs.insert(path, output);
            }
        }
    }

    fn on_keyboard_event(
        &mut self,
        event: <smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::KeyboardKeyEvent,
    ) {
        use smithay::backend::input::{Event, KeyboardKeyEvent};
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        self.last_input_serial = Some(serial);
        keyboard.input(
            self,
            event.key_code(),
            event.state(),
            serial,
            event.time(),
            |state, modifiers, keysym| {
                if crate::bridge::handle_key_binding(state, modifiers, &keysym, event.state()) {
                    smithay::input::keyboard::FilterResult::Intercept(())
                } else {
                    smithay::input::keyboard::FilterResult::Forward
                }
            },
        );
    }

    fn on_pointer_event(
        &mut self,
        event: smithay::backend::input::InputEvent<
            smithay::backend::libinput::LibinputInputBackend,
        >,
    ) {
        use smithay::backend::input::{
            AbsolutePositionEvent, Axis, ButtonState, InputEvent, PointerAxisEvent,
            PointerButtonEvent, PointerMotionEvent,
        };
        match event {
            InputEvent::PointerMotion { event } => {
                let location =
                    self.pointer_location + ShellPoint::new(event.delta_x(), event.delta_y());
                let output = self
                    .pointer_output
                    .or_else(|| {
                        self.shell
                            .world()
                            .get_resource::<nekoland_shell::components::ActiveOutput>()
                            .and_then(|active| active.0)
                    })
                    .or_else(|| self.outputs.first().map(|(entity, _)| *entity));
                let Some(output) = output else {
                    return;
                };
                self.pointer_output = Some(output);
                self.pointer_visible = true;
                if let Some(pointer) = self.seat.get_pointer() {
                    crate::bridge::inject_pointer_motion(
                        self, &pointer, output, location.x, location.y,
                    );
                }
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let Some((output, size, transform)) = self.first_output_geometry() else {
                    return;
                };
                self.pointer_output = Some(output);
                self.pointer_visible = true;
                let target = transform.invert().transform_size(logical_size_i32(size));
                let position = event.position_transformed(target);
                let position = transform.transform_point_in(position, &target.to_f64());
                if let Some(pointer) = self.seat.get_pointer() {
                    crate::bridge::inject_pointer_motion(
                        self, &pointer, output, position.x, position.y,
                    );
                }
            }
            InputEvent::PointerButton { event } => {
                let button = match event.button_code() {
                    0x110 => "left",
                    0x111 => "right",
                    0x112 => "middle",
                    _ => return,
                };
                let action = match event.state() {
                    ButtonState::Pressed => nekoland_ipc::ButtonAction::Press,
                    ButtonState::Released => nekoland_ipc::ButtonAction::Release,
                };
                let output = self.pointer_output.and_then(|output| {
                    self.outputs
                        .iter()
                        .find(|(entity, _)| *entity == output)
                        .map(|(entity, _)| *entity)
                });
                let Some(output) = output else {
                    return;
                };
                if let Some(pointer) = self.seat.get_pointer() {
                    let _ = crate::bridge::inject_pointer_button(
                        self, &pointer, output, button, action,
                    );
                }
            }
            InputEvent::PointerAxis { event } => {
                // `amount()` (finger/continuous) and `amount_v120()`
                // (wheel/wheel-tilt) are alternative representations of the
                // same scroll. Never add them together.
                let factor = {
                    use smithay::backend::input::Event;
                    self.pointer_scroll_factor(&event.device())
                };
                let dx = axis_delta(
                    event.amount(Axis::Horizontal),
                    event.amount_v120(Axis::Horizontal),
                ) * factor;
                let dy = axis_delta(
                    event.amount(Axis::Vertical),
                    event.amount_v120(Axis::Vertical),
                ) * factor;
                let output = self
                    .pointer_output
                    .or_else(|| self.outputs.first().map(|(entity, _)| *entity));
                let Some(output) = output else {
                    return;
                };
                if let Some(pointer) = self.seat.get_pointer() {
                    crate::bridge::inject_pointer_axis(self, &pointer, output, dx, dy);
                }
            }
            _ => {}
        }
    }

    fn on_touch_event(
        &mut self,
        event: smithay::backend::input::InputEvent<
            smithay::backend::libinput::LibinputInputBackend,
        >,
    ) {
        use smithay::backend::input::{InputEvent, TouchEvent};
        match event {
            InputEvent::TouchDown { event } => {
                let Some((output, position)) = self.map_touch_position(&event) else {
                    return;
                };
                let _ = crate::bridge::touch_down_on(
                    self,
                    output,
                    i32::from(event.slot()).max(0) as u32,
                    position.x,
                    position.y,
                );
            }
            InputEvent::TouchMotion { event } => {
                let Some((output, position)) = self.map_touch_position(&event) else {
                    return;
                };
                let _ = crate::bridge::touch_motion_on(
                    self,
                    output,
                    i32::from(event.slot()).max(0) as u32,
                    position.x,
                    position.y,
                );
            }
            InputEvent::TouchUp { event } => {
                let slot = i32::from(event.slot()).max(0) as u32;
                let output = self.touch_outputs.get(&slot).copied();
                if let Some(output) = output {
                    let _ = crate::bridge::touch_up_on(self, output, slot);
                }
            }
            InputEvent::TouchCancel { .. } => {
                if let Some(handle) = self.seat.get_touch() {
                    crate::bridge::touch_cancel_all(self, &handle);
                }
            }
            InputEvent::TouchFrame { .. } => {
                if let Some(handle) = self.seat.get_touch() {
                    handle.frame(self);
                }
            }
            _ => {}
        }
    }

    fn gesture_time(&mut self) -> smithay::backend::input::InputTime {
        smithay::backend::input::InputTime::from_millis(millis_u32(self.clock_now()))
    }

    fn gesture_serial(&mut self) -> Serial {
        let serial = Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        serial
    }

    fn system_swipe_output(&self) -> Option<Entity> {
        self.pointer_output
            .filter(|output| self.outputs.iter().any(|(entity, _)| *entity == *output))
            .or_else(|| {
                self.shell
                    .world()
                    .get_resource::<nekoland_shell::components::ActiveOutput>()
                    .and_then(|active| active.0)
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
    }

    fn on_gesture_swipe_begin(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GestureSwipeBeginEvent,
    ) {
        use smithay::backend::input::GestureBeginEvent;
        let fingers = event.fingers();
        self.input.swipe_fingers = fingers;
        if fingers >= 3 {
            if let Some(output) = self.system_swipe_output() {
                self.shell
                    .send(nekoland_shell::policy::SwipeMsg::Begin { output, fingers });
            }
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GestureSwipeBeginEvent {
            serial: self.gesture_serial(),
            time: self.gesture_time(),
            fingers,
        };
        pointer.gesture_swipe_begin(self, &event);
    }

    fn on_gesture_swipe_update(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GestureSwipeUpdateEvent,
    ) {
        use smithay::backend::input::GestureSwipeUpdateEvent;
        let dx = event.delta_x();
        let dy = event.delta_y();
        if self.input.swipe_fingers >= 3 {
            self.shell.send(nekoland_shell::policy::SwipeMsg::Update {
                dx,
                dy,
                time: self.clock_now(),
            });
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GestureSwipeUpdateEvent {
            time: self.gesture_time(),
            delta: Point::<f64, Logical>::from((dx, dy)),
        };
        pointer.gesture_swipe_update(self, &event);
    }

    fn on_gesture_swipe_end(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GestureSwipeEndEvent,
    ) {
        use smithay::backend::input::GestureEndEvent;
        let fingers = self.input.swipe_fingers;
        self.input.swipe_fingers = 0;
        if fingers >= 3 {
            self.shell.send(nekoland_shell::policy::SwipeMsg::End {
                cancelled: event.cancelled(),
            });
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GestureSwipeEndEvent {
            serial: self.gesture_serial(),
            time: self.gesture_time(),
            cancelled: event.cancelled(),
        };
        pointer.gesture_swipe_end(self, &event);
    }

    fn on_gesture_pinch_begin(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GesturePinchBeginEvent,
    ) {
        use smithay::backend::input::GestureBeginEvent;
        self.input.pinch_fingers = event.fingers();
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GesturePinchBeginEvent {
            serial: self.gesture_serial(),
            time: self.gesture_time(),
            fingers: self.input.pinch_fingers,
        };
        pointer.gesture_pinch_begin(self, &event);
    }

    fn on_gesture_pinch_update(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GesturePinchUpdateEvent,
    ) {
        use smithay::backend::input::GesturePinchUpdateEvent;
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GesturePinchUpdateEvent {
            time: self.gesture_time(),
            delta: Point::<f64, Logical>::from((event.delta_x(), event.delta_y())),
            scale: event.scale(),
            rotation: event.rotation(),
        };
        pointer.gesture_pinch_update(self, &event);
    }

    fn on_gesture_pinch_end(
        &mut self,
        event: &<smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::GesturePinchEndEvent,
    ) {
        use smithay::backend::input::GestureEndEvent;
        self.input.pinch_fingers = 0;
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let event = smithay::input::pointer::GesturePinchEndEvent {
            serial: self.gesture_serial(),
            time: self.gesture_time(),
            cancelled: event.cancelled(),
        };
        pointer.gesture_pinch_end(self, &event);
    }

    fn on_switch_event(
        &mut self,
        event: <smithay::backend::libinput::LibinputInputBackend as smithay::backend::input::InputBackend>::SwitchToggleEvent,
    ) {
        use smithay::{
            backend::input::{SwitchState, SwitchToggleEvent},
            reexports::input::event::switch::Switch,
        };
        let command = match (event.switch(), event.state()) {
            (Some(Switch::TabletMode), SwitchState::On) => {
                Some(nekoland_ipc::SwitchCommand::TabletMode { on: true })
            }
            (Some(Switch::TabletMode), SwitchState::Off) => {
                Some(nekoland_ipc::SwitchCommand::TabletMode { on: false })
            }
            (Some(Switch::Lid), SwitchState::On) => {
                Some(nekoland_ipc::SwitchCommand::Lid { closed: true })
            }
            (Some(Switch::Lid), SwitchState::Off) => {
                Some(nekoland_ipc::SwitchCommand::Lid { closed: false })
            }
            _ => None,
        };
        if let Some(command) = command {
            let _ = crate::bridge::process_input_event(
                self,
                nekoland_ipc::InjectCommand::Switch(command),
            );
        }
    }

    fn first_output_geometry(&self) -> Option<(Entity, ShellSize, Transform)> {
        let (entity, _) = self.outputs.first()?;
        let mode = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(*entity)?;
        Some((
            *entity,
            mode.logical_size(),
            transform_from_config(mode.transform),
        ))
    }

    fn output_geometry(&self, entity: Entity) -> Option<(ShellSize, Transform)> {
        let mode = self
            .shell
            .world()
            .get::<nekoland_shell::components::OutputMode>(entity)?;
        Some((mode.logical_size(), transform_from_config(mode.transform)))
    }

    fn default_touch_output(&self) -> Entity {
        self.pointer_output
            .filter(|output| self.outputs.iter().any(|(entity, _)| *entity == *output))
            .or_else(|| {
                self.shell
                    .world()
                    .get_resource::<nekoland_shell::components::ActiveOutput>()
                    .and_then(|active| active.0)
            })
            .or_else(|| {
                self.outputs.iter().find_map(|(entity, _)| {
                    self.shell
                        .world()
                        .get::<nekoland_shell::components::OutputInfo>(*entity)
                        .filter(|info| info.internal)
                        .map(|_| *entity)
                })
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
            .unwrap_or(Entity::PLACEHOLDER)
    }

    fn map_touch_position<B, E>(&self, event: &E) -> Option<(Entity, ShellPoint)>
    where
        B: smithay::backend::input::InputBackend,
        E: smithay::backend::input::AbsolutePositionEvent<B>,
    {
        use smithay::backend::input::Device as InputDevice;

        let device = event.device();
        let is_tablet = InputDevice::has_capability(
            &device,
            smithay::backend::input::DeviceCapability::TabletTool,
        );
        let output = if is_tablet {
            InputDevice::syspath(&device)
                .and_then(|path| self.touch_device_outputs.get(&path).copied())
                .or_else(|| self.tablet_output_for(&self.config_input()))
                .unwrap_or_else(|| self.default_touch_output())
        } else {
            InputDevice::syspath(&device)
                .and_then(|path| self.touch_device_outputs.get(&path).copied())
                .unwrap_or_else(|| self.default_touch_output())
        };
        let (size, transform) = self.output_geometry(output)?;
        let target = transform.invert().transform_size(logical_size_i32(size));
        let position = event.position_transformed(target);
        let position = transform.transform_point_in(position, &target.to_f64());
        Some((output, ShellPoint::new(position.x, position.y)))
    }

    fn on_tablet_proximity<B>(&mut self, event: &B::TabletToolProximityEvent)
    where
        B: smithay::backend::input::InputBackend,
    {
        use smithay::{
            backend::input::{
                Event as InputEventTrait, ProximityState, TabletToolEvent, TabletToolProximityEvent,
            },
            input::tablet::{
                TabletDescriptor, TabletSeatTrait,
                tool::{ProximityInEvent, ProximityOutEvent},
            },
        };
        let Some((output, position)) = self.map_touch_position(event) else {
            return;
        };
        self.tablet_position = position;
        self.tablet_output = Some(output);
        self.tablet_internal = self.tablet_point_is_internal(output, position);
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        self.last_input_serial = Some(serial);
        let device = event.device();
        let tablet_descriptor = TabletDescriptor::from(&device);
        let seat = self.seat.tablet_seat();
        let tool_descriptor = event.tool();
        let tool = seat
            .get_tool(&tool_descriptor)
            .unwrap_or_else(|| seat.add_wp_tool(self, &self.dh.clone(), &tool_descriptor));
        let tablet = seat
            .get_tablet(&tablet_descriptor)
            .or_else(|| self.tablet_devices.first().cloned());
        match event.state() {
            ProximityState::In => {
                if self.tablet_internal {
                    self.tablet_touch_active = false;
                } else if let Some(tablet) = tablet {
                    let focus = crate::bridge::tablet_focus_under(self, output, position);
                    tool.proximity_in(
                        self,
                        focus,
                        tablet,
                        &ProximityInEvent {
                            location: smithay::utils::Point::from((position.x, position.y)),
                            axis: Some(tablet_axis_frame(event)),
                            serial,
                            time: event.time(),
                        },
                    );
                }
            }
            ProximityState::Out => {
                if self.tablet_touch_active {
                    let output = self.tablet_output();
                    let _ = crate::bridge::touch_up_on(self, output, 0);
                    self.tablet_touch_active = false;
                }
                tool.proximity_out(
                    self,
                    &ProximityOutEvent {
                        serial,
                        time: event.time(),
                    },
                );
            }
        }
        tool.frame(self, event.time());
    }

    fn on_tablet_axis<B>(&mut self, event: &B::TabletToolAxisEvent)
    where
        B: smithay::backend::input::InputBackend,
    {
        use smithay::{
            backend::input::{Event as InputEventTrait, TabletToolEvent},
            input::tablet::{TabletSeatTrait, tool::MotionEvent},
        };
        let Some((output, position)) = self.map_touch_position(event) else {
            return;
        };
        self.tablet_position = position;
        self.tablet_output = Some(output);
        self.tablet_internal = self.tablet_point_is_internal(output, position);
        if self.tablet_touch_active {
            let _ = crate::bridge::touch_motion_on(self, output, 0, position.x, position.y);
            return;
        }
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        let tool_descriptor = event.tool();
        let seat = self.seat.tablet_seat();
        let Some(tool) = seat.get_tool(&tool_descriptor) else {
            return;
        };
        let focus = if self.tablet_internal {
            None
        } else {
            crate::bridge::tablet_focus_under(self, output, position)
        };
        tool.axis(self, tablet_axis_frame(event));
        tool.motion(
            self,
            focus,
            &MotionEvent {
                location: smithay::utils::Point::from((position.x, position.y)),
                serial,
                time: event.time(),
            },
        );
        tool.frame(self, event.time());
    }

    fn on_tablet_tip<B>(&mut self, event: &B::TabletToolTipEvent)
    where
        B: smithay::backend::input::InputBackend,
    {
        use smithay::{
            backend::input::{
                Event as InputEventTrait, TabletToolEvent, TabletToolTipEvent, TabletToolTipState,
            },
            input::tablet::{
                TabletSeatTrait,
                tool::{DownEvent, UpEvent},
            },
        };
        let Some((output, position)) = self.map_touch_position(event) else {
            return;
        };
        self.tablet_position = position;
        self.tablet_internal = self.tablet_point_is_internal(output, position);
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        self.last_input_serial = Some(serial);
        if self.tablet_internal {
            let command = match event.tip_state() {
                TabletToolTipState::Down => {
                    self.tablet_touch_active = true;
                    nekoland_ipc::TouchCommand::Down {
                        slot: 0,
                        x: position.x,
                        y: position.y,
                    }
                }
                TabletToolTipState::Up => {
                    self.tablet_touch_active = false;
                    nekoland_ipc::TouchCommand::Up { slot: 0 }
                }
            };
            let _ = crate::bridge::process_input_event(
                self,
                nekoland_ipc::InjectCommand::Touch(command),
            );
            return;
        }
        let tool_descriptor = event.tool();
        let seat = self.seat.tablet_seat();
        let Some(tool) = seat.get_tool(&tool_descriptor) else {
            return;
        };
        match event.tip_state() {
            TabletToolTipState::Down => tool.down(
                self,
                &DownEvent {
                    serial,
                    time: event.time(),
                },
            ),
            TabletToolTipState::Up => tool.up(
                self,
                &UpEvent {
                    serial,
                    time: event.time(),
                },
            ),
        }
        tool.frame(self, event.time());
    }

    pub(crate) fn process_tablet_command(
        &mut self,
        command: nekoland_ipc::TabletCommand,
    ) -> Result<(), String> {
        use smithay::input::tablet::TabletSeatTrait;

        let Some(output) = self.system_swipe_output() else {
            return Err("no outputs".to_owned());
        };
        let tool_descriptor = self.ensure_injected_tablet()?;
        let seat = self.seat.tablet_seat();
        let Some(tablet) = self.injected_tablet.clone() else {
            return Err("failed to create test tablet".to_owned());
        };
        let tool = seat
            .get_tool(&tool_descriptor)
            .unwrap_or_else(|| seat.add_wp_tool(self, &self.dh.clone(), &tool_descriptor));
        let time = smithay::backend::input::InputTime::from_millis(
            self.clock_now().as_millis().min(u32::MAX as u128) as u32,
        );

        match command {
            nekoland_ipc::TabletCommand::ProximityIn { x, y } => {
                self.tablet_proximity_in(output, tablet, &tool, time, ShellPoint::new(x, y))?;
            }
            nekoland_ipc::TabletCommand::Motion {
                x,
                y,
                pressure,
                tilt_x,
                tilt_y,
            } => {
                self.tablet_motion(
                    output,
                    &tool,
                    time,
                    ShellPoint::new(x, y),
                    pressure,
                    (tilt_x, tilt_y),
                )?;
            }
            nekoland_ipc::TabletCommand::TipDown => self.tablet_tip_down(&tool, time)?,
            nekoland_ipc::TabletCommand::TipUp => self.tablet_tip_up(&tool, time)?,
            nekoland_ipc::TabletCommand::Button { button, pressed } => {
                self.tablet_button(&tool, time, button, pressed)?;
            }
            nekoland_ipc::TabletCommand::ProximityOut => {
                self.tablet_proximity_out(&tool, time);
            }
        }
        Ok(())
    }

    fn tablet_serial(&mut self) -> smithay::utils::Serial {
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        self.last_input_serial = Some(serial);
        serial
    }

    fn tablet_proximity_in(
        &mut self,
        output: Entity,
        tablet: smithay::input::tablet::Tablet,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
        position: ShellPoint,
    ) -> Result<(), String> {
        use smithay::input::tablet::tool::{AxisFrame, ProximityInEvent};
        use smithay::utils::Point;

        if self.tablet_tool_in_proximity {
            return Err("tablet tool is already in proximity".to_owned());
        }
        self.tablet_position = position;
        self.tablet_output = Some(output);
        self.tablet_internal = self.tablet_point_is_internal(output, position);
        let serial = self.tablet_serial();
        if self.tablet_internal {
            return Ok(());
        }
        let focus = crate::bridge::tablet_focus_under(self, output, position);
        tool.proximity_in(
            self,
            focus,
            tablet,
            &ProximityInEvent {
                location: Point::from((position.x, position.y)),
                axis: Some(AxisFrame::default()),
                serial,
                time,
            },
        );
        self.tablet_tool_in_proximity = true;
        tool.frame(self, time);
        Ok(())
    }

    fn tablet_motion(
        &mut self,
        output: Entity,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
        position: ShellPoint,
        pressure: f64,
        tilt: (f64, f64),
    ) -> Result<(), String> {
        use smithay::input::tablet::tool::{AxisFrame, MotionEvent};
        use smithay::utils::Point;

        if !self.tablet_tool_in_proximity && !self.tablet_touch_active {
            return Err("tablet tool is not in proximity".to_owned());
        }
        self.tablet_position = position;
        self.tablet_output = Some(output);
        self.tablet_internal = self.tablet_point_is_internal(output, position);
        if self.tablet_touch_active {
            return crate::bridge::touch_motion_on(self, output, 0, position.x, position.y);
        }
        if self.tablet_internal {
            return Ok(());
        }
        let serial = self.tablet_serial();
        let focus = crate::bridge::tablet_focus_under(self, output, position);
        tool.axis(
            self,
            AxisFrame {
                pressure: Some(pressure.clamp(0.0, 1.0)),
                tilt: Some(tilt),
                ..Default::default()
            },
        );
        tool.motion(
            self,
            focus,
            &MotionEvent {
                location: Point::from((position.x, position.y)),
                serial,
                time,
            },
        );
        tool.frame(self, time);
        Ok(())
    }

    fn tablet_tip_down(
        &mut self,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
    ) -> Result<(), String> {
        use smithay::input::tablet::tool::DownEvent;

        tracing::debug!(
            internal = self.tablet_internal,
            proximity = self.tablet_tool_in_proximity,
            "tablet tip down"
        );
        if self.tablet_touch_active {
            return Err("tablet tip is already down".to_owned());
        }
        if !self.tablet_tool_in_proximity && !self.tablet_internal {
            return Err("tablet tool is not in proximity".to_owned());
        }
        let serial = self.tablet_serial();
        if self.tablet_internal {
            self.tablet_touch_active = true;
            return crate::bridge::touch_down_on(
                self,
                self.tablet_output(),
                0,
                self.tablet_position.x,
                self.tablet_position.y,
            );
        }
        tool.down(self, &DownEvent { serial, time });
        self.tablet_tip_down = true;
        tool.frame(self, time);
        Ok(())
    }

    fn tablet_tip_up(
        &mut self,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
    ) -> Result<(), String> {
        use smithay::input::tablet::tool::UpEvent;

        tracing::debug!(
            internal = self.tablet_internal,
            proximity = self.tablet_tool_in_proximity,
            touch = self.tablet_touch_active,
            tip = self.tablet_tip_down,
            "tablet tip up"
        );
        if !self.tablet_touch_active && !self.tablet_tip_down {
            return Err("tablet tip is not down".to_owned());
        }
        let serial = self.tablet_serial();
        if self.tablet_internal {
            self.tablet_touch_active = false;
            return crate::bridge::touch_up_on(self, self.tablet_output(), 0);
        }
        tool.up(self, &UpEvent { serial, time });
        self.tablet_tip_down = false;
        tool.frame(self, time);
        Ok(())
    }

    fn tablet_button(
        &mut self,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
        button: u32,
        pressed: bool,
    ) -> Result<(), String> {
        use smithay::backend::input::ButtonState;
        use smithay::input::tablet::tool::ButtonEvent;

        tracing::debug!(
            internal = self.tablet_internal,
            proximity = self.tablet_tool_in_proximity,
            button,
            pressed,
            "tablet button"
        );
        if !self.tablet_tool_in_proximity || self.tablet_internal {
            return Err("tablet tool is not over a client".to_owned());
        }
        let serial = self.tablet_serial();
        tool.button(
            self,
            &ButtonEvent {
                serial,
                button,
                state: if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
                time,
            },
        );
        tool.frame(self, time);
        Ok(())
    }

    fn tablet_proximity_out(
        &mut self,
        tool: &smithay::input::tablet::tool::TabletToolHandle<Nekoland>,
        time: smithay::backend::input::InputTime,
    ) {
        use smithay::input::tablet::tool::ProximityOutEvent;

        if self.tablet_touch_active {
            let output = self.tablet_output();
            crate::bridge::touch_cancel_on_state(self, output);
            self.tablet_touch_active = false;
        }
        self.tablet_tip_down = false;
        if self.tablet_tool_in_proximity {
            let serial = self.tablet_serial();
            tool.proximity_out(self, &ProximityOutEvent { serial, time });
            tool.frame(self, time);
        }
        self.tablet_tool_in_proximity = false;
        self.tablet_internal = false;
    }

    fn ensure_injected_tablet(
        &mut self,
    ) -> Result<smithay::backend::input::TabletToolDescriptor, String> {
        use smithay::{
            backend::input::{TabletToolCapabilities, TabletToolDescriptor, TabletToolType},
            input::tablet::{TabletDescriptor, TabletSeatTrait},
        };
        let tablet_descriptor =
            self.injected_tablet_descriptor
                .clone()
                .unwrap_or_else(|| TabletDescriptor {
                    name: "nekoland-test-tablet".to_owned(),
                    usb_id: Some((0x4e45, 0x0001)),
                    syspath: None,
                });
        let tool_descriptor =
            self.injected_tool_descriptor
                .clone()
                .unwrap_or_else(|| TabletToolDescriptor {
                    tool_type: TabletToolType::Pen,
                    hardware_serial: 1,
                    hardware_id_wacom: 0x4e45_0001,
                    capabilities: TabletToolCapabilities::PRESSURE | TabletToolCapabilities::TILT,
                });
        self.injected_tablet_descriptor = Some(tablet_descriptor.clone());
        self.injected_tool_descriptor = Some(tool_descriptor.clone());
        if self.injected_tablet.is_none() {
            let dh = self.dh.clone();
            let tablet = self
                .seat
                .tablet_seat()
                .add_wp_tablet(&dh, &tablet_descriptor);
            self.injected_tablet = Some(tablet);
        }
        Ok(tool_descriptor)
    }

    fn tablet_point_is_internal(&mut self, output: Entity, position: ShellPoint) -> bool {
        self.ui
            .surface_at(self.shell.world(), output, position.x, position.y)
            .is_some()
    }

    fn tablet_output(&self) -> Entity {
        self.tablet_output
            .or_else(|| {
                self.shell
                    .world()
                    .get_resource::<nekoland_shell::components::ActiveOutput>()
                    .and_then(|active| active.0)
            })
            .or_else(|| self.outputs.first().map(|(entity, _)| *entity))
            .unwrap_or(Entity::PLACEHOLDER)
    }

    fn on_tablet_button<B>(&mut self, event: &B::TabletToolButtonEvent)
    where
        B: smithay::backend::input::InputBackend,
    {
        use smithay::{
            backend::input::{Event as InputEventTrait, TabletToolButtonEvent, TabletToolEvent},
            input::tablet::{TabletSeatTrait, tool::ButtonEvent},
        };
        if self.tablet_internal || self.tablet_touch_active {
            return;
        }
        let serial = smithay::utils::Serial::from(self.next_serial);
        self.next_serial = self.next_serial.saturating_add(1);
        let seat = self.seat.tablet_seat();
        let Some(tool) = seat.get_tool(&event.tool()) else {
            return;
        };
        tool.button(
            self,
            &ButtonEvent {
                serial,
                button: event.button(),
                state: event.button_state(),
                time: event.time(),
            },
        );
        tool.frame(self, event.time());
    }
}

fn apply_device_settings(
    device: &mut smithay::reexports::input::Device,
    kind: crate::bridge::PointerKind,
    input: &nekoland_config::InputConfig,
) {
    use crate::bridge::DeviceSetting;
    for setting in crate::bridge::libinput_config::settings_for(kind, input) {
        let result = match setting {
            DeviceSetting::AccelSpeed(speed) => device.config_accel_set_speed(speed),
            DeviceSetting::AccelProfile(profile) => {
                device.config_accel_set_profile(match profile {
                    nekoland_config::AccelProfile::Adaptive => {
                        smithay::reexports::input::AccelProfile::Adaptive
                    }
                    nekoland_config::AccelProfile::Flat => {
                        smithay::reexports::input::AccelProfile::Flat
                    }
                })
            }
            DeviceSetting::NaturalScroll(enabled) => {
                device.config_scroll_set_natural_scroll_enabled(enabled)
            }
            DeviceSetting::LeftHanded(enabled) => device.config_left_handed_set(enabled),
            DeviceSetting::TapEnabled(enabled) => device.config_tap_set_enabled(enabled),
            DeviceSetting::TapAndDrag(enabled) => device.config_tap_set_drag_enabled(enabled),
            DeviceSetting::Dwt(enabled) => device.config_dwt_set_enabled(enabled),
            DeviceSetting::ClickMethod(method) => device.config_click_set_method(match method {
                nekoland_config::ClickMethod::ButtonAreas => {
                    smithay::reexports::input::ClickMethod::ButtonAreas
                }
                nekoland_config::ClickMethod::Clickfinger => {
                    smithay::reexports::input::ClickMethod::Clickfinger
                }
            }),
            DeviceSetting::ScrollMethod(method) => device.config_scroll_set_method(match method {
                nekoland_config::ScrollMethod::TwoFinger => {
                    smithay::reexports::input::ScrollMethod::TwoFinger
                }
                nekoland_config::ScrollMethod::Edge => {
                    smithay::reexports::input::ScrollMethod::Edge
                }
                nekoland_config::ScrollMethod::None => {
                    smithay::reexports::input::ScrollMethod::NoScroll
                }
            }),
            DeviceSetting::MiddleEmulation(enabled) => {
                device.config_middle_emulation_set_enabled(enabled)
            }
        };
        if let Err(error) = result {
            tracing::debug!(?error, "libinput device setting unavailable");
        }
    }
}

fn axis_delta(amount: Option<f64>, steps_v120: Option<f64>) -> f64 {
    amount
        .or_else(|| steps_v120.map(|steps| steps / 120.0 * 15.0))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{axis_delta, letter_keyboard_candidate};

    #[test]
    fn physical_keyboard_requires_letters_and_excludes_touchscreens() {
        assert!(letter_keyboard_candidate(true, false, true));
        assert!(!letter_keyboard_candidate(true, true, true));
        assert!(!letter_keyboard_candidate(true, false, false));
        assert!(!letter_keyboard_candidate(false, false, true));
    }

    #[test]
    fn pointer_axis_uses_one_representation_not_the_sum() {
        assert_eq!(axis_delta(Some(16.0), Some(120.0)), 16.0);
        assert_eq!(axis_delta(None, Some(120.0)), 15.0);
        assert_eq!(axis_delta(None, None), 0.0);
    }
}

use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{
    UiAction,
    ui::{Density, PowerAction},
};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct PowerDialogView {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub confirm: Option<PowerAction>,
    pub focus: usize,
}

impl Hash for PowerDialogView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.confirm.hash(state);
        self.focus.hash(state);
    }
}

pub fn paint_power_dialog(
    ui: &mut Ui,
    view: &PowerDialogView,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    if ui.input(|input| input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowUp)) {
        clicked.push(UiAction::PowerMenuFocus(-1));
    }
    if ui.input(|input| input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowDown)) {
        clicked.push(UiAction::PowerMenuFocus(1));
    }
    if ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)) {
        let action = match view.confirm {
            Some(action) => UiAction::ConfirmPower(action),
            None => UiAction::ActivatePower(
                PowerAction::ALL[view.focus.min(PowerAction::ALL.len() - 1)],
            ),
        };
        clicked.push(action);
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CancelPower);
    }
    let metrics = Metrics::of(view.density);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let panel = power_dialog_panel(view);
    let background = ui.interact(
        screen,
        Id::unique("power-dialog-background"),
        Sense::click(),
    );
    if background.clicked()
        && ui
            .input(|input| input.pointer.interact_pos())
            .is_some_and(|position| !panel.contains(position))
    {
        clicked.push(UiAction::CancelPower);
    }
    let painter = ui.painter().clone();
    painter.rect_filled(screen, 0, egui::Color32::from_black_alpha(150));
    if let Some(action) = view.confirm {
        painter.rect_filled(panel, CornerRadius::same(16), theme.surface_1);
        painter.rect_stroke(
            panel,
            CornerRadius::same(16),
            Stroke::new(1.0, theme.outline),
            StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(panel.center().x, panel.top() + 30.0),
            Align2::CENTER_CENTER,
            format!("确认{}？", action.label()),
            FontId::proportional(metrics.bar_font + 3.0),
            theme.text,
        );
        painter.text(
            Pos2::new(panel.center().x, panel.top() + 58.0),
            Align2::CENTER_CENTER,
            "这个操作会立即执行",
            FontId::proportional(metrics.bar_font),
            theme.text_2,
        );
        paint_button(
            ui,
            Rect::from_min_size(
                Pos2::new(panel.left() + 20.0, panel.bottom() - 58.0),
                Vec2::new(148.0, 40.0),
            ),
            "取消",
            UiAction::CancelPower,
            false,
            view.focus == 0,
            metrics,
            theme,
            widgets,
            clicked,
        );
        paint_button(
            ui,
            Rect::from_min_size(
                Pos2::new(panel.right() - 168.0, panel.bottom() - 58.0),
                Vec2::new(148.0, 40.0),
            ),
            "确认",
            UiAction::ConfirmPower(action),
            action == PowerAction::PowerOff,
            view.focus == 1,
            metrics,
            theme,
            widgets,
            clicked,
        );
        return;
    }

    let panel = power_dialog_panel(view);
    painter.rect_filled(panel, CornerRadius::same(16), theme.surface_1);
    painter.rect_stroke(
        panel,
        CornerRadius::same(16),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    let actions = [
        PowerAction::Lock,
        PowerAction::Suspend,
        PowerAction::Reboot,
        PowerAction::PowerOff,
    ];
    let size = Vec2::splat(88.0);
    let gap = 12.0;
    let total = 4.0 * size.x + 3.0 * gap;
    let mut x = panel.center().x - total * 0.5;
    for (index, action) in actions.into_iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(x, panel.top() + 44.0), size);
        paint_button(
            ui,
            rect,
            action.label(),
            UiAction::ActivatePower(action),
            action == PowerAction::PowerOff,
            view.focus == index,
            metrics,
            theme,
            widgets,
            clicked,
        );
        x += size.x + gap;
    }
    painter.text(
        Pos2::new(panel.center().x, panel.top() + 20.0),
        Align2::CENTER_CENTER,
        "电源",
        FontId::proportional(metrics.bar_font + 2.0),
        theme.text_2,
    );
}

fn power_dialog_panel(view: &PowerDialogView) -> Rect {
    let panel = nekoland_shell::ui::power_dialog_panel(
        nekoland_shell::geometry::Size::new(view.width as f64, view.height as f64),
        view.confirm.is_some(),
    );
    Rect::from_min_size(
        Pos2::new(panel.x as f32, panel.y as f32),
        Vec2::new(panel.width as f32, panel.height as f32),
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    action: UiAction,
    danger: bool,
    focused: bool,
    metrics: Metrics,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let response = ui.interact(rect, Id::unique(("power-dialog", label)), Sense::click());
    if focused && !response.has_focus() {
        response.request_focus();
    }
    let fill = if danger {
        egui::Color32::from_rgba_unmultiplied(242, 85, 90, 46)
    } else if response.hovered() {
        theme.surface_3
    } else {
        theme.surface_2
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), fill);
    if focused {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(2.0, theme.accent),
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(metrics.bar_font),
        if danger {
            egui::Color32::from_rgb(255, 122, 126)
        } else {
            theme.text
        },
    );
    widgets.push(Widget {
        action: action.clone(),
        action_label: "power-dialog".to_owned(),
        text: label.to_owned(),
        rect,
        icon_rect: None,
    });
    if response.clicked() {
        clicked.push(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::ui::PowerAction;

    #[test]
    fn power_dialog_registers_every_action_option() {
        let view = PowerDialogView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            confirm: None,
            focus: 0,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            paint_power_dialog(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        for action in [
            PowerAction::Lock,
            PowerAction::Suspend,
            PowerAction::Reboot,
            PowerAction::PowerOff,
        ] {
            assert!(
                widgets
                    .iter()
                    .any(|widget| { widget.action == UiAction::ActivatePower(action) }),
                "power dialog is missing {action:?}"
            );
        }
        let panel = power_dialog_panel(&view);
        assert!(
            widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::ActivatePower(_)))
                .all(|widget| panel.contains_rect(widget.rect)),
            "power options escaped the panel"
        );
    }

    #[test]
    fn confirmation_dialog_registers_confirm_and_cancel() {
        let view = PowerDialogView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            confirm: Some(PowerAction::PowerOff),
            focus: 0,
        };
        let (widgets, _) = crate::run_ui_frame(800.0, 600.0, |ui, widgets, clicked| {
            paint_power_dialog(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::ConfirmPower(PowerAction::PowerOff))
        );
        assert!(
            widgets
                .iter()
                .any(|widget| widget.action == UiAction::CancelPower)
        );
    }

    fn key_actions(view: PowerDialogView, events: &[egui::Event]) -> Vec<UiAction> {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("power-dialog-keys");
        let mut clicked = Vec::new();
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(view.width, view.height),
            )),
            events: events.to_vec(),
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            egui::ViewportInfo {
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let output = ctx.run_ui(input, |ui| {
            paint_power_dialog(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                &mut Vec::new(),
                &mut clicked,
            );
        });
        output.drop_without_applying_deltas();
        clicked
    }

    #[test]
    fn power_dialog_arrows_move_focus_and_enter_activates_the_selected_item() {
        let view = PowerDialogView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            confirm: None,
            focus: 1,
        };
        assert_eq!(
            key_actions(
                view.clone(),
                &[egui::Event::Key {
                    key: Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }],
            ),
            vec![UiAction::PowerMenuFocus(1)],
        );
        let mut view = view;
        view.focus = 2;
        assert_eq!(
            key_actions(
                view,
                &[egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }],
            ),
            vec![UiAction::ActivatePower(PowerAction::Reboot)],
        );
    }

    #[test]
    fn confirmation_dialog_enter_confirms_the_pending_action() {
        let view = PowerDialogView {
            width: 800.0,
            height: 600.0,
            density: Density::Comfortable,
            confirm: Some(PowerAction::PowerOff),
            focus: 1,
        };
        assert_eq!(
            key_actions(
                view,
                &[egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }],
            ),
            vec![UiAction::ConfirmPower(PowerAction::PowerOff)],
        );
    }
}

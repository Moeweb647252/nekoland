//! Power menu and confirmation dialog (07 §5.1, §12).

use egui::Ui;
use nekoland_shell::{
    UiAction,
    ui::{Density, PowerAction},
};

use crate::{
    Theme, UiOutput, Widget,
    widgets::{paint_focus_ring, panel_frame},
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PowerDialogView {
    pub density: Density,
    pub confirm: Option<PowerAction>,
    pub focus: usize,
    pub focus_visible: bool,
}

pub fn power_dialog_content_size(view: &PowerDialogView) -> egui::Vec2 {
    let metrics = crate::Metrics::of(view.density);
    let size = if view.density == Density::Compact {
        72.0
    } else {
        88.0
    };
    if view.confirm.is_some() {
        let gap = match view.density {
            Density::Compact => 4.0,
            Density::Comfortable => 8.0,
        };
        let heading = if view.density == Density::Compact {
            17.0
        } else {
            20.0
        };
        // Heading, one body line, an explicit 8 px gap, and the button row.
        // Include frame stroke, egui's item spacing and a bottom padding so the
        // texture cannot end halfway through the buttons.
        egui::vec2(
            360.0,
            metrics.panel_padding * 2.0
                + 2.0
                + heading
                + gap
                + metrics.bar_font
                + gap
                + 8.0
                + metrics.control_height
                + 8.0,
        )
    } else {
        egui::vec2(
            4.0 * size + 3.0 * 12.0 + metrics.panel_padding * 2.0 + 2.0,
            metrics.panel_padding * 2.0 + metrics.bar_font + 8.0 + size + 4.0,
        )
    }
}

pub fn paint_power_dialog(
    ui: &mut Ui,
    view: &PowerDialogView,
    icons: &mut crate::IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    let metrics = crate::Metrics::of(view.density);
    let padding = metrics.panel_padding;
    let panel = panel_frame(ui, theme, 16, padding, |ui| {
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            out.actions.push(UiAction::CancelPower);
        }
        if let Some(action) = view.confirm {
            ui.vertical_centered(|ui| {
                ui.add(egui::Label::new(
                    egui::RichText::new(format!("确认{}？", action.label()))
                        .heading()
                        .color(theme.text),
                ));
                ui.label(egui::RichText::new("这个操作会立即执行").color(theme.text_2));
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let button = ((ui.available_width() - 8.0) * 0.5).max(1.0);
                let cancel = ui.add_sized(
                    egui::vec2(button, metrics.control_height),
                    egui::Button::new("取消").fill(theme.surface_2),
                );
                if cancel.clicked() {
                    out.actions.push(UiAction::CancelPower);
                }
                out.register(Widget {
                    action: UiAction::CancelPower,
                    action_label: "power-dialog.cancel",
                    text: "取消".to_owned(),
                    rect: cancel.rect,
                    icon_rect: None,
                });
                let danger = action == PowerAction::PowerOff;
                let confirm = ui.add_sized(
                    egui::vec2(button, metrics.control_height),
                    egui::Button::new(egui::RichText::new("确认").color(if danger {
                        egui::Color32::from_rgb(255, 122, 126)
                    } else {
                        theme.text
                    }))
                    .fill(if danger {
                        egui::Color32::from_rgba_unmultiplied(242, 85, 90, 46)
                    } else {
                        theme.surface_2
                    }),
                );
                if confirm.clicked() {
                    out.actions.push(UiAction::ConfirmPower(action));
                }
                out.register(Widget {
                    action: UiAction::ConfirmPower(action),
                    action_label: "power-dialog.confirm",
                    text: "确认".to_owned(),
                    rect: confirm.rect,
                    icon_rect: None,
                });
            });
            if view.focus_visible {
                let focus = out
                    .widgets
                    .iter()
                    .filter(|widget| {
                        matches!(
                            widget.action_label,
                            "power-dialog.cancel" | "power-dialog.confirm"
                        )
                    })
                    .nth(view.focus.min(1));
                if let Some(widget) = focus {
                    paint_focus_ring(ui, widget.rect, 8, theme, true);
                }
            }
            keyboard_confirm(ui, view, action, out);
        } else {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("电源").color(theme.text_2));
                let size = if view.density == Density::Compact {
                    72.0
                } else {
                    88.0
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (index, action) in PowerAction::ALL.iter().enumerate() {
                        let danger = *action == PowerAction::PowerOff;
                        let icon = power_action_icon(*action);
                        let response = ui.add_sized(
                            egui::vec2(size, size),
                            egui::Button::new("")
                                .fill(if danger {
                                    egui::Color32::from_rgba_unmultiplied(242, 85, 90, 46)
                                } else {
                                    theme.surface_2
                                })
                                .corner_radius(egui::CornerRadius::same(12)),
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(response.rect.center().x, response.rect.top() + size * 0.36),
                            egui::Vec2::splat(size * 0.38),
                        );
                        crate::widgets::paint_icon(
                            ui,
                            icons,
                            icon,
                            icon_rect,
                            if danger {
                                egui::Color32::from_rgb(255, 122, 126)
                            } else {
                                theme.text
                            },
                        );
                        ui.painter().text(
                            egui::pos2(response.rect.center().x, response.rect.bottom() - 16.0),
                            egui::Align2::CENTER_CENTER,
                            action.label(),
                            egui::FontId::proportional(
                                ui.style().text_styles[&egui::TextStyle::Button].size,
                            ),
                            if danger {
                                egui::Color32::from_rgb(255, 122, 126)
                            } else {
                                theme.text
                            },
                        );
                        if response.clicked() {
                            out.actions.push(UiAction::ActivatePower(*action));
                        }
                        if index == view.focus && view.focus_visible {
                            paint_focus_ring(ui, response.rect, 12, theme, true);
                        }
                        out.register(Widget {
                            action: UiAction::ActivatePower(*action),
                            action_label: "power-dialog.action",
                            text: action.label().to_owned(),
                            rect: response.rect,
                            icon_rect: Some(icon_rect),
                        });
                    }
                });
                if ui.input(|input| {
                    input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowUp)
                }) {
                    out.actions.push(UiAction::PowerMenuFocus(-1));
                }
                if ui.input(|input| {
                    input.key_pressed(egui::Key::ArrowRight)
                        || input.key_pressed(egui::Key::ArrowDown)
                }) {
                    out.actions.push(UiAction::PowerMenuFocus(1));
                }
                keyboard_activate(ui, view, out);
            });
        }
        out.content_rect = ui.min_rect();
    });
    out.content_rect = panel.response.rect;
}

fn keyboard_activate(ui: &mut Ui, view: &PowerDialogView, out: &mut UiOutput) {
    if !view.focus_visible {
        return;
    }
    if ui.input(|input| input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space))
    {
        out.actions.push(UiAction::ActivatePower(
            PowerAction::ALL[view.focus.min(PowerAction::ALL.len() - 1)],
        ));
    }
}

fn keyboard_confirm(ui: &mut Ui, view: &PowerDialogView, action: PowerAction, out: &mut UiOutput) {
    if !view.focus_visible {
        return;
    }
    if ui.input(|input| input.key_pressed(egui::Key::Enter) && !input.modifiers.shift) {
        out.actions.push(UiAction::ConfirmPower(action));
    }
    if ui.input(|input| {
        input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::ArrowRight)
    }) {
        out.actions.push(UiAction::PowerMenuFocus(
            if ui.input(|input| input.key_pressed(egui::Key::ArrowRight)) {
                1
            } else {
                -1
            },
        ));
    }
}

fn power_action_icon(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Lock => "lock",
        PowerAction::Suspend => "bedtime",
        PowerAction::Reboot => "restart_alt",
        PowerAction::PowerOff => "power_settings_new",
        PowerAction::Logout => "logout",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{assert_layout_invariants, assert_no_overlap, run_ui_frame_full};

    fn key_actions(view: &PowerDialogView, events: Vec<egui::Event>) -> Vec<UiAction> {
        let constraint = power_dialog_content_size(view);
        let (out, _) = run_ui_frame_full(
            constraint,
            view.density,
            Theme::resolve(&Default::default(), true),
            events,
            |ui, icons, out| {
                paint_power_dialog(
                    ui,
                    view,
                    icons,
                    Theme::resolve(&Default::default(), true),
                    out,
                )
            },
        );
        out.actions
    }

    #[test]
    fn main_and_confirmation_fit_both_densities() {
        let theme = Theme::resolve(&Default::default(), true);
        for density in [Density::Compact, Density::Comfortable] {
            for confirm in [None, Some(PowerAction::PowerOff)] {
                let view = PowerDialogView {
                    density,
                    confirm,
                    focus: 0,
                    focus_visible: false,
                };
                let constraint = power_dialog_content_size(&view);
                let (out, _) =
                    run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, icons, out| {
                        paint_power_dialog(ui, &view, icons, theme, out)
                    });
                assert_layout_invariants(&out, constraint);
                for widget in &out.widgets {
                    assert!(
                        out.content_rect.expand(0.5).contains_rect(widget.rect),
                        "power dialog button {:?} is clipped by content {:?}",
                        widget.action_label,
                        out.content_rect
                    );
                    assert!(
                        widget.rect.bottom() <= out.content_rect.bottom() - 1.5,
                        "power dialog button {:?} touches the clipped panel bottom: \
                         widget {:?}, content {:?}",
                        widget.action_label,
                        widget.rect,
                        out.content_rect
                    );
                }
            }
        }
    }

    #[test]
    fn confirmation_buttons_have_bottom_padding_and_do_not_overlap() {
        let theme = Theme::resolve(&Default::default(), true);
        for density in [Density::Compact, Density::Comfortable] {
            let view = PowerDialogView {
                density,
                confirm: Some(PowerAction::PowerOff),
                focus: 1,
                focus_visible: true,
            };
            let constraint = power_dialog_content_size(&view);
            let (out, _) =
                run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, icons, out| {
                    paint_power_dialog(ui, &view, icons, theme, out)
                });
            assert_layout_invariants(&out, constraint);
            let buttons = out
                .widgets
                .iter()
                .filter(|widget| {
                    matches!(
                        widget.action_label,
                        "power-dialog.cancel" | "power-dialog.confirm"
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(buttons.len(), 2);
            assert_no_overlap(&buttons);
            for button in buttons {
                assert!(
                    button.rect.bottom() <= out.content_rect.bottom() - 8.0,
                    "confirmation button {:?} has no 8 px bottom padding: \
                     widget {:?}, content {:?}",
                    button.action_label,
                    button.rect,
                    out.content_rect
                );
            }
        }
    }

    #[test]
    fn main_dialog_registers_four_actions_at_the_density_size() {
        let theme = Theme::resolve(&Default::default(), true);
        for (density, size) in [(Density::Compact, 72.0), (Density::Comfortable, 88.0)] {
            let view = PowerDialogView {
                density,
                confirm: None,
                focus: 0,
                focus_visible: false,
            };
            let constraint = power_dialog_content_size(&view);
            let (out, _) = run_ui_frame_full(
                constraint,
                view.density,
                theme,
                Vec::new(),
                |ui, icons, out| paint_power_dialog(ui, &view, icons, theme, out),
            );
            let actions = out
                .widgets
                .iter()
                .filter(|widget| widget.action_label == "power-dialog.action")
                .collect::<Vec<_>>();
            assert_eq!(actions.len(), 4);
            for action in &actions {
                assert!((action.rect.width() - size).abs() < 1.0);
                assert!((action.rect.height() - size).abs() < 1.0);
                let icon_rect = action.icon_rect.expect("power action icon slot");
                assert!(action.rect.contains_rect(icon_rect));
                assert!((icon_rect.width() - size * 0.38).abs() < 1.0);
                let icon = match action.action {
                    UiAction::ActivatePower(action) => power_action_icon(action),
                    _ => panic!("unexpected power action"),
                };
                assert!(
                    crate::icons::color_image(icon, 64).is_some(),
                    "{icon}.svg is missing or cannot be rasterized"
                );
            }
        }
    }

    #[test]
    fn clicking_each_power_action_emits_the_matching_action() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = PowerDialogView {
            density: Density::Comfortable,
            confirm: None,
            focus: 0,
            focus_visible: false,
        };
        let constraint = power_dialog_content_size(&view);
        for action in PowerAction::ALL {
            let (out, _) = run_ui_frame_full(
                constraint,
                view.density,
                theme,
                Vec::new(),
                |ui, icons, out| paint_power_dialog(ui, &view, icons, theme, out),
            );
            let widget = out
                .widgets
                .iter()
                .find(|widget| widget.action == UiAction::ActivatePower(action))
                .expect("power action button");
            let clicked = crate::test_util::click_widget(
                &egui::Context::default(),
                crate::test_util::test_viewport(),
                constraint,
                view.density,
                theme,
                widget,
                |ui, icons, out| paint_power_dialog(ui, &view, icons, theme, out),
            );
            assert!(
                clicked.actions.contains(&UiAction::ActivatePower(action)),
                "clicking {:?} did not emit ActivatePower: {:?}",
                action,
                clicked.actions
            );
        }
    }

    #[test]
    fn keyboard_navigation_and_enter_activate_power_actions() {
        let mut view = PowerDialogView {
            density: Density::Comfortable,
            confirm: None,
            focus: 1,
            focus_visible: true,
        };
        assert_eq!(
            key_actions(
                &view,
                vec![egui::Event::Key {
                    key: egui::Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }]
            ),
            vec![UiAction::PowerMenuFocus(1)]
        );
        view.focus = 2;
        assert_eq!(
            key_actions(
                &view,
                vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }]
            ),
            vec![UiAction::ActivatePower(PowerAction::Reboot)]
        );
    }

    #[test]
    fn confirmation_enter_confirms_and_escape_cancels() {
        let view = PowerDialogView {
            density: Density::Comfortable,
            confirm: Some(PowerAction::PowerOff),
            focus: 1,
            focus_visible: true,
        };
        assert_eq!(
            key_actions(
                &view,
                vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }]
            ),
            vec![UiAction::ConfirmPower(PowerAction::PowerOff)]
        );
        assert_eq!(
            key_actions(
                &view,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }]
            ),
            vec![UiAction::CancelPower]
        );
    }
}

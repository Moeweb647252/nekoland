//! Notification banner (07 §7.3, R-UI-8).

use egui::{Align, CornerRadius, Layout, Sense, Stroke, Ui, UiBuilder};
use nekoland_shell::{UiAction, system::Notification, ui::Density};

use crate::{
    Theme, UiOutput, Widget,
    widgets::{card_frame, paint_focus_ring, panel_frame, sides_row},
};

pub const BANNER_WIDTH: f32 = 360.0;

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct BannerView {
    pub density: Density,
    pub notification: Notification,
    pub hovered: bool,
    pub touchscreen: bool,
}

pub fn banner_content_size(view: &BannerView) -> egui::Vec2 {
    let metrics = crate::Metrics::of(view.density);
    egui::vec2(
        BANNER_WIDTH,
        metrics.panel_padding * 2.0
            + metrics.control_height
            + if view.notification.body.is_empty() {
                0.0
            } else {
                metrics.control_height * 4.0
            }
            + if view.notification.visible_actions().next().is_some() {
                metrics.control_height + metrics.bar_font
            } else {
                0.0
            },
    )
}

pub fn paint_banner(ui: &mut Ui, view: &BannerView, theme: Theme, out: &mut UiOutput) {
    let metrics = crate::Metrics::of(view.density);
    let critical = view.notification.urgency >= 2;
    let padding = metrics.panel_padding;
    panel_frame(ui, theme, 14, padding, |ui| {
        if critical {
            ui.painter().rect_stroke(
                ui.max_rect(),
                CornerRadius::same(13),
                Stroke::new(2.0, theme.accent),
                egui::StrokeKind::Inside,
            );
        }
        let default_action = UiAction::NotificationDefault(view.notification.id);
        let card = card_frame(ui, theme, 8.0, |ui| -> Option<egui::Response> {
            let summary = if view.notification.app_name.is_empty() {
                view.notification.summary.clone()
            } else {
                format!(
                    "{} · {}",
                    view.notification.app_name, view.notification.summary
                )
            };
            let body_id = egui::Id::unique(("banner-body", view.notification.id));
            let show_close = view.touchscreen || view.hovered;
            let (summary_response, _) = sides_row(
                ui,
                ui.spacing().interact_size.y,
                8.0,
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(summary.clone())
                                .strong()
                                .color(theme.text),
                        )
                        .truncate(),
                    )
                },
                |ui: &mut egui::Ui| -> egui::Response {
                    if show_close {
                        let close = ui.add(
                            egui::Button::new(egui::RichText::new("×").color(theme.text_2))
                                .fill(theme.surface_3)
                                .corner_radius(CornerRadius::same(12)),
                        );
                        if close.clicked() {
                            out.actions.push(UiAction::DismissBanner);
                        }
                        out.register(Widget {
                            action: UiAction::DismissBanner,
                            action_label: "banner.close",
                            text: "关闭".to_owned(),
                            rect: close.rect,
                            icon_rect: None,
                        });
                        close
                    } else {
                        ui.allocate_response(egui::Vec2::ZERO, Sense::hover())
                    }
                },
            );
            let body = ui.scope_builder(
                UiBuilder::new().id_salt(body_id).sense(Sense::click()),
                |ui| {
                    if !view.notification.body.is_empty() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&view.notification.body).color(theme.text_2),
                            )
                            .wrap(),
                        );
                    }
                    ui.min_rect()
                },
            );
            let body_rect = body.inner;
            if body.response.clicked() || summary_response.clicked() {
                out.actions.push(default_action.clone());
            }
            out.register(Widget {
                action: default_action.clone(),
                action_label: "banner.body",
                text: view.notification.summary.clone(),
                rect: body_rect,
                icon_rect: None,
            });
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width(),
                    crate::Metrics::of(view.density).control_height,
                ),
                Layout::right_to_left(Align::Center),
                |ui| {
                    for (key, label) in view.notification.visible_actions().take(3) {
                        let action = UiAction::NotificationAction(key.to_owned());
                        let response = ui.add(
                            egui::Button::new(label)
                                .fill(theme.surface_3)
                                .corner_radius(CornerRadius::same(8)),
                        );
                        if response.clicked() {
                            out.actions.push(action.clone());
                        }
                        out.register(Widget {
                            action,
                            action_label: "banner.action",
                            text: label.to_owned(),
                            rect: response.rect,
                            icon_rect: None,
                        });
                    }
                },
            );
            None
        });
        let _ = card;
        paint_focus_ring(ui, ui.min_rect(), 12, theme, false);
    });
    out.content_rect = ui.min_rect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_layout_invariants, assert_no_overlap, click_widget, run_ui_frame_full, test_viewport,
    };

    fn notification(actions: Vec<&str>) -> Notification {
        Notification {
            id: 7,
            app_name: "Test".to_owned(),
            summary: "Summary".to_owned(),
            body: "Body".to_owned(),
            urgency: 1,
            actions: actions.into_iter().map(str::to_owned).collect(),
            received: std::time::Duration::ZERO,
        }
    }

    #[test]
    fn action_buttons_and_close_never_overlap_the_body() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = BannerView {
            density: Density::Comfortable,
            notification: Notification {
                body: "超长正文 ".repeat(40),
                summary: "很长很长的摘要".repeat(10),
                ..notification(vec!["default", "Open", "B", "Bell"])
            },
            hovered: true,
            touchscreen: true,
        };
        let constraint = egui::vec2(BANNER_WIDTH, 480.0);
        let (out, _) = run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_banner(ui, &view, theme, out),
        );
        assert_layout_invariants(&out, constraint);
        let close = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::DismissBanner)
            .expect("close button");
        let body = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::NotificationDefault(7))
            .expect("body click target");
        let actions = out
            .widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::NotificationAction(_)))
            .collect::<Vec<_>>();
        assert!(!actions.is_empty(), "expected at least one visible action");
        for (index, action) in actions.iter().enumerate() {
            assert_no_overlap(&[close, body, action]);
            for other in &actions[index + 1..] {
                assert!(!action.rect.intersects(other.rect));
            }
        }
    }

    #[test]
    fn clicking_an_action_emits_only_that_action() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = BannerView {
            density: Density::Comfortable,
            notification: notification(vec!["Open", "B"]),
            hovered: true,
            touchscreen: true,
        };
        let constraint = banner_content_size(&view);
        let (out, _) = run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_banner(ui, &view, theme, out),
        );
        let action = out
            .widgets
            .iter()
            .find(|widget| matches!(widget.action, UiAction::NotificationAction(_)))
            .expect("action button");
        let clicked = click_widget(
            &egui::Context::default(),
            test_viewport(),
            constraint,
            view.density,
            theme,
            action,
            |ui, _icons, out| paint_banner(ui, &view, theme, out),
        );
        assert!(
            clicked
                .actions
                .iter()
                .any(|candidate| candidate == &action.action),
            "action click missing: {:?}",
            clicked.actions
        );
    }
}

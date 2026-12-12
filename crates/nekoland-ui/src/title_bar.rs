//! Window title bar (07 §3.2, R-UI-8).

use egui::{Align, Layout, Sense, Ui, UiBuilder};
use nekoland_shell::{
    UiAction,
    bevy_ecs::entity::Entity,
    ui::{Density, title_bar_button_rects, title_bar_icon_rect},
};

use crate::{HashF32, Theme, UiOutput, Widget};

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct TitleBarView {
    pub window: Entity,
    pub width: HashF32,
    pub height: HashF32,
    pub title: String,
    pub icon: Option<String>,
    pub icon_path: Option<std::path::PathBuf>,
    pub focused: bool,
    pub maximized: bool,
    /// Top-corner radius; the clipped content shader uses the same value
    /// (07 §3.4).
    pub corner_radius: u32,
}

impl TitleBarView {
    pub fn size(&self, _density: Density) -> egui::Vec2 {
        egui::vec2(self.width.0, self.height.0)
    }
    pub fn density(&self) -> Density {
        if self.height.0 >= 36.0 {
            Density::Comfortable
        } else {
            Density::Compact
        }
    }
}

pub fn paint_title_bar(
    ui: &mut Ui,
    view: &TitleBarView,
    density: Density,
    theme: Theme,
    out: &mut UiOutput,
) {
    let bar = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(view.width.0, view.height.0));
    let radius = view.corner_radius.min(view.height.0 as u32);
    ui.painter().rect_filled(
        bar,
        egui::CornerRadius {
            nw: radius as u8,
            ne: radius as u8,
            sw: 0,
            se: 0,
        },
        if view.focused {
            theme.surface_2
        } else {
            theme.surface_1
        },
    );
    ui.painter().rect_stroke(
        bar,
        egui::CornerRadius {
            nw: radius as u8,
            ne: radius as u8,
            sw: 0,
            se: 0,
        },
        egui::Stroke::new(1.0, theme.outline),
        egui::StrokeKind::Inside,
    );
    let buttons = title_bar_button_rects(view.width.0, view.height.0, density);
    let icon_slot = title_bar_icon_rect(view.height.0);
    let icon_slot = egui::Rect::from_min_size(
        egui::pos2(icon_slot.x as f32, icon_slot.y as f32),
        egui::vec2(icon_slot.width as f32, icon_slot.height as f32),
    );
    let left = if view.icon.is_some() {
        icon_slot.right() + 6.0
    } else {
        12.0
    };
    let right = (buttons.maximize_hit.x as f32 - 6.0).max(left + 1.0);
    let title_rect = egui::Rect::from_min_max(
        egui::pos2(left, 0.0),
        egui::pos2(right.min(view.width.0), view.height.0),
    );
    let drag = ui.interact(
        title_rect,
        egui::Id::unique(("title-bar-drag", view.window)),
        Sense::click_and_drag(),
    );
    let mut content = ui
        .scope_builder(
            UiBuilder::new()
                .id_salt(("title-bar-content", view.window))
                .max_rect(title_rect),
            |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if view.icon.is_some() {
                        ui.add_space(icon_slot.width());
                    } else {
                        ui.add_space(4.0);
                    }
                    ui.add(
                        egui::Label::new(egui::RichText::new(&view.title).color(if view.focused {
                            theme.text
                        } else {
                            theme.text_2
                        }))
                        .truncate(),
                    );
                });
            },
        )
        .response;
    if view.icon.is_some() {
        let initial = view
            .icon
            .as_deref()
            .unwrap_or_default()
            .rsplit(['/', '.', '-', '_'])
            .find(|part| !part.is_empty())
            .and_then(|part| part.chars().next())
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        ui.painter().rect_filled(
            icon_slot,
            egui::CornerRadius::same(4),
            if theme.surface_1.r() > 180 {
                theme.accent
            } else {
                theme.surface_3
            },
        );
        ui.painter().text(
            icon_slot.center(),
            egui::Align2::CENTER_CENTER,
            initial,
            egui::FontId::proportional(11.0),
            if view.focused {
                theme.text
            } else {
                theme.text_2
            },
        );
    }
    content.rect = drag.rect;
    out.register(Widget {
        action: UiAction::FocusWindow(view.window),
        action_label: "title-bar",
        text: view.title.clone(),
        rect: drag.rect,
        icon_rect: None,
    });
    if drag.drag_started() {
        out.actions.push(UiAction::FocusWindow(view.window));
    }
    paint_button(
        ui,
        egui::Rect::from_min_size(
            egui::pos2(buttons.close_visual.x as f32, buttons.close_visual.y as f32),
            egui::vec2(
                buttons.close_visual.width as f32,
                buttons.close_visual.height as f32,
            ),
        ),
        egui::Rect::from_min_size(
            egui::pos2(buttons.close_hit.x as f32, buttons.close_hit.y as f32),
            egui::vec2(
                buttons.close_hit.width as f32,
                buttons.close_hit.height as f32,
            ),
        ),
        "×",
        UiAction::CloseWindow(view.window),
        theme,
        out,
    );
    paint_button(
        ui,
        egui::Rect::from_min_size(
            egui::pos2(
                buttons.maximize_visual.x as f32,
                buttons.maximize_visual.y as f32,
            ),
            egui::vec2(
                buttons.maximize_visual.width as f32,
                buttons.maximize_visual.height as f32,
            ),
        ),
        egui::Rect::from_min_size(
            egui::pos2(buttons.maximize_hit.x as f32, buttons.maximize_hit.y as f32),
            egui::vec2(
                buttons.maximize_hit.width as f32,
                buttons.maximize_hit.height as f32,
            ),
        ),
        if view.maximized { "▢" } else { "□" },
        UiAction::MaximizeWindow(view.window),
        theme,
        out,
    );
    out.content_rect = bar;
}

fn paint_button(
    ui: &mut Ui,
    visual: egui::Rect,
    hit: egui::Rect,
    label: &str,
    action: UiAction,
    theme: Theme,
    out: &mut UiOutput,
) {
    let response = ui.interact(
        hit,
        egui::Id::unique(("title-bar-button", label, action.clone())),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(visual, egui::CornerRadius::same(6), theme.surface_3);
    }
    ui.painter().text(
        visual.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(15.0),
        theme.text,
    );
    if response.clicked() {
        out.actions.push(action.clone());
    }
    out.register(Widget {
        action,
        action_label: "title-bar.button",
        text: label.to_owned(),
        rect: visual,
        icon_rect: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: f32, title: &str) -> TitleBarView {
        TitleBarView {
            window: Entity::PLACEHOLDER,
            width: HashF32(width),
            height: HashF32(40.0),
            title: title.to_owned(),
            icon: None,
            icon_path: None,
            focused: true,
            maximized: false,
            corner_radius: 10,
        }
    }

    #[test]
    fn long_titles_do_not_cover_the_window_buttons() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = view(640.0, &"very long window title ".repeat(20));
        let constraint = egui::vec2(640.0, 40.0);
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_title_bar(ui, &view, Density::Comfortable, theme, out),
        );
        let title = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::FocusWindow(view.window))
            .expect("title");
        let buttons = title_bar_button_rects(640.0, 40.0, Density::Comfortable);
        assert!(title.rect.right() <= buttons.maximize_hit.x as f32);
    }

    #[test]
    fn compact_bar_uses_the_available_space() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = view(640.0, "Editor");
        let constraint = egui::vec2(640.0, 32.0);
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            Density::Compact,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_title_bar(ui, &view, Density::Compact, theme, out),
        );
        let title = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::FocusWindow(view.window))
            .expect("title");
        assert!(title.rect.width() > 480.0);
    }

    #[test]
    fn long_cjk_titles_stay_inside_the_left_title_area() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = view(
            420.0,
            &"这是一个很长很长的中文窗口标题，必须按真实字宽截断而不能覆盖右侧按钮".repeat(6),
        );
        let constraint = egui::vec2(420.0, 40.0);
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_title_bar(ui, &view, Density::Comfortable, theme, out),
        );
        crate::test_util::assert_layout_invariants(&out, constraint);
        let title = out
            .widgets
            .iter()
            .find(|widget| widget.action == UiAction::FocusWindow(view.window))
            .expect("title");
        let buttons = title_bar_button_rects(420.0, 40.0, Density::Comfortable);
        assert!(
            title.rect.right() <= buttons.maximize_hit.x as f32 + 0.5,
            "CJK title covered the window buttons: title={:?}, buttons={buttons:?}",
            title.rect
        );
    }
}

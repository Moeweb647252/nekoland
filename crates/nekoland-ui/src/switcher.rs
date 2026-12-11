//! Window switcher (07 §9, R-UI-8).

use std::hash::Hash;

use egui::{Align, Layout, Sense, Ui};
use nekoland_shell::{UiAction, ui::Density};

use crate::{
    HashF32, Theme, UiOutput, Widget,
    widgets::{card_frame, centered_square, clickable_card, fixed_panel_frame},
};

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct SwitcherEntry {
    pub window: nekoland_shell::bevy_ecs::prelude::Entity,
    pub title: String,
    pub app_id: String,
    pub icon: Option<String>,
    pub icon_path: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct SwitcherView {
    pub width: HashF32,
    pub height: HashF32,
    pub density: Density,
    pub selected: usize,
    pub entries: Vec<SwitcherEntry>,
}

impl SwitcherView {
    pub fn size(&self) -> egui::Vec2 {
        egui::vec2(self.width.0, self.height.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitcherSlot {
    pub window: nekoland_shell::bevy_ecs::prelude::Entity,
    pub thumbnail: egui::Rect,
    pub icon: egui::Rect,
}

pub fn paint_switcher(ui: &mut Ui, view: &SwitcherView, theme: Theme, out: &mut UiOutput) {
    let panel = egui::Rect::from_min_size(egui::Pos2::ZERO, view.size());
    let mut content = fixed_panel_frame(ui, theme, 16, 4.0, |ui| {
        ui.set_min_size(panel.shrink(8.0).size());
        ui.set_max_size(panel.shrink(8.0).size());
        if view.entries.is_empty() {
            ui.allocate_ui_with_layout(
                ui.available_size(),
                Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label(egui::RichText::new("没有窗口").color(theme.text_2));
                },
            );
            return;
        }
        let gap = 8.0;
        let count = view.entries.len();
        let total_width = (ui.available_width() - 16.0).max(1.0);
        let card_width =
            ((total_width - gap * count.saturating_sub(1) as f32) / count.max(1) as f32).max(1.0);
        let card_height = ui.available_height().max(1.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (index, entry) in view.entries.iter().enumerate() {
                let selected = index == view.selected;
                let response =
                    clickable_card(ui, ("switcher-card", entry.window), Sense::click(), |ui| {
                        ui.set_min_width(card_width);
                        ui.set_max_width(card_width);
                        card_frame(ui, theme, 0.0, |ui| {
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                let inner_width = (card_width - 16.0).max(1.0);
                                ui.set_min_width(inner_width);
                                ui.set_max_width(inner_width);
                                let inner_height = (card_height - 16.0).max(1.0);
                                ui.set_min_height(inner_height);
                                ui.set_max_height(inner_height);
                                let preview_height =
                                    ((card_height - 16.0).max(1.0) * 0.58).max(20.0);
                                let preview = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), preview_height),
                                    Sense::hover(),
                                );
                                let thumbnail_rect = preview.0;
                                ui.painter().rect_filled(
                                    thumbnail_rect,
                                    egui::CornerRadius::same(8),
                                    theme.surface_3,
                                );
                                let icon_rect = centered_square(thumbnail_rect, 44.0);
                                ui.painter().rect_filled(
                                    icon_rect,
                                    egui::CornerRadius::same(8),
                                    theme.surface_2,
                                );
                                ui.add_space(
                                    (thumbnail_rect.bottom() - icon_rect.bottom()).max(0.0) + 4.0,
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&entry.title).small().color(
                                            if selected { theme.text } else { theme.text_2 },
                                        ),
                                    )
                                    .truncate(),
                                );
                                (thumbnail_rect, icon_rect)
                            })
                            .inner
                        })
                        .inner
                    });
                let (thumbnail_rect, icon_rect) = response.inner;
                let card_rect = response.response.rect;
                out.slots.push(SwitcherSlot {
                    window: entry.window,
                    thumbnail: thumbnail_rect,
                    icon: icon_rect,
                });
                if selected {
                    ui.painter().rect_stroke(
                        card_rect,
                        egui::CornerRadius::same(10),
                        egui::Stroke::new(2.0, theme.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                let action = UiAction::SwitcherSelect(entry.window);
                if response.response.clicked() {
                    out.actions.push(action.clone());
                }
                out.register(Widget {
                    action,
                    action_label: "switcher.select",
                    text: entry.title.clone(),
                    rect: card_rect,
                    icon_rect: Some(icon_rect),
                });
            }
        });
    });
    content.response.rect = panel;
    out.content_rect = panel;
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::bevy_ecs::prelude::Entity;

    #[test]
    fn one_action_per_entry_and_inside_the_panel() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = SwitcherView {
            width: HashF32(376.0),
            height: HashF32(190.0),
            density: Density::Comfortable,
            selected: 1,
            entries: vec![
                SwitcherEntry {
                    window: Entity::PLACEHOLDER,
                    title: "First".to_owned(),
                    app_id: "one".to_owned(),
                    icon: None,
                    icon_path: None,
                },
                SwitcherEntry {
                    window: Entity::from_bits(7),
                    title: "Second".to_owned(),
                    app_id: "two".to_owned(),
                    icon: None,
                    icon_path: None,
                },
            ],
        };
        let constraint = view.size();
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_switcher(ui, &view, theme, out),
        );
        crate::test_util::assert_layout_invariants(&out, constraint);
        assert_eq!(
            out.widgets
                .iter()
                .filter(|widget| matches!(widget.action, UiAction::SwitcherSelect(_)))
                .count(),
            2
        );
        for widget in out
            .widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::SwitcherSelect(_)))
        {
            let icon = widget.icon_rect.expect("switcher icon slot");
            assert!(widget.rect.contains_rect(icon));
        }
    }

    #[test]
    fn titles_do_not_overlap_and_stay_above_the_panel_bottom() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = SwitcherView {
            width: HashF32(376.0),
            height: HashF32(190.0),
            density: Density::Comfortable,
            selected: 0,
            entries: vec![
                SwitcherEntry {
                    window: Entity::PLACEHOLDER,
                    title: "A window title that is intentionally much longer than the card"
                        .to_owned(),
                    app_id: "one".to_owned(),
                    icon: None,
                    icon_path: None,
                },
                SwitcherEntry {
                    window: Entity::from_bits(7),
                    title: "Second window with another long title".to_owned(),
                    app_id: "two".to_owned(),
                    icon: None,
                    icon_path: None,
                },
            ],
        };
        let constraint = view.size();
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_switcher(ui, &view, theme, out),
        );
        crate::test_util::assert_layout_invariants(&out, constraint);
        let cards = out
            .widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::SwitcherSelect(_)))
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 2);
        crate::test_util::assert_no_overlap(&cards);
        let text_nodes = out
            .widgets
            .iter()
            .filter(|widget| widget.text.contains("window"))
            .collect::<Vec<_>>();
        crate::test_util::assert_no_overlap(&text_nodes);
        for card in cards {
            assert!(out.content_rect.expand(0.5).contains_rect(card.rect));
        }
    }

    #[test]
    fn clicking_a_card_emits_switcher_select_for_its_window() {
        let theme = Theme::resolve(&Default::default(), true);
        let view = SwitcherView {
            width: HashF32(376.0),
            height: HashF32(190.0),
            density: Density::Comfortable,
            selected: 0,
            entries: vec![
                SwitcherEntry {
                    window: Entity::PLACEHOLDER,
                    title: "First".to_owned(),
                    app_id: "one".to_owned(),
                    icon: None,
                    icon_path: None,
                },
                SwitcherEntry {
                    window: Entity::from_bits(7),
                    title: "Second".to_owned(),
                    app_id: "two".to_owned(),
                    icon: None,
                    icon_path: None,
                },
            ],
        };
        let constraint = view.size();
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            view.density,
            theme,
            Vec::new(),
            |ui, _icons, out| paint_switcher(ui, &view, theme, out),
        );
        for entry in &view.entries {
            let widget = out
                .widgets
                .iter()
                .find(|widget| widget.action == UiAction::SwitcherSelect(entry.window))
                .expect("switcher card");
            let clicked = crate::test_util::click_widget(
                &egui::Context::default(),
                crate::test_util::test_viewport(),
                constraint,
                view.density,
                theme,
                widget,
                |ui, _icons, out| paint_switcher(ui, &view, theme, out),
            );
            assert!(
                clicked
                    .actions
                    .contains(&UiAction::SwitcherSelect(entry.window)),
                "clicking {:?} did not emit SwitcherSelect: {:?}",
                entry.title,
                clicked.actions
            );
        }
    }
}

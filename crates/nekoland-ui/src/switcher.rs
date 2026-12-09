use std::hash::{Hash, Hasher};

use egui::{
    Align2, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use nekoland_shell::{UiAction, ui::Density};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct SwitcherEntry {
    pub window: nekoland_shell::bevy_ecs::prelude::Entity,
    pub title: String,
    pub app_id: String,
    pub thumbnail: Option<Rect>,
    pub icon: Option<String>,
    pub icon_path: Option<std::path::PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitcherView {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub selected: usize,
    pub entries: Vec<SwitcherEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwitcherCardMetrics {
    pub padding: f32,
    pub gap: f32,
    pub card_width: f32,
    pub height: f32,
}

impl SwitcherCardMetrics {
    pub fn of(view: &SwitcherView) -> Self {
        Self::for_size(view.width, view.height, view.entries.len())
    }

    pub fn for_size(width: f32, height: f32, count: usize) -> Self {
        let padding = 8.0;
        let gap = 8.0;
        let card_width = if count == 0 {
            (width - padding * 2.0).max(1.0)
        } else {
            ((width - padding * 2.0 - gap * (count.saturating_sub(1)) as f32) / count as f32)
                .max(80.0)
        };
        Self {
            padding,
            gap,
            card_width,
            height: (height - padding * 2.0).max(1.0),
        }
    }

    /// Card rectangle in surface-local coordinates.
    pub fn card(self, index: usize) -> Rect {
        Rect::from_min_size(
            Pos2::new(
                self.padding + index as f32 * (self.card_width + self.gap),
                self.padding,
            ),
            Vec2::new(self.card_width, self.height),
        )
    }

    /// Thumbnail rectangle in surface-local coordinates. It is the same
    /// rectangle for egui placeholder painting and bridge window compositing.
    pub fn thumbnail(self, index: usize) -> Rect {
        let card = self.card(index);
        let width = (card.width() - 20.0).max(1.0);
        let height = (card.height() * 0.62 - 20.0).max(1.0);
        Rect::from_min_size(
            Pos2::new(card.left() + 10.0, card.top() + 10.0),
            Vec2::new(width, height),
        )
    }

    pub fn icon(self, index: usize) -> Rect {
        let card = self.card(index);
        Rect::from_center_size(
            Pos2::new(card.center().x, card.bottom() - 52.0),
            Vec2::splat(44.0),
        )
    }
}

impl SwitcherEntry {
    /// Thumbnail rectangle in surface-local coordinates.
    ///
    /// `thumbnail` stores a card-local rectangle so the bridge can translate
    /// it exactly once by the card origin. Legacy views or entries without a
    /// stored rectangle fall back to the shared card metrics.
    pub fn thumbnail_rect(&self, layout: SwitcherCardMetrics, index: usize) -> Rect {
        self.thumbnail.map_or_else(
            || layout.thumbnail(index),
            |thumbnail| {
                let card = layout.card(index);
                Rect::from_min_size(
                    Pos2::new(card.left() + thumbnail.min.x, card.top() + thumbnail.min.y),
                    thumbnail.size(),
                )
            },
        )
    }
}

impl Hash for SwitcherView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.selected.hash(state);
        self.entries.hash(state);
    }
}

impl Hash for SwitcherEntry {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.window.hash(state);
        self.title.hash(state);
        self.app_id.hash(state);
        if let Some(rect) = self.thumbnail {
            (
                rect.min.x.to_bits(),
                rect.min.y.to_bits(),
                rect.max.x.to_bits(),
                rect.max.y.to_bits(),
            )
                .hash(state);
        }
        self.icon.hash(state);
        self.icon_path.hash(state);
    }
}

pub fn paint_switcher(
    ui: &mut Ui,
    view: &SwitcherView,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseSwitcher);
    }
    let metrics = Metrics::of(view.density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    ui.painter()
        .rect_filled(panel, CornerRadius::same(16), theme.surface_1);
    ui.painter().rect_stroke(
        panel,
        CornerRadius::same(16),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    if view.entries.is_empty() {
        ui.painter().text(
            panel.center(),
            Align2::CENTER_CENTER,
            "没有窗口",
            FontId::proportional(metrics.bar_font),
            theme.text_2,
        );
        return;
    }
    let layout = SwitcherCardMetrics::of(view);
    for (index, entry) in view.entries.iter().enumerate() {
        let rect = layout.card(index);
        let response = ui.interact(
            rect,
            Id::unique(("switcher-card", entry.window)),
            Sense::click(),
        );
        let selected = index == view.selected;
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            if selected {
                theme.surface_3
            } else {
                theme.surface_2
            },
        );
        if selected {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(2.0, theme.accent),
                StrokeKind::Inside,
            );
        }
        if entry.thumbnail.is_some() {
            let preview = entry.thumbnail_rect(layout, index);
            ui.painter()
                .rect_filled(preview, CornerRadius::same(8), theme.surface_3);
        }
        let icon = layout.icon(index);
        ui.painter()
            .rect_filled(icon, CornerRadius::same(11), theme.surface_3);
        let initial = entry
            .app_id
            .chars()
            .next()
            .or_else(|| entry.title.chars().next())
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        ui.painter().text(
            icon.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(21.0),
            theme.text,
        );
        ui.painter().text(
            Pos2::new(rect.center().x, icon.bottom() + 12.0),
            Align2::CENTER_TOP,
            truncate(&entry.title, 24),
            FontId::proportional(metrics.bar_font - 1.0),
            theme.text,
        );
        widgets.push(Widget {
            action: UiAction::SwitcherSelect(entry.window),
            action_label: "switcher.select".to_owned(),
            text: entry.title.clone(),
            rect,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(UiAction::SwitcherSelect(entry.window));
        }
    }
}

fn truncate(input: &str, limit: usize) -> String {
    let mut chars = input.chars();
    let prefix: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::bevy_ecs::prelude::Entity;

    #[test]
    fn switcher_cards_register_one_action_per_entry() {
        let first = Entity::PLACEHOLDER;
        let view = SwitcherView {
            width: 376.0,
            height: 190.0,
            density: Density::Comfortable,
            selected: 1,
            entries: vec![
                SwitcherEntry {
                    window: first,
                    title: "First".to_owned(),
                    app_id: "one".to_owned(),
                    thumbnail: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(10.0, 10.0))),
                    icon: None,
                    icon_path: None,
                },
                SwitcherEntry {
                    window: Entity::from_bits(7),
                    title: "Second".to_owned(),
                    app_id: "two".to_owned(),
                    thumbnail: None,
                    icon: None,
                    icon_path: None,
                },
            ],
        };
        let (widgets, _) = crate::run_ui_frame(376.0, 190.0, |ui, widgets, clicked| {
            paint_switcher(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        let cards = widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::SwitcherSelect(_)))
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 2);
        assert!(
            cards
                .iter()
                .all(|widget| { widget.rect.max.x <= 376.0 && widget.rect.max.y <= 190.0 })
        );
    }

    #[test]
    fn thumbnail_rects_are_card_local_and_do_not_add_the_card_offset_twice() {
        let view = SwitcherView {
            width: 376.0,
            height: 190.0,
            density: Density::Comfortable,
            selected: 0,
            entries: vec![SwitcherEntry {
                window: Entity::PLACEHOLDER,
                title: "First".to_owned(),
                app_id: "one".to_owned(),
                thumbnail: Some(Rect::from_min_size(
                    Pos2::new(10.0, 10.0),
                    Vec2::new(100.0, 60.0),
                )),
                icon: None,
                icon_path: None,
            }],
        };
        let layout = SwitcherCardMetrics::of(&view);
        let card = layout.card(0);
        let thumbnail = view.entries[0].thumbnail_rect(layout, 0);
        assert_eq!(thumbnail.min, card.min + Vec2::new(10.0, 10.0));
        assert!(card.contains_rect(thumbnail));
        assert_eq!(
            thumbnail,
            Rect::from_min_size(
                Pos2::new(card.min.x + 10.0, card.min.y + 10.0),
                Vec2::new(100.0, 60.0),
            )
        );
    }

    #[test]
    fn switcher_icon_rect_is_shared_by_painting_and_the_bridge() {
        let layout = SwitcherCardMetrics::for_size(376.0, 190.0, 2);
        let icon = layout.icon(1);
        let card = layout.card(1);
        assert_eq!(icon.width(), 44.0);
        assert_eq!(icon.height(), 44.0);
        assert_eq!(icon.center().x, card.center().x);
        assert_eq!(icon.bottom(), card.bottom() - 30.0);
        assert!(card.contains_rect(icon));
    }
}

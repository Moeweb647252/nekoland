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
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwitcherView {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub selected: usize,
    pub entries: Vec<SwitcherEntry>,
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
    let padding = 8.0;
    let gap = 8.0;
    let card_width =
        ((view.width - padding * 2.0 - gap * (view.entries.len().saturating_sub(1)) as f32)
            / view.entries.len() as f32)
            .max(80.0);
    let card = Rect::from_min_size(
        Pos2::new(padding, padding),
        Vec2::new(card_width, view.height - padding * 2.0),
    );
    for (index, entry) in view.entries.iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(card.left() + index as f32 * (card_width + gap), card.top()),
            card.size(),
        );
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
        let icon = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 52.0),
            Vec2::splat(44.0),
        );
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

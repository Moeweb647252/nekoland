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
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CancelPower);
    }
    let metrics = Metrics::of(view.density);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let panel = if view.confirm.is_some() {
        centered_panel(screen, 360.0, 190.0)
    } else {
        centered_panel(screen, 420.0, 190.0)
    };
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
        let panel = centered_panel(screen, 360.0, 190.0);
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
            false,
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
            true,
            metrics,
            theme,
            widgets,
            clicked,
        );
        return;
    }

    let panel = centered_panel(screen, 420.0, 190.0);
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

fn centered_panel(screen: Rect, width: f32, height: f32) -> Rect {
    let size = Vec2::new(
        width.min(screen.width() - 32.0),
        height.min(screen.height() - 32.0),
    );
    Rect::from_center_size(screen.center(), size)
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
    });
    if response.clicked() {
        clicked.push(action);
    }
}

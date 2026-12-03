use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::{UiAction, ui::OsdKind};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct OsdView {
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub value: Option<f32>,
    pub kind: OsdKind,
}

impl Hash for OsdView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.text.hash(state);
        self.value.map(f32::to_bits).hash(state);
        (match self.kind {
            OsdKind::Info => 0u8,
            OsdKind::Volume => 1,
            OsdKind::Brightness => 2,
            OsdKind::Error => 3,
        })
        .hash(state);
    }
}

pub fn paint_osd(
    ui: &mut Ui,
    view: &OsdView,
    theme: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let metrics = Metrics::of(nekoland_shell::ui::Density::Comfortable);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let painter = ui.painter().clone();
    painter.rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    painter.rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );

    let icon = Rect::from_min_size(Pos2::new(14.0, 14.0), Vec2::splat(28.0));
    match view.kind {
        OsdKind::Volume | OsdKind::Brightness => {
            painter.circle_filled(icon.center(), 13.0, theme.surface_2);
            painter.text(
                icon.center(),
                Align2::CENTER_CENTER,
                if view.kind == OsdKind::Volume {
                    "声"
                } else {
                    "亮"
                },
                FontId::proportional(13.0),
                theme.text,
            );
        }
        OsdKind::Error => {
            painter.circle_filled(icon.center(), 13.0, theme.surface_2);
            painter.text(
                icon.center(),
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional(14.0),
                theme.text,
            );
        }
        OsdKind::Info => {}
    }

    painter.text(
        Pos2::new(icon.right() + 12.0, panel.top() + 22.0),
        Align2::LEFT_CENTER,
        &view.text,
        FontId::proportional(metrics.bar_font),
        theme.text,
    );
    if let Some(value) = view.value {
        painter.text(
            Pos2::new(panel.right() - 16.0, panel.top() + 22.0),
            Align2::RIGHT_CENTER,
            format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as u8),
            FontId::proportional(metrics.bar_font - 1.0),
            theme.text_2,
        );
        let slider = Rect::from_min_size(
            Pos2::new(14.0, panel.top() + 48.0),
            Vec2::new(panel.width() - 28.0, 22.0),
        );
        painter.rect_filled(slider, CornerRadius::same(4), theme.surface_3);
        painter.rect_filled(
            Rect::from_min_size(
                slider.min,
                Vec2::new(slider.width() * value.clamp(0.0, 1.0), slider.height()),
            ),
            CornerRadius::same(4),
            theme.accent,
        );
        let response = ui.interact(
            slider,
            Id::unique(("osd-slider", view.text.as_str())),
            Sense::click_and_drag(),
        );
        if (response.clicked() || response.dragged())
            && let Some(pointer) = ui.input(|input| input.pointer.interact_pos())
        {
            let value = ((pointer.x - slider.left()) / slider.width().max(1.0)).clamp(0.0, 1.0);
            clicked.push(match view.kind {
                OsdKind::Brightness => UiAction::SetBrightness((value * 100.0) as u8),
                _ => UiAction::SetVolume((value * 100.0) as u8),
            });
        }
        widgets.push(Widget {
            action: match view.kind {
                OsdKind::Brightness => UiAction::SetBrightness((value * 100.0) as u8),
                _ => UiAction::SetVolume((value * 100.0) as u8),
            },
            action_label: "osd.slider".to_owned(),
            text: view.text.clone(),
            rect: slider,
        });
    }
}

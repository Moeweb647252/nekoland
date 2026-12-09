use std::hash::{Hash, Hasher};

use egui::{Align2, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use nekoland_shell::{
    UiAction,
    ui::{Density, OsdKind},
};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct OsdView {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub text: String,
    pub value: Option<f32>,
    pub kind: OsdKind,
}

impl Hash for OsdView {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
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
    let metrics = Metrics::of(view.density);
    let layout = nekoland_shell::ui::OsdMetrics::of(view.value.is_some(), view.density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(view.width, view.height));
    let painter = ui.painter().clone();
    painter.rect_filled(panel, CornerRadius::same(14), theme.surface_1);
    painter.rect_stroke(
        panel,
        CornerRadius::same(14),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );

    let icon = Rect::from_min_size(
        Pos2::new(layout.padding, layout.padding),
        Vec2::splat(layout.icon_size),
    );
    match view.kind {
        OsdKind::Volume | OsdKind::Brightness => {
            painter.circle_filled(icon.center(), layout.icon_center_radius, theme.surface_2);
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
            painter.circle_filled(icon.center(), layout.icon_center_radius, theme.surface_2);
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
        Pos2::new(layout.text_left, layout.value_top),
        Align2::LEFT_CENTER,
        &view.text,
        FontId::proportional(metrics.bar_font),
        theme.text,
    );
    if let Some(value) = view.value {
        painter.text(
            Pos2::new(layout.value_right, layout.value_top),
            Align2::RIGHT_CENTER,
            format!("{}%", (value.clamp(0.0, 1.0) * 100.0).round() as u8),
            FontId::proportional(metrics.bar_font - 1.0),
            theme.text_2,
        );
        let Some(slider_layout) = layout.slider else {
            return;
        };
        let slider = Rect::from_min_size(
            Pos2::new(slider_layout.rect.x as f32, slider_layout.rect.y as f32),
            Vec2::new(
                slider_layout.rect.width as f32,
                slider_layout.rect.height as f32,
            ),
        );
        let track = Rect::from_center_size(
            slider.center(),
            Vec2::new(slider.width(), slider_layout.track_height),
        );
        painter.rect_filled(track, CornerRadius::same(3), theme.surface_3);
        painter.rect_filled(
            Rect::from_min_size(
                track.min,
                Vec2::new(track.width() * value.clamp(0.0, 1.0), track.height()),
            ),
            CornerRadius::same(3),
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
            rect: track,
            icon_rect: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_osd_registers_a_slider_inside_the_panel() {
        let view = OsdView {
            width: 280.0,
            height: 78.0,
            density: Density::Comfortable,
            text: "音量".to_owned(),
            value: Some(0.42),
            kind: OsdKind::Volume,
        };
        let (widgets, _) = crate::run_ui_frame(280.0, 78.0, |ui, widgets, clicked| {
            paint_osd(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        assert!(widgets.iter().any(|widget| {
            widget.action == UiAction::SetVolume(42) && widget.action_label == "osd.slider"
        }));
        assert!(
            widgets
                .iter()
                .all(|widget| widget.rect.max.x <= 280.0 && widget.rect.max.y <= view.height),
            "OSD controls escaped the panel: {widgets:?}"
        );
    }

    #[test]
    fn compact_osd_uses_its_own_geometry() {
        let layout = nekoland_shell::ui::OsdMetrics::of(true, Density::Compact);
        let view = OsdView {
            width: layout.width,
            height: layout.height,
            density: Density::Compact,
            text: "音量".to_owned(),
            value: Some(0.42),
            kind: OsdKind::Volume,
        };
        let (widgets, _) = crate::run_ui_frame(view.width, view.height, |ui, widgets, clicked| {
            paint_osd(
                ui,
                &view,
                Theme::resolve(&Default::default(), true),
                widgets,
                clicked,
            );
        });
        let slider = widgets
            .iter()
            .find(|widget| widget.action_label == "osd.slider")
            .expect("compact OSD slider");
        assert!(
            slider.rect.max.y <= view.height,
            "compact slider escaped its panel: {slider:?}"
        );
    }
}

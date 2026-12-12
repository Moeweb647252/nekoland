//! OSD: volume, brightness, information and errors (07 §8, R-UI-8).

use egui::{Align, Layout, Ui};
use nekoland_shell::ui::{Density, OsdKind};

use crate::{
    HashF32, IconCache, Theme, UiOutput,
    widgets::{SliderKind, SliderSpec, paint_icon, panel_frame, pill_slider, sides_row},
};

pub const OSD_WIDTH: f32 = 280.0;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OsdView {
    pub density: Density,
    pub text: String,
    pub value: Option<HashF32>,
    pub kind: OsdKind,
}

impl OsdView {
    pub fn content_size(&self, density: Density) -> egui::Vec2 {
        let metrics = crate::Metrics::of(density);
        let padding = metrics.panel_padding;
        let rows = if self.value.is_some() { 2.0 } else { 1.0 };
        egui::vec2(
            OSD_WIDTH,
            padding * 2.0 + metrics.control_height * rows + metrics.bar_font + 4.0,
        )
    }
}

pub fn paint_osd(
    ui: &mut Ui,
    view: &OsdView,
    icons: &mut IconCache,
    theme: Theme,
    out: &mut UiOutput,
) {
    let padding = crate::Metrics::of(view.density).panel_padding;
    let panel = panel_frame(ui, theme, 14, padding, |ui| {
        let icon_name = match view.kind {
            OsdKind::Volume => {
                if view.value.is_some_and(|value| value.0 <= 0.001) {
                    "volume_off"
                } else {
                    "volume_up"
                }
            }
            OsdKind::Brightness => "light_mode",
            OsdKind::Error => "escape",
            OsdKind::Info => "more_horiz",
        };
        let label = view.text.clone();
        sides_row(
            ui,
            ui.spacing().interact_size.y,
            ui.spacing().item_spacing.x,
            |ui| {
                let icon_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(24.0, ui.spacing().interact_size.y),
                );
                paint_icon(ui, icons, icon_name, icon_rect, theme.text);
                ui.add_space(32.0);
                ui.add(egui::Label::new(egui::RichText::new(&label).color(theme.text)).truncate());
                icon_rect
            },
            |ui| {
                if let Some(value) = view.value {
                    let text = format!("{}%", (value.0.clamp(0.0, 1.0) * 100.0).round() as u8);
                    ui.label(egui::RichText::new(text).color(theme.text_2));
                }
                egui::Rect::NOTHING
            },
        );
        if let Some(value) = view.value {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let kind = match view.kind {
                        OsdKind::Brightness => SliderKind::Brightness,
                        _ => SliderKind::Volume,
                    };
                    pill_slider(
                        ui,
                        out,
                        theme,
                        SliderSpec {
                            label: &view.text,
                            value: value.0,
                            available: true,
                            kind,
                            action_label: "osd.slider",
                        },
                    );
                },
            );
        }
    });
    out.content_rect = panel.response.rect;
}

pub fn osd_content_size(view: &OsdView) -> egui::Vec2 {
    view.content_size(view.density)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{
        assert_idle_no_repaint, assert_layout_invariants, assert_no_overlap, click_widget,
        run_ui_frame_full, test_viewport,
    };
    use nekoland_shell::UiAction;

    fn view(kind: OsdKind, value: Option<f32>, density: Density) -> OsdView {
        OsdView {
            density,
            text: match kind {
                OsdKind::Volume => "音量",
                OsdKind::Brightness => "亮度",
                OsdKind::Info => "已连接",
                OsdKind::Error => "连接失败",
            }
            .to_owned(),
            value: value.map(HashF32),
            kind,
        }
    }

    #[test]
    fn all_osd_kinds_fit_and_idle_without_repainting() {
        let theme = Theme::resolve(&Default::default(), true);
        for density in [Density::Compact, Density::Comfortable] {
            for (kind, value) in [
                (OsdKind::Volume, Some(0.42)),
                (OsdKind::Brightness, Some(0.7)),
                (OsdKind::Info, None),
                (OsdKind::Error, None),
            ] {
                let view = view(kind, value, density);
                let constraint = view.content_size(density);
                let (out, full) =
                    run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, icons, out| {
                        paint_osd(ui, &view, icons, theme, out)
                    });
                assert_layout_invariants(&out, constraint);
                let widgets = out.widgets.iter().collect::<Vec<_>>();
                assert_no_overlap(&widgets);
                assert_idle_no_repaint(&full, test_viewport());
            }
        }
    }

    #[test]
    fn slider_clicks_emit_volume_or_brightness() {
        let theme = Theme::resolve(&Default::default(), true);
        let density = Density::Comfortable;
        for (kind, expected) in [
            (OsdKind::Volume, "SetVolume"),
            (OsdKind::Brightness, "SetBrightness"),
        ] {
            let view = view(kind, Some(0.4), density);
            let constraint = view.content_size(density);
            let (out, _) =
                run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, icons, out| {
                    paint_osd(ui, &view, icons, theme, out)
                });
            let slider = out
                .widgets
                .iter()
                .find(|widget| widget.action_label == "osd.slider")
                .expect("OSD slider");
            let ctx = egui::Context::default();
            let clicked = click_widget(
                &ctx,
                test_viewport(),
                constraint,
                density,
                theme,
                slider,
                |ui, icons, out| paint_osd(ui, &view, icons, theme, out),
            );
            let emitted = clicked.actions.iter().any(|action| match expected {
                "SetVolume" => matches!(action, UiAction::SetVolume(_)),
                "SetBrightness" => matches!(action, UiAction::SetBrightness(_)),
                _ => unreachable!(),
            });
            assert!(
                emitted,
                "slider did not emit {expected}: {:?}",
                clicked.actions
            );
        }
    }

    #[test]
    fn osd_content_rect_is_the_painted_panel_and_fits_the_constraint() {
        let theme = Theme::resolve(&Default::default(), true);
        for density in [Density::Compact, Density::Comfortable] {
            for (kind, value) in [
                (OsdKind::Volume, Some(0.42)),
                (OsdKind::Brightness, Some(0.7)),
                (OsdKind::Info, None),
                (OsdKind::Error, None),
            ] {
                let view = view(kind, value, density);
                let constraint = view.content_size(density);
                let (out, _) =
                    run_ui_frame_full(constraint, density, theme, Vec::new(), |ui, icons, out| {
                        paint_osd(ui, &view, icons, theme, out)
                    });
                assert!((out.content_rect.width() - constraint.x).abs() <= 0.5);
                assert!(out.content_rect.height() > 0.0);
                assert!(out.content_rect.height() <= constraint.y + 0.5);
                assert!(
                    out.widgets
                        .iter()
                        .all(|widget| out.content_rect.expand(0.5).contains_rect(widget.rect)),
                    "{kind:?}/{density:?}: painted panel does not cover its widgets: {:?}",
                    out.content_rect
                );
            }
        }
    }
}

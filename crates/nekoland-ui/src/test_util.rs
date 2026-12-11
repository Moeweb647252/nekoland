//! Real-font test harness (spec 07 §2.8/§2.9, 11 §6).

use std::{sync::Arc, time::Duration};

use egui::{Context, Event, Pos2, Rect, Vec2, ViewportId, ViewportInfo};
use nekoland_shell::ui::Density;

use crate::{Theme, UiOutput, Widget};

fn test_font_set() -> crate::FontSet {
    let bytes: &'static [u8] = include_bytes!("../../nekoland/tests/fonts/DejaVuSans.ttf");
    let face = crate::FontFace {
        bytes: Arc::new(bytes),
        index: 0,
    };
    crate::FontSet {
        regular: Some(face.clone()),
        bold: Some(face.clone()),
        cjk_regular: Some(face.clone()),
        cjk_bold: Some(face),
    }
}

pub fn test_viewport() -> ViewportId {
    ViewportId::from_hash_of("nekoland-ui-real-font-test")
}

pub fn run_ui_frame_full(
    constraint: Vec2,
    density: Density,
    theme: Theme,
    events: Vec<Event>,
    mut paint: impl FnMut(&mut egui::Ui, &mut crate::IconCache, &mut UiOutput),
) -> (UiOutput, egui::FullOutput) {
    let ctx = Context::default();
    ctx.set_fonts(test_font_set().definitions());
    ctx.set_visuals_of(egui::Theme::Dark, crate::theme_visuals(theme, density));
    let viewport = test_viewport();
    let mut input = egui::RawInput {
        viewport_id: viewport,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, constraint)),
        focused: true,
        events,
        ..Default::default()
    };
    input.viewports.insert(
        viewport,
        ViewportInfo {
            native_pixels_per_point: Some(1.0),
            inner_rect: input.screen_rect,
            ..Default::default()
        },
    );
    let mut event_output = None;
    let mut result = None;
    // The first pass settles egui's own font/initialization repaint request.
    // Production contexts are already warm, so idle assertions look at the
    // settled pass, which must not schedule anything.
    for pass in 0..3 {
        let mut frame_input = input.clone();
        if pass != 1 {
            frame_input.events.clear();
        }
        frame_input.time = Some(f64::from(pass));
        let mut out = UiOutput::default();
        let mut icons = crate::IconCache::default();
        let mut full = ctx.run_ui(frame_input, |ui| {
            out.clear();
            paint(ui, &mut icons, &mut out);
            if !out.content_rect.is_positive() {
                out.content_rect = Rect::from_min_size(Pos2::ZERO, constraint);
            }
        });
        full.textures_delta.clear();
        if pass == 1 && !input.events.is_empty() {
            event_output = Some(out.clone());
        }
        if pass < 2 {
            full.drop_without_applying_deltas();
        } else {
            result = Some((out, full));
        }
    }
    let (out, full) = result.expect("at least one UI pass");
    (event_output.unwrap_or(out), full)
}

pub fn assert_layout_invariants(out: &UiOutput, constraint: Vec2) {
    assert!(
        out.content_rect.is_positive(),
        "content_rect must be non-empty"
    );
    let bounds = Rect::from_min_size(Pos2::ZERO, constraint).expand(0.5);
    assert!(
        out.content_rect.min.x >= bounds.min.x
            && out.content_rect.min.y >= bounds.min.y
            && out.content_rect.max.x <= bounds.max.x
            && out.content_rect.max.y <= bounds.max.y,
        "content_rect {:?} is outside constraint {bounds:?}",
        out.content_rect
    );
    assert!(
        out.content_rect.width() <= bounds.width() + 2.0,
        "content_rect {:?} is wider than constraint {bounds:?}",
        out.content_rect
    );
    assert!(
        out.content_rect.height() <= bounds.height() + 2.0,
        "content_rect {:?} is taller than constraint {bounds:?}",
        out.content_rect
    );
    for widget in &out.widgets {
        assert!(
            widget.rect.min.x >= bounds.min.x
                && widget.rect.min.y >= bounds.min.y
                && widget.rect.max.x <= bounds.max.x
                && widget.rect.max.y <= bounds.max.y,
            "widget {:?} is outside constraint {bounds:?}",
            widget
        );
        assert!(
            widget.rect.width() <= bounds.width() + 2.0,
            "widget {:?} is wider than constraint {bounds:?}",
            widget
        );
        assert!(
            out.content_rect.expand(0.5).contains_rect(widget.rect),
            "widget {:?} is outside content {:?}",
            widget,
            out.content_rect
        );
    }
}

pub fn assert_no_overlap(widgets: &[&Widget]) {
    for (index, a) in widgets.iter().enumerate() {
        for b in &widgets[index + 1..] {
            assert!(
                !a.rect.intersects(b.rect),
                "widgets overlap: {:?} and {:?}",
                a,
                b
            );
        }
    }
}

pub fn click_widget(
    ctx: &Context,
    viewport: ViewportId,
    constraint: Vec2,
    density: Density,
    theme: Theme,
    widget: &Widget,
    mut paint: impl FnMut(&mut egui::Ui, &mut crate::IconCache, &mut UiOutput),
) -> UiOutput {
    let point = widget.rect.center();
    let events = [
        Event::PointerMoved(point),
        Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        },
        Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        },
    ];
    ctx.set_fonts(test_font_set().definitions());
    ctx.set_visuals_of(egui::Theme::Dark, crate::theme_visuals(theme, density));
    let mut final_out = UiOutput::default();
    let frame_events = [
        Vec::new(),
        vec![events[0].clone()],
        vec![events[1].clone(), events[2].clone()],
    ];
    for events in frame_events {
        let mut input = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, constraint)),
            events,
            ..Default::default()
        };
        input.viewports.insert(
            viewport,
            ViewportInfo {
                native_pixels_per_point: Some(1.0),
                inner_rect: input.screen_rect,
                ..Default::default()
            },
        );
        let mut out = UiOutput::default();
        let mut icons = crate::IconCache::default();
        let mut output = ctx.run_ui(input, |ui| {
            out.clear();
            paint(ui, &mut icons, &mut out);
        });
        output.textures_delta.clear();
        output.drop_without_applying_deltas();
        final_out = out;
    }
    let _ = (density, theme);
    final_out
}

pub fn assert_idle_no_repaint(full_output: &egui::FullOutput, viewport: ViewportId) {
    let delay = full_output
        .viewport_output
        .get(&viewport)
        .map_or(Duration::MAX, |output| output.repaint_delay);
    assert_eq!(
        delay,
        Duration::MAX,
        "idle UI requested a repaint in {delay:?}"
    );
}

pub fn assert_multipass_idempotent(
    constraint: Vec2,
    density: Density,
    theme: Theme,
    mut paint: impl FnMut(&mut egui::Ui, &mut crate::IconCache, &mut UiOutput),
) {
    let single = std::cell::RefCell::new(None);
    let (out, _) = run_ui_frame_full(constraint, density, theme, Vec::new(), {
        let paint = &mut paint;
        let single = &single;
        move |ui, icons, out| {
            paint(ui, icons, out);
            *single.borrow_mut() = Some((out.actions.clone(), out.widgets.len()));
        }
    });
    let single = single.into_inner();
    let first = std::cell::RefCell::new(None);
    let (discarded, _) = run_ui_frame_full(constraint, density, theme, Vec::new(), {
        let paint = &mut paint;
        let first = &first;
        move |ui, icons, out| {
            paint(ui, icons, out);
            if first.borrow().is_none() {
                *first.borrow_mut() = Some((out.actions.clone(), out.widgets.len()));
                ui.ctx().request_discard("test");
            }
        }
    });
    let single = single.expect("single-pass output");
    let first = first.into_inner().expect("first-pass output");
    assert_eq!(single.0, first.0, "actions changed between passes");
    assert_eq!(single.1, first.1, "widget count changed between passes");
    assert_eq!(out.actions, discarded.actions);
    assert_eq!(out.widgets.len(), discarded.widgets.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::UiAction;

    fn widget(action_label: &'static str, rect: Rect) -> Widget {
        Widget {
            action: UiAction::Consume,
            action_label: action_label.to_owned(),
            text: action_label.to_owned(),
            rect,
            icon_rect: None,
        }
    }

    #[test]
    fn overlap_detection_rejects_crossing_widgets() {
        let left = widget("left", Rect::from_min_size(Pos2::ZERO, Vec2::splat(40.0)));
        let right = widget(
            "right",
            Rect::from_min_size(Pos2::new(20.0, 0.0), Vec2::splat(40.0)),
        );
        let result = std::panic::catch_unwind(|| assert_no_overlap(&[&left, &right]));
        assert!(
            result.is_err(),
            "overlap detection missed intersecting widgets"
        );
    }

    #[test]
    fn multipass_idempotent_accepts_a_discarding_paint() {
        let theme = Theme::resolve(&Default::default(), true);
        assert_multipass_idempotent(
            Vec2::new(320.0, 200.0),
            Density::Comfortable,
            theme,
            |ui, _icons, out| {
                let (rect, response) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 44.0),
                    egui::Sense::click(),
                );
                let _ = response;
                out.register(widget("multipass", rect));
            },
        );
    }

    #[test]
    fn empty_frame_is_idle() {
        let theme = Theme::resolve(&Default::default(), true);
        let (_, full) = run_ui_frame_full(
            Vec2::new(320.0, 200.0),
            Density::Comfortable,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                let _ = (ui, out);
            },
        );
        assert_idle_no_repaint(&full, test_viewport());
    }
}

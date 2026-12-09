use std::hash::{Hash, Hasher};

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2,
};
use nekoland_shell::{UiAction, apps::AppEntry, ui::Density};

use crate::{Metrics, Theme, Widget};

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchpadState {
    pub width: f32,
    pub height: f32,
    pub density: Density,
    pub apps: Vec<AppEntry>,
    /// Changes whenever the shell replaces the application list. The view
    /// hash uses this instead of re-hashing every entry each frame (13
    /// R-PERF-10); painting still reads the stable entries directly.
    pub apps_revision: u64,
    pub query: String,
    pub page: u32,
    pub context_app: Option<String>,
    pub focus_search: bool,
}

/// Pointer bookkeeping that must survive between frames but is not part of
/// the painted view. Keeping it outside egui's temp data avoids stale page
/// targets surviving a drag that left the edge without stopping.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LaunchpadDrag {
    pub background_origin: Option<Pos2>,
    /// Horizontal offset of the current page grid while the background drag is
    /// tracking the finger. This is presentation state: the committed page
    /// remains in the shell until the drag is released.
    pub page_offset: f32,
}

impl Hash for LaunchpadState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.apps_revision.hash(state);
        self.query.hash(state);
        self.page.hash(state);
        self.context_app.hash(state);
        self.focus_search.hash(state);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn paint_launchpad(
    ui: &mut Ui,
    state: &LaunchpadState,
    density: Density,
    theme: Theme,
    drag: &mut LaunchpadDrag,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height));
    ui.painter().rect_filled(
        panel,
        CornerRadius::ZERO,
        egui::Color32::from_rgba_unmultiplied(
            theme.surface_1.r(),
            theme.surface_1.g(),
            theme.surface_1.b(),
            238,
        ),
    );
    let background_id = Id::unique("launchpad-background");
    let background = ui.interact(panel, background_id, Sense::click_and_drag());
    if background.is_pointer_button_down_on()
        && drag.background_origin.is_none()
        && let Some(position) = ui.input(|input| input.pointer.press_origin())
    {
        drag.background_origin = Some(position);
    }
    if background.clicked() && !background.dragged() {
        clicked.push(UiAction::CloseLaunchpad);
    }

    let compact = state.width < 700.0;
    let search_width = (state.width * 0.48)
        .clamp(240.0, 560.0)
        .min((state.width - 32.0).max(1.0));
    let search = Rect::from_min_size(
        Pos2::new(
            (state.width - search_width) * 0.5,
            if compact { 16.0 } else { 26.0 },
        ),
        Vec2::new(
            search_width,
            if density == Density::Comfortable {
                48.0
            } else {
                40.0
            },
        ),
    );
    ui.painter().rect_filled(
        search,
        CornerRadius::same((search.height() * 0.5) as u8),
        theme.surface_2,
    );
    ui.painter().rect_stroke(
        search,
        CornerRadius::same((search.height() * 0.5) as u8),
        Stroke::new(1.0, theme.outline),
        StrokeKind::Inside,
    );
    let mut query = state.query.clone();
    let edit_rect = search.shrink2(Vec2::new(14.0, 5.0));
    let edit = ui.put(
        edit_rect,
        TextEdit::singleline(&mut query)
            .hint_text("搜索应用")
            .desired_width(edit_rect.width())
            .text_color(theme.text)
            .background_color(Color32::TRANSPARENT)
            .font(FontId::proportional(metrics.bar_font + 1.0)),
    );
    // Focus the search box once so typing works right after opening. The theme
    // disables the caret blink (13 R-PERF-4), so an idle focused box schedules
    // no repaint; avoid re-requesting focus once it is held.
    if state.focus_search && !edit.has_focus() && state.query.is_empty() {
        edit.request_focus();
    }
    widgets.push(Widget {
        action: UiAction::Consume,
        action_label: "launchpad.search".to_owned(),
        text: if query.is_empty() {
            "搜索应用".to_owned()
        } else {
            query.clone()
        },
        rect: search,
        icon_rect: None,
    });
    if edit.changed() {
        clicked.push(UiAction::SetLaunchpadQuery(query.clone()));
    }
    if edit.has_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseLaunchpad);
    }

    let normalized = query.trim().to_lowercase();
    let query = normalized.as_str();
    let filtered: Vec<&AppEntry> = state
        .apps
        .iter()
        .filter(|app| !app.hidden)
        .filter(|app| app.matches_query(query))
        .collect();

    if filtered.is_empty() {
        ui.painter().text(
            Pos2::new(state.width * 0.5, state.height * 0.5),
            Align2::CENTER_CENTER,
            if normalized.is_empty() {
                "没有可启动的应用"
            } else {
                "没有匹配的应用"
            },
            FontId::proportional(metrics.bar_font + 2.0),
            theme.text_3,
        );
        return;
    }

    let landscape = state.width >= state.height;
    let columns = if landscape { 7 } else { 5 };
    let rows = if landscape { 5 } else { 6 };
    let per_page = (columns * rows).max(1);
    let page_count = filtered.len().div_ceil(per_page);
    let page = (state.page as usize).min(page_count.saturating_sub(1));
    let start = page * per_page;
    let end = (start + per_page).min(filtered.len());
    let mut page_offset = drag.page_offset;
    if background.dragged() {
        if let (Some(origin), Some(position)) = (
            drag.background_origin,
            ui.input(|input| input.pointer.interact_pos()),
        ) {
            page_offset = position.x - origin.x;
            page_offset = page_offset.clamp(-state.width, state.width);
            if page == 0 {
                page_offset = page_offset.min(0.0);
            }
            if page + 1 >= page_count {
                page_offset = page_offset.max(0.0);
            }
        }
    } else if !background.is_pointer_button_down_on() {
        page_offset = 0.0;
    }
    drag.page_offset = page_offset;
    let grid_top = search.bottom() + if compact { 14.0 } else { 24.0 };
    let grid_bottom = state.height - if compact { 28.0 } else { 38.0 };
    let grid_width = (state.width - if compact { 24.0 } else { 64.0 }).max(1.0);
    let grid_height = (grid_bottom - grid_top).max(1.0);
    let cell_width = grid_width / columns as f32;
    let cell_height = grid_height / rows as f32;
    let icon_size = match (landscape, density) {
        (true, Density::Compact) => 72.0,
        (true, Density::Comfortable) => 80.0,
        (false, Density::Compact) => 64.0,
        (false, Density::Comfortable) => 72.0,
    };
    let grid_left = (state.width - grid_width) * 0.5;
    let mut drag_target = None;
    for (offset, app) in filtered[start..end].iter().enumerate() {
        let index = start + offset;
        let column = offset % columns;
        let row = offset / columns;
        let committed_cell = Rect::from_min_size(
            Pos2::new(
                grid_left + column as f32 * cell_width,
                grid_top + row as f32 * cell_height,
            ),
            Vec2::new(cell_width, cell_height),
        );
        // Hit geometry stays committed so an active drag cannot be lost when
        // the page moves under the pointer; only the painted grid follows.
        let cell = committed_cell.translate(Vec2::new(page_offset, 0.0));
        let icon = Rect::from_center_size(
            Pos2::new(cell.center().x, cell.top() + cell_height * 0.42),
            Vec2::splat(icon_size),
        );
        let response = ui.interact(
            committed_cell,
            Id::unique(("launchpad-app", app.id.as_str())),
            Sense::click_and_drag(),
        );
        if response.hovered() || response.dragged() {
            ui.painter()
                .rect_filled(cell.shrink(4.0), CornerRadius::same(12), theme.surface_2);
        }
        if !normalized.is_empty() && index == 0 {
            ui.painter().rect_stroke(
                cell.shrink(4.0),
                CornerRadius::same(12),
                Stroke::new(2.0, theme.accent),
                StrokeKind::Inside,
            );
        }
        let tint = icon_tint(&app.id, theme);
        ui.painter()
            .rect_filled(icon, CornerRadius::same((icon_size * 0.18) as u8), tint);
        let initial = app
            .name
            .chars()
            .next()
            .unwrap_or('A')
            .to_uppercase()
            .to_string();
        if response.dragged() {
            let drag_rect =
                Rect::from_center_size(icon.center() + response.drag_delta(), icon.size());
            ui.painter().rect_filled(
                drag_rect,
                CornerRadius::same((icon_size * 0.18) as u8),
                egui::Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), 210),
            );
            ui.painter().text(
                drag_rect.center(),
                Align2::CENTER_CENTER,
                initial.clone(),
                FontId::proportional(icon_size * 0.36),
                Color32::WHITE,
            );
        }
        ui.painter().text(
            icon.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(icon_size * 0.36),
            Color32::WHITE,
        );
        ui.painter().text(
            Pos2::new(cell.center().x, icon.bottom() + 7.0),
            Align2::CENTER_TOP,
            truncate(&app.name, if landscape { 12 } else { 9 }),
            FontId::proportional(metrics.bar_font - 2.0),
            theme.text,
        );
        widgets.push(Widget {
            action: UiAction::LaunchApp(app.id.clone()),
            action_label: "launchpad.app".to_owned(),
            text: app.name.clone(),
            // The dump/test geometry stays on the committed page. Real input
            // uses `committed_cell`; only the overlay icon follows the finger.
            rect: committed_cell,
            icon_rect: Some(icon),
        });
        if response.clicked() {
            clicked.push(UiAction::LaunchApp(app.id.clone()));
        }
        if response.secondary_clicked() {
            clicked.push(UiAction::OpenLaunchpadContext(app.id.clone()));
        }
        let edge_id = Id::unique(("launchpad-edge-page", app.id.as_str()));
        if !response.dragged() && !response.drag_stopped() {
            ui.data_mut(|data| data.remove_temp::<Option<u32>>(edge_id));
        }
        if response.dragged()
            && let Some(position) = ui.input(|input| input.pointer.interact_pos())
        {
            let edge_gutter = metrics.edge_gutter();
            let edge_page = if position.x < edge_gutter {
                (page > 0).then(|| page as u32 - 1)
            } else if position.x > state.width - edge_gutter {
                (page + 1 < page_count).then(|| page as u32 + 1)
            } else {
                None
            };
            ui.data_mut(|data| data.insert_temp(edge_id, edge_page));
        }
        if response.drag_stopped() {
            let target_page = ui
                .data(|data| data.get_temp::<Option<u32>>(edge_id))
                .flatten();
            if let Some(target_page) = target_page {
                clicked.push(UiAction::SetLaunchpadPage(target_page));
            } else if let Some(position) = ui.input(|input| input.pointer.interact_pos())
                && let Some(target) = grid_index_at(
                    position,
                    grid_left,
                    grid_top,
                    columns,
                    rows,
                    cell_width,
                    cell_height,
                    start,
                    filtered.len(),
                )
                && target != index
            {
                drag_target = Some((app.id.clone(), filtered[target].id.clone()));
            }
            ui.data_mut(|data| data.remove_temp::<Option<u32>>(edge_id));
        }
    }
    if let Some((id, before)) = drag_target {
        clicked.push(UiAction::ReorderLaunchpadApp {
            id,
            before: Some(before),
        });
    }

    if ui.input(|input| input.key_pressed(Key::ArrowLeft)) && page > 0 {
        clicked.push(UiAction::SetLaunchpadPage(page as u32 - 1));
    }
    if ui.input(|input| input.key_pressed(Key::ArrowRight)) && page + 1 < page_count {
        clicked.push(UiAction::SetLaunchpadPage(page as u32 + 1));
    }
    let raw_wheel = ui.input(|input| {
        input
            .raw
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::MouseWheel {
                    delta,
                    unit,
                    source,
                    ..
                } => {
                    let points = match unit {
                        egui::MouseWheelUnit::Point => *delta,
                        egui::MouseWheelUnit::Line => *delta * 16.0,
                        egui::MouseWheelUnit::Page => *delta * state.height,
                    };
                    (matches!(
                        source,
                        egui::MouseWheelSource::Wheel | egui::MouseWheelSource::Unknown
                    ))
                    .then_some(points)
                }
                _ => None,
            })
            .fold(Vec2::ZERO, |total, delta| total + delta)
    });
    let wheel = raw_wheel + ui.input(|input| input.smooth_scroll_delta);
    if wheel.x.abs() > wheel.y.abs() && wheel.x.abs() > 0.1 {
        if wheel.x < 0.0 && page + 1 < page_count {
            clicked.push(UiAction::NextLaunchpadPage);
        } else if wheel.x > 0.0 && page > 0 {
            clicked.push(UiAction::PreviousLaunchpadPage);
        }
    }
    if !normalized.is_empty()
        && ui.input(|input| input.key_pressed(Key::Enter))
        && let Some(first) = filtered.first()
    {
        clicked.push(UiAction::LaunchApp(first.id.clone()));
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseLaunchpad);
    }

    if background.drag_stopped() {
        let start = drag.background_origin.take();
        drag.page_offset = 0.0;
        let end = ui.input(|input| input.pointer.interact_pos());
        if let (Some(start), Some(end)) = (start, end) {
            let dragged_pages = ((start.x - end.x) / state.width).round() as i64;
            let target_page = (page as i64 + dragged_pages).clamp(0, page_count as i64 - 1);
            if target_page != page as i64 {
                clicked.push(UiAction::SetLaunchpadPage(target_page as u32));
            }
        }
    }

    if page_count > 1 {
        let dot_gap = metrics.control_height;
        let total = (page_count.saturating_sub(1)) as f32 * dot_gap;
        let y = state.height - (dot_gap * 0.5 + 8.0);
        for dot_page in 0..page_count {
            let center = Pos2::new(
                state.width * 0.5 - total * 0.5 + dot_page as f32 * dot_gap,
                y,
            );
            let rect = Rect::from_center_size(center, Vec2::splat(dot_gap));
            let dot = ui.interact(
                rect,
                Id::unique(("launchpad-dot", dot_page)),
                Sense::click(),
            );
            ui.painter().circle_filled(
                center,
                if dot_page == page { 4.0 } else { 3.0 },
                if dot_page == page {
                    theme.text
                } else {
                    theme.text_3
                },
            );
            if dot.clicked() {
                clicked.push(UiAction::SetLaunchpadPage(dot_page as u32));
            }
            widgets.push(Widget {
                action: UiAction::SetLaunchpadPage(dot_page as u32),
                action_label: "launchpad.page".to_owned(),
                text: format!("第 {} 页", dot_page + 1),
                rect,
                icon_rect: None,
            });
        }
    }

    if let Some(id) = &state.context_app
        && let Some(app) = state.apps.iter().find(|app| &app.id == id)
    {
        paint_context_menu(ui, state, app, theme, metrics.bar_font, widgets, clicked);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_context_menu(
    ui: &mut Ui,
    state: &LaunchpadState,
    app: &AppEntry,
    theme: Theme,
    font: f32,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
) {
    let width = 286.0_f32.min(state.width - 32.0);
    let height = 96.0;
    let menu = Rect::from_min_size(
        Pos2::new((state.width - width) * 0.5, (state.height - height) * 0.55),
        Vec2::new(width, height),
    );
    ui.painter().rect_filled(
        menu.expand(1.0),
        CornerRadius::same(12),
        Color32::from_black_alpha(80),
    );
    ui.painter()
        .rect_filled(menu, CornerRadius::same(12), theme.surface_2);
    let background = ui.interact(
        Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, state.height)),
        Id::unique("launchpad-context-background"),
        Sense::click(),
    );
    if background.clicked() {
        clicked.push(UiAction::CloseLaunchpadContext);
    }
    let rows = [
        (
            "打开 desktop 文件所在位置",
            UiAction::OpenDesktopFile(app.id.clone()),
            "launchpad.context.reveal",
        ),
        (
            "从 Launchpad 隐藏",
            UiAction::HideLaunchpadApp(app.id.clone()),
            "launchpad.context.hide",
        ),
    ];
    for (index, (label, action, action_label)) in rows.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            Pos2::new(menu.left() + 6.0, menu.top() + 6.0 + index as f32 * 42.0),
            Vec2::new(menu.width() - 12.0, 38.0),
        );
        let response = ui.interact(
            rect,
            Id::unique(("launchpad-context", index)),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), theme.surface_3);
        }
        ui.painter().text(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(font),
            theme.text,
        );
        widgets.push(Widget {
            action: action.clone(),
            action_label: action_label.to_owned(),
            text: label.to_owned(),
            rect,
            icon_rect: None,
        });
        if response.clicked() {
            clicked.push(action);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn grid_index_at(
    position: Pos2,
    left: f32,
    top: f32,
    columns: usize,
    rows: usize,
    cell_width: f32,
    cell_height: f32,
    start: usize,
    total: usize,
) -> Option<usize> {
    if position.x < left
        || position.y < top
        || position.x >= left + columns as f32 * cell_width
        || position.y >= top + rows as f32 * cell_height
    {
        return None;
    }
    let column = ((position.x - left) / cell_width).floor() as usize;
    let row = ((position.y - top) / cell_height).floor() as usize;
    let index = start + row * columns + column;
    (index < total).then_some(index)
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

fn icon_tint(id: &str, theme: Theme) -> Color32 {
    let seed = id.bytes().fold(0u32, |value, byte| {
        value.wrapping_mul(31).wrapping_add(byte as u32)
    });
    let r = (48 + (seed & 0x3f)) as u8;
    let g = (72 + ((seed >> 6) & 0x3f)) as u8;
    let b = (112 + ((seed >> 12) & 0x5f)) as u8;
    let color = Color32::from_rgb(r, g, b);
    if theme.surface_1.r() > 180 {
        color
    } else {
        color.linear_multiply(0.9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nekoland_shell::apps::AppEntry;
    use std::path::PathBuf;

    fn app(id: &str) -> AppEntry {
        AppEntry {
            id: id.to_owned(),
            name: id.to_owned(),
            exec: Vec::new(),
            icon: None,
            icon_path: Some(PathBuf::from("/tmp/icon.png")),
            desktop_path: None,
            keywords: Vec::new(),
            hidden: false,
            search_haystack: format!("{id}\n{id}"),
        }
    }

    #[test]
    fn launchpad_widgets_register_the_icon_rect_not_the_whole_cell() {
        let ctx = egui::Context::default();
        ctx.memory_mut(|memory| memory.set_everything_is_visible(true));
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: vec![app("neko.one"), app("neko.two")],
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        let mut drag = LaunchpadDrag::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(state.width, state.height),
            )),
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            paint_launchpad(
                ui,
                &state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut drag,
                &mut widgets,
                &mut clicked,
            );
        });
        output.drop_without_applying_deltas();

        let cells: Vec<_> = widgets
            .iter()
            .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
            .collect();
        assert_eq!(cells.len(), 2);
        for widget in &cells {
            let icon = widget
                .icon_rect
                .expect("Launchpad app widgets must register their icon rect");
            assert!((icon.width() - 80.0).abs() < 0.01);
            assert!((icon.height() - 80.0).abs() < 0.01);
            assert!(
                widget.rect.width() > icon.width(),
                "the interactive cell must stay larger than the icon rect"
            );
            assert!(
                widget.rect.contains_rect(icon),
                "the icon rect must stay inside the interactive cell"
            );
        }
        drag.page_offset = -25.0;
        let mut moved_widgets = Vec::new();
        let mut moved_clicked = Vec::new();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                ..Default::default()
            },
            |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut moved_widgets,
                    &mut moved_clicked,
                );
            },
        );
        output.drop_without_applying_deltas();
        let mut moved_cells = moved_widgets
            .iter()
            .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
            .map(|widget| widget.icon_rect.unwrap_or(widget.rect));
        assert!(
            moved_cells.next().is_some_and(|rect| rect.width() > 0.0),
            "dragging offset must keep painted geometry valid"
        );
    }

    #[test]
    fn a_single_wheel_notch_turns_the_page_once() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let viewport = egui::ViewportId::from_hash_of("launchpad-wheel-test");
        let mut drag = LaunchpadDrag::default();
        let mut clicked = Vec::new();
        for frame in 0..2 {
            let events = if frame == 0 {
                Vec::new()
            } else {
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(-16.0, 0.0),
                    modifiers: egui::Modifiers::default(),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                }]
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                max_texture_side: Some(2048),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
            clicked.retain(|action| !matches!(action, UiAction::CloseLaunchpad));
        }
        assert!(
            clicked.contains(&UiAction::NextLaunchpadPage),
            "one wheel notch did not turn the page: {clicked:?}"
        );
    }

    #[test]
    fn a_background_horizontal_drag_turns_the_page_without_closing_the_launchpad() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let viewport = egui::ViewportId::from_hash_of("launchpad-drag-test");
        let mut drag = LaunchpadDrag::default();
        let start = Pos2::new(700.0, 780.0);
        let end = Pos2::new(0.0, 780.0);
        let mut clicked = Vec::new();
        for frame in 0..7 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(start)],
                1 => vec![egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                2 => Vec::new(),
                3 => vec![egui::Event::PointerMoved(start.lerp(end, 0.25))],
                4 => vec![egui::Event::PointerMoved(end)],
                5 => Vec::new(),
                _ => vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicked.contains(&UiAction::SetLaunchpadPage(1)),
            "background drag did not turn the page: {clicked:?}"
        );
        assert!(
            !clicked.contains(&UiAction::CloseLaunchpad),
            "background drag was treated as a blank click"
        );
    }

    #[test]
    fn a_background_drag_under_half_a_page_snaps_back_without_turning() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let viewport = egui::ViewportId::from_hash_of("launchpad-short-drag-test");
        let mut drag = LaunchpadDrag::default();
        let start = Pos2::new(900.0, 780.0);
        let end = Pos2::new(600.0, 780.0);
        let mut clicked = Vec::new();
        for frame in 0..6 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(start)],
                1 => vec![egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                2 => Vec::new(),
                3 => vec![egui::Event::PointerMoved(end)],
                4 => Vec::new(),
                _ => vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            !clicked
                .iter()
                .any(|action| matches!(action, UiAction::SetLaunchpadPage(_))),
            "a short drag must snap back to the current page: {clicked:?}"
        );
        assert!(
            !clicked.contains(&UiAction::CloseLaunchpad),
            "a short drag must not close the Launchpad"
        );
    }

    #[test]
    fn a_background_drag_tracks_the_finger_and_clears_the_offset_on_release() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let viewport = egui::ViewportId::from_hash_of("launchpad-follow-test");
        let mut drag = LaunchpadDrag::default();
        let start = Pos2::new(900.0, 780.0);
        let end = Pos2::new(500.0, 780.0);
        let mut clicked = Vec::new();
        let mut tracked = None;
        let mut baseline_cells = None;
        let mut tracked_cells = None;
        let mut baseline_icons = None;
        let mut tracked_icons = None;
        let mut released_offset = None;
        for frame in 0..6 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(start)],
                1 => vec![egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                2 => vec![egui::Event::PointerMoved(end)],
                3 => Vec::new(),
                _ => vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
            let cells = widgets
                .iter()
                .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
                .map(|widget| widget.rect)
                .collect::<Vec<_>>();
            let icons = widgets
                .iter()
                .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
                .filter_map(|widget| widget.icon_rect)
                .collect::<Vec<_>>();
            if frame == 1 {
                baseline_cells = Some(cells.clone());
                baseline_icons = Some(icons.clone());
            }
            if frame == 2 {
                tracked = Some(drag.page_offset);
                tracked_cells = Some(cells);
                tracked_icons = Some(icons);
            }
            if frame == 5 {
                released_offset = Some(drag.page_offset);
            }
        }
        assert!(
            tracked.is_some_and(|offset| (offset - (end.x - start.x)).abs() < 0.01),
            "the grid should follow the finger while dragging"
        );
        assert!(
            tracked_icons
                .as_ref()
                .zip(baseline_icons.as_ref())
                .is_some_and(|(tracked, baseline)| {
                    tracked.len() == baseline.len()
                        && tracked.iter().zip(baseline).all(|(a, b)| {
                            (a.left() - b.left() - (end.x - start.x)).abs() < 0.01
                                && (a.top() - b.top()).abs() < 0.01
                        })
                }),
            "the bridge overlay must follow the painted grid"
        );
        assert!(
            tracked_cells
                .as_ref()
                .zip(baseline_cells.as_ref())
                .is_some_and(|(tracked, baseline)| tracked == baseline),
            "the registered control geometry must not follow the visual offset"
        );
        assert_eq!(released_offset, Some(0.0));
    }

    #[test]
    fn dragging_an_icon_to_the_right_edge_turns_the_page_instead_of_reordering() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let viewport = egui::ViewportId::from_hash_of("launchpad-edge-drag-test");
        let mut drag = LaunchpadDrag::default();
        let start = Pos2::new(500.0, 240.0);
        let end = Pos2::new(1320.0, 240.0);
        let mut clicked = Vec::new();
        for frame in 0..7 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(start)],
                1 => vec![egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                2 => vec![egui::Event::PointerMoved(start.lerp(end, 0.5))],
                3 => vec![egui::Event::PointerMoved(end)],
                4 => Vec::new(),
                _ => vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, state.height),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut widgets = Vec::new();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut widgets,
                    &mut clicked,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicked.contains(&UiAction::SetLaunchpadPage(1)),
            "edge drag did not turn the page: {clicked:?}"
        );
        assert!(
            !clicked
                .iter()
                .any(|action| matches!(action, UiAction::ReorderLaunchpadApp { .. })),
            "edge drag must not reorder the icon: {clicked:?}"
        );
        assert!(
            !clicked.contains(&UiAction::CloseLaunchpad),
            "edge drag must not close the Launchpad"
        );
    }

    #[test]
    fn page_dots_have_full_touch_targets_without_overlap() {
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let mut drag = LaunchpadDrag::default();
        let (widgets, _) = crate::run_ui_frame(1333.0, 800.0, |ui, widgets, clicked| {
            paint_launchpad(
                ui,
                &state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut drag,
                widgets,
                clicked,
            );
        });
        let mut hits = widgets
            .iter()
            .filter(|widget| widget.action_label == "launchpad.page")
            .map(|widget| widget.rect)
            .collect::<Vec<_>>();
        hits.sort_by(|a, b| a.left().total_cmp(&b.left()));
        assert_eq!(hits.len(), 2);
        let slot = Metrics::of(Density::Comfortable).control_height;
        assert!(
            hits.iter()
                .all(|hit| hit.width() == slot && hit.height() == slot),
            "page dot slots must follow the shared slot geometry: {hits:?}"
        );
        assert!(
            hits[0].right() <= hits[1].left(),
            "page dot touch targets overlap: {hits:?}"
        );
        assert!(
            slot >= 44.0,
            "page-dot touch slots must stay at least one control height: {slot}"
        );
    }

    #[test]
    fn page_dots_do_not_register_a_second_overlay_rect() {
        let state = LaunchpadState {
            width: 1333.0,
            height: 800.0,
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let mut drag = LaunchpadDrag::default();
        let (widgets, _) = crate::run_ui_frame(1333.0, 800.0, |ui, widgets, clicked| {
            paint_launchpad(
                ui,
                &state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut drag,
                widgets,
                clicked,
            );
        });
        assert!(
            widgets
                .iter()
                .filter(|widget| widget.action_label == "launchpad.page")
                .all(|widget| widget.icon_rect.is_none()),
            "page dots must use their real rect, not an overlay icon rect"
        );
    }
}

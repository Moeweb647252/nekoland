use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, vec2,
};
use nekoland_shell::{UiAction, apps::AppEntry, ui::Density};

use crate::{
    HashF32, Metrics, Theme, Widget,
    widgets::{centered_square, equal_grid},
};

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchpadState {
    pub width: HashF32,
    pub height: HashF32,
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

pub fn paint_launchpad(
    ui: &mut Ui,
    state: &LaunchpadState,
    density: Density,
    theme: Theme,
    drag: &mut LaunchpadDrag,
    out: &mut crate::UiOutput,
) {
    let metrics = Metrics::of(density);
    let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width.0, state.height.0));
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
    out.content_rect = panel;
    let background_id = Id::unique("launchpad-background");
    let background = ui.interact(panel, background_id, Sense::click_and_drag());
    if background.is_pointer_button_down_on()
        && drag.background_origin.is_none()
        && let Some(position) = ui.input(|input| input.pointer.press_origin())
    {
        drag.background_origin = Some(position);
    }
    if background.clicked() && !background.dragged() {
        out.actions.push(UiAction::CloseLaunchpad);
    }

    let compact = state.width.0 < 700.0;
    let search_width = (state.width.0 * 0.48)
        .clamp(240.0, 560.0)
        .min((state.width.0 - 32.0).max(1.0));
    let search_height = if density == Density::Comfortable {
        48.0
    } else {
        40.0
    };
    let search = ui
        .vertical_centered(|ui| {
            ui.add_space(if compact { 16.0 } else { 26.0 });
            let (rect, response) =
                ui.allocate_exact_size(vec2(search_width, search_height), Sense::hover());
            ui.painter().rect_filled(
                rect,
                CornerRadius::same((rect.height() * 0.5) as u8),
                theme.surface_2,
            );
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same((rect.height() * 0.5) as u8),
                Stroke::new(1.0, theme.outline),
                StrokeKind::Inside,
            );
            (rect, response)
        })
        .inner;
    let mut query = state.query.clone();
    let search = search.0;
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
    out.register(Widget {
        action: UiAction::Consume,
        action_label: "launchpad.search",
        text: if query.is_empty() {
            "搜索应用".to_owned()
        } else {
            query.clone()
        },
        rect: search,
        icon_rect: None,
    });
    if edit.changed() {
        out.actions.push(UiAction::SetLaunchpadQuery(query.clone()));
    }
    if edit.has_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        out.actions.push(UiAction::CloseLaunchpad);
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
            Pos2::new(state.width.0 * 0.5, state.height.0 * 0.5),
            Align2::CENTER_CENTER,
            if normalized.is_empty() {
                "没有可启动的应用"
            } else {
                "没有匹配的应用"
            },
            FontId::proportional(metrics.bar_font + 2.0),
            theme.text_3,
        );
        out.content_rect = panel;
        return;
    }

    let landscape = state.width.0 >= state.height.0;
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
            page_offset = page_offset.clamp(-state.width.0, state.width.0);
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
    let grid_gap = Vec2::new(8.0, 8.0);
    let grid_width = (state.width.0 - if compact { 24.0 } else { 64.0 }).max(1.0);
    let grid_top = search.bottom() + if compact { 14.0 } else { 24.0 };
    let dot_gap = metrics.control_height;
    let dot_row_height = (dot_gap + 8.0).min(state.height.0);
    let grid_bottom = state.height.0
        - if page_count > 1 {
            dot_row_height + 4.0
        } else if compact {
            28.0
        } else {
            38.0
        };
    let grid_height = (grid_bottom - grid_top).max(1.0);
    let cell_width = (grid_width - grid_gap.x * (columns - 1) as f32) / columns as f32;
    let cell_height = ((grid_height - grid_gap.y * (rows - 1) as f32) / rows as f32).max(1.0);
    let grid_height = cell_height * rows as f32 + grid_gap.y * (rows - 1) as f32;
    let icon_size = match (landscape, density) {
        (true, Density::Compact) => 72.0,
        (true, Density::Comfortable) => 80.0,
        (false, Density::Compact) => 64.0,
        (false, Density::Comfortable) => 72.0,
    };
    let mut drag_target = None;
    let page_apps = &filtered[start..end];
    let mut cells = Vec::new();
    let page_start = start;
    let _cell_rects = ui
        .scope_builder(
            egui::UiBuilder::new().max_rect(Rect::from_min_size(
                Pos2::new((state.width.0 - grid_width) * 0.5, grid_top),
                Vec2::new(grid_width, grid_height),
            )),
            |ui| {
                equal_grid(
                    ui,
                    columns,
                    rows,
                    grid_gap,
                    |offset, committed_cell, _ui| {
                        cells.push((offset, committed_cell));
                    },
                )
                .inner
            },
        )
        .inner;
    for (offset, committed_cell) in cells {
        if offset >= page_apps.len() {
            break;
        }
        let app = page_apps[offset];
        let index = page_start + offset;
        let committed_cell =
            Rect::from_min_size(committed_cell.min, Vec2::new(cell_width, cell_height));
        let cell = committed_cell.translate(Vec2::new(page_offset, 0.0));
        let icon_slot = Rect::from_min_size(
            Pos2::new(cell.left(), cell.top()),
            Vec2::new(cell.width(), cell.height() * 0.56),
        );
        let icon = centered_square(icon_slot, icon_size);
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
        let label_rect = Rect::from_min_max(
            Pos2::new(cell.left() + 4.0, icon.bottom() + 7.0),
            Pos2::new(cell.right() - 4.0, cell.bottom()),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(label_rect), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&app.name)
                        .font(FontId::proportional(metrics.bar_font - 2.0))
                        .color(theme.text),
                )
                .truncate(),
            );
        });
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
        let label_bottom = (committed_cell.bottom() - 8.0)
            .min(committed_cell.top() + icon.bottom() - icon_slot.top());
        let debug_rect = Rect::from_min_max(
            committed_cell.min,
            Pos2::new(committed_cell.right(), label_bottom),
        );
        out.register(Widget {
            action: UiAction::LaunchApp(app.id.clone()),
            action_label: "launchpad.app",
            text: app.name.clone(),
            // The dump/test geometry stays on the committed page. Real input
            // uses `committed_cell`; only the overlay icon follows the finger.
            rect: debug_rect,
            icon_rect: Some(icon),
        });
        if response.clicked() {
            out.actions.push(UiAction::LaunchApp(app.id.clone()));
        }
        if response.secondary_clicked() {
            out.actions
                .push(UiAction::OpenLaunchpadContext(app.id.clone()));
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
            } else if position.x > state.width.0 - edge_gutter {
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
                out.actions.push(UiAction::SetLaunchpadPage(target_page));
            } else if let Some(position) = ui.input(|input| input.pointer.interact_pos())
                && let Some(target) = grid_index_at(
                    LaunchpadGrid {
                        left: (state.width.0 - grid_width) * 0.5,
                        top: grid_top,
                        columns,
                        rows,
                        cell_width,
                        cell_height,
                    },
                    position,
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
        out.actions.push(UiAction::ReorderLaunchpadApp {
            id,
            before: Some(before),
        });
    }

    if ui.input(|input| input.key_pressed(Key::ArrowLeft)) && page > 0 {
        out.actions
            .push(UiAction::SetLaunchpadPage(page as u32 - 1));
    }
    if ui.input(|input| input.key_pressed(Key::ArrowRight)) && page + 1 < page_count {
        out.actions
            .push(UiAction::SetLaunchpadPage(page as u32 + 1));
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
                        egui::MouseWheelUnit::Page => *delta * state.height.0,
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
            out.actions.push(UiAction::NextLaunchpadPage);
        } else if wheel.x > 0.0 && page > 0 {
            out.actions.push(UiAction::PreviousLaunchpadPage);
        }
    }
    if !normalized.is_empty()
        && ui.input(|input| input.key_pressed(Key::Enter))
        && let Some(first) = filtered.first()
    {
        out.actions.push(UiAction::LaunchApp(first.id.clone()));
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        out.actions.push(UiAction::CloseLaunchpad);
    }

    if background.drag_stopped() {
        let start = drag.background_origin.take();
        drag.page_offset = 0.0;
        let end = ui.input(|input| input.pointer.interact_pos());
        if let (Some(start), Some(end)) = (start, end) {
            let dragged_pages = ((start.x - end.x) / state.width.0).round() as i64;
            let target_page = (page as i64 + dragged_pages).clamp(0, page_count as i64 - 1);
            if target_page != page as i64 {
                out.actions
                    .push(UiAction::SetLaunchpadPage(target_page as u32));
            }
        }
    }

    if page_count > 1 {
        let row_height = dot_row_height;
        let dot_row = Rect::from_min_size(
            Pos2::new(0.0, (state.height.0 - row_height).max(0.0)),
            Vec2::new(state.width.0, row_height),
        );
        let mut dot_rects = Vec::new();
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(dot_row)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for dot_page in 0..page_count {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(dot_gap), Sense::hover());
                        dot_rects.push((dot_page, rect));
                    }
                });
            },
        );
        for (dot_page, rect) in dot_rects {
            let center = rect.center();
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
                out.actions
                    .push(UiAction::SetLaunchpadPage(dot_page as u32));
            }
            out.register(Widget {
                action: UiAction::SetLaunchpadPage(dot_page as u32),
                action_label: "launchpad.page",
                text: format!("第 {} 页", dot_page + 1),
                rect,
                icon_rect: None,
            });
        }
    }

    if let Some(id) = &state.context_app
        && let Some(app) = state.apps.iter().find(|app| &app.id == id)
    {
        paint_context_menu(ui, state, app, theme, metrics.bar_font, out);
    }
}

fn paint_context_menu(
    ui: &mut Ui,
    state: &LaunchpadState,
    app: &AppEntry,
    theme: Theme,
    font: f32,
    out: &mut crate::UiOutput,
) {
    let width = 286.0_f32.min(state.width.0 - 32.0);
    let background = ui.interact(
        Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width.0, state.height.0)),
        Id::unique("launchpad-context-background"),
        Sense::click(),
    );
    if background.clicked() {
        out.actions.push(UiAction::CloseLaunchpadContext);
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
    ui.vertical_centered(|ui| {
        ui.add_space((state.height.0 - 96.0) * 0.55);
        ui.set_width(width);
        let menu = Rect::from_min_size(
            Pos2::new((state.width.0 - width) * 0.5, ui.cursor().top()),
            Vec2::new(width, 96.0),
        );
        ui.painter().rect_filled(
            menu.expand(1.0),
            CornerRadius::same(12),
            Color32::from_black_alpha(80),
        );
        ui.painter()
            .rect_filled(menu, CornerRadius::same(12), theme.surface_2);
        ui.add_space(6.0);
        for (index, (label, action, action_label)) in rows.into_iter().enumerate() {
            let (rect, response) = ui
                .allocate_exact_size(Vec2::new(ui.available_width() - 12.0, 38.0), Sense::click());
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
            out.register(Widget {
                action: action.clone(),
                action_label,
                text: label.to_owned(),
                rect,
                icon_rect: None,
            });
            if response.clicked() {
                out.actions.push(action);
            }
            if index == 0 {
                ui.add_space(4.0);
            }
        }
    });
}

#[derive(Clone, Copy)]
struct LaunchpadGrid {
    left: f32,
    top: f32,
    columns: usize,
    rows: usize,
    cell_width: f32,
    cell_height: f32,
}

fn grid_index_at(grid: LaunchpadGrid, position: Pos2, start: usize, total: usize) -> Option<usize> {
    if position.x < grid.left
        || position.y < grid.top
        || position.x >= grid.left + grid.columns as f32 * grid.cell_width
        || position.y >= grid.top + grid.rows as f32 * grid.cell_height
    {
        return None;
    }
    let column = ((position.x - grid.left) / grid.cell_width).floor() as usize;
    let row = ((position.y - grid.top) / grid.cell_height).floor() as usize;
    let index = start + row * grid.columns + column;
    (index < total).then_some(index)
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
            density: Density::Comfortable,
            apps: vec![app("neko.one"), app("neko.two")],
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let mut ui_out = crate::UiOutput::default();
        let mut drag = LaunchpadDrag::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(state.width.0, state.height.0),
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
                &mut ui_out,
            );
        });
        let widgets = ui_out.widgets.clone();
        output.drop_without_applying_deltas();

        let cells: Vec<_> = widgets
            .iter()
            .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
            .collect();
        assert_eq!(cells.len(), 2);
        let first_icon = cells[0]
            .icon_rect
            .expect("Launchpad app widgets must register their icon rect");
        for widget in &cells {
            let icon = widget
                .icon_rect
                .expect("Launchpad app widgets must register their icon rect");
            assert!(icon.width() <= 80.0 + 0.01);
            assert!(icon.height() <= 80.0 + 0.01);
            assert!((icon.width() - icon.height()).abs() < 0.01);
            assert!((icon.width() - first_icon.width()).abs() < 0.01);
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
        let mut moved_out = crate::UiOutput::default();
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width.0, state.height.0),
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
                    &mut moved_out,
                );
            },
        );
        output.drop_without_applying_deltas();
        let mut moved_cells = moved_out
            .widgets
            .iter()
            .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
            .map(|widget| widget.icon_rect.unwrap_or(widget.rect));
        assert!(
            moved_cells.next().is_some_and(|rect| rect.width() > 0.0),
            "dragging offset must keep painted geometry valid"
        );
    }

    #[test]
    fn launchpad_icons_do_not_overlap() {
        let state = LaunchpadState {
            width: HashF32(1333.0),
            height: HashF32(800.0),
            density: Density::Comfortable,
            apps: (0..35).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let theme = Theme::resolve(&Default::default(), true);
        let (out, _) = crate::test_util::run_ui_frame_full(
            Vec2::new(state.width.0, state.height.0),
            state.density,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                let mut drag = LaunchpadDrag::default();
                paint_launchpad(ui, &state, state.density, theme, &mut drag, out);
            },
        );
        let icons: Vec<Rect> = out
            .widgets
            .iter()
            .filter(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
            .filter_map(|widget| widget.icon_rect)
            .collect();
        assert_eq!(icons.len(), 35);
        for (index, icon) in icons.iter().enumerate() {
            assert!(
                icon.width() > 0.0 && icon.height() > 0.0,
                "icon {index} has empty geometry: {icon:?}"
            );
            for other in &icons[index + 1..] {
                assert!(
                    !icon.intersects(*other),
                    "Launchpad icon slots overlap: {icon:?} and {other:?}"
                );
            }
        }
    }

    #[test]
    fn launchpad_content_rect_is_the_full_panel_and_covers_widgets() {
        let state = LaunchpadState {
            width: HashF32(2000.0),
            height: HashF32(1200.0),
            density: Density::Comfortable,
            apps: (0..14).map(|index| app(&format!("neko.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let theme = Theme::resolve(&Default::default(), true);
        let (out, _) = crate::test_util::run_ui_frame_full(
            Vec2::new(state.width.0, state.height.0),
            state.density,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                let mut drag = LaunchpadDrag::default();
                paint_launchpad(ui, &state, state.density, theme, &mut drag, out);
            },
        );
        let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width.0, state.height.0));
        assert_eq!(out.content_rect, panel);
        assert!(
            out.widgets
                .iter()
                .all(|widget| panel.contains_rect(widget.rect))
        );
    }

    #[test]
    fn launchpad_right_click_opens_the_context_menu() {
        let state = LaunchpadState {
            width: HashF32(1333.0),
            height: HashF32(800.0),
            density: Density::Comfortable,
            apps: vec![app("neko.one")],
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let theme = Theme::resolve(&Default::default(), true);
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("launchpad-context-test");
        let mut drag = LaunchpadDrag::default();
        let mut actions = Vec::new();
        let mut icon: Option<Rect> = None;
        for frame in 0..4 {
            let events = match frame {
                0 | 1 => Vec::new(),
                2 => {
                    let center = icon.expect("app icon registered on the idle pass").center();
                    vec![
                        egui::Event::PointerMoved(center),
                        egui::Event::PointerButton {
                            pos: center,
                            button: egui::PointerButton::Secondary,
                            pressed: true,
                            modifiers: egui::Modifiers::default(),
                        },
                    ]
                }
                _ => {
                    let center = icon.expect("app icon").center();
                    vec![egui::Event::PointerButton {
                        pos: center,
                        button: egui::PointerButton::Secondary,
                        pressed: false,
                        modifiers: egui::Modifiers::default(),
                    }]
                }
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width.0, state.height.0),
                )),
                events,
                ..Default::default()
            };
            input.viewports.insert(
                viewport,
                egui::ViewportInfo {
                    native_pixels_per_point: Some(1.0),
                    inner_rect: input.screen_rect,
                    ..Default::default()
                },
            );
            let mut out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(ui, &state, state.density, theme, &mut drag, &mut out);
            });
            icon = out
                .widgets
                .iter()
                .find(|widget| matches!(&widget.action, UiAction::LaunchApp(_)))
                .and_then(|widget| widget.icon_rect)
                .or(icon);
            actions.extend(out.actions);
            output.drop_without_applying_deltas();
        }
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, UiAction::OpenLaunchpadContext(_))),
            "right click did not open the context menu: {actions:?}"
        );
    }

    #[test]
    fn a_single_wheel_notch_turns_the_page_once() {
        let ctx = egui::Context::default();
        let state = LaunchpadState {
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
                    Vec2::new(state.width.0, state.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut ui_out,
                );
            });
            clicked.extend(ui_out.actions.clone());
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
                    Vec2::new(state.width.0, state.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut ui_out,
                );
            });
            clicked.extend(ui_out.actions.clone());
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
                    Vec2::new(state.width.0, state.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut ui_out,
                );
            });
            clicked.extend(ui_out.actions.clone());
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
                    Vec2::new(state.width.0, state.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut ui_out,
                );
            });
            clicked.extend(ui_out.actions.clone());
            output.drop_without_applying_deltas();
            let widgets = &ui_out.widgets;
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
                    Vec2::new(state.width.0, state.height.0),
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
            let mut ui_out = crate::UiOutput::default();
            let output = ctx.run_ui(input, |ui| {
                paint_launchpad(
                    ui,
                    &state,
                    state.density,
                    Theme::resolve(&Default::default(), true),
                    &mut drag,
                    &mut ui_out,
                );
            });
            clicked.extend(ui_out.actions.clone());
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
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
            let mut ui_out = crate::UiOutput::default();
            paint_launchpad(
                ui,
                &state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut drag,
                &mut ui_out,
            );
            widgets.extend(ui_out.widgets);
            clicked.extend(ui_out.actions);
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
    fn multi_page_dots_sit_below_the_grid_without_covering_app_labels() {
        let state = LaunchpadState {
            width: HashF32(640.0),
            height: HashF32(480.0),
            density: Density::Comfortable,
            apps: (0..40).map(|index| app(&format!("app.{index}"))).collect(),
            apps_revision: 0,
            query: String::new(),
            page: 0,
            context_app: None,
            focus_search: false,
        };
        let theme = Theme::resolve(&Default::default(), true);
        let constraint = Vec2::new(state.width.0, state.height.0);
        let (out, _) = crate::test_util::run_ui_frame_full(
            constraint,
            state.density,
            theme,
            Vec::new(),
            |ui, _icons, out| {
                let mut drag = LaunchpadDrag::default();
                paint_launchpad(ui, &state, state.density, theme, &mut drag, out);
            },
        );
        crate::test_util::assert_layout_invariants(&out, constraint);
        let apps = out
            .widgets
            .iter()
            .filter(|widget| matches!(widget.action, UiAction::LaunchApp(_)))
            .collect::<Vec<_>>();
        let dots = out
            .widgets
            .iter()
            .filter(|widget| widget.action_label == "launchpad.page")
            .collect::<Vec<_>>();
        assert!(dots.len() > 1, "expected a second page");
        let labels_bottom = apps
            .iter()
            .map(|widget| widget.rect.bottom())
            .fold(0.0, f32::max);
        let dots_top = dots
            .iter()
            .map(|widget| widget.rect.top())
            .fold(f32::MAX, f32::min);
        assert!(
            labels_bottom <= dots_top,
            "app labels end at {labels_bottom}, dots start at {dots_top}"
        );
    }

    #[test]
    fn page_dots_do_not_register_a_second_overlay_rect() {
        let state = LaunchpadState {
            width: HashF32(1333.0),
            height: HashF32(800.0),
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
            let mut ui_out = crate::UiOutput::default();
            paint_launchpad(
                ui,
                &state,
                state.density,
                Theme::resolve(&Default::default(), true),
                &mut drag,
                &mut ui_out,
            );
            widgets.extend(ui_out.widgets);
            clicked.extend(ui_out.actions);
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

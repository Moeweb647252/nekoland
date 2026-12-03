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
    pub query: String,
    pub page: u32,
    pub context_app: Option<String>,
    pub focus_search: bool,
}

impl Hash for LaunchpadState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.height.to_bits().hash(state);
        self.density.hash(state);
        self.apps.hash(state);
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
    let background = ui.interact(panel, Id::unique("launchpad-background"), Sense::click());
    if background.clicked() {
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
    if state.focus_search {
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
    });
    if edit.changed() {
        clicked.push(UiAction::SetLaunchpadQuery(query.clone()));
    }
    if edit.has_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
        clicked.push(UiAction::CloseLaunchpad);
    }

    let normalized = query.trim().to_lowercase();
    let filtered: Vec<&AppEntry> = state
        .apps
        .iter()
        .filter(|app| !app.hidden)
        .filter(|app| normalized.is_empty() || app.matches_query(&normalized))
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
        let cell = Rect::from_min_size(
            Pos2::new(
                grid_left + column as f32 * cell_width,
                grid_top + row as f32 * cell_height,
            ),
            Vec2::new(cell_width, cell_height),
        );
        let icon = Rect::from_center_size(
            Pos2::new(cell.center().x, cell.top() + cell_height * 0.42),
            Vec2::splat(icon_size),
        );
        let response = ui.interact(
            cell,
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
            rect: cell,
        });
        if response.clicked() {
            clicked.push(UiAction::LaunchApp(app.id.clone()));
        }
        if response.secondary_clicked() {
            clicked.push(UiAction::OpenLaunchpadContext(app.id.clone()));
        }
        if response.drag_stopped()
            && let Some(position) = ui.input(|input| input.pointer.interact_pos())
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
    let wheel = ui.input(|input| input.smooth_scroll_delta);
    if wheel.x.abs() > wheel.y.abs() && wheel.x.abs() > 24.0 {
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

    if page_count > 1 {
        let dot_gap = if compact { 12.0 } else { 16.0 };
        let total = (page_count.saturating_sub(1)) as f32 * dot_gap;
        let y = state.height - if compact { 15.0 } else { 21.0 };
        for dot_page in 0..page_count {
            let center = Pos2::new(
                state.width * 0.5 - total * 0.5 + dot_page as f32 * dot_gap,
                y,
            );
            let rect = Rect::from_center_size(center, Vec2::splat(18.0));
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

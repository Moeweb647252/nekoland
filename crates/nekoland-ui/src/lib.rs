//! Pure egui theme, metrics and top-bar layout (07 §2, §4).
//!
//! This crate never touches GL. It returns tessellated primitives and the
//! widget registry; the runtime paints them into an offscreen texture.

use std::{
    collections::HashMap,
    fmt,
    hash::{Hash, Hasher},
};

mod banner;
mod control_center;
pub mod icons;
mod launchpad;
mod menu;
mod notification_center;
mod osd;
mod osk;
mod power_dialog;
mod switcher;
mod theme;
mod title_bar;
mod virtual_pad;
#[allow(dead_code)]
mod widgets;
mod wifi_password;
mod window_list;

pub use banner::{BANNER_WIDTH, BannerView, banner_content_size, paint_banner};
pub use control_center::{
    CONTROL_CENTER_WIDTH, ControlCenterState, control_center_content_size, control_center_height,
    paint_control_center,
};
pub use launchpad::{LaunchpadDrag, LaunchpadState, paint_launchpad};
pub use menu::{
    MENU_DEFAULT_WIDTH, MENU_MIN_WIDTH, MenuView, WIFI_MENU_WIDTH, menu_intrinsic_width, paint_menu,
};
pub use notification_center::{
    CalendarView, NOTIFICATION_CENTER_WIDTH, NotificationCenterState,
    notification_center_content_size, paint_notification_center,
};
pub use osd::{OSD_WIDTH, OsdView, osd_content_size, paint_osd};
pub use osk::{OskView, paint_osk};
pub use power_dialog::{PowerDialogView, paint_power_dialog, power_dialog_content_size};
pub use switcher::{SwitcherCardMetrics, SwitcherEntry, SwitcherView, paint_switcher};
pub use theme::{
    FontFace, FontSelection, FontSet, Metrics, Theme, accent, is_dark_color, parse_hex_color,
    theme_style, theme_visuals,
};
pub use title_bar::{TitleBarView, paint_title_bar};
pub use virtual_pad::{
    ATLAS_COLS, ATLAS_ROWS, VirtualPadAtlasSpec, atlas_cell_src_rect, paint_virtual_pad_atlas,
    paint_virtual_pad_idle_atlas,
};
pub use wifi_password::paint_wifi_password;
pub use window_list::{WindowListEntry, WindowListView, paint_window_list};

#[cfg(test)]
#[allow(dead_code)]
mod test_util;

#[cfg(test)]
pub(crate) fn run_ui_frame(
    width: f32,
    height: f32,
    paint: impl FnMut(&mut Ui, &mut Vec<Widget>, &mut Vec<UiAction>),
) -> (Vec<Widget>, Vec<UiAction>) {
    let ctx = egui::Context::default();
    let viewport = egui::ViewportId::from_hash_of("nekoland-ui-test");
    let mut widgets = Vec::new();
    let mut clicked = Vec::new();
    let mut input = egui::RawInput {
        viewport_id: viewport,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
        ..Default::default()
    };
    input.viewports.insert(
        viewport,
        egui::ViewportInfo {
            inner_rect: input.screen_rect,
            ..Default::default()
        },
    );
    let mut paint = paint;
    let output = ctx.run_ui(input, |ui| {
        paint(ui, &mut widgets, &mut clicked);
    });
    output.drop_without_applying_deltas();
    (widgets, clicked)
}

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use nekoland_shell::{
    UiAction,
    ui::{Density, TopBarMenuKind},
};

pub const TOP_BAR: &str = "TopBar";

#[derive(Debug, Clone, PartialEq)]
pub struct Widget {
    pub action: UiAction,
    pub action_label: &'static str,
    pub text: String,
    /// Geometry used by `dump` and menus to anchor or click a control.
    /// This is not a second hit-test implementation: real pointer and touch
    /// input is still decided by egui's `interact` rectangles.
    pub rect: Rect,
    /// Optional rectangle for bridge overlays (Launchpad app icons).
    /// It never changes real egui input.
    /// `None` means "same as `rect`".
    pub icon_rect: Option<Rect>,
}

/// `f32` wrapper with total equality/hashing. `-0.0` is normalized so views
/// derived from geometry hash deterministically.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HashF32(pub f32);

impl Eq for HashF32 {}

impl Hash for HashF32 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let bits = if self.0 == 0.0 {
            0.0f32.to_bits()
        } else {
            self.0.to_bits()
        };
        bits.hash(state);
    }
}

impl fmt::Display for HashF32 {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// `egui::Rect` with total equality/hashing for derived views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashRect(pub Rect);

impl Default for HashRect {
    fn default() -> Self {
        Self(Rect::NOTHING)
    }
}

impl Hash for HashRect {
    fn hash<H: Hasher>(&self, state: &mut H) {
        HashF32(self.0.min.x).hash(state);
        HashF32(self.0.min.y).hash(state);
        HashF32(self.0.max.x).hash(state);
        HashF32(self.0.max.y).hash(state);
    }
}

/// Result of one egui pass. `content_rect` is the rectangle the page actually
/// used; the runtime sizes the offscreen texture from it (spec 07 §2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct UiOutput {
    pub actions: Vec<UiAction>,
    pub widgets: Vec<Widget>,
    pub content_rect: Rect,
}

impl Default for UiOutput {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            widgets: Vec::new(),
            content_rect: Rect::NOTHING,
        }
    }
}

impl UiOutput {
    pub fn clear(&mut self) {
        self.actions.clear();
        self.widgets.clear();
        self.content_rect = Rect::NOTHING;
    }

    pub fn push_action(&mut self, action: UiAction) {
        self.actions.push(action);
    }

    pub fn register(&mut self, widget: Widget) {
        self.content_rect = if self.content_rect.is_positive() {
            self.content_rect.union(widget.rect)
        } else {
            widget.rect
        };
        if let Some(icon) = widget.icon_rect {
            self.content_rect = self.content_rect.union(icon);
        }
        self.widgets.push(widget);
    }
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub rect: Rect,
    pub widgets: Vec<Widget>,
}

/// Expand a visual control to the minimum touch target, keeping it inside
/// `bounds`. Popup panels can be smaller than a 44 px row, so the bound wins
/// over the nominal target instead of letting a hit region escape the panel.
pub(crate) fn touch_target(visual: Rect, min_side: f32, bounds: Rect) -> Rect {
    let width = visual.width().max(min_side).min(bounds.width());
    let height = visual.height().max(min_side).min(bounds.height());
    let min_x = bounds.left() + width * 0.5;
    let max_x = bounds.right() - width * 0.5;
    let min_y = bounds.top() + height * 0.5;
    let max_y = bounds.bottom() - height * 0.5;
    let center = if min_x <= max_x {
        Pos2::new(
            visual.center().x.clamp(min_x, max_x),
            visual.center().y.clamp(min_y, max_y),
        )
    } else {
        bounds.center()
    };
    Rect::from_center_size(center, Vec2::new(width, height))
}

#[derive(Default)]
pub struct IconCache {
    textures: HashMap<(&'static str, u32), egui::TextureHandle>,
}

/// Quantize icon raster sizes to a 4 px grid so fractional DPI differences
/// reuse one texture (spec 13 R-PERF-11).
pub fn quantize_icon_size(size: u32) -> u32 {
    size.max(8).div_ceil(4).saturating_mul(4)
}

impl IconCache {
    pub fn texture(
        &mut self,
        ctx: &egui::Context,
        name: &'static str,
        size: u32,
    ) -> Option<egui::TextureId> {
        let size = quantize_icon_size(size);
        if let Some(texture) = self.textures.get(&(name, size)) {
            return Some(texture.id());
        }
        let image = icons::color_image(name, size)?;
        let texture = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.textures.insert((name, size), texture);
        Some(id)
    }

    /// Rasterize icons before the first panel opens. The textures still
    /// belong to this output's `egui::Context`; this only moves `resvg`
    /// work out of the first visible frame.
    pub fn prewarm(&mut self, ctx: &egui::Context, names: &[&'static str], size: u32) {
        for name in names {
            let _ = self.texture(ctx, name, size);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopBarState {
    pub width: f32,
    pub app_name: Option<String>,
    pub clock: String,
    pub touchscreen: bool,
    pub osk_item: bool,
    pub ime_label: Option<String>,
    pub wifi: Option<u8>,
    pub wifi_connected: Option<String>,
    pub battery: Option<u8>,
    pub control_center_open: bool,
    pub system_menu_open: bool,
    pub app_menu_open: bool,
    pub open_menu: Option<TopBarMenuKind>,
}

impl Hash for TopBarState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.to_bits().hash(state);
        self.app_name.hash(state);
        self.clock.hash(state);
        self.touchscreen.hash(state);
        self.osk_item.hash(state);
        self.ime_label.hash(state);
        self.wifi.hash(state);
        self.wifi_connected.hash(state);
        self.battery.hash(state);
        self.control_center_open.hash(state);
        self.system_menu_open.hash(state);
        self.app_menu_open.hash(state);
        self.open_menu.hash(state);
    }
}

pub fn top_bar_height(state: &TopBarState, bar_density: Density) -> f32 {
    let _ = state;
    Metrics::of(bar_density).bar_height
}

#[allow(clippy::too_many_arguments)]
pub fn paint_top_bar(
    ui: &mut Ui,
    state: &TopBarState,
    density: Density,
    t: Theme,
    widgets: &mut Vec<Widget>,
    clicked: &mut Vec<UiAction>,
    track_hover: bool,
    icons: &mut IconCache,
) {
    let m = Metrics::of(density);
    let p = ui.painter().clone();
    let full = ui.max_rect();
    let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), m.bar_height));
    p.rect_filled(bar, 0, t.bar_background);
    let h = bar.height() - 6.0;
    let y = 3.0;
    let text = t.bar_text;
    let icon_w = if state.touchscreen { 38.0 } else { 30.0 };
    let icon = m.bar_font + 3.0;

    let mut x = 8.0;
    let logo = Rect::from_min_size(Pos2::new(x, y), Vec2::new(h + 4.0, h));
    let (r, was_clicked) = item(
        ui,
        UiAction::OpenSystemMenu,
        "top.system",
        logo,
        state.system_menu_open,
    );
    widget(widgets, logo, UiAction::OpenSystemMenu, "nekoland");
    if was_clicked {
        clicked.push(UiAction::OpenSystemMenu);
    }
    p.circle_stroke(logo.center(), m.bar_font * 0.5, Stroke::new(1.5, text));
    p.text(
        logo.center(),
        Align2::CENTER_CENTER,
        "n",
        bold_font(m.bar_font * 0.8),
        text,
    );
    focus_ring(&p, &r, logo, 6, t.accent);
    if track_hover
        && state.open_menu.is_some()
        && state.open_menu != Some(TopBarMenuKind::System)
        && r.hovered()
    {
        clicked.push(UiAction::OpenSystemMenu);
    }
    x = logo.right() + 4.0;

    let mut right = full.right() - 8.0;
    let clock_galley = p.layout_no_wrap(state.clock.clone(), regular_font(m.bar_font), text);
    let clock_slot_width = p
        .layout_no_wrap("00:00".to_owned(), regular_font(m.bar_font), text)
        .size()
        .x
        .max(clock_galley.size().x)
        + 18.0;
    let clock_rect = Rect::from_min_size(
        Pos2::new(right - clock_slot_width, y),
        Vec2::new(clock_slot_width, h),
    );
    right = clock_rect.left() - 2.0;
    let cc = Rect::from_min_size(Pos2::new(right - icon_w, y), Vec2::new(icon_w, h));
    right = cc.left() - 2.0;
    let battery_width = state.battery.map_or(0.0, |percent| {
        let galley = p.layout_no_wrap(format!("{percent}%"), regular_font(m.bar_font - 1.0), text);
        icon * 1.3 + 6.0 + galley.size().x + 16.0 + 2.0
    });
    right -= battery_width;
    let wifi_width = if state.wifi.is_some() {
        icon_w + 2.0
    } else {
        0.0
    };
    right -= wifi_width;
    let ime_width = if state.ime_label.is_some() {
        icon_w + 2.0
    } else {
        0.0
    };
    right -= ime_width;
    let osk_width = if state.osk_item { icon_w } else { 0.0 };
    right -= osk_width;
    let app_right_limit = right - 8.0;
    if let Some(app) = &state.app_name {
        let max_app_rect_width = (right - x - 8.0).max(1.0);
        let max_app_text_width = (max_app_rect_width - 18.0).max(1.0);
        let galley = p.layout_job(egui::text::LayoutJob {
            text: app.clone(),
            sections: vec![egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: egui::text::ByteIndex::ZERO..egui::text::ByteIndex(app.len()),
                format: egui::TextFormat {
                    font_id: bold_font(m.bar_font),
                    color: text,
                    ..Default::default()
                },
            }],
            wrap: egui::text::TextWrapping::truncate_at_width(max_app_text_width),
            break_on_newline: false,
            ..Default::default()
        });
        let rect = Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(galley.size().x.min(max_app_text_width) + 18.0, h),
        );
        let (r, was_clicked) = item(
            ui,
            UiAction::OpenAppMenu,
            "top.app",
            rect,
            state.app_menu_open,
        );
        widget(widgets, rect, UiAction::OpenAppMenu, app);
        p.galley(
            Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
            galley,
            text,
        );
        focus_ring(&p, &r, rect, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::OpenAppMenu);
        }
        if track_hover
            && state.open_menu.is_some()
            && state.open_menu != Some(TopBarMenuKind::App)
            && r.hovered()
        {
            clicked.push(UiAction::OpenAppMenu);
        }
        x = rect.right() + 4.0;
    }

    if state.app_name.is_some() {
        let galley = p.layout_no_wrap("窗口".to_owned(), regular_font(m.bar_font), text);
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(galley.size().x + 18.0, h));
        let rect = Rect::from_min_max(
            rect.min,
            Pos2::new(
                rect.max.x.min(app_right_limit - 4.0).max(rect.min.x),
                rect.max.y,
            ),
        );
        let (r, was_clicked) = item(
            ui,
            UiAction::OpenWindowMenu,
            "top.window",
            rect,
            state.open_menu == Some(TopBarMenuKind::Window),
        );
        widget(widgets, rect, UiAction::OpenWindowMenu, "窗口");
        p.galley(
            Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
            galley,
            text,
        );
        focus_ring(&p, &r, rect, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::OpenWindowMenu);
        }
        if track_hover
            && state.open_menu.is_some()
            && state.open_menu != Some(TopBarMenuKind::Window)
            && r.hovered()
        {
            clicked.push(UiAction::OpenWindowMenu);
        }
    }

    let (r, was_clicked) = item(
        ui,
        UiAction::OpenNotificationCenter,
        "top.clock",
        clock_rect,
        false,
    );
    widget(
        widgets,
        clock_rect,
        UiAction::OpenNotificationCenter,
        &state.clock,
    );
    p.galley(
        Pos2::new(
            clock_rect.left() + 9.0,
            clock_rect.center().y - clock_galley.size().y / 2.0,
        ),
        clock_galley,
        text,
    );
    focus_ring(&p, &r, clock_rect, 6, t.accent);
    if was_clicked {
        clicked.push(UiAction::OpenNotificationCenter);
    }
    let mut right = clock_rect.left() - 2.0;
    let cc = Rect::from_min_size(Pos2::new(right - icon_w, y), Vec2::new(icon_w, h));
    let (r, was_clicked) = item(
        ui,
        UiAction::ToggleControlCenter,
        "top.cc",
        cc,
        state.control_center_open,
    );
    widget(widgets, cc, UiAction::ToggleControlCenter, "");
    let knob = Rect::from_min_size(
        Pos2::new(cc.center().x - icon * 0.42, cc.center().y - icon * 0.24),
        Vec2::new(icon * 0.5, icon * 0.48),
    );
    p.rect_filled(knob, CornerRadius::same(4), text);
    p.rect_stroke(
        Rect::from_center_size(cc.center(), Vec2::splat(icon * 0.82)),
        CornerRadius::same(5),
        Stroke::new(1.2, text),
        StrokeKind::Inside,
    );
    focus_ring(&p, &r, cc, 6, t.accent);
    if was_clicked {
        clicked.push(UiAction::ToggleControlCenter);
    }
    right = cc.left() - 2.0;

    if let Some(percent) = state.battery {
        let label = format!("{percent}%");
        let galley = p.layout_no_wrap(label.clone(), regular_font(m.bar_font - 1.0), text);
        let w = icon * 1.3 + 6.0 + galley.size().x + 16.0;
        let rct = Rect::from_min_size(Pos2::new(right - w, y), Vec2::new(w, h));
        let (r, was_clicked) = item(ui, UiAction::OpenBatteryMenu, "top.battery", rct, false);
        widget(widgets, rct, UiAction::OpenBatteryMenu, &label);
        let body = Rect::from_min_size(
            Pos2::new(rct.left() + 8.0, rct.center().y - icon * 0.26),
            Vec2::new(icon * 1.2, icon * 0.52),
        );
        p.rect_stroke(
            body,
            CornerRadius::same(3),
            Stroke::new(1.1, text.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
        p.rect_filled(
            Rect::from_min_size(
                body.min + Vec2::splat(2.0),
                Vec2::new(
                    (body.width() - 4.0) * percent as f32 / 100.0,
                    body.height() - 4.0,
                ),
            ),
            CornerRadius::same(1),
            text,
        );
        p.rect_filled(
            Rect::from_min_size(
                Pos2::new(body.right() + 1.0, body.center().y - 2.2),
                Vec2::new(2.0, 4.4),
            ),
            CornerRadius::same(1),
            text.gamma_multiply(0.6),
        );
        p.galley(
            Pos2::new(body.right() + 6.0, rct.center().y - galley.size().y / 2.0),
            galley,
            text,
        );
        focus_ring(&p, &r, rct, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::OpenBatteryMenu);
        }
        if track_hover
            && state.open_menu.is_some()
            && state.open_menu != Some(TopBarMenuKind::Battery)
            && r.hovered()
        {
            clicked.push(UiAction::OpenBatteryMenu);
        }
        right = rct.left() - 2.0;
    }

    if let Some(strength) = state.wifi {
        let rct = Rect::from_min_size(Pos2::new(right - icon_w, y), Vec2::new(icon_w, h));
        let (r, was_clicked) = item(ui, UiAction::OpenWifiMenu, "top.wifi", rct, false);
        widget(widgets, rct, UiAction::OpenWifiMenu, "");
        paint_icon(
            &p,
            icons,
            ui.ctx(),
            if strength > 0 { "wifi" } else { "wifi_off" },
            rct.center(),
            icon,
            text,
        );
        if let Some(ssid) = state.wifi_connected.as_deref() {
            widget(widgets, rct, UiAction::OpenWifiMenu, ssid);
        }
        if track_hover
            && state.open_menu.is_some()
            && state.open_menu != Some(TopBarMenuKind::Wifi)
            && r.hovered()
        {
            clicked.push(UiAction::OpenWifiMenu);
        }
        focus_ring(&p, &r, rct, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::OpenWifiMenu);
        }
        right = rct.left() - 2.0;
    }

    if let Some(label) = &state.ime_label {
        let rct = Rect::from_min_size(Pos2::new(right - icon_w, y), Vec2::new(icon_w, h));
        let (r, was_clicked) = item(ui, UiAction::OpenImeMenu, "top.ime", rct, false);
        widget(widgets, rct, UiAction::OpenImeMenu, label);
        p.text(
            rct.center(),
            Align2::CENTER_CENTER,
            label,
            regular_font(m.bar_font),
            text,
        );
        focus_ring(&p, &r, rct, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::OpenImeMenu);
        }
        if track_hover
            && state.open_menu.is_some()
            && state.open_menu != Some(TopBarMenuKind::Ime)
            && r.hovered()
        {
            clicked.push(UiAction::OpenImeMenu);
        }
        right = rct.left() - 2.0;
    }

    if state.osk_item {
        let rct = Rect::from_min_size(Pos2::new(right - icon_w, y), Vec2::new(icon_w, h));
        let (r, was_clicked) = item(ui, UiAction::CycleOsk, "top.osk", rct, false);
        widget(widgets, rct, UiAction::CycleOsk, "");
        paint_icon(
            &p,
            icons,
            ui.ctx(),
            "keyboard",
            rct.center(),
            icon + 1.0,
            text,
        );
        focus_ring(&p, &r, rct, 6, t.accent);
        if was_clicked {
            clicked.push(UiAction::CycleOsk);
        }
    }
}

fn item(
    ui: &mut Ui,
    action: UiAction,
    id: &'static str,
    rect: Rect,
    open: bool,
) -> (Response, bool) {
    // The visual item is inset from the bar, but touch and pointer input can
    // use the full bar height. This is the largest target the surface can
    // provide without stealing client content below it.
    let full = ui.max_rect();
    let hit = Rect::from_min_max(
        Pos2::new(rect.left(), full.top()),
        Pos2::new(rect.right(), full.bottom()),
    );
    let r = ui.interact(
        hit,
        Id::unique((id, top_bar_action_label(&action))),
        Sense::click(),
    );
    let lit = ui
        .ctx()
        .animate_bool_with_time(Id::unique((id, "hover")), r.hovered() || open, 0.1);
    if lit > 0.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            Color32::from_white_alpha((46.0 * lit) as u8),
        );
    }
    let clicked = r.clicked() || r.secondary_clicked();
    (r, clicked)
}

pub(crate) fn top_bar_action_label(action: &UiAction) -> &'static str {
    match action {
        UiAction::OpenSystemMenu => "system",
        UiAction::OpenAppMenu => "app",
        UiAction::OpenWindowMenu => "window",
        UiAction::CycleOsk => "osk",
        UiAction::OpenImeMenu => "ime",
        UiAction::OpenWifiMenu => "wifi",
        UiAction::OpenBatteryMenu => "battery",
        UiAction::ToggleControlCenter => "control-center",
        UiAction::OpenNotificationCenter => "clock",
        _ => "top-bar",
    }
}

fn widget(widgets: &mut Vec<Widget>, rect: Rect, action: UiAction, text: &str) {
    widgets.push(Widget {
        action_label: top_bar_action_label(&action),
        action,
        text: text.to_owned(),
        rect,
        icon_rect: None,
    });
}

fn regular_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn focus_ring(p: &egui::Painter, response: &Response, rect: Rect, radius: u8, accent: Color32) {
    if response.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(radius + 2),
            Stroke::new(2.0, accent),
            StrokeKind::Outside,
        );
    }
}

fn paint_icon(
    p: &egui::Painter,
    icons: &mut IconCache,
    ctx: &egui::Context,
    name: &'static str,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let pixels = (size * ctx.pixels_per_point()).ceil().max(8.0) as u32;
    if let Some(texture) = icons.texture(ctx, name, pixels) {
        p.image(
            texture,
            Rect::from_center_size(center, Vec2::splat(size)),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
        return;
    }
    match name {
        "wifi" => draw_wifi(p, center, size, color, 4),
        "wifi_off" => draw_wifi(p, center, size, color, 0),
        _ => draw_keyboard(p, center, size, color),
    }
}

fn draw_wifi(p: &egui::Painter, center: Pos2, size: f32, color: Color32, strength: u8) {
    let levels = (strength as f32 / 25.0).ceil().clamp(0.0, 4.0) as usize;
    for i in 0..4 {
        let h = size * (0.14 + i as f32 * 0.07);
        let x = center.x - size * 0.32 + i as f32 * size * 0.2;
        let rect = Rect::from_min_size(
            Pos2::new(x, center.y + size * 0.28 - h),
            Vec2::new(size * 0.12, h),
        );
        let c = if i < levels {
            color
        } else {
            color.gamma_multiply(0.28)
        };
        p.rect_filled(rect, CornerRadius::same(1), c);
    }
}

fn draw_keyboard(p: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::new(size * 1.2, size * 0.8));
    p.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.2, color),
        StrokeKind::Inside,
    );
    for row in 0..2 {
        for col in 0..3 {
            let dot = Pos2::new(
                rect.left() + 4.0 + col as f32 * (rect.width() - 8.0) / 2.0,
                rect.top() + 4.0 + row as f32 * (rect.height() - 8.0) / 1.0,
            );
            p.rect_filled(
                Rect::from_center_size(dot, Vec2::splat(2.2)),
                CornerRadius::same(1),
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top_bar_state(open_menu: Option<TopBarMenuKind>) -> TopBarState {
        TopBarState {
            width: 800.0,
            app_name: Some("测试".to_owned()),
            clock: "12月2日 周三 14:32".to_owned(),
            touchscreen: true,
            osk_item: true,
            ime_label: Some("中".to_owned()),
            wifi: Some(74),
            wifi_connected: Some("NekoNet".to_owned()),
            battery: Some(76),
            control_center_open: false,
            system_menu_open: open_menu == Some(TopBarMenuKind::System),
            app_menu_open: open_menu == Some(TopBarMenuKind::App),
            open_menu,
        }
    }

    #[test]
    fn comfortable_is_selected_for_touch_outputs() {
        let config = nekoland_shell::config::Config::default();
        assert_eq!(Density::resolve(&config, true, false), Density::Comfortable);
        assert_eq!(Density::resolve(&config, false, false), Density::Compact);
    }

    fn run_top_bar(state: &TopBarState) -> (Rect, Vec<Widget>) {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::ROOT;
        let height = top_bar_height(state, Density::Comfortable);
        let raw = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(state.width, height),
            )),
            ..Default::default()
        };
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        let mut icons = IconCache::default();
        let mut out = ctx.run_ui(raw, |ui| {
            paint_top_bar(
                ui,
                state,
                Density::Comfortable,
                Theme::resolve(&Default::default(), true),
                &mut widgets,
                &mut clicked,
                false,
                &mut icons,
            );
        });
        out.textures_delta.clear();
        (
            Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width, height)),
            widgets,
        )
    }

    #[test]
    fn top_bar_registers_widgets() {
        let (rect, widgets) = run_top_bar(&top_bar_state(None));
        assert!(
            widgets
                .iter()
                .any(|w| w.action == UiAction::OpenNotificationCenter)
        );
        assert!(
            widgets
                .iter()
                .any(|w| w.action == UiAction::ToggleControlCenter)
        );
        assert!(rect.width() >= 800.0);
    }

    #[test]
    fn top_bar_menu_does_not_expand_the_bar_texture() {
        let (base_rect, _) = run_top_bar(&top_bar_state(None));
        let (menu_rect, _) = run_top_bar(&top_bar_state(Some(TopBarMenuKind::System)));
        assert_eq!(menu_rect.height(), base_rect.height());
    }

    #[test]
    fn top_bar_items_click_from_the_full_bar_height() {
        let state = top_bar_state(None);
        let (_, widgets) = run_top_bar(&state);
        let wifi = widgets
            .iter()
            .find(|widget| widget.action == UiAction::OpenWifiMenu)
            .expect("wifi item");
        let point = Pos2::new(wifi.rect.center().x, 0.5);
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::from_hash_of("top-bar-hit-test");
        let height = top_bar_height(&state, Density::Comfortable);
        let mut clicked = Vec::new();
        let mut icons = IconCache::default();
        for frame in 0..3 {
            let events = match frame {
                0 => vec![egui::Event::PointerMoved(point)],
                1 => vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                }],
                _ => vec![egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                }],
            };
            let mut input = egui::RawInput {
                viewport_id: viewport,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(state.width, height),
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
                paint_top_bar(
                    ui,
                    &state,
                    Density::Comfortable,
                    Theme::resolve(&Default::default(), true),
                    &mut widgets,
                    &mut clicked,
                    false,
                    &mut icons,
                );
            });
            output.drop_without_applying_deltas();
        }
        assert!(
            clicked.contains(&UiAction::OpenWifiMenu),
            "the full-height bar target did not open the Wi-Fi menu: {clicked:?}"
        );
    }

    fn top_bar_rects(width: f32, app_name: &str) -> Vec<Widget> {
        let mut state = top_bar_state(None);
        state.width = width;
        state.app_name = Some(app_name.to_owned());
        let (_, widgets) = run_top_bar(&state);
        widgets
    }

    fn top_bar_clock_rect(clock: &str) -> Rect {
        let mut state = top_bar_state(None);
        state.clock = clock.to_owned();
        let (_, widgets) = run_top_bar(&state);
        widgets
            .into_iter()
            .find(|widget| widget.action == UiAction::OpenNotificationCenter)
            .expect("clock widget")
            .rect
    }

    #[test]
    fn long_application_names_are_truncated_instead_of_overlapping_the_status_items() {
        for (width, name) in [
            (640.0, "A very long application name with many words"),
            (800.0, "SuperLongApplicationNameThatKeepsGoingAndGoing"),
        ] {
            let widgets = top_bar_rects(width, name);
            let app = widgets
                .iter()
                .find(|widget| widget.action == UiAction::OpenAppMenu)
                .expect("application menu");
            let window = widgets
                .iter()
                .find(|widget| widget.action == UiAction::OpenWindowMenu)
                .expect("window menu");
            let right_edge = widgets
                .iter()
                .filter(|widget| {
                    matches!(
                        widget.action,
                        UiAction::OpenNotificationCenter
                            | UiAction::ToggleControlCenter
                            | UiAction::OpenBatteryMenu
                            | UiAction::OpenWifiMenu
                            | UiAction::OpenImeMenu
                            | UiAction::CycleOsk
                    )
                })
                .filter(|widget| widget.action != UiAction::OpenWindowMenu)
                .map(|widget| widget.rect.left())
                .min_by(f32::total_cmp)
                .unwrap_or(width);
            assert!(
                app.rect.right() <= right_edge,
                "app menu overlaps status items at {width}: app={app:?}, right_edge={right_edge}"
            );
            assert!(
                window.rect.right() <= right_edge,
                "window menu overlaps status items at {width}: window={window:?}, right_edge={right_edge}"
            );
            assert!(
                app.rect.width() <= width * 0.75,
                "application menu was not width limited at {width}: {app:?}"
            );
            assert!(
                !app.text.is_empty(),
                "truncating the application name dropped the label"
            );
        }
    }

    #[test]
    fn accent_contrast_switches_to_dark_text() {
        let theme = Theme::resolve(&Default::default(), true);
        let light = Theme {
            accent: Color32::from_rgb(255, 230, 120),
            ..theme
        };
        assert_eq!(light.contrast_text(), Color32::from_rgb(21, 23, 28));
        assert_eq!(theme.contrast_text(), Color32::WHITE);
    }

    #[test]
    fn touch_target_clamps_to_the_panel_and_keeps_the_control_center() {
        let panel = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 80.0));
        let visual = Rect::from_min_size(Pos2::new(342.0, 8.0), Vec2::splat(24.0));
        let hit = touch_target(visual, 44.0, panel);
        assert_eq!(hit.size(), Vec2::splat(44.0));
        assert!(panel.contains_rect(hit));
        assert!(hit.contains(visual.center()));
    }

    #[test]
    fn clock_slot_keeps_the_same_width_and_left_edge_across_digit_changes() {
        let a = top_bar_clock_rect("12月2日 周三 14:11");
        let b = top_bar_clock_rect("12月2日 周三 14:44");
        assert_eq!(a.width(), b.width());
        assert_eq!(a.left(), b.left());
        assert_eq!(a.right(), b.right());
        let short = top_bar_clock_rect("14:11");
        assert!(short.width() <= a.width());
    }
}

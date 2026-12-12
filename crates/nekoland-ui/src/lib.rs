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
pub use switcher::{SwitcherEntry, SwitcherSlot, SwitcherView, paint_switcher};
pub use theme::{
    FontFace, FontSelection, FontSet, Metrics, Theme, accent, is_dark_color, parse_hex_color,
    theme_style, theme_visuals,
};
pub use title_bar::{TitleBarView, paint_title_bar};
pub use virtual_pad::{
    ATLAS_COLS, ATLAS_ROWS, TouchpadAtlasSpec, TouchpadKey, VirtualPadAtlasSpec,
    atlas_cell_src_rect, paint_touchpad_atlas, paint_virtual_pad_atlas,
    paint_virtual_pad_idle_atlas,
};
pub use wifi_password::paint_wifi_password;
pub use window_list::{WindowListEntry, WindowListView, paint_window_list};

#[cfg(test)]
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
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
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
    pub slots: Vec<SwitcherSlot>,
}

impl Default for UiOutput {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            widgets: Vec::new(),
            content_rect: Rect::NOTHING,
            slots: Vec::new(),
        }
    }
}

impl UiOutput {
    pub fn clear(&mut self) {
        self.actions.clear();
        self.widgets.clear();
        self.content_rect = Rect::NOTHING;
        self.slots.clear();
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatteryDisplay {
    pub percent: u8,
    pub charging: bool,
    pub estimated: bool,
}

impl BatteryDisplay {
    pub fn from_info(info: &nekoland_shell::system::BatteryInfo) -> Option<Self> {
        info.present.then_some(Self {
            percent: info.percent.round().clamp(0.0, 100.0) as u8,
            charging: info.state == nekoland_shell::system::BatteryState::Charging,
            estimated: info.estimated,
        })
    }

    pub fn label(self) -> String {
        let prefix = if self.estimated { "≈" } else { "" };
        format!("{prefix}{}%", self.percent)
    }
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub struct TopBarState {
    pub width: HashF32,
    pub app_name: Option<String>,
    pub clock: String,
    pub touchscreen: bool,
    pub osk_item: bool,
    pub ime_label: Option<String>,
    pub wifi: Option<u8>,
    pub wifi_connected: Option<String>,
    pub battery: Option<BatteryDisplay>,
    pub control_center_open: bool,
    pub system_menu_open: bool,
    pub app_menu_open: bool,
    pub open_menu: Option<TopBarMenuKind>,
}

pub fn top_bar_height(state: &TopBarState, bar_density: Density) -> f32 {
    let _ = state;
    Metrics::of(bar_density).bar_height
}

pub fn paint_top_bar(
    ui: &mut Ui,
    state: &TopBarState,
    density: Density,
    t: Theme,
    icons: &mut IconCache,
    out: &mut UiOutput,
) {
    let metrics = Metrics::of(density);
    let full = Rect::from_min_size(
        ui.max_rect().min,
        Vec2::new(ui.available_width(), metrics.bar_height),
    );
    ui.painter().rect_filled(full, 0, t.bar_background);
    let right_width = top_bar_right_width(ui, state, density);
    let right_rect = Rect::from_min_max(
        Pos2::new(
            (full.right() - 8.0 - right_width).max(full.left()),
            full.top(),
        ),
        Pos2::new(full.right() - 8.0, full.bottom()),
    );
    let left_rect = Rect::from_min_max(
        Pos2::new(full.left() + 8.0, full.top()),
        Pos2::new(
            (right_rect.left() - 8.0).max(full.left() + 1.0),
            full.bottom(),
        ),
    );
    let mut bar = TopBarPainter {
        metrics,
        theme: t,
        icons,
        out,
    };
    ui.scope_builder(UiBuilder::new().max_rect(full), |ui| {
        ui.scope_builder(UiBuilder::new().max_rect(left_rect), |ui| {
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                paint_top_bar_left(ui, state, &mut bar);
            });
        });
        ui.scope_builder(UiBuilder::new().max_rect(right_rect), |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = STATUS_GAP;
                paint_top_bar_right(ui, state, &mut bar);
            });
        });
    });
    out.content_rect = full;
}

const STATUS_GAP: f32 = 2.0;
const BATTERY_GAP: f32 = 5.0;

struct TopBarPainter<'a> {
    metrics: Metrics,
    theme: Theme,
    icons: &'a mut IconCache,
    out: &'a mut UiOutput,
}

fn paint_top_bar_left(ui: &mut Ui, state: &TopBarState, bar: &mut TopBarPainter<'_>) {
    let metrics = bar.metrics;
    top_bar_item(
        ui,
        TopBarItem {
            action: UiAction::OpenSystemMenu,
            label: "system",
            text: "nekoland",
            icon: TopBarIcon::Symbol("nekoland"),
            open: state.system_menu_open,
            width: metrics.bar_height + 4.0,
            hover_switch: state.open_menu.is_some()
                && state.open_menu != Some(TopBarMenuKind::System),
        },
        bar,
    );
    if let Some(app) = &state.app_name {
        let window_width = top_bar_text_width(ui, "窗口", regular_font(metrics.bar_font));
        let reserved = window_width + ui.spacing().item_spacing.x;
        let left_remaining = (ui.max_rect().right() - ui.cursor().left() - reserved - 4.0).max(1.0);
        let app_width =
            top_bar_text_width(ui, app, bold_font(metrics.bar_font)).min(left_remaining);
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::OpenAppMenu,
                label: "app",
                text: app,
                icon: TopBarIcon::None,
                open: state.app_menu_open,
                width: app_width,
                hover_switch: state.open_menu.is_some()
                    && state.open_menu != Some(TopBarMenuKind::App),
            },
            bar,
        );
        let window_remaining = (ui.max_rect().right() - ui.cursor().left()).max(1.0);
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::OpenWindowMenu,
                label: "window",
                text: "窗口",
                icon: TopBarIcon::None,
                open: state.open_menu == Some(TopBarMenuKind::Window),
                width: window_width.min(window_remaining),
                hover_switch: state.open_menu.is_some()
                    && state.open_menu != Some(TopBarMenuKind::Window),
            },
            bar,
        );
    }
}

fn paint_top_bar_right(ui: &mut Ui, state: &TopBarState, bar: &mut TopBarPainter<'_>) {
    let metrics = bar.metrics;
    let icon_w = if state.touchscreen { 38.0 } else { 30.0 };
    let clock_width = top_bar_clock_width(ui, &state.clock, metrics.bar_font);
    top_bar_item(
        ui,
        TopBarItem {
            action: UiAction::OpenNotificationCenter,
            label: "clock",
            text: &state.clock,
            icon: TopBarIcon::None,
            open: false,
            width: clock_width,
            hover_switch: false,
        },
        bar,
    );
    top_bar_item(
        ui,
        TopBarItem {
            action: UiAction::ToggleControlCenter,
            label: "control-center",
            text: "",
            icon: TopBarIcon::Symbol("control_center"),
            open: state.control_center_open,
            width: icon_w,
            hover_switch: false,
        },
        bar,
    );
    if let Some(battery) = state.battery {
        let label = battery.label();
        let battery_width = top_bar_battery_width(ui, &label, metrics.bar_font);
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::OpenBatteryMenu,
                label: "battery",
                text: &label,
                icon: TopBarIcon::Battery(battery),
                open: state.open_menu == Some(TopBarMenuKind::Battery),
                width: battery_width,
                hover_switch: state.open_menu.is_some()
                    && state.open_menu != Some(TopBarMenuKind::Battery),
            },
            bar,
        );
    }
    if let Some(strength) = state.wifi {
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::OpenWifiMenu,
                label: "wifi",
                text: state.wifi_connected.as_deref().unwrap_or(""),
                icon: if strength > 0 {
                    TopBarIcon::Wifi(strength)
                } else {
                    TopBarIcon::Symbol("wifi_off")
                },
                open: state.open_menu == Some(TopBarMenuKind::Wifi),
                width: icon_w,
                hover_switch: state.open_menu.is_some()
                    && state.open_menu != Some(TopBarMenuKind::Wifi),
            },
            bar,
        );
    }
    if let Some(label) = &state.ime_label {
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::OpenImeMenu,
                label: "ime",
                text: label,
                icon: TopBarIcon::None,
                open: state.open_menu == Some(TopBarMenuKind::Ime),
                width: icon_w,
                hover_switch: state.open_menu.is_some()
                    && state.open_menu != Some(TopBarMenuKind::Ime),
            },
            bar,
        );
    }
    if state.osk_item {
        top_bar_item(
            ui,
            TopBarItem {
                action: UiAction::CycleOsk,
                label: "osk",
                text: "",
                icon: TopBarIcon::Symbol("keyboard"),
                open: false,
                width: icon_w,
                hover_switch: false,
            },
            bar,
        );
    }
}

#[derive(Clone, Copy)]
enum TopBarIcon {
    None,
    Symbol(&'static str),
    Wifi(u8),
    Battery(BatteryDisplay),
}

struct TopBarItem<'a> {
    action: UiAction,
    label: &'static str,
    text: &'a str,
    icon: TopBarIcon,
    open: bool,
    width: f32,
    hover_switch: bool,
}

fn top_bar_item(ui: &mut Ui, item: TopBarItem<'_>, bar: &mut TopBarPainter<'_>) {
    let size = Vec2::new(item.width, bar.metrics.bar_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let visual = rect.shrink2(Vec2::new(4.0, 3.0));
    if response.hovered() || item.open {
        let lit = ui.ctx().animate_bool_with_time(
            Id::unique(("top-bar", item.label, "hover")),
            response.hovered() || item.open,
            0.1,
        );
        ui.painter().rect_filled(
            visual,
            CornerRadius::same(6),
            Color32::from_white_alpha((46.0 * lit) as u8),
        );
    }
    let font = bar.metrics.bar_font;
    let color = bar.theme.bar_text;
    let icon_size = font + 7.0;
    let centered = Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
    let icon_rect = match item.icon {
        TopBarIcon::None => {
            let font = if item.label == "app" {
                bold_font(font)
            } else {
                regular_font(font)
            };
            ui.painter().with_clip_rect(visual).text(
                visual.center(),
                Align2::CENTER_CENTER,
                item.text,
                font,
                color,
            );
            None
        }
        TopBarIcon::Symbol(name) => {
            widgets::paint_icon(ui, bar.icons, name, centered, color);
            Some(centered)
        }
        TopBarIcon::Wifi(strength) => {
            draw_wifi(ui.painter(), centered.center(), icon_size, color, strength);
            Some(centered)
        }
        TopBarIcon::Battery(battery) => {
            let size = battery_icon_size(font);
            let bounds = Rect::from_center_size(
                rect.left_center() + Vec2::new(9.0 + size * 0.5, 0.0),
                Vec2::splat(size),
            );
            if battery.charging {
                widgets::paint_icon(ui, bar.icons, "battery_charging", bounds, color);
            } else {
                draw_battery(ui.painter(), bounds, battery.percent, color);
            }
            ui.painter().text(
                bounds.right_center() + Vec2::new(BATTERY_GAP, 0.0),
                Align2::LEFT_CENTER,
                item.text,
                regular_font(font),
                color,
            );
            Some(bounds)
        }
    };
    if ui.memory(|memory| memory.focused().is_some()) && response.has_focus() {
        ui.painter().rect_stroke(
            visual,
            CornerRadius::same(6),
            Stroke::new(2.0, bar.theme.accent),
            StrokeKind::Inside,
        );
    }
    let moved_over = item.hover_switch
        && response.hovered()
        && ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::PointerMoved(_)))
        });
    if response.clicked() || response.secondary_clicked() || moved_over {
        bar.out.push_action(item.action.clone());
    }
    bar.out.register(Widget {
        action: item.action,
        action_label: item.label,
        text: if item.text.is_empty() {
            item.label.to_owned()
        } else {
            item.text.to_owned()
        },
        rect,
        icon_rect,
    });
}

fn draw_battery(painter: &egui::Painter, bounds: Rect, percent: u8, color: Color32) {
    let size = bounds.width();
    let body = Rect::from_center_size(
        bounds.center() - Vec2::new(1.5, 0.0),
        Vec2::new(size - 3.0, size - 10.0),
    );
    painter.rect_stroke(body, 3, Stroke::new(1.3, color), StrokeKind::Inside);
    let terminal = Rect::from_center_size(
        bounds.right_center() - Vec2::new(1.0, 0.0),
        Vec2::new(2.0, 6.0),
    );
    painter.rect_filled(terminal, 1, color);
    if percent > 0 {
        let mut fill = body.shrink(2.5);
        fill.set_width((fill.width() * f32::from(percent) / 100.0).max(1.0));
        painter.rect_filled(fill, 1, color);
    }
}

fn top_bar_text_width(ui: &mut Ui, text: &str, font: FontId) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    }) + 18.0
}

fn top_bar_right_width(ui: &mut Ui, state: &TopBarState, density: Density) -> f32 {
    let metrics = Metrics::of(density);
    let icon_w = if state.touchscreen { 38.0 } else { 30.0 };
    let count = 1
        + u8::from(state.wifi.is_some())
        + u8::from(state.ime_label.is_some())
        + u8::from(state.osk_item);
    let battery = state.battery.map_or(0.0, |battery| {
        STATUS_GAP + top_bar_battery_width(ui, &battery.label(), metrics.bar_font)
    });
    top_bar_clock_width(ui, &state.clock, metrics.bar_font)
        + f32::from(count) * (STATUS_GAP + icon_w)
        + battery
}

fn top_bar_clock_width(ui: &mut Ui, text: &str, font: f32) -> f32 {
    top_bar_text_width(ui, "00:00", regular_font(font)).max(top_bar_text_width(
        ui,
        text,
        regular_font(font),
    ))
}

fn battery_icon_size(font: f32) -> f32 {
    font + 9.0
}

fn top_bar_battery_width(ui: &mut Ui, text: &str, font: f32) -> f32 {
    battery_icon_size(font) + BATTERY_GAP + top_bar_text_width(ui, text, regular_font(font))
}

fn regular_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn draw_wifi(p: &egui::Painter, center: Pos2, size: f32, color: Color32, strength: u8) {
    let levels = (strength as f32 / 25.0).ceil().clamp(0.0, 4.0) as usize;
    for i in 0..4 {
        let h = size * (0.22 + i as f32 * 0.14);
        let x = center.x - size * 0.4 + i as f32 * size * 0.22;
        let rect = Rect::from_min_size(
            Pos2::new(x, center.y + size * 0.32 - h),
            Vec2::new(size * 0.14, h),
        );
        let c = if i < levels {
            color
        } else {
            color.gamma_multiply(0.28)
        };
        p.rect_filled(rect, CornerRadius::same(1), c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top_bar_state(open_menu: Option<TopBarMenuKind>) -> TopBarState {
        TopBarState {
            width: HashF32(800.0),
            app_name: Some("测试".to_owned()),
            clock: "12月2日 周三 14:32".to_owned(),
            touchscreen: true,
            osk_item: true,
            ime_label: Some("中".to_owned()),
            wifi: Some(74),
            wifi_connected: Some("NekoNet".to_owned()),
            battery: Some(BatteryDisplay {
                percent: 76,
                charging: false,
                estimated: false,
            }),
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
                Vec2::new(state.width.0, height),
            )),
            ..Default::default()
        };
        let mut widgets = Vec::new();
        let mut clicked = Vec::new();
        let mut icons = IconCache::default();
        let mut paint_out = UiOutput::default();
        let mut out = ctx.run_ui(raw, |ui| {
            paint_top_bar(
                ui,
                state,
                Density::Comfortable,
                Theme::resolve(&Default::default(), true),
                &mut icons,
                &mut paint_out,
            );
        });
        widgets.extend(paint_out.widgets);
        clicked.extend(paint_out.actions);
        out.textures_delta.clear();
        (
            Rect::from_min_size(Pos2::ZERO, Vec2::new(state.width.0, height)),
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
    fn stationary_pointer_does_not_reopen_a_menu_on_redraw() {
        let mut state = top_bar_state(Some(TopBarMenuKind::System));
        let ctx = egui::Context::default();
        let mut icons = IconCache::default();
        let mut frame = |state: &TopBarState, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 36.0))),
                events,
                ..Default::default()
            };
            let mut out = UiOutput::default();
            ctx.run_ui(input, |ui| {
                paint_top_bar(
                    ui,
                    state,
                    Density::Comfortable,
                    Theme::resolve(&Default::default(), true),
                    &mut icons,
                    &mut out,
                );
            })
            .drop_without_applying_deltas();
            out.actions
        };
        frame(
            &state,
            vec![egui::Event::PointerMoved(egui::pos2(28.0, 18.0))],
        );
        state.open_menu = Some(TopBarMenuKind::Ime);
        state.system_menu_open = false;
        assert!(frame(&state, Vec::new()).is_empty());
        let moved = frame(
            &state,
            vec![egui::Event::PointerMoved(egui::pos2(30.0, 18.0))],
        );
        assert!(moved.contains(&UiAction::OpenSystemMenu));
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
                    Vec2::new(state.width.0, height),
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
                let mut paint_out = UiOutput::default();
                paint_top_bar(
                    ui,
                    &state,
                    Density::Comfortable,
                    Theme::resolve(&Default::default(), true),
                    &mut icons,
                    &mut paint_out,
                );
                widgets.extend(paint_out.widgets);
                clicked.extend(paint_out.actions);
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
        state.width = HashF32(width);
        state.app_name = Some(app_name.to_owned());
        let (_, widgets) = run_top_bar(&state);
        widgets
    }

    fn top_bar_right_edge(state: &TopBarState) -> f32 {
        let ctx = egui::Context::default();
        let viewport = egui::ViewportId::ROOT;
        let height = top_bar_height(state, Density::Comfortable);
        let raw = egui::RawInput {
            viewport_id: viewport,
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(state.width.0, height),
            )),
            ..Default::default()
        };
        let mut edge = state.width.0;
        let mut icons = IconCache::default();
        let output = ctx.run_ui(raw, |ui| {
            let mut out = UiOutput::default();
            paint_top_bar(
                ui,
                state,
                Density::Comfortable,
                Theme::resolve(&Default::default(), true),
                &mut icons,
                &mut out,
            );
            edge = state.width.0 - 8.0 - top_bar_right_width(ui, state, Density::Comfortable) - 8.0;
        });
        output.drop_without_applying_deltas();
        edge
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
            let mut state = top_bar_state(None);
            state.width = HashF32(width);
            state.app_name = Some(name.to_owned());
            let right_edge = top_bar_right_edge(&state);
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

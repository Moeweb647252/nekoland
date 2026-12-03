#![allow(deprecated)]
//! Theme, widgets and the four spike surfaces, drawn with egui's painter.

use std::collections::HashMap;

use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Key, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2,
    epaint::{Mesh, RectShape, Shadow},
    text::{LayoutJob, TextFormat, TextWrapping},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Compact,
    Comfortable,
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub bar_h: f32,
    pub bar_font: f32,
    pub row_h: f32,
    pub ctl_h: f32,
    pub pad: f32,
    pub body: f32,
    pub label: f32,
    pub caption: f32,
    pub title: f32,
    pub app_icon: f32,
}

impl Metrics {
    pub fn of(d: Density) -> Self {
        match d {
            Density::Compact => Self {
                bar_h: 28.0,
                bar_font: 13.0,
                row_h: 26.0,
                ctl_h: 32.0,
                pad: 12.0,
                body: 13.0,
                label: 13.0,
                caption: 11.0,
                title: 17.0,
                app_icon: 72.0,
            },
            Density::Comfortable => Self {
                bar_h: 36.0,
                bar_font: 15.0,
                row_h: 44.0,
                ctl_h: 44.0,
                pad: 16.0,
                body: 15.0,
                label: 14.0,
                caption: 12.0,
                title: 20.0,
                app_icon: 80.0,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub surface1: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub bar_bg: Color32,
}

pub fn dark() -> Theme {
    let u = Color32::from_rgba_unmultiplied;
    Theme {
        surface1: u(28, 31, 38, 245),
        surface2: u(39, 43, 52, 255),
        surface3: u(50, 55, 67, 255),
        outline: u(255, 255, 255, 20),
        text: u(242, 244, 248, 255),
        text2: u(168, 175, 188, 255),
        accent: u(76, 139, 245, 255),
        accent_soft: u(47, 64, 94, 255),
        bar_bg: u(0, 0, 0, 64),
    }
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Built-in symbol icons (white masks, tinted at draw time).
pub struct Icons {
    pub map: HashMap<&'static str, TextureHandle>,
}

impl Icons {
    pub fn draw(&self, p: &egui::Painter, name: &str, center: Pos2, size: f32, tint: Color32) {
        if let Some(tex) = self.map.get(name) {
            let rect = Rect::from_center_size(center, Vec2::splat(size));
            p.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                tint,
            );
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AppState {
    pub wifi: bool,
    pub bluetooth: bool,
    pub dnd: bool,
    pub rotation_lock: bool,
    pub osk_auto: bool,
    pub brightness: f32,
    pub volume: f32,
    pub wifi_menu: bool,
    pub launched: Option<String>,
    pub search: String,
    pub hover_probe: Option<Pos2>,
    /// Widget registry, the stand-in for `dump.ui` (3.6 of the proposal).
    pub widgets: HashMap<String, Rect>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            wifi: true,
            bluetooth: true,
            osk_auto: true,
            brightness: 0.4,
            volume: 0.55,
            ..Default::default()
        }
    }

    pub fn same_outcome(&self, other: &Self) -> bool {
        self.wifi == other.wifi
            && self.bluetooth == other.bluetooth
            && self.dnd == other.dnd
            && self.rotation_lock == other.rotation_lock
            && self.wifi_menu == other.wifi_menu
            && self.launched == other.launched
            && (self.brightness - other.brightness).abs() < 0.02
            && (self.volume - other.volume).abs() < 0.02
    }

    fn reg(&mut self, key: &str, rect: Rect) {
        self.widgets.insert(key.to_owned(), rect);
    }
}

fn focus_ring(p: &egui::Painter, r: &egui::Response, rect: Rect, radius: u8, t: &Theme) {
    if r.has_focus() {
        p.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(radius.saturating_add(2)),
            Stroke::new(2.0, t.accent),
            StrokeKind::Outside,
        );
    }
}

fn panel(p: &egui::Painter, rect: Rect, radius: u8, t: &Theme, shadow: Shadow) {
    p.add(shadow.as_shape(rect, CornerRadius::same(radius)));
    p.rect(
        rect,
        CornerRadius::same(radius),
        t.surface1,
        Stroke::new(1.0, t.outline),
        StrokeKind::Inside,
    );
}

pub const POPUP_SHADOW: Shadow = Shadow {
    offset: [0, 6],
    blur: 20,
    spread: 0,
    color: Color32::from_rgba_premultiplied(0, 0, 0, 77),
};

pub const WINDOW_SHADOW: Shadow = Shadow {
    offset: [0, 12],
    blur: 32,
    spread: 0,
    color: Color32::from_rgba_premultiplied(0, 0, 0, 102),
};

/// Margin kept around popups so their shadow fits inside the texture.
pub const SHADOW_MARGIN: f32 = 28.0;

// ---------------------------------------------------------------------------
// Wallpaper and fake desktop (context only; the real wallpaper is an image).

pub fn wallpaper(ui: &mut Ui, size: Vec2) {
    let p = ui.painter();
    let c0 = Color32::from_rgb(0x15, 0x1b, 0x2b);
    let c1 = Color32::from_rgb(0x2a, 0x23, 0x40);
    let mid = c0.lerp_to_gamma(c1, 0.5);
    let mut mesh = Mesh::default();
    let r = Rect::from_min_size(Pos2::ZERO, size);
    mesh.colored_vertex(r.left_top(), c0);
    mesh.colored_vertex(r.right_top(), mid);
    mesh.colored_vertex(r.left_bottom(), mid);
    mesh.colored_vertex(r.right_bottom(), c1);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(Shape::mesh(mesh));
    for (center, radius, color) in [
        (Pos2::new(size.x * 0.22, size.y * 0.30), 260.0, Color32::from_rgba_unmultiplied(76, 110, 245, 46)),
        (Pos2::new(size.x * 0.78, size.y * 0.72), 320.0, Color32::from_rgba_unmultiplied(170, 90, 220, 40)),
        (Pos2::new(size.x * 0.62, size.y * 0.18), 180.0, Color32::from_rgba_unmultiplied(60, 200, 210, 26)),
    ] {
        let rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
        p.add(
            RectShape::filled(rect, CornerRadius::same(255), color).with_blur_width(radius * 1.2),
        );
    }
}

pub fn desktop(ui: &mut Ui, size: Vec2, m: &Metrics, t: &Theme, icons: &Icons) {
    let p = ui.painter().clone();
    let windows = [
        (
            Rect::from_min_size(Pos2::new(70.0, m.bar_h + 60.0), Vec2::new(560.0, 420.0)),
            "notes.md — 文本编辑器",
            false,
        ),
        (
            Rect::from_min_size(Pos2::new(560.0, m.bar_h + 130.0), Vec2::new(700.0, 470.0)),
            "nekoland — Firefox",
            true,
        ),
    ];
    let _ = size;
    for (rect, title, focused) in windows {
        let title_h = if m.row_h > 30.0 { 40.0 } else { 32.0 };
        let shadow = if focused {
            WINDOW_SHADOW
        } else {
            Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(64) }
        };
        p.add(shadow.as_shape(rect, CornerRadius::same(10)));
        p.rect_filled(rect, CornerRadius::same(10), Color32::from_rgb(246, 246, 248));
        let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), title_h));
        p.rect_filled(
            bar,
            CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 },
            if focused { t.surface2 } else { t.surface1 },
        );
        p.text(
            bar.center(),
            Align2::CENTER_CENTER,
            title,
            bold(m.label),
            if focused { t.text } else { t.text2 },
        );
        let bsize = if title_h > 35.0 { 26.0 } else { 20.0 };
        let close = Pos2::new(bar.right() - 10.0 - bsize / 2.0, bar.center().y);
        p.circle_filled(close, bsize / 2.0, t.surface3);
        p.text(close, Align2::CENTER_CENTER, "×", regular(m.body), t.text);
        let max = close - Vec2::new(bsize + 8.0, 0.0);
        p.circle_filled(max, bsize / 2.0, t.surface3);
        p.rect_stroke(
            Rect::from_center_size(max, Vec2::splat(bsize * 0.36)),
            CornerRadius::same(2),
            Stroke::new(1.5, t.text),
            StrokeKind::Middle,
        );
        // body placeholder lines
        for i in 0..7 {
            let y = bar.bottom() + 28.0 + i as f32 * 26.0;
            let w = rect.width() * [0.7, 0.85, 0.6, 0.8, 0.5, 0.75, 0.4][i];
            p.rect_filled(
                Rect::from_min_size(Pos2::new(rect.left() + 28.0, y), Vec2::new(w - 56.0, 10.0)),
                CornerRadius::same(5),
                Color32::from_rgb(222, 224, 230),
            );
        }
        if focused {
            icons.draw(&p, "lock", Pos2::new(rect.left() + 20.0, bar.center().y), 14.0, t.text2);
        }
    }
}

// ---------------------------------------------------------------------------
// Top bar

pub struct TopBarLayout {
    pub wifi_item: Rect,
    pub cc_item: Rect,
}

fn bar_item(ui: &mut Ui, st: &mut AppState, key: &str, rect: Rect, open: bool) -> egui::Response {
    let r = ui.interact(rect, Id::new(key), Sense::click());
    let k = ui.ctx().animate_bool_with_time(Id::new((key, "hover")), r.hovered() || open, 0.1);
    if k > 0.0 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            Color32::from_white_alpha((46.0 * k) as u8),
        );
    }
    st.reg(key, rect);
    r
}

pub fn top_bar(
    ui: &mut Ui,
    width: f32,
    m: &Metrics,
    t: &Theme,
    icons: &Icons,
    st: &mut AppState,
    touch_output: bool,
) -> TopBarLayout {
    let h = m.bar_h;
    let full = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, h));
    ui.painter().rect_filled(full, 0, t.bar_bg);
    let item_h = h - 6.0;
    let y0 = 3.0;
    let text_c = t.text;

    // left side: logo, app name, window menu
    let mut x = 8.0;
    let logo = Rect::from_min_size(Pos2::new(x, y0), Vec2::new(item_h + 6.0, item_h));
    let r = bar_item(ui, st, "bar.system", logo, false);
    let p = ui.painter().clone();
    p.circle_stroke(logo.center(), m.bar_font * 0.55, Stroke::new(1.6, text_c));
    p.text(logo.center(), Align2::CENTER_CENTER, "n", bold(m.bar_font * 0.8), text_c);
    focus_ring(&p, &r, logo, 6, t);
    x = logo.right() + 4.0;
    for (key, label, is_bold) in [("bar.app", "Firefox", true), ("bar.window", "窗口", false)] {
        let font = if is_bold { bold(m.bar_font) } else { regular(m.bar_font) };
        let galley = p.layout_no_wrap(label.to_owned(), font, text_c);
        let rect = Rect::from_min_size(Pos2::new(x, y0), Vec2::new(galley.size().x + 20.0, item_h));
        let r = bar_item(ui, st, key, rect, false);
        p.galley(
            Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
            galley,
            text_c,
        );
        focus_ring(&p, &r, rect, 6, t);
        x = rect.right() + 2.0;
    }

    // right side, laid out from the right edge
    let mut right = width - 8.0;
    let clock = "12月2日 周三  14:32";
    let galley = p.layout_no_wrap(clock.to_owned(), regular(m.bar_font), text_c);
    let rect = Rect::from_min_size(
        Pos2::new(right - galley.size().x - 20.0, y0),
        Vec2::new(galley.size().x + 20.0, item_h),
    );
    let r = bar_item(ui, st, "bar.clock", rect, false);
    p.galley(
        Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_c,
    );
    focus_ring(&p, &r, rect, 6, t);
    right = rect.left() - 2.0;

    let icon_w = if touch_output { 40.0 } else { 30.0 };
    let icon_sz = m.bar_font + 3.0;
    let cc = Rect::from_min_size(Pos2::new(right - icon_w, y0), Vec2::new(icon_w, item_h));
    let r = bar_item(ui, st, "bar.cc", cc, false);
    icons.draw(&p, "toggle_on", cc.center(), icon_sz, text_c);
    focus_ring(&p, &r, cc, 6, t);
    right = cc.left() - 2.0;

    // battery: drawn glyph + percentage
    let pct = p.layout_no_wrap("76%".to_owned(), regular(m.bar_font - 1.0), text_c);
    let bw = icon_sz * 1.25 + 6.0 + pct.size().x;
    let batt = Rect::from_min_size(Pos2::new(right - bw - 16.0, y0), Vec2::new(bw + 16.0, item_h));
    let r = bar_item(ui, st, "bar.battery", batt, false);
    let body = Rect::from_min_size(
        Pos2::new(batt.left() + 8.0, batt.center().y - icon_sz * 0.28),
        Vec2::new(icon_sz * 1.15, icon_sz * 0.56),
    );
    p.rect_stroke(body, CornerRadius::same(3), Stroke::new(1.2, text_c.gamma_multiply(0.6)), StrokeKind::Inside);
    p.rect_filled(
        Rect::from_min_size(body.min + Vec2::splat(2.0), Vec2::new((body.width() - 4.0) * 0.76, body.height() - 4.0)),
        CornerRadius::same(1),
        text_c,
    );
    p.rect_filled(
        Rect::from_min_size(Pos2::new(body.right() + 1.0, body.center().y - 2.5), Vec2::new(2.0, 5.0)),
        CornerRadius::same(1),
        text_c.gamma_multiply(0.6),
    );
    p.galley(Pos2::new(body.right() + 6.0, batt.center().y - pct.size().y / 2.0), pct, text_c);
    focus_ring(&p, &r, batt, 6, t);
    right = batt.left() - 2.0;

    let wifi = Rect::from_min_size(Pos2::new(right - icon_w, y0), Vec2::new(icon_w, item_h));
    let open = st.wifi_menu;
    let r = bar_item(ui, st, "bar.wifi", wifi, open);
    if r.clicked() {
        st.wifi_menu = !st.wifi_menu;
    }
    icons.draw(&p, if st.wifi { "wifi" } else { "wifi_off" }, wifi.center(), icon_sz, text_c);
    focus_ring(&p, &r, wifi, 6, t);
    right = wifi.left() - 2.0;

    let im = Rect::from_min_size(Pos2::new(right - icon_w, y0), Vec2::new(icon_w, item_h));
    let r = bar_item(ui, st, "bar.im", im, false);
    p.text(im.center(), Align2::CENTER_CENTER, "中", regular(m.bar_font), text_c);
    focus_ring(&p, &r, im, 6, t);
    right = im.left() - 2.0;

    if touch_output {
        let kb = Rect::from_min_size(Pos2::new(right - icon_w, y0), Vec2::new(icon_w, item_h));
        let r = bar_item(ui, st, "bar.osk", kb, false);
        icons.draw(&p, "keyboard", kb.center(), icon_sz + 2.0, text_c);
        focus_ring(&p, &r, kb, 6, t);
    }

    TopBarLayout { wifi_item: wifi, cc_item: cc }
}

// ---------------------------------------------------------------------------
// Wi-Fi menu

pub fn wifi_menu_size(m: &Metrics) -> Vec2 {
    let cap = (m.row_h * 0.72).round();
    let h = 6.0 + m.row_h + 9.0 + cap + 2.0 * m.row_h + cap + 3.0 * m.row_h + 9.0 + m.row_h + 6.0;
    Vec2::new(300.0, h) + Vec2::splat(SHADOW_MARGIN * 2.0)
}

fn menu_row(
    ui: &mut Ui,
    st: &mut AppState,
    key: &str,
    rect: Rect,
    t: &Theme,
) -> (egui::Response, bool) {
    let r = ui.interact(rect, Id::new(key), Sense::click());
    let lit = r.hovered() || r.has_focus();
    if lit {
        ui.painter().rect_filled(rect.shrink2(Vec2::new(6.0, 0.0)), CornerRadius::same(6), t.accent);
    }
    st.reg(key, rect);
    (r, lit)
}

pub fn wifi_menu(ui: &mut Ui, m: &Metrics, t: &Theme, icons: &Icons, st: &mut AppState) {
    let size = wifi_menu_size(m);
    let p = ui.painter().clone();
    let panel_rect = Rect::from_min_size(Pos2::new(SHADOW_MARGIN, SHADOW_MARGIN), size - Vec2::splat(SHADOW_MARGIN * 2.0));
    panel(&p, panel_rect, 10, t, POPUP_SHADOW);
    let left = panel_rect.left();
    let w = panel_rect.width();
    let mut y = panel_rect.top() + 6.0;
    let cap = (m.row_h * 0.72).round();
    let tx = left + 16.0;

    // Wi-Fi switch row
    let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(w, m.row_h));
    p.text(Pos2::new(tx, row.center().y), Align2::LEFT_CENTER, "Wi-Fi", bold(m.body), t.text);
    let sw = Rect::from_center_size(
        Pos2::new(row.right() - 16.0 - m.row_h * 0.45, row.center().y),
        Vec2::new(m.row_h * 0.9, m.row_h * 0.52),
    );
    if switch(ui, st, "menu.wifi.switch", sw, st.wifi, t) {
        st.wifi = !st.wifi;
    }
    y += m.row_h;
    p.hline(left + 12.0..=panel_rect.right() - 12.0, y + 4.5, Stroke::new(1.0, t.outline));
    y += 9.0;

    let mut caption = |y: &mut f32, text: &str| {
        p.text(Pos2::new(tx, *y + cap * 0.62), Align2::LEFT_CENTER, text, bold(m.caption), t.text2);
        *y += cap;
    };
    caption(&mut y, "已知网络");
    let rows: [(&str, &str, bool, bool); 5] = [
        ("menu.wifi.home", "Home-5G", true, true),
        ("menu.wifi.office", "Office", false, true),
        ("menu.wifi.cafe", "Cafe Free WiFi", false, false),
        ("menu.wifi.tplink", "TP-LINK_5G_8A2C", false, true),
        ("menu.wifi.cmcc", "ChinaNet-亚洲", false, true),
    ];
    for (i, (key, name, connected, locked)) in rows.into_iter().enumerate() {
        if i == 2 {
            caption(&mut y, "其他网络");
        }
        let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(w, m.row_h));
        let (_r, lit) = menu_row(ui, st, key, row, t);
        let fg = if lit { Color32::WHITE } else { t.text };
        let circle = Pos2::new(tx + m.row_h * 0.32, row.center().y);
        p.circle_filled(
            circle,
            m.row_h * 0.32,
            if connected && !lit { t.accent } else if lit { Color32::from_white_alpha(50) } else { t.surface3 },
        );
        icons.draw(&p, "wifi", circle, m.row_h * 0.38, Color32::WHITE);
        p.text(
            Pos2::new(tx + m.row_h * 0.64 + 10.0, row.center().y),
            Align2::LEFT_CENTER,
            name,
            regular(m.body),
            fg,
        );
        if locked {
            icons.draw(&p, "lock", Pos2::new(row.right() - 22.0, row.center().y), m.body, if lit { fg } else { t.text2 });
        }
        y += m.row_h;
    }
    p.hline(left + 12.0..=panel_rect.right() - 12.0, y + 4.5, Stroke::new(1.0, t.outline));
    y += 9.0;
    let row = Rect::from_min_size(Pos2::new(left, y), Vec2::new(w, m.row_h));
    let (_r, lit) = menu_row(ui, st, "menu.wifi.settings", row, t);
    p.text(
        Pos2::new(tx, row.center().y),
        Align2::LEFT_CENTER,
        "网络设置…",
        regular(m.body),
        if lit { Color32::WHITE } else { t.text },
    );
}

fn switch(ui: &mut Ui, st: &mut AppState, key: &str, rect: Rect, on: bool, t: &Theme) -> bool {
    let id = Id::new(key);
    let r = ui.interact(rect, id, Sense::click());
    let k = ui.ctx().animate_bool_with_time(id, on, 0.12);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), t.surface3.lerp_to_gamma(t.accent, k));
    let d = rect.height() - 4.0;
    let x = egui::lerp(rect.left() + 2.0 + d / 2.0..=rect.right() - 2.0 - d / 2.0, k);
    p.circle_filled(Pos2::new(x, rect.center().y), d / 2.0, Color32::WHITE);
    focus_ring(p, &r, rect, 255, t);
    st.reg(key, rect);
    r.clicked()
}

// ---------------------------------------------------------------------------
// Control centre

fn cc_dims(m: &Metrics) -> (f32, f32, f32, f32) {
    let gap = if m.row_h > 30.0 { 12.0 } else { 8.0 };
    let modrow = m.ctl_h;
    let h1 = 2.0 * modrow + 2.0 * 8.0 + 4.0;
    let h2 = m.caption + 10.0 + m.ctl_h * 0.75 + 20.0;
    (gap, h1, h2, modrow)
}

pub fn control_center_size(m: &Metrics) -> Vec2 {
    let (gap, h1, h2, _) = cc_dims(m);
    let w = 340.0;
    let h = m.pad * 2.0 + h1 + gap + h2 + gap + h2;
    Vec2::new(w, h) + Vec2::splat(SHADOW_MARGIN * 2.0)
}

fn round_toggle(
    ui: &mut Ui,
    st: &mut AppState,
    key: &str,
    center: Pos2,
    d: f32,
    on: bool,
    icon: &str,
    icons: &Icons,
    t: &Theme,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(d));
    let id = Id::new(key);
    let r = ui.interact(rect, id, Sense::click());
    let k = ui.ctx().animate_bool_with_time(id, on, 0.12);
    let p = ui.painter();
    p.circle_filled(center, d / 2.0, t.surface3.lerp_to_gamma(t.accent, k));
    icons.draw(p, icon, center, d * 0.58, Color32::WHITE);
    focus_ring(p, &r, rect, 255, t);
    st.reg(key, rect);
    r.clicked()
}

fn module(p: &egui::Painter, rect: Rect, t: &Theme) {
    p.rect_filled(rect, CornerRadius::same(12), t.surface2);
}

fn slider(
    ui: &mut Ui,
    st: &mut AppState,
    key: &str,
    rect: Rect,
    value: f32,
    icon: &str,
    icons: &Icons,
    t: &Theme,
) -> f32 {
    let id = Id::new(key);
    let r = ui.interact(rect, id, Sense::click_and_drag());
    let mut v = value;
    if r.is_pointer_button_down_on()
        && let Some(pos) = r.interact_pointer_pos()
    {
        v = ((pos.x - rect.left() - rect.height() / 2.0) / (rect.width() - rect.height())).clamp(0.0, 1.0);
    }
    if r.has_focus() {
        ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) {
                v = (v + 0.05).min(1.0);
            }
            if i.key_pressed(Key::ArrowLeft) {
                v = (v - 0.05).max(0.0);
            }
        });
    }
    let p = ui.painter();
    let h = rect.height();
    p.rect_filled(rect, CornerRadius::same(255), t.surface3);
    let fill_w = h + (rect.width() - h) * v;
    p.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(fill_w, h)),
        CornerRadius::same(255),
        t.text,
    );
    p.circle_filled(
        Pos2::new(rect.left() + fill_w - h / 2.0, rect.center().y),
        h / 2.0 - 1.5,
        Color32::WHITE,
    );
    icons.draw(p, icon, Pos2::new(rect.left() + h / 2.0, rect.center().y), h * 0.6, t.surface2);
    focus_ring(p, &r, rect, 255, t);
    st.reg(key, rect);
    v
}

pub fn control_center(ui: &mut Ui, m: &Metrics, t: &Theme, icons: &Icons, st: &mut AppState, touch_output: bool) {
    let size = control_center_size(m);
    let p = ui.painter().clone();
    let pr = Rect::from_min_size(Pos2::new(SHADOW_MARGIN, SHADOW_MARGIN), size - Vec2::splat(SHADOW_MARGIN * 2.0));
    panel(&p, pr, 14, t, POPUP_SHADOW);
    let (gap, h1, h2, modrow) = cc_dims(m);
    let inner = pr.shrink(m.pad);
    let colw = (inner.width() - gap) / 2.0;

    // network module
    let net = Rect::from_min_size(inner.min, Vec2::new(colw, h1));
    module(&p, net, t);
    let d = modrow * 0.78;
    for (i, (key, name, status, on, icon)) in [
        ("cc.wifi", "Wi-Fi", if st.wifi { "Home-5G" } else { "已关闭" }, st.wifi, "wifi"),
        ("cc.bt", "蓝牙", if st.bluetooth { "已开启" } else { "已关闭" }, st.bluetooth, "bluetooth"),
    ]
    .into_iter()
    .enumerate()
    {
        let cy = net.top() + 10.0 + modrow / 2.0 + i as f32 * (modrow + 4.0);
        let c = Pos2::new(net.left() + 10.0 + d / 2.0, cy);
        if round_toggle(ui, st, key, c, d, on, icon, icons, t) {
            match key {
                "cc.wifi" => st.wifi = !st.wifi,
                _ => st.bluetooth = !st.bluetooth,
            }
        }
        let tx = c.x + d / 2.0 + 8.0;
        p.text(Pos2::new(tx, cy - 1.0), Align2::LEFT_BOTTOM, name, bold(m.label), t.text);
        p.text(Pos2::new(tx, cy + 1.0), Align2::LEFT_TOP, status, regular(m.caption), t.text2);
    }

    // right column: do-not-disturb, then two small tiles
    let col = Rect::from_min_size(Pos2::new(inner.left() + colw + gap, inner.top()), Vec2::new(colw, h1));
    let dnd = Rect::from_min_size(col.min, Vec2::new(colw, (h1 - gap) / 2.0));
    module(&p, dnd, t);
    let c = Pos2::new(dnd.left() + 10.0 + d / 2.0, dnd.center().y);
    if round_toggle(ui, st, "cc.dnd", c, d.min(dnd.height() - 8.0), st.dnd, "bedtime", icons, t) {
        st.dnd = !st.dnd;
    }
    p.text(Pos2::new(c.x + d / 2.0 + 8.0, dnd.center().y), Align2::LEFT_CENTER, "勿扰", bold(m.label), t.text);
    let tile_w = (colw - gap) / 2.0;
    let mut small: Vec<(&str, &str, bool)> = vec![("cc.rot", "screen_lock_rotation", st.rotation_lock)];
    if touch_output {
        small.push(("cc.osk", "keyboard", st.osk_auto));
    }
    for (i, (key, icon, on)) in small.into_iter().enumerate() {
        let tile = Rect::from_min_size(
            Pos2::new(col.left() + i as f32 * (tile_w + gap), dnd.bottom() + gap),
            Vec2::new(tile_w, (h1 - gap) / 2.0),
        );
        module(&p, tile, t);
        if round_toggle(ui, st, key, tile.center(), d.min(tile.height() - 8.0), on, icon, icons, t) {
            match key {
                "cc.rot" => st.rotation_lock = !st.rotation_lock,
                _ => st.osk_auto = !st.osk_auto,
            }
        }
    }

    // display + sound modules
    let mut y = inner.top() + h1 + gap;
    for (key, title, icon) in [("cc.brightness", "显示", "light_mode"), ("cc.volume", "声音", "volume_up")] {
        let modr = Rect::from_min_size(Pos2::new(inner.left(), y), Vec2::new(inner.width(), h2));
        module(&p, modr, t);
        p.text(Pos2::new(modr.left() + 12.0, modr.top() + 8.0), Align2::LEFT_TOP, title, bold(m.label), t.text);
        let sr = Rect::from_min_size(
            Pos2::new(modr.left() + 12.0, modr.top() + 8.0 + m.caption + 10.0),
            Vec2::new(modr.width() - 24.0, m.ctl_h * 0.75),
        );
        let current = if key == "cc.brightness" { st.brightness } else { st.volume };
        let v = slider(ui, st, key, sr, current, icon, icons, t);
        if key == "cc.brightness" {
            st.brightness = v;
        } else {
            st.volume = v;
        }
        y += h2 + gap;
    }
}

// ---------------------------------------------------------------------------
// Launchpad

pub const APPS: [&str; 35] = [
    "Firefox", "终端", "文件", "文本编辑器", "Visual Studio Code", "图像查看器", "音乐",
    "视频", "计算器", "日历", "邮件", "Thunderbird", "LibreOffice Writer", "LibreOffice Calc",
    "GIMP", "Inkscape", "Krita", "Blender", "OBS Studio", "Telegram", "微信",
    "WPS Office", "Steam", "Chromium", "Xournal++", "Okular", "系统监视器", "磁盘",
    "截图", "录音机", "时钟", "天气", "地图", "联系人", "相机",
];

pub fn launchpad(
    ui: &mut Ui,
    size: Vec2,
    m: &Metrics,
    t: &Theme,
    icons: &Icons,
    app_icons: &[TextureHandle],
    st: &mut AppState,
) {
    let p = ui.painter().clone();
    // keyboard: typing filters, Enter launches the first match
    let (typed, enter, backspace) = ui.input(|i| {
        let mut s = String::new();
        for e in &i.events {
            if let egui::Event::Text(t) = e {
                s.push_str(t);
            }
        }
        (s, i.key_pressed(Key::Enter), i.key_pressed(Key::Backspace))
    });
    st.search.push_str(&typed);
    if backspace {
        st.search.pop();
    }

    // search field
    let sh = if m.row_h > 30.0 { 36.0 } else { 30.0 };
    let sf = Rect::from_center_size(Pos2::new(size.x / 2.0, 56.0), Vec2::new(280.0, sh));
    p.rect_filled(sf, CornerRadius::same(255), Color32::from_white_alpha(38));
    p.rect_stroke(sf, CornerRadius::same(255), Stroke::new(1.0, Color32::from_white_alpha(30)), StrokeKind::Inside);
    icons.draw(&p, "search", Pos2::new(sf.left() + sh / 2.0 + 4.0, sf.center().y), m.body + 3.0, t.text2);
    let (label, color) = if st.search.is_empty() { ("搜索".to_owned(), t.text2) } else { (st.search.clone(), t.text) };
    p.text(Pos2::new(sf.left() + sh + 6.0, sf.center().y), Align2::LEFT_CENTER, label, regular(m.body), color);
    st.reg("lp.search", sf);

    let query = st.search.to_lowercase();
    let shown: Vec<usize> = (0..APPS.len())
        .filter(|&i| query.is_empty() || APPS[i].to_lowercase().contains(&query))
        .collect();
    if enter && let Some(&first) = shown.first() {
        st.launched = Some(APPS[first].to_owned());
    }

    let (cols, rows) = if size.x >= size.y { (7, 5) } else { (5, 6) };
    let top = 110.0;
    let bottom = 70.0;
    let side = (size.x - cols as f32 * 150.0).max(40.0) / 2.0;
    let cell = Vec2::new((size.x - 2.0 * side) / cols as f32, (size.y - top - bottom) / rows as f32);
    for (slot, &i) in shown.iter().enumerate().take(cols * rows) {
        let (cx, cy) = (slot % cols, slot / cols);
        let cell_rect = Rect::from_min_size(
            Pos2::new(side + cx as f32 * cell.x, top + cy as f32 * cell.y),
            cell,
        );
        let key = format!("lp.app.{}", APPS[i]);
        let r = ui.interact(cell_rect, Id::new(&key), Sense::click());
        if r.clicked() {
            st.launched = Some(APPS[i].to_owned());
        }
        let icon_rect = Rect::from_center_size(
            Pos2::new(cell_rect.center().x, cell_rect.top() + 8.0 + m.app_icon / 2.0),
            Vec2::splat(m.app_icon),
        );
        let pressed = r.is_pointer_button_down_on();
        let tint = if pressed { Color32::from_gray(180) } else { Color32::WHITE };
        p.image(app_icons[i].id(), icon_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
        let first: String = APPS[i].chars().next().map(|c| c.to_string()).unwrap_or_default();
        p.text(icon_rect.center(), Align2::CENTER_CENTER, first, bold(m.app_icon * 0.42), Color32::from_white_alpha(235));
        let mut job = LayoutJob::single_section(
            APPS[i].to_owned(),
            TextFormat::simple(regular(m.label), t.text),
        );
        job.wrap = TextWrapping::truncate_at_width(cell.x - 16.0);
        job.halign = Align::Center;
        let galley = p.layout_job(job);
        p.galley(Pos2::new(cell_rect.center().x, icon_rect.bottom() + 8.0), galley, t.text);
        if r.has_focus() {
            p.rect_stroke(icon_rect.expand(4.0), CornerRadius::same(20), Stroke::new(2.0, t.accent), StrokeKind::Outside);
        }
        st.reg(&key, icon_rect);
    }
    // page dots
    for i in 0..3 {
        let c = Pos2::new(size.x / 2.0 + (i as f32 - 1.0) * 18.0, size.y - 36.0);
        p.circle_filled(c, 4.0, Color32::from_white_alpha(if i == 0 { 230 } else { 90 }));
    }
}

/// A procedural app icon: squircle-ish rounded square with a diagonal gradient.
pub fn app_icon_image(index: usize, px: usize) -> egui::ColorImage {
    let hue = (index as f32 * 0.137) % 1.0;
    let (r0, g0, b0) = hsv(hue, 0.55, 0.95);
    let (r1, g1, b1) = hsv((hue + 0.08) % 1.0, 0.75, 0.70);
    let radius = px as f32 * 0.225;
    let mut rgba = vec![0u8; px * px * 4];
    for y in 0..px {
        for x in 0..px {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let s = px as f32;
            let dx = (radius - fx).max(fx - (s - radius)).max(0.0);
            let dy = (radius - fy).max(fy - (s - radius)).max(0.0);
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha = (radius - dist + 0.5).clamp(0.0, 1.0);
            let tt = (fx + fy) / (2.0 * s);
            let i = (y * px + x) * 4;
            rgba[i] = ((r0 + (r1 - r0) * tt) * 255.0) as u8;
            rgba[i + 1] = ((g0 + (g1 - g0) * tt) * 255.0) as u8;
            rgba[i + 2] = ((b0 + (b1 - b0) * tt) * 255.0) as u8;
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([px, px], &rgba)
}

fn hsv(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

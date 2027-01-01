//! Farben, Schrift, Symbole und Knöpfe.

use std::sync::Arc;

use eframe::egui::epaint::text::VariationCoords;
use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Painter, Pos2, Response, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2,
};
/// Zeichen aus der Symbolschrift „Material Design Icons“.
pub mod icon {
    pub const HOME: char = '\u{F06A1}';
    pub const PASTE: char = '\u{F0192}';
    pub const DOCS: char = '\u{F1518}';
    pub const DOC: char = '\u{F09EE}';
    pub const FILTER: char = '\u{F0233}';
    pub const TAG: char = '\u{F04FC}';
    pub const TAGS: char = '\u{F12F7}';
    pub const PERSON: char = '\u{F0013}';
    pub const PEOPLE: char = '\u{F0B58}';
    pub const TYPE: char = '\u{F0423}';
    pub const FOLDER: char = '\u{F0256}';
    pub const FIELDS: char = '\u{F1401}';
    pub const VIEWS: char = '\u{F148B}';
    pub const LINK: char = '\u{F0339}';
    pub const WORKFLOW: char = '\u{F199C}';
    pub const OCR: char = '\u{F13D8}';
    pub const MAIL: char = '\u{F01F0}';
    pub const TRASH: char = '\u{F0A7A}';
    pub const SETTINGS: char = '\u{F08BB}';
    pub const CONFIG: char = '\u{F066A}';
    pub const TASKS: char = '\u{F0756}';
    pub const LOGS: char = '\u{F09ED}';
    pub const STATUS: char = '\u{F05F6}';
    pub const SEARCH: char = '\u{F0349}';
    pub const CLOSE: char = '\u{F0156}';
    pub const PLUS: char = '\u{F0415}';
    pub const PENCIL: char = '\u{F0CB6}';
    pub const MORE: char = '\u{F01D9}';
    pub const DOWN: char = '\u{F0140}';
    pub const UP: char = '\u{F0143}';
    pub const LEFT: char = '\u{F0141}';
    pub const RIGHT: char = '\u{F0142}';
    pub const BACK: char = '\u{F004D}';
    pub const CHECK: char = '\u{F012C}';
    pub const CHECK_CIRCLE: char = '\u{F05E0}';
    pub const DOWNLOAD: char = '\u{F01DA}';
    pub const UPLOAD: char = '\u{F011D}';
    pub const INBOX: char = '\u{F1270}';
    pub const REFRESH: char = '\u{F0450}';
    pub const SUN: char = '\u{F0599}';
    pub const MOON: char = '\u{F0594}';
    pub const TABLE: char = '\u{F04EB}';
    pub const GRID: char = '\u{F11D9}';
    pub const CARDS: char = '\u{F11D8}';
    pub const SORT_UP: char = '\u{F04BC}';
    pub const SORT_DOWN: char = '\u{F04BD}';
    pub const CALENDAR: char = '\u{F0B67}';
    pub const LOCK: char = '\u{F0341}';
    pub const COPY: char = '\u{F018F}';
    pub const SEND: char = '\u{F1165}';
    pub const CHAT: char = '\u{F036A}';
    pub const HISTORY: char = '\u{F02DA}';
    pub const TURN_LEFT: char = '\u{F0465}';
    pub const TURN_RIGHT: char = '\u{F0467}';
    pub const PRINT: char = '\u{F1786}';
    pub const SHARE: char = '\u{F0B93}';
    pub const PIN: char = '\u{F0931}';
    pub const PIN_ON: char = '\u{F0403}';
    pub const CLOUD_OFF: char = '\u{F0164}';
    pub const LOGOUT: char = '\u{F0343}';
    pub const RESTORE: char = '\u{F0819}';
    pub const WARN: char = '\u{F05D6}';
    pub const SPARKLE: char = '\u{F0674}';
    pub const PLAY: char = '\u{F040A}';
    pub const PAUSE: char = '\u{F03E4}';
    pub const SPLIT: char = '\u{F0190}';
    pub const OPEN: char = '\u{F03CC}';
    pub const BOX: char = '\u{F0131}';
    pub const BOX_ON: char = '\u{F0132}';
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub primary: Color32,
    pub on_primary: Color32,
    pub bg: Color32,
    /// Hintergrund der Seitenleiste.
    pub side: Color32,
    pub fg: Color32,
    pub muted: Color32,
    /// Beim Überfahren mit der Maus.
    pub hover: Color32,
    /// Aktiver Eintrag in der Seitenleiste.
    pub active: Color32,
    /// Ausgewählte Dokumente.
    pub chosen: Color32,
    pub card: Color32,
    pub border: Color32,
    pub field: Color32,
    pub danger: Color32,
    pub warn: Color32,
    pub ok: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const DARK: Colors = Colors {
    primary: rgb(0x86d3a8),
    on_primary: rgb(0x08210f),
    bg: rgb(0x17191a),
    side: rgb(0x101213),
    fg: rgb(0xe6e8e7),
    muted: rgb(0x9ba3a0),
    hover: rgb(0x232727),
    active: rgb(0x23352b),
    chosen: rgb(0x24402f),
    card: rgb(0x1f2323),
    border: rgb(0x323838),
    field: rgb(0x262b2b),
    danger: rgb(0xf58a86),
    warn: rgb(0xf3c97b),
    ok: rgb(0x5bd08a),
};

const LIGHT: Colors = Colors {
    primary: rgb(0x1f6f43),
    on_primary: rgb(0xffffff),
    bg: rgb(0xffffff),
    side: rgb(0xf3f6f4),
    fg: rgb(0x222826),
    muted: rgb(0x64706b),
    hover: rgb(0xe9eeeb),
    active: rgb(0xd9eadf),
    chosen: rgb(0xd3ead9),
    card: rgb(0xf7f9f8),
    border: rgb(0xdbe1de),
    field: rgb(0xeef1ef),
    danger: rgb(0xc93a2e),
    warn: rgb(0x8a5a00),
    ok: rgb(0x1f9d55),
};

pub fn colors(dark: bool) -> Colors {
    if dark { DARK } else { LIGHT }
}

pub fn of(ui: &Ui) -> Colors {
    colors(ui.visuals().dark_mode)
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

/// Halbfette Schrift für Überschriften und Menüpunkte.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, family("halbfett"))
}

/// Schrift mit den Symbolen, für Menüs.
pub fn symbols(size: f32) -> FontId {
    FontId::new(size, family("symbole"))
}

/// Fenster über der App mit genug Rand.
pub fn modal(ctx: &Context, id: egui::Id) -> egui::Modal {
    let style = ctx.global_style();
    egui::Modal::new(id).frame(egui::Frame::popup(&style).inner_margin(20.0).corner_radius(18.0))
}

pub fn paint_icon(painter: &Painter, center: Pos2, icon: char, size: f32, color: Color32) {
    painter.text(center, Align2::CENTER_CENTER, icon, FontId::new(size, family("symbole")), color);
}

pub fn install(ctx: &Context) {
    let google: &'static [u8] = include_bytes!("../assets/GoogleSans.ttf");
    let weight = |w: f32| {
        let mut font = FontData::from_static(google);
        font.tweak.scale = 1.06;
        font.tweak.coords = VariationCoords::new([(b"wght", w)]);
        Arc::new(font)
    };
    let icons = FontData::from_static(include_bytes!("../assets/materialdesignicons-webfont.ttf"));
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("google".into(), weight(410.0));
    fonts.font_data.insert("google-halbfett".into(), weight(530.0));
    fonts.font_data.insert("symbole".into(), Arc::new(icons));
    let normal = fonts.families.entry(FontFamily::Proportional).or_default();
    // Pfeile wie ⌃⌥ und Schriften wie Chinesisch oder Arabisch fehlen in den eigenen Schriften.
    let system = [
        ("apple", "/System/Library/Fonts/Apple Symbols.ttf"),
        ("unicode", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"),
    ];
    for (name, path) in system {
        if let Ok(data) = std::fs::read(path) {
            // Die Tastenzeichen von Apple sind sehr klein gezeichnet.
            let scale = if name == "apple" { 1.45 } else { 1.0 };
            let data = FontData::from_owned(data).tweak(egui::FontTweak { scale, ..Default::default() });
            fonts.font_data.insert(name.into(), Arc::new(data));
            normal.push(name.into());
        }
    }
    let fallback = normal.clone();
    normal.insert(0, "google".into());
    let mut bold = vec!["google-halbfett".to_owned()];
    bold.extend(fallback);
    fonts.families.insert(family("halbfett"), bold);
    fonts.families.insert(family("symbole"), vec!["symbole".into()]);
    ctx.set_fonts(fonts);

    for (theme, c) in [(egui::Theme::Dark, DARK), (egui::Theme::Light, LIGHT)] {
        ctx.style_mut_of(theme, |s| {
            s.spacing.button_padding = vec2(12.0, 5.0);
            s.spacing.item_spacing = vec2(8.0, 4.0);
            s.spacing.interact_size.y = 28.0;
            let v = &mut s.visuals;
            v.panel_fill = c.bg;
            // Felder müssen sich auch in Fenstern abheben.
            v.window_fill = if v.dark_mode { c.card } else { c.bg };
            v.window_stroke = Stroke::new(1.0, c.border);
            v.window_corner_radius = CornerRadius::same(20);
            v.menu_corner_radius = CornerRadius::same(12);
            v.extreme_bg_color = if v.dark_mode { rgb(0x262b2b) } else { c.field };
            v.faint_bg_color = c.card;
            v.hyperlink_color = c.primary;
            v.selection.bg_fill = if v.dark_mode { rgb(0x2f5b41) } else { rgb(0xbfe0cb) };
            v.selection.stroke = Stroke::new(1.0, c.primary);
            v.widgets.noninteractive.fg_stroke.color = c.fg;
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
            v.widgets.inactive.weak_bg_fill = if v.dark_mode { rgb(0x2b3131) } else { rgb(0xe9eeeb) };
            for w in [
                &mut v.widgets.noninteractive,
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                w.corner_radius = CornerRadius::same(10);
            }
        });
    }
}

/// Runder Knopf nur mit Symbol.
pub fn icon_button(ui: &mut Ui, icon: char, label: &str) -> Response {
    let color = of(ui).fg;
    icon_button_colored(ui, icon, label, color)
}

pub fn icon_button_colored(ui: &mut Ui, icon: char, label: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if response.hovered() || response.has_focus() {
        ui.painter().circle_filled(rect.center(), 17.0, color.gamma_multiply(0.13));
    }
    paint_icon(ui.painter(), rect.center(), icon, 20.0, color);
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

/// Knopf mit Symbol und Text, ohne Rahmen.
pub fn text_button(ui: &mut Ui, icon: char, label: &str) -> Response {
    let c = of(ui);
    button(ui, Some(icon), label, c.fg, None)
}

/// Wichtigster Knopf einer Seite.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let c = of(ui);
    button(ui, None, label, c.on_primary, Some(c.primary))
}

pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let c = of(ui);
    button(ui, None, label, c.on_primary, Some(c.danger))
}

pub fn button(
    ui: &mut Ui,
    icon: Option<char>,
    label: &str,
    color: Color32,
    fill: Option<Color32>,
) -> Response {
    let text = ui.painter().layout_no_wrap(label.to_owned(), medium(14.0), color);
    let space = if icon.is_some() { 28.0 } else { 0.0 };
    let size = vec2(text.size().x + space + 28.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    let hover = response.hovered() || response.has_focus();
    let back = match fill {
        Some(fill) if hover => fill.gamma_multiply(0.85),
        Some(fill) => fill,
        None if hover => color.gamma_multiply(0.1),
        None => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 12.0, back);
    if let Some(icon) = icon {
        paint_icon(ui.painter(), rect.left_center() + vec2(24.0, 0.0), icon, 19.0, color);
    }
    let pos = rect.left_center() + vec2(14.0 + space, -text.size().y / 2.0);
    ui.painter().galley(pos, text, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Farbe des Servers wie `#a6cee3`.
pub fn hex(text: &str) -> Color32 {
    u32::from_str_radix(text.trim_start_matches('#'), 16).map_or(Color32::GRAY, rgb)
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Umrandete Fläche für Abschnitte einer Seite.
pub fn card(ui: &Ui) -> egui::Frame {
    let c = of(ui);
    egui::Frame::new().fill(c.card).stroke(Stroke::new(1.0, c.border)).corner_radius(12).inner_margin(14)
}

/// Farbiges Schildchen, z. B. für Tags.
pub fn chip(ui: &mut Ui, label: &str, back: Color32, front: Color32) -> Response {
    let text = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.0), front);
    let width = (text.size().x + 14.0).min(ui.available_width().max(60.0));
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    ui.painter().rect_filled(rect, 6.0, back);
    let painter = ui.painter().with_clip_rect(rect.shrink2(vec2(4.0, 0.0)).intersect(ui.clip_rect()));
    painter.galley(rect.left_center() + vec2(7.0, -text.size().y / 2.0), text, front);
    response
}

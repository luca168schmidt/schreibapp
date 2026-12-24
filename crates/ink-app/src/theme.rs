//! Aussehen: Farben, Maße, Schatten, Animation und gezeichnete Symbole.
//!
//! Alle Designwerte stehen hier zentral. Die Oberfläche ist an iOS und
//! Material You angelehnt (weiche Radien, ruhige Neutraltöne, eine
//! wählbare Akzentfarbe, schwebende Flächen mit dezentem Schatten), behält
//! aber ihre eigene, sehr reduzierte Linie.
//!
//! Die Symbole werden als Vektorformen gezeichnet (keine Schrift-Glyphen,
//! die in der Standardschrift teils fehlen), alle mit derselben
//! Strichstärke [`ICON_STROKE`], und bleiben bei jeder Skalierung scharf.

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};
use std::sync::atomic::{AtomicU32, Ordering};

// ------------------------------------------------------------------ Maße

/// Kleine Radien (Farbfelder, Eingabefelder).
pub(crate) const RADIUS_S: u8 = 10;
/// Knöpfe, Tabs, Listeneinträge.
pub(crate) const RADIUS_M: u8 = 14;
/// Menüs, Popover, schwebende Werkzeugleiste.
pub(crate) const RADIUS_L: u8 = 18;
/// Dialoge.
pub(crate) const RADIUS_XL: u8 = 24;
/// Größe der Symbol-Knöpfe (gut mit Stift und Finger zu treffen, ≥ 40 px).
pub(crate) const ICON_BUTTON: f32 = 40.0;
/// Einheitliche Strichstärke aller Symbole (Punkt).
pub(crate) const ICON_STROKE: f32 = 1.75;
/// Mindesthöhe von Knöpfen und Eingabefeldern.
pub(crate) const CONTROL_H: f32 = 38.0;
/// Dauer der kurzen Übergänge (Menüs, Tabs, Werkzeugwahl).
pub(crate) const ANIM_SECS: f32 = 0.18;

// ------------------------------------------------------------------ Akzent

/// Vorgeschlagene Akzentfarben (Name, Farbe).
pub(crate) const ACCENTS: [(&str, Color32); 7] = [
    ("Blau", Color32::from_rgb(0x2F, 0x6F, 0xED)),
    ("Indigo", Color32::from_rgb(0x5B, 0x5B, 0xD6)),
    ("Violett", Color32::from_rgb(0x8E, 0x4E, 0xC6)),
    ("Petrol", Color32::from_rgb(0x0E, 0x8C, 0x8C)),
    ("Grün", Color32::from_rgb(0x2E, 0x8B, 0x57)),
    ("Orange", Color32::from_rgb(0xE0, 0x6C, 0x1F)),
    ("Rosé", Color32::from_rgb(0xD1, 0x47, 0x7A)),
];

static ACCENT_RGB: AtomicU32 = AtomicU32::new(0x2F_6F_ED);

/// Akzentfarbe für aktive Elemente (vom Nutzer wählbar).
pub(crate) fn accent() -> Color32 {
    let v = ACCENT_RGB.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn set_accent(c: Color32) {
    let v = (u32::from(c.r()) << 16) | (u32::from(c.g()) << 8) | u32::from(c.b());
    ACCENT_RGB.store(v, Ordering::Relaxed);
}

/// Akzent als zarte Fläche (Auswahl-Hintergründe).
pub(crate) fn accent_soft(dark: bool) -> Color32 {
    accent().gamma_multiply(if dark { 0.30 } else { 0.14 })
}

// ------------------------------------------------------------------ Farben

/// Farben der Oberfläche (die Seiten selbst behalten ihre Papierfarbe).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    pub dark: bool,
    /// Fläche schwebender Leisten und Menüs.
    pub bar: Color32,
    /// Hintergrund hinter den Tabs.
    pub tab_bar: Color32,
    /// Aktiver Tab.
    pub tab_active: Color32,
    /// Fläche hinter den Seiten.
    pub desk: Color32,
    /// Seitenleiste.
    pub sidebar: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub window: Color32,
    pub field: Color32,
    pub faint: Color32,
    pub inactive: Color32,
    pub hovered: Color32,
    pub active: Color32,
    /// Hover-Hintergrund der Symbol-Knöpfe.
    pub hover_tint: Color32,
    pub disabled: Color32,
    pub shadow: Color32,
}

pub(crate) const LIGHT: Palette = Palette {
    dark: false,
    bar: Color32::WHITE,
    tab_bar: Color32::from_rgb(0xEC, 0xEE, 0xF2),
    tab_active: Color32::WHITE,
    desk: Color32::from_rgb(0xEC, 0xEE, 0xF2),
    sidebar: Color32::from_rgb(0xF6, 0xF7, 0xF9),
    ink: Color32::from_rgb(0x1F, 0x22, 0x28),
    muted: Color32::from_rgb(0x6A, 0x70, 0x7C),
    line: Color32::from_rgb(0xE2, 0xE5, 0xEA),
    window: Color32::WHITE,
    field: Color32::from_rgb(0xF2, 0xF3, 0xF6),
    faint: Color32::from_rgb(0xF5, 0xF6, 0xF8),
    inactive: Color32::from_rgb(0xF0, 0xF1, 0xF5),
    hovered: Color32::from_rgb(0xE7, 0xE9, 0xEF),
    active: Color32::from_rgb(0xDC, 0xDF, 0xE7),
    hover_tint: Color32::from_black_alpha(12),
    disabled: Color32::from_gray(188),
    shadow: Color32::from_black_alpha(26),
};

pub(crate) const DARK: Palette = Palette {
    dark: true,
    bar: Color32::from_rgb(0x24, 0x26, 0x2B),
    tab_bar: Color32::from_rgb(0x15, 0x16, 0x19),
    tab_active: Color32::from_rgb(0x2E, 0x31, 0x37),
    desk: Color32::from_rgb(0x15, 0x16, 0x19),
    sidebar: Color32::from_rgb(0x1B, 0x1C, 0x20),
    ink: Color32::from_rgb(0xEC, 0xED, 0xF0),
    muted: Color32::from_rgb(0xA0, 0xA4, 0xAD),
    line: Color32::from_rgb(0x33, 0x36, 0x3D),
    window: Color32::from_rgb(0x26, 0x28, 0x2D),
    field: Color32::from_rgb(0x1C, 0x1D, 0x21),
    faint: Color32::from_rgb(0x2C, 0x2E, 0x34),
    inactive: Color32::from_rgb(0x32, 0x35, 0x3B),
    hovered: Color32::from_rgb(0x3C, 0x3F, 0x47),
    active: Color32::from_rgb(0x47, 0x4B, 0x54),
    hover_tint: Color32::from_rgba_premultiplied(20, 20, 20, 20),
    disabled: Color32::from_gray(96),
    shadow: Color32::from_black_alpha(110),
};

/// Palette des gerade aktiven Erscheinungsbilds.
pub(crate) fn palette(ctx: &egui::Context) -> &'static Palette {
    if ctx.theme() == egui::Theme::Dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// Palette passend zu einem Ui (gleich wie [`palette`]).
pub(crate) fn pal(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Rot für Fehlertexte und „falsch“; im dunklen Design heller, damit es lesbar ist.
pub(crate) fn danger(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0xFF, 0x8A, 0x80)
    } else {
        Color32::from_rgb(0xC6, 0x28, 0x28)
    }
}

/// Grün für „richtig“; im dunklen Design heller.
pub(crate) fn success(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(0x81, 0xD4, 0x8A)
    } else {
        Color32::from_rgb(0x2E, 0x7D, 0x32)
    }
}

/// Weicher Schatten schwebender Flächen.
pub(crate) fn float_shadow(p: &Palette) -> egui::Shadow {
    egui::Shadow {
        offset: [0, 6],
        blur: 28,
        spread: 0,
        color: p.shadow,
    }
}

/// Rahmen einer schwebenden Fläche (Werkzeugleiste, Popover). Deckend: Darunter
/// liegen Seiten und Symbole, die sonst als Schatten durch den Text schimmern.
pub(crate) fn float_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.bar)
        .corner_radius(RADIUS_L)
        .shadow(float_shadow(p))
        .stroke(Stroke::new(
            1.0,
            p.line.gamma_multiply(if p.dark { 0.8 } else { 0.6 }),
        ))
}

/// Animationsdauer gemäß Einstellung (0 = aus).
pub(crate) fn anim_time(ctx: &egui::Context) -> f32 {
    ctx.global_style().animation_time
}

// ------------------------------------------------------------------ Stil

/// Erscheinungsbild setzen (System folgt der Windows-Einstellung).
pub(crate) fn set_appearance(ctx: &egui::Context, a: crate::settings::Appearance) {
    use crate::settings::Appearance;
    ctx.set_theme(match a {
        Appearance::System => egui::ThemePreference::System,
        Appearance::Light => egui::ThemePreference::Light,
        Appearance::Dark => egui::ThemePreference::Dark,
    });
}

/// Wendet alle Designwerte an (beim Start und nach Änderungen in den Einstellungen).
pub(crate) fn apply(ctx: &egui::Context, settings: &crate::settings::Settings) {
    let c = settings.accent;
    set_accent(Color32::from_rgb(c.r, c.g, c.b));
    let anim = if settings.animations { ANIM_SECS } else { 0.0 };
    style(ctx, egui::Theme::Light, &LIGHT, anim);
    style(ctx, egui::Theme::Dark, &DARK, anim);
    set_appearance(ctx, settings.appearance);
}

/// Einzeiliges Textfeld. egui setzt den Text sonst oben an den Rand, weil unsere
/// Felder höher sind als eine Zeile, und zu dicht an die runde Kante.
pub(crate) fn text_field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::symmetric(10, 4))
}

/// Zahl aus einem Eingabefeld; Komma und Punkt gelten beide als Dezimalzeichen.
fn parse_number(text: &str) -> Option<f64> {
    let text: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            '−' => '-',
            c => c,
        })
        .collect();
    text.parse().ok().filter(|v: &f64| v.is_finite())
}

/// Zahlenfeld (ziehen oder tippen) mit deutscher Schreibweise.
pub(crate) fn number<N: egui::emath::Numeric>(value: &mut N) -> egui::DragValue<'_> {
    egui::DragValue::new(value).custom_parser(parse_number)
}

/// Schieberegler; seine Zahl lässt sich ebenfalls mit Komma eintippen.
pub(crate) fn slider<N: egui::emath::Numeric>(
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
) -> egui::Slider<'_> {
    egui::Slider::new(value, range).custom_parser(parse_number)
}

/// Kommazahl als Text, z. B. „2,2“.
pub(crate) fn decimal(value: f32, places: usize) -> String {
    format!("{value:.places$}").replace('.', ",")
}

/// Schriften einrichten (einmal beim Start).
///
/// Die Standardschrift kennt weder Pfeile noch „⋯“; sie erschienen als leere
/// Kästchen. Hack (sonst nur für feste Zeichenbreite) springt dafür ein. Haken
/// und Abspielsymbole kommen aus den Symbolschriften von egui.
pub(crate) fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
}

fn fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    if let Some(list) = f.families.get_mut(&egui::FontFamily::Proportional) {
        list.push("Hack".to_owned());
    }
    f
}

fn style(ctx: &egui::Context, theme: egui::Theme, p: &'static Palette, anim: f32) {
    let acc = accent();
    ctx.style_mut_of(theme, |style| {
        style.animation_time = anim;
        style.number_formatter = egui::style::NumberFormatter::new(|v, decimals| {
            egui::emath::format_with_decimals_in_range(v, decimals).replace('.', ",")
        });
        let v = &mut style.visuals;
        v.panel_fill = p.bar;
        v.window_fill = p.window;
        v.extreme_bg_color = p.field;
        v.faint_bg_color = p.faint;
        v.window_corner_radius = CornerRadius::same(RADIUS_XL);
        v.menu_corner_radius = CornerRadius::same(RADIUS_L);
        v.window_stroke = Stroke::new(1.0, p.line.gamma_multiply(0.7));
        v.window_shadow = egui::Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: p.shadow,
        };
        v.popup_shadow = float_shadow(p);
        v.selection.bg_fill = acc.gamma_multiply(if p.dark { 0.45 } else { 0.25 });
        v.selection.stroke = Stroke::new(1.5, acc);
        v.hyperlink_color = acc;
        v.override_text_color = Some(p.ink);
        v.indent_has_left_vline = false;
        v.slider_trailing_fill = true;
        // Der rechteckige Griff wird mit unseren Radien oval und ist schmaler als
        // der Überhang der gefüllten Schiene; die ragte rechts heraus.
        v.handle_shape = egui::style::HandleShape::Circle;
        let r = CornerRadius::same(RADIUS_M);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_fill = p.window;
        v.widgets.noninteractive.weak_bg_fill = p.window;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.muted);
        v.widgets.inactive.bg_fill = p.inactive;
        v.widgets.inactive.weak_bg_fill = p.inactive;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.ink);
        v.widgets.hovered.bg_fill = p.hovered;
        v.widgets.hovered.weak_bg_fill = p.hovered;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.widgets.hovered.fg_stroke = Stroke::new(1.5, p.ink);
        v.widgets.active.bg_fill = p.active;
        v.widgets.active.weak_bg_fill = p.active;
        v.widgets.active.bg_stroke = Stroke::NONE;
        v.widgets.active.fg_stroke = Stroke::new(1.5, p.ink);
        v.widgets.open.weak_bg_fill = p.hovered;
        v.widgets.open.bg_stroke = Stroke::NONE;
        v.widgets.open.fg_stroke = Stroke::new(1.0, p.ink);

        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 8.0);
        s.button_padding = vec2(14.0, 8.0);
        s.interact_size = vec2(40.0, CONTROL_H);
        s.icon_width = 18.0;
        s.icon_width_inner = 10.0;
        s.slider_width = 180.0;
        s.combo_height = 320.0;
        s.menu_margin = egui::Margin::same(12);
        s.window_margin = egui::Margin::same(20);
        s.scroll = egui::style::ScrollStyle::floating();
    });
}

/// Titelleiste an Hell/Dunkel anpassen (Windows färbt sie sonst immer hell).
pub(crate) fn sync_title_bar(ctx: &egui::Context, last: &mut Option<egui::Theme>) {
    let now = ctx.theme();
    if *last != Some(now) {
        *last = Some(now);
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match now {
            egui::Theme::Dark => egui::SystemTheme::Dark,
            egui::Theme::Light => egui::SystemTheme::Light,
        }));
    }
}

/// Gezeichnete Symbole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Icon {
    Undo,
    Redo,
    Fountain(Color32),
    Ballpoint(Color32),
    Pencil(Color32),
    Highlighter(Color32),
    Eraser,
    Lasso,
    More,
    Sidebar,
    Search,
    Library,
    Plus,
    Close,
    Page,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Trash,
    Crop,
    Text,
    Ruler,
    Laser,
    Present,
    ChevronLeft,
    ChevronRight,
    Sticker,
    StickerAdd,
    Focus,
    Tape,
    /// Bildschirmausschnitt (gestrichelter Rahmen mit Ecke).
    Snip,
    /// PDF-Text auswählen und markieren (Zeilen, eine markiert, Textcursor).
    PdfText,
}

/// Symbol-Knopf mit Hover-/Auswahl-Hintergrund.
pub(crate) fn icon_button(ui: &mut egui::Ui, icon: Icon, selected: bool) -> egui::Response {
    icon_button_sized(ui, icon, selected, ICON_BUTTON)
}

pub(crate) fn icon_button_sized(
    ui: &mut egui::Ui,
    icon: Icon,
    selected: bool,
    size: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let enabled = ui.is_enabled();
    let p = pal(ui);
    let ctx = ui.ctx().clone();
    let t_anim = anim_time(&ctx);
    // Sanfte Übergänge: Hover blendet ein, die Auswahl wächst aus der Mitte.
    let sel = ctx.animate_bool_with_time(resp.id.with("sel"), selected, t_anim);
    let hov = ctx.animate_bool_with_time(
        resp.id.with("hov"),
        resp.hovered() && enabled && !selected,
        t_anim * 0.6,
    );
    let painter = ui.painter();
    let radius = f32::from(RADIUS_M).min(size * 0.35);
    if hov > 0.0 {
        painter.rect_filled(rect, radius, p.hover_tint.gamma_multiply(hov));
    }
    if sel > 0.0 {
        let grow = (1.0 - sel) * size * 0.12;
        painter.rect_filled(
            rect.shrink(grow),
            radius,
            accent_soft(p.dark).gamma_multiply(sel),
        );
    }
    let color = if !enabled {
        p.disabled
    } else {
        lerp_color(p.ink, accent(), sel)
    };
    paint(painter, rect.shrink(size * 0.2), icon, color);
    resp
}

/// Lineare Mischung zweier Farben (`t` = 0 → `a`, 1 → `b`).
pub(crate) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

fn line(painter: &egui::Painter, pts: &[Pos2], stroke: Stroke) {
    painter.add(Shape::line(pts.to_vec(), stroke));
}

fn arc(c: Pos2, r: f32, from: f32, to: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let t = from + (to - from) * i as f32 / n as f32;
            c + vec2(t.cos(), t.sin()) * r
        })
        .collect()
}

/// Senkrechter Stift: Körper, Spitze in `tip`-Farbe.
fn pen_shape(painter: &egui::Painter, r: Rect, body: Color32, tip: Color32, kind: u8) {
    let w = r.width();
    let cx = r.center().x;
    let s = Stroke::new(ICON_STROKE, body);
    let half = if kind == 3 { w * 0.2 } else { w * 0.14 };
    let body_top = r.top() + r.height() * 0.38;
    let body_rect = Rect::from_min_max(pos2(cx - half, body_top), pos2(cx + half, r.bottom()));
    painter.rect_stroke(body_rect, w * 0.05, s, egui::StrokeKind::Middle);
    let tip_top = r.top() + r.height() * 0.02;
    match kind {
        // Füller: Feder mit Schlitz.
        0 => {
            let pts = vec![
                pos2(cx - half, body_top),
                pos2(cx, tip_top),
                pos2(cx + half, body_top),
            ];
            painter.add(Shape::convex_polygon(pts, tip, s));
            line(
                painter,
                &[pos2(cx, tip_top + w * 0.12), pos2(cx, body_top - w * 0.05)],
                Stroke::new(w * 0.05, Color32::WHITE),
            );
        }
        // Kugelschreiber: schlanke Spitze.
        1 => {
            let pts = vec![
                pos2(cx - half, body_top),
                pos2(cx - w * 0.03, tip_top + w * 0.06),
                pos2(cx + w * 0.03, tip_top + w * 0.06),
                pos2(cx + half, body_top),
            ];
            painter.add(Shape::convex_polygon(pts, Color32::TRANSPARENT, s));
            painter.circle_filled(pos2(cx, tip_top + w * 0.08), w * 0.07, tip);
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(cx - half, body_top + w * 0.08),
                    pos2(cx + half, body_top + w * 0.22),
                ),
                0.0,
                tip,
            );
        }
        // Bleistift: Holz und Mine.
        2 => {
            let wood = vec![
                pos2(cx - half, body_top),
                pos2(cx, tip_top),
                pos2(cx + half, body_top),
            ];
            painter.add(Shape::convex_polygon(
                wood,
                Color32::from_rgb(0xF0, 0xD5, 0xA8),
                s,
            ));
            let lead = vec![
                pos2(cx - w * 0.06, tip_top + w * 0.14),
                pos2(cx, tip_top),
                pos2(cx + w * 0.06, tip_top + w * 0.14),
            ];
            painter.add(Shape::convex_polygon(lead, tip, Stroke::NONE));
        }
        // Textmarker: breite, schräge Spitze.
        _ => {
            let pts = vec![
                pos2(cx - half, body_top),
                pos2(cx - half * 0.7, tip_top + w * 0.12),
                pos2(cx + half * 0.7, tip_top),
                pos2(cx + half, body_top),
            ];
            painter.add(Shape::convex_polygon(pts, tip, s));
        }
    }
}

pub(crate) fn paint(painter: &egui::Painter, r: Rect, icon: Icon, color: Color32) {
    let w = r.width();
    let s = Stroke::new(ICON_STROKE, color);
    let c = r.center();
    match icon {
        Icon::Undo | Icon::Redo => {
            let flip = if icon == Icon::Redo { -1.0 } else { 1.0 };
            let center = pos2(c.x, c.y + w * 0.08);
            let rad = w * 0.32;
            let mut pts = arc(center, rad, -std::f32::consts::PI, 0.4, 16);
            for p in &mut pts {
                p.x = c.x + (p.x - c.x) * flip;
            }
            line(painter, &pts, s);
            let tip = pts[0];
            let a = w * 0.18;
            line(
                painter,
                &[
                    pos2(tip.x - a * 0.9 * flip, tip.y - a * 0.5),
                    tip,
                    pos2(tip.x + a * 0.6 * flip, tip.y - a * 0.9),
                ],
                s,
            );
        }
        Icon::Fountain(t) => pen_shape(painter, r, color, t, 0),
        Icon::Ballpoint(t) => pen_shape(painter, r, color, t, 1),
        Icon::Pencil(t) => pen_shape(painter, r, color, t, 2),
        Icon::Highlighter(t) => pen_shape(painter, r, color, t, 3),
        Icon::Eraser => {
            let body = Rect::from_center_size(c, vec2(w * 0.5, w * 0.9));
            painter.rect_stroke(body, w * 0.1, s, egui::StrokeKind::Middle);
            let top = Rect::from_min_max(body.min, pos2(body.max.x, body.min.y + w * 0.32));
            painter.rect_filled(top, w * 0.1, Color32::from_rgb(0xF2, 0x8B, 0x9B));
            painter.rect_stroke(top, w * 0.1, s, egui::StrokeKind::Middle);
        }
        Icon::Lasso => {
            let center = c - vec2(0.0, w * 0.08);
            let mut pts = arc(center, w * 0.36, 0.0, std::f32::consts::TAU, 24);
            for p in &mut pts {
                p.y = center.y + (p.y - center.y) * 0.62;
            }
            painter.extend(Shape::dashed_line(&pts, s, w * 0.12, w * 0.08));
            let a = pos2(c.x - w * 0.12, center.y + w * 0.22);
            line(
                painter,
                &[
                    a,
                    pos2(a.x - w * 0.06, a.y + w * 0.16),
                    pos2(a.x + w * 0.04, a.y + w * 0.3),
                ],
                s,
            );
        }
        Icon::Copy | Icon::Duplicate => {
            let back =
                Rect::from_center_size(c + vec2(-w * 0.1, -w * 0.1), vec2(w * 0.5, w * 0.58));
            let front = back.translate(vec2(w * 0.2, w * 0.2));
            painter.rect_stroke(back, w * 0.07, s, egui::StrokeKind::Middle);
            // Helle Symbolfarbe = dunkles Schema (Fläche passend füllen).
            let fill = if color.r() > 0x80 && color != accent() {
                DARK.bar
            } else {
                LIGHT.bar
            };
            painter.rect_filled(front, w * 0.07, fill);
            painter.rect_stroke(front, w * 0.07, s, egui::StrokeKind::Middle);
            if icon == Icon::Duplicate {
                let m = front.center();
                let a = w * 0.12;
                line(painter, &[m - vec2(a, 0.0), m + vec2(a, 0.0)], s);
                line(painter, &[m - vec2(0.0, a), m + vec2(0.0, a)], s);
            }
        }
        Icon::Cut => {
            let r = w * 0.11;
            let l = c + vec2(-w * 0.17, w * 0.24);
            let rr = c + vec2(w * 0.17, w * 0.24);
            painter.circle_stroke(l, r, s);
            painter.circle_stroke(rr, r, s);
            line(
                painter,
                &[l + vec2(r * 0.6, -r * 0.8), c + vec2(w * 0.16, -w * 0.36)],
                s,
            );
            line(
                painter,
                &[
                    rr + vec2(-r * 0.6, -r * 0.8),
                    c + vec2(-w * 0.16, -w * 0.36),
                ],
                s,
            );
        }
        Icon::Paste => {
            let b = Rect::from_center_size(c + vec2(0.0, w * 0.04), vec2(w * 0.6, w * 0.72));
            painter.rect_stroke(b, w * 0.08, s, egui::StrokeKind::Middle);
            let clip = Rect::from_center_size(pos2(c.x, b.top()), vec2(w * 0.3, w * 0.14));
            painter.rect_filled(clip, w * 0.04, color);
            for k in [0.0, 0.14] {
                let y = c.y + w * (0.04 + k);
                line(
                    painter,
                    &[pos2(c.x - w * 0.16, y), pos2(c.x + w * 0.16, y)],
                    s,
                );
            }
        }
        Icon::Trash => {
            let top = c.y - w * 0.24;
            line(
                painter,
                &[pos2(c.x - w * 0.32, top), pos2(c.x + w * 0.32, top)],
                s,
            );
            line(
                painter,
                &[
                    pos2(c.x - w * 0.1, top),
                    pos2(c.x - w * 0.1, top - w * 0.09),
                    pos2(c.x + w * 0.1, top - w * 0.09),
                    pos2(c.x + w * 0.1, top),
                ],
                s,
            );
            line(
                painter,
                &[
                    pos2(c.x - w * 0.24, top),
                    pos2(c.x - w * 0.19, c.y + w * 0.36),
                    pos2(c.x + w * 0.19, c.y + w * 0.36),
                    pos2(c.x + w * 0.24, top),
                ],
                s,
            );
        }
        Icon::PdfText => {
            let x0 = c.x - w * 0.34;
            let x1 = c.x + w * 0.14;
            for (i, dy) in [-0.22_f32, 0.0, 0.22].into_iter().enumerate() {
                let y = c.y + w * dy;
                if i == 1 {
                    painter.rect_filled(
                        Rect::from_min_max(
                            pos2(x0 - w * 0.04, y - w * 0.09),
                            pos2(x1 + w * 0.04, y + w * 0.09),
                        ),
                        1.0,
                        color.gamma_multiply(0.3),
                    );
                }
                let end = if i == 2 { c.x - w * 0.06 } else { x1 };
                line(painter, &[pos2(x0, y), pos2(end, y)], s);
            }
            let bx = c.x + w * 0.3;
            let (t, b) = (c.y - w * 0.3, c.y + w * 0.3);
            line(painter, &[pos2(bx, t), pos2(bx, b)], s);
            line(
                painter,
                &[pos2(bx - w * 0.08, t), pos2(bx + w * 0.08, t)],
                s,
            );
            line(
                painter,
                &[pos2(bx - w * 0.08, b), pos2(bx + w * 0.08, b)],
                s,
            );
        }
        Icon::Snip => {
            // Gestrichelter Rahmen: Bereich des Bildschirms aufziehen.
            let r = Rect::from_center_size(c, vec2(w * 0.66, w * 0.54));
            let dash = w * 0.11;
            let edges = [
                (r.left_top(), r.right_top()),
                (r.right_top(), r.right_bottom()),
                (r.right_bottom(), r.left_bottom()),
                (r.left_bottom(), r.left_top()),
            ];
            for (a, b) in edges {
                let len = a.distance(b);
                let dir = (b - a) / len.max(0.001);
                let mut t = 0.0;
                while t < len {
                    let e = (t + dash).min(len);
                    line(painter, &[a + dir * t, a + dir * e], s);
                    t += dash * 1.8;
                }
            }
            painter.circle_filled(r.right_bottom(), w * 0.09, color);
        }
        Icon::Crop => {
            let a = w * 0.3;
            line(
                painter,
                &[
                    pos2(c.x - a, c.y - a - w * 0.12),
                    pos2(c.x - a, c.y + a),
                    pos2(c.x + a + w * 0.12, c.y + a),
                ],
                s,
            );
            line(
                painter,
                &[
                    pos2(c.x - a - w * 0.12, c.y - a),
                    pos2(c.x + a, c.y - a),
                    pos2(c.x + a, c.y + a + w * 0.12),
                ],
                s,
            );
        }
        Icon::Ruler => {
            let rr = Rect::from_center_size(c, vec2(w * 0.86, w * 0.34));
            let rot = egui::emath::Rot2::from_angle(-0.6);
            let corners = [
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                rr.left_bottom(),
            ]
            .map(|p| c + rot * (p - c));
            let mut ring = corners.to_vec();
            ring.push(corners[0]);
            line(painter, &ring, s);
            for k in 1..6 {
                let t = k as f32 / 6.0;
                let a = corners[0] + (corners[1] - corners[0]) * t;
                let len = if k % 3 == 0 { 0.5 } else { 0.3 };
                let b = a + (corners[3] - corners[0]) * len;
                line(painter, &[a, b], Stroke::new(s.width * 0.8, color));
            }
        }
        Icon::Tape => {
            // Schräges Klebeband mit Streifen.
            let rr = Rect::from_center_size(c, vec2(w * 0.9, w * 0.36));
            let rot = egui::emath::Rot2::from_angle(-0.5);
            let corners = [
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                rr.left_bottom(),
            ]
            .map(|p| c + rot * (p - c));
            painter.add(egui::Shape::convex_polygon(
                corners.to_vec(),
                color.gamma_multiply(0.18),
                Stroke::NONE,
            ));
            let mut ring = corners.to_vec();
            ring.push(corners[0]);
            line(painter, &ring, s);
            for k in 1..4 {
                let t = k as f32 / 4.0;
                let a = corners[0] + (corners[1] - corners[0]) * (t - 0.08);
                let b = corners[3] + (corners[2] - corners[3]) * (t + 0.08);
                line(painter, &[a, b], Stroke::new(s.width * 0.8, color));
            }
        }
        Icon::Laser => {
            // Schräger Stift, dessen Spitze rot leuchtet.
            let tip = c + vec2(-w * 0.28, w * 0.28);
            let end = c + vec2(w * 0.3, -w * 0.3);
            line(
                painter,
                &[tip + vec2(w * 0.1, -w * 0.1), end],
                Stroke::new(w * 0.17, color),
            );
            let red = Color32::from_rgb(0xFF, 0x2D, 0x2D);
            painter.circle_filled(tip, w * 0.2, red.gamma_multiply(0.25));
            painter.circle_filled(tip, w * 0.11, red);
        }
        Icon::Present => {
            // Bildschirm mit Wiedergabe-Dreieck.
            let r = Rect::from_center_size(c - vec2(0.0, w * 0.06), vec2(w * 0.9, w * 0.62));
            painter.rect_stroke(r, w * 0.06, s, egui::StrokeKind::Middle);
            line(
                painter,
                &[pos2(c.x, r.bottom()), pos2(c.x, r.bottom() + w * 0.14)],
                s,
            );
            line(
                painter,
                &[
                    pos2(c.x - w * 0.2, r.bottom() + w * 0.16),
                    pos2(c.x + w * 0.2, r.bottom() + w * 0.16),
                ],
                s,
            );
            let k = r.center();
            painter.add(Shape::convex_polygon(
                vec![
                    k + vec2(-w * 0.1, -w * 0.14),
                    k + vec2(w * 0.15, 0.0),
                    k + vec2(-w * 0.1, w * 0.14),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Sticker | Icon::StickerAdd => {
            // Fünfzackiger Stern.
            let outer = w * 0.42;
            let inner = outer * 0.45;
            let pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    let r = if i % 2 == 0 { outer } else { inner };
                    c + vec2(a.cos(), a.sin()) * r + vec2(0.0, w * 0.03)
                })
                .collect();
            line(painter, &pts, Stroke::new(s.width, color));
            if icon == Icon::StickerAdd {
                let p = c + vec2(w * 0.36, w * 0.34);
                painter.circle_filled(p, w * 0.17, color);
                let a = w * 0.09;
                let white = Stroke::new(w * 0.05, Color32::WHITE);
                line(painter, &[p - vec2(a, 0.0), p + vec2(a, 0.0)], white);
                line(painter, &[p - vec2(0.0, a), p + vec2(0.0, a)], white);
            }
        }
        Icon::Focus => {
            // Vier nach innen zeigende Ecken.
            let a = w * 0.36;
            let k = w * 0.16;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = c + vec2(sx * a, sy * a);
                line(
                    painter,
                    &[
                        corner - vec2(0.0, sy * k),
                        corner,
                        corner - vec2(sx * k, 0.0),
                    ],
                    s,
                );
            }
            painter.circle_stroke(c, w * 0.1, s);
        }
        Icon::ChevronLeft | Icon::ChevronRight => {
            let d = if matches!(icon, Icon::ChevronLeft) {
                -1.0
            } else {
                1.0
            };
            line(
                painter,
                &[
                    c + vec2(-d * w * 0.12, -w * 0.28),
                    c + vec2(d * w * 0.16, 0.0),
                    c + vec2(-d * w * 0.12, w * 0.28),
                ],
                s,
            );
        }
        Icon::Text => {
            let a = w * 0.3;
            let top = c.y - w * 0.3;
            line(
                painter,
                &[
                    pos2(c.x - a, top + w * 0.08),
                    pos2(c.x - a, top),
                    pos2(c.x + a, top),
                    pos2(c.x + a, top + w * 0.08),
                ],
                s,
            );
            line(
                painter,
                &[pos2(c.x, top), pos2(c.x, c.y + w * 0.32)],
                Stroke::new(s.width * 1.2, color),
            );
            line(
                painter,
                &[
                    pos2(c.x - w * 0.1, c.y + w * 0.32),
                    pos2(c.x + w * 0.1, c.y + w * 0.32),
                ],
                s,
            );
        }
        Icon::More => {
            for dx in [-0.3, 0.0, 0.3] {
                painter.circle_filled(c + vec2(w * dx, 0.0), w * 0.075, color);
            }
        }
        Icon::Sidebar => {
            let b = Rect::from_center_size(c, vec2(w * 0.9, w * 0.75));
            painter.rect_stroke(b, w * 0.1, s, egui::StrokeKind::Middle);
            line(
                painter,
                &[
                    pos2(b.left() + w * 0.3, b.top()),
                    pos2(b.left() + w * 0.3, b.bottom()),
                ],
                s,
            );
        }
        Icon::Search => {
            let cc = c - vec2(w * 0.08, w * 0.08);
            painter.circle_stroke(cc, w * 0.28, s);
            line(
                painter,
                &[cc + vec2(w * 0.2, w * 0.2), cc + vec2(w * 0.45, w * 0.45)],
                Stroke::new(s.width * 1.3, color),
            );
        }
        Icon::Library => {
            let g = w * 0.36;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let rr = Rect::from_center_size(c + vec2(dx, dy) * g * 0.62, Vec2::splat(g));
                painter.rect_stroke(rr, w * 0.07, s, egui::StrokeKind::Middle);
            }
        }
        Icon::Plus => {
            let a = w * 0.36;
            line(painter, &[c - vec2(a, 0.0), c + vec2(a, 0.0)], s);
            line(painter, &[c - vec2(0.0, a), c + vec2(0.0, a)], s);
        }
        Icon::Close => {
            let a = w * 0.28;
            line(painter, &[c - vec2(a, a), c + vec2(a, a)], s);
            line(painter, &[c + vec2(-a, a), c + vec2(a, -a)], s);
        }
        Icon::Page => {
            let b = Rect::from_center_size(c, vec2(w * 0.66, w * 0.86));
            painter.rect_stroke(b, w * 0.06, s, egui::StrokeKind::Middle);
            for k in 1..4 {
                let y = b.top() + b.height() * k as f32 / 4.0;
                line(
                    painter,
                    &[pos2(b.left() + w * 0.12, y), pos2(b.right() - w * 0.12, y)],
                    Stroke::new(s.width * 0.7, color),
                );
            }
        }
    }
}

/// Runder Farbpunkt; ausgewählt mit Ring.
pub(crate) fn color_dot(
    ui: &mut egui::Ui,
    c: Color32,
    selected: bool,
    size: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let painter = ui.painter();
    let r = size * 0.32;
    if selected {
        painter.circle_stroke(rect.center(), r + 3.5, Stroke::new(2.0, accent()));
    } else if resp.hovered() {
        painter.circle_stroke(rect.center(), r + 3.0, Stroke::new(1.0, pal(ui).line));
    }
    painter.circle_filled(rect.center(), r, Color32::WHITE);
    painter.circle_filled(rect.center(), r, c);
    painter.circle_stroke(
        rect.center(),
        r,
        Stroke::new(1.0, pal(ui).muted.gamma_multiply(0.6)),
    );
    resp
}

/// Dünne senkrechte Trennlinie.
pub(crate) fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
    ui.painter().line_segment(
        [rect.center_top(), rect.center_bottom()],
        Stroke::new(1.0, pal(ui).line),
    );
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|x| x == "rs") {
                out.push(path);
            }
        }
    }

    /// Nicht-ASCII-Zeichen aus Textkonstanten einer Quelldatei (mit Zeilennummer).
    /// Kommentare und einzelne Zeichen (`'→'`) zählen nicht.
    fn text_chars(source: &str) -> Vec<(usize, char)> {
        let mut found = Vec::new();
        let mut in_text = false;
        for (nr, line) in source.lines().enumerate() {
            let mut chars = line.chars().peekable();
            let mut last = ' ';
            while let Some(c) = chars.next() {
                match c {
                    '\\' if in_text => {
                        chars.next();
                    }
                    '"' if last != '\'' || in_text => in_text = !in_text,
                    '/' if !in_text && chars.peek() == Some(&'/') => break,
                    c if in_text && !c.is_ascii() => found.push((nr + 1, c)),
                    _ => {}
                }
                last = c;
            }
        }
        found
    }

    #[test]
    fn text_scanner_skips_comments_and_single_characters() {
        let src = "let a = \"x → y\"; // Pfeil ↑\nmatch c { '\"' => \"✔\", '√' => 1 }\n/// ß";
        assert_eq!(text_chars(src), [(1, '→'), (2, '✔')]);
    }

    #[test]
    fn numbers_accept_comma_and_point() {
        assert_eq!(super::parse_number(" 2,5 "), Some(2.5));
        assert_eq!(super::parse_number("−0.75"), Some(-0.75));
        assert_eq!(super::parse_number("zwei"), None);
        assert_eq!(super::parse_number("inf"), None);
        assert_eq!(super::decimal(2.25, 1), "2,2");
    }

    /// Jedes Zeichen der Oberfläche muss in den Schriften vorkommen, sonst
    /// steht dort ein leeres Kästchen.
    #[test]
    fn fonts_cover_every_character_of_the_ui() {
        let ctx = egui::Context::default();
        super::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let mut files = Vec::new();
        for dir in [
            "src",
            "../ink-core/src",
            "../ink-pdf/src",
            "../ink-format/src",
        ] {
            rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir), &mut files);
        }
        assert!(files.len() > 50, "Quelldateien nicht gefunden");
        let font = egui::FontId::proportional(14.0);
        let mut missing = Vec::new();
        for file in &files {
            let source = std::fs::read_to_string(file).unwrap_or_default();
            for (line, c) in text_chars(&source) {
                if !ctx.fonts_mut(|f| f.has_glyph(&font, c)) {
                    missing.push(format!("{c} {}:{line}", file.display()));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "Zeichen fehlen:\n{}",
            missing.join("\n")
        );
    }
}

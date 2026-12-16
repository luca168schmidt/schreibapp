//! Aussehen: helles, ruhiges Farbschema und gezeichnete Symbole.
//!
//! Die Symbole werden als Vektorformen gezeichnet (keine Schrift-Glyphen,
//! die in der Standardschrift teils fehlen) und bleiben bei jeder
//! Bildschirmskalierung scharf.

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

/// Akzentfarbe (Auswahl, aktive Werkzeuge).
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x6F, 0xED);

/// Farben der Oberfläche (die Seiten selbst behalten ihre Papierfarbe).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Palette {
    /// Hintergrund der Leisten.
    pub bar: Color32,
    /// Tab-Leiste (etwas abgesetzt von der Werkzeugleiste).
    pub tab_bar: Color32,
    /// Aktiver Tab.
    pub tab_active: Color32,
    /// Fläche hinter den Seiten.
    pub desk: Color32,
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
    bar: Color32::from_rgb(0xF7, 0xF7, 0xF9),
    tab_bar: Color32::from_rgb(0xEC, 0xEC, 0xF0),
    tab_active: Color32::WHITE,
    desk: Color32::from_rgb(0xE4, 0xE5, 0xEA),
    ink: Color32::from_rgb(0x2B, 0x2D, 0x33),
    muted: Color32::from_rgb(0x6B, 0x6F, 0x7A),
    line: Color32::from_rgb(0xDD, 0xDE, 0xE3),
    window: Color32::WHITE,
    field: Color32::from_rgb(0xF1, 0xF2, 0xF5),
    faint: Color32::from_rgb(0xF0, 0xF1, 0xF4),
    inactive: Color32::from_rgb(0xEC, 0xED, 0xF1),
    hovered: Color32::from_rgb(0xE2, 0xE4, 0xEA),
    active: Color32::from_rgb(0xD6, 0xD9, 0xE1),
    hover_tint: Color32::from_black_alpha(14),
    disabled: Color32::from_gray(185),
    shadow: Color32::from_black_alpha(28),
};

pub(crate) const DARK: Palette = Palette {
    bar: Color32::from_rgb(0x24, 0x26, 0x2B),
    tab_bar: Color32::from_rgb(0x1B, 0x1C, 0x20),
    tab_active: Color32::from_rgb(0x33, 0x36, 0x3D),
    desk: Color32::from_rgb(0x16, 0x17, 0x1A),
    ink: Color32::from_rgb(0xE6, 0xE7, 0xEB),
    muted: Color32::from_rgb(0x9A, 0x9E, 0xA8),
    line: Color32::from_rgb(0x3A, 0x3D, 0x45),
    window: Color32::from_rgb(0x2A, 0x2C, 0x32),
    field: Color32::from_rgb(0x1E, 0x20, 0x24),
    faint: Color32::from_rgb(0x30, 0x32, 0x38),
    inactive: Color32::from_rgb(0x37, 0x3A, 0x41),
    hovered: Color32::from_rgb(0x42, 0x45, 0x4E),
    active: Color32::from_rgb(0x4E, 0x52, 0x5C),
    hover_tint: Color32::from_rgba_premultiplied(18, 18, 18, 18),
    disabled: Color32::from_gray(95),
    shadow: Color32::from_black_alpha(90),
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

/// Größe der Symbol-Knöpfe (gut mit Stift und Finger zu treffen).
pub(crate) const ICON_BUTTON: f32 = 34.0;

/// Erscheinungsbild setzen (System folgt der Windows-Einstellung).
pub(crate) fn set_appearance(ctx: &egui::Context, a: crate::settings::Appearance) {
    use crate::settings::Appearance;
    ctx.set_theme(match a {
        Appearance::System => egui::ThemePreference::System,
        Appearance::Light => egui::ThemePreference::Light,
        Appearance::Dark => egui::ThemePreference::Dark,
    });
}

pub(crate) fn apply(ctx: &egui::Context, appearance: crate::settings::Appearance) {
    style(ctx, egui::Theme::Light, &LIGHT);
    style(ctx, egui::Theme::Dark, &DARK);
    set_appearance(ctx, appearance);
}

fn style(ctx: &egui::Context, theme: egui::Theme, p: &'static Palette) {
    ctx.style_mut_of(theme, |style| {
        let v = &mut style.visuals;
        v.panel_fill = p.bar;
        v.window_fill = p.window;
        v.extreme_bg_color = p.field;
        v.faint_bg_color = p.faint;
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 24,
            spread: 0,
            color: p.shadow,
        };
        v.popup_shadow = v.window_shadow;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.25);
        v.selection.stroke = Stroke::new(1.5, ACCENT);
        v.hyperlink_color = ACCENT;
        v.override_text_color = Some(p.ink);
        let r = CornerRadius::same(8);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = r;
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
        v.widgets.open.fg_stroke = Stroke::new(1.0, p.ink);

        let s = &mut style.spacing;
        s.item_spacing = vec2(6.0, 6.0);
        s.button_padding = vec2(10.0, 5.0);
        s.interact_size.y = 28.0;
        s.slider_width = 160.0;
        s.menu_margin = egui::Margin::same(10);
        s.window_margin = egui::Margin::same(14);
    });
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
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, ACCENT.gamma_multiply(0.16));
    } else if resp.hovered() && enabled {
        painter.rect_filled(rect, 8.0, pal(ui).hover_tint);
    }
    let color = if !enabled {
        pal(ui).disabled
    } else if selected {
        ACCENT
    } else {
        pal(ui).ink
    };
    paint(painter, rect.shrink(size * 0.2), icon, color);
    resp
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
    let s = Stroke::new(w * 0.07, body);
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
    let s = Stroke::new((w * 0.08).max(1.4), color);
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
            let fill = if color.r() > 0x80 && color != ACCENT {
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
        painter.circle_stroke(rect.center(), r + 3.5, Stroke::new(2.0, ACCENT));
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

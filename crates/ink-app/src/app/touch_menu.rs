//! Kontextmenü bei langem Fingerdruck und der wachsende Ring beim Halten.
//!
//! Oben eine Symbolzeile mit den wichtigsten Aktionen, darunter Zeilen, der
//! Rest unter „Mehr“ (Anordnung und Einstellungen in [`crate::touch_actions`]).
//! Auf einer Auswahl (oder einem einzelnen Element, das dabei ausgewählt
//! wird): Kopieren … Link. Auf leerer Fläche: Einfügen, Bild, Textfeld,
//! Haftnotiz, Form, Tabelle, Formel, Koordinatensystem, alles auswählen und
//! unter „Seite“ die Seitenaktionen. Das Menü bleibt immer im Bildschirm.

use super::SchreibApp;
use super::touch::{TouchTarget, touch_hits_selection};
use crate::canvas::PageSlot;
use crate::pages_ui::PageAction;
use crate::settings::Tool;
use crate::theme::{self, Icon};
use crate::touch_actions::{self, MenuContext, MenuItem};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use ink_core::document::PageMark;
use ink_core::paper::{PaperKind, PaperTemplate};
use ink_core::shapes::Shape;
use ink_core::{Item, Point, Rgba, StrokePoint};

/// Einblenden des Menüs (s).
const MENU_FADE_SECS: f64 = 0.2;
/// Breite des Menüs.
const MENU_W: f32 = 304.0;
/// Beginn des Textes in einer Zeile (hinter dem Symbol).
const ROW_TEXT_X: f32 = 46.0;
/// Schriftgröße der Zeilen.
const ROW_FONT: f32 = 15.0;
/// Höhe einer Menüzeile (gut mit dem Finger zu treffen).
const ROW_H: f32 = 44.0;
/// Abstand des Menüs zur Druckstelle (nicht unter dem Finger).
const MENU_GAP: f32 = 28.0;
/// Mindestabstand des Menüs zum Bildschirmrand.
const SCREEN_MARGIN: f32 = 8.0;
/// Innenabstand des Menürahmens.
const MENU_PAD: i8 = 8;
/// Haltering: Radius am Anfang und am Ende.
const RING_R0: f32 = 14.0;
const RING_R1: f32 = 30.0;
/// Halbe Größe einer eingefügten Form (Punkt, ≈ 3 cm breit).
const SHAPE_HALF: f32 = 42.0;

/// Was das Menü anbietet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MenuKind {
    /// Auswahl (auch ein gerade per Druck ausgewähltes Element).
    Selection,
    /// Leere Fläche; `at`: Druckstelle auf dem Bildschirm.
    Empty { at: Pos2 },
}

/// Untermenüs (ersetzen den Inhalt, „Zurück“ führt zur Liste).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sub {
    Shapes,
    Colors,
    Width,
    Opacity,
    Marks,
    Templates,
    Paper,
    OtherDoc,
    Bookmark,
    Link,
    Stamps,
}

/// Was das Menü gerade zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    List { ctx: MenuContext, more: bool },
    Sub(Sub),
}

/// Offenes Fingermenü.
#[derive(Debug, Clone)]
pub(super) struct TouchMenu {
    pub(super) kind: MenuKind,
    /// Druckstelle (Bildschirm).
    at: Pos2,
    /// Öffnungszeit (egui-Zeit) für das Einblenden.
    opened: f64,
    /// Fläche im letzten Frame (Klicks daneben schließen, Position klemmen).
    rect: Option<Rect>,
    view: View,
    /// Seite unter der Druckstelle und der Punkt darauf.
    page: Option<(usize, Point)>,
    /// Texteingabe (Lesezeichen, Link).
    input: String,
}

/// Form zum Einfügen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShapeKind {
    Rect,
    Circle,
    Triangle,
    Line,
    Arrow,
}

impl ShapeKind {
    const ALL: [Self; 5] = [
        Self::Rect,
        Self::Circle,
        Self::Triangle,
        Self::Line,
        Self::Arrow,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Rect => "Rechteck",
            Self::Circle => "Kreis",
            Self::Triangle => "Dreieck",
            Self::Line => "Linie",
            Self::Arrow => "Pfeil",
        }
    }

    /// Form um den Nullpunkt.
    fn shape(self) -> Shape {
        let h = SHAPE_HALF;
        match self {
            Self::Rect => Shape::Polygon {
                corners: vec![
                    Point::new(-h, -h * 0.7),
                    Point::new(h, -h * 0.7),
                    Point::new(h, h * 0.7),
                    Point::new(-h, h * 0.7),
                ],
            },
            Self::Circle => Shape::Ellipse {
                center: Point::ZERO,
                rx: h * 0.8,
                ry: h * 0.8,
                angle: 0.0,
            },
            Self::Triangle => Shape::Polygon {
                corners: vec![
                    Point::new(0.0, -h * 0.8),
                    Point::new(h, h * 0.7),
                    Point::new(-h, h * 0.7),
                ],
            },
            Self::Line => Shape::Line {
                a: Point::new(-h, 0.0),
                b: Point::new(h, 0.0),
            },
            Self::Arrow => Shape::Arrow {
                a: Point::new(-h, 0.0),
                b: Point::new(h, 0.0),
                head: 12.0,
            },
        }
    }
}

/// Was im Menü angetippt wurde.
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    Run(MenuItem),
    View(View),
    Color(Rgba),
    Width(f32),
    Opacity(u8),
    Shape(ShapeKind),
    Mark(PageMark),
    Template(PaperKind),
    Paper(Rgba),
    ToTab { tab: usize, moving: bool },
    Bookmark(String),
    SetLink(Option<String>),
    OpenLink(String),
    Stamp(super::stamps::StampChoice),
}

/// Links deuten: Logik in `ink_core::link` (auch vom PDF-Export genutzt).
pub(super) use ink_core::link::{LinkTarget, parse as parse_link};

/// Welches Menü ein langer Druck öffnet (reine Entscheidung, testbar).
/// `on_selection`: Druck auf der bestehenden Auswahl; `on_item`: ein Element
/// liegt unter dem Finger; `on_page`: überhaupt auf einer Seite.
pub(super) fn menu_for_press(
    on_selection: bool,
    on_item: bool,
    on_page: bool,
    at: Pos2,
) -> Option<MenuKind> {
    if on_selection || on_item {
        Some(MenuKind::Selection)
    } else if on_page {
        Some(MenuKind::Empty { at })
    } else {
        None
    }
}

/// Einblend-Fortschritt 0…1 (mit Ausklingen); ohne Animationen sofort 1.
pub(super) fn fade_in(opened: f64, now: f64, animations: bool) -> f32 {
    if !animations {
        return 1.0;
    }
    let t = ((now - opened) / MENU_FADE_SECS).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - t).powi(3)
}

/// Linke obere Ecke des Menüs der Größe `size`: neben der Druckstelle zur
/// Bildmitte hin, etwas nach oben versetzt, und immer ganz in `screen`
/// (an den Rändern verschoben). Reine Logik, testbar.
pub(super) fn menu_origin(at: Pos2, size: Vec2, screen: Rect) -> Pos2 {
    let x = if at.x < screen.center().x {
        at.x + MENU_GAP
    } else {
        at.x - MENU_GAP - size.x
    };
    let y = at.y - MENU_GAP;
    let min = screen.min + Vec2::splat(SCREEN_MARGIN);
    let max = screen.max - size - Vec2::splat(SCREEN_MARGIN);
    pos2(
        x.clamp(min.x, max.x.max(min.x)),
        y.clamp(min.y, max.y.max(min.y)),
    )
}

/// Eine Menüzeile: Symbol (optional) und Text, volle Breite, ≥ 40 px hoch.
fn menu_row(ui: &mut egui::Ui, icon: Option<MenuIcon>, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        painter.rect_filled(rect, theme::RADIUS_M, p.hover_tint);
    }
    let color = if enabled { p.ink } else { p.disabled };
    if let Some(icon) = icon {
        let r =
            Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), Vec2::splat(22.0));
        paint_icon(painter, r, icon, color);
    }
    painter.text(
        pos2(rect.left() + ROW_TEXT_X, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(ROW_FONT),
        color,
    );
    enabled && resp.clicked()
}

/// Symbol der Symbolzeile (44 px, mit Hover-Hintergrund und Tooltip).
fn quick_button(ui: &mut egui::Ui, item: MenuItem, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(ROW_H), Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        painter.rect_filled(rect, theme::RADIUS_M, p.hover_tint);
    }
    let color = if enabled { p.ink } else { p.disabled };
    paint_icon(
        painter,
        Rect::from_center_size(rect.center(), Vec2::splat(24.0)),
        MenuIcon::Item(item),
        color,
    );
    let resp = resp.on_hover_text(label);
    enabled && resp.clicked()
}

/// Zeile „‹ Zurück“ bzw. mit Titel.
fn back_row(ui: &mut egui::Ui, label: &str) -> bool {
    menu_row(ui, Some(MenuIcon::Back), label, true)
}

/// Symbol einer Menüzeile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuIcon {
    Item(MenuItem),
    Back,
    More,
    Page,
    OpenLink,
}

/// Gezeichnete Symbole im Stil von [`theme::paint`] (gleiche Strichstärke).
fn paint_icon(painter: &egui::Painter, r: Rect, icon: MenuIcon, color: Color32) {
    let w = r.width();
    let c = r.center();
    let s = Stroke::new(theme::ICON_STROKE, color);
    let line = |pts: &[Pos2]| {
        painter.add(egui::Shape::line(pts.to_vec(), s));
    };
    let page = |rr: Rect| {
        painter.rect_stroke(rr, w * 0.06, s, egui::StrokeKind::Middle);
    };
    let plus = |at: Pos2, k: f32| {
        line(&[at - vec2(k, 0.0), at + vec2(k, 0.0)]);
        line(&[at - vec2(0.0, k), at + vec2(0.0, k)]);
    };
    let text = |t: &str, size: f32| {
        painter.text(
            c,
            Align2::CENTER_CENTER,
            t,
            egui::FontId::proportional(size),
            color,
        );
    };
    let item = match icon {
        MenuIcon::Back => {
            line(&[
                c + vec2(w * 0.12, -w * 0.28),
                c + vec2(-w * 0.16, 0.0),
                c + vec2(w * 0.12, w * 0.28),
            ]);
            return;
        }
        MenuIcon::More => {
            for dx in [-0.25, 0.0, 0.25] {
                painter.circle_filled(c + vec2(w * dx, 0.0), w * 0.07, color);
            }
            return;
        }
        MenuIcon::Page => {
            theme::paint(painter, r, Icon::Page, color);
            return;
        }
        MenuIcon::OpenLink => MenuItem::Link,
        MenuIcon::Item(i) => i,
    };
    let theme_icon = match item {
        MenuItem::Paste => Some(Icon::Paste),
        MenuItem::Text => Some(Icon::Text),
        MenuItem::Snip => Some(Icon::Snip),
        MenuItem::PageDuplicate | MenuItem::Duplicate => Some(Icon::Duplicate),
        MenuItem::PageDelete | MenuItem::Delete => Some(Icon::Trash),
        MenuItem::Copy => Some(Icon::Copy),
        MenuItem::Cut => Some(Icon::Cut),
        MenuItem::Sticker => Some(Icon::StickerAdd),
        MenuItem::Measure => Some(Icon::Ruler),
        _ => None,
    };
    if let Some(i) = theme_icon {
        theme::paint(painter, r, i, color);
        return;
    }
    let tall = Rect::from_center_size(c, vec2(w * 0.56, w * 0.74));
    match item {
        MenuItem::Image | MenuItem::PageExportImage => {
            let rr = Rect::from_center_size(c, vec2(w * 0.8, w * 0.6));
            painter.rect_stroke(rr, w * 0.06, s, egui::StrokeKind::Middle);
            line(&[
                pos2(rr.left() + w * 0.06, rr.bottom() - w * 0.06),
                pos2(c.x - w * 0.08, c.y - w * 0.02),
                pos2(c.x + w * 0.08, c.y + w * 0.12),
                pos2(c.x + w * 0.2, c.y + w * 0.02),
                pos2(rr.right() - w * 0.06, rr.bottom() - w * 0.06),
            ]);
            painter.circle_stroke(pos2(c.x + w * 0.18, c.y - w * 0.14), w * 0.06, s);
        }
        MenuItem::StickyNote => {
            let rr = Rect::from_center_size(c, Vec2::splat(w * 0.7));
            let k = w * 0.2;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    rr.left_top(),
                    rr.right_top(),
                    pos2(rr.right(), rr.bottom() - k),
                    pos2(rr.right() - k, rr.bottom()),
                    rr.left_bottom(),
                ],
                color.gamma_multiply(0.15),
                s,
            ));
            line(&[
                pos2(rr.right(), rr.bottom() - k),
                pos2(rr.right() - k, rr.bottom() - k),
                pos2(rr.right() - k, rr.bottom()),
            ]);
        }
        MenuItem::Shape => {
            painter.rect_stroke(
                Rect::from_min_size(c - vec2(w * 0.38, w * 0.3), Vec2::splat(w * 0.42)),
                0.0,
                s,
                egui::StrokeKind::Middle,
            );
            painter.circle_stroke(c + vec2(w * 0.12, w * 0.1), w * 0.24, s);
        }
        MenuItem::Callout => {
            let rr = Rect::from_min_size(c + vec2(-w * 0.12, -w * 0.4), vec2(w * 0.5, w * 0.34));
            painter.rect_stroke(rr, w * 0.04, s, egui::StrokeKind::Middle);
            line(&[rr.left_bottom(), c + vec2(-w * 0.36, w * 0.32)]);
            painter.circle_filled(c + vec2(-w * 0.36, w * 0.32), w * 0.05, color);
        }
        MenuItem::Table => {
            let rr = Rect::from_center_size(c, vec2(w * 0.8, w * 0.64));
            painter.rect_stroke(rr, w * 0.04, s, egui::StrokeKind::Middle);
            line(&[pos2(rr.left(), c.y), pos2(rr.right(), c.y)]);
            line(&[
                pos2(rr.left(), rr.top() + rr.height() * 0.25),
                pos2(rr.right(), rr.top() + rr.height() * 0.25),
            ]);
            line(&[pos2(c.x, rr.top()), pos2(c.x, rr.bottom())]);
        }
        MenuItem::Formula => text("√x", w * 0.62),
        MenuItem::PageExportPdf => text("PDF", w * 0.42),
        MenuItem::Coords => {
            let k = w * 0.38;
            line(&[c + vec2(-k, k * 0.6), c + vec2(k, k * 0.6)]);
            line(&[c + vec2(-k * 0.6, k), c + vec2(-k * 0.6, -k)]);
            line(&[
                c + vec2(k - w * 0.1, k * 0.6 - w * 0.08),
                c + vec2(k, k * 0.6),
                c + vec2(k - w * 0.1, k * 0.6 + w * 0.08),
            ]);
            line(&[
                c + vec2(-k * 0.6 - w * 0.08, -k + w * 0.1),
                c + vec2(-k * 0.6, -k),
                c + vec2(-k * 0.6 + w * 0.08, -k + w * 0.1),
            ]);
            line(&[
                c + vec2(-k * 0.5, k * 0.3),
                c + vec2(0.0, -k * 0.1),
                c + vec2(k * 0.7, -k * 0.6),
            ]);
        }
        MenuItem::SelectAll => {
            let rr = Rect::from_center_size(c, Vec2::splat(w * 0.74));
            let pts = vec![
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                rr.left_bottom(),
                rr.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(&pts, s, w * 0.1, w * 0.08));
        }
        MenuItem::PageBefore | MenuItem::PageAfter => {
            let rr = tall.translate(vec2(w * 0.1, 0.0));
            page(rr);
            let y = if item == MenuItem::PageBefore {
                rr.top() + w * 0.12
            } else {
                rr.bottom() - w * 0.12
            };
            plus(pos2(rr.left() - w * 0.14, y), w * 0.12);
        }
        MenuItem::PageRotate => {
            page(Rect::from_center_size(c, vec2(w * 0.4, w * 0.56)));
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = -2.6 + 1.6 * i as f32 / 12.0;
                    c + vec2(a.cos(), a.sin()) * (w * 0.46)
                })
                .collect();
            let tip = pts[pts.len() - 1];
            line(&pts);
            line(&[
                tip + vec2(-w * 0.12, -w * 0.02),
                tip,
                tip + vec2(-w * 0.02, w * 0.12),
            ]);
        }
        MenuItem::PageTemplate => {
            page(tall);
            for k in 1..4 {
                let y = tall.top() + tall.height() * k as f32 / 4.0;
                line(&[
                    pos2(tall.left() + w * 0.08, y),
                    pos2(tall.right() - w * 0.08, y),
                ]);
            }
        }
        MenuItem::PagePaper => {
            painter.rect_filled(tall, w * 0.06, color.gamma_multiply(0.25));
            page(tall);
        }
        MenuItem::PageToOther => {
            page(tall.translate(vec2(-w * 0.14, 0.0)));
            let a = pos2(c.x, c.y + w * 0.1);
            let b = pos2(c.x + w * 0.44, c.y + w * 0.1);
            line(&[a, b]);
            line(&[
                b + vec2(-w * 0.12, -w * 0.1),
                b,
                b + vec2(-w * 0.12, w * 0.1),
            ]);
        }
        MenuItem::PageBookmark => {
            let rr = Rect::from_center_size(c, vec2(w * 0.46, w * 0.74));
            line(&[
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                pos2(c.x, rr.bottom() - w * 0.2),
                rr.left_bottom(),
                rr.left_top(),
            ]);
        }
        MenuItem::PageMark => {
            let pole = c.x - w * 0.24;
            line(&[pos2(pole, c.y + w * 0.4), pos2(pole, c.y - w * 0.38)]);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(pole, c.y - w * 0.38),
                    pos2(c.x + w * 0.34, c.y - w * 0.22),
                    pos2(pole, c.y - w * 0.04),
                ],
                PageMark::Important.color().into_color32(),
                s,
            ));
        }
        MenuItem::Color => {
            for (i, rgb) in [(0xC6, 0x28, 0x28), (0x12, 0x3E, 0x9C), (0x2E, 0x7D, 0x32)]
                .into_iter()
                .enumerate()
            {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 3.0;
                painter.circle_filled(
                    c + vec2(a.cos(), a.sin()) * (w * 0.2),
                    w * 0.17,
                    Color32::from_rgb(rgb.0, rgb.1, rgb.2),
                );
            }
        }
        MenuItem::Width => {
            for (i, t) in [1.0, 2.2, 3.6].into_iter().enumerate() {
                let y = c.y - w * 0.26 + i as f32 * w * 0.26;
                painter.line_segment(
                    [pos2(c.x - w * 0.36, y), pos2(c.x + w * 0.36, y)],
                    Stroke::new(t, color),
                );
            }
        }
        MenuItem::Opacity => {
            let rad = w * 0.36;
            painter.circle_stroke(c, rad, s);
            let half: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 16.0;
                    c + vec2(a.cos(), a.sin()) * rad
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(half, color, Stroke::NONE));
        }
        MenuItem::Front | MenuItem::Back => {
            let back = Rect::from_min_size(c - vec2(w * 0.36, w * 0.36), Vec2::splat(w * 0.46));
            let front = back.translate(Vec2::splat(w * 0.26));
            let (under, over) = if item == MenuItem::Front {
                (back, front)
            } else {
                (front, back)
            };
            painter.rect_stroke(under, w * 0.05, s, egui::StrokeKind::Middle);
            painter.rect_filled(over, w * 0.05, color);
        }
        MenuItem::Group => {
            let rr = Rect::from_center_size(c, Vec2::splat(w * 0.84));
            let pts = vec![
                rr.left_top(),
                rr.right_top(),
                rr.right_bottom(),
                rr.left_bottom(),
                rr.left_top(),
            ];
            painter.extend(egui::Shape::dashed_line(&pts, s, w * 0.1, w * 0.07));
            painter.rect_stroke(
                Rect::from_min_size(rr.min + Vec2::splat(w * 0.14), Vec2::splat(w * 0.28)),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            painter.circle_stroke(rr.max - Vec2::splat(w * 0.28), w * 0.14, s);
        }
        MenuItem::Stamp => {
            // Stempel: Griff, Hals und Platte.
            painter.circle_stroke(c + vec2(0.0, -w * 0.24), w * 0.12, s);
            line(&[
                c + vec2(-w * 0.06, -w * 0.12),
                c + vec2(-w * 0.06, w * 0.06),
            ]);
            line(&[c + vec2(w * 0.06, -w * 0.12), c + vec2(w * 0.06, w * 0.06)]);
            let plate = Rect::from_center_size(c + vec2(0.0, w * 0.14), vec2(w * 0.6, w * 0.16));
            painter.rect_stroke(plate, w * 0.03, s, egui::StrokeKind::Middle);
            line(&[c + vec2(-w * 0.36, w * 0.36), c + vec2(w * 0.36, w * 0.36)]);
        }
        MenuItem::Redact | MenuItem::RedactSelection => {
            // Schwarzer Balken über Textzeilen.
            for (dy, len) in [(-0.26, 0.7), (0.0, 0.7), (0.26, 0.5)] {
                let y = c.y + w * dy;
                line(&[pos2(c.x - w * 0.35, y), pos2(c.x - w * 0.35 + w * len, y)]);
            }
            let bar = Rect::from_min_size(
                pos2(c.x - w * 0.38, c.y - w * 0.08),
                vec2(w * 0.76, w * 0.16),
            );
            painter.rect_filled(bar, 1.0, color);
        }
        MenuItem::Signature => {
            // Geschwungene Unterschrift über einer Linie.
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    c + vec2(
                        w * (-0.36 + 0.72 * t),
                        -w * 0.06 - w * 0.14 * (t * 12.0).sin() * (1.0 - t * 0.5),
                    )
                })
                .collect();
            line(&pts);
            line(&[c + vec2(-w * 0.38, w * 0.22), c + vec2(w * 0.38, w * 0.22)]);
        }
        MenuItem::Link => {
            let rot = egui::emath::Rot2::from_angle(-0.78);
            for dx in [-0.17, 0.17] {
                let lc = c + rot * vec2(w * dx, 0.0);
                let half = vec2(w * 0.2, w * 0.11);
                let corners = [
                    -half,
                    vec2(half.x, -half.y),
                    half,
                    vec2(-half.x, half.y),
                    -half,
                ]
                .map(|v| lc + rot * v);
                line(&corners);
            }
        }
        _ => text("•", w * 0.5),
    }
}

/// Farbumrechnung für Markierungs-Symbole.
trait IntoColor32 {
    fn into_color32(self) -> Color32;
}

impl IntoColor32 for Rgba {
    fn into_color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }
}

impl SchreibApp {
    /// Langer Druck bei `pos`: passendes Menü öffnen.
    pub(super) fn open_touch_menu(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        pos: Pos2,
    ) {
        let on_selection = matches!(self.touch.target, TouchTarget::Selection { .. })
            || (self.has_selection()
                && touch_hits_selection(self.selection_screen_rect(canvas_rect, slots), pos));
        let on_item = !on_selection && self.select_item_at(canvas_rect, slots, pos);
        let page = self.tab.camera.hit_page(canvas_rect, slots, pos);
        if !on_selection && !on_item && self.has_selection() {
            // Druck auf leere Fläche hebt eine bestehende Auswahl auf.
            self.lasso_up();
            self.tab.selection = None;
        }
        let Some(kind) = menu_for_press(on_selection, on_item, page.is_some(), pos) else {
            return;
        };
        let ctx_kind = match kind {
            MenuKind::Selection => MenuContext::Selection,
            MenuKind::Empty { .. } => MenuContext::Empty,
        };
        self.touch.menu = Some(TouchMenu {
            kind,
            at: pos,
            opened: ctx.input(|i| i.time),
            rect: None,
            view: View::List {
                ctx: ctx_kind,
                more: false,
            },
            page,
            input: String::new(),
        });
        ctx.request_repaint();
    }

    pub(super) fn close_touch_menu(&mut self) {
        self.touch.menu = None;
    }

    /// Ring an der Druckstelle, solange ein Finger auf langes Drücken wartet.
    pub(super) fn touch_hold_overlay(&self, ctx: &egui::Context, painter: &egui::Painter) {
        let now = ctx.input(|i| i.time);
        let Some((at, progress)) = self.touch.gestures.hold_progress(now) else {
            return;
        };
        let accent = theme::accent();
        if !self.settings.animations {
            painter.circle_stroke(
                at,
                RING_R1 * 0.8,
                Stroke::new(3.0, accent.gamma_multiply(0.7)),
            );
            return;
        }
        let r = RING_R0 + (RING_R1 - RING_R0) * progress;
        painter.circle_filled(at, r, accent.gamma_multiply(0.10 * progress));
        painter.circle_stroke(at, r, Stroke::new(2.0, accent.gamma_multiply(0.25)));
        // Bogen wächst im Uhrzeigersinn von oben bis zum vollen Kreis.
        let n = 48;
        let end = progress * std::f32::consts::TAU;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + end * i as f32 / n as f32;
                at + vec2(a.cos(), a.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(3.0, accent)));
    }

    /// Das Menü selbst (nach der Fläche gezeichnet, im Vordergrund).
    pub(super) fn touch_menu_ui(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        let Some(mut menu) = self.touch.menu.clone() else {
            return;
        };
        // Schließen: Esc, Klick/Tipp daneben, Stift schreibt los.
        let press = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.press_origin())
                .flatten()
        });
        let outside = press.is_some_and(|p| menu.rect.is_none_or(|r| !r.contains(p)));
        if outside
            || self.active.is_some()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            || (menu.kind == MenuKind::Selection && !self.has_selection())
        {
            self.close_touch_menu();
            return;
        }
        let now = ctx.input(|i| i.time);
        let fade = fade_in(menu.opened, now, self.settings.animations);
        if fade < 1.0 {
            ctx.request_repaint();
        }
        // Größe aus dem letzten Frame (erstes Frame: geschätzt), dann im Bildschirm halten.
        let screen = ctx.content_rect();
        let size = menu
            .rect
            .map_or(vec2(MENU_W + 2.0 * f32::from(MENU_PAD), 320.0), |r| {
                r.size()
            });
        let pos = menu_origin(menu.at, size, screen) + vec2(0.0, 10.0 * (1.0 - fade));
        let max_h = (screen.height() - 2.0 * SCREEN_MARGIN - 2.0 * f32::from(MENU_PAD)).max(ROW_H);
        let pal = theme::palette(ctx);
        let mut picked: Option<Pick> = None;
        let area = egui::Area::new(egui::Id::unique("finger_kontextmenue"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_TOP)
            .fixed_pos(pos)
            .constrain_to(screen)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                theme::float_frame(pal)
                    .inner_margin(egui::Margin::same(MENU_PAD))
                    .show(ui, |ui| {
                        ui.set_width(MENU_W);
                        crate::menu_ui::scroll_up_to(max_h).show(ui, |ui| {
                            ui.set_width(MENU_W);
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            picked = self.menu_contents(ui, &mut menu);
                        });
                    });
            });
        let new_rect = area.response.rect;
        if menu.rect.is_none_or(|r| r.size() != new_rect.size()) {
            ctx.request_repaint();
        }
        menu.rect = Some(new_rect);
        let page = menu.page;
        let at = menu.at;
        match picked {
            Some(Pick::View(v)) => {
                menu.view = v;
                menu.input = match v {
                    View::Sub(Sub::Bookmark) => page
                        .and_then(|(i, _)| self.tab.doc.pages.get(i))
                        .map(|p| p.title.clone())
                        .unwrap_or_default(),
                    View::Sub(Sub::Link) => self.selection_link().unwrap_or_default(),
                    _ => String::new(),
                };
                self.touch.menu = Some(menu);
                ctx.request_repaint();
            }
            Some(pick) => {
                self.close_touch_menu();
                self.run_pick(ctx, canvas_rect, at, page, pick);
            }
            None => {
                if self.touch.menu.is_some() {
                    self.touch.menu = Some(menu);
                }
            }
        }
    }

    /// Inhalt je Ansicht.
    fn menu_contents(&self, ui: &mut egui::Ui, menu: &mut TouchMenu) -> Option<Pick> {
        match menu.view {
            View::List { ctx, more } => self.list_view(ui, menu, ctx, more),
            View::Sub(sub) => self.sub_view(ui, menu, sub),
        }
    }

    /// Ist eine Aktion gerade möglich?
    fn item_enabled(&self, item: MenuItem, menu: &TouchMenu) -> bool {
        match item {
            MenuItem::Paste => self.clipboard_len() > 0,
            MenuItem::PageDelete => self.tab.doc.pages.len() > 1,
            MenuItem::PageToOther => !self.other_tabs().is_empty(),
            MenuItem::Group => {
                self.selection_grouped()
                    || self.tab.selection.as_ref().is_some_and(|s| s.ids.len() > 1)
            }
            _ if item.context() == MenuContext::Page => menu.page.is_some(),
            _ => true,
        }
    }

    /// Text einer Aktion (Gruppieren je nach Zustand).
    fn item_label(&self, item: MenuItem) -> &'static str {
        match item {
            MenuItem::Group if self.selection_grouped() => "Gruppierung aufheben",
            MenuItem::Group => "Gruppieren",
            _ => item.label(),
        }
    }

    /// Antippen einer Aktion: Untermenü öffnen oder ausführen.
    fn pick_for(item: MenuItem) -> Pick {
        let sub = match item {
            MenuItem::Shape => Some(Sub::Shapes),
            MenuItem::Color => Some(Sub::Colors),
            MenuItem::Width => Some(Sub::Width),
            MenuItem::Opacity => Some(Sub::Opacity),
            MenuItem::PageMark => Some(Sub::Marks),
            MenuItem::PageTemplate => Some(Sub::Templates),
            MenuItem::PagePaper => Some(Sub::Paper),
            MenuItem::PageToOther => Some(Sub::OtherDoc),
            MenuItem::PageBookmark => Some(Sub::Bookmark),
            MenuItem::Link => Some(Sub::Link),
            MenuItem::Stamp => Some(Sub::Stamps),
            _ => None,
        };
        sub.map_or(Pick::Run(item), |s| Pick::View(View::Sub(s)))
    }

    fn list_view(
        &self,
        ui: &mut egui::Ui,
        menu: &TouchMenu,
        ctx: MenuContext,
        more: bool,
    ) -> Option<Pick> {
        let mut out = None;
        let layout = touch_actions::layout(
            ctx,
            &self.settings.touch_menu_quick,
            &self.settings.touch_menu_hidden,
        );
        let page_no = menu.page.map_or(0, |(i, _)| i + 1);
        if more {
            if back_row(ui, "Zurück") {
                out = Some(Pick::View(View::List { ctx, more: false }));
            }
            separator(ui);
            for item in layout.more {
                let enabled = self.item_enabled(item, menu);
                if menu_row(
                    ui,
                    Some(MenuIcon::Item(item)),
                    self.item_label(item),
                    enabled,
                ) {
                    out = Some(Self::pick_for(item));
                }
            }
            return out;
        }
        if ctx == MenuContext::Page
            && matches!(menu.kind, MenuKind::Empty { .. })
            && back_row(ui, &format!("Seite {page_no}"))
        {
            out = Some(Pick::View(View::List {
                ctx: MenuContext::Empty,
                more: false,
            }));
        }
        if ctx == MenuContext::Selection
            && let Some(link) = self.selection_link()
            && menu_row(ui, Some(MenuIcon::OpenLink), "Link öffnen", true)
        {
            out = Some(Pick::OpenLink(link));
        }
        if !layout.quick.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for item in &layout.quick {
                    let enabled = self.item_enabled(*item, menu);
                    if quick_button(ui, *item, self.item_label(*item), enabled) {
                        out = Some(Self::pick_for(*item));
                    }
                }
            });
            if !layout.rows.is_empty() || ctx == MenuContext::Empty {
                separator(ui);
            }
        }
        for item in &layout.rows {
            let enabled = self.item_enabled(*item, menu);
            if menu_row(
                ui,
                Some(MenuIcon::Item(*item)),
                self.item_label(*item),
                enabled,
            ) {
                out = Some(Self::pick_for(*item));
            }
        }
        if !layout.more.is_empty() && menu_row(ui, Some(MenuIcon::More), "Mehr …", true) {
            out = Some(Pick::View(View::List { ctx, more: true }));
        }
        if ctx == MenuContext::Empty && menu.page.is_some() {
            if !layout.rows.is_empty() {
                separator(ui);
            }
            if menu_row(
                ui,
                Some(MenuIcon::Page),
                &format!("Seite {page_no} …"),
                true,
            ) {
                out = Some(Pick::View(View::List {
                    ctx: MenuContext::Page,
                    more: false,
                }));
            }
        }
        out
    }

    fn sub_view(&self, ui: &mut egui::Ui, menu: &mut TouchMenu, sub: Sub) -> Option<Pick> {
        let mut out = None;
        let parent = match sub {
            Sub::Shapes | Sub::Stamps => MenuContext::Empty,
            Sub::Marks | Sub::Templates | Sub::Paper | Sub::OtherDoc | Sub::Bookmark => {
                MenuContext::Page
            }
            Sub::Colors | Sub::Width | Sub::Opacity | Sub::Link => MenuContext::Selection,
        };
        let title = match sub {
            Sub::Shapes => "Form",
            Sub::Colors => "Farbe",
            Sub::Width => "Dicke",
            Sub::Opacity => "Deckkraft",
            Sub::Marks => "Markieren",
            Sub::Templates => "Vorlage",
            Sub::Paper => "Papierfarbe",
            Sub::OtherDoc => "In anderes Dokument",
            Sub::Bookmark => "Lesezeichen",
            Sub::Link => "Link",
            Sub::Stamps => "Stempel/Unterschrift",
        };
        if back_row(ui, title) {
            out = Some(Pick::View(View::List {
                ctx: parent,
                more: false,
            }));
        }
        separator(ui);
        let page = menu.page.and_then(|(i, _)| self.tab.doc.pages.get(i));
        match sub {
            Sub::Stamps => {
                use super::stamps::{StampChoice, StampKind};
                if menu_row(ui, None, "Unterschrift", self.has_signature()) {
                    out = Some(Pick::Stamp(StampChoice::Signature));
                }
                for k in StampKind::ALL {
                    if menu_row(ui, None, k.label(), true) {
                        out = Some(Pick::Stamp(StampChoice::Stamp(k)));
                    }
                }
                if !self.has_signature() {
                    ui.weak(
                        "Unterschrift einmal schreiben, mit dem Lasso auswählen, lange drücken → \
                         „Als Unterschrift speichern“.",
                    );
                }
            }
            Sub::Shapes => {
                for k in ShapeKind::ALL {
                    if menu_row(ui, None, k.label(), true) {
                        out = Some(Pick::Shape(k));
                    }
                }
            }
            Sub::Colors => {
                /// Höhe von sechs Reihen; mehr Farben rollen.
                const MAX_H: f32 = 240.0;
                let list = egui::ScrollArea::vertical()
                    .max_height(MAX_H)
                    .min_scrolled_height(MAX_H);
                list.show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let mut seen: Vec<Rgba> = Vec::new();
                        for c in self
                            .settings
                            .favorites
                            .iter()
                            .chain(&self.settings.recent_colors)
                        {
                            if seen.contains(c) {
                                continue;
                            }
                            seen.push(*c);
                            let col = Color32::from_rgb(c.r, c.g, c.b);
                            if theme::color_dot(ui, col, false, 40.0)
                                .on_hover_text(c.to_string())
                                .clicked()
                            {
                                out = Some(Pick::Color(*c));
                            }
                        }
                    })
                });
            }
            Sub::Width => {
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 4.0) * 0.5;
                    ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                    if ui
                        .add_sized([w, ROW_H], egui::Button::new("Dünner"))
                        .clicked()
                    {
                        out = Some(Pick::Width(1.0 / 1.4));
                    }
                    if ui
                        .add_sized([w, ROW_H], egui::Button::new("Dicker"))
                        .clicked()
                    {
                        out = Some(Pick::Width(1.4));
                    }
                });
                ui.weak("Gilt für Striche; Text und Bilder bleiben.");
            }
            Sub::Opacity => {
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 6.0) / 4.0;
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    for pct in [100u8, 75, 50, 25] {
                        if ui
                            .add_sized([w, ROW_H], egui::Button::new(format!("{pct} %")))
                            .clicked()
                        {
                            let a = (u16::from(pct) * 255 / 100) as u8;
                            out = Some(Pick::Opacity(a));
                        }
                    }
                });
                ui.weak("Gilt für Striche und Text.");
            }
            Sub::Marks => {
                let marks = page.map(|p| p.marks.clone()).unwrap_or_default();
                for m in PageMark::ALL {
                    let on = marks.contains(&m);
                    let label = if on {
                        format!("✔ {}", m.label())
                    } else {
                        m.label().to_owned()
                    };
                    let top_left = ui.cursor().min;
                    if menu_row(ui, None, &label, true) {
                        out = Some(Pick::Mark(m));
                    }
                    ui.painter().circle_filled(
                        top_left + vec2(22.0, ROW_H * 0.5),
                        7.0,
                        m.color().into_color32(),
                    );
                }
            }
            Sub::Templates => {
                let cur = page.map(|p| p.background.template().kind);
                for k in PaperKind::ALL {
                    let label = if cur == Some(k) {
                        format!("✔ {}", k.label())
                    } else {
                        k.label().to_owned()
                    };
                    if menu_row(ui, None, &label, true) {
                        out = Some(Pick::Template(k));
                    }
                }
            }
            Sub::Paper => {
                let cur = page.map(|p| p.background.template().paper_color);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (name, c) in crate::pages_ui::PAPER_COLORS {
                        if crate::toolbar::swatch(ui, c, cur == Some(c), 40.0)
                            .on_hover_text(name)
                            .clicked()
                        {
                            out = Some(Pick::Paper(c));
                        }
                    }
                });
            }
            Sub::OtherDoc => {
                let tabs = self.other_tabs();
                if tabs.is_empty() {
                    ui.weak("Keine weitere Notiz geöffnet.");
                }
                for (tab, title) in tabs {
                    ui.label(egui::RichText::new(title).strong());
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 4.0) * 0.5;
                        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                        if ui
                            .add_sized([w, ROW_H], egui::Button::new("Kopieren"))
                            .clicked()
                        {
                            out = Some(Pick::ToTab { tab, moving: false });
                        }
                        let can_move = self.tab.doc.pages.len() > 1;
                        if ui
                            .add_enabled(
                                can_move,
                                egui::Button::new("Verschieben").min_size(vec2(w, ROW_H)),
                            )
                            .on_disabled_hover_text("Die letzte Seite kann nur kopiert werden")
                            .clicked()
                        {
                            out = Some(Pick::ToTab { tab, moving: true });
                        }
                    });
                }
            }
            Sub::Bookmark | Sub::Link => {
                let hint = if sub == Sub::Bookmark {
                    "Titel im Inhaltsverzeichnis"
                } else {
                    "https://… oder Seite 3"
                };
                let r = ui.add(
                    crate::theme::text_field(&mut menu.input)
                        .hint_text(hint)
                        .desired_width(MENU_W),
                );
                if menu.input.is_empty() && !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 4.0) * 0.5;
                    ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                    if ui
                        .add_sized([w, ROW_H], egui::Button::new("Übernehmen"))
                        .clicked()
                        || enter
                    {
                        let text = menu.input.trim().to_owned();
                        out = Some(if sub == Sub::Bookmark {
                            Pick::Bookmark(text)
                        } else {
                            Pick::SetLink((!text.is_empty()).then_some(text))
                        });
                    }
                    let remove = if sub == Sub::Bookmark {
                        page.is_some_and(|p| !p.title.is_empty())
                    } else {
                        self.selection_link().is_some()
                    };
                    if ui
                        .add_enabled(
                            remove,
                            egui::Button::new("Entfernen").min_size(vec2(w, ROW_H)),
                        )
                        .clicked()
                    {
                        out = Some(if sub == Sub::Bookmark {
                            Pick::Bookmark(String::new())
                        } else {
                            Pick::SetLink(None)
                        });
                    }
                });
                if sub == Sub::Link {
                    ui.weak("Öffnen: Element mit dem Finger antippen.");
                }
            }
        }
        out
    }

    /// Andere geöffnete, beschreibbare Notizen (Tab-Index, Titel).
    fn other_tabs(&self) -> Vec<(usize, String)> {
        (0..self.tab_count())
            .filter(|i| Some(*i) != self.active_tab)
            .filter(|i| {
                self.tab_ref(*i)
                    .is_some_and(|t| !t.is_placeholder() && !t.read_only)
            })
            .filter_map(|i| self.tab_info(i).map(|(t, _, _)| (i, t)))
            .collect()
    }

    fn run_pick(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        at: Pos2,
        page: Option<(usize, Point)>,
        pick: Pick,
    ) {
        let page_idx = page.map(|(i, _)| i);
        match pick {
            Pick::Run(item) => self.run_item(ctx, canvas_rect, at, page, item),
            Pick::View(_) => {}
            Pick::Color(c) => {
                self.recolor_selection(c);
            }
            Pick::Width(f) => self.scale_selection_width(f),
            Pick::Opacity(a) => self.set_selection_opacity(a),
            Pick::Shape(k) => self.insert_shape(page, k),
            Pick::Mark(mark) => {
                if let Some(i) = page_idx {
                    crate::pages_ui::run(
                        self,
                        PageAction::ToggleMark {
                            pages: vec![i],
                            mark,
                        },
                    );
                }
            }
            Pick::Template(kind) => {
                if let Some(i) = page_idx {
                    self.change_page_template(i, |t| PaperTemplate {
                        kind,
                        spacing_mm: kind.default_spacing_mm(),
                        ..t
                    });
                }
            }
            Pick::Paper(c) => {
                if let Some(i) = page_idx {
                    self.change_page_template(i, |t| PaperTemplate {
                        paper_color: c,
                        ..t
                    });
                }
            }
            Pick::ToTab { tab, moving } => {
                if let Some(i) = page_idx {
                    self.page_to_tab(i, tab, moving);
                }
            }
            Pick::Bookmark(title) => {
                if let Some(i) = page_idx {
                    crate::pages_ui::run(self, PageAction::SetTitle(i, title));
                }
            }
            Pick::SetLink(link) => {
                self.set_selection_link(link.as_deref());
                if link.is_some() {
                    self.set_status(
                        "Link gesetzt – Element mit dem Finger antippen öffnet ihn",
                        false,
                    );
                }
            }
            Pick::OpenLink(link) => self.open_link(ctx, &link),
            Pick::Stamp(choice) => self.insert_stamp(ctx, page, choice),
        }
    }

    fn run_item(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        at: Pos2,
        page: Option<(usize, Point)>,
        item: MenuItem,
    ) {
        let page_idx = page.map(|(i, _)| i);
        match item {
            MenuItem::Copy => self.copy_selection(ctx),
            MenuItem::Cut => self.cut_selection(ctx),
            MenuItem::Duplicate => self.duplicate_selection(),
            MenuItem::Delete => self.delete_selection(),
            MenuItem::Front => self.reorder_selection(true),
            MenuItem::Back => self.reorder_selection(false),
            MenuItem::Group => self.toggle_selection_group(),
            MenuItem::Sticker => self.save_selection_as_sticker(),
            MenuItem::Signature => self.save_selection_as_signature(),
            MenuItem::RedactSelection => self.redact_selection(),
            MenuItem::Redact => self.insert_redaction(page),
            MenuItem::Paste => self.paste_clipboard(),
            MenuItem::Image => self.insert_image_dialog_at(Some(at)),
            MenuItem::Text => {
                self.set_tool(Tool::Text);
                let slots = self.tab.slots();
                self.text_down(canvas_rect, &slots, at);
            }
            MenuItem::StickyNote => {
                self.insert_at = page;
                self.insert_sticky_note(super::learn::NOTE_COLORS[0].1);
            }
            MenuItem::Table => {
                self.insert_at = page;
                self.open_table_dialog();
            }
            MenuItem::Formula => {
                self.insert_at = page;
                self.open_calc_dialog();
            }
            MenuItem::Coords => {
                self.insert_at = page;
                self.open_template_dialog();
            }
            MenuItem::SelectAll => {
                if let Some(i) = page_idx {
                    self.select_all_on(i);
                }
            }
            MenuItem::Snip => self.open_snipping_tool(),
            MenuItem::Callout => self.insert_callout(page),
            MenuItem::Measure => {
                if !self.measure_active() {
                    self.toggle_measure();
                }
            }
            MenuItem::PageBefore | MenuItem::PageAfter => {
                if let Some(i) = page_idx {
                    let at = if item == MenuItem::PageAfter {
                        i + 1
                    } else {
                        i
                    };
                    crate::pages_ui::run(self, PageAction::InsertAt(at));
                }
            }
            MenuItem::PageDuplicate => {
                if let Some(i) = page_idx {
                    crate::pages_ui::run(self, PageAction::Duplicate(i));
                }
            }
            MenuItem::PageDelete => {
                if let Some(i) = page_idx {
                    crate::pages_ui::run(self, PageAction::Delete(i));
                }
            }
            MenuItem::PageRotate => {
                if let Some(i) = page_idx
                    && let Some(p) = self.tab.doc.pages.get(i)
                {
                    let size = p.size.oriented(!p.size.is_landscape());
                    let tx = ink_core::pages::set_size(&self.tab.doc, &[i], size);
                    self.apply(tx, "Seite drehen");
                }
            }
            MenuItem::PageExportPdf => {
                if let Some(i) = page_idx {
                    self.export_dialog(ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions {
                        pages: Some(vec![i]),
                        shrink_images: self.settings.export_shrink_images,
                        ..ink_pdf::ExportOptions::default()
                    }));
                }
            }
            MenuItem::PageExportImage => {
                if let Some(i) = page_idx {
                    self.export_dialog(ink_pdf::ExportKind::Png {
                        page: i,
                        dpi: 150.0,
                    });
                }
            }
            // Öffnen Untermenüs (siehe `pick_for`).
            MenuItem::Shape
            | MenuItem::Stamp
            | MenuItem::Color
            | MenuItem::Width
            | MenuItem::Opacity
            | MenuItem::PageMark
            | MenuItem::PageTemplate
            | MenuItem::PagePaper
            | MenuItem::PageToOther
            | MenuItem::PageBookmark
            | MenuItem::Link => {}
        }
    }

    /// Vorlage einer Seite ändern (ein Undo-Schritt).
    fn change_page_template(&mut self, i: usize, f: impl FnOnce(PaperTemplate) -> PaperTemplate) {
        let Some(p) = self.tab.doc.pages.get(i) else {
            return;
        };
        let t = f(p.background.template().clone());
        let tx = ink_core::pages::set_template(&self.tab.doc, &[i], &t);
        self.apply(tx, "Vorlage ändern");
    }

    /// Form mit dem aktuellen Stift an der Druckstelle einfügen (wird ausgewählt).
    fn insert_shape(&mut self, page: Option<(usize, Point)>, kind: ShapeKind) {
        let mut stroke = ink_core::Stroke::new(self.settings.active_style());
        stroke.points = kind
            .shape()
            .to_points(2.0)
            .into_iter()
            .map(|q| StrokePoint {
                x: q.x,
                y: q.y,
                pressure: 0.5,
                tilt_x: 0,
                tilt_y: 0,
                t_ms: 0,
            })
            .collect();
        self.insert_at = page;
        self.insert_items_centered(&[Item::Stroke(stroke)], Vec::new(), kind.label());
    }

    /// Seite in eine andere geöffnete Notiz kopieren oder verschieben (ans Ende).
    fn page_to_tab(&mut self, page: usize, tab: usize, moving: bool) {
        if !self.other_tabs().iter().any(|(i, _)| *i == tab) {
            self.set_status("Die Ziel-Notiz ist nicht mehr geöffnet", true);
            return;
        }
        let clip = ink_core::pages::PageClipboard::copy(&self.tab.doc, &[page]);
        if clip.is_empty() {
            return;
        }
        if moving {
            match ink_core::pages::delete_at(&self.tab.doc, page) {
                Some(tx) => self.apply(tx, "Seite verschieben"),
                None => {
                    self.set_status("Die letzte Seite kann nur kopiert werden", true);
                    return;
                }
            }
        }
        self.activate(tab);
        if self.active_tab != Some(tab) {
            self.set_status("Ziel-Notiz konnte nicht geöffnet werden", true);
            return;
        }
        let at = self.tab.doc.pages.len();
        if let Some(tx) = clip.paste(&mut self.tab.doc, at) {
            self.apply(tx, "Seite einfügen");
            self.scroll_to_page(at);
            self.set_status(
                if moving {
                    "Seite verschoben (Rückgängig je Notiz mit Strg+Z)"
                } else {
                    "Seite kopiert"
                },
                false,
            );
        }
    }

    /// Link öffnen: Seite anspringen oder Adresse im Browser.
    pub(super) fn open_link(&mut self, ctx: &egui::Context, link: &str) {
        match parse_link(link, self.tab.doc.pages.len()) {
            LinkTarget::Page(i) => self.scroll_to_page(i),
            LinkTarget::Url(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            LinkTarget::Invalid => {
                self.set_status(format!("Link nicht verständlich: {link}"), true)
            }
        }
    }

    /// Link des obersten Elements unter `screen` (Finger-Tipp öffnet ihn).
    pub(super) fn link_at(&self, canvas: Rect, slots: &[PageSlot], screen: Pos2) -> Option<String> {
        let (page_idx, pt) = self.tab.camera.hit_page(canvas, slots, screen)?;
        let page = self.tab.doc.pages.get(page_idx)?;
        let tol = 8.0 * self.units_per_screen_pt();
        let id = ink_core::selection::item_at(page, pt, tol)?;
        page.visible_items()
            .find(|it| it.id() == id)
            .and_then(|it| it.extra().link().map(str::to_owned))
    }

    /// Kleines Link-Zeichen an verlinkten Elementen der sichtbaren Seiten.
    pub(super) fn link_badges(&self, painter: &egui::Painter, canvas: Rect, slots: &[PageSlot]) {
        let z = self.tab.camera.zoom;
        for slot in slots {
            let min = self.tab.camera.doc_to_screen(canvas, slot.rect.min);
            let max = self.tab.camera.doc_to_screen(canvas, slot.rect.max);
            if !Rect::from_min_max(min, max).intersects(canvas) {
                continue;
            }
            let Some(page) = self.tab.doc.pages.get(slot.index) else {
                continue;
            };
            for it in page.visible_items() {
                if it.extra().link().is_none() {
                    continue;
                }
                let b = it.bounds();
                let corner = min + vec2(b.max.x * z, b.min.y * z);
                let r = Rect::from_center_size(corner + vec2(4.0, -4.0), Vec2::splat(18.0));
                painter.circle_filled(r.center(), 10.0, theme::accent());
                paint_icon(
                    painter,
                    r.shrink(2.0),
                    MenuIcon::Item(MenuItem::Link),
                    Color32::WHITE,
                );
            }
        }
    }
}

fn separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left() + 8.0, rect.center().y),
            pos2(rect.right() - 8.0, rect.center().y),
        ],
        Stroke::new(1.0, theme::pal(ui).line),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kein Eintrag läuft über den rechten Rand des Menüs.
    #[test]
    fn every_label_fits_into_the_menu() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let labels: Vec<String> = MenuItem::ALL
            .iter()
            .map(|i| i.label().to_owned())
            .chain(ShapeKind::ALL.iter().map(|k| k.label().to_owned()))
            .chain(PaperKind::ALL.iter().map(|k| format!("✔ {}", k.label())))
            .chain(PageMark::ALL.iter().map(|m| format!("✔ {}", m.label())))
            .chain(["Gruppierung aufheben", "In anderes Dokument"].map(str::to_owned))
            .collect();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for label in &labels {
                let font = egui::FontId::proportional(ROW_FONT);
                let galley =
                    ui.fonts_mut(|f| f.layout_no_wrap(label.clone(), font, Color32::BLACK));
                let end = ROW_TEXT_X + galley.size().x + 8.0;
                assert!(end <= MENU_W, "„{label}“ braucht {end} Punkte");
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn long_press_menu_depends_on_what_is_under_the_finger() {
        let at = pos2(10.0, 20.0);
        assert_eq!(
            menu_for_press(true, false, true, at),
            Some(MenuKind::Selection)
        );
        // Einzelner Strich ohne Auswahl: wird ausgewählt, gleiches Menü.
        assert_eq!(
            menu_for_press(false, true, true, at),
            Some(MenuKind::Selection)
        );
        assert_eq!(
            menu_for_press(false, false, true, at),
            Some(MenuKind::Empty { at })
        );
        assert_eq!(menu_for_press(false, false, false, at), None);
    }

    #[test]
    fn menu_fades_in_and_respects_animation_setting() {
        assert_eq!(fade_in(1.0, 1.0, true), 0.0);
        let mid = fade_in(1.0, 1.1, true);
        assert!(mid > 0.5 && mid < 1.0);
        assert_eq!(fade_in(1.0, 1.0 + MENU_FADE_SECS, true), 1.0);
        assert_eq!(fade_in(1.0, 1.0, false), 1.0);
    }

    #[test]
    fn menu_stays_on_screen_at_every_edge() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let size = vec2(264.0, 400.0);
        let inside = |p: Pos2| {
            let r = Rect::from_min_size(p, size);
            screen.shrink(SCREEN_MARGIN - 0.01).contains_rect(r)
        };
        // Links: rechts neben dem Finger, nicht darunter.
        let p = menu_origin(pos2(100.0, 300.0), size, screen);
        assert!(inside(p));
        assert!(p.x >= 100.0 + MENU_GAP);
        // Rechts: links daneben.
        let p = menu_origin(pos2(1100.0, 300.0), size, screen);
        assert!(inside(p));
        assert!(p.x + size.x <= 1100.0 - MENU_GAP);
        // Ecken und Ränder.
        for at in [
            pos2(0.0, 0.0),
            pos2(1200.0, 0.0),
            pos2(0.0, 800.0),
            pos2(1200.0, 800.0),
            pos2(600.0, 790.0),
            pos2(5.0, 400.0),
        ] {
            assert!(inside(menu_origin(at, size, screen)), "{at:?}");
        }
        // Größer als der Bildschirm: oben links am Rand (Rest scrollt).
        let p = menu_origin(pos2(500.0, 500.0), vec2(300.0, 2000.0), screen);
        assert_eq!(p.y, SCREEN_MARGIN);
    }

    #[test]
    fn links_point_to_pages_or_addresses() {
        assert_eq!(parse_link("Seite 3", 5), LinkTarget::Page(2));
        assert_eq!(parse_link(" s. 1 ", 5), LinkTarget::Page(0));
        assert_eq!(parse_link("#5", 5), LinkTarget::Page(4));
        assert_eq!(parse_link("6", 5), LinkTarget::Invalid);
        assert_eq!(parse_link("Seite 0", 5), LinkTarget::Invalid);
        assert_eq!(
            parse_link("https://example.org/a b", 5),
            LinkTarget::Url("https://example.org/a b".into())
        );
        assert_eq!(
            parse_link("example.org", 5),
            LinkTarget::Url("https://example.org".into())
        );
        assert_eq!(parse_link("irgendwas", 5), LinkTarget::Invalid);
    }

    #[test]
    fn sub_menus_open_for_actions_with_choices() {
        assert_eq!(
            SchreibApp::pick_for(MenuItem::Color),
            Pick::View(View::Sub(Sub::Colors))
        );
        assert_eq!(
            SchreibApp::pick_for(MenuItem::PageMark),
            Pick::View(View::Sub(Sub::Marks))
        );
        assert_eq!(
            SchreibApp::pick_for(MenuItem::Copy),
            Pick::Run(MenuItem::Copy)
        );
        // Jede Aktion führt entweder aus oder öffnet ein Untermenü.
        for item in MenuItem::ALL {
            assert!(matches!(
                SchreibApp::pick_for(item),
                Pick::Run(_) | Pick::View(View::Sub(_))
            ));
        }
    }

    #[test]
    fn shapes_are_closed_where_expected() {
        for k in ShapeKind::ALL {
            let pts = k.shape().to_points(2.0);
            assert!(pts.len() > 4, "{k:?}");
            let closed = pts
                .first()
                .zip(pts.last())
                .is_some_and(|(a, b)| a.distance(*b) < 1.0);
            assert_eq!(
                closed,
                matches!(k, ShapeKind::Rect | ShapeKind::Circle | ShapeKind::Triangle),
                "{k:?}"
            );
        }
    }
}

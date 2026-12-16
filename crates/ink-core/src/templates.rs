//! Vorlagen-Elemente: Koordinatensystem, Tabelle, Zahlenstrahl.
//!
//! Sie werden aus Parametern als gewöhnliche Striche und Textfelder erzeugt
//! (Ursprung oben links bei (0, 0)). Damit funktionieren Lasso, Radierer,
//! Rückgängig und Export ohne Sonderfälle.

use crate::color::Rgba;
use crate::document::{Item, TextItem};
use crate::geom::Point;
use crate::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};
use serde::{Deserialize, Serialize};

/// Farbe von Achsen, Rahmen und Beschriftung.
const INK: Rgba = Rgba::rgb(0x22, 0x2B, 0x3A);
/// Farbe der Gitterlinien.
const GRID: Rgba = Rgba::rgb(0xB8, 0xC2, 0xD0);
/// Schriftgröße der Beschriftung.
const LABEL_SIZE: f32 = 9.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CoordSystem {
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    /// Abstand der Striche/Gitterlinien in Einheiten.
    pub step: f32,
    /// Länge einer Einheit in Punkt.
    pub unit: f32,
    pub grid: bool,
    pub labels: bool,
}

impl Default for CoordSystem {
    fn default() -> Self {
        Self {
            x_min: -5.0,
            x_max: 5.0,
            y_min: -5.0,
            y_max: 5.0,
            step: 1.0,
            unit: 1.0 / 2.54 * 72.0, // 1 cm
            grid: true,
            labels: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub rows: u32,
    pub cols: u32,
    /// Zellgröße in Punkt.
    pub cell_w: f32,
    pub cell_h: f32,
    /// Erste Zeile durch dickere Linie abgesetzt.
    pub header: bool,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            rows: 4,
            cols: 3,
            cell_w: 85.0,
            cell_h: 28.0,
            header: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberLine {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    /// Länge einer Einheit in Punkt.
    pub unit: f32,
    pub labels: bool,
}

impl Default for NumberLine {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 10.0,
            step: 1.0,
            unit: 1.0 / 2.54 * 72.0,
            labels: true,
        }
    }
}

/// Rechnung: Ausdruck wird ausgewertet und als „Ausdruck = Ergebnis“ eingefügt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calculation {
    pub expr: String,
    /// Schriftgröße in Punkt.
    pub size: f32,
}

impl Default for Calculation {
    fn default() -> Self {
        Self {
            expr: String::new(),
            size: 14.0,
        }
    }
}

impl Calculation {
    /// Ergebnis als Text oder Fehlermeldung.
    pub fn result(&self) -> Result<String, String> {
        crate::calc::evaluate(&self.expr)
            .map(crate::calc::format_result)
            .map_err(|e| e.to_string())
    }

    /// Einzufügender Text („Ausdruck = Ergebnis“).
    pub fn text(&self) -> Option<String> {
        let r = self.result().ok()?;
        Some(format!("{} = {r}", self.expr.trim()))
    }
}

/// Eine der Vorlagen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Template {
    Coord(CoordSystem),
    Table(Table),
    NumberLine(NumberLine),
    Calc(Calculation),
}

impl Template {
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Coord(_) => "Koordinatensystem",
            Self::Table(_) => "Tabelle",
            Self::NumberLine(_) => "Zahlenstrahl",
            Self::Calc(_) => "Rechnung",
        }
    }

    /// Erzeugt die Elemente (Ursprung oben links bei (0, 0)).
    #[must_use]
    pub fn build(&self) -> Vec<Item> {
        match self {
            Self::Coord(c) => coord(c),
            Self::Table(t) => table(t),
            Self::NumberLine(n) => number_line(n),
            Self::Calc(c) => calculation(c),
        }
    }
}

fn style(color: Rgba, width: f32) -> StrokeStyle {
    StrokeStyle {
        pen: PenKind::Ballpoint,
        color,
        width,
        pressure_sensitivity: 0.0,
    }
}

fn polyline(pts: &[Point], color: Rgba, width: f32) -> Item {
    let mut s = Stroke::new(style(color, width));
    for p in pts {
        s.points.push(StrokePoint::new(p.x, p.y, 1.0));
    }
    Item::Stroke(s)
}

fn line(a: Point, b: Point, color: Rgba, width: f32) -> Item {
    polyline(&[a, b], color, width)
}

/// Zahl ohne überflüssige Nachkommastellen; Minus als echtes Minuszeichen.
#[must_use]
pub fn format_number(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let s = if (r - r.round()).abs() < 1e-4 {
        format!("{}", r.round() as i64)
    } else {
        let s = format!("{r:.3}");
        s.trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    };
    s.replace('-', "−")
}

/// Einzeiliges Textfeld, `anchor` = Mitte (x) bzw. oben (y) des Textes.
fn label(text: String, center_x: f32, top: f32) -> Item {
    let width = text.chars().count() as f32 * LABEL_SIZE * 0.6 + 2.0;
    Item::Text(TextItem::new(
        text.clone(),
        vec![text],
        LABEL_SIZE,
        INK,
        width,
        Point::new(center_x - width * 0.5, top),
    ))
}

/// Endliche Zahl größer null (NaN zählt nicht).
fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// Werte von `min` bis `max` im Abstand `step` (höchstens 400).
fn ticks(min: f32, max: f32, step: f32) -> Vec<f32> {
    if !positive(step) || !min.is_finite() || !max.is_finite() || max <= min {
        return Vec::new();
    }
    let first = (min / step).ceil() as i64;
    let last = (max / step).floor() as i64;
    (first..=last).take(400).map(|k| k as f32 * step).collect()
}

fn arrow_head(tip: Point, dir: Point, size: f32, color: Rgba, width: f32) -> Item {
    let back = dir * -size;
    let side = dir.perp() * (size * 0.5);
    polyline(&[tip + back + side, tip, tip + back - side], color, width)
}

fn coord(c: &CoordSystem) -> Vec<Item> {
    let mut out = Vec::new();
    let (x0, x1) = (c.x_min.min(c.x_max), c.x_max.max(c.x_min));
    let (y0, y1) = (c.y_min.min(c.y_max), c.y_max.max(c.y_min));
    if x1 - x0 <= 0.0 || y1 - y0 <= 0.0 || !positive(c.unit) {
        return out;
    }
    let u = c.unit;
    let w = (x1 - x0) * u;
    let h = (y1 - y0) * u;
    // Werte → Punkt (y nach unten).
    let px = |x: f32| (x - x0) * u;
    let py = |y: f32| (y1 - y) * u;
    let xs = ticks(x0, x1, c.step);
    let ys = ticks(y0, y1, c.step);
    if c.grid {
        for &x in &xs {
            out.push(line(
                Point::new(px(x), 0.0),
                Point::new(px(x), h),
                GRID,
                0.5,
            ));
        }
        for &y in &ys {
            out.push(line(
                Point::new(0.0, py(y)),
                Point::new(w, py(y)),
                GRID,
                0.5,
            ));
        }
    }
    // Achsen bei 0 (oder am Rand, wenn 0 außerhalb liegt).
    let ax = py(0.0_f32.clamp(y0, y1));
    let ay = px(0.0_f32.clamp(x0, x1));
    let over = 10.0;
    out.push(line(
        Point::new(0.0, ax),
        Point::new(w + over, ax),
        INK,
        1.2,
    ));
    out.push(line(Point::new(ay, h), Point::new(ay, -over), INK, 1.2));
    out.push(arrow_head(
        Point::new(w + over, ax),
        Point::new(1.0, 0.0),
        7.0,
        INK,
        1.2,
    ));
    out.push(arrow_head(
        Point::new(ay, -over),
        Point::new(0.0, -1.0),
        7.0,
        INK,
        1.2,
    ));
    let tick = 3.0;
    for &x in &xs {
        if x.abs() < 1e-6 {
            continue;
        }
        out.push(line(
            Point::new(px(x), ax - tick),
            Point::new(px(x), ax + tick),
            INK,
            1.0,
        ));
        if c.labels {
            out.push(label(format_number(x), px(x), ax + tick + 1.5));
        }
    }
    for &y in &ys {
        if y.abs() < 1e-6 {
            continue;
        }
        out.push(line(
            Point::new(ay - tick, py(y)),
            Point::new(ay + tick, py(y)),
            INK,
            1.0,
        ));
        if c.labels {
            let text = format_number(y);
            let width = text.chars().count() as f32 * LABEL_SIZE * 0.6 + 2.0;
            out.push(label(
                text,
                ay - tick - 2.0 - width * 0.5,
                py(y) - LABEL_SIZE * TextItem::LINE_HEIGHT * 0.5,
            ));
        }
    }
    if c.labels {
        out.push(label("x".into(), w + over, ax + tick + 1.5));
        out.push(label("y".into(), ay + 9.0, -over - LABEL_SIZE * 1.6));
    }
    out
}

fn table(t: &Table) -> Vec<Item> {
    let mut out = Vec::new();
    let (rows, cols) = (t.rows.clamp(1, 60), t.cols.clamp(1, 30));
    let (cw, ch) = (t.cell_w.max(4.0), t.cell_h.max(4.0));
    let (w, h) = (cols as f32 * cw, rows as f32 * ch);
    for r in 0..=rows {
        let y = r as f32 * ch;
        let width = if t.header && r == 1 { 1.8 } else { 1.0 };
        out.push(line(Point::new(0.0, y), Point::new(w, y), INK, width));
    }
    for c in 0..=cols {
        let x = c as f32 * cw;
        out.push(line(Point::new(x, 0.0), Point::new(x, h), INK, 1.0));
    }
    out
}

fn calculation(c: &Calculation) -> Vec<Item> {
    let Some(text) = c.text() else {
        return Vec::new();
    };
    let size = c.size.clamp(6.0, 72.0);
    let width = text.chars().count() as f32 * size * 0.62 + 4.0;
    vec![Item::Text(TextItem::new(
        text.clone(),
        vec![text],
        size,
        INK,
        width,
        Point::new(0.0, 0.0),
    ))]
}

fn number_line(n: &NumberLine) -> Vec<Item> {
    let mut out = Vec::new();
    let (a, b) = (n.min.min(n.max), n.max.max(n.min));
    if b - a <= 0.0 || !positive(n.unit) {
        return out;
    }
    let w = (b - a) * n.unit;
    let y = 10.0;
    out.push(line(Point::new(0.0, y), Point::new(w + 14.0, y), INK, 1.2));
    out.push(arrow_head(
        Point::new(w + 14.0, y),
        Point::new(1.0, 0.0),
        7.0,
        INK,
        1.2,
    ));
    for v in ticks(a, b, n.step) {
        let x = (v - a) * n.unit;
        let major = (v / (n.step * 5.0)).fract().abs() < 1e-4 || v.abs() < 1e-6;
        let t = if major { 6.0 } else { 4.0 };
        out.push(line(Point::new(x, y - t), Point::new(x, y + t), INK, 1.0));
        if n.labels {
            out.push(label(format_number(v), x, y + t + 1.5));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(items: &[Item]) -> (usize, usize) {
        let s = items
            .iter()
            .filter(|i| matches!(i, Item::Stroke(_)))
            .count();
        let t = items.iter().filter(|i| matches!(i, Item::Text(_))).count();
        (s, t)
    }

    #[test]
    fn coordinate_system_has_axes_grid_and_labels() {
        let items = Template::Coord(CoordSystem::default()).build();
        let (s, t) = counts(&items);
        // 11 + 11 Gitterlinien, 2 Achsen, 2 Pfeile, 20 Teilstriche.
        assert_eq!(s, 22 + 2 + 2 + 20);
        // 20 Zahlen + x + y.
        assert_eq!(t, 22);
        let texts: Vec<String> = items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) => Some(t.text.clone()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"−5".to_owned()) && texts.contains(&"3".to_owned()));
        let without = Template::Coord(CoordSystem {
            grid: false,
            labels: false,
            ..CoordSystem::default()
        })
        .build();
        assert_eq!(counts(&without), (24, 0));
    }

    #[test]
    fn table_and_number_line() {
        let items = Template::Table(Table::default()).build();
        assert_eq!(counts(&items), (5 + 4, 0));
        let n = Template::NumberLine(NumberLine {
            min: 0.0,
            max: 2.0,
            step: 0.5,
            ..NumberLine::default()
        })
        .build();
        let (s, t) = counts(&n);
        assert_eq!((s, t), (2 + 5, 5));
        assert_eq!(format_number(0.5), "0,5");
        assert_eq!(format_number(-2.0), "−2");
    }

    #[test]
    fn calculation_inserts_expression_and_result() {
        let c = Calculation {
            expr: " 2·(3+4)^2 ".into(),
            ..Calculation::default()
        };
        let items = Template::Calc(c).build();
        assert_eq!(counts(&items), (0, 1));
        match items.first() {
            Some(Item::Text(t)) => assert_eq!(t.text, "2·(3+4)^2 = 98"),
            other => panic!("Text erwartet: {other:?}"),
        }
        let bad = Calculation {
            expr: "2+".into(),
            ..Calculation::default()
        };
        assert!(bad.result().is_err());
        assert!(Template::Calc(bad).build().is_empty());
    }

    #[test]
    fn invalid_parameters_give_nothing() {
        let bad = CoordSystem {
            x_min: 3.0,
            x_max: 3.0,
            ..CoordSystem::default()
        };
        assert!(Template::Coord(bad).build().is_empty());
        let huge = NumberLine {
            step: 0.0,
            ..NumberLine::default()
        };
        // Ohne Teilstriche bleibt die Linie.
        assert_eq!(counts(&Template::NumberLine(huge).build()), (2, 0));
    }
}

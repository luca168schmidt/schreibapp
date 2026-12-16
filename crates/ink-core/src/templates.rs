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
    /// Achsennamen, z. B. „x“/„y“, „Re“/„Im“ oder „t in s“/„v in m/s“.
    pub x_name: String,
    pub y_name: String,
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
            x_name: "x".into(),
            y_name: "y".into(),
        }
    }
}

/// Polarkoordinaten-Netz: Kreise und Strahlen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolarGrid {
    /// Größter Radius in Einheiten.
    pub max_r: f32,
    /// Abstand der Kreise in Einheiten.
    pub step: f32,
    /// Winkelabstand der Strahlen in Grad.
    pub angle_step: f32,
    /// Länge einer Einheit in Punkt.
    pub unit: f32,
    pub labels: bool,
}

impl Default for PolarGrid {
    fn default() -> Self {
        Self {
            max_r: 5.0,
            step: 1.0,
            angle_step: 30.0,
            unit: 1.0 / 2.54 * 72.0,
            labels: true,
        }
    }
}

/// Logarithmisches Papier (einfach- oder doppelt-logarithmisch).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogGrid {
    /// Dekaden auf der x-Achse; 0 = linear (10 Teile).
    pub x_decades: u32,
    /// Dekaden auf der y-Achse; 0 = linear (10 Teile).
    pub y_decades: u32,
    /// Startexponent der Beschriftung (10^start).
    pub x_start: i32,
    pub y_start: i32,
    /// Länge einer Dekade (bzw. der ganzen linearen Achse / 10 · 10) in Punkt.
    pub decade: f32,
    pub labels: bool,
}

impl Default for LogGrid {
    fn default() -> Self {
        Self {
            x_decades: 3,
            y_decades: 0,
            x_start: 0,
            y_start: 0,
            decade: 4.0 / 2.54 * 72.0,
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

/// Eine Funktion des Plotters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlotFunction {
    /// z. B. `x^2 - 1`, `y = sin(x)` oder `f(x) = 1/x`.
    pub expr: String,
    pub color: Rgba,
}

impl Default for PlotFunction {
    fn default() -> Self {
        Self {
            expr: String::new(),
            color: PLOT_COLORS[0],
        }
    }
}

/// Standardfarben der Funktionsgraphen (der Reihe nach).
pub const PLOT_COLORS: [Rgba; 6] = [
    Rgba::rgb(0x2F, 0x6F, 0xED),
    Rgba::rgb(0xD9, 0x30, 0x25),
    Rgba::rgb(0x1E, 0x8E, 0x3E),
    Rgba::rgb(0xE3, 0x74, 0x00),
    Rgba::rgb(0x8E, 0x44, 0xAD),
    Rgba::rgb(0x00, 0x89, 0x7B),
];

/// Funktionsplotter: Koordinatensystem plus Graphen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plot {
    pub coord: CoordSystem,
    pub functions: Vec<PlotFunction>,
    /// Strichstärke der Graphen in Punkt.
    pub width: f32,
}

impl Default for Plot {
    fn default() -> Self {
        Self {
            coord: CoordSystem::default(),
            functions: vec![PlotFunction {
                expr: "x^2/2 - 2".into(),
                color: PLOT_COLORS[0],
            }],
            width: 1.6,
        }
    }
}

/// Liest eine Funktion in x; `y =`, `f(x) =` o. Ä. davor wird ignoriert.
///
/// # Errors
/// Bei ungültigem Ausdruck oder anderen Variablen als `x`.
pub fn parse_function(src: &str) -> Result<crate::calc::Expr, String> {
    let body = match src.split_once('=') {
        Some((lhs, rhs)) => {
            let lhs = lhs.trim();
            let ok = lhs == "y"
                || (lhs.ends_with("(x)")
                    && lhs.len() > 3
                    && lhs[..lhs.len() - 3]
                        .chars()
                        .all(|c| c.is_alphabetic() || c == '_' || c.is_ascii_digit()));
            if !ok {
                return Err(format!(
                    "Links vom „=“ bitte nur y oder f(x), nicht „{lhs}“"
                ));
            }
            rhs
        }
        None => src,
    };
    let e = crate::calc::parse(body).map_err(|e| e.to_string())?;
    if let Some(v) = e.variables().into_iter().find(|v| v != "x") {
        return Err(format!("Unbekannte Variable „{v}“ (nur x erlaubt)"));
    }
    Ok(e)
}

/// Darstellung eines booleschen Ausdrucks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LogicKind {
    #[default]
    TruthTable,
    KMap,
    Timing,
}

impl LogicKind {
    pub const ALL: [Self; 3] = [Self::TruthTable, Self::KMap, Self::Timing];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::TruthTable => "Wahrheitstabelle",
            Self::KMap => "KV-Diagramm",
            Self::Timing => "Zeitdiagramm",
        }
    }
}

/// Wahrheitstabelle, KV-Diagramm oder Zeitdiagramm zu einem booleschen Ausdruck.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logic {
    pub expr: String,
    pub kind: LogicKind,
}

impl Default for Logic {
    fn default() -> Self {
        Self {
            expr: "Y = A & B | !C".into(),
            kind: LogicKind::TruthTable,
        }
    }
}

/// Eine der Vorlagen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Template {
    Coord(CoordSystem),
    Table(Table),
    NumberLine(NumberLine),
    Calc(Calculation),
    Plot(Plot),
    Logic(Logic),
    Polar(PolarGrid),
    Log(LogGrid),
    Symbol(crate::circuit::Symbol),
}

impl Template {
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Coord(_) => "Koordinatensystem",
            Self::Table(_) => "Tabelle",
            Self::NumberLine(_) => "Zahlenstrahl",
            Self::Calc(_) => "Rechnung",
            Self::Plot(_) => "Funktionsgraph",
            Self::Logic(l) => l.kind.label(),
            Self::Polar(_) => "Polarkoordinaten",
            Self::Log(_) => "Logarithmenpapier",
            Self::Symbol(s) => s.kind.label(),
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
            Self::Plot(p) => plot(p),
            Self::Logic(l) => logic(l),
            Self::Polar(p) => polar(p),
            Self::Log(l) => log_grid(l),
            Self::Symbol(s) => crate::circuit::build(s),
        }
    }
}

fn style(color: Rgba, width: f32) -> StrokeStyle {
    StrokeStyle {
        pen: PenKind::Ballpoint,
        color,
        width,
        pressure_sensitivity: 0.0,
        ..StrokeStyle::default()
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
    label_sized(text, center_x, top, LABEL_SIZE, INK)
}

fn label_sized(text: String, center_x: f32, top: f32, size: f32, color: Rgba) -> Item {
    let width = text.chars().count() as f32 * size * 0.6 + 2.0;
    Item::Text(TextItem::new(
        text.clone(),
        vec![text],
        size,
        color,
        width,
        Point::new(center_x - width * 0.5, top),
    ))
}

/// Text mittig in eine Zelle (Mitte `cx`, `cy`).
fn cell_text(text: String, cx: f32, cy: f32, size: f32, color: Rgba) -> Item {
    label_sized(
        text,
        cx,
        cy - size * TextItem::LINE_HEIGHT * 0.5,
        size,
        color,
    )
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
        let xn = c.x_name.trim();
        if !xn.is_empty() {
            let half = xn.chars().count() as f32 * LABEL_SIZE * 0.3;
            out.push(label(xn.to_owned(), w + over - half + 4.0, ax + tick + 1.5));
        }
        let yn = c.y_name.trim();
        if !yn.is_empty() {
            let half = yn.chars().count() as f32 * LABEL_SIZE * 0.3;
            out.push(label(
                yn.to_owned(),
                ay + 7.0 + half,
                -over - LABEL_SIZE * 1.6,
            ));
        }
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

/// Teilstück eines Graphen auf `[lo, hi]` in y beschneiden.
fn clip_y(a: (f64, f64), b: (f64, f64), lo: f64, hi: f64) -> Option<((f64, f64), (f64, f64))> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let dy = b.1 - a.1;
    for (p, q) in [(-dy, a.1 - lo), (dy, hi - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + dy * t);
    Some((at(t0), at(t1)))
}

/// Abtastpunkte eines Graphen als Polylinien in Werte-Koordinaten.
/// Unterbricht bei Definitionslücken und Polstellen, beschneidet auf `y0..y1`.
#[must_use]
pub fn sample_function(
    f: &crate::calc::Expr,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    samples: usize,
) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let n = samples.clamp(2, 20_000);
    let range = y1 - y0;
    let eval = |x: f64| f.eval_with("x", x);
    let mut prev: Option<(f64, f64)> = None;
    let flush = |cur: &mut Vec<(f64, f64)>, out: &mut Vec<Vec<(f64, f64)>>| {
        if cur.len() >= 2 {
            out.push(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    for i in 0..=n {
        let x = x0 + (x1 - x0) * i as f64 / n as f64;
        let y = eval(x);
        let p = (x, y);
        if !y.is_finite() {
            flush(&mut cur, &mut out);
            prev = None;
            continue;
        }
        if let Some(a) = prev {
            // Polstelle: großer Sprung, und die Mitte liegt nicht dazwischen.
            let jump = (p.1 - a.1).abs() > range * 0.25 && {
                let m = eval((a.0 + p.0) * 0.5);
                !m.is_finite() || m < a.1.min(p.1) || m > a.1.max(p.1)
            };
            if jump {
                flush(&mut cur, &mut out);
            } else if let Some((s, e)) = clip_y(a, p, y0, y1) {
                let joined = cur
                    .last()
                    .is_some_and(|l| (l.0 - s.0).abs() < 1e-12 && (l.1 - s.1).abs() < 1e-9);
                if !joined {
                    flush(&mut cur, &mut out);
                    cur.push(s);
                }
                cur.push(e);
            } else {
                flush(&mut cur, &mut out);
            }
        }
        prev = Some(p);
    }
    flush(&mut cur, &mut out);
    out
}

fn plot(p: &Plot) -> Vec<Item> {
    let mut out = coord(&p.coord);
    if out.is_empty() {
        return out;
    }
    let c = &p.coord;
    let (x0, x1) = (c.x_min.min(c.x_max), c.x_max.max(c.x_min));
    let (y0, y1) = (c.y_min.min(c.y_max), c.y_max.max(c.y_min));
    let u = c.unit;
    // Etwa alle 0,75 pt ein Abtastpunkt.
    let samples = ((x1 - x0) * u / 0.75).ceil() as usize;
    let width = p.width.clamp(0.3, 8.0);
    for func in &p.functions {
        let Ok(e) = parse_function(&func.expr) else {
            continue;
        };
        for seg in sample_function(
            &e,
            f64::from(x0),
            f64::from(x1),
            f64::from(y0),
            f64::from(y1),
            samples,
        ) {
            let pts: Vec<Point> = seg
                .iter()
                .map(|&(x, y)| Point::new((x as f32 - x0) * u, (y1 - y as f32) * u))
                .collect();
            out.push(polyline(&pts, func.color, width));
        }
    }
    out
}

const LOGIC_SIZE: f32 = 10.0;
/// Farbe der Einsen in Tabelle und KV-Diagramm.
const ONE: Rgba = Rgba::rgb(0x2F, 0x6F, 0xED);

fn bit(b: bool) -> String {
    if b { "1" } else { "0" }.into()
}

fn logic(l: &Logic) -> Vec<Item> {
    let Ok(f) = crate::logic::parse(&l.expr) else {
        return Vec::new();
    };
    let name = crate::logic::output_name(&l.expr);
    match l.kind {
        LogicKind::TruthTable => truth_table(&f, &name),
        LogicKind::KMap => kmap(&f, &name),
        LogicKind::Timing => timing(&f, &name),
    }
}

fn truth_table(f: &crate::logic::Formula, name: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let n = f.vars.len();
    let rows = (1usize << n) + 1;
    let (cw, ch) = (26.0_f32, 17.0_f32);
    let out_w = (name.chars().count() as f32 * LOGIC_SIZE * 0.6 + 14.0).max(cw);
    let w = n as f32 * cw + out_w;
    let h = rows as f32 * ch;
    out.push(line(Point::new(0.0, 0.0), Point::new(w, 0.0), INK, 1.0));
    out.push(line(Point::new(0.0, ch), Point::new(w, ch), INK, 1.6));
    out.push(line(Point::new(0.0, h), Point::new(w, h), INK, 1.0));
    for c in 0..=n {
        let x = c as f32 * cw;
        let width = if c == n && n > 0 { 1.6 } else { 1.0 };
        out.push(line(Point::new(x, 0.0), Point::new(x, h), INK, width));
    }
    out.push(line(Point::new(w, 0.0), Point::new(w, h), INK, 1.0));
    for (i, v) in f.vars.iter().enumerate() {
        out.push(cell_text(
            v.clone(),
            (i as f32 + 0.5) * cw,
            ch * 0.5,
            LOGIC_SIZE,
            INK,
        ));
    }
    let ox = n as f32 * cw + out_w * 0.5;
    out.push(cell_text(name.to_owned(), ox, ch * 0.5, LOGIC_SIZE, INK));
    for (r, y) in f.outputs().into_iter().enumerate() {
        let cy = (r as f32 + 1.5) * ch;
        for (i, b) in f.row_values(r).into_iter().enumerate() {
            out.push(cell_text(
                bit(b),
                (i as f32 + 0.5) * cw,
                cy,
                LOGIC_SIZE,
                INK,
            ));
        }
        out.push(cell_text(
            bit(y),
            ox,
            cy,
            LOGIC_SIZE,
            if y { ONE } else { INK },
        ));
    }
    out
}

fn kmap(f: &crate::logic::Formula, name: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let n = f.vars.len();
    if !(1..=4).contains(&n) {
        return out;
    }
    let row_bits = n / 2;
    let col_bits = n - row_bits;
    let rows = crate::logic::gray(row_bits);
    let cols = crate::logic::gray(col_bits);
    let values = f.outputs();
    let c = 30.0_f32;
    let (x0, y0) = (c * 1.4, c);
    let w = cols.len() as f32 * c;
    let h = rows.len() as f32 * c;
    for i in 0..=rows.len() {
        let y = y0 + i as f32 * c;
        out.push(line(Point::new(x0, y), Point::new(x0 + w, y), INK, 1.0));
    }
    for j in 0..=cols.len() {
        let x = x0 + j as f32 * c;
        out.push(line(Point::new(x, y0), Point::new(x, y0 + h), INK, 1.0));
    }
    // Ecke: Zeilenvariablen \ Spaltenvariablen.
    out.push(line(Point::new(0.0, 0.0), Point::new(x0, y0), INK, 0.8));
    let row_names: String = f.vars[..row_bits].concat();
    let col_names: String = f.vars[row_bits..].concat();
    out.push(cell_text(col_names, x0 * 0.68, y0 * 0.3, LOGIC_SIZE, INK));
    out.push(cell_text(row_names, x0 * 0.3, y0 * 0.72, LOGIC_SIZE, INK));
    let code = |v: usize, bits: usize| -> String {
        (0..bits)
            .rev()
            .map(|k| if (v >> k) & 1 == 1 { '1' } else { '0' })
            .collect()
    };
    for (j, &g) in cols.iter().enumerate() {
        out.push(cell_text(
            code(g, col_bits),
            x0 + (j as f32 + 0.5) * c,
            y0 * 0.5 + 4.0,
            LOGIC_SIZE,
            INK,
        ));
    }
    for (i, &g) in rows.iter().enumerate() {
        out.push(cell_text(
            code(g, row_bits),
            x0 * 0.55,
            y0 + (i as f32 + 0.5) * c,
            LOGIC_SIZE,
            INK,
        ));
    }
    for (i, &gr) in rows.iter().enumerate() {
        for (j, &gc) in cols.iter().enumerate() {
            let idx = (gr << col_bits) | gc;
            let v = values.get(idx).copied().unwrap_or(false);
            out.push(cell_text(
                bit(v),
                x0 + (j as f32 + 0.5) * c,
                y0 + (i as f32 + 0.5) * c,
                LOGIC_SIZE + 2.0,
                if v { ONE } else { INK },
            ));
        }
    }
    out.push(label_sized(
        name.to_owned(),
        x0 + w * 0.5,
        y0 + h + 6.0,
        LOGIC_SIZE,
        INK,
    ));
    out
}

fn timing(f: &crate::logic::Formula, name: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let n = f.vars.len();
    let steps = 1usize << n;
    let step_w = if n >= 5 { 10.0 } else { 18.0_f32 };
    let row_h = 24.0_f32;
    let x0 = 34.0_f32;
    let values = f.outputs();
    let mut signals: Vec<(String, Vec<bool>, Rgba)> = f
        .vars
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let bits = (0..steps).map(|r| f.row_values(r)[i]).collect();
            (v.clone(), bits, INK)
        })
        .collect();
    signals.push((name.to_owned(), values, ONE));
    let total_h = signals.len() as f32 * row_h;
    for t in 0..=steps {
        let x = x0 + t as f32 * step_w;
        out.push(line(Point::new(x, 0.0), Point::new(x, total_h), GRID, 0.4));
    }
    for (k, (label_text, bits, color)) in signals.into_iter().enumerate() {
        let top = k as f32 * row_h;
        let hi = top + 5.0;
        let lo = top + row_h - 5.0;
        out.push(cell_text(
            label_text,
            x0 * 0.45,
            top + row_h * 0.5,
            LOGIC_SIZE,
            INK,
        ));
        let mut pts = Vec::with_capacity(steps * 2);
        for (t, b) in bits.into_iter().enumerate() {
            let y = if b { hi } else { lo };
            pts.push(Point::new(x0 + t as f32 * step_w, y));
            pts.push(Point::new(x0 + (t + 1) as f32 * step_w, y));
        }
        out.push(polyline(&pts, color, 1.4));
    }
    out
}

fn polar(p: &PolarGrid) -> Vec<Item> {
    let mut out = Vec::new();
    if !positive(p.max_r) || !positive(p.unit) || !positive(p.step) {
        return out;
    }
    let rmax = p.max_r * p.unit;
    let c = Point::new(rmax + 16.0, rmax + 16.0);
    let rings = ((p.max_r / p.step).floor() as usize).min(200);
    for k in 1..=rings {
        let r = k as f32 * p.step * p.unit;
        let n = ((r * 0.6) as usize).clamp(24, 720);
        let pts: Vec<Point> = (0..=n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                Point::new(c.x + r * a.cos(), c.y - r * a.sin())
            })
            .collect();
        let outer = k == rings;
        out.push(polyline(
            &pts,
            if outer { INK } else { GRID },
            if outer { 1.0 } else { 0.5 },
        ));
        if p.labels {
            out.push(label(
                format_number(k as f32 * p.step),
                c.x + r - 5.0,
                c.y + 2.0,
            ));
        }
    }
    let r_end = rings as f32 * p.step * p.unit;
    if p.angle_step >= 1.0 {
        let spokes = ((360.0 / p.angle_step).floor() as usize).min(360);
        for k in 0..spokes {
            let deg = k as f32 * p.angle_step;
            let a = deg.to_radians();
            let dir = Point::new(a.cos(), -a.sin());
            let axis = (deg % 90.0).abs() < 1e-3;
            out.push(line(
                c,
                c + dir * r_end,
                if axis { INK } else { GRID },
                if axis { 1.0 } else { 0.5 },
            ));
            if p.labels {
                let t = c + dir * (r_end + 9.0);
                out.push(label(
                    format!("{}°", format_number(deg)),
                    t.x,
                    t.y - LABEL_SIZE * 0.65,
                ));
            }
        }
    }
    out
}

/// Positionen (0..1) der Teilstriche einer Achse mit `decades` Dekaden (0 = linear).
fn log_positions(decades: u32) -> Vec<(f32, bool)> {
    if decades == 0 {
        return (0..=10).map(|i| (i as f32 / 10.0, i % 5 == 0)).collect();
    }
    let d = decades.min(8);
    let mut v = Vec::new();
    for k in 0..d {
        for m in 1..10 {
            let pos = (k as f32 + (m as f32).log10()) / d as f32;
            v.push((pos, m == 1));
        }
    }
    v.push((1.0, true));
    v
}

fn log_grid(l: &LogGrid) -> Vec<Item> {
    let mut out = Vec::new();
    if !positive(l.decade) {
        return out;
    }
    let len = |d: u32| if d == 0 { 3.0 } else { d.min(8) as f32 } * l.decade;
    let (w, h) = (len(l.x_decades), len(l.y_decades));
    for (pos, major) in log_positions(l.x_decades) {
        let x = pos * w;
        let edge = pos <= 0.0 || pos >= 1.0;
        out.push(line(
            Point::new(x, 0.0),
            Point::new(x, h),
            if major || edge { INK } else { GRID },
            if edge {
                1.0
            } else if major {
                0.7
            } else {
                0.4
            },
        ));
    }
    for (pos, major) in log_positions(l.y_decades) {
        let y = h - pos * h;
        let edge = pos <= 0.0 || pos >= 1.0;
        out.push(line(
            Point::new(0.0, y),
            Point::new(w, y),
            if major || edge { INK } else { GRID },
            if edge {
                1.0
            } else if major {
                0.7
            } else {
                0.4
            },
        ));
    }
    if l.labels {
        let decade_label = |e: i32| format!("10^{e}").replace('-', "−");
        if l.x_decades > 0 {
            for k in 0..=l.x_decades.min(8) {
                let x = k as f32 * l.decade;
                out.push(label(decade_label(l.x_start + k as i32), x, h + 3.0));
            }
        }
        if l.y_decades > 0 {
            for k in 0..=l.y_decades.min(8) {
                let y = h - k as f32 * l.decade;
                let text = decade_label(l.y_start + k as i32);
                let width = text.chars().count() as f32 * LABEL_SIZE * 0.6 + 2.0;
                out.push(label(text, -4.0 - width * 0.5, y - LABEL_SIZE * 0.65));
            }
        }
    }
    out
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
    fn plotter_breaks_at_poles_and_clips() {
        let parabola = parse_function("y = x^2").unwrap_or_else(|e| panic!("{e}"));
        // x² auf [-3, 3], y bis 4: zwei Teilbögen fallen weg, ein Stück bleibt.
        let segs = sample_function(&parabola, -3.0, 3.0, -1.0, 4.0, 600);
        assert_eq!(segs.len(), 1);
        for &(_, y) in segs.iter().flatten() {
            assert!((-1.0 - 1e-9..=4.0 + 1e-9).contains(&y));
        }
        // 1/x: Polstelle bei 0 → zwei Äste, keine senkrechte Linie.
        let hyper = parse_function("f(x)=1/x").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(sample_function(&hyper, -5.0, 5.0, -5.0, 5.0, 1001).len(), 2);
        // tan auf [-5, 5]: Polstellen bei ±π/2, ±3π/2 → fünf Äste.
        let tan = parse_function("tan(x)").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(sample_function(&tan, -5.0, 5.0, -5.0, 5.0, 2000).len(), 5);
        // sqrt: Definitionslücke links.
        let root = parse_function("sqrt(x)").unwrap_or_else(|e| panic!("{e}"));
        let segs = sample_function(&root, -5.0, 5.0, -5.0, 5.0, 500);
        assert_eq!(segs.len(), 1);
        assert!(segs[0][0].0 >= -0.02);
        assert!(parse_function("a*x").is_err());
        assert!(parse_function("g = x").is_err());
        // Plot = Koordinatensystem + Graph.
        let items = Template::Plot(Plot::default()).build();
        let base = Template::Coord(CoordSystem::default()).build().len();
        assert!(items.len() > base);
    }

    #[test]
    fn logic_views() {
        let tt = Template::Logic(Logic {
            expr: "Y = A & B".into(),
            kind: LogicKind::TruthTable,
        })
        .build();
        // 3 Spalten x 5 Zeilen Texte (Kopf + 4 Zeilen).
        assert_eq!(counts(&tt).1, 3 * 5);
        let km = Template::Logic(Logic {
            expr: "A B C D".into(),
            kind: LogicKind::KMap,
        })
        .build();
        // 16 Zellen + 4 + 4 Kopfzeilen + 2 Ecknamen + Name.
        assert_eq!(counts(&km).1, 16 + 8 + 2 + 1);
        let ones = km
            .iter()
            .filter(|i| matches!(i, Item::Text(t) if t.text == "1"))
            .count();
        assert_eq!(ones, 1);
        let td = Template::Logic(Logic {
            expr: "A ^ B".into(),
            kind: LogicKind::Timing,
        })
        .build();
        // 5 Rasterlinien + 3 Signale.
        assert_eq!(counts(&td), (5 + 3, 3));
        let bad = Logic {
            expr: "A &".into(),
            ..Logic::default()
        };
        assert!(Template::Logic(bad).build().is_empty());
        let too_many = Logic {
            expr: "A B C D E".into(),
            kind: LogicKind::KMap,
        };
        assert!(Template::Logic(too_many).build().is_empty());
    }

    #[test]
    fn polar_and_log_paper() {
        let p = Template::Polar(PolarGrid::default()).build();
        // 5 Kreise + 12 Strahlen; 5 Radien- + 12 Winkelbeschriftungen.
        assert_eq!(counts(&p), (5 + 12, 5 + 12));
        let semi = Template::Log(LogGrid::default()).build();
        // x: 3 Dekaden · 9 + 1 Linien, y: 11 lineare Linien; 4 Beschriftungen.
        assert_eq!(counts(&semi), (28 + 11, 4));
        let loglog = Template::Log(LogGrid {
            x_decades: 2,
            y_decades: 2,
            ..LogGrid::default()
        })
        .build();
        assert_eq!(counts(&loglog), (19 + 19, 3 + 3));
        // Achsennamen frei wählbar (komplexe Ebene).
        let complex = Template::Coord(CoordSystem {
            x_name: "Re".into(),
            y_name: "Im".into(),
            ..CoordSystem::default()
        })
        .build();
        assert!(
            complex
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.text == "Im"))
        );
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

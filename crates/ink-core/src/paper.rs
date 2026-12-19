//! Papiervorlagen. Der Hintergrund ist eine eigene Ebene und kann jederzeit
//! gewechselt werden, ohne die Inhalte der Seite zu verändern.

use crate::color::Rgba;
use crate::document::PT_PER_MM;
use crate::geom::{Point, Rect};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperKind {
    #[default]
    Blank,
    Lined,
    Grid,
    Dotted,
    Millimeter,
    Music,
    Cornell,
    Hexagonal,
    Isometric,
    /// Einfach-logarithmisch: senkrecht in Dekaden, waagerecht linear.
    Logarithmic,
    Smith,
}

impl PaperKind {
    pub const ALL: [Self; 11] = [
        Self::Blank,
        Self::Lined,
        Self::Grid,
        Self::Dotted,
        Self::Millimeter,
        Self::Music,
        Self::Cornell,
        Self::Hexagonal,
        Self::Isometric,
        Self::Logarithmic,
        Self::Smith,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Blank => "Blanko",
            Self::Lined => "Liniert",
            Self::Grid => "Kariert",
            Self::Dotted => "Gepunktet",
            Self::Millimeter => "Millimeter",
            Self::Music => "Notenlinien",
            Self::Cornell => "Cornell",
            Self::Hexagonal => "Hexagonal",
            Self::Isometric => "Isometrisch",
            Self::Logarithmic => "Logarithmisch",
            Self::Smith => "Smith-Diagramm",
        }
    }

    /// Üblicher Abstand in mm für neue Vorlagen dieser Art.
    #[must_use]
    pub const fn default_spacing_mm(self) -> f32 {
        match self {
            Self::Blank | Self::Lined | Self::Cornell => 8.0,
            Self::Grid | Self::Dotted | Self::Hexagonal | Self::Isometric => 5.0,
            Self::Logarithmic => 5.0,
            Self::Millimeter | Self::Smith => 1.0,
            Self::Music => 2.0,
        }
    }

    /// Hat der Abstand bei dieser Vorlage eine Wirkung?
    #[must_use]
    pub const fn uses_spacing(self) -> bool {
        !matches!(self, Self::Blank | Self::Millimeter | Self::Smith)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaperTemplate {
    pub kind: PaperKind,
    /// Linien- bzw. Kästchenabstand in Millimetern.
    pub spacing_mm: f32,
    pub line_color: Rgba,
    pub paper_color: Rgba,
    /// Eigene Ränder: das Muster bleibt innerhalb. `None` = ganze Seite
    /// (ältere Dateien kennen das Feld nicht).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margins_mm: Option<Margins>,
}

impl Default for PaperTemplate {
    fn default() -> Self {
        Self {
            kind: PaperKind::Blank,
            spacing_mm: 8.0,
            line_color: Rgba::rgb(0xC8, 0xD3, 0xE0),
            paper_color: Rgba::WHITE,
            margins_mm: None,
        }
    }
}

/// Ränder einer Papiervorlage in Millimetern.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Margins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Margins {
    /// Größter erlaubter Rand je Seite in mm.
    pub const MAX_MM: f32 = 100.0;

    #[must_use]
    pub fn is_zero(&self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .iter()
            .all(|v| *v <= 0.0)
    }

    /// Innenbereich einer Seite `w`×`h` (Punkt).
    #[must_use]
    pub fn inner(&self, w: f32, h: f32) -> Rect {
        let c = |v: f32| v.clamp(0.0, Self::MAX_MM) * PT_PER_MM;
        Rect::new(
            Point::new(c(self.left), c(self.top)),
            Point::new(w - c(self.right), h - c(self.bottom)),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Paper(PaperTemplate),
    /// Seite eines eingebetteten PDFs. `paper` liefert Papierfarbe und ein
    /// optionales Muster, das über dem PDF liegt (Standard: leer, weiß).
    Pdf {
        asset: crate::asset::AssetId,
        page: u32,
        #[serde(default = "PaperTemplate::blank")]
        paper: PaperTemplate,
    },
}

impl Default for Background {
    fn default() -> Self {
        Self::Paper(PaperTemplate::default())
    }
}

/// Ein Element der Papiervorlage in Seitenkoordinaten (Punkt).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaperMark {
    Line {
        a: Point,
        b: Point,
        /// Strichstärke in Punkt.
        width: f32,
        color: Rgba,
    },
    Dot {
        c: Point,
        r: f32,
        color: Rgba,
    },
}

/// Rand oben für linierte Vorlagen in mm.
const TOP_MARGIN_MM: f32 = 20.0;
/// Randlinie links bei liniertem Papier in mm.
const LINED_MARGIN_MM: f32 = 25.0;
const MARGIN_COLOR: Rgba = Rgba::rgb(0xE8, 0x9A, 0x9A);

impl PaperTemplate {
    /// Leere weiße Vorlage (Standard für PDF-Seiten).
    #[must_use]
    pub fn blank() -> Self {
        Self::default()
    }

    /// Vorlage dieser Art mit üblichem Abstand.
    #[must_use]
    pub fn of_kind(kind: PaperKind) -> Self {
        Self {
            kind,
            spacing_mm: kind.default_spacing_mm(),
            ..Self::default()
        }
    }

    /// Linien und Punkte der Vorlage für eine Seite der Größe `w`×`h` (Punkt).
    ///
    /// `visible` begrenzt die Ausgabe auf den sichtbaren Teil der Seite,
    /// `min_pitch` (Punkt) blendet Raster aus, die feiner als dieser Abstand
    /// wären (Detailstufe beim Herauszoomen und für Miniaturen).
    #[must_use]
    pub fn marks(&self, w: f32, h: f32, visible: Rect, min_pitch: f32) -> Vec<PaperMark> {
        let Some(m) = self.margins_mm.filter(|m| !m.is_zero()) else {
            return self.marks_full(w, h, visible, min_pitch);
        };
        let inner = m.inner(w, h);
        let vis = Rect::new(
            Point::new(
                visible.min.x.max(inner.min.x),
                visible.min.y.max(inner.min.y),
            ),
            Point::new(
                visible.max.x.min(inner.max.x),
                visible.max.y.min(inner.max.y),
            ),
        );
        if vis.is_empty() {
            return Vec::new();
        }
        // Muster wie auf der ganzen Seite, dann auf den Innenbereich beschneiden.
        let mut out = Vec::new();
        for mark in self.marks_full(w, h, vis, min_pitch) {
            match mark {
                PaperMark::Line { a, b, width, color } => {
                    push_clipped(&mut out, a, b, inner, width, color);
                }
                PaperMark::Dot { c, .. } => {
                    if inner.contains(c) {
                        out.push(mark);
                    }
                }
            }
        }
        out
    }

    fn marks_full(&self, w: f32, h: f32, visible: Rect, min_pitch: f32) -> Vec<PaperMark> {
        let mut out = Vec::new();
        let sp = (self.spacing_mm.clamp(0.5, 50.0)) * PT_PER_MM;
        let lc = self.line_color;
        let thin = 0.5;
        let vis = Rect::new(
            Point::new(visible.min.x.max(0.0), visible.min.y.max(0.0)),
            Point::new(visible.max.x.min(w), visible.max.y.min(h)),
        );
        if vis.is_empty() {
            return out;
        }
        let hlines = |out: &mut Vec<PaperMark>,
                      y0: f32,
                      y1: f32,
                      x0: f32,
                      x1: f32,
                      pitch: f32,
                      width: f32,
                      color: Rgba| {
            if pitch < min_pitch || pitch <= 0.0 {
                return;
            }
            let start = ((vis.min.y.max(y0) - y0) / pitch).ceil().max(0.0) as usize;
            let mut i = start;
            loop {
                let y = y0 + i as f32 * pitch;
                if y > y1.min(vis.max.y) + 1e-3 {
                    break;
                }
                out.push(PaperMark::Line {
                    a: Point::new(x0, y),
                    b: Point::new(x1, y),
                    width,
                    color,
                });
                i += 1;
            }
        };
        let vlines = |out: &mut Vec<PaperMark>,
                      x0: f32,
                      x1: f32,
                      y0: f32,
                      y1: f32,
                      pitch: f32,
                      width: f32,
                      color: Rgba| {
            if pitch < min_pitch || pitch <= 0.0 {
                return;
            }
            let start = ((vis.min.x.max(x0) - x0) / pitch).ceil().max(0.0) as usize;
            let mut i = start;
            loop {
                let x = x0 + i as f32 * pitch;
                if x > x1.min(vis.max.x) + 1e-3 {
                    break;
                }
                out.push(PaperMark::Line {
                    a: Point::new(x, y0),
                    b: Point::new(x, y1),
                    width,
                    color,
                });
                i += 1;
            }
        };
        let line = |out: &mut Vec<PaperMark>, a: Point, b: Point, width: f32, color: Rgba| {
            out.push(PaperMark::Line { a, b, width, color });
        };
        let top = TOP_MARGIN_MM * PT_PER_MM;
        match self.kind {
            PaperKind::Blank => {}
            PaperKind::Lined => {
                hlines(&mut out, top, h - sp * 0.5, 0.0, w, sp, thin, lc);
                let mx = LINED_MARGIN_MM * PT_PER_MM;
                if mx < w {
                    line(
                        &mut out,
                        Point::new(mx, 0.0),
                        Point::new(mx, h),
                        thin,
                        MARGIN_COLOR,
                    );
                }
            }
            PaperKind::Grid => {
                // Raster an der Seitenmitte ausrichten, damit die Ränder symmetrisch sind.
                let ox = (w % sp) * 0.5;
                let oy = (h % sp) * 0.5;
                hlines(&mut out, oy, h, 0.0, w, sp, thin, lc);
                vlines(&mut out, ox, w, 0.0, h, sp, thin, lc);
            }
            PaperKind::Dotted => {
                if sp >= min_pitch {
                    let ox = (w % sp) * 0.5;
                    let oy = (h % sp) * 0.5;
                    let iy0 = ((vis.min.y - oy) / sp).ceil().max(0.0) as usize;
                    let ix0 = ((vis.min.x - ox) / sp).ceil().max(0.0) as usize;
                    let r = 0.6_f32.max(sp * 0.04);
                    let mut iy = iy0;
                    while oy + iy as f32 * sp <= vis.max.y {
                        let mut ix = ix0;
                        while ox + ix as f32 * sp <= vis.max.x {
                            out.push(PaperMark::Dot {
                                c: Point::new(ox + ix as f32 * sp, oy + iy as f32 * sp),
                                r,
                                color: lc.darker(0.25),
                            });
                            ix += 1;
                        }
                        iy += 1;
                    }
                }
            }
            PaperKind::Millimeter => {
                let mm = PT_PER_MM;
                let light = lc.faded(0x90);
                let strong = lc.darker(0.3);
                // Von fein nach grob, damit gröbere Linien oben liegen.
                for (pitch, width, color, skip) in [
                    (mm, 0.25, light, 5usize),
                    (mm * 5.0, 0.45, lc, 2usize),
                    (mm * 10.0, 0.7, strong, 0usize),
                ] {
                    let mut tmp = Vec::new();
                    hlines(&mut tmp, 0.0, h, 0.0, w, pitch, width, color);
                    vlines(&mut tmp, 0.0, w, 0.0, h, pitch, width, color);
                    // Linien, die eine gröbere Stufe ohnehin zeichnet, auslassen.
                    out.extend(tmp.into_iter().filter(|m| {
                        if skip == 0 {
                            return true;
                        }
                        let PaperMark::Line { a, b, .. } = m else {
                            return true;
                        };
                        let v = if (a.x - b.x).abs() < 1e-3 { a.x } else { a.y };
                        let k = (v / pitch).round() as usize;
                        !k.is_multiple_of(skip)
                    }));
                }
            }
            PaperKind::Music => {
                // Notensystem: 5 Linien im Abstand `sp`, Systeme im Abstand 12·sp.
                let side = 15.0 * PT_PER_MM;
                let system = sp * 12.0;
                if sp * 1.5 >= min_pitch {
                    let mut y = top;
                    while y + sp * 4.0 <= h - 10.0 * PT_PER_MM {
                        if y + sp * 4.0 >= vis.min.y && y <= vis.max.y {
                            for k in 0..5 {
                                let yy = y + k as f32 * sp;
                                line(
                                    &mut out,
                                    Point::new(side, yy),
                                    Point::new(w - side, yy),
                                    0.6,
                                    lc.darker(0.35),
                                );
                            }
                        }
                        y += system;
                    }
                }
            }
            PaperKind::Cornell => {
                let header = (top + sp).min(h * 0.2);
                let summary = h - h * 0.2;
                let cue = w * 0.3;
                let strong = lc.darker(0.35);
                hlines(
                    &mut out,
                    header + sp,
                    summary - sp * 0.5,
                    0.0,
                    w,
                    sp,
                    thin,
                    lc,
                );
                line(
                    &mut out,
                    Point::new(0.0, header),
                    Point::new(w, header),
                    1.0,
                    strong,
                );
                line(
                    &mut out,
                    Point::new(cue, header),
                    Point::new(cue, summary),
                    1.0,
                    strong,
                );
                line(
                    &mut out,
                    Point::new(0.0, summary),
                    Point::new(w, summary),
                    1.0,
                    strong,
                );
            }
            PaperKind::Hexagonal => hexagons(&mut out, w, h, sp, vis, min_pitch, lc),
            PaperKind::Isometric => isometric(&mut out, w, h, sp, vis, min_pitch, lc),
            PaperKind::Logarithmic => {
                // Linear waagerecht (Abstand `sp`, jede 10. Linie kräftig),
                // senkrecht Dekaden zu je 10·`sp`, von unten nach oben.
                let strong = lc.darker(0.3);
                if sp >= min_pitch {
                    let mut tmp = Vec::new();
                    vlines(&mut tmp, 0.0, w, 0.0, h, sp, thin, lc);
                    out.extend(tmp.into_iter().map(|m| match m {
                        PaperMark::Line { a, b, .. } if ((a.x / sp).round() as i64) % 10 == 0 => {
                            PaperMark::Line {
                                a,
                                b,
                                width: 0.8,
                                color: strong,
                            }
                        }
                        other => other,
                    }));
                }
                let decade = sp * 10.0;
                let mut d = 0usize;
                while (d as f32) * decade < h {
                    let base = h - d as f32 * decade;
                    for k in 1..10u32 {
                        let y = base - decade * (k as f32).log10();
                        let gap = decade * ((k as f32).log10() - ((k - 1).max(1) as f32).log10());
                        if k > 1 && gap < min_pitch {
                            continue;
                        }
                        if y < vis.min.y - 1.0 || y > vis.max.y + 1.0 || y < 0.0 {
                            continue;
                        }
                        let (width, color) = if k == 1 { (0.8, strong) } else { (thin, lc) };
                        line(&mut out, Point::new(0.0, y), Point::new(w, y), width, color);
                    }
                    d += 1;
                }
            }
            PaperKind::Smith => smith(&mut out, w, h, vis, lc),
        }
        out
    }
}

/// Strecke `a`–`b` auf das Rechteck `r` beschneiden (Liang-Barsky).
fn clip_segment(a: Point, b: Point, r: Rect) -> Option<(Point, Point)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let mut t0 = 0.0_f32;
    let mut t1 = 1.0_f32;
    for (p, q) in [
        (-dx, a.x - r.min.x),
        (dx, r.max.x - a.x),
        (-dy, a.y - r.min.y),
        (dy, r.max.y - a.y),
    ] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((
        Point::new(a.x + dx * t0, a.y + dy * t0),
        Point::new(a.x + dx * t1, a.y + dy * t1),
    ))
}

fn push_clipped(out: &mut Vec<PaperMark>, a: Point, b: Point, vis: Rect, width: f32, color: Rgba) {
    if let Some((a, b)) = clip_segment(a, b, vis)
        && (a.x - b.x).abs() + (a.y - b.y).abs() > 1e-3
    {
        out.push(PaperMark::Line { a, b, width, color });
    }
}

/// Sechseck-Raster (Spitze oben), Kantenlänge `s`.
fn hexagons(
    out: &mut Vec<PaperMark>,
    w: f32,
    h: f32,
    s: f32,
    vis: Rect,
    min_pitch: f32,
    color: Rgba,
) {
    if s < min_pitch || s <= 0.0 {
        return;
    }
    let dx = 3.0_f32.sqrt() * s;
    let dy = 1.5 * s;
    // Raster an der Seitenmitte ausrichten.
    let ox = (w % dx) * 0.5;
    let oy = (h % dy) * 0.5;
    let r0 = (((vis.min.y - oy) / dy).floor() as i64 - 1).max(-1);
    let r1 = ((vis.max.y - oy) / dy).ceil() as i64 + 1;
    let c0 = (((vis.min.x - ox) / dx).floor() as i64 - 1).max(-1);
    let c1 = ((vis.max.x - ox) / dx).ceil() as i64 + 1;
    let corner = |c: Point, k: usize| {
        let a = (-90.0 + 60.0 * k as f32).to_radians();
        Point::new(c.x + s * a.cos(), c.y + s * a.sin())
    };
    for row in r0..=r1 {
        let shift = if row.rem_euclid(2) == 1 {
            dx * 0.5
        } else {
            0.0
        };
        for col in c0..=c1 {
            let c = Point::new(ox + shift + col as f32 * dx, oy + row as f32 * dy);
            // Je Zelle drei Kanten (oben links, oben rechts, rechts); die übrigen
            // zeichnen die Nachbarn.
            for (i, j) in [(5, 0), (0, 1), (1, 2)] {
                push_clipped(out, corner(c, i), corner(c, j), vis, 0.5, color);
            }
        }
    }
}

/// Isometrisches Raster: senkrechte Linien und zwei Scharen unter ±30°,
/// alle im Abstand `s` – zusammen ein Gitter aus gleichseitigen Dreiecken.
fn isometric(
    out: &mut Vec<PaperMark>,
    w: f32,
    h: f32,
    s: f32,
    vis: Rect,
    min_pitch: f32,
    color: Rgba,
) {
    if s < min_pitch || s <= 0.0 {
        return;
    }
    let ox = (w % s) * 0.5;
    let origin = Point::new(ox, 0.0);
    let (sin30, cos30) = (0.5_f32, 3.0_f32.sqrt() * 0.5);
    // Normalen der drei Scharen (0°, 60°, 120°).
    for n in [(1.0_f32, 0.0_f32), (sin30, cos30), (-sin30, cos30)] {
        let d = (-n.1, n.0);
        let proj = |p: Point| (p.x - origin.x) * n.0 + (p.y - origin.y) * n.1;
        let corners = [
            vis.min,
            Point::new(vis.max.x, vis.min.y),
            vis.max,
            Point::new(vis.min.x, vis.max.y),
        ];
        let lo = corners.iter().map(|&p| proj(p)).fold(f32::MAX, f32::min);
        let hi = corners.iter().map(|&p| proj(p)).fold(f32::MIN, f32::max);
        let len = (w + h) * 2.0;
        let mut k = (lo / s).ceil() as i64;
        while (k as f32) * s <= hi + 1e-3 {
            let off = k as f32 * s;
            let p = Point::new(origin.x + n.0 * off, origin.y + n.1 * off);
            let a = Point::new(p.x - d.0 * len, p.y - d.1 * len);
            let b = Point::new(p.x + d.0 * len, p.y + d.1 * len);
            push_clipped(out, a, b, vis, 0.5, color);
            k += 1;
        }
    }
}

/// Smith-Diagramm (Impedanz) mittig auf der Seite: Kreise konstanten
/// Widerstands und Bögen konstanten Blindwiderstands als Streckenzüge.
fn smith(out: &mut Vec<PaperMark>, w: f32, h: f32, vis: Rect, lc: Rgba) {
    let radius = (w.min(h) * 0.5 - 15.0 * PT_PER_MM).max(10.0);
    let center = Point::new(w * 0.5, h * 0.5);
    let strong = lc.darker(0.35);
    let to_page = |u: f32, v: f32| Point::new(center.x + u * radius, center.y - v * radius);
    // Kreis/Bogen in der Γ-Ebene: Mittelpunkt (cu, cv), Radius rho, Winkel a0..a1.
    let mut arc = |cu: f32, cv: f32, rho: f32, a0: f32, a1: f32, width: f32, color: Rgba| {
        let steps = ((a1 - a0).abs() * rho * radius / 4.0)
            .ceil()
            .clamp(8.0, 256.0) as usize;
        let at = |t: f32| {
            let a = a0 + (a1 - a0) * t;
            to_page(cu + rho * a.cos(), cv + rho * a.sin())
        };
        let mut prev = at(0.0);
        for i in 1..=steps {
            let p = at(i as f32 / steps as f32);
            push_clipped(out, prev, p, vis, width, color);
            prev = p;
        }
    };
    let tau = std::f32::consts::TAU;
    // Außenkreis (r = 0) und Widerstandskreise.
    arc(0.0, 0.0, 1.0, 0.0, tau, 1.0, strong);
    for r in [0.2_f32, 0.5, 1.0, 2.0, 5.0] {
        let width = if (r - 1.0).abs() < 1e-3 { 0.8 } else { 0.5 };
        arc(r / (1.0 + r), 0.0, 1.0 / (1.0 + r), 0.0, tau, width, lc);
    }
    // Blindwiderstand: Kreis um (1, 1/x) mit Radius 1/|x|, nur innerhalb |Γ| ≤ 1.
    for x in [0.2_f32, 0.5, 1.0, 2.0, 5.0, -0.2, -0.5, -1.0, -2.0, -5.0] {
        let (cu, cv, rho) = (1.0, 1.0 / x, 1.0 / x.abs());
        let x2 = x * x;
        let (bu, bv) = ((x2 - 1.0) / (x2 + 1.0), 2.0 * x / (x2 + 1.0));
        let a_start = (0.0 - cv).atan2(1.0 - cu);
        let mut a_end = (bv - cv).atan2(bu - cu);
        // Den Bogen wählen, dessen Mitte im Einheitskreis liegt.
        let mid = (a_start + a_end) * 0.5;
        let (mu, mv) = (cu + rho * mid.cos(), cv + rho * mid.sin());
        if mu * mu + mv * mv > 1.0 {
            a_end += if a_end > a_start { -tau } else { tau };
        }
        let width = if (x.abs() - 1.0).abs() < 1e-3 {
            0.8
        } else {
            0.5
        };
        arc(cu, cv, rho, a_start, a_end, width, lc);
    }
    // Reelle Achse.
    push_clipped(out, to_page(-1.0, 0.0), to_page(1.0, 0.0), vis, 0.8, strong);
}

impl Background {
    #[must_use]
    pub fn template(&self) -> &PaperTemplate {
        match self {
            Self::Paper(t) | Self::Pdf { paper: t, .. } => t,
        }
    }

    #[must_use]
    pub fn paper_color(&self) -> Rgba {
        self.template().paper_color
    }

    /// PDF-Quelle der Seite, falls vorhanden.
    #[must_use]
    pub fn pdf(&self) -> Option<(&crate::asset::AssetId, u32)> {
        match self {
            Self::Pdf { asset, page, .. } => Some((asset, *page)),
            Self::Paper(_) => None,
        }
    }

    /// Derselbe Hintergrund mit anderer Vorlage; ein PDF bleibt erhalten.
    #[must_use]
    pub fn with_template(&self, t: PaperTemplate) -> Self {
        match self {
            Self::Paper(_) => Self::Paper(t),
            Self::Pdf { asset, page, .. } => Self::Pdf {
                asset: asset.clone(),
                page: *page,
                paper: t,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 595.0;
    const H: f32 = 842.0;

    fn all() -> Rect {
        Rect::new(Point::ZERO, Point::new(W, H))
    }

    fn lines(m: &[PaperMark]) -> usize {
        m.iter()
            .filter(|m| matches!(m, PaperMark::Line { .. }))
            .count()
    }

    #[test]
    fn every_kind_produces_plausible_marks() {
        for kind in PaperKind::ALL {
            let t = PaperTemplate::of_kind(kind);
            let m = t.marks(W, H, all(), 0.0);
            match kind {
                PaperKind::Blank => assert!(m.is_empty()),
                // 8 mm ≈ 22,7 pt: rund 30 Zeilen + Randlinie.
                PaperKind::Lined => assert!((28..=36).contains(&lines(&m)), "{}", lines(&m)),
                PaperKind::Grid => assert!((95..=105).contains(&lines(&m)), "{}", lines(&m)),
                PaperKind::Dotted => assert!((2300..=2700).contains(&m.len()), "{}", m.len()),
                // 210 + 297 Millimeterlinien, keine doppelt.
                PaperKind::Millimeter => assert!((500..=512).contains(&lines(&m)), "{}", lines(&m)),
                PaperKind::Music => assert_eq!(lines(&m) % 5, 0),
                PaperKind::Cornell => assert!(lines(&m) > 20),
                PaperKind::Hexagonal => assert!(lines(&m) > 1000, "{}", lines(&m)),
                PaperKind::Isometric => assert!(lines(&m) > 150, "{}", lines(&m)),
                PaperKind::Logarithmic => assert!(lines(&m) > 60, "{}", lines(&m)),
                PaperKind::Smith => assert!(lines(&m) > 300, "{}", lines(&m)),
            }
            for mark in &m {
                let (PaperMark::Line { a: p, .. } | PaperMark::Dot { c: p, .. }) = mark;
                assert!(p.x >= -0.01 && p.x <= W + 0.01 && p.y >= -0.01 && p.y <= H + 0.01);
            }
        }
    }

    #[test]
    fn visible_rect_and_detail_level_limit_output() {
        let t = PaperTemplate::of_kind(PaperKind::Grid);
        let full = t.marks(W, H, all(), 0.0).len();
        let part = t
            .marks(
                W,
                H,
                Rect::new(Point::new(0.0, 0.0), Point::new(W, 100.0)),
                0.0,
            )
            .len();
        assert!(part < full / 2);
        // Herausgezoomt: Raster feiner als 20 pt wird ausgeblendet.
        assert!(t.marks(W, H, all(), 20.0).is_empty());
        let mm = PaperTemplate::of_kind(PaperKind::Millimeter);
        let coarse = mm.marks(W, H, all(), 10.0);
        assert!(lines(&coarse) < 120);
    }

    #[test]
    fn hexagon_edges_have_spacing_length() {
        let t = PaperTemplate::of_kind(PaperKind::Hexagonal);
        let s = t.spacing_mm * PT_PER_MM;
        let m = t.marks(W, H, all(), 0.0);
        // Nicht beschnittene Kanten sind genau eine Kantenlänge lang.
        let full = m
            .iter()
            .filter(|m| {
                let PaperMark::Line { a, b, .. } = m else {
                    return false;
                };
                ((b.x - a.x).hypot(b.y - a.y) - s).abs() < 0.01
            })
            .count();
        assert!(full * 10 > m.len() * 9, "{full} von {}", m.len());
    }

    #[test]
    fn isometric_lines_run_vertical_or_at_30_degrees() {
        let t = PaperTemplate::of_kind(PaperKind::Isometric);
        for m in t.marks(W, H, all(), 0.0) {
            let PaperMark::Line { a, b, .. } = m else {
                panic!("nur Linien erwartet");
            };
            let ang = (b.y - a.y).atan2(b.x - a.x).to_degrees().rem_euclid(180.0);
            assert!(
                [30.0, 90.0, 150.0].iter().any(|t| (ang - t).abs() < 0.1),
                "{ang}"
            );
        }
    }

    #[test]
    fn logarithmic_decades_follow_log10() {
        let t = PaperTemplate::of_kind(PaperKind::Logarithmic);
        let decade = t.spacing_mm * PT_PER_MM * 10.0;
        let rows = |min_pitch: f32| -> Vec<f32> {
            t.marks(W, H, all(), min_pitch)
                .into_iter()
                .filter_map(|m| match m {
                    PaperMark::Line { a, b, .. } if (a.y - b.y).abs() < 1e-3 => Some(a.y),
                    _ => None,
                })
                .collect()
        };
        let ys = rows(0.0);
        // Linie für 2 in der untersten Dekade liegt log10(2)·Dekade über dem Rand.
        let two = H - decade * 2.0_f32.log10();
        assert!(ys.iter().any(|y| (y - two).abs() < 0.01));
        assert!(ys.iter().any(|y| (y - (H - decade)).abs() < 0.01));
        // Herausgezoomt fallen die engen oberen Linien einer Dekade weg.
        assert!(rows(8.0).len() < ys.len());
    }

    #[test]
    fn smith_chart_stays_inside_outer_circle() {
        let t = PaperTemplate::of_kind(PaperKind::Smith);
        let r = W * 0.5 - 15.0 * PT_PER_MM;
        let c = Point::new(W * 0.5, H * 0.5);
        for m in t.marks(W, H, all(), 0.0) {
            let PaperMark::Line { a, b, .. } = m else {
                panic!("nur Linien erwartet");
            };
            for p in [a, b] {
                assert!((p.x - c.x).hypot(p.y - c.y) <= r + 0.5);
            }
        }
        // Teilansicht liefert nur einen Teil.
        let part = t.marks(W, H, Rect::new(Point::ZERO, Point::new(W, 300.0)), 0.0);
        assert!(part.len() < t.marks(W, H, all(), 0.0).len());
    }

    #[test]
    fn new_kinds_round_trip_and_old_names_stay() {
        for kind in PaperKind::ALL {
            let t = PaperTemplate::of_kind(kind);
            let bytes = rmp_serde::to_vec_named(&t).unwrap();
            let back: PaperTemplate = rmp_serde::from_slice(&bytes).unwrap();
            assert_eq!(back, t);
        }
        assert_eq!(
            serde_json::to_string(&PaperKind::Music).unwrap(),
            "\"music\""
        );
    }

    #[test]
    fn margins_keep_pattern_inside_and_old_data_loads() {
        let mut t = PaperTemplate::of_kind(PaperKind::Grid);
        t.margins_mm = Some(Margins {
            left: 20.0,
            top: 30.0,
            right: 10.0,
            bottom: 15.0,
        });
        let inner = Margins::inner(&t.margins_mm.unwrap(), W, H);
        let m = t.marks(W, H, all(), 0.0);
        assert!(!m.is_empty());
        for mark in &m {
            let PaperMark::Line { a, b, .. } = mark else {
                panic!("nur Linien erwartet");
            };
            for p in [a, b] {
                assert!(p.x >= inner.min.x - 0.01 && p.x <= inner.max.x + 0.01);
                assert!(p.y >= inner.min.y - 0.01 && p.y <= inner.max.y + 0.01);
            }
        }
        assert!(
            m.len()
                < PaperTemplate::of_kind(PaperKind::Grid)
                    .marks(W, H, all(), 0.0)
                    .len()
        );
        // Punkte außerhalb fallen weg.
        t.kind = PaperKind::Dotted;
        for mark in t.marks(W, H, all(), 0.0) {
            let PaperMark::Dot { c, .. } = mark else {
                panic!("nur Punkte erwartet");
            };
            assert!(inner.contains(c));
        }
        // Ohne Ränder wird das Feld nicht geschrieben; alte Daten ohne Feld laden.
        let plain = PaperTemplate::of_kind(PaperKind::Lined);
        let json = serde_json::to_string(&plain).unwrap();
        assert!(!json.contains("margins"));
        let back: PaperTemplate =
            serde_json::from_str(r#"{"kind":"lined","spacing_mm":7.0}"#).unwrap();
        assert_eq!(back.margins_mm, None);
        let bytes = rmp_serde::to_vec_named(&t).unwrap();
        let back: PaperTemplate = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(back, t);
    }
}

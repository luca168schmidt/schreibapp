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
}

impl PaperKind {
    pub const ALL: [Self; 7] = [
        Self::Blank,
        Self::Lined,
        Self::Grid,
        Self::Dotted,
        Self::Millimeter,
        Self::Music,
        Self::Cornell,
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
        }
    }

    /// Üblicher Abstand in mm für neue Vorlagen dieser Art.
    #[must_use]
    pub const fn default_spacing_mm(self) -> f32 {
        match self {
            Self::Blank | Self::Lined | Self::Cornell => 8.0,
            Self::Grid | Self::Dotted => 5.0,
            Self::Millimeter => 1.0,
            Self::Music => 2.0,
        }
    }

    /// Hat der Abstand bei dieser Vorlage eine Wirkung?
    #[must_use]
    pub const fn uses_spacing(self) -> bool {
        !matches!(self, Self::Blank | Self::Millimeter)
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
}

impl Default for PaperTemplate {
    fn default() -> Self {
        Self {
            kind: PaperKind::Blank,
            spacing_mm: 8.0,
            line_color: Rgba::rgb(0xC8, 0xD3, 0xE0),
            paper_color: Rgba::WHITE,
        }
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
        }
        out
    }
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
}

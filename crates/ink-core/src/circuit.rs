//! Schaltzeichen nach DIN EN 60617 (vereinfacht) als Striche und Textfelder.
//!
//! Alle Maße sind Vielfache des Rasters `g` (Standard 0,5 cm), Anschlüsse liegen
//! auf Rasterpunkten. Ursprung oben links bei (0, 0).

use crate::color::Rgba;
use crate::document::{Item, TextItem};
use crate::geom::Point;
use crate::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};
use serde::{Deserialize, Serialize};

const INK: Rgba = Rgba::rgb(0x22, 0x2B, 0x3A);
const W: f32 = 1.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    #[default]
    Resistor,
    Capacitor,
    Inductor,
    Diode,
    Led,
    Zener,
    VoltageSource,
    CurrentSource,
    Battery,
    Ground,
    Switch,
    Lamp,
    Npn,
    Pnp,
    And,
    Or,
    Not,
    Xor,
    Nand,
    Nor,
    DFlipFlop,
    OpAmp,
}

impl SymbolKind {
    pub const ALL: [Self; 22] = [
        Self::Resistor,
        Self::Capacitor,
        Self::Inductor,
        Self::Diode,
        Self::Led,
        Self::Zener,
        Self::VoltageSource,
        Self::CurrentSource,
        Self::Battery,
        Self::Ground,
        Self::Switch,
        Self::Lamp,
        Self::Npn,
        Self::Pnp,
        Self::OpAmp,
        Self::And,
        Self::Or,
        Self::Not,
        Self::Xor,
        Self::Nand,
        Self::Nor,
        Self::DFlipFlop,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Resistor => "Widerstand",
            Self::Capacitor => "Kondensator",
            Self::Inductor => "Spule",
            Self::Diode => "Diode",
            Self::Led => "LED",
            Self::Zener => "Z-Diode",
            Self::VoltageSource => "Spannungsquelle",
            Self::CurrentSource => "Stromquelle",
            Self::Battery => "Batterie",
            Self::Ground => "Masse",
            Self::Switch => "Schalter",
            Self::Lamp => "Lampe",
            Self::Npn => "NPN-Transistor",
            Self::Pnp => "PNP-Transistor",
            Self::OpAmp => "Operationsverstärker",
            Self::And => "UND-Gatter",
            Self::Or => "ODER-Gatter",
            Self::Not => "NICHT-Gatter",
            Self::Xor => "XOR-Gatter",
            Self::Nand => "NAND-Gatter",
            Self::Nor => "NOR-Gatter",
            Self::DFlipFlop => "D-Flipflop",
        }
    }

    /// Vorschlag für die Bezeichnung (R1, C1 …).
    #[must_use]
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Resistor => "R1",
            Self::Capacitor => "C1",
            Self::Inductor => "L1",
            Self::Diode | Self::Zener => "D1",
            Self::Led => "LED1",
            Self::VoltageSource | Self::Battery => "U1",
            Self::CurrentSource => "I1",
            Self::Switch => "S1",
            Self::Lamp => "H1",
            Self::Npn | Self::Pnp => "T1",
            Self::OpAmp => "N1",
            Self::Ground => "",
            Self::And | Self::Or | Self::Not | Self::Xor | Self::Nand | Self::Nor => "",
            Self::DFlipFlop => "FF1",
        }
    }
}

/// Einstellungen eines Schaltzeichens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Symbol {
    pub kind: SymbolKind,
    /// Bezeichnung neben dem Bauteil (z. B. „R1 = 1 kΩ“), leer = keine.
    pub name: String,
    /// Um 90° drehen (senkrecht).
    pub vertical: bool,
    /// Rasterweite in Punkt.
    pub grid: f32,
}

impl Default for Symbol {
    fn default() -> Self {
        Self {
            kind: SymbolKind::Resistor,
            name: "R1".into(),
            vertical: false,
            grid: 0.5 / 2.54 * 72.0,
        }
    }
}

struct Pen {
    g: f32,
    out: Vec<Item>,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> Point {
        Point::new(x * self.g, y * self.g)
    }

    fn line(&mut self, pts: &[(f32, f32)]) {
        self.line_w(pts, W);
    }

    fn line_w(&mut self, pts: &[(f32, f32)], width: f32) {
        let mut s = Stroke::new(StrokeStyle {
            pen: PenKind::Ballpoint,
            color: INK,
            width,
            pressure_sensitivity: 0.0,
            ..StrokeStyle::default()
        });
        for &(x, y) in pts {
            let q = self.p(x, y);
            s.points.push(StrokePoint::new(q.x, q.y, 1.0));
        }
        self.out.push(Item::Stroke(s));
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.line(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]);
    }

    /// Gefülltes Rechteck als dicht schraffierte Fläche (für die Spule nach DIN).
    fn filled_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let h = y1 - y0;
        let n = ((h * self.g) / 1.2).ceil().max(1.0) as usize;
        for i in 0..=n {
            let y = y0 + h * i as f32 / n as f32;
            self.line_w(&[(x0, y), (x1, y)], 1.6);
        }
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32) {
        let n = 40;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        self.line(&pts);
    }

    fn text(&mut self, text: &str, cx: f32, cy: f32, size: f32) {
        if text.is_empty() {
            return;
        }
        let width = text.chars().count() as f32 * size * 0.62 + 2.0;
        let c = self.p(cx, cy);
        self.out.push(Item::Text(TextItem::new(
            text.to_owned(),
            vec![text.to_owned()],
            size,
            INK,
            width,
            Point::new(c.x - width * 0.5, c.y - size * TextItem::LINE_HEIGHT * 0.5),
        )));
    }

    fn arrow(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.line(&[from, to]);
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / len, dy / len);
        let s = 0.35;
        let back = (to.0 - ux * s, to.1 - uy * s);
        self.line(&[
            (back.0 - uy * s * 0.5, back.1 + ux * s * 0.5),
            to,
            (back.0 + uy * s * 0.5, back.1 - ux * s * 0.5),
        ]);
    }

    /// Gatter nach IEC: Kasten mit Zeichen, zwei Eingänge (eins bei NICHT), ein Ausgang.
    fn gate(&mut self, sign: &str, inputs: usize, inverted: bool) {
        self.rect(1.0, 0.0, 4.0, 4.0);
        self.text(sign, 2.5, 1.0, self.g * 0.75);
        if inputs == 1 {
            self.line(&[(0.0, 2.0), (1.0, 2.0)]);
        } else {
            self.line(&[(0.0, 1.0), (1.0, 1.0)]);
            self.line(&[(0.0, 3.0), (1.0, 3.0)]);
        }
        if inverted {
            self.circle(4.25, 2.0, 0.25);
            self.line(&[(4.5, 2.0), (5.0, 2.0)]);
        } else {
            self.line(&[(4.0, 2.0), (5.0, 2.0)]);
        }
    }
}

/// Erzeugt die Elemente eines Schaltzeichens.
#[must_use]
pub fn build(sym: &Symbol) -> Vec<Item> {
    let g = sym.grid.clamp(4.0, 60.0);
    let mut p = Pen { g, out: Vec::new() };
    let name = sym.name.trim();
    let size = g * 0.8;
    // Zweipole liegen auf y = 2 zwischen x = 0 und x = 6.
    match sym.kind {
        SymbolKind::Resistor => {
            p.line(&[(0.0, 2.0), (1.5, 2.0)]);
            p.rect(1.5, 1.5, 4.5, 2.5);
            p.line(&[(4.5, 2.0), (6.0, 2.0)]);
            p.text(name, 3.0, 0.8, size);
        }
        SymbolKind::Capacitor => {
            p.line(&[(0.0, 2.0), (2.7, 2.0)]);
            p.line_w(&[(2.7, 0.9), (2.7, 3.1)], 2.2);
            p.line_w(&[(3.3, 0.9), (3.3, 3.1)], 2.2);
            p.line(&[(3.3, 2.0), (6.0, 2.0)]);
            p.text(name, 3.0, 0.2, size);
        }
        SymbolKind::Inductor => {
            p.line(&[(0.0, 2.0), (1.5, 2.0)]);
            p.filled_rect(1.5, 1.6, 4.5, 2.4);
            p.line(&[(4.5, 2.0), (6.0, 2.0)]);
            p.text(name, 3.0, 0.8, size);
        }
        SymbolKind::Diode | SymbolKind::Led | SymbolKind::Zener => {
            p.line(&[(0.0, 2.0), (2.2, 2.0)]);
            p.line(&[(2.2, 1.2), (2.2, 2.8), (3.6, 2.0), (2.2, 1.2)]);
            if sym.kind == SymbolKind::Zener {
                p.line(&[(3.3, 0.9), (3.6, 1.2), (3.6, 2.8), (3.9, 3.1)]);
            } else {
                p.line(&[(3.6, 1.2), (3.6, 2.8)]);
            }
            p.line(&[(3.6, 2.0), (6.0, 2.0)]);
            if sym.kind == SymbolKind::Led {
                p.arrow((3.0, 1.0), (3.8, 0.2));
                p.arrow((3.6, 1.3), (4.4, 0.5));
            }
            p.text(name, 2.9, 3.6, size);
        }
        SymbolKind::VoltageSource | SymbolKind::CurrentSource => {
            p.line(&[(0.0, 2.0), (2.0, 2.0)]);
            p.circle(3.0, 2.0, 1.0);
            p.line(&[(4.0, 2.0), (6.0, 2.0)]);
            if sym.kind == SymbolKind::VoltageSource {
                // DIN: Strich durch den Kreis in Stromrichtung.
                p.line(&[(2.0, 2.0), (4.0, 2.0)]);
            } else {
                p.line(&[(3.0, 1.0), (3.0, 3.0)]);
            }
            p.text(name, 3.0, 0.4, size);
        }
        SymbolKind::Battery => {
            p.line(&[(0.0, 2.0), (2.7, 2.0)]);
            p.line_w(&[(2.7, 0.8), (2.7, 3.2)], 1.6);
            p.line_w(&[(3.3, 1.4), (3.3, 2.6)], 3.0);
            p.line(&[(3.3, 2.0), (6.0, 2.0)]);
            p.text("+", 2.2, 0.9, size);
            p.text(name, 3.0, 4.0, size);
        }
        SymbolKind::Ground => {
            p.line(&[(2.0, 0.0), (2.0, 2.0)]);
            p.line_w(&[(1.0, 2.0), (3.0, 2.0)], 2.4);
        }
        SymbolKind::Switch => {
            p.line(&[(0.0, 2.0), (2.0, 2.0)]);
            p.line(&[(2.0, 2.0), (4.0, 1.0)]);
            p.line(&[(4.0, 2.0), (6.0, 2.0)]);
            p.text(name, 3.0, 0.3, size);
        }
        SymbolKind::Lamp => {
            p.line(&[(0.0, 2.0), (2.0, 2.0)]);
            p.circle(3.0, 2.0, 1.0);
            let d = 0.707;
            p.line(&[(3.0 - d, 2.0 - d), (3.0 + d, 2.0 + d)]);
            p.line(&[(3.0 - d, 2.0 + d), (3.0 + d, 2.0 - d)]);
            p.line(&[(4.0, 2.0), (6.0, 2.0)]);
            p.text(name, 3.0, 0.4, size);
        }
        SymbolKind::Npn | SymbolKind::Pnp => {
            // Basis links (0,3), Kollektor oben (4,0), Emitter unten (4,6).
            p.circle(3.2, 3.0, 1.8);
            p.line(&[(0.0, 3.0), (2.4, 3.0)]);
            p.line_w(&[(2.4, 1.9), (2.4, 4.1)], 2.2);
            p.line(&[(2.4, 2.5), (4.0, 1.5), (4.0, 0.0)]);
            if sym.kind == SymbolKind::Npn {
                p.arrow((2.4, 3.5), (4.0, 4.5));
            } else {
                p.arrow((4.0, 4.5), (2.5, 3.55));
            }
            p.line(&[(4.0, 4.5), (4.0, 6.0)]);
            p.text(name, 5.8, 3.0, size);
        }
        SymbolKind::OpAmp => {
            p.line(&[(1.0, 0.0), (1.0, 6.0), (6.0, 3.0), (1.0, 0.0)]);
            p.line(&[(0.0, 1.5), (1.0, 1.5)]);
            p.line(&[(0.0, 4.5), (1.0, 4.5)]);
            p.line(&[(6.0, 3.0), (7.0, 3.0)]);
            p.text("−", 1.6, 1.5, size);
            p.text("+", 1.6, 4.5, size);
            p.text(name, 4.6, 0.6, size);
        }
        SymbolKind::And => p.gate("&", 2, false),
        SymbolKind::Nand => p.gate("&", 2, true),
        SymbolKind::Or => p.gate("≥1", 2, false),
        SymbolKind::Nor => p.gate("≥1", 2, true),
        SymbolKind::Xor => p.gate("=1", 2, false),
        SymbolKind::Not => p.gate("1", 1, true),
        SymbolKind::DFlipFlop => {
            p.rect(1.0, 0.0, 5.0, 6.0);
            p.line(&[(0.0, 1.5), (1.0, 1.5)]);
            p.line(&[(0.0, 4.5), (1.0, 4.5)]);
            // Takteingang mit Dreieck.
            p.line(&[(1.0, 4.0), (1.5, 4.5), (1.0, 5.0)]);
            p.line(&[(5.0, 1.5), (6.0, 1.5)]);
            p.circle(5.25, 4.5, 0.25);
            p.line(&[(5.5, 4.5), (6.0, 4.5)]);
            p.text("D", 1.6, 1.5, size);
            p.text("C", 2.0, 4.5, size);
            p.text("Q", 4.4, 1.5, size);
            p.text("Q", 4.4, 4.5, size);
            // Überstrich als Linie (nicht jede Schrift hat das kombinierende Zeichen).
            p.line_w(&[(4.15, 3.85), (4.65, 3.85)], 1.0);
            p.text(name, 3.0, -0.8, size);
        }
    }
    let mut out = p.out;
    if sym.vertical {
        // 90° im Uhrzeigersinn um den Ursprung, danach wieder nach rechts unten schieben.
        let rot = crate::geom::Affine::rotate_about(Point::ZERO, std::f32::consts::FRAC_PI_2);
        out = out.iter().map(|it| it.transformed(&rot)).collect();
        let mut min_x = f32::INFINITY;
        for it in &out {
            min_x = min_x.min(it.bounds().min.x);
        }
        if min_x.is_finite() {
            let t = crate::geom::Affine::translate(Point::new(-min_x, 0.0));
            out = out.iter().map(|it| it.transformed(&t)).collect();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_builds_on_grid() {
        for kind in SymbolKind::ALL {
            let s = Symbol {
                kind,
                name: kind.default_name().into(),
                ..Symbol::default()
            };
            let items = build(&s);
            assert!(
                items.iter().any(|i| matches!(i, Item::Stroke(_))),
                "{kind:?} ohne Striche"
            );
            let v = build(&Symbol {
                vertical: true,
                ..s.clone()
            });
            assert_eq!(v.len(), items.len());
        }
        // Widerstand: Anschlüsse bei x = 0 und x = 6 Raster.
        let r = build(&Symbol::default());
        let g = Symbol::default().grid;
        let mut xs: Vec<f32> = r
            .iter()
            .filter_map(|i| match i {
                Item::Stroke(s) => Some(s.points.iter().map(|p| p.x).collect::<Vec<_>>()),
                _ => None,
            })
            .flatten()
            .collect();
        xs.sort_by(f32::total_cmp);
        assert!((xs[0] - 0.0).abs() < 1e-3);
        assert!((xs[xs.len() - 1] - 6.0 * g).abs() < 1e-3);
    }
}

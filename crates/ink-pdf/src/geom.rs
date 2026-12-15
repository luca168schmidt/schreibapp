//! Umrechnung zwischen Seitenpunkten der App (oben links, y nach unten,
//! Drehung angewendet) und dem PDF-Nutzerraum (unten links, y nach oben,
//! ungedreht, relativ zum Seitenrahmen).

/// Lage einer PDF-Seite: sichtbarer Rahmen (links, unten, rechts, oben) und
/// Drehung in Grad im Uhrzeigersinn (0, 90, 180, 270).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageGeom {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
    pub rotation: u16,
}

impl PageGeom {
    #[must_use]
    pub fn unrotated(width: f32, height: f32) -> Self {
        Self {
            left: 0.0,
            bottom: 0.0,
            right: width,
            top: height,
            rotation: 0,
        }
    }

    /// App-Punkt → PDF-Nutzerraum.
    #[must_use]
    pub fn app_to_pdf(self, x: f32, y: f32) -> (f32, f32) {
        let (l, b, r, t) = (self.left, self.bottom, self.right, self.top);
        match self.rotation {
            90 => (l + y, b + x),
            180 => (r - x, b + y),
            270 => (r - y, t - x),
            _ => (l + x, t - y),
        }
    }

    /// PDF-Nutzerraum → App-Punkt.
    #[must_use]
    pub fn pdf_to_app(self, u: f32, v: f32) -> (f32, f32) {
        let (l, b, r, t) = (self.left, self.bottom, self.right, self.top);
        match self.rotation {
            90 => (v - b, u - l),
            180 => (r - u, v - b),
            270 => (t - v, r - u),
            _ => (u - l, t - v),
        }
    }

    /// Rechteck im PDF-Nutzerraum → App-Rechteck `(x0, y0, x1, y1)`.
    #[must_use]
    pub fn pdf_rect_to_app(self, l: f32, b: f32, r: f32, t: f32) -> [f32; 4] {
        let (x0, y0) = self.pdf_to_app(l, b);
        let (x1, y1) = self.pdf_to_app(r, t);
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_all_rotations() {
        for rot in [0, 90, 180, 270] {
            let g = PageGeom {
                left: 10.0,
                bottom: 20.0,
                right: 610.0,
                top: 820.0,
                rotation: rot,
            };
            for (x, y) in [(0.0, 0.0), (100.0, 50.0), (3.0, 400.0)] {
                let (u, v) = g.app_to_pdf(x, y);
                let (x2, y2) = g.pdf_to_app(u, v);
                assert!((x - x2).abs() < 1e-3 && (y - y2).abs() < 1e-3, "rot {rot}");
                assert!((10.0..=610.0).contains(&u) && (20.0..=820.0).contains(&v));
            }
        }
        // Ungedreht: oben links der App = linke obere Ecke im PDF.
        let g = PageGeom::unrotated(600.0, 800.0);
        assert_eq!(g.app_to_pdf(0.0, 0.0), (0.0, 800.0));
    }
}

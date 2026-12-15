//! Farben (sRGB, nicht vormultipliziert).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[must_use]
    pub const fn with_alpha(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Gleiche Farbe mit anderer Deckkraft.
    #[must_use]
    pub const fn faded(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Um den Anteil `f` (0..1) Richtung Schwarz abgedunkelt.
    #[must_use]
    pub fn darker(self, f: f32) -> Self {
        let k = 1.0 - f.clamp(0.0, 1.0);
        let m = |c: u8| (f32::from(c) * k).round() as u8;
        Self {
            r: m(self.r),
            g: m(self.g),
            b: m(self.b),
            a: self.a,
        }
    }

    /// Farbe als lineare, vormultiplizierte Gleitkommawerte für die GPU.
    #[must_use]
    pub fn to_linear_premultiplied(self) -> [f32; 4] {
        fn lin(c: u8) -> f32 {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        let a = f32::from(self.a) / 255.0;
        [lin(self.r) * a, lin(self.g) * a, lin(self.b) * a, a]
    }
}

impl Rgba {
    /// Farbe als sRGB-kodierte (Gamma-Raum), vormultiplizierte Gleitkommawerte.
    /// Das ist die Konvention von egui für Gamma-Framebuffer.
    #[must_use]
    pub fn to_gamma_premultiplied(self) -> [f32; 4] {
        let a = f32::from(self.a) / 255.0;
        let c = |v: u8| f32::from(v) / 255.0 * a;
        [c(self.r), c(self.g), c(self.b), a]
    }
}

impl fmt::Display for Rgba {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.a == 255 {
            write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            write!(
                f,
                "#{:02X}{:02X}{:02X}{:02X}",
                self.r, self.g, self.b, self.a
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseColorError(pub String);

impl fmt::Display for ParseColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ungültiger Farbwert: {}", self.0)
    }
}

impl std::error::Error for ParseColorError {}

impl FromStr for Rgba {
    type Err = ParseColorError;

    /// Akzeptiert `#RGB`, `#RRGGBB` und `#RRGGBBAA` (das `#` ist optional).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseColorError(s.to_owned());
        let hex = s.trim().trim_start_matches('#');
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(err());
        }
        let byte = |i: usize| {
            u8::from_str_radix(hex.get(i..i + 2).ok_or_else(err)?, 16).map_err(|_| err())
        };
        match hex.len() {
            3 => {
                let mut v = [0u8; 3];
                for (i, c) in hex.chars().enumerate() {
                    let d = c.to_digit(16).ok_or_else(err)?;
                    // d < 16, daher passt d * 17 immer in u8.
                    v[i] = u8::try_from(d * 17).map_err(|_| err())?;
                }
                Ok(Self::rgb(v[0], v[1], v[2]))
            }
            6 => Ok(Self::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Ok(Self::with_alpha(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => Err(err()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c: Rgba = "#1a2B3c".parse().unwrap();
        assert_eq!(c, Rgba::rgb(0x1a, 0x2b, 0x3c));
        assert_eq!(c.to_string(), "#1A2B3C");
        let c: Rgba = "11223344".parse().unwrap();
        assert_eq!(c.to_string(), "#11223344");
        assert_eq!("#fff".parse::<Rgba>().unwrap(), Rgba::WHITE);
    }

    #[test]
    fn hex_rejects_garbage() {
        assert!("#12345".parse::<Rgba>().is_err());
        assert!("#zzzzzz".parse::<Rgba>().is_err());
        assert!("".parse::<Rgba>().is_err());
    }

    #[test]
    fn premultiplied() {
        let [r, g, b, a] = Rgba::with_alpha(255, 0, 0, 0).to_linear_premultiplied();
        assert_eq!([r, g, b, a], [0.0, 0.0, 0.0, 0.0]);
        let [r, _, _, a] = Rgba::WHITE.to_linear_premultiplied();
        assert!((r - 1.0).abs() < 1e-6 && (a - 1.0).abs() < 1e-6);
    }
}

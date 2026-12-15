//! Einfache 2D-Geometrie in Seitenkoordinaten (PDF-Punkte, 1/72 Zoll).

use serde::{Deserialize, Serialize};

/// Punkt bzw. Vektor in 2D.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[must_use]
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    /// Einheitsvektor; `None`, wenn die Länge praktisch null ist.
    #[must_use]
    pub fn normalized(self) -> Option<Self> {
        let len = self.length();
        (len > f32::EPSILON).then(|| Self::new(self.x / len, self.y / len))
    }

    /// Um 90° gegen den Uhrzeigersinn gedrehter Vektor.
    #[must_use]
    pub const fn perp(self) -> Self {
        Self::new(-self.y, self.x)
    }
}

impl std::ops::Add for Point {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f32> for Point {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

/// Achsenparalleles Rechteck.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    /// Leeres Rechteck, das sich durch `include_*` vergrößern lässt.
    pub const EMPTY: Self = Self {
        min: Point::new(f32::INFINITY, f32::INFINITY),
        max: Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    #[must_use]
    pub const fn new(min: Point, max: Point) -> Self {
        Self { min, max }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y
    }

    #[must_use]
    pub fn width(&self) -> f32 {
        (self.max.x - self.min.x).max(0.0)
    }

    #[must_use]
    pub fn height(&self) -> f32 {
        (self.max.y - self.min.y).max(0.0)
    }

    pub fn include_point(&mut self, p: Point) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }

    /// Vergrößert das Rechteck auf allen Seiten um `r`.
    #[must_use]
    pub fn expand(&self, r: f32) -> Self {
        if self.is_empty() {
            return *self;
        }
        Self::new(
            Point::new(self.min.x - r, self.min.y - r),
            Point::new(self.max.x + r, self.max.y + r),
        )
    }

    #[must_use]
    pub fn intersects(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
}

impl Default for Rect {
    fn default() -> Self {
        Self::EMPTY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_grows_and_intersects() {
        let mut r = Rect::EMPTY;
        assert!(r.is_empty());
        r.include_point(Point::new(1.0, 2.0));
        r.include_point(Point::new(3.0, -1.0));
        assert_eq!(r.min, Point::new(1.0, -1.0));
        assert_eq!(r.max, Point::new(3.0, 2.0));
        assert!(r.intersects(&Rect::new(Point::new(2.5, 1.5), Point::new(10.0, 10.0))));
        assert!(!r.intersects(&Rect::new(Point::new(3.5, 0.0), Point::new(10.0, 10.0))));
        assert!(!r.intersects(&Rect::EMPTY));
    }

    #[test]
    fn normalized_zero_is_none() {
        assert!(Point::ZERO.normalized().is_none());
        let n = Point::new(3.0, 4.0).normalized();
        assert_eq!(n, Some(Point::new(0.6, 0.8)));
    }
}

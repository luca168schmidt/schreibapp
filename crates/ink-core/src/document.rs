//! Dokument, Seiten, Ebenen und Elemente.

use crate::geom::Point;
use crate::geom::Rect;
use crate::id::{DocumentId, LayerId, PageId};
use crate::paper::Background;
use crate::stroke::Stroke;
use serde::{Deserialize, Serialize};

/// Millimeter → PDF-Punkte.
pub const PT_PER_MM: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PageSize {
    #[default]
    A4,
    A5,
    Letter,
    /// Freie Größe in Punkt.
    Custom {
        width: f32,
        height: f32,
    },
    /// Endlos-Seite: feste Breite, die Höhe wächst beim Schreiben mit.
    Endless {
        width: f32,
        height: f32,
    },
}

impl PageSize {
    /// Breite und Höhe in Punkt (Hochformat).
    #[must_use]
    pub fn dimensions(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0 * PT_PER_MM, 297.0 * PT_PER_MM),
            Self::A5 => (148.0 * PT_PER_MM, 210.0 * PT_PER_MM),
            Self::Letter => (612.0, 792.0),
            Self::Custom { width, height } | Self::Endless { width, height } => {
                (width.max(1.0), height.max(1.0))
            }
        }
    }

    /// Endlos-Seite in A4-Breite mit Starthöhe A4.
    #[must_use]
    pub fn endless() -> Self {
        let (width, height) = Self::A4.dimensions();
        Self::Endless { width, height }
    }

    /// Formate für die Auswahl in der Oberfläche.
    #[must_use]
    pub fn presets() -> [Self; 4] {
        [Self::A4, Self::A5, Self::Letter, Self::endless()]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A5 => "A5",
            Self::Letter => "US Letter",
            Self::Custom { .. } => "Benutzerdefiniert",
            Self::Endless { .. } => "Endlos",
        }
    }

    /// Format aus Breite und Höhe (Punkt): bekannte Formate im Hochformat werden
    /// wieder als solche erkannt, alles andere wird `Custom`.
    #[must_use]
    pub fn from_dimensions(width: f32, height: f32) -> Self {
        let close = |a: (f32, f32)| (a.0 - width).abs() < 0.5 && (a.1 - height).abs() < 0.5;
        [Self::A4, Self::A5, Self::Letter]
            .into_iter()
            .find(|p| close(p.dimensions()))
            .unwrap_or(Self::Custom {
                width: width.max(1.0),
                height: height.max(1.0),
            })
    }

    /// Querformat (breiter als hoch). Endlos-Seiten gelten als quer, wenn sie
    /// breiter als eine A4-Seite im Hochformat sind.
    #[must_use]
    pub fn is_landscape(self) -> bool {
        let (w, h) = self.dimensions();
        match self {
            Self::Endless { .. } => w > Self::A4.dimensions().0 + 0.5,
            _ => w > h,
        }
    }

    /// Dasselbe Format in der gewünschten Ausrichtung. Endlos-Seiten bekommen
    /// A4-Breite (hoch) bzw. A4-Höhe als Breite (quer), ihre Länge bleibt.
    #[must_use]
    pub fn oriented(self, landscape: bool) -> Self {
        if let Self::Endless { height, .. } = self {
            let (a4w, a4h) = Self::A4.dimensions();
            let width = if landscape { a4h } else { a4w };
            return Self::Endless { width, height };
        }
        if self.is_landscape() == landscape {
            return self;
        }
        let (w, h) = self.dimensions();
        Self::from_dimensions(h, w)
    }

    /// Passt das Format zu einem Eintrag der Auswahl (unabhängig von der Ausrichtung)?
    #[must_use]
    pub fn matches_preset(self, preset: Self) -> bool {
        if matches!(preset, Self::Endless { .. }) || matches!(self, Self::Endless { .. }) {
            return self.same_kind(preset);
        }
        let (a, b) = self.dimensions();
        let (c, d) = preset.dimensions();
        let eq = |x: f32, y: f32| (x - y).abs() < 0.5;
        (eq(a, c) && eq(b, d)) || (eq(a, d) && eq(b, c))
    }

    /// Kurzbeschreibung, z. B. „A4 quer“ oder „200 × 120 mm“.
    #[must_use]
    pub fn describe(self) -> String {
        let quer = if self.is_landscape() { " quer" } else { "" };
        if let Some(p) = [Self::A4, Self::A5, Self::Letter]
            .into_iter()
            .find(|p| self.matches_preset(*p))
        {
            return format!("{}{quer}", p.label());
        }
        let (w, h) = self.dimensions();
        match self {
            Self::Endless { .. } => format!("Endlos{quer}"),
            _ => format!("{:.0} × {:.0} mm", w / PT_PER_MM, h / PT_PER_MM),
        }
    }

    /// Gleiche Art von Format (Endlos-Seiten unabhängig von ihrer aktuellen Höhe).
    #[must_use]
    pub fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
            && (matches!(self, Self::Endless { .. }) || self == other)
    }

    /// Für eine Endlos-Seite: neue Höhe, falls Inhalt bis `content_bottom` (Punkt)
    /// in das letzte Viertel reicht. Sie wächst dann um eine A4-Höhe.
    #[must_use]
    pub fn grown_for(self, content_bottom: f32) -> Option<Self> {
        let Self::Endless { width, height } = self else {
            return None;
        };
        let step = Self::A4.dimensions().1;
        if content_bottom < height - step * 0.25 {
            return None;
        }
        let mut h = height;
        while content_bottom >= h - step * 0.25 {
            h += step;
        }
        Some(Self::Endless { width, height: h })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    Stroke(Stroke),
}

impl Item {
    #[must_use]
    pub fn id(&self) -> crate::id::ItemId {
        match self {
            Self::Stroke(s) => s.id,
        }
    }

    #[must_use]
    pub fn bounds(&self) -> Rect {
        match self {
            Self::Stroke(s) => s.bounds(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub items: Vec<Item>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: LayerId::new(),
            name: "Ebene 1".to_owned(),
            visible: true,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: PageId,
    pub size: PageSize,
    pub background: Background,
    pub layers: Vec<Layer>,
}

impl Default for Page {
    fn default() -> Self {
        Self::new(PageSize::default(), Background::default())
    }
}

impl Page {
    #[must_use]
    pub fn new(size: PageSize, background: Background) -> Self {
        Self {
            id: PageId::new(),
            size,
            background,
            layers: vec![Layer::default()],
        }
    }

    #[must_use]
    pub fn rect(&self) -> Rect {
        let (w, h) = self.size.dimensions();
        Rect::new(Point::ZERO, Point::new(w, h))
    }

    /// Die Ebene, auf die neue Elemente geschrieben werden (die oberste).
    /// Legt eine Ebene an, falls keine existiert.
    pub fn active_layer_mut(&mut self) -> &mut Layer {
        if self.layers.is_empty() {
            self.layers.push(Layer::default());
        }
        let last = self.layers.len() - 1;
        &mut self.layers[last]
    }

    /// Alle sichtbaren Elemente von unten nach oben.
    pub fn visible_items(&self) -> impl Iterator<Item = &Item> {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(|l| l.items.iter())
    }

    #[must_use]
    pub fn item_count(&self) -> usize {
        self.layers.iter().map(|l| l.items.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    pub title: String,
    pub pages: Vec<Page>,
    /// Eingebettete Dateien (PDFs); werden separat gespeichert.
    #[serde(skip)]
    pub assets: crate::asset::AssetTable,
}

impl Default for Document {
    fn default() -> Self {
        Self::new("Unbenannt")
    }
}

impl Document {
    /// Neues Dokument mit einer leeren A4-Seite.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: DocumentId::new(),
            title: title.into(),
            pages: vec![Page::default()],
            assets: crate::asset::AssetTable::new(),
        }
    }

    /// Fügt ein Asset hinzu (gleicher Inhalt wird nur einmal gespeichert).
    pub fn add_asset(&mut self, asset: crate::asset::Asset) -> crate::asset::AssetId {
        let id = asset.id.clone();
        self.assets.entry(id.clone()).or_insert(asset);
        id
    }

    /// Assets, auf die mindestens eine Seite verweist.
    #[must_use]
    pub fn used_assets(&self) -> Vec<&crate::asset::Asset> {
        self.assets
            .values()
            .filter(|a| {
                self.pages
                    .iter()
                    .any(|p| p.background.pdf().is_some_and(|(id, _)| *id == a.id))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{StrokePoint, StrokeStyle};

    #[test]
    fn a4_dimensions() {
        let (w, h) = PageSize::A4.dimensions();
        assert!((w - 595.28).abs() < 0.01);
        assert!((h - 841.89).abs() < 0.01);
    }

    #[test]
    fn endless_page_grows_with_content() {
        let s = PageSize::endless();
        let (_, h) = s.dimensions();
        assert_eq!(s.grown_for(100.0), None);
        let grown = s.grown_for(h - 50.0).unwrap();
        assert!((grown.dimensions().1 - 2.0 * h).abs() < 0.01);
        assert!(grown.same_kind(s));
        assert!(!grown.same_kind(PageSize::A4));
        assert_eq!(PageSize::A4.grown_for(10_000.0), None);
    }

    #[test]
    fn active_layer_created_on_demand() {
        let mut p = Page::default();
        p.layers.clear();
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(1.0, 1.0, 1.0), 0.0);
        p.active_layer_mut().items.push(Item::Stroke(s));
        assert_eq!(p.layers.len(), 1);
        assert_eq!(p.item_count(), 1);
    }

    #[test]
    fn hidden_layers_are_skipped() {
        let mut p = Page::default();
        p.active_layer_mut()
            .items
            .push(Item::Stroke(Stroke::new(StrokeStyle::default())));
        p.layers[0].visible = false;
        assert_eq!(p.visible_items().count(), 0);
    }
}

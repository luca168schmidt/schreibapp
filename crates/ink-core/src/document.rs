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
}

impl PageSize {
    /// Breite und Höhe in Punkt (Hochformat).
    #[must_use]
    pub fn dimensions(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0 * PT_PER_MM, 297.0 * PT_PER_MM),
            Self::A5 => (148.0 * PT_PER_MM, 210.0 * PT_PER_MM),
            Self::Letter => (612.0, 792.0),
            Self::Custom { width, height } => (width.max(1.0), height.max(1.0)),
        }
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
        }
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

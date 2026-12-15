//! Papiervorlagen. Der Hintergrund ist eine eigene Ebene und kann jederzeit
//! gewechselt werden, ohne die Inhalte der Seite zu verändern.

use crate::color::Rgba;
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
}

impl Default for Background {
    fn default() -> Self {
        Self::Paper(PaperTemplate::default())
    }
}

impl Background {
    #[must_use]
    pub fn paper_color(&self) -> Rgba {
        match self {
            Self::Paper(t) => t.paper_color,
        }
    }
}

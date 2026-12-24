//! Kernlogik der Schreibapp: Datenmodell, Geometrie und Tessellierung.
//!
//! Diese Crate kennt weder GUI noch GPU noch Dateisystem und ist dadurch
//! vollständig mit Unit-Tests abdeckbar.

pub mod annot;
pub mod asset;
pub mod calc;
pub mod circuit;
pub mod color;
pub mod curve;
pub mod document;
pub mod edit;
pub mod erase_session;
pub mod eraser;
pub mod fill;
pub mod geom;
pub mod history;
pub mod id;
pub mod learn;
pub mod line_style;
pub mod link;
pub mod logic;
pub mod measure;
pub mod mesh_cache;
pub mod outline;
pub mod pages;
pub mod paper;
pub mod redact;
pub mod rub;
pub mod scribble;
pub mod selection;
pub mod shapes;
pub mod smoothing;
pub mod stroke;
pub mod svg;
pub mod templates;
pub mod tessellate;
pub mod tidy;
pub mod tip;
pub mod writing_guide;

pub use color::Rgba;
pub use document::{Document, Item, Layer, Page, PageSize, SharedPage};
pub use geom::{Point, Rect};
pub use id::{ItemId, PageId};
pub use paper::{Background, PaperKind, PaperTemplate};
pub use stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};

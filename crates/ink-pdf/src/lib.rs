//! PDF-Anbindung über pdfium: Öffnen, Kachel-Rendering, Export, Textsuche.
//!
//! pdfium wird zur Laufzeit als Bibliothek geladen (`pdfium.dll` neben der
//! Exe). Fehlt sie, funktioniert die App weiter, nur ohne PDF-Funktionen.
//!
//! Alle Koordinaten nach außen sind Seitenpunkte wie in `ink-core`
//! (Ursprung oben links, y nach unten, Seitendrehung bereits angewendet).

mod engine;
mod export;
mod geom;
mod markup_annots;
mod notes_pdf;
mod overlay;
mod pdf_annots;
mod service;
mod svg_export;
pub mod text;

pub use engine::{Engine, PdfInfo, PixelRegion, SearchHit};
pub use export::ExportOptions;
pub use notes_pdf::{EMBED_NAME, LoadedPdf, Outside, document_for_pdf};
pub use service::{
    ExportKind, MAX_LEVEL, MIN_LEVEL, PdfService, ServiceEvent, TILE_PX, Thumbnail, TileImage,
    TileKey, level_for, tiles_for,
};

use pdfium_render::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum PdfError {
    #[error(
        "PDF-Bibliothek (pdfium) nicht gefunden. Lege pdfium.dll neben die Schreibapp.exe (siehe tools\\pdfium-holen.cmd). Gesucht: {0}"
    )]
    LibraryMissing(String),
    #[error("PDF-Bibliothek konnte nicht geladen werden: {0}")]
    LibraryLoad(String),
    #[error("PDF konnte nicht geöffnet werden: {0}")]
    Open(String),
    #[error("Die PDF ist passwortgeschützt; das wird noch nicht unterstützt")]
    Password,
    #[error("PDF-Seite {0} gibt es nicht")]
    NoSuchPage(u32),
    #[error("Eingebettete PDF fehlt im Dokument")]
    MissingAsset,
    #[error("PDF-Fehler: {0}")]
    Pdfium(String),
    #[error("Ein-/Ausgabefehler: {0}")]
    Io(#[from] std::io::Error),
    #[error("Bild konnte nicht gespeichert werden: {0}")]
    Image(String),
    #[error("Notiz konnte nicht gelesen/geschrieben werden: {0}")]
    Format(String),
    #[error("Der PDF-Dienst ist nicht verfügbar")]
    ServiceGone,
}

impl From<PdfiumError> for PdfError {
    fn from(e: PdfiumError) -> Self {
        Self::Pdfium(format!("{e:?}"))
    }
}

pub type Result<T> = std::result::Result<T, PdfError>;

/// Plattform-Unterordner in `vendor/pdfium/`.
const PLATFORM_DIR: &str = if cfg!(windows) {
    "win-x64"
} else {
    "linux-x64"
};

/// Orte, an denen pdfium gesucht wird, in dieser Reihenfolge:
/// `SCHREIBAPP_PDFIUM` (Datei oder Ordner), Ordner der Exe, Arbeitsordner,
/// `vendor/pdfium/<plattform>` im Quellbaum (Entwicklung und Tests).
#[must_use]
pub fn library_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("SCHREIBAPP_PDFIUM") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            out.push(Pdfium::pdfium_platform_library_name_at_path(&p));
        } else {
            out.push(p);
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        out.push(Pdfium::pdfium_platform_library_name_at_path(&dir));
    }
    out.push(Pdfium::pdfium_platform_library_name_at_path("."));
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/pdfium")
        .join(PLATFORM_DIR);
    out.push(Pdfium::pdfium_platform_library_name_at_path(&vendor));
    out
}

static PDFIUM: OnceLock<std::result::Result<&'static Pdfium, String>> = OnceLock::new();

/// Lädt pdfium einmal pro Prozess (danach immer dasselbe Ergebnis).
pub fn pdfium() -> Result<&'static Pdfium> {
    let r = PDFIUM.get_or_init(|| {
        let candidates = library_candidates();
        let Some(path) = candidates.iter().find(|p| p.is_file()) else {
            let list: Vec<String> = candidates.iter().map(|p| p.display().to_string()).collect();
            return Err(format!("missing:{}", list.join("; ")));
        };
        match Pdfium::bind_to_library(path) {
            Ok(bindings) => {
                tracing::info!("pdfium geladen: {}", path.display());
                Ok(&*Box::leak(Box::new(Pdfium::new(bindings))))
            }
            Err(e) => Err(format!("load:{} ({e:?})", path.display())),
        }
    });
    match r {
        Ok(p) => Ok(p),
        Err(e) => Err(match e.split_once(':') {
            Some(("missing", rest)) => PdfError::LibraryMissing(rest.to_owned()),
            Some((_, rest)) => PdfError::LibraryLoad(rest.to_owned()),
            None => PdfError::LibraryLoad(e.clone()),
        }),
    }
}

/// Ist pdfium verfügbar?
#[must_use]
pub fn available() -> bool {
    pdfium().is_ok()
}

/// Erzeugt ein einfaches Test-PDF: eine A4-Seite pro Eintrag mit diesem Text
/// oben links (Helvetica 24 pt). `rotate_last` dreht die letzte Seite um 90°.
#[doc(hidden)]
pub fn sample_pdf(texts: &[&str], rotate_last: bool) -> Result<Vec<u8>> {
    let pdfium = pdfium()?;
    let mut doc = pdfium.create_new_pdf()?;
    let font = doc.fonts_mut().helvetica();
    let n = texts.len();
    for (i, t) in texts.iter().enumerate() {
        let mut page = doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4())?;
        page.objects_mut().create_text_object(
            PdfPoints::new(50.0),
            PdfPoints::new(780.0),
            *t,
            font,
            PdfPoints::new(24.0),
        )?;
        if rotate_last && i + 1 == n {
            page.set_rotation(PdfPageRenderRotation::Degrees90);
        }
    }
    Ok(doc.save_to_bytes()?)
}

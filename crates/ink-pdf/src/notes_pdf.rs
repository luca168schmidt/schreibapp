//! PDFs mit Notizen direkt bearbeiten.
//!
//! Eine geöffnete PDF wird beim Speichern wieder als PDF geschrieben:
//! Striche, Text und Bilder als sichtbare Vektorobjekte (damit Edge oder
//! Acrobat sie zeigen) und zusätzlich die vollständige Notiz als eingebettete
//! Datei [`EMBED_NAME`]. Beim erneuten Öffnen wird diese Notiz geladen, die
//! Striche bleiben also bearbeitbar. Hintergrund ist immer die *unveränderte*
//! Original-PDF, so werden Striche nie doppelt gezeichnet.
//!
//! Zeigt das Dokument die Seiten der Original-PDF 1:1, wird inkrementell
//! gespeichert: Die Datei beginnt mit der Original-PDF Byte für Byte, dahinter
//! folgen nur die Notizen. Die eingebettete Notiz verweist dann auf diesen
//! Anfang, statt die PDF ein zweites Mal zu enthalten. Unveränderte Seiten
//! werden nicht neu kodiert.

use crate::engine::{Engine, info_of, open_error};
use crate::export::{PageOpts, write_page};
use crate::{PdfError, Result};
use ink_core::PageSize;
use ink_core::asset::{Asset, AssetId, AssetKind};
use ink_core::document::{Document, Item, Page};
use ink_core::id::{DocumentId, LayerId, PageId};
use ink_core::paper::{Background, PaperTemplate};
use ink_format::SaveMarker;
use pdfium_render::prelude::*;

/// Name der eingebetteten Notizdatei in der PDF.
pub const EMBED_NAME: &str = "schreibapp-notizen.snote";

/// Ergebnis von [`Engine::load_pdf_document`].
#[derive(Debug)]
pub struct LoadedPdf {
    pub doc: Document,
    pub marker: Option<SaveMarker>,
    /// Die PDF enthielt bereits Notizen der Schreibapp.
    pub embedded: bool,
    /// Die PDF enthielt Notizen, wurde aber danach von einem anderen Programm
    /// komplett neu geschrieben: Die Notizen sind nur noch als Teil der Seiten
    /// sichtbar, nicht mehr als Striche bearbeitbar.
    pub notes_lost: bool,
    pub outside: Outside,
}

/// Was ein anderes Programm seit dem letzten Speichern der App an einer PDF mit
/// Notizen geändert hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outside {
    /// Nichts.
    #[default]
    Unchanged,
    /// Geändert und übernommen: Das Dokument zeigt den Stand der Datei, die
    /// Notizen sind weiter als Striche bearbeitbar.
    Merged,
    /// Geändert, aber nicht übernehmbar: Das Dokument zeigt den Stand vor der
    /// fremden Änderung.
    Hidden,
    /// Nicht erkennbar.
    Unknown,
}

/// Seite, auf die beim Speichern etwas gezeichnet wird (Notizen oder Muster).
fn has_notes(page: &Page) -> bool {
    page.background.template().kind != ink_core::PaperKind::Blank
        || page.visible_items().next().is_some()
}

/// Feste ID je Asset und Rolle (gleiche PDF → gleiche IDs beim erneuten Öffnen).
fn seed(asset: &AssetId, what: &str, i: usize) -> String {
    format!("{}/{what}/{i}", asset.as_str())
}

/// Neues Dokument, dessen Seiten die PDF-Seiten zeigen. Alle IDs leiten sich
/// aus dem Inhalt der PDF ab, damit ein Absturz-Journal auch vor dem ersten
/// Speichern wieder auf dieselben Seiten passt.
#[must_use]
pub fn document_for_pdf(
    title: &str,
    file_name: &str,
    bytes: Vec<u8>,
    page_sizes: &[(f32, f32)],
) -> Document {
    let asset = Asset::new(AssetKind::Pdf, file_name, bytes);
    let aid = asset.id.clone();
    let mut doc = Document::new(title);
    doc.id = DocumentId::derived(&seed(&aid, "doc", 0));
    doc.pages = page_sizes
        .iter()
        .enumerate()
        .map(|(i, &(w, h))| {
            let mut p = Page::new(
                PageSize::from_dimensions(w, h),
                Background::Pdf {
                    asset: aid.clone(),
                    page: u32::try_from(i).unwrap_or(u32::MAX),
                    paper: PaperTemplate::blank(),
                },
            );
            p.id = PageId::derived(&seed(&aid, "page", i));
            for (k, l) in p.layers.iter_mut().enumerate() {
                l.id = LayerId::derived(&seed(&aid, &format!("layer{k}"), i));
            }
            p.into()
        })
        .collect();
    doc.add_asset(asset);
    doc
}

/// Asset, dessen Seiten das Dokument 1:1 in Originalreihenfolge zeigt
/// (dann wird direkt in die Original-PDF geschrieben und Lesezeichen,
/// Links und Formulare bleiben erhalten).
fn same_layout_asset(doc: &Document) -> Option<&Asset> {
    let (first, _) = doc.pages.first()?.background.pdf()?;
    for (i, p) in doc.pages.iter().enumerate() {
        let (id, page) = p.background.pdf()?;
        if id != first || usize::try_from(page).ok()? != i {
            return None;
        }
    }
    doc.assets.get(first)
}

/// Eine schon vorhandene eingebettete Notiz entfernen.
fn remove_embedded(out: &mut PdfDocument<'static>) -> Result<()> {
    let mut k = out.attachments().len();
    while k > 0 {
        k -= 1;
        if out
            .attachments()
            .get(k)
            .is_ok_and(|a| a.name() == EMBED_NAME)
        {
            out.attachments_mut().delete_at_index(k)?;
        }
    }
    Ok(())
}

impl Engine {
    /// Lädt eine PDF-Datei als Dokument: mit eingebetteter Notiz, sonst frisch.
    pub fn load_pdf_document(
        &self,
        bytes: Vec<u8>,
        title: &str,
        file_name: &str,
    ) -> Result<LoadedPdf> {
        let pdf = self
            .pdfium()
            .load_pdf_from_byte_vec(bytes.clone(), None)
            .map_err(open_error)?;
        let mut notes_lost = false;
        for a in pdf.attachments().iter() {
            if a.name() != EMBED_NAME {
                continue;
            }
            let data = match a.save_to_bytes() {
                Ok(d) => d,
                Err(e) => {
                    tracing::warn!("Eingebettete Notiz unlesbar: {e}");
                    notes_lost = true;
                    continue;
                }
            };
            let own = |doc, marker, outside| LoadedPdf {
                doc,
                marker,
                embedded: true,
                notes_lost: false,
                outside,
            };
            match ink_format::read_marked_from_host(std::io::Cursor::new(&data), &bytes) {
                Ok((doc, marker)) => {
                    let outside = match crate::overlay::appended_after(&bytes, &data) {
                        Some(false) => Outside::Unchanged,
                        Some(true) => match self.merge_outside(&bytes, &data, file_name) {
                            Ok((doc, marker)) => return Ok(own(doc, marker, Outside::Merged)),
                            Err(e) => {
                                tracing::warn!("Fremde Änderung nicht übernehmbar: {e}");
                                Outside::Hidden
                            }
                        },
                        None => Outside::Unknown,
                    };
                    return Ok(own(doc, marker, outside));
                }
                Err(e) => {
                    match self.merge_outside(&bytes, &data, file_name) {
                        Ok((doc, marker)) => return Ok(own(doc, marker, Outside::Merged)),
                        Err(e) => tracing::warn!("Fremde Änderung nicht übernehmbar: {e}"),
                    }
                    tracing::warn!("Eingebettete Notiz unlesbar, öffne PDF neu: {e}");
                    notes_lost = true;
                }
            }
        }
        drop(pdf);
        let mut plain = self.load_pdf_plain(bytes, title, file_name)?;
        plain.notes_lost = notes_lost;
        Ok(plain)
    }

    /// Lädt eine PDF so, wie andere Programme sie zeigen: Eine eingebettete Notiz
    /// wird nicht beachtet, frühere Notizen sind Teil der Seiten.
    pub fn load_pdf_plain(
        &self,
        bytes: Vec<u8>,
        title: &str,
        file_name: &str,
    ) -> Result<LoadedPdf> {
        let pdf = self
            .pdfium()
            .load_pdf_from_byte_vec(bytes.clone(), None)
            .map_err(open_error)?;
        let info = info_of(&pdf);
        drop(pdf);
        if info.page_count() == 0 {
            return Err(PdfError::Open("Die PDF hat keine Seiten".into()));
        }
        Ok(LoadedPdf {
            doc: document_for_pdf(title, file_name, bytes, &info.page_sizes),
            marker: None,
            embedded: false,
            notes_lost: false,
            outside: Outside::Unchanged,
        })
    }

    /// Ein anderes Programm hat die PDF mit Notizen geändert (Markierung in Edge,
    /// ausgefülltes Formular …): Die Datei ohne die Notizen der App wird zum neuen
    /// Hintergrund, die Striche kommen aus der eingebetteten Notiz `embed`.
    fn merge_outside(
        &self,
        file: &[u8],
        embed: &[u8],
        file_name: &str,
    ) -> Result<(Document, Option<SaveMarker>)> {
        let format = |m: &str| PdfError::Format(m.to_owned());
        let ink_format::Detached {
            mut doc,
            marker,
            host,
        } = ink_format::read_detached(std::io::Cursor::new(embed))
            .map_err(|e| PdfError::Format(e.to_string()))?;
        let host = host.ok_or_else(|| format("Seiten wurden neu zusammengesetzt"))?;
        let with_notes: Vec<usize> = doc
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| has_notes(p))
            .map(|(i, _)| i)
            .collect();
        let clean = crate::overlay::strip_notes(file, &with_notes, EMBED_NAME)?;
        // Gegenprobe: gleiche Seiten, keine Notiz mehr eingebettet.
        let check = self
            .pdfium()
            .load_pdf_from_byte_vec(clean.clone(), None)
            .map_err(open_error)?;
        let sizes = info_of(&check).page_sizes;
        let embedded = check.attachments().iter().any(|a| a.name() == EMBED_NAME);
        drop(check);
        let same = sizes.len() == doc.pages.len()
            && sizes.iter().zip(&doc.pages).all(|(&(w, h), p)| {
                let (pw, ph) = p.size.dimensions();
                (w - pw).abs() < 1.0 && (h - ph).abs() < 1.0
            });
        if embedded || !same {
            return Err(format("Seiten passen nicht mehr zu den Notizen"));
        }
        let asset = Asset::new(AssetKind::Pdf, file_name, clean);
        for page in &mut doc.pages {
            if let Background::Pdf { asset: id, .. } = &mut page.background
                && *id == host
            {
                *id = asset.id.clone();
            }
        }
        doc.add_asset(asset);
        Ok((doc, marker))
    }

    /// Das Dokument als PDF mit sichtbaren Notizen und eingebetteter Notizdatei.
    pub fn pdf_with_notes(
        &mut self,
        doc: &Document,
        marker: Option<&SaveMarker>,
    ) -> Result<Vec<u8>> {
        let format = |e: ink_format::FormatError| PdfError::Format(e.to_string());
        let all: Vec<usize> = (0..doc.pages.len()).collect();
        if let Some(asset) = same_layout_asset(doc) {
            match self.append_to_original(doc, marker, asset) {
                Ok(bytes) => return Ok(bytes),
                Err(e) => tracing::warn!("Notizen nicht anhängbar ({e}), speichere komplett"),
            }
            // Rückfall: Notizen direkt in die Seiten, Notiz mit eigener Kopie des Originals.
            let mut out = self
                .pdfium()
                .load_pdf_from_byte_vec(asset.data.to_vec(), None)
                .map_err(open_error)?;
            if usize::try_from(out.pages().len()).ok() == Some(doc.pages.len()) {
                self.write_notes_in_place(&mut out, doc)?;
                remove_embedded(&mut out)?;
                let full = ink_format::to_bytes(doc, marker).map_err(format)?;
                out.attachments_mut()
                    .create_attachment_from_bytes(EMBED_NAME, &full)?;
                return Ok(out.save_to_bytes()?);
            }
        }
        let mut out = self.build_export(doc, &all, false)?;
        remove_embedded(&mut out)?;
        let full = ink_format::to_bytes(doc, marker).map_err(format)?;
        out.attachments_mut()
            .create_attachment_from_bytes(EMBED_NAME, &full)?;
        Ok(out.save_to_bytes()?)
    }

    /// Original-PDF unverändert + angehängte Notizen (siehe [`crate::overlay`]).
    fn append_to_original(
        &mut self,
        doc: &Document,
        marker: Option<&SaveMarker>,
        asset: &Asset,
    ) -> Result<Vec<u8>> {
        // Lage der Original-Seiten.
        let original = self
            .pdfium()
            .load_pdf_from_byte_vec(asset.data.to_vec(), None)
            .map_err(open_error)?;
        if usize::try_from(original.pages().len()).ok() != Some(doc.pages.len()) {
            return Err(PdfError::Format("Seitenzahl passt nicht".into()));
        }
        let mut geoms = Vec::with_capacity(doc.pages.len());
        for page in original.pages().iter() {
            geoms.push(crate::engine::geom_of(&page));
        }
        let has_embedded = original
            .attachments()
            .iter()
            .any(|a| a.name() == EMBED_NAME);
        drop(original);
        if has_embedded {
            // Altes Original mit eigener Notiz: nicht stapeln.
            return Err(PdfError::Format("Original enthält schon eine Notiz".into()));
        }

        // Seiten mit Notizen (oder Muster) als eigene kleine PDF zeichnen.
        let mut notes_doc = doc.clone();
        let mut pages = Vec::new();
        for (i, page) in doc.pages.iter().enumerate() {
            if !has_notes(page) {
                continue;
            }
            let mut tpl = page.background.template().clone();
            // Papierfarbe nie über das Original legen.
            tpl.paper_color = ink_core::Rgba::WHITE;
            notes_doc.pages[i].background = Background::Paper(tpl);
            pages.push(crate::overlay::NotesPage {
                original: i,
                geom: geoms[i],
                notes_page: pages.len(),
                height: page.size.dimensions().1,
            });
        }
        let indices: Vec<usize> = pages.iter().map(|p| p.original).collect();
        let notes = if indices.is_empty() {
            Vec::new()
        } else {
            self.build_export(&notes_doc, &indices, false)?
                .save_to_bytes()?
        };
        let slim = ink_format::to_bytes_in_host(doc, marker, &asset.id)
            .map_err(|e| PdfError::Format(e.to_string()))?;
        let out = crate::overlay::append_notes(&asset.data, &notes, &pages, EMBED_NAME, &slim)?;
        if !out.starts_with(&asset.data) {
            return Err(PdfError::Format("Original nicht unverändert".into()));
        }
        // Gegenprobe: pdfium kann das Ergebnis öffnen und findet die Notiz.
        let check = self
            .pdfium()
            .load_pdf_from_byte_vec(out.clone(), None)
            .map_err(open_error)?;
        let ok = usize::try_from(check.pages().len()).ok() == Some(doc.pages.len())
            && check.attachments().iter().any(|a| a.name() == EMBED_NAME);
        drop(check);
        if ok {
            Ok(out)
        } else {
            Err(PdfError::Format("Gegenprobe fehlgeschlagen".into()))
        }
    }

    fn write_notes_in_place(&self, out: &mut PdfDocument<'static>, doc: &Document) -> Result<()> {
        let has_text = doc
            .pages
            .iter()
            .any(|p| p.visible_items().any(|it| matches!(it, Item::Text(_))));
        let font = if has_text {
            Some(
                out.fonts_mut()
                    .load_true_type_from_bytes(epaint_default_fonts::UBUNTU_LIGHT, true)?,
            )
        } else {
            None
        };
        for (i, page) in doc.pages.iter().enumerate() {
            // Seiten ohne Notizen und ohne Muster bleiben unangetastet (werden
            // beim inkrementellen Speichern nicht neu geschrieben).
            if !has_notes(page) {
                continue;
            }
            let idx = PdfPageIndex::try_from(i).map_err(|_| PdfError::NoSuchPage(u32::MAX))?;
            let mut target = out.pages().get(idx)?;
            target.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
            let geom = crate::engine::geom_of(&target);
            write_page(
                out,
                &mut target,
                doc,
                page,
                font,
                &geom,
                PageOpts::default(),
            )?;
            target.regenerate_content()?;
        }
        Ok(())
    }
}

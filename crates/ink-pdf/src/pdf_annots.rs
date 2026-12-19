//! Echte PDF-Anmerkungen im Export: Links (`/Link` mit `/URI` oder Sprung
//! zur Seite) über verlinkten Elementen und – auf Wunsch – Handschrift, Markierungen
//! und Textfelder als bearbeitbare Anmerkungen (`/Ink`, `/Highlight`, `/FreeText`).
//!
//! pdfium schreibt die Export-PDF; danach hängt dieses Modul die Anmerkungen
//! als PDF-Erweiterung (ISO 32000-1, 7.5.6) an, wie [`crate::overlay`]: Nur
//! die Seitenobjekte mit neuen Anmerkungen werden neu geschrieben.

use crate::geom::PageGeom;
use crate::{PdfError, Result};
use ink_core::document::Document;
use ink_core::link::{LinkTarget, parse};
use lopdf::{Dictionary, Document as LoDoc, IncrementalDocument, Object, StringFormat};

fn err(e: impl std::fmt::Display) -> PdfError {
    PdfError::Pdfium(format!("PDF-Anmerkungen: {e}"))
}

/// Rechteck im PDF-Nutzerraum (`x0, y0, x1, y1`, y nach oben).
pub(crate) type PdfRect = [f32; 4];

/// Ziel eines Links in der Export-PDF.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Target {
    Uri(String),
    /// Seite der Export-PDF (0-basiert).
    Page(usize),
}

/// Darstellung einer Anmerkung (`/AP /N`): Formular im Seitenraum.
#[derive(Debug, Clone)]
pub(crate) struct Appearance {
    pub bbox: PdfRect,
    pub content: Vec<u8>,
    pub resources: Dictionary,
}

/// Eine Anmerkung auf einer Seite der Export-PDF.
#[derive(Debug, Clone)]
pub(crate) enum Annot {
    Link {
        rect: PdfRect,
        target: Target,
    },
    /// Bearbeitbare Anmerkung: Wörterbuch (ohne `/Type`, `/P`, `/AP`) und Darstellung.
    Markup {
        dict: Dictionary,
        ap: Appearance,
    },
}

/// Umschließendes PDF-Rechteck eines App-Rechtecks auf einer Seite.
pub(crate) fn pdf_rect(geom: &PageGeom, r: ink_core::Rect) -> PdfRect {
    let corners = [
        geom.app_to_pdf(r.min.x, r.min.y),
        geom.app_to_pdf(r.max.x, r.min.y),
        geom.app_to_pdf(r.max.x, r.max.y),
        geom.app_to_pdf(r.min.x, r.max.y),
    ];
    let mut out = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in corners {
        out[0] = out[0].min(x);
        out[1] = out[1].min(y);
        out[2] = out[2].max(x);
        out[3] = out[3].max(y);
    }
    out
}

/// Link-Anmerkungen der exportierten Seiten `indices` (Dokument-Indizes, in
/// Export-Reihenfolge) mit ihrer Lage `geoms`. Seitenlinks auf nicht
/// exportierte Seiten und unverständliche Links entfallen.
pub(crate) fn links(doc: &Document, indices: &[usize], geoms: &[PageGeom]) -> Vec<Vec<Annot>> {
    indices
        .iter()
        .zip(geoms)
        .map(|(&i, geom)| {
            let Some(page) = doc.pages.get(i) else {
                return Vec::new();
            };
            page.visible_items()
                .filter_map(|it| {
                    let link = it.extra().link()?;
                    let target = match parse(link, doc.pages.len()) {
                        LinkTarget::Url(u) => Target::Uri(u),
                        LinkTarget::Page(p) => Target::Page(indices.iter().position(|&k| k == p)?),
                        LinkTarget::Invalid => return None,
                    };
                    let b = it.bounds();
                    if !b.width().is_finite() || !b.height().is_finite() {
                        return None;
                    }
                    Some(Annot::Link {
                        rect: pdf_rect(geom, b),
                        target,
                    })
                })
                .collect()
        })
        .collect()
}

fn real_array(v: &[f32]) -> Object {
    Object::Array(v.iter().map(|x| Object::Real(f64::from(*x))).collect())
}

/// Anmerkungs-Wörterbuch.
fn annot_dict(a: &Annot, page_ids: &[lopdf::ObjectId], doc: &mut LoDoc) -> Option<Dictionary> {
    match a {
        Annot::Markup { dict, ap } => {
            let mut d = dict.clone();
            d.set("Type", Object::Name(b"Annot".to_vec()));
            let stream = lopdf::Stream::new(
                Dictionary::from_iter(vec![
                    ("Type", Object::Name(b"XObject".to_vec())),
                    ("Subtype", Object::Name(b"Form".to_vec())),
                    ("BBox", real_array(&ap.bbox)),
                    ("Resources", Object::Dictionary(ap.resources.clone())),
                ]),
                ap.content.clone(),
            );
            let id = doc.add_object(stream);
            d.set(
                "AP",
                Object::Dictionary(Dictionary::from_iter(vec![("N", Object::Reference(id))])),
            );
            Some(d)
        }
        Annot::Link { rect, target } => {
            let mut d = Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Annot".to_vec())),
                ("Subtype", Object::Name(b"Link".to_vec())),
                ("Rect", real_array(rect)),
                ("Border", Object::Array(vec![0.into(), 0.into(), 0.into()])),
            ]);
            match target {
                Target::Uri(u) => d.set(
                    "A",
                    Object::Dictionary(Dictionary::from_iter(vec![
                        ("S", Object::Name(b"URI".to_vec())),
                        (
                            "URI",
                            Object::String(u.as_bytes().to_vec(), StringFormat::Literal),
                        ),
                    ])),
                ),
                Target::Page(p) => d.set(
                    "Dest",
                    Object::Array(vec![
                        Object::Reference(*page_ids.get(*p)?),
                        Object::Name(b"Fit".to_vec()),
                    ]),
                ),
            }
            Some(d)
        }
    }
}

/// Hängt die Anmerkungen `annots` (je Seite der PDF eine Liste) an `pdf` an.
/// Ohne Anmerkungen bleibt die PDF unverändert.
pub(crate) fn add_annotations(pdf: Vec<u8>, annots: &[Vec<Annot>]) -> Result<Vec<u8>> {
    if annots.iter().all(Vec::is_empty) {
        return Ok(pdf);
    }
    let prev = LoDoc::load_mem(&pdf).map_err(err)?;
    let mut inc = IncrementalDocument::create_from(pdf, prev);
    let page_ids: Vec<lopdf::ObjectId> =
        inc.get_prev_documents().get_pages().into_values().collect();
    for (i, list) in annots.iter().enumerate() {
        if list.is_empty() {
            continue;
        }
        let Some(&page_id) = page_ids.get(i) else {
            continue;
        };
        // Vorhandene Anmerkungen der Seite (direkt oder als eigenes Objekt) behalten.
        let mut all: Vec<Object> = {
            let prev = inc.get_prev_documents();
            let page = prev.get_dictionary(page_id).map_err(err)?;
            match page.get(b"Annots") {
                Ok(Object::Reference(id)) => match prev.get_object(*id) {
                    Ok(Object::Array(a)) => a.clone(),
                    _ => Vec::new(),
                },
                Ok(Object::Array(a)) => a.clone(),
                _ => Vec::new(),
            }
        };
        for a in list {
            let Some(mut d) = annot_dict(a, &page_ids, &mut inc.new_document) else {
                continue;
            };
            d.set("P", Object::Reference(page_id));
            all.push(Object::Reference(inc.new_document.add_object(d)));
        }
        inc.opt_clone_object_to_new_document(page_id).map_err(err)?;
        inc.new_document
            .get_dictionary_mut(page_id)
            .map_err(err)?
            .set("Annots", Object::Array(all));
    }
    let mut out = Vec::new();
    inc.save_to(&mut out).map_err(err)?;
    Ok(out)
}

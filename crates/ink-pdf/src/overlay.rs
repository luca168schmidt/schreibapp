//! Notizen als inkrementelle Erweiterung einer PDF.
//!
//! Die Original-PDF bleibt Byte für Byte am Anfang der Datei stehen. Dahinter
//! wird eine PDF-Erweiterung (ISO 32000-1, 7.5.6) angehängt, die nur Neues
//! enthält:
//!
//! - je beschriftete Seite ein Form-XObject mit den Notizen (von pdfium als
//!   eigene kleine PDF gezeichnet, Schriften und Bilder darin),
//! - die geänderten Seitenobjekte: Inhalt `q … Q` um den Originalinhalt,
//!   danach `/SchreibappNotizen<Seite> Do`; die Original-Inhaltsströme werden nur
//!   referenziert, nicht neu kodiert,
//! - die eingebettete Notizdatei samt geänderter Katalog-/Namensbaum-Objekte.
//!
//! So muss die eingebettete Notiz die Original-PDF nicht ein zweites Mal
//! enthalten: Sie verweist auf die ersten Bytes der Datei (siehe
//! `ink_format::to_bytes_in_host`).

use crate::geom::PageGeom;
use crate::{PdfError, Result};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, StringFormat};
use std::collections::HashMap;

/// Name des Form-XObjects mit den Notizen in den Seitenressourcen, gefolgt von
/// der Seitennummer: Viele PDFs teilen ein Ressourcen-Objekt zwischen Seiten, ein
/// gemeinsamer Name zeigte dann auf allen Seiten die Notizen der letzten.
/// (Dateien vor dem 24.12.2026: ohne Nummer.)
const XOBJECT_NAME: &str = "SchreibappNotizen";

fn err(e: impl std::fmt::Display) -> PdfError {
    PdfError::Pdfium(format!("PDF-Erweiterung: {e}"))
}

/// Notizen einer Seite: Index der Original-Seite, ihre Lage und die
/// Seitennummer (0-basiert) in der Notiz-PDF.
pub(crate) struct NotesPage {
    pub original: usize,
    pub geom: PageGeom,
    pub notes_page: usize,
    /// Höhe der Notiz-Seite (App-Punkte, ungedreht).
    pub height: f32,
}

/// Matrix [a b c d e f], die die Notiz-Seite (ungedreht, y nach oben) in den
/// Nutzerraum der Original-Seite abbildet.
fn form_matrix(geom: PageGeom, height: f32) -> [f32; 6] {
    // Notiz-Seite: App (x, y) → (x, H − y). Gesucht M mit M(x, H − y) = geom(x, y),
    // also M(u, v) = geom(u, H − v).
    let at = |u: f32, v: f32| geom.app_to_pdf(u, height - v);
    let (e, f) = at(0.0, 0.0);
    let (ax, ay) = at(1.0, 0.0);
    let (cx, cy) = at(0.0, 1.0);
    [ax - e, ay - f, cx - e, cy - f, e, f]
}

/// Kopiert ein Objekt (mit allem, worauf es verweist) aus `src` nach `dst`.
fn deep_copy(
    src: &Document,
    obj: &Object,
    dst: &mut Document,
    map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<Object> {
    Ok(match obj {
        Object::Reference(id) => {
            if let Some(new) = map.get(id) {
                return Ok(Object::Reference(*new));
            }
            let new = dst.new_object_id();
            map.insert(*id, new);
            let target = src.get_object(*id).map_err(err)?;
            let copied = deep_copy(src, target, dst, map)?;
            dst.objects.insert(new, copied);
            Object::Reference(new)
        }
        Object::Array(items) => Object::Array(
            items
                .iter()
                .map(|o| deep_copy(src, o, dst, map))
                .collect::<Result<_>>()?,
        ),
        Object::Dictionary(d) => Object::Dictionary(copy_dict(src, d, dst, map)?),
        Object::Stream(s) => {
            let mut s2 = Stream::new(copy_dict(src, &s.dict, dst, map)?, s.content.clone());
            s2.allows_compression = s.allows_compression;
            Object::Stream(s2)
        }
        other => other.clone(),
    })
}

fn copy_dict(
    src: &Document,
    d: &Dictionary,
    dst: &mut Document,
    map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<Dictionary> {
    let mut out = Dictionary::new();
    for (k, v) in d {
        out.set(k.clone(), deep_copy(src, v, dst, map)?);
    }
    Ok(out)
}

/// Ein unkomprimierter, kleiner Inhaltsstrom.
fn plain_stream(content: &[u8]) -> Stream {
    Stream::new(Dictionary::new(), content.to_vec())
}

/// Hängt die Notizen (`notes`: von pdfium erzeugte PDF, eine Seite je Eintrag
/// in `pages`) und die eingebettete Datei an `original` an.
pub(crate) fn append_notes(
    original: &[u8],
    notes: &[u8],
    pages: &[NotesPage],
    embed_name: &str,
    embed: &[u8],
) -> Result<Vec<u8>> {
    let prev = Document::load_mem(original).map_err(err)?;
    if prev.is_encrypted() {
        return Err(err("verschlüsselte PDF"));
    }
    let notes_doc = if pages.is_empty() {
        Document::new()
    } else {
        Document::load_mem(notes).map_err(err)?
    };
    let mut inc = IncrementalDocument::create_from(original.to_vec(), prev);
    let orig_pages = inc.get_prev_documents().get_pages();
    let note_pages = notes_doc.get_pages();
    let mut map = HashMap::new();

    for p in pages {
        let page_id = *orig_pages
            .get(&(u32::try_from(p.original).map_err(err)? + 1))
            .ok_or_else(|| err("Seite fehlt"))?;
        let note_id = *note_pages
            .get(&(u32::try_from(p.notes_page).map_err(err)? + 1))
            .ok_or_else(|| err("Notizseite fehlt"))?;

        // Form-XObject aus der Notiz-Seite.
        let content = notes_doc.get_page_content(note_id);
        let note_dict = notes_doc.get_dictionary(note_id).map_err(err)?;
        let resources = match note_dict.get(b"Resources") {
            Ok(r) => deep_copy(&notes_doc, r, &mut inc.new_document, &mut map)?,
            Err(_) => Object::Dictionary(Dictionary::new()),
        };
        let bbox = note_dict
            .get(b"MediaBox")
            .cloned()
            .unwrap_or_else(|_| Object::Array(vec![0.into(), 0.into(), 1000.into(), 1000.into()]));
        let m = form_matrix(p.geom, p.height);
        let mut form = Stream::new(
            Dictionary::from_iter(vec![
                ("Type", Object::Name(b"XObject".to_vec())),
                ("Subtype", Object::Name(b"Form".to_vec())),
                ("BBox", bbox),
                (
                    "Matrix",
                    Object::Array(m.iter().map(|v| Object::Real(f64::from(*v))).collect()),
                ),
                ("Resources", resources),
            ]),
            content,
        );
        form.compress().map_err(err)?;
        let form_id = inc.new_document.add_object(form);
        let name = format!("{XOBJECT_NAME}{}", p.original + 1);
        inc.add_xobject(page_id, name.as_bytes(), form_id)
            .map_err(err)?;

        // Seiteninhalt: q <Original> Q q /SchreibappNotizen Do Q
        let old_contents: Vec<Object> = {
            let prev = inc.get_prev_documents();
            let page = prev.get_dictionary(page_id).map_err(err)?;
            match page.get(b"Contents") {
                Ok(Object::Reference(id)) => match prev.get_object(*id) {
                    Ok(Object::Array(a)) => a.clone(),
                    _ => vec![Object::Reference(*id)],
                },
                Ok(Object::Array(a)) => a.clone(),
                _ => Vec::new(),
            }
        };
        let open = inc.new_document.add_object(plain_stream(b"q\n"));
        let tail = format!("\nQ\nq /{name} Do Q\n");
        let close = inc
            .new_document
            .add_object(plain_stream(tail.as_bytes()));
        let mut contents = vec![Object::Reference(open)];
        contents.extend(old_contents);
        contents.push(Object::Reference(close));
        inc.opt_clone_object_to_new_document(page_id).map_err(err)?;
        inc.new_document
            .get_dictionary_mut(page_id)
            .map_err(err)?
            .set("Contents", Object::Array(contents));
    }

    add_attachment(&mut inc, embed_name, embed)?;

    let mut out = Vec::with_capacity(original.len() + embed.len() + 4096);
    inc.save_to(&mut out).map_err(err)?;
    Ok(out)
}

/// Hat ein anderes Programm die Datei nach dem letzten Speichern der App ergänzt?
/// `embed` ist die eingebettete Notiz. `None`: nicht erkennbar (Notiz nicht im
/// Klartext in der Datei).
pub(crate) fn appended_after(file: &[u8], embed: &[u8]) -> Option<bool> {
    let at = file.len().checked_sub(embed.len())?;
    let start = (0..=at).rev().find(|&i| file[i..].starts_with(embed))?;
    let tail = &file[start + embed.len()..];
    // Hinter der Notiz steht genau ein Verzeichnis: das der App.
    let key = b"startxref";
    Some(tail.windows(key.len()).filter(|w| w == key).count() > 1)
}

/// Entfernt den Aufruf `/SchreibappNotizen… Do` aus einem Inhaltsstrom.
/// `None`: nicht enthalten.
fn without_notes_call(content: &[u8]) -> Option<Vec<u8>> {
    let needle = format!("/{XOBJECT_NAME}");
    let needle = needle.as_bytes();
    let mut out = Vec::with_capacity(content.len());
    let mut rest = content;
    let mut found = false;
    while let Some(at) = rest.windows(needle.len()).position(|w| w == needle) {
        let after = &rest[at + needle.len()..];
        let skip = after.iter().take_while(|b| b.is_ascii_digit()).count();
        let ws = after[skip..]
            .iter()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        out.extend_from_slice(&rest[..at]);
        if ws > 0 && after[skip + ws..].starts_with(b"Do") {
            found = true;
            rest = &after[skip + ws + 2..];
        } else {
            out.extend_from_slice(needle);
            rest = after;
        }
    }
    out.extend_from_slice(rest);
    found.then_some(out)
}

/// Entfernt die Verweise auf Notiz-XObjects und die eingebettete Datei `embed`
/// aus allen Wörterbüchern unter `obj`.
fn drop_references(obj: &mut Object, embed: &[u8]) {
    let dict = match obj {
        Object::Dictionary(d) => d,
        Object::Stream(s) => &mut s.dict,
        Object::Array(items) => {
            for o in items {
                drop_references(o, embed);
            }
            return;
        }
        _ => return,
    };
    let ours: Vec<Vec<u8>> = dict
        .iter()
        .map(|(k, _)| k.clone())
        .filter(|k| k.starts_with(XOBJECT_NAME.as_bytes()))
        .collect();
    for k in ours {
        dict.remove(&k);
    }
    if let Ok(Object::Array(names)) = dict.get_mut(b"Names")
        && let Some(at) = names
            .iter()
            .step_by(2)
            .position(|n| n.as_str().is_ok_and(|n| n == embed))
    {
        names.drain(2 * at..(2 * at + 2).min(names.len()));
    }
    for (_, v) in dict.iter_mut() {
        drop_references(v, embed);
    }
}

/// Gegenstück zu [`append_notes`]: die Datei ohne die Notizen der App, aber mit
/// allem, was ein anderes Programm inzwischen geändert hat. `with_notes` nennt
/// die Seiten (0-basiert), auf denen Notizen stehen müssen; fehlt dort der
/// Aufruf (Seite eingebrannt oder neu erzeugt), lässt sich nichts trennen.
pub(crate) fn strip_notes(file: &[u8], with_notes: &[usize], embed_name: &str) -> Result<Vec<u8>> {
    let mut doc = Document::load_mem(file).map_err(err)?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err(err("verschlüsselte PDF"));
    }
    for (number, page) in doc.get_pages() {
        let mut found = false;
        for id in doc.get_page_contents(page) {
            let Ok(Object::Stream(s)) = doc.get_object_mut(id) else {
                continue;
            };
            let content = if s.is_compressed() {
                s.decompressed_content().map_err(err)?
            } else {
                s.content.clone()
            };
            if let Some(clean) = without_notes_call(&content) {
                s.dict.remove(b"DecodeParms");
                s.set_plain_content(clean);
                found = true;
            }
        }
        let index = usize::try_from(number).map_err(err)?.saturating_sub(1);
        if !found && with_notes.contains(&index) {
            return Err(err("Notizen sind Teil der Seite geworden"));
        }
    }
    for obj in doc.objects.values_mut() {
        drop_references(obj, embed_name.as_bytes());
    }
    doc.prune_objects();
    let mut out = Vec::with_capacity(file.len());
    doc.save_to(&mut out).map_err(err)?;
    Ok(out)
}

/// Erster Grenzwert eines Namensbaum-Knotens (zum Sortieren).
fn lower_limit(prev: &Document, kid: &Object) -> Vec<u8> {
    let d = match kid {
        Object::Reference(id) => prev.get_dictionary(*id).ok(),
        Object::Dictionary(d) => Some(d),
        _ => None,
    };
    d.and_then(|d| d.get(b"Limits").ok())
        .and_then(|l| l.as_array().ok())
        .and_then(|l| l.first())
        .and_then(|s| s.as_str().ok())
        .map(<[u8]>::to_vec)
        .unwrap_or_default()
}

/// Bettet `data` als Datei `name` ein (Namensbaum `/EmbeddedFiles`).
fn add_attachment(inc: &mut IncrementalDocument, name: &str, data: &[u8]) -> Result<()> {
    let size = i64::try_from(data.len()).map_err(err)?;
    let file = Stream::new(
        Dictionary::from_iter(vec![
            ("Type", Object::Name(b"EmbeddedFile".to_vec())),
            (
                "Params",
                Object::Dictionary(Dictionary::from_iter(vec![("Size", Object::Integer(size))])),
            ),
        ]),
        data.to_vec(),
    )
    .with_compression(false);
    let file_id = inc.new_document.add_object(file);
    let name_str = || Object::String(name.as_bytes().to_vec(), StringFormat::Literal);
    let spec_id = inc.new_document.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Filespec".to_vec())),
        ("F", name_str()),
        ("UF", name_str()),
        (
            "EF",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F",
                Object::Reference(file_id),
            )])),
        ),
    ]));

    let root_id = inc
        .get_prev_documents()
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(err)?;
    inc.opt_clone_object_to_new_document(root_id).map_err(err)?;

    // /Names des Katalogs (direkt oder als eigenes Objekt) beschreibbar machen.
    let names_ref = {
        let cat = inc.new_document.get_dictionary(root_id).map_err(err)?;
        cat.get(b"Names").and_then(Object::as_reference).ok()
    };
    let names_id = match names_ref {
        Some(id) => {
            inc.opt_clone_object_to_new_document(id).map_err(err)?;
            id
        }
        None => {
            let inline = inc
                .new_document
                .get_dictionary(root_id)
                .map_err(err)?
                .get(b"Names")
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let id = inc.new_document.add_object(inline);
            inc.new_document
                .get_dictionary_mut(root_id)
                .map_err(err)?
                .set("Names", Object::Reference(id));
            id
        }
    };
    // /EmbeddedFiles (direkt oder als eigenes Objekt).
    let ef_ref = inc
        .new_document
        .get_dictionary(names_id)
        .map_err(err)?
        .get(b"EmbeddedFiles")
        .and_then(Object::as_reference)
        .ok();
    let tree_id = match ef_ref {
        Some(id) => {
            inc.opt_clone_object_to_new_document(id).map_err(err)?;
            id
        }
        None => {
            let inline = inc
                .new_document
                .get_dictionary(names_id)
                .map_err(err)?
                .get(b"EmbeddedFiles")
                .ok()
                .and_then(|o| o.as_dict().ok())
                .cloned()
                .unwrap_or_default();
            let id = inc.new_document.add_object(inline);
            inc.new_document
                .get_dictionary_mut(names_id)
                .map_err(err)?
                .set("EmbeddedFiles", Object::Reference(id));
            id
        }
    };
    let key = name.as_bytes();
    let kids_now = match inc
        .new_document
        .get_dictionary(tree_id)
        .map_err(err)?
        .get(b"Kids")
    {
        Ok(Object::Array(k)) => Some(k.clone()),
        _ => None,
    };
    if let Some(mut kids) = kids_now {
        // Baum mit Unterknoten: eigenes Blatt nach Grenzwerten sortiert einfügen.
        kids.push(Object::Dictionary(Dictionary::from_iter(vec![
            (
                "Names",
                Object::Array(vec![name_str(), Object::Reference(spec_id)]),
            ),
            ("Limits", Object::Array(vec![name_str(), name_str()])),
        ])));
        let prev = inc.get_prev_documents();
        kids.sort_by_key(|k| lower_limit(prev, k));
        inc.new_document
            .get_dictionary_mut(tree_id)
            .map_err(err)?
            .set("Kids", Object::Array(kids));
    } else {
        let tree = inc.new_document.get_dictionary_mut(tree_id).map_err(err)?;
        let entries: Vec<Object> = match tree.get(b"Names") {
            Ok(Object::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        // Paare (Name, Wert); unseren Namen ersetzen, sortiert einfügen.
        let mut pairs: Vec<(Vec<u8>, Object)> = entries
            .chunks(2)
            .filter_map(|c| match c {
                [k, v] => Some((
                    k.as_str().map(<[u8]>::to_vec).unwrap_or_default(),
                    v.clone(),
                )),
                _ => None,
            })
            .filter(|(k, _)| k.as_slice() != key)
            .collect();
        pairs.push((key.to_vec(), Object::Reference(spec_id)));
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        let entries: Vec<Object> = pairs
            .into_iter()
            .flat_map(|(k, v)| [Object::String(k, StringFormat::Literal), v])
            .collect();
        tree.set("Names", Object::Array(entries));
        tree.remove(b"Limits");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_matrix_matches_page_geometry() {
        for rotation in [0, 90, 180, 270] {
            let g = PageGeom {
                left: 10.0,
                bottom: 20.0,
                right: 605.0,
                top: 862.0,
                rotation,
            };
            let h = if rotation % 180 == 0 { 842.0 } else { 595.0 };
            let [a, b, c, d, e, f] = form_matrix(g, h);
            for (x, y) in [(0.0, 0.0), (100.0, 40.0), (300.0, 500.0)] {
                // Punkt der Notiz-Seite (x, H − y) → Original muss geom(x, y) sein.
                let (u, v) = (x, h - y);
                let got = (a * u + c * v + e, b * u + d * v + f);
                let want = g.app_to_pdf(x, y);
                assert!((got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3);
            }
        }
    }
}

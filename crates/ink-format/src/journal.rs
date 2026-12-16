//! Absturz-Journal: hält jede Änderung an einem geöffneten Dokument fest,
//! bis sie in der `.snote`-Datei gespeichert ist.
//!
//! Aufbau einer Journal-Datei:
//!
//! ```text
//! "SNJ1"                         Kennung
//! Rahmen 0: JournalHeader        Sitzung, Datei, Stand der Datei beim Anlegen
//! Rahmen 1…: JournalEntry        Änderung (Transaction) oder neues Asset, mit laufender Nummer
//! Rahmen = [Länge u32 LE][CRC32 u32 LE][MessagePack]
//! ```
//!
//! Wird die App mitten im Schreiben eines Rahmens beendet, ist nur dieser letzte
//! Rahmen unvollständig; er wird beim Lesen erkannt (Länge/Prüfsumme) und
//! verworfen. Alles davor bleibt gültig.
//!
//! **Wiederherstellen:** Datei laden und alle Einträge anwenden, die noch nicht
//! in ihr stecken. Welche das sind, sagt die [`SaveMarker`]-Kennung der Datei:
//! - gleiche Sitzung wie das Journal → Einträge mit Nummer > `marker.seq`;
//! - sonst muss die Datei noch genau den Stand haben, auf dem das Journal
//!   begann (`header.base`) → alle Einträge;
//! - andernfalls wurde die Datei inzwischen anderweitig geändert, dann wird
//!   nichts angewendet ([`RecoverError::FileChanged`]).

use crate::{FormatError, SaveMarker};
use ink_core::Document;
use ink_core::asset::{Asset, AssetKind};
use ink_core::history::Transaction;
use ink_core::id::DocumentId;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"SNJ1";
/// Obergrenze für einen Rahmen (schützt vor unsinnigen Längen in kaputten Dateien).
const MAX_FRAME: u32 = 1 << 30;

/// Dateiendung der Journale.
pub const JOURNAL_EXTENSION: &str = "journal";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalHeader {
    /// App-Sitzung, die das Journal schreibt.
    pub session: String,
    pub doc_id: DocumentId,
    /// Die `.snote`-Datei, zu der das Journal gehört.
    pub file: PathBuf,
    pub title: String,
    /// Kennung der Datei, als das Journal (neu) begonnen wurde.
    pub base: Option<SaveMarker>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JournalEntry {
    /// Auf das Dokument angewendete Änderung.
    Tx { seq: u64, tx: Transaction },
    /// Neu eingebettete Datei (z. B. importiertes PDF).
    Asset {
        seq: u64,
        kind: AssetKind,
        name: String,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
}

impl JournalEntry {
    #[must_use]
    pub fn seq(&self) -> u64 {
        match self {
            Self::Tx { seq, .. } | Self::Asset { seq, .. } => *seq,
        }
    }

    #[must_use]
    pub fn asset(seq: u64, asset: &Asset) -> Self {
        Self::Asset {
            seq,
            kind: asset.kind,
            name: asset.name.clone(),
            data: asset.data.to_vec(),
        }
    }
}

/// Inhalt einer Journal-Datei.
#[derive(Debug, Clone, PartialEq)]
pub struct JournalContents {
    pub header: JournalHeader,
    pub entries: Vec<JournalEntry>,
    /// Am Ende stand ein unvollständiger oder beschädigter Rahmen (verworfen).
    pub torn: bool,
}

fn encode_frame<T: Serialize>(value: &T) -> crate::Result<Vec<u8>> {
    let payload = rmp_serde::to_vec_named(value)?;
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|l| *l <= MAX_FRAME)
        .ok_or_else(|| io::Error::other("Journal-Eintrag zu groß"))?;
    let mut frame = Vec::with_capacity(payload.len() + 8);
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&crc32fast::hash(&payload).to_le_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Fortlaufend beschriebenes Journal.
pub struct JournalWriter {
    file: BufWriter<File>,
    path: PathBuf,
}

impl JournalWriter {
    /// Legt ein neues Journal an (bzw. ersetzt ein vorhandenes atomar).
    pub fn create(path: &Path, header: &JournalHeader) -> crate::Result<Self> {
        Self::rewrite(path, header, &[])
    }

    /// Schreibt das Journal mit Kopf und den gegebenen Einträgen neu (atomar)
    /// und öffnet es zum Anhängen.
    pub fn rewrite(
        path: &Path,
        header: &JournalHeader,
        entries: &[JournalEntry],
    ) -> crate::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = crate::tmp_path(path);
        let result = (|| -> crate::Result<()> {
            let mut w = BufWriter::new(File::create(&tmp)?);
            w.write_all(MAGIC)?;
            w.write_all(&encode_frame(header)?)?;
            for e in entries {
                w.write_all(&encode_frame(e)?)?;
            }
            let f = w.into_inner().map_err(io::IntoInnerError::into_error)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result?;
        let file = OpenOptions::new().append(true).open(path)?;
        Ok(Self {
            file: BufWriter::new(file),
            path: path.to_path_buf(),
        })
    }

    /// Hängt einen Eintrag an und übergibt ihn dem Betriebssystem. Danach
    /// übersteht er ein hartes Beenden der App (nicht aber einen Stromausfall,
    /// dafür [`Self::sync`]).
    pub fn append(&mut self, entry: &JournalEntry) -> crate::Result<()> {
        self.file.write_all(&encode_frame(entry)?)?;
        self.file.flush()?;
        Ok(())
    }

    /// Schreibt bis auf den Datenträger durch.
    pub fn sync(&mut self) -> crate::Result<()> {
        self.file.flush()?;
        self.file.get_ref().sync_data()?;
        Ok(())
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Liest ein Journal. Ein abgerissener letzter Rahmen wird verworfen.
pub fn read(path: &Path) -> crate::Result<JournalContents> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    parse(&bytes)
}

fn next_frame(bytes: &[u8], pos: &mut usize) -> Option<Vec<u8>> {
    let head = bytes.get(*pos..*pos + 8)?;
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let crc = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return None;
    }
    let start = *pos + 8;
    let payload = bytes.get(start..start + len as usize)?;
    if crc32fast::hash(payload) != crc {
        return None;
    }
    *pos = start + len as usize;
    Some(payload.to_vec())
}

fn parse(bytes: &[u8]) -> crate::Result<JournalContents> {
    if bytes.get(..4) != Some(MAGIC.as_slice()) {
        return Err(FormatError::WrongFormat("kein Journal".into()));
    }
    let mut pos = 4;
    let head =
        next_frame(bytes, &mut pos).ok_or_else(|| FormatError::Missing("Journal-Kopf".into()))?;
    let header: JournalHeader =
        rmp_serde::from_slice(&head).map_err(|source| FormatError::Decode {
            file: "Journal-Kopf".into(),
            source,
        })?;
    let mut entries = Vec::new();
    let mut torn = false;
    while pos < bytes.len() {
        let Some(frame) = next_frame(bytes, &mut pos) else {
            torn = true;
            break;
        };
        match rmp_serde::from_slice::<JournalEntry>(&frame) {
            Ok(e) => entries.push(e),
            Err(_) => {
                torn = true;
                break;
            }
        }
    }
    Ok(JournalContents {
        header,
        entries,
        torn,
    })
}

#[derive(Debug, thiserror::Error)]
pub enum RecoverError {
    #[error("Notiz {0} konnte nicht geladen werden: {1}")]
    Load(PathBuf, FormatError),
    #[error("Die Notiz {0} wurde inzwischen anderweitig geändert")]
    FileChanged(PathBuf),
    #[error("Datei {0} konnte nicht geladen werden: {1}")]
    LoadOther(PathBuf, String),
}

/// Lädt die Grundlage für [`recover_with`] (z. B. eine PDF mit eingebetteter Notiz).
pub type Loader<'a> =
    &'a dyn Fn(&std::path::Path) -> std::result::Result<(Document, Option<SaveMarker>), String>;

/// Ergebnis der Wiederherstellung: gespeicherter Stand (mit allen Assets aus
/// dem Journal) und die noch fehlenden Änderungen in Reihenfolge.
#[derive(Debug)]
pub struct Recovery {
    pub doc: Document,
    /// Kennung der Datei, wie sie geladen wurde.
    pub marker: Option<SaveMarker>,
    pub pending: Vec<Transaction>,
}

/// Bereitet die Wiederherstellung vor (siehe Moduldokumentation).
pub fn recover(journal: &JournalContents) -> std::result::Result<Recovery, RecoverError> {
    let file = &journal.header.file;
    let loaded = crate::load_marked(file).map_err(|e| RecoverError::Load(file.clone(), e))?;
    replay(journal, loaded)
}

/// Wie [`recover`], aber die Datei lädt `load` (für andere Dateiarten als `.snote`).
pub fn recover_with(
    journal: &JournalContents,
    load: Loader<'_>,
) -> std::result::Result<Recovery, RecoverError> {
    let file = &journal.header.file;
    let loaded = load(file).map_err(|e| RecoverError::LoadOther(file.clone(), e))?;
    replay(journal, loaded)
}

fn replay(
    journal: &JournalContents,
    (mut doc, marker): (Document, Option<SaveMarker>),
) -> std::result::Result<Recovery, RecoverError> {
    let file = &journal.header.file;
    let skip = match &marker {
        Some(m) if m.session == journal.header.session => m.seq,
        m if m.as_ref() == journal.header.base.as_ref() => 0,
        _ => return Err(RecoverError::FileChanged(file.clone())),
    };
    let mut pending = Vec::new();
    for e in &journal.entries {
        match e {
            // Assets sind unabhängig von der Reihenfolge; doppelte werden zusammengelegt.
            JournalEntry::Asset {
                kind, name, data, ..
            } => {
                doc.add_asset(Asset::new(*kind, name.clone(), data.clone()));
            }
            JournalEntry::Tx { seq, tx } if *seq > skip => pending.push(tx.clone()),
            JournalEntry::Tx { .. } => {}
        }
    }
    Ok(Recovery {
        doc,
        marker,
        pending,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::document::Item;
    use ink_core::history::{Change, History};
    use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn add_stroke(doc: &Document, x: f32) -> Transaction {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(x, 1.0, 0.5), 0.0);
        s.push(StrokePoint::new(x + 5.0, 3.0, 0.5), 0.0);
        let p = &doc.pages[0];
        Transaction::new(vec![Change::InsertItems {
            page: p.id,
            layer: p.layers[0].id,
            at: p.layers[0].items.len(),
            items: vec![Item::Stroke(s)],
        }])
    }

    fn header(
        file: &Path,
        session: &str,
        base: Option<SaveMarker>,
        doc: &Document,
    ) -> JournalHeader {
        JournalHeader {
            session: session.into(),
            doc_id: doc.id,
            file: file.to_path_buf(),
            title: doc.title.clone(),
            base,
        }
    }

    fn replay(r: Recovery) -> Document {
        let mut doc = r.doc;
        let mut h = History::default();
        for tx in r.pending {
            h.execute(&mut doc, tx).unwrap();
        }
        doc
    }

    /// Simuliert eine Sitzung: Datei anlegen, Änderungen ins Journal, zwischendurch
    /// speichern, dann „Absturz“ (Journal bleibt liegen).
    #[test]
    fn recovers_changes_after_last_save() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Notiz.snote");
        let jpath = dir.path().join("s1-1.journal");
        let mut doc = Document::new("Notiz");
        crate::save(&doc, &file).unwrap();

        let mut h = History::default();
        let mut w = JournalWriter::create(&jpath, &header(&file, "s1", None, &doc)).unwrap();
        let mut seq = 0;
        let mut step = |doc: &mut Document, w: &mut JournalWriter, x: f32| {
            let tx = add_stroke(doc, x);
            h.execute(doc, tx).unwrap();
            for tx in h.take_applied() {
                seq += 1;
                w.append(&JournalEntry::Tx { seq, tx }).unwrap();
            }
            seq
        };
        step(&mut doc, &mut w, 1.0);
        let saved_at = step(&mut doc, &mut w, 2.0);
        // Autosave (Datei enthält Einträge 1–2); Journal wird noch nicht gekürzt.
        let marker = SaveMarker {
            session: "s1".into(),
            seq: saved_at,
        };
        crate::save_marked(&doc, &file, Some(&marker)).unwrap();
        step(&mut doc, &mut w, 3.0);
        step(&mut doc, &mut w, 4.0);
        drop(w);

        let j = read(&jpath).unwrap();
        assert!(!j.torn);
        assert_eq!(j.entries.len(), 4);
        let r = recover(&j).unwrap();
        assert_eq!(r.pending.len(), 2, "nur die Änderungen nach dem Speichern");
        assert_eq!(replay(r), doc);
    }

    #[test]
    fn torn_last_frame_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.snote");
        let jpath = dir.path().join("a.journal");
        let mut doc = Document::new("a");
        crate::save(&doc, &file).unwrap();
        let mut w = JournalWriter::create(&jpath, &header(&file, "s", None, &doc)).unwrap();
        let tx = add_stroke(&doc, 1.0);
        tx.apply(&mut doc).unwrap();
        w.append(&JournalEntry::Tx { seq: 1, tx }).unwrap();
        let after_first = doc.clone();
        let tx = add_stroke(&doc, 2.0);
        w.append(&JournalEntry::Tx { seq: 2, tx }).unwrap();
        drop(w);
        // Letzten Rahmen abschneiden (Absturz während des Schreibens).
        let bytes = std::fs::read(&jpath).unwrap();
        std::fs::write(&jpath, &bytes[..bytes.len() - 7]).unwrap();
        let j = read(&jpath).unwrap();
        assert!(j.torn);
        assert_eq!(j.entries.len(), 1);
        assert_eq!(replay(recover(&j).unwrap()), after_first);
        // Beschädigter (nicht abgeschnittener) Rahmen: Prüfsumme greift.
        let mut bad = bytes.clone();
        let n = bad.len();
        bad[n - 3] ^= 0xFF;
        std::fs::write(&jpath, &bad).unwrap();
        let j = read(&jpath).unwrap();
        assert!(j.torn);
        assert_eq!(j.entries.len(), 1);
    }

    #[test]
    fn rewrite_keeps_only_unsaved_entries_and_assets_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("b.snote");
        let jpath = dir.path().join("b.journal");
        let mut doc = Document::new("b");
        crate::save(&doc, &file).unwrap();
        let asset = Asset::new(AssetKind::Pdf, "x.pdf", b"%PDF-1.7 x".to_vec());
        let entries = vec![
            JournalEntry::asset(1, &asset),
            JournalEntry::Tx {
                seq: 2,
                tx: add_stroke(&doc, 1.0),
            },
        ];
        for e in &entries {
            if let JournalEntry::Tx { tx, .. } = e {
                tx.apply(&mut doc).unwrap();
            }
        }
        doc.add_asset(asset);
        // Nach einem Speichern mit Stand 1 bleiben Eintrag 2 (und das Asset).
        let marker = SaveMarker {
            session: "s".into(),
            seq: 1,
        };
        let mut saved = Document::new("b");
        saved.id = doc.id;
        saved.pages = vec![doc.pages[0].clone()];
        saved.pages[0].layers[0].items.clear();
        crate::save_marked(&saved, &file, Some(&marker)).unwrap();
        let h = header(&file, "s", Some(marker), &doc);
        JournalWriter::rewrite(&jpath, &h, &entries).unwrap();
        let j = read(&jpath).unwrap();
        assert_eq!(j.header, h);
        let r = recover(&j).unwrap();
        assert_eq!(r.pending.len(), 1);
        let got = replay(r);
        assert_eq!(got.pages, doc.pages);
        assert_eq!(got.assets.len(), 1);
    }

    #[test]
    fn foreign_changes_block_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("c.snote");
        let jpath = dir.path().join("c.journal");
        let doc = Document::new("c");
        crate::save(&doc, &file).unwrap();
        let mut w = JournalWriter::create(&jpath, &header(&file, "s", None, &doc)).unwrap();
        w.append(&JournalEntry::Tx {
            seq: 1,
            tx: add_stroke(&doc, 1.0),
        })
        .unwrap();
        drop(w);
        // Eine andere Sitzung hat die Datei inzwischen gespeichert.
        let other = SaveMarker {
            session: "andere".into(),
            seq: 9,
        };
        crate::save_marked(&doc, &file, Some(&other)).unwrap();
        let j = read(&jpath).unwrap();
        assert!(matches!(recover(&j), Err(RecoverError::FileChanged(_))));
        assert!(matches!(read(&file), Err(FormatError::WrongFormat(_))));
    }
}

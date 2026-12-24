//! Dateien am Ursprungsort lesen und schreiben: Schreibapp-Notizen (`.snote`)
//! und PDFs (Notizen sichtbar in der PDF, Strichdaten eingebettet).
//!
//! Geschrieben wird immer atomar: erst eine Temp-Datei im selben Ordner,
//! dann umbenennen. Fehler werden nach Ursache unterschieden, damit die
//! Oberfläche passend reagieren kann (Speichern unter, später erneut, …).

use ink_core::Document;
use ink_format::SaveMarker;
use ink_pdf::Outside;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Art der Datei, nach Endung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileKind {
    Note,
    Pdf,
}

pub(crate) fn kind_of(path: &Path) -> FileKind {
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("pdf") => FileKind::Pdf,
        _ => FileKind::Note,
    }
}

/// Größe und Änderungszeit einer Datei: erkennt Änderungen durch andere Programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Stamp {
    pub len: u64,
    /// Millisekunden seit 1970 (0, wenn unbekannt).
    pub modified_ms: u64,
}

impl Stamp {
    /// Passt zu keiner Datei: Vor dem Überschreiben wird immer gefragt.
    pub(crate) const NEVER: Self = Self {
        len: u64::MAX,
        modified_ms: 0,
    };
}

pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    let modified_ms = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    Some(Stamp {
        len: m.len(),
        modified_ms,
    })
}

/// Warum Speichern nicht geklappt hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SaveError {
    /// Die Datei wurde seit dem Öffnen von einem anderen Programm geändert.
    Conflict,
    /// Datei oder Ordner gibt es nicht mehr (verschoben oder gelöscht).
    Missing,
    /// Ordner oder Datei schreibgeschützt bzw. keine Rechte.
    ReadOnly(String),
    /// Die Datei ist in einem anderen Programm geöffnet und gesperrt.
    Locked(String),
    Other(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Conflict => write!(
                f,
                "Die Datei wurde inzwischen von einem anderen Programm geändert"
            ),
            Self::Missing => write!(
                f,
                "Die Datei oder ihr Ordner existiert nicht mehr (verschoben oder gelöscht)"
            ),
            Self::ReadOnly(e) => write!(f, "Keine Schreibrechte ({e})"),
            Self::Locked(e) => write!(f, "Die Datei ist in einem anderen Programm geöffnet ({e})"),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

/// Windows: ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION.
fn is_sharing_violation(e: &std::io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33))
}

/// Fehler beim Anlegen der Temp-Datei (= Zugriff auf den Ordner).
fn folder_error(e: &std::io::Error) -> SaveError {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::NotFound => SaveError::Missing,
        K::PermissionDenied | K::ReadOnlyFilesystem => SaveError::ReadOnly(e.to_string()),
        _ if is_sharing_violation(e) => SaveError::Locked(e.to_string()),
        _ => SaveError::Other(e.to_string()),
    }
}

/// Fehler beim Ersetzen der Zieldatei (der Ordner ist beschreibbar).
fn replace_error(target: &Path, e: &std::io::Error) -> SaveError {
    use std::io::ErrorKind as K;
    let readonly_file = std::fs::metadata(target).is_ok_and(|m| m.permissions().readonly());
    match e.kind() {
        _ if readonly_file => SaveError::ReadOnly(e.to_string()),
        _ if is_sharing_violation(e) => SaveError::Locked(e.to_string()),
        // Windows meldet eine gesperrte Zieldatei beim Umbenennen als „Zugriff verweigert“.
        K::PermissionDenied => SaveError::Locked(e.to_string()),
        K::NotFound => SaveError::Missing,
        _ => SaveError::Other(e.to_string()),
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".schreibapp-tmp");
    PathBuf::from(s)
}

/// Schreibt `bytes` atomar nach `path` (Temp-Datei im selben Ordner, dann umbenennen).
///
/// Ist `path` eine Verknüpfung (Symlink), wird die Datei dahinter ersetzt. Sonst
/// träte eine zweite Datei an die Stelle der Verknüpfung und das Ziel bliebe alt.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    let target = std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_type().is_symlink())
        .then(|| std::fs::canonicalize(path).ok())
        .flatten();
    let path = target.as_deref().unwrap_or(path);
    let tmp = tmp_path(path);
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(folder_error(&e));
    }
    if let Err(e) = crate::filelock::while_released(path, || std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(replace_error(path, &e));
    }
    Ok(())
}

/// Hebt die unbeschriebene Fassung einer fremden PDF in `dir` auf. Gleicher
/// Inhalt liegt dort nur einmal; gleichnamige PDFs aus verschiedenen Ordnern
/// überschreiben sich nicht.
fn keep_original(pdf: &Path, dir: &Path) -> Result<(), SaveError> {
    let bytes = std::fs::read(pdf).map_err(|e| folder_error(&e))?;
    std::fs::create_dir_all(dir).map_err(|e| folder_error(&e))?;
    let stem = pdf
        .file_stem()
        .map_or_else(|| "Dokument".into(), |s| s.to_string_lossy().into_owned());
    let mut target = dir.join(format!("{stem}.pdf"));
    let mut n = 2;
    while let Some(known) = stamp(&target) {
        if known.len == bytes.len() as u64 && std::fs::read(&target).is_ok_and(|b| b == bytes) {
            return Ok(());
        }
        target = dir.join(format!("{stem} ({n}).pdf"));
        n += 1;
    }
    // Atomar: Eine halbe Kopie (voller Datenträger) gälte sonst für immer als Original.
    write_atomic(&target, &bytes)
}

/// Ein Speicherauftrag.
#[derive(Debug)]
pub(crate) struct SaveJob {
    pub doc: Document,
    pub file: PathBuf,
    pub seq: u64,
    pub backup_dir: Option<PathBuf>,
    /// Stand der Datei beim Öffnen bzw. letzten Speichern; weicht die Datei
    /// davon ab, wird nicht geschrieben ([`SaveError::Conflict`]).
    pub expect: Option<Stamp>,
    /// Vor dem Überschreiben die unbeschriebene PDF in diesen Ordner legen
    /// (nur PDF). Neben der Datei selbst entsteht nie eine zweite Fassung.
    pub originals_dir: Option<PathBuf>,
}

/// Ergebnis von [`load`].
pub(crate) struct Loaded {
    pub doc: Document,
    pub marker: Option<SaveMarker>,
    /// Bei PDFs: Die Datei enthielt schon Schreibapp-Notizen (bei Notizen immer wahr).
    pub embedded: bool,
    /// Bei PDFs: Die Notizen wurden von einem anderen Programm „eingebrannt“
    /// (PDF komplett neu geschrieben) und sind nicht mehr als Striche bearbeitbar.
    pub notes_lost: bool,
    /// Bei PDFs mit Notizen: Was andere Programme seitdem geändert haben.
    pub outside: Outside,
}

/// Lädt eine Notiz oder PDF.
pub(crate) fn load(path: &Path, engine: Option<&ink_pdf::Engine>) -> Result<Loaded, String> {
    load_as(path, engine, false)
}

/// Lädt eine geänderte Datei neu (`before`: ihr voriger Stand). Anders als
/// [`load`] nie den Stand vor einer fremden Änderung: Lässt sie sich nicht mit
/// den Strichen zusammenführen, zählt die Datei, wie andere Programme sie zeigen.
pub(crate) fn load_changed(path: &Path, before: Option<Stamp>) -> Result<Loaded, String> {
    let loaded = load(path, None)?;
    let stale = match loaded.outside {
        Outside::Hidden => true,
        Outside::Unknown => before.map(|s| s.len) != stamp(path).map(|s| s.len),
        Outside::Unchanged | Outside::Merged => false,
    };
    if stale {
        load_as(path, None, true)
    } else {
        Ok(loaded)
    }
}

/// `plain`: eine in die PDF eingebettete Notiz nicht beachten.
fn load_as(path: &Path, engine: Option<&ink_pdf::Engine>, plain: bool) -> Result<Loaded, String> {
    match kind_of(path) {
        FileKind::Note => ink_format::load_marked(path)
            .map(|(doc, marker)| Loaded {
                doc,
                marker,
                embedded: true,
                notes_lost: false,
                outside: Outside::Unchanged,
            })
            .map_err(|e| e.to_string()),
        FileKind::Pdf => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let title = path
                .file_stem()
                .map_or_else(|| "PDF".into(), |s| s.to_string_lossy().into_owned());
            let name = path.file_name().map_or_else(
                || "Dokument.pdf".into(),
                |s| s.to_string_lossy().into_owned(),
            );
            let owned;
            let engine = match engine {
                Some(e) => e,
                None => {
                    owned = ink_pdf::Engine::new().map_err(|e| e.to_string())?;
                    &owned
                }
            };
            let l = if plain {
                engine.load_pdf_plain(bytes, &title, &name)
            } else {
                engine.load_pdf_document(bytes, &title, &name)
            }
            .map_err(|e| e.to_string())?;
            Ok(Loaded {
                doc: l.doc,
                marker: l.marker,
                embedded: l.embedded,
                notes_lost: l.notes_lost,
                outside: l.outside,
            })
        }
    }
}

/// Schreibt das Dokument im Format, das die Endung von `job.file` verlangt.
/// `engine` wird für PDFs bei Bedarf angelegt. Liefert den neuen Dateistand.
/// `own` ist der Stand, den die App selbst zuletzt geschrieben hat (kein Konflikt).
pub(crate) fn write(
    job: &SaveJob,
    marker: Option<&SaveMarker>,
    own: Option<Stamp>,
    engine: &mut Option<ink_pdf::Engine>,
) -> Result<Stamp, SaveError> {
    let file = &job.file;
    if let Some(expected) = job.expect {
        match stamp(file) {
            None => return Err(SaveError::Missing),
            Some(now) if now != expected && Some(now) != own => return Err(SaveError::Conflict),
            Some(_) => {}
        }
    }
    match file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() && !dir.is_dir() => {
            return Err(SaveError::Missing);
        }
        _ => {}
    }
    let bytes = match kind_of(file) {
        FileKind::Note => {
            ink_format::to_bytes(&job.doc, marker).map_err(|e| SaveError::Other(e.to_string()))?
        }
        FileKind::Pdf => {
            if engine.is_none() {
                *engine =
                    Some(ink_pdf::Engine::new().map_err(|e| SaveError::Other(e.to_string()))?);
            }
            let Some(e) = engine.as_mut() else {
                return Err(SaveError::Other("PDF-Bibliothek nicht verfügbar".into()));
            };
            e.pdf_with_notes(&job.doc, marker)
                .map_err(|e| SaveError::Other(e.to_string()))?
        }
    };
    if let Some(dir) = &job.originals_dir
        && kind_of(file) == FileKind::Pdf
        && file.is_file()
        && let Err(e) = keep_original(file, dir)
    {
        // Kein Grund, nicht zu speichern: Das Original steckt auch in der PDF selbst.
        tracing::warn!(?file, "Original nicht aufgehoben: {e}");
    }
    write_atomic(file, &bytes)?;
    stamp(file).ok_or(SaveError::Missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::document::Item;
    use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn with_stroke(mut doc: Document) -> Document {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(100.0, 400.0, 0.5), 0.0);
        s.push(StrokePoint::new(300.0, 400.0, 0.5), 1.0);
        doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
        doc
    }

    fn job(
        doc: &Document,
        file: &Path,
        expect: Option<Stamp>,
        originals: Option<&Path>,
    ) -> SaveJob {
        SaveJob {
            doc: doc.clone(),
            file: file.to_path_buf(),
            seq: 1,
            backup_dir: None,
            expect,
            originals_dir: originals.map(Path::to_path_buf),
        }
    }

    /// Ordner mit Umlauten, Leerzeichen und insgesamt mehr als 260 Zeichen
    /// (wie tief verschachtelte OneDrive-Ordner).
    fn deep_dir(base: &Path) -> PathBuf {
        let mut d = base
            .join("OneDrive - Uni")
            .join("7. Semester Übungen ä ö ü ß");
        while d.as_os_str().len() < 280 {
            d = d.join("Signale und Systeme – Lösungen");
        }
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn saves_back_to_origin_with_umlauts_and_long_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = deep_dir(tmp.path());
        let file = dir.join("Blatt 3 – Größen.snote");
        let doc = with_stroke(Document::new("Blatt 3"));
        let mut engine = None;
        let first = write(&job(&doc, &file, None, None), None, None, &mut engine).unwrap();
        // Zweites Speichern mit dem gemerkten Stand: kein Konflikt, gleiche Datei.
        let second = write(
            &job(&doc, &file, Some(first), None),
            None,
            None,
            &mut engine,
        );
        assert!(second.is_ok(), "{second:?}");
        assert_eq!(
            files_in(&dir)
                .iter()
                .filter(|n| n.ends_with(".snote"))
                .count(),
            1
        );
        assert!(
            !files_in(&dir).iter().any(|n| n.contains("tmp")),
            "keine Temp-Reste"
        );
        let back = load(&file, None).unwrap().doc;
        assert_eq!(back.pages[0].item_count(), 1);
    }

    #[test]
    fn pdf_with_notes_saves_in_place_and_reloads_editable() {
        let Ok(engine) = ink_pdf::Engine::new() else {
            eprintln!("übersprungen: pdfium fehlt");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let dir = deep_dir(tmp.path());
        let file = dir.join("Übung 5 Fourier.pdf");
        let original = ink_pdf::sample_pdf(&["Aufgabe 1", "Aufgabe 2"], false).unwrap();
        std::fs::write(&file, &original).unwrap();

        let Loaded { doc, embedded, .. } = load(&file, Some(&engine)).unwrap();
        assert!(!embedded);
        let doc = with_stroke(doc);
        let mut engine = Some(engine);
        let opened = stamp(&file);
        let originals = tmp.path().join("Notizen/.schreibapp/originale");
        let keep = Some(originals.as_path());
        let s1 = write(&job(&doc, &file, opened, keep), None, None, &mut engine).unwrap();

        // Das Original liegt im App-Ordner, die Datei selbst enthält jetzt die Notizen.
        let copy = originals.join("Übung 5 Fourier.pdf");
        assert_eq!(std::fs::read(&copy).unwrap(), original);
        assert_ne!(std::fs::read(&file).unwrap(), original);
        let Loaded {
            doc: back,
            embedded,
            ..
        } = load(&file, engine.as_ref()).unwrap();
        assert!(embedded);
        assert_eq!(back.pages.len(), 2);
        assert_eq!(back.pages[0].item_count(), 1, "Striche bleiben bearbeitbar");

        // Weiteres Speichern: Kopie bleibt das echte Original.
        write(&job(&back, &file, Some(s1), None), None, None, &mut engine).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), original);
        assert_eq!(
            files_in(&dir),
            vec!["Übung 5 Fourier.pdf".to_owned()],
            "im Ordner gibt es nur die eine Datei"
        );
    }

    #[test]
    fn reloading_a_changed_pdf_never_shows_an_older_state_than_the_file() {
        let Ok(engine) = ink_pdf::Engine::new() else {
            eprintln!("übersprungen: pdfium fehlt");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Skript.pdf");
        let original = ink_pdf::sample_pdf(&["Eins", "Zwei"], false).unwrap();
        std::fs::write(&file, &original).unwrap();
        let mut doc = with_stroke(load(&file, Some(&engine)).unwrap().doc);
        // Seiten umsortiert: Die Datei wird neu zusammengesetzt, fremde
        // Änderungen lassen sich dann nicht mit den Strichen zusammenführen.
        doc.pages.swap(0, 1);
        let mut engine = Some(engine);
        let saved = write(&job(&doc, &file, None, None), None, None, &mut engine).unwrap();
        let own = load_changed(&file, Some(saved)).unwrap();
        assert!(own.embedded, "unverändert: Striche bleiben bearbeitbar");

        let mut bytes = std::fs::read(&file).unwrap();
        bytes.extend_from_slice(b"\nstartxref\n0\n%%EOF\n");
        std::fs::write(&file, &bytes).unwrap();
        let first = load(&file, None).unwrap();
        assert!(first.embedded, "beim Öffnen zuerst die bearbeitbare Notiz");
        let changed = load_changed(&file, Some(saved)).unwrap();
        assert!(!changed.embedded, "neu laden zeigt die Datei selbst");
        assert_eq!(changed.doc.pages.len(), 2);
    }

    #[test]
    fn originals_of_equally_named_pdfs_are_kept_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let keep = tmp.path().join("originale");
        for (dir, content) in [("a", "eins"), ("b", "zwei"), ("a", "eins")] {
            let d = tmp.path().join(dir);
            std::fs::create_dir_all(&d).unwrap();
            let pdf = d.join("Blatt 1.pdf");
            std::fs::write(&pdf, content).unwrap();
            keep_original(&pdf, &keep).unwrap();
        }
        assert_eq!(files_in(&keep), vec!["Blatt 1 (2).pdf", "Blatt 1.pdf"]);
        assert_eq!(std::fs::read(keep.join("Blatt 1.pdf")).unwrap(), b"eins");
    }

    #[test]
    fn save_as_pdf_from_note_and_back() {
        if ink_pdf::Engine::new().is_err() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let doc = with_stroke(Document::new("Notiz"));
        let pdf = tmp.path().join("Export für Prof.pdf");
        let mut engine = None;
        let originals = tmp.path().join("originale");
        write(
            &job(&doc, &pdf, None, Some(&originals)),
            None,
            None,
            &mut engine,
        )
        .unwrap();
        assert!(!originals.exists(), "neue Datei braucht keine Kopie");
        let Loaded {
            doc: back,
            embedded,
            ..
        } = load(&pdf, engine.as_ref()).unwrap();
        assert!(embedded);
        assert_eq!(back.pages[0].item_count(), 1);
    }

    #[test]
    fn external_change_is_a_conflict_and_nothing_is_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Notiz.snote");
        let doc = Document::new("Notiz");
        let mut engine = None;
        let s = write(&job(&doc, &file, None, None), None, None, &mut engine).unwrap();
        std::fs::write(&file, b"von OneDrive geaendert").unwrap();
        let r = write(&job(&doc, &file, Some(s), None), None, None, &mut engine);
        assert_eq!(r, Err(SaveError::Conflict));
        assert_eq!(std::fs::read(&file).unwrap(), b"von OneDrive geaendert");
        // Der eigene, gerade geschriebene Stand ist kein Konflikt.
        let now = stamp(&file);
        assert!(write(&job(&doc, &file, Some(s), None), None, now, &mut engine).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_changes_the_file_behind_it() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("echt.snote");
        let link = tmp.path().join("verknüpft.snote");
        std::fs::write(&real, b"alt").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"neu").unwrap();
        assert_eq!(std::fs::read(&real).unwrap(), b"neu");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    }

    #[test]
    fn moved_or_deleted_file_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("weg.snote");
        let doc = Document::new("weg");
        let mut engine = None;
        let s = write(&job(&doc, &file, None, None), None, None, &mut engine).unwrap();
        std::fs::remove_file(&file).unwrap();
        let r = write(&job(&doc, &file, Some(s), None), None, None, &mut engine);
        assert_eq!(r, Err(SaveError::Missing));
        let gone = tmp.path().join("Ordner weg").join("x.snote");
        let r = write(&job(&doc, &gone, None, None), None, None, &mut engine);
        assert_eq!(r, Err(SaveError::Missing));
    }

    #[test]
    fn read_only_target_is_reported_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("schreibgeschützt.snote");
        let doc = Document::new("x");
        let mut engine = None;
        let s = write(&job(&doc, &file, None, None), None, None, &mut engine).unwrap();
        let before = std::fs::read(&file).unwrap();
        let mut perm = std::fs::metadata(&file).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&file, perm).unwrap();
        let r = write(
            &job(&with_stroke(doc), &file, Some(s), None),
            None,
            None,
            &mut engine,
        );
        let mut perm = std::fs::metadata(&file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&file, perm).unwrap();
        if r.is_ok() {
            // Unter Linux als root greift der Schreibschutz nicht.
            eprintln!("übersprungen: Schreibschutz wirkt hier nicht");
            return;
        }
        assert!(matches!(r, Err(SaveError::ReadOnly(_))), "{r:?}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[cfg(unix)]
    #[test]
    fn read_only_folder_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("nur lesen");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let file = dir.join("neu.snote");
        let mut engine = None;
        let r = write(
            &job(&Document::new("x"), &file, None, None),
            None,
            None,
            &mut engine,
        );
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        if r.is_ok() {
            eprintln!("übersprungen: als root wirken Ordnerrechte nicht");
            return;
        }
        assert!(matches!(r, Err(SaveError::ReadOnly(_))), "{r:?}");
    }

    #[test]
    fn error_kinds_are_classified() {
        use std::io::{Error, ErrorKind};
        assert!(matches!(
            folder_error(&Error::from(ErrorKind::PermissionDenied)),
            SaveError::ReadOnly(_)
        ));
        assert_eq!(
            folder_error(&Error::from(ErrorKind::NotFound)),
            SaveError::Missing
        );
        // Zielordner beschreibbar, Ersetzen verweigert: Datei ist gesperrt.
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("offen in Acrobat.pdf");
        std::fs::write(&f, b"x").unwrap();
        assert!(matches!(
            replace_error(&f, &Error::from(ErrorKind::PermissionDenied)),
            SaveError::Locked(_)
        ));
        #[cfg(windows)]
        assert!(matches!(
            replace_error(&f, &Error::from_raw_os_error(32)),
            SaveError::Locked(_)
        ));
    }
}

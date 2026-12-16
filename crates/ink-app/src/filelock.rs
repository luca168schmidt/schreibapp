//! Dateisperren für geöffnete Dokumente.
//!
//! Solange ein Dokument in einem Tab offen ist, hält die App einen Lese-Handle
//! darauf. Unter Windows wird er mit dem Share-Modus „nur Lesen“ geöffnet:
//! Andere Programme können die Datei dann lesen (Edge zeigt die PDF an), aber
//! nicht hineinschreiben. Die Sperre hängt am Handle, nicht an einer Sperrdatei –
//! endet der Prozess (auch durch einen Absturz), gibt Windows sie sofort frei.
//!
//! Für das eigene atomare Speichern (Temp-Datei, dann Umbenennen) und für
//! Umbenennen/Verschieben in der Bibliothek wird die Sperre kurz gelöst.
//! Unter Linux/macOS gibt es keine Share-Modi; dort wird nur Buch geführt.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Held {
    path: PathBuf,
    key: String,
    file: Option<File>,
}

static LOCKS: Mutex<Vec<Held>> = Mutex::new(Vec::new());

fn locks() -> std::sync::MutexGuard<'static, Vec<Held>> {
    LOCKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Warum eine Datei nicht gesperrt werden konnte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LockError {
    /// Ein anderes Programm hat die Datei zum Schreiben geöffnet.
    InUse(String),
    Other(String),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse(e) => write!(f, "in einem anderen Programm geöffnet ({e})"),
            Self::Other(e) => write!(f, "{e}"),
        }
    }
}

/// Vergleichsschlüssel für Pfade: aufgelöst (Kurzpfade, `..`, Verknüpfungen),
/// unter Windows ohne `\\?\`-Präfix und ohne Groß-/Kleinschreibung.
pub(crate) fn path_key(p: &Path) -> String {
    let resolved = std::fs::canonicalize(p)
        .or_else(|_| std::path::absolute(p))
        .unwrap_or_else(|_| p.to_path_buf());
    let s = resolved.to_string_lossy().into_owned();
    if cfg!(windows) {
        let s = s.strip_prefix(r"\\?\UNC\").map_or_else(
            || s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned(),
            |rest| format!(r"\\{rest}"),
        );
        s.to_lowercase()
    } else {
        s
    }
}

#[cfg(windows)]
fn open_shared_read(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

#[cfg(not(windows))]
fn open_shared_read(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

fn classify(e: &std::io::Error) -> LockError {
    // Windows: ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION.
    if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
        LockError::InUse(e.to_string())
    } else {
        LockError::Other(e.to_string())
    }
}

/// Sperrt `path` für andere Schreiber. Mehrfaches Sperren derselben Datei ist harmlos.
pub(crate) fn acquire(path: &Path) -> Result<(), LockError> {
    let key = path_key(path);
    let mut all = locks();
    if let Some(h) = all.iter_mut().find(|h| h.key == key) {
        if h.file.is_none() {
            h.file = Some(open_shared_read(path).map_err(|e| classify(&e))?);
        }
        return Ok(());
    }
    let file = open_shared_read(path).map_err(|e| classify(&e))?;
    all.push(Held {
        path: path.to_path_buf(),
        key,
        file: Some(file),
    });
    Ok(())
}

/// Gibt die Sperre sofort frei (Tab geschlossen).
pub(crate) fn release(path: &Path) {
    let key = path_key(path);
    locks().retain(|h| h.key != key && h.path != path);
}

/// Hält die App gerade eine Sperre auf `path`?
#[cfg(test)]
pub(crate) fn is_locked(path: &Path) -> bool {
    let key = path_key(path);
    locks().iter().any(|h| h.key == key && h.file.is_some())
}

/// Führt `f` aus, während die eigene Sperre auf `path` gelöst ist (atomares
/// Ersetzen der Datei), und sperrt danach wieder.
pub(crate) fn while_released<T>(path: &Path, f: impl FnOnce() -> T) -> T {
    let key = path_key(path);
    let mut all = locks();
    let held = all.iter_mut().find(|h| h.key == key);
    let was_held = held.is_some_and(|h| h.file.take().is_some());
    let out = f();
    if was_held && let Some(h) = all.iter_mut().find(|h| h.key == key) {
        match open_shared_read(&h.path) {
            Ok(file) => h.file = Some(file),
            Err(e) => tracing::warn!(path = ?h.path, "Sperre nicht erneuert: {e}"),
        }
    }
    out
}

/// Umbenennen/Verschieben von `old` (Datei oder Ordner) nach dem Ergebnis von `op`:
/// Sperren darunter werden gelöst, `op` läuft, danach wird am neuen Ort
/// (bzw. bei Fehler am alten) wieder gesperrt.
pub(crate) fn relocate(
    old: &Path,
    op: impl FnOnce() -> std::io::Result<PathBuf>,
) -> std::io::Result<PathBuf> {
    let mut all = locks();
    let mut moved: Vec<usize> = Vec::new();
    for (i, h) in all.iter_mut().enumerate() {
        if h.path.starts_with(old) {
            h.file = None;
            moved.push(i);
        }
    }
    let result = op();
    for i in moved {
        let Some(h) = all.get_mut(i) else { continue };
        if let Ok(new) = &result
            && let Ok(rel) = h.path.strip_prefix(old)
        {
            h.path = if rel.as_os_str().is_empty() {
                new.clone()
            } else {
                new.join(rel)
            };
            h.key = path_key(&h.path);
        }
        match open_shared_read(&h.path) {
            Ok(f) => h.file = Some(f),
            Err(e) => tracing::warn!(path = ?h.path, "Sperre nicht erneuert: {e}"),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_file_has_same_key_in_different_spellings() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Übung ä");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("Blatt 1.snote");
        std::fs::write(&file, b"x").unwrap();
        let other = dir.join("sub").join("..").join("Blatt 1.snote");
        assert_eq!(path_key(&file), path_key(&other));
        if cfg!(windows) {
            let upper = PathBuf::from(file.to_string_lossy().to_uppercase());
            assert_eq!(path_key(&file), path_key(&upper));
        }
        assert_ne!(path_key(&file), path_key(&dir.join("Blatt 2.snote")));
    }

    #[test]
    fn lock_is_released_and_moves_with_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a ö.snote");
        std::fs::write(&a, b"x").unwrap();
        acquire(&a).unwrap();
        acquire(&a).unwrap();
        assert!(is_locked(&a));
        // Eigenes atomares Ersetzen klappt trotz Sperre.
        let t = tmp.path().join("t");
        std::fs::write(&t, b"neu").unwrap();
        let r = while_released(&a, || std::fs::rename(&t, &a));
        assert!(r.is_ok(), "{r:?}");
        assert!(is_locked(&a));
        // Umbenennen in der Bibliothek nimmt die Sperre mit.
        let b = tmp.path().join("b.snote");
        let moved = relocate(&a, || std::fs::rename(&a, &b).map(|()| b.clone())).unwrap();
        assert_eq!(moved, b);
        assert!(is_locked(&b) && !is_locked(&a));
        release(&b);
        assert!(!is_locked(&b));
        // Nach dem Freigeben lässt sich die Datei löschen.
        std::fs::remove_file(&b).unwrap();
    }

    /// Andere Programme dürfen lesen, aber nicht schreiben; eine fremde
    /// Schreibsperre wird erkannt.
    #[cfg(windows)]
    #[test]
    fn other_programs_may_read_but_not_write() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("gesperrt.pdf");
        std::fs::write(&f, b"%PDF").unwrap();
        acquire(&f).unwrap();
        assert!(std::fs::read(&f).is_ok(), "Lesen erlaubt");
        let w = std::fs::OpenOptions::new().write(true).open(&f);
        assert!(w.is_err(), "Schreiben gesperrt");
        release(&f);
        assert!(std::fs::OpenOptions::new().write(true).open(&f).is_ok());

        // Fremdes Programm hält die Datei zum Schreiben offen.
        let g = tmp.path().join("fremd.pdf");
        std::fs::write(&g, b"%PDF").unwrap();
        let other = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0x1 | 0x2)
            .open(&g)
            .unwrap();
        assert!(matches!(acquire(&g), Err(LockError::InUse(_))));
        drop(other);
        assert!(acquire(&g).is_ok());
        release(&g);
    }
}

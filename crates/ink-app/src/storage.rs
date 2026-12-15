//! Speichern im Hintergrund: Absturz-Journal, Autosave und Backups.
//!
//! Ein eigener Thread übernimmt alle Schreibzugriffe in fester Reihenfolge:
//! Journal-Einträge anhängen, Notizen speichern (vorher ggf. ein Backup) und
//! danach das Journal auf die noch nicht gespeicherten Einträge kürzen.
//! Die Oberfläche wartet nie auf die Festplatte.
//!
//! Jede App-Sitzung hat eine Kennung und hält eine gesperrte Datei
//! `<sitzung>.lock` im Wiederherstellungsordner. Journale von Sitzungen,
//! deren Sperre frei ist, stammen von einem Absturz und werden beim Start
//! wiederhergestellt; Journale einer noch laufenden zweiten App bleiben unberührt.

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use ink_core::Document;
use ink_format::SaveMarker;
use ink_format::journal::{self, JournalContents, JournalEntry, JournalHeader, JournalWriter};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Höchstens so viele Backups je Notiz.
pub(crate) const BACKUPS_KEEP: usize = 10;
/// Neues Backup frühestens nach dieser Zeit (je Notiz und Sitzung).
pub(crate) const BACKUP_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Spätestens nach dieser Zeit wird das Journal auf den Datenträger durchgeschrieben.
const SYNC_INTERVAL: Duration = Duration::from_secs(1);

enum Cmd {
    Open {
        key: u64,
        header: JournalHeader,
    },
    Append {
        key: u64,
        entry: JournalEntry,
    },
    Save {
        key: u64,
        doc: Box<Document>,
        file: PathBuf,
        seq: u64,
        backup_dir: Option<PathBuf>,
        reply: Option<Sender<Result<(), String>>>,
    },
    Retarget {
        key: u64,
        file: PathBuf,
        title: String,
    },
    Close {
        key: u64,
    },
    Discard {
        path: PathBuf,
    },
}

/// Rückmeldung des Speicher-Threads.
#[derive(Debug)]
pub(crate) enum StorageEvent {
    Saved {
        key: u64,
        seq: u64,
        file: PathBuf,
        result: Result<(), String>,
    },
    Error(String),
}

struct OpenJournal {
    writer: Option<JournalWriter>,
    header: JournalHeader,
    /// Einträge, die noch nicht in der Datei stecken.
    entries: Vec<JournalEntry>,
    last_backup: Option<Instant>,
    unsynced: bool,
}

pub(crate) struct Storage {
    tx: Option<Sender<Cmd>>,
    events: Receiver<StorageEvent>,
    thread: Option<JoinHandle<()>>,
    pub(crate) session: String,
    pub(crate) recovery_dir: PathBuf,
    /// Hält die Sitzungssperre, solange die App läuft.
    _lock: Option<File>,
    next_key: u64,
}

fn lock_path(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{session}.lock"))
}

impl Storage {
    pub(crate) fn start(recovery_dir: PathBuf, notify: Box<dyn Fn() + Send>) -> Self {
        let session = uuid::Uuid::now_v7().simple().to_string();
        let lock = std::fs::create_dir_all(&recovery_dir)
            .and_then(|()| File::create(lock_path(&recovery_dir, &session)))
            .and_then(|f| {
                f.try_lock().map_err(std::io::Error::other)?;
                Ok(f)
            });
        let lock = match lock {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!("Sitzungssperre nicht möglich: {e}");
                None
            }
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let (etx, events) = crossbeam_channel::unbounded();
        let worker_session = session.clone();
        let worker_dir = recovery_dir.clone();
        let thread = std::thread::Builder::new()
            .name("speichern".into())
            .spawn(move || worker(&worker_session, &worker_dir, &rx, &etx, notify.as_ref()));
        let thread = match thread {
            Ok(t) => Some(t),
            Err(e) => {
                tracing::error!("Speicher-Thread konnte nicht starten: {e}");
                None
            }
        };
        Self {
            tx: Some(tx),
            events,
            thread,
            session,
            recovery_dir,
            _lock: lock,
            next_key: 1,
        }
    }

    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx
            && tx.send(cmd).is_err()
        {
            tracing::error!("Speicher-Thread beendet");
        }
    }

    /// Beginnt ein Journal für eine geöffnete Notiz und gibt dessen Schlüssel zurück.
    pub(crate) fn open(&mut self, doc: &Document, file: &Path, base: Option<SaveMarker>) -> u64 {
        let key = self.next_key;
        self.next_key += 1;
        self.send(Cmd::Open {
            key,
            header: JournalHeader {
                session: self.session.clone(),
                doc_id: doc.id,
                file: file.to_path_buf(),
                title: doc.title.clone(),
                base,
            },
        });
        key
    }

    pub(crate) fn append(&self, key: u64, entry: JournalEntry) {
        self.send(Cmd::Append { key, entry });
    }

    /// Speichert im Hintergrund; das Ergebnis kommt als [`StorageEvent::Saved`].
    pub(crate) fn save(
        &self,
        key: u64,
        doc: Document,
        file: PathBuf,
        seq: u64,
        backup_dir: Option<PathBuf>,
    ) {
        self.send(Cmd::Save {
            key,
            doc: Box::new(doc),
            file,
            seq,
            backup_dir,
            reply: None,
        });
    }

    /// Speichert und wartet auf das Ergebnis (beim Beenden).
    pub(crate) fn save_blocking(
        &self,
        key: u64,
        doc: Document,
        file: PathBuf,
        seq: u64,
        backup_dir: Option<PathBuf>,
    ) -> Result<(), String> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.send(Cmd::Save {
            key,
            doc: Box::new(doc),
            file,
            seq,
            backup_dir,
            reply: Some(reply),
        });
        answer
            .recv()
            .unwrap_or_else(|_| Err("Speicher-Thread beendet".into()))
    }

    /// Die Notiz liegt jetzt unter einem anderen Pfad (umbenannt/verschoben).
    pub(crate) fn retarget(&self, key: u64, file: &Path, title: &str) {
        self.send(Cmd::Retarget {
            key,
            file: file.to_path_buf(),
            title: title.to_owned(),
        });
    }

    /// Schließt das Journal. Es wird nur gelöscht, wenn alles gespeichert ist.
    pub(crate) fn close(&self, key: u64) {
        self.send(Cmd::Close { key });
    }

    /// Löscht ein übernommenes Journal einer früheren Sitzung.
    pub(crate) fn discard(&self, path: PathBuf) {
        self.send(Cmd::Discard { path });
    }

    pub(crate) fn poll(&self) -> Vec<StorageEvent> {
        self.events.try_iter().collect()
    }

    /// Wartet, bis alle Aufträge erledigt sind, und beendet den Thread.
    pub(crate) fn shutdown(&mut self) {
        self.tx = None;
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::error!("Speicher-Thread ist abgestürzt");
        }
        let _ = std::fs::remove_file(lock_path(&self.recovery_dir, &self.session));
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn journal_path(dir: &Path, session: &str, key: u64) -> PathBuf {
    dir.join(format!("{session}-{key}.{}", journal::JOURNAL_EXTENSION))
}

fn worker(
    session: &str,
    dir: &Path,
    rx: &Receiver<Cmd>,
    events: &Sender<StorageEvent>,
    notify: &(dyn Fn() + Send),
) {
    let mut open: HashMap<u64, OpenJournal> = HashMap::new();
    let report = |e: StorageEvent| {
        let _ = events.send(e);
        notify();
    };
    loop {
        let cmd = match rx.recv_timeout(SYNC_INTERVAL) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => {
                sync_all(&mut open);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match cmd {
            Cmd::Open { key, header } => {
                let path = journal_path(dir, session, key);
                let writer = match JournalWriter::create(&path, &header) {
                    Ok(w) => Some(w),
                    Err(e) => {
                        report(StorageEvent::Error(format!(
                            "Absturzschutz für „{}“ nicht verfügbar: {e}",
                            header.title
                        )));
                        None
                    }
                };
                open.insert(
                    key,
                    OpenJournal {
                        writer,
                        header,
                        entries: Vec::new(),
                        last_backup: None,
                        unsynced: false,
                    },
                );
            }
            Cmd::Append { key, entry } => {
                let Some(j) = open.get_mut(&key) else {
                    continue;
                };
                if let Some(w) = &mut j.writer
                    && let Err(e) = w.append(&entry)
                {
                    j.writer = None;
                    report(StorageEvent::Error(format!(
                        "Absturzschutz für „{}“ ausgefallen: {e}",
                        j.header.title
                    )));
                }
                j.unsynced = true;
                j.entries.push(entry);
            }
            Cmd::Save {
                key,
                doc,
                file,
                seq,
                backup_dir,
                reply,
            } => {
                let result = save(session, open.get_mut(&key), &doc, &file, seq, backup_dir);
                if let Some(r) = reply {
                    let _ = r.send(result.clone());
                }
                report(StorageEvent::Saved {
                    key,
                    seq,
                    file,
                    result,
                });
            }
            Cmd::Retarget { key, file, title } => {
                if let Some(j) = open.get_mut(&key) {
                    j.header.file = file;
                    j.header.title = title;
                    rewrite(j);
                }
            }
            Cmd::Close { key } => {
                if let Some(mut j) = open.remove(&key) {
                    let path = j.writer.as_ref().map(|w| w.path().to_path_buf());
                    if j.entries.is_empty() {
                        drop(j.writer.take());
                        if let Some(p) = path {
                            let _ = std::fs::remove_file(p);
                        }
                    } else if let Some(w) = &mut j.writer {
                        // Nicht gespeichert: Journal bleibt für die nächste Sitzung liegen.
                        let _ = w.sync();
                    }
                }
            }
            Cmd::Discard { path } => {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    sync_all(&mut open);
}

fn sync_all(open: &mut HashMap<u64, OpenJournal>) {
    for j in open.values_mut() {
        if j.unsynced {
            j.unsynced = false;
            if let Some(w) = &mut j.writer {
                let _ = w.sync();
            }
        }
    }
}

fn rewrite(j: &mut OpenJournal) {
    let Some(path) = j.writer.as_ref().map(|w| w.path().to_path_buf()) else {
        return;
    };
    drop(j.writer.take());
    match JournalWriter::rewrite(&path, &j.header, &j.entries) {
        Ok(w) => j.writer = Some(w),
        Err(e) => tracing::error!("Journal konnte nicht neu geschrieben werden: {e}"),
    }
}

fn save(
    session: &str,
    journal: Option<&mut OpenJournal>,
    doc: &Document,
    file: &Path,
    seq: u64,
    backup_dir: Option<PathBuf>,
) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut journal = journal;
    // Backup der bisherigen Fassung, bevor sie überschrieben wird.
    if let Some(bdir) = backup_dir {
        let due = journal
            .as_ref()
            .is_none_or(|j| j.last_backup.is_none_or(|t| t.elapsed() >= BACKUP_INTERVAL));
        if due && file.exists() {
            match backup(file, &bdir) {
                Ok(()) => {
                    if let Some(j) = journal.as_deref_mut() {
                        j.last_backup = Some(Instant::now());
                    }
                }
                Err(e) => tracing::warn!("Backup fehlgeschlagen: {e}"),
            }
        }
    }
    let marker = SaveMarker {
        session: session.to_owned(),
        seq,
    };
    ink_format::save_marked(doc, file, Some(&marker)).map_err(|e| e.to_string())?;
    if let Some(j) = journal {
        j.entries.retain(|e| e.seq() > seq);
        j.header.base = Some(marker);
        j.header.file = file.to_path_buf();
        j.header.title.clone_from(&doc.title);
        rewrite(j);
    }
    Ok(())
}

/// Kopiert `file` nach `<backup_dir>/<name>/<name> <Zeitstempel>.snote` und
/// behält die neuesten [`BACKUPS_KEEP`] Kopien.
pub(crate) fn backup(file: &Path, backup_dir: &Path) -> std::io::Result<()> {
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Notiz")
        .to_owned();
    let dir = backup_dir.join(&stem);
    std::fs::create_dir_all(&dir)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
    let target = dir.join(format!("{stem} {stamp}.{}", ink_format::EXTENSION));
    std::fs::copy(file, &target)?;
    prune_backups(&dir, BACKUPS_KEEP)
}

/// Löscht die ältesten Backups (nach Name = Zeitstempel), bis höchstens `keep` übrig sind.
pub(crate) fn prune_backups(dir: &Path, keep: usize) -> std::io::Result<()> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e == ink_format::EXTENSION)
        })
        .collect();
    files.sort();
    let excess = files.len().saturating_sub(keep);
    for old in files.into_iter().take(excess) {
        std::fs::remove_file(old)?;
    }
    Ok(())
}

/// Journal einer früheren, abgestürzten Sitzung.
pub(crate) struct Leftover {
    pub(crate) path: PathBuf,
    pub(crate) contents: JournalContents,
}

/// Sucht Journale abgestürzter Sitzungen (deren Sperre frei ist).
pub(crate) fn leftovers(dir: &Path, own_session: &str) -> Vec<Leftover> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut alive: HashMap<String, bool> = HashMap::new();
    let mut out = Vec::new();
    let mut paths: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let is_journal = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e == journal::JOURNAL_EXTENSION);
        if !is_journal {
            continue;
        }
        let contents = match journal::read(&path) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(?path, "Journal unlesbar: {e}");
                continue;
            }
        };
        let session = contents.header.session.clone();
        if session == own_session {
            continue;
        }
        let running = *alive
            .entry(session.clone())
            .or_insert_with(|| session_running(dir, &session));
        if running {
            continue;
        }
        out.push(Leftover { path, contents });
    }
    // Verwaiste Sperrdateien beendeter Sitzungen aufräumen.
    for (session, running) in alive {
        if !running {
            let _ = std::fs::remove_file(lock_path(dir, &session));
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for p in rd.filter_map(Result::ok).map(|e| e.path()) {
            let Some(session) = p
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".lock"))
            else {
                continue;
            };
            if session != own_session && !session_running(dir, session) {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    out
}

/// Läuft die Sitzung noch (hält sie ihre Sperre)?
fn session_running(dir: &Path, session: &str) -> bool {
    let Ok(f) = File::options().write(true).open(lock_path(dir, session)) else {
        return false;
    };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_rotate() {
        let dir = tempfile::tempdir().unwrap();
        let bdir = dir.path().join("backups");
        std::fs::create_dir_all(bdir.join("x")).unwrap();
        for i in 0..12 {
            std::fs::write(bdir.join("x").join(format!("x 2026-01-{i:02}.snote")), b"a").unwrap();
        }
        prune_backups(&bdir.join("x"), 10).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(bdir.join("x"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left.len(), 10);
        assert_eq!(left[0], "x 2026-01-02.snote");
        let file = dir.path().join("Notiz.snote");
        std::fs::write(&file, b"inhalt").unwrap();
        backup(&file, &bdir).unwrap();
        let n = std::fs::read_dir(bdir.join("Notiz")).unwrap().count();
        assert_eq!(n, 1);
    }

    /// Autosave-Kreislauf: Einträge, Speichern, Kürzen, Absturz, Wiederherstellen.
    #[test]
    fn crash_after_autosave_recovers_rest() {
        use ink_core::document::Item;
        use ink_core::history::{Change, History, Transaction};
        use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

        let dir = tempfile::tempdir().unwrap();
        let rdir = dir.path().join("recovery");
        let file = dir.path().join("Notiz.snote");
        let mut doc = Document::new("Notiz");
        ink_format::save(&doc, &file).unwrap();

        let mut storage = Storage::start(rdir.clone(), Box::new(|| {}));
        let key = storage.open(&doc, &file, None);
        let mut h = History::default();
        let mut seq = 0;
        for x in 0..4 {
            let mut s = Stroke::new(StrokeStyle::default());
            s.push(StrokePoint::new(x as f32, 0.0, 0.5), 0.0);
            let p = &doc.pages[0];
            let tx = Transaction::new(vec![Change::InsertItems {
                page: p.id,
                layer: p.layers[0].id,
                at: p.layers[0].items.len(),
                items: vec![Item::Stroke(s)],
            }]);
            h.execute(&mut doc, tx).unwrap();
            for tx in h.take_applied() {
                seq += 1;
                storage.append(key, JournalEntry::Tx { seq, tx });
            }
            if x == 1 {
                storage
                    .save_blocking(key, doc.clone(), file.clone(), seq, None)
                    .unwrap();
            }
        }
        // „Absturz“: Thread beenden, ohne das Journal zu schließen.
        storage.shutdown();
        let journals: Vec<PathBuf> = std::fs::read_dir(&rdir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "journal"))
            .collect();
        assert!(!journals.is_empty());
        let found = leftovers(&rdir, "andere-sitzung");
        let left = found
            .iter()
            .find(|l| l.contents.header.file == file)
            .unwrap();
        assert_eq!(left.contents.entries.len(), 2, "gekürzt nach dem Speichern");
        let r = journal::recover(&left.contents).unwrap();
        let mut got = r.doc;
        for tx in r.pending {
            tx.apply(&mut got).unwrap();
        }
        assert_eq!(got.pages, doc.pages);
    }
}

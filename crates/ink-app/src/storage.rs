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

use crate::docfile::{SaveError, SaveJob, Stamp};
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
/// Nach einem Schreibfehler wird das Journal frühestens so spät neu angelegt.
const JOURNAL_RETRY: Duration = Duration::from_secs(5);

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
        job: Box<SaveJob>,
        reply: Option<Sender<Result<Stamp, SaveError>>>,
    },
    Retarget {
        key: u64,
        file: PathBuf,
        title: String,
    },
    Close {
        key: u64,
        /// Journal auch mit ungespeicherten Einträgen löschen (verworfener Entwurf).
        discard: bool,
    },
    Discard {
        path: PathBuf,
    },
    /// Meldet sich, sobald alle vorherigen Aufträge erledigt sind.
    Barrier {
        reply: Sender<()>,
    },
}

/// Rückmeldung des Speicher-Threads.
#[derive(Debug)]
pub(crate) enum StorageEvent {
    Saved {
        key: u64,
        seq: u64,
        file: PathBuf,
        result: Result<Stamp, SaveError>,
    },
    Error(String),
}

struct OpenJournal {
    /// `None` nach einem Schreibfehler; [`rewrite`] legt das Journal dann neu an.
    writer: Option<JournalWriter>,
    path: PathBuf,
    /// Letzter Schreibfehler (bremst neue Versuche).
    failed_at: Option<Instant>,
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
    pub(crate) fn save(&self, key: u64, job: SaveJob) {
        self.send(Cmd::Save {
            key,
            job: Box::new(job),
            reply: None,
        });
    }

    /// Speichert und wartet auf das Ergebnis (beim Beenden).
    pub(crate) fn save_blocking(&self, key: u64, job: SaveJob) -> Result<Stamp, SaveError> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.send(Cmd::Save {
            key,
            job: Box::new(job),
            reply: Some(reply),
        });
        answer
            .recv()
            .unwrap_or_else(|_| Err(SaveError::Other("Speicher-Thread beendet".into())))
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
    pub(crate) fn close(&self, key: u64, discard: bool) {
        self.send(Cmd::Close { key, discard });
    }

    /// Löscht ein übernommenes Journal einer früheren Sitzung.
    pub(crate) fn discard(&self, path: PathBuf) {
        if self.tx.is_some() {
            self.send(Cmd::Discard { path });
        } else {
            // Speicher-Thread schon beendet (beim Schließen der App).
            let _ = std::fs::remove_file(path);
        }
    }

    /// Löscht das Journal eines geschlossenen (oder gerade schließenden) Tabs dieser Sitzung.
    pub(crate) fn discard_closed(&self, key: u64) {
        // Falls noch offen: erst den Schreiber schließen.
        self.close(key, true);
        self.discard(journal_path(&self.recovery_dir, &self.session, key));
    }

    /// Meldet sich (oder schließt den Kanal), sobald alle bisherigen Aufträge erledigt sind.
    pub(crate) fn barrier(&self) -> Receiver<()> {
        let (reply, done) = crossbeam_channel::bounded(1);
        self.send(Cmd::Barrier { reply });
        done
    }

    /// Wartet, bis alle bisherigen Aufträge erledigt sind.
    pub(crate) fn flush(&self) {
        let _ = self.barrier().recv();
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

/// Legt ein (teilweise) nicht anwendbares Journal beiseite, statt es zu löschen.
pub(crate) fn set_aside(recovery_dir: &Path, journal: &Path) {
    let failed = recovery_dir.join("nicht-wiederherstellbar");
    let moved = std::fs::create_dir_all(&failed).and_then(|()| {
        std::fs::rename(
            journal,
            failed.join(journal.file_name().unwrap_or_default()),
        )
    });
    if let Err(e) = moved {
        tracing::warn!("Journal konnte nicht beiseitegelegt werden: {e}");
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
    // PDF-Bibliothek erst beim ersten PDF-Speichern laden.
    let mut engine: Option<ink_pdf::Engine> = None;
    // Zuletzt selbst geschriebener Stand je Datei: ein Speichern, das noch den
    // Stand vor einem eigenen, gerade erledigten Speichern erwartet, ist kein Konflikt.
    let mut own: HashMap<PathBuf, Stamp> = HashMap::new();
    let report = |e: StorageEvent| {
        let _ = events.send(e);
        notify();
    };
    let mut last_sync = Instant::now();
    loop {
        // Auch bei ununterbrochenem Schreiben (nie eine Sekunde Pause) durchschreiben.
        if last_sync.elapsed() >= SYNC_INTERVAL {
            sync_all(&mut open);
            last_sync = Instant::now();
        }
        let cmd = match rx.recv_timeout(SYNC_INTERVAL) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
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
                        failed_at: writer.is_none().then(Instant::now),
                        writer,
                        path,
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
                let failed = j.writer.as_mut().and_then(|w| w.append(&entry).err());
                j.unsynced = true;
                j.entries.push(entry);
                if let Some(e) = failed {
                    j.writer = None;
                    j.failed_at = Some(Instant::now());
                    report(StorageEvent::Error(format!(
                        "Absturzschutz für „{}“ ausgefallen: {e}",
                        j.header.title
                    )));
                } else if j.writer.is_none()
                    && j.failed_at.is_none_or(|t| t.elapsed() >= JOURNAL_RETRY)
                {
                    // Neuer Versuch; schreibt alle noch offenen Einträge.
                    rewrite(j);
                }
            }
            Cmd::Save { key, job, reply } => {
                let mine = own.get(&job.file).copied();
                let result = save(session, open.get_mut(&key), &job, mine, &mut engine);
                if let Ok(s) = &result {
                    own.insert(job.file.clone(), *s);
                }
                let (seq, file) = (job.seq, job.file);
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
            Cmd::Close { key, discard } => {
                if let Some(mut j) = open.remove(&key) {
                    if j.entries.is_empty() || discard {
                        drop(j.writer.take());
                        let _ = std::fs::remove_file(&j.path);
                    } else {
                        // Nicht gespeichert: Journal bleibt für die nächste Sitzung liegen.
                        if j.writer.is_none() {
                            rewrite(&mut j);
                        }
                        if let Some(w) = &mut j.writer {
                            let _ = w.sync();
                        }
                    }
                }
            }
            Cmd::Discard { path } => {
                let _ = std::fs::remove_file(path);
            }
            Cmd::Barrier { reply } => {
                let _ = reply.send(());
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

/// Schreibt das Journal mit allen offenen Einträgen neu. Legt es auch nach
/// einem früheren Schreibfehler wieder an.
fn rewrite(j: &mut OpenJournal) {
    drop(j.writer.take());
    match JournalWriter::rewrite(&j.path, &j.header, &j.entries) {
        Ok(w) => {
            j.writer = Some(w);
            j.failed_at = None;
        }
        Err(e) => {
            j.failed_at = Some(Instant::now());
            tracing::error!("Journal konnte nicht neu geschrieben werden: {e}");
        }
    }
}

fn save(
    session: &str,
    journal: Option<&mut OpenJournal>,
    job: &SaveJob,
    own: Option<Stamp>,
    engine: &mut Option<ink_pdf::Engine>,
) -> Result<Stamp, SaveError> {
    let (doc, file, seq) = (&job.doc, job.file.as_path(), job.seq);
    let mut journal = journal;
    // Backup der bisherigen Fassung, bevor sie überschrieben wird.
    if let Some(bdir) = job.backup_dir.clone() {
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
    let stamp = crate::docfile::write(job, Some(&marker), own, engine)?;
    if let Some(j) = journal {
        j.entries.retain(|e| e.seq() > seq);
        j.header.base = Some(marker);
        j.header.file = file.to_path_buf();
        j.header.title.clone_from(&doc.title);
        rewrite(j);
    }
    Ok(stamp)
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
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or(ink_format::EXTENSION);
    let target = dir.join(format!("{stem} {stamp}.{ext}"));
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
                .is_some_and(|e| e == ink_format::EXTENSION || e.eq_ignore_ascii_case("pdf"))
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
                    .save_blocking(
                        key,
                        SaveJob {
                            doc: doc.clone(),
                            file: file.clone(),
                            seq,
                            backup_dir: None,
                            expect: None,
                            keep_original: false,
                        },
                    )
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

    /// Nach einem Schreibfehler wird das Journal wieder angelegt und enthält alles.
    #[test]
    fn journal_comes_back_after_a_write_error() {
        use ink_core::document::Item;
        use ink_core::history::{Change, Transaction};
        use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fehlt").join("x-1.journal");
        let doc = Document::new("Notiz");
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(1.0, 0.0, 0.5), 0.0);
        let p = &doc.pages[0];
        let tx = Transaction::new(vec![Change::InsertItems {
            page: p.id,
            layer: p.layers[0].id,
            at: 0,
            items: vec![Item::Stroke(s)],
        }]);
        // Zustand nach einem Fehler: kein Schreiber, aber offene Einträge.
        let mut j = OpenJournal {
            writer: None,
            path: path.clone(),
            failed_at: Some(Instant::now()),
            header: JournalHeader {
                session: "x".into(),
                doc_id: doc.id,
                file: dir.path().join("Notiz.snote"),
                title: "Notiz".into(),
                base: None,
            },
            entries: vec![JournalEntry::Tx { seq: 1, tx }],
            last_backup: None,
            unsynced: true,
        };
        rewrite(&mut j);
        assert!(j.writer.is_some() && j.failed_at.is_none());
        let found = leftovers(&dir.path().join("fehlt"), "andere");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].contents.entries.len(), 1);
    }

    /// `flush` kehrt erst zurück, wenn der Auftrag erledigt und gemeldet ist.
    #[test]
    fn flush_waits_for_queued_saves_and_close_removes_the_journal() {
        let dir = tempfile::tempdir().unwrap();
        let rdir = dir.path().join("recovery");
        let file = dir.path().join("Notiz.snote");
        let doc = Document::new("Notiz");
        ink_format::save(&doc, &file).unwrap();
        let mut storage = Storage::start(rdir.clone(), Box::new(|| {}));
        let key = storage.open(&doc, &file, None);
        storage.save(
            key,
            SaveJob {
                doc: doc.clone(),
                file: file.clone(),
                seq: 0,
                backup_dir: None,
                expect: crate::docfile::stamp(&file),
                keep_original: false,
            },
        );
        storage.flush();
        let events = storage.poll();
        assert!(matches!(
            events.as_slice(),
            [StorageEvent::Saved { result: Ok(_), .. }]
        ));
        storage.close(key, false);
        storage.flush();
        assert!(!journal_path(&rdir, &storage.session, key).exists());
        storage.shutdown();
        // Nach dem Beenden blockiert nichts mehr.
        storage.flush();
    }

    /// „Speichern unter“: danach gilt der neue Ort, auch für das Absturz-Journal.
    #[test]
    fn save_as_moves_target_and_journal() {
        let dir = tempfile::tempdir().unwrap();
        let rdir = dir.path().join("recovery");
        let a = dir.path().join("Uni").join("Signale.snote");
        std::fs::create_dir_all(a.parent().unwrap()).unwrap();
        let b = dir.path().join("Kopie für Lerngruppe.snote");
        let doc = Document::new("Signale");
        ink_format::save(&doc, &a).unwrap();
        let mut storage = Storage::start(rdir.clone(), Box::new(|| {}));
        let key = storage.open(&doc, &a, None);
        let job = |file: &Path, expect| SaveJob {
            doc: doc.clone(),
            file: file.to_path_buf(),
            seq: 0,
            backup_dir: None,
            expect,
            keep_original: false,
        };
        let opened = crate::docfile::stamp(&a);
        storage.save_blocking(key, job(&a, opened)).unwrap();
        // Ein zweiter Auftrag, der noch den Stand vom Öffnen erwartet (lief
        // parallel), ist kein Konflikt: der neuere Stand stammt von der App selbst.
        assert!(storage.save_blocking(key, job(&a, opened)).is_ok());
        storage.save_blocking(key, job(&b, None)).unwrap();
        assert!(a.exists() && b.exists());
        storage.shutdown();
        let found = leftovers(&rdir, "andere-sitzung");
        assert!(found.iter().all(|l| l.contents.header.file == b));
    }
}

//! App und Ordner bleiben gleich: Änderungen, die ein anderes Programm (oder
//! OneDrive) an einer geöffneten Datei macht, werden erkannt und übernommen.
//!
//! Ein eigener Thread sieht alle [`INTERVAL`] nach Größe und Änderungszeit der
//! offenen Dateien, die Oberfläche wartet dabei nie auf den Datenträger.
//! Ohne ungespeicherte Änderungen wird die Datei neu geladen, sonst entscheidet
//! der Benutzer (Rückfrage „Datei wurde extern geändert“).

use super::files::SaveBlock;
use super::loading::OpenAs;
use super::{DocTab, JournalLink, SchreibApp};
use crate::docfile::{self, FileKind, Loaded, SaveError, Stamp};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use ink_core::history::History;
use ink_pdf::Outside;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Abstand, in dem nach den Dateien gesehen wird.
const INTERVAL: Duration = Duration::from_secs(2);
/// Eine Änderung zählt erst, wenn die Datei so lange gleich bleibt (sonst wird
/// womöglich noch geschrieben).
const SETTLE: Duration = Duration::from_millis(300);
/// Ließ sich die geänderte Datei nicht lesen: nächster Versuch danach.
const RETRY: Duration = Duration::from_secs(5);

/// Datei und der Stand, den die App zuletzt von ihr gesehen hat.
type Watched = (PathBuf, Stamp);

/// Eine Datei, die nicht mehr den Stand `seen` hat.
struct Changed {
    path: PathBuf,
    seen: Stamp,
    not_before: Option<Instant>,
}

/// Überwacht die offenen Dateien.
pub(super) struct FileWatch {
    tx: Sender<Vec<Watched>>,
    rx: Receiver<Watched>,
    sent: Vec<Watched>,
    changed: Vec<Changed>,
}

/// Vergleicht die Dateien mit ihrem bekannten Stand. `pending`: Abweichungen aus
/// dem vorigen Durchgang; erst wenn sie unverändert bleiben, werden sie gemeldet.
/// Fehlende Dateien zählen nicht (das meldet das nächste Speichern).
fn check(
    files: &[Watched],
    pending: &mut HashMap<PathBuf, Stamp>,
    reported: &mut HashMap<PathBuf, Stamp>,
) -> Vec<Watched> {
    let mut out = Vec::new();
    for (path, seen) in files {
        match docfile::stamp(path) {
            Some(now) if now != *seen && reported.get(path) != Some(&now) => {
                if pending.insert(path.clone(), now) == Some(now) {
                    pending.remove(path);
                    reported.insert(path.clone(), now);
                    out.push((path.clone(), *seen));
                }
            }
            _ => {
                pending.remove(path);
            }
        }
    }
    out
}

impl FileWatch {
    pub(super) fn start(notify: impl Fn() + Send + 'static) -> Self {
        let (tx, files_rx) = crossbeam_channel::unbounded::<Vec<Watched>>();
        let (changed_tx, rx) = crossbeam_channel::unbounded();
        let started = std::thread::Builder::new()
            .name("dateien-beobachten".into())
            .spawn(move || {
                let mut files = Vec::new();
                let mut pending = HashMap::new();
                let mut reported = HashMap::new();
                loop {
                    let wait = if pending.is_empty() { INTERVAL } else { SETTLE };
                    match files_rx.recv_timeout(wait) {
                        Ok(list) => {
                            files = files_rx.try_iter().last().unwrap_or(list);
                            pending.clear();
                            reported.clear();
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    let found = check(&files, &mut pending, &mut reported);
                    if found.is_empty() {
                        continue;
                    }
                    for f in found {
                        if changed_tx.send(f).is_err() {
                            return;
                        }
                    }
                    notify();
                }
            });
        if let Err(e) = started {
            tracing::error!("Dateien werden nicht beobachtet: {e}");
        }
        Self {
            tx,
            rx,
            sent: Vec::new(),
            changed: Vec::new(),
        }
    }

    /// Meldet die aktuellen Dateien, falls sich etwas geändert hat.
    fn watch(&mut self, files: Vec<Watched>) {
        if files != self.sent {
            let _ = self.tx.send(files.clone());
            self.sent = files;
        }
    }
}

/// Steckt in `loaded` genau das, was der Tab zuletzt gespeichert oder geladen
/// hat? (OneDrive und Kopierprogramme ändern manchmal nur die Änderungszeit.)
fn same_content(tab: &DocTab, loaded: &Loaded, now: Stamp) -> bool {
    match loaded.outside {
        Outside::Merged | Outside::Hidden => return false,
        Outside::Unknown if tab.seen.is_none_or(|s| s.len != now.len) => return false,
        Outside::Unknown | Outside::Unchanged => {}
    }
    match (&loaded.marker, &tab.marker) {
        (Some(a), Some(b)) => a == b,
        // Unbeschriebene PDF: Die Kennung stammt aus ihrem Inhalt.
        (None, None) => tab.foreign_pdf && !loaded.embedded && loaded.doc.id == tab.doc.id,
        _ => false,
    }
}

impl SchreibApp {
    /// Beim Wechsel in ein anderes Programm: Alles Offene sofort in die Dateien
    /// schreiben, damit Explorer, Edge und Co. den aktuellen Stand sehen.
    pub(super) fn save_on_leave(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        let left = std::mem::replace(&mut self.had_focus, focused) && !focused;
        if !left || self.editing() {
            return;
        }
        self.pump_journal();
        if self.tab.dirty && !self.tab.saving && self.tab.save_block == SaveBlock::None {
            self.save_now();
        }
    }

    /// Einmal je Frame: Dateien beobachten und fremde Änderungen übernehmen,
    /// aber nie mitten in einer Bearbeitung.
    pub(super) fn poll_outside(&mut self, ctx: &egui::Context) {
        let files = (0..self.tabs.len())
            .filter_map(|i| self.tab_ref(i))
            .filter(|t| !t.draft)
            .filter_map(|t| Some((t.path.clone()?, t.seen?)))
            .collect();
        self.watch.watch(files);
        while let Ok((path, seen)) = self.watch.rx.try_recv() {
            self.watch.changed.push(Changed {
                path,
                seen,
                not_before: None,
            });
        }
        if self.watch.changed.is_empty() {
            return;
        }
        let busy = self.editing() || ctx.input(|i| i.pointer.any_down());
        let now = Instant::now();
        for c in std::mem::take(&mut self.watch.changed) {
            let Some(t) = self
                .tab_index_of(&c.path)
                .and_then(|i| self.tab_ref(i))
                .filter(|t| t.seen == Some(c.seen))
            else {
                continue; // Geschlossen oder inzwischen selbst gespeichert.
            };
            if busy || t.saving || c.not_before.is_some_and(|at| now < at) {
                self.watch.changed.push(c);
                ctx.request_repaint_after(SETTLE);
            } else {
                self.begin_open(&c.path, OpenAs::Refresh);
            }
        }
    }

    /// Die geänderte Datei ließ sich nicht lesen (noch gesperrt): später erneut.
    pub(super) fn refresh_failed(&mut self, path: &Path, error: &str) {
        tracing::warn!(?path, "Geänderte Datei nicht lesbar: {error}");
        if let Some(seen) = self
            .tab_index_of(path)
            .and_then(|i| self.tab_ref(i))
            .and_then(|t| t.seen)
        {
            self.watch.changed.push(Changed {
                path: path.to_path_buf(),
                seen,
                not_before: Some(Instant::now() + RETRY),
            });
        }
    }

    /// Übernimmt den Stand der Datei in den offenen Tab. Bei `discard` hat der
    /// Benutzer entschieden, dass seine ungespeicherten Änderungen verfallen.
    pub(super) fn refresh_tab(
        &mut self,
        path: &Path,
        loaded: Loaded,
        now: Option<Stamp>,
        discard: bool,
    ) {
        self.pump_journal();
        let typing = self.text_edit.is_some();
        let Some(i) = self.tab_index_of(path) else {
            return;
        };
        let active = Some(i) == self.active_tab;
        let Some(t) = self.tab_mut(i) else { return };
        let Some(now) = now else { return };
        if !discard {
            if t.saving || t.seen == Some(now) {
                return; // Inzwischen selbst gespeichert.
            }
            if same_content(t, &loaded, now) {
                t.seen = Some(now);
                t.disk = Some(now);
                self.settings.remember_stamp(path, now);
                self.settings_changed();
                return;
            }
            if t.dirty || (active && typing) {
                t.seen = Some(now);
                if t.read_only {
                    self.set_status(
                        "Die Datei wurde geändert. Strg+S speichert deine Fassung unter neuem Namen",
                        false,
                    );
                } else if let Some(key) = t.journal.as_ref().map(|j| j.key) {
                    t.save_block = SaveBlock::Paused;
                    self.ask_save_problem(key, path, SaveError::Conflict);
                }
                return;
            }
        }
        self.replace_document(i, path, loaded, now);
        self.set_status(
            format!(
                "„{}“ wurde außerhalb der App geändert – der neue Stand ist geladen",
                super::file_name_of(path, "Datei")
            ),
            false,
        );
    }

    /// Setzt das Dokument des Tabs `i` auf den Stand der Datei. Ansicht, Zoom und
    /// Seite bleiben, der Rückgängig-Verlauf passt nicht mehr und wird geleert.
    fn replace_document(&mut self, i: usize, path: &Path, loaded: Loaded, now: Stamp) {
        let old_key = self
            .tab_ref(i)
            .and_then(|t| t.journal.as_ref())
            .map(|j| j.key);
        if let Some(k) = old_key {
            self.storage.close(k, true);
        }
        let key = self.storage.open(&loaded.doc, path, loaded.marker.clone());
        if let (Some(old), Some(f)) = (old_key, &mut self.float_doc) {
            f.rebind(old, key);
        }
        if Some(i) == self.active_tab {
            self.text_edit = None;
            self.crop_mode = false;
            self.pdf.document_changed();
        }
        let Some(t) = self.tab_mut(i) else { return };
        t.journal = Some(JournalLink {
            key,
            seq: 0,
            known_assets: loaded.doc.assets.keys().cloned().collect(),
        });
        t.foreign_pdf = docfile::kind_of(path) == FileKind::Pdf && !loaded.embedded;
        t.doc = loaded.doc;
        t.marker = loaded.marker;
        t.history = History::default();
        t.meshes.clear();
        t.selection = None;
        t.page_selection.clear();
        t.select_anchor = None;
        t.live_bg = ink_core::pages::BackgroundPreview::default();
        t.current_page = t.current_page.min(t.doc.pages.len().saturating_sub(1));
        t.dirty = false;
        t.dirty_since = None;
        t.save_block = SaveBlock::None;
        t.disk = Some(now);
        t.seen = Some(now);
        self.settings.remember_stamp(path, now);
        self.settings_changed();
        self.library.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::Document;
    use ink_format::SaveMarker;

    #[test]
    fn a_change_is_reported_once_and_only_when_the_file_is_settled() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Notiz.snote");
        std::fs::write(&file, b"eins").unwrap();
        let files = vec![(file.clone(), docfile::stamp(&file).unwrap())];
        let (mut pending, mut reported) = (HashMap::new(), HashMap::new());
        let mut look = || check(&files, &mut pending, &mut reported).len();
        assert_eq!(look(), 0);
        std::fs::write(&file, b"halb geschr").unwrap();
        assert_eq!(look(), 0, "könnte noch geschrieben werden");
        std::fs::write(&file, b"fertig geschrieben").unwrap();
        assert_eq!(look(), 0);
        assert_eq!(look(), 1);
        assert_eq!(look(), 0, "nur einmal melden");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(look(), 0, "fehlende Datei meldet das Speichern");
    }

    /// Verschieben und Zurückholen lassen den Dateistand gleich: Danach wird
    /// nichts neu geladen, eine echte Änderung aber weiter erkannt.
    #[test]
    fn moving_and_taking_back_is_no_outside_change() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Uni");
        std::fs::create_dir(&dir).unwrap();
        let before = tmp.path().join("Notiz.snote");
        std::fs::write(&before, b"eins").unwrap();
        let seen = docfile::stamp(&before).unwrap();
        let look = |path: &Path| {
            let files = vec![(path.to_path_buf(), seen)];
            let (mut pending, mut reported) = (HashMap::new(), HashMap::new());
            check(&files, &mut pending, &mut reported);
            check(&files, &mut pending, &mut reported).len()
        };
        let now = crate::library::move_into(&before, &dir).unwrap();
        assert_eq!(look(&now), 0);
        assert_eq!(look(&before), 0, "alter Pfad: Datei fehlt, keine Meldung");
        let back = crate::library::put_back(&now, &before).unwrap();
        assert_eq!(back, before);
        assert_eq!(look(&back), 0);
        std::fs::write(&back, b"von aussen").unwrap();
        assert_eq!(look(&back), 1);
    }

    #[test]
    fn only_touched_files_are_not_reloaded() {
        let marker = |seq| {
            Some(SaveMarker {
                session: "s".into(),
                seq,
            })
        };
        let stamp = |len| Stamp {
            len,
            modified_ms: 1,
        };
        let mut tab = DocTab::new(Document::new("x"), None);
        tab.marker = marker(3);
        tab.seen = Some(stamp(10));
        let loaded = |m, outside| Loaded {
            doc: Document::new("x"),
            marker: m,
            embedded: true,
            notes_lost: false,
            outside,
        };
        let same = |l: &Loaded, len| same_content(&tab, l, stamp(len));
        assert!(same(&loaded(marker(3), Outside::Unchanged), 10));
        assert!(!same(&loaded(marker(4), Outside::Unchanged), 10));
        assert!(!same(&loaded(marker(3), Outside::Merged), 10));
        assert!(!same(&loaded(marker(3), Outside::Unknown), 11));
        assert!(!same(&loaded(None, Outside::Unchanged), 10));
    }
}

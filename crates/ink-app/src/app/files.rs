//! Speichern am Ursprungsort: Öffnen von Notizen und PDFs aus beliebigen
//! Ordnern, „Speichern unter“, Entwürfe für neue Dokumente und die
//! Rückfragen, wenn Speichern nicht klappt.

use super::SchreibApp;
use super::loading::OpenAs;
use crate::docfile::{self, FileKind, SaveError, SaveJob, Stamp};
use ink_core::Document;
use ink_pdf::Outside;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Wartezeit, bevor eine gesperrte Datei erneut gespeichert wird.
const LOCKED_RETRY: Duration = Duration::from_secs(15);
/// Wartezeit nach sonstigen Fehlern.
const ERROR_RETRY: Duration = Duration::from_secs(30);

/// Ob und wann der Tab wieder automatisch gespeichert wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SaveBlock {
    #[default]
    None,
    /// Wartet auf eine Entscheidung (Konflikt, keine Rechte, Datei fehlt).
    Paused,
    /// Datei gesperrt: frühestens dann erneut versuchen.
    RetryAt(Instant),
}

/// Rückfrage nach fehlgeschlagenem Speichern.
pub(crate) struct SaveProblem {
    key: u64,
    file: PathBuf,
    error: SaveError,
}

/// Letztes Speichern eines bereits geschlossenen Tabs. Schlägt es fehl, wird
/// aus dem Auftrag eine Kopie im Speicherordner.
pub(crate) struct ClosingSave {
    key: u64,
    job: SaveJob,
}

/// Lohnt das Journal nach einer Notfallkopie nicht mehr? Ist die Datei nur
/// gesperrt, passt es noch und wird beim nächsten Start übernommen. Wurde sie
/// geändert oder verschoben, ließe es sich nicht mehr anwenden.
pub(super) const fn journal_useless_after_rescue(e: &SaveError) -> bool {
    matches!(
        e,
        SaveError::Conflict | SaveError::Missing | SaveError::ReadOnly(_)
    )
}

#[derive(Clone, Copy)]
enum ProblemChoice {
    Overwrite,
    /// Eigene Änderungen verwerfen, Stand der Datei laden.
    TakeFile,
    SaveAs,
    Recreate,
    Later,
}

#[derive(Clone, Copy)]
enum DraftChoice {
    SaveAs,
    Discard,
    Cancel,
}

fn display_name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Index des Tabs, der `wanted` schon zeigt (Pfade normalisiert verglichen:
/// Groß-/Kleinschreibung, Kurzpfade, `..`, OneDrive-Verknüpfungen).
pub(crate) fn find_open(paths: &[Option<&Path>], wanted: &Path) -> Option<usize> {
    let key = crate::filelock::path_key(wanted);
    paths
        .iter()
        .position(|p| p.is_some_and(|p| p == wanted || crate::filelock::path_key(p) == key))
}

/// Freier Name „Name (Kopie).ext“, „Name (Kopie 2).ext“ … in `dir`.
fn copy_name(dir: &Path, file: &Path) -> PathBuf {
    let stem = file
        .file_stem()
        .map_or_else(|| "Dokument".into(), |s| s.to_string_lossy().into_owned());
    let ext = file.extension().map_or_else(
        || ink_format::EXTENSION.into(),
        |s| s.to_string_lossy().into_owned(),
    );
    (1..)
        .map(|n| {
            let suffix = if n == 1 {
                " (Kopie)".to_owned()
            } else {
                format!(" (Kopie {n})")
            };
            dir.join(format!("{stem}{suffix}.{ext}"))
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}.{ext}")))
}

#[derive(Clone, Copy)]
enum LockChoice {
    ReadOnly,
    Copy,
    Cancel,
}

fn key_of(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Esc in einer Rückfrage: wählt wie überall die harmlose Antwort und wird
/// verbraucht, damit dahinter nichts weiter darauf reagiert.
fn escape(ui: &egui::Ui) -> bool {
    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

impl SchreibApp {
    /// Ordner für Entwürfe (neue Dokumente, die noch keinen Ort haben).
    pub(crate) fn drafts_dir(&self) -> PathBuf {
        let r = &self.storage.recovery_dir;
        r.parent()
            .map_or_else(|| r.join("entwuerfe"), |p| p.join("entwuerfe"))
    }

    pub(crate) fn is_draft_path(&self, p: &Path) -> bool {
        p.starts_with(self.drafts_dir())
    }

    /// Dateidialog, der im zuletzt benutzten Ordner startet.
    pub(crate) fn file_dialog(&self) -> rfd::FileDialog {
        let start = self
            .settings
            .last_dir
            .clone()
            .filter(|d| d.is_dir())
            .or_else(|| self.library_root());
        match start {
            Some(dir) => rfd::FileDialog::new().set_directory(dir),
            None => rfd::FileDialog::new(),
        }
    }

    /// Merkt sich den Ordner einer im Dialog gewählten Datei.
    pub(crate) fn remember_dir(&mut self, picked: &Path) {
        let dir = if picked.is_dir() {
            Some(picked)
        } else {
            picked.parent()
        };
        if let Some(dir) = dir
            && self.settings.last_dir.as_deref() != Some(dir)
        {
            self.settings.last_dir = Some(dir.to_path_buf());
            self.settings_changed();
        }
    }

    /// Öffnet eine Notiz oder PDF als Tab. Gespeichert wird später genau dorthin.
    pub(crate) fn open_file(&mut self, path: &Path) {
        if let Some(i) = self.tab_index_of(path) {
            self.activate(i);
            return;
        }
        if docfile::kind_of(path) == FileKind::Pdf
            && let Some(why) = self.pdf.unavailable.clone()
        {
            self.set_status(why, true);
            return;
        }
        match crate::filelock::acquire(path) {
            Ok(()) => {}
            Err(crate::filelock::LockError::InUse(_)) => {
                self.lock_prompt = Some(path.to_path_buf());
                return;
            }
            Err(e) => {
                self.set_status(format!("Öffnen fehlgeschlagen: {e}"), true);
                return;
            }
        }
        self.begin_open(path, OpenAs::Edit);
    }

    /// Wie [`Self::open_file`], wartet aber, bis die Datei geladen ist
    /// (Start der App, Tausch mit dem schwebenden Dokument).
    pub(crate) fn open_file_now(&mut self, path: &Path) {
        self.open_file(path);
        self.settle_openings();
    }

    /// Zeigt eine geladene Datei; `now` ist ihr Stand beim Laden.
    pub(super) fn show_loaded(
        &mut self,
        path: &Path,
        how: OpenAs,
        loaded: docfile::Loaded,
        now: Option<Stamp>,
    ) {
        if how == OpenAs::Float {
            self.show_float_file(path.to_path_buf(), loaded.doc);
            return;
        }
        // Inzwischen auf anderem Weg geöffnet („Speichern unter“ an diesen Ort).
        if let Some(i) = self.tab_index_of(path) {
            self.activate(i);
            return;
        }
        let kind = docfile::kind_of(path);
        let docfile::Loaded {
            doc,
            marker,
            embedded,
            notes_lost,
            outside,
        } = loaded;
        let known = self.settings.file_stamps.get(&key_of(path)).copied();
        // Fremde Änderung, die sich nicht übernehmen ließ: Die App zeigt einen
        // älteren Stand als die Datei und fragt vor dem Überschreiben.
        let changed_outside = match outside {
            Outside::Hidden => true,
            Outside::Unknown => {
                matches!((known, now), (Some(k), Some(n)) if k.len != n.len)
            }
            Outside::Unchanged | Outside::Merged => false,
        };
        self.add_tab(doc, path.to_path_buf(), marker);
        self.tab.disk = if changed_outside {
            Some(Stamp::NEVER)
        } else {
            now
        };
        self.tab.seen = now;
        self.tab.foreign_pdf = kind == FileKind::Pdf && !embedded;
        self.tab.draft = self.is_draft_path(path);
        if !self.tab.draft {
            self.settings.mark_opened(path);
            self.settings_changed();
        }
        if notes_lost {
            self.set_status(
                format!(
                    "„{}“ wurde von einem anderen Programm neu geschrieben: Die Notizen \
                     sind sichtbar, lassen sich aber nicht mehr als Striche bearbeiten.",
                    display_name(path)
                ),
                true,
            );
        } else if changed_outside {
            self.set_status(
                format!(
                    "„{}“ wurde seit dem letzten Speichern in einem anderen Programm geändert. \
                     Vor dem Überschreiben fragt die App nach.",
                    display_name(path)
                ),
                false,
            );
        } else if outside == Outside::Merged {
            self.set_status(
                format!(
                    "„{}“ wurde in einem anderen Programm geändert – die Änderungen sind \
                     übernommen, deine Notizen bleiben bearbeitbar",
                    display_name(path)
                ),
                false,
            );
        } else if self.tab.foreign_pdf {
            self.set_status(
                "PDF geöffnet – Notizen werden beim Speichern direkt in diese PDF geschrieben",
                false,
            );
        }
        // Datei ist anderswo zum Schreiben gesperrt: nur lesen, nie dorthin speichern.
        if how == OpenAs::ReadOnly {
            crate::filelock::release(path);
            self.tab.read_only = true;
            self.set_status(
                "Schreibgeschützt geöffnet – Strg+S speichert unter einem neuen Namen",
                false,
            );
        }
    }

    /// Datei ist anderswo gesperrt: Kopie als Entwurf öffnen (Strg+S fragt nach dem Ort).
    fn open_copy(&mut self, path: &Path) {
        let dir = self.drafts_dir();
        let copied = std::fs::create_dir_all(&dir).and_then(|()| {
            // Lesen statt CopyFile: klappt auch, solange der andere Schreiber Lesen erlaubt.
            let target = copy_name(&dir, path);
            std::fs::read(path)
                .and_then(|bytes| std::fs::write(&target, bytes))
                .map(|()| target)
        });
        match copied {
            Ok(target) => self.open_file(&target),
            Err(e) => self.set_status(format!("Kopie fehlgeschlagen: {e}"), true),
        }
    }

    fn lock_prompt_ui(&mut self, ctx: &egui::Context) {
        let Some(path) = self.lock_prompt.clone() else {
            return;
        };
        let name = display_name(&path);
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("datei-gesperrt")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Datei wird gerade woanders bearbeitet");
            ui.label(format!(
                "„{name}“ ist in einem anderen Programm (oder einem zweiten Schreibapp-Fenster) \
                 zum Schreiben geöffnet. Damit keine Änderungen verloren gehen, kann die App \
                 sie nicht gleichzeitig bearbeiten."
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Schreibgeschützt öffnen").clicked() {
                    choice = Some(LockChoice::ReadOnly);
                }
                if ui.button("Als Kopie öffnen").clicked() {
                    choice = Some(LockChoice::Copy);
                }
                if ui.button("Abbrechen").clicked() || escape(ui) {
                    choice = Some(LockChoice::Cancel);
                }
            });
        });
        let Some(choice) = choice else {
            return;
        };
        self.lock_prompt = None;
        match choice {
            LockChoice::ReadOnly => self.begin_open(&path, OpenAs::ReadOnly),
            LockChoice::Copy => self.open_copy(&path),
            LockChoice::Cancel => {}
        }
    }

    /// Öffnet Dateien aus dem Explorer (Startparameter, Übergabe eines zweiten
    /// Starts, Ziehen ins Fenster). Schon offene Dateien werden nur angezeigt.
    pub(crate) fn open_paths(&mut self, paths: &[PathBuf]) {
        for p in paths {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            match ext.as_deref() {
                Some("pdf") => {}
                Some(e) if e == ink_format::EXTENSION => {}
                _ => {
                    self.set_status(
                        format!(
                            "„{}“: nur PDFs und Notizen (.snote) können geöffnet werden",
                            display_name(p)
                        ),
                        true,
                    );
                    continue;
                }
            }
            if !p.is_file() {
                self.set_status(format!("„{}“ gibt es nicht", p.display()), true);
                continue;
            }
            self.remember_dir(p);
            self.open_file(p);
        }
    }

    /// „Öffnen …“: Notizen und PDFs aus beliebigen Ordnern.
    pub(crate) fn open_dialog(&mut self) {
        let dialog = self
            .file_dialog()
            .add_filter("Notizen und PDFs", &[ink_format::EXTENSION, "pdf"])
            .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
            .add_filter("PDF", &["pdf"]);
        if let Some(path) = dialog.pick_file() {
            self.remember_dir(&path);
            self.open_file(&path);
        }
    }

    /// „PDF öffnen …“: die PDF wird an ihrem Ort bearbeitet.
    pub(crate) fn open_pdf_dialog(&mut self) {
        if let Some(path) = self.file_dialog().add_filter("PDF", &["pdf"]).pick_file() {
            self.remember_dir(&path);
            self.open_file(&path);
        }
    }

    /// Neues Dokument ohne Ort: Entwurf (mit Autosave und Absturzschutz);
    /// den Ort wählt man beim ersten Speichern.
    pub(crate) fn new_draft(&mut self) {
        let dir = self.drafts_dir();
        let name = crate::library::new_note_name();
        if self.create_note(Document::new(name.clone()), &dir, &name) {
            self.tab.draft = true;
            self.set_status(
                "Neue Notiz – beim ersten Speichern (Strg+S) wählst du den Ort",
                false,
            );
        }
    }

    /// Speicherauftrag für den aktiven Tab.
    pub(super) fn save_job(&self, file: PathBuf, seq: u64) -> SaveJob {
        self.save_job_for(&self.tab, file, seq)
    }

    pub(super) fn save_job_for(&self, tab: &super::DocTab, file: PathBuf, seq: u64) -> SaveJob {
        let backup_dir = self
            .settings
            .backups
            .then(|| self.library_root().map(|r| crate::library::backup_dir(&r)))
            .flatten()
            .filter(|_| !tab.draft);
        SaveJob {
            doc: tab.doc.clone(),
            file,
            seq,
            backup_dir,
            expect: tab.disk,
            originals_dir: (tab.foreign_pdf && self.settings.keep_pdf_original)
                .then(|| {
                    self.library_root()
                        .map(|r| crate::library::originals_dir(&r))
                })
                .flatten(),
        }
    }

    /// Speichert sofort (im Hintergrund). Mit `ask` an einem neuen Ort
    /// („Speichern unter“); das Dokument wird danach dort weitergeführt.
    /// Entwürfe fragen immer nach dem Ort.
    pub(crate) fn save(&mut self, ask: bool) -> bool {
        if self.tab.is_placeholder() {
            return false;
        }
        if (ask || self.tab.draft || self.tab.read_only) && !self.save_as_dialog() {
            return false;
        }
        self.finish_edits();
        self.tab.save_block = SaveBlock::None;
        self.tab.announce_save = true;
        self.save_now();
        true
    }

    /// Wartet auf laufende Speicheraufträge und übernimmt deren Ergebnisse.
    /// Nötig, bevor eine Datei umbenannt, verschoben oder weggelegt wird.
    pub(crate) fn settle_saves(&mut self) {
        self.storage.flush();
        self.handle_storage_events();
    }

    /// Speichert den Tab `i` vor dem Schließen. Das Ergebnis wird in
    /// `closing` abgewartet; ist Speichern gerade nicht möglich, entsteht
    /// sofort eine Kopie im Speicherordner.
    pub(super) fn save_closing(&mut self, i: usize) {
        if let Some(t) = self.tab_mut(i) {
            t.doc.title = t.title();
        }
        let Some(t) = self.tab_ref(i) else { return };
        if !t.dirty && !t.saving {
            return;
        }
        let (Some(path), Some(j)) = (t.path.clone(), &t.journal) else {
            return;
        };
        let (key, seq) = (j.key, j.seq);
        let job = self.save_job_for(t, path.clone(), seq);
        if t.read_only || t.save_block == SaveBlock::Paused {
            self.rescue_closed(key, job, &SaveError::Conflict);
            return;
        }
        if t.dirty {
            self.storage.save(key, self.save_job_for(t, path, seq));
        }
        self.closing.push(ClosingSave { key, job });
    }

    /// Ein geschlossener Tab ließ sich nicht speichern: Kopie anlegen und melden.
    fn rescue_closed(&mut self, key: u64, job: SaveJob, error: &SaveError) {
        let name = display_name(&job.file);
        if let Some(copy) = self.rescue_copy(job) {
            if journal_useless_after_rescue(error) {
                self.storage.discard_closed(key);
            }
            self.set_status(
                format!(
                    "„{name}“ konnte nicht gespeichert werden. Deine Änderungen liegen in {}",
                    copy.display()
                ),
                true,
            );
            self.library.refresh();
        } else {
            self.set_status(
                format!(
                    "„{name}“ konnte nicht gespeichert werden. Der Absturzschutz bleibt erhalten."
                ),
                true,
            );
        }
    }

    /// Fragt nach Ort und Format (Notiz oder PDF) und stellt den Tab dorthin um.
    fn save_as_dialog(&mut self) -> bool {
        let current = self.tab.path.clone();
        let kind = current.as_deref().map_or(FileKind::Note, docfile::kind_of);
        let note = ("Schreibapp-Notiz", ink_format::EXTENSION);
        let pdf = ("PDF mit Notizen", "pdf");
        let (first, second) = match kind {
            FileKind::Pdf => (pdf, note),
            FileKind::Note => (note, pdf),
        };
        let start = if self.tab.draft {
            self.library_root()
        } else {
            current
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter(first.0, &[first.1])
            .add_filter(second.0, &[second.1])
            .set_file_name(format!("{}.{}", self.tab.title(), first.1));
        if let Some(dir) = start
            .filter(|d| d.is_dir())
            .or_else(|| self.settings.last_dir.clone().filter(|d| d.is_dir()))
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut p) = dialog.save_file() else {
            return false;
        };
        if p.extension().is_none() {
            p.set_extension(first.1);
        }
        self.remember_dir(&p);
        if self
            .tab_index_of(&p)
            .is_some_and(|i| Some(i) != self.active_tab)
        {
            self.set_status(
                "Diese Datei ist bereits in einem anderen Tab geöffnet",
                true,
            );
            return false;
        }
        if current.as_ref() != Some(&p)
            && p.exists()
            && let Err(e) = crate::filelock::acquire(&p)
        {
            self.set_status(format!("Dort kann nicht gespeichert werden: {e}"), true);
            return false;
        }
        if current.as_ref() != Some(&p) {
            if let Some(old) = &current {
                crate::filelock::release(old);
            }
            self.tab.read_only = false;
            // Eine bestehende Datei hat der Dialog schon zum Überschreiben bestätigt.
            self.tab.disk = docfile::stamp(&p);
            self.tab.seen = self.tab.disk;
            self.tab.foreign_pdf = docfile::kind_of(&p) == FileKind::Pdf
                && p.exists()
                && !self.settings.file_stamps.contains_key(&key_of(&p));
            if self.tab.draft {
                self.tab.old_draft = current;
                self.tab.draft = false;
            }
            self.tab.path = Some(p.clone());
            self.tab.doc.title = self.tab.title();
            self.settings.mark_opened(&p);
            self.settings_changed();
            self.remember_tabs();
        }
        true
    }

    /// Ergebnis eines Speicherauftrags.
    pub(super) fn on_saved(
        &mut self,
        key: u64,
        seq: u64,
        file: &Path,
        result: Result<Stamp, SaveError>,
    ) {
        if let Some(at) = self.closing.iter().position(|c| c.key == key) {
            let done = self.closing.get(at).is_some_and(|c| seq >= c.job.seq);
            if done {
                let c = self.closing.swap_remove(at);
                if let Err(e) = &result {
                    self.rescue_closed(key, c.job, e);
                }
            }
            if result.is_err() {
                return;
            }
        }
        let idx = self.tab_index_by_key(key);
        let session = self.storage.session.clone();
        let mut announce = false;
        match result {
            Ok(stamp) => {
                tracing::debug!(?file, seq, "gespeichert");
                if let Some(t) = idx.and_then(|i| self.tab_mut(i)) {
                    t.saving = false;
                    if t.path.as_deref() == Some(file) {
                        if let Err(e) = crate::filelock::acquire(file) {
                            tracing::warn!(?file, "Datei nicht gesperrt: {e}");
                        }
                        t.disk = Some(stamp);
                        t.seen = Some(stamp);
                        t.marker = Some(ink_format::SaveMarker { session, seq });
                        announce = std::mem::take(&mut t.announce_save);
                        t.foreign_pdf = false;
                        t.save_block = SaveBlock::None;
                        if let Some(old) = t.old_draft.take() {
                            crate::filelock::release(&old);
                            let _ = std::fs::remove_file(old);
                        }
                    }
                }
                if !self.is_draft_path(file) {
                    self.settings.remember_stamp(file, stamp);
                    self.settings_changed();
                }
                if announce {
                    self.set_status(format!("Gespeichert in {}", file.display()), false);
                }
                self.library.refresh();
            }
            Err(error) => {
                let name = display_name(file);
                let block = match &error {
                    SaveError::Locked(_) => SaveBlock::RetryAt(Instant::now() + LOCKED_RETRY),
                    SaveError::Other(_) => SaveBlock::RetryAt(Instant::now() + ERROR_RETRY),
                    _ => SaveBlock::Paused,
                };
                let Some(t) = idx.and_then(|i| self.tab_mut(i)) else {
                    self.set_status(format!("„{name}“ nicht gespeichert: {error}"), true);
                    return;
                };
                t.saving = false;
                t.dirty = true;
                if t.path.as_deref() != Some(file) {
                    // Inzwischen umbenannt oder unter neuem Namen gespeichert:
                    // Am neuen Ort wird ohnehin noch gespeichert.
                    return;
                }
                t.save_block = block;
                match &error {
                    SaveError::Locked(_) => self.set_status(
                        format!(
                            "„{name}“ ist in einem anderen Programm geöffnet. Deine Änderungen sind \
                             sicher; neuer Versuch in {} s.",
                            LOCKED_RETRY.as_secs()
                        ),
                        true,
                    ),
                    SaveError::Other(e) => self.set_status(
                        format!("Speichern von „{name}“ fehlgeschlagen: {e}"),
                        true,
                    ),
                    _ => {
                        self.set_status(format!("„{name}“ nicht gespeichert: {error}"), true);
                        self.ask_save_problem(key, file, error);
                    }
                }
            }
        }
    }

    /// Zeigt die Rückfrage zu einem Speicherproblem.
    pub(super) fn ask_save_problem(&mut self, key: u64, file: &Path, error: SaveError) {
        self.save_problem = Some(SaveProblem {
            key,
            file: file.to_path_buf(),
            error,
        });
    }

    /// Ordner für frühere Fassungen von `file` (`None`: Backups sind aus).
    fn versions_dir(&self, file: &Path) -> Option<PathBuf> {
        let root = self.library_root().filter(|_| self.settings.backups)?;
        Some(crate::library::backup_dir(&root).join(file.file_stem()?))
    }

    /// Hebt die ungespeicherte Fassung des aktiven Tabs bei den Backups auf,
    /// bevor der Stand der Datei sie ersetzt.
    fn keep_own_version(&mut self, file: &Path) {
        let Some(dir) = self.versions_dir(file) else {
            return;
        };
        let seq = self.tab.journal.as_ref().map_or(0, |j| j.seq);
        let when = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let ext = file.extension().unwrap_or_default().to_string_lossy();
        let target = dir.join(format!("{} {when}.{ext}", self.tab.title()));
        let job = SaveJob {
            expect: None,
            backup_dir: None,
            originals_dir: None,
            ..self.save_job(target, seq)
        };
        let kept = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|()| docfile::write(&job, None, None, &mut None).map_err(|e| e.to_string()));
        if let Err(e) = kept {
            tracing::warn!(?file, "Eigene Fassung nicht aufgehoben: {e}");
        }
    }

    fn tab_index_by_key(&self, key: u64) -> Option<usize> {
        (0..self.tabs.len()).find(|&i| {
            self.tab_ref(i)
                .and_then(|t| t.journal.as_ref())
                .is_some_and(|j| j.key == key)
        })
    }

    /// Schließen eines Tabs: Entwürfe mit Inhalt fragen vorher nach.
    pub(crate) fn close_tab(&mut self, i: usize) {
        if Some(i) == self.active_tab {
            // Ein offenes Textfeld zählt zum Inhalt.
            self.finish_edits();
        }
        let Some(t) = self.tab_ref(i) else {
            return;
        };
        if t.draft {
            let empty = t.doc.pages.len() == 1 && t.doc.pages.iter().all(|p| p.item_count() == 0);
            let key = t.journal.as_ref().map(|j| j.key);
            let path = t.path.clone();
            if !empty && let Some(k) = key {
                self.draft_close.get_or_insert(k);
                return;
            }
            self.close_tab_now(i, true);
            // Ein noch laufendes Autosave würde den gelöschten Entwurf neu anlegen.
            self.settle_saves();
            if let Some(p) = path {
                let _ = std::fs::remove_file(p);
            }
            return;
        }
        self.close_tab_now(i, false);
    }

    /// Dialoge zu Speicherproblemen und zum Schließen von Entwürfen.
    pub(crate) fn file_dialogs_ui(&mut self, ctx: &egui::Context) {
        self.save_problem_ui(ctx);
        self.draft_close_ui(ctx);
        self.lock_prompt_ui(ctx);
    }

    fn save_problem_ui(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.save_problem else {
            return;
        };
        let name = display_name(&p.file);
        let folder_exists = p.file.parent().is_some_and(Path::is_dir);
        let (title, text) = match &p.error {
            SaveError::Conflict => (
                "Datei wurde extern geändert",
                format!(
                    "„{name}“ wurde geändert, seit du sie hier geöffnet hast (z. B. in einem \
                     anderen Programm oder per OneDrive). Überschreiben behält deine Fassung, \
                     „Datei neu laden“ die aus dem Ordner."
                ),
            ),
            SaveError::Missing => (
                "Datei nicht gefunden",
                format!(
                    "„{name}“ wurde verschoben oder gelöscht ({}). Wähle einen neuen Speicherort.",
                    p.file.display()
                ),
            ),
            SaveError::ReadOnly(e) => (
                "Keine Schreibrechte",
                format!(
                    "In {} darf nicht gespeichert werden ({e}). Speichere an einem anderen Ort.",
                    p.file
                        .parent()
                        .map_or_else(String::new, |d| d.display().to_string())
                ),
            ),
            SaveError::Locked(e) | SaveError::Other(e) => ("Speichern fehlgeschlagen", e.clone()),
        };
        let conflict = matches!(p.error, SaveError::Conflict);
        let missing = matches!(p.error, SaveError::Missing);
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("speicher-problem")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(title);
            ui.label(text);
            ui.weak("Nichts geht verloren: Die Änderungen bleiben offen und im Absturzschutz.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Speichern unter …").clicked() {
                    choice = Some(ProblemChoice::SaveAs);
                }
                if conflict && ui.button("Überschreiben").clicked() {
                    choice = Some(ProblemChoice::Overwrite);
                }
                if conflict && ui.button("Datei neu laden").clicked() {
                    choice = Some(ProblemChoice::TakeFile);
                }
                if missing && folder_exists && ui.button("Am alten Ort neu anlegen").clicked() {
                    choice = Some(ProblemChoice::Recreate);
                }
                if ui.button("Später").clicked() || escape(ui) {
                    choice = Some(ProblemChoice::Later);
                }
            });
        });
        let Some(choice) = choice else {
            return;
        };
        let Some(p) = self.save_problem.take() else {
            return;
        };
        let Some(i) = self.tab_index_by_key(p.key) else {
            return;
        };
        self.activate(i);
        match choice {
            ProblemChoice::TakeFile => {
                self.finish_edits();
                self.keep_own_version(&p.file);
                self.begin_open(&p.file, OpenAs::Discard);
            }
            ProblemChoice::Overwrite | ProblemChoice::Recreate => {
                // Die fremde Fassung bleibt bei den Backups.
                if p.file.exists()
                    && let Some(dir) = self.versions_dir(&p.file)
                    && let Some(backups) = dir.parent()
                    && let Err(e) = crate::storage::backup(&p.file, backups)
                {
                    tracing::warn!("Fremde Fassung nicht aufgehoben: {e}");
                }
                self.tab.disk = None;
                self.tab.save_block = SaveBlock::None;
                self.save_now();
            }
            ProblemChoice::SaveAs => {
                if self.save_as_dialog() {
                    self.tab.save_block = SaveBlock::None;
                    self.save_now();
                }
            }
            ProblemChoice::Later => self.set_status(
                "Nicht gespeichert – Strg+S versucht es erneut, Strg+Umschalt+S speichert woanders",
                false,
            ),
        }
    }

    fn draft_close_ui(&mut self, ctx: &egui::Context) {
        let Some(key) = self.draft_close else {
            return;
        };
        let Some(i) = self.tab_index_by_key(key) else {
            self.draft_close = None;
            return;
        };
        let name = self
            .tab_ref(i)
            .map(super::DocTab::title)
            .unwrap_or_default();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("entwurf-schliessen")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading("Neue Notiz speichern?");
            ui.label(format!("„{name}“ hat noch keinen Speicherort."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Speichern unter …").clicked() {
                    choice = Some(DraftChoice::SaveAs);
                }
                if ui.button("Verwerfen").clicked() {
                    choice = Some(DraftChoice::Discard);
                }
                if ui.button("Abbrechen").clicked() || escape(ui) {
                    choice = Some(DraftChoice::Cancel);
                }
            });
        });
        let Some(choice) = choice else {
            return;
        };
        self.draft_close = None;
        match choice {
            DraftChoice::SaveAs => {
                self.activate(i);
                self.save(true);
            }
            DraftChoice::Discard => {
                let path = self.tab_ref(i).and_then(|t| t.path.clone());
                self.close_tab_now(i, true);
                self.settle_saves();
                if let Some(p) = path {
                    let _ = std::fs::remove_file(p);
                }
            }
            DraftChoice::Cancel => {}
        }
    }

    /// Notfall beim Beenden: Konnte nicht an den Ursprungsort gespeichert
    /// werden, landet eine Kopie im Standardordner.
    pub(super) fn rescue_copy(&mut self, job: SaveJob) -> Option<PathBuf> {
        let root = self.library_root()?;
        if let Err(e) = std::fs::create_dir_all(&root) {
            tracing::warn!(?root, "Speicherordner nicht verfügbar: {e}");
        }
        let stem = job
            .file
            .file_stem()
            .map_or_else(|| "Notiz".into(), |s| s.to_string_lossy().into_owned());
        let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M");
        let ext = job
            .file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(ink_format::EXTENSION)
            .to_owned();
        let target = crate::library::unique_path(&root, &format!("{stem} (Kopie {stamp})"), &ext);
        let mut engine = None;
        let job = SaveJob {
            file: target.clone(),
            expect: None,
            originals_dir: None,
            backup_dir: None,
            ..job
        };
        docfile::write(&job, None, None, &mut engine).ok()?;
        // Die Bibliothek zeigt nur Notizen; so steht auch eine PDF-Kopie dort
        // unter „Zuletzt geöffnet“.
        self.settings.mark_opened(&target);
        self.settings_changed();
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_file_twice_finds_the_open_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("OneDrive - Uni").join("Übungen");
        std::fs::create_dir_all(dir.join("x")).unwrap();
        let a = dir.join("Blatt 1.pdf");
        let b = dir.join("Blatt 2.snote");
        std::fs::write(&a, b"%PDF").unwrap();
        std::fs::write(&b, b"x").unwrap();
        let open = [None, Some(b.as_path()), Some(a.as_path())];
        assert_eq!(find_open(&open, &a), Some(2));
        let detour = dir.join("x").join("..").join("Blatt 1.pdf");
        assert_eq!(find_open(&open, &detour), Some(2));
        if cfg!(windows) {
            let upper = PathBuf::from(a.to_string_lossy().to_uppercase());
            assert_eq!(find_open(&open, &upper), Some(2));
        }
        assert_eq!(find_open(&open, &dir.join("Blatt 3.pdf")), None);
    }

    #[test]
    fn copies_get_free_names() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Skript.pdf");
        assert_eq!(
            copy_name(tmp.path(), &src),
            tmp.path().join("Skript (Kopie).pdf")
        );
        std::fs::write(tmp.path().join("Skript (Kopie).pdf"), b"").unwrap();
        assert_eq!(
            copy_name(tmp.path(), &src),
            tmp.path().join("Skript (Kopie 2).pdf")
        );
    }
}

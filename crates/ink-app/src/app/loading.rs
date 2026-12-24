//! Laden im Hintergrund: große Dateien öffnen und große Bilder aufbereiten,
//! ohne dass die Oberfläche steht.
//!
//! Kleines ist weiterhin sofort da: Auf das Ergebnis wird erst kurz gewartet
//! ([`GRACE`]). Dauert es länger, läuft die App weiter und das Ergebnis wird
//! übernommen, sobald gerade nicht geschrieben oder gezogen wird.

use super::SchreibApp;
use crate::docfile::{self, Loaded, Stamp};
use crate::images::Prepared;
use crossbeam_channel::{Receiver, RecvTimeoutError, TryRecvError};
use egui::Pos2;
use ink_core::Point;
use ink_core::asset::Asset;
use ink_core::id::PageId;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// So lange wartet die Oberfläche auf ein Ergebnis, bevor sie weiterläuft.
const GRACE: Duration = Duration::from_millis(80);
/// Abstand, in dem nach fertigen Ergebnissen gesehen wird.
const POLL: Duration = Duration::from_millis(50);

/// Als was eine Datei geöffnet wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenAs {
    /// Tab zum Bearbeiten (die Datei ist schon gesperrt).
    Edit,
    /// Schreibgeschützter Tab.
    ReadOnly,
    /// Schwebendes Dokument.
    Float,
    /// Schon offen, außerhalb der App geändert: neuen Stand übernehmen.
    Refresh,
    /// Wie `Refresh`, ungespeicherte Änderungen im Tab verfallen.
    Discard,
}

type LoadResult = Result<(Loaded, Option<Stamp>), String>;

/// Eine Datei, die gerade geladen wird.
pub(crate) struct Opening {
    path: PathBuf,
    how: OpenAs,
    rx: Receiver<LoadResult>,
}

type ImageResult = Result<(Asset, [u32; 2]), String>;

/// Ein Bild, das gerade aufbereitet wird. Es gehört immer zum aktiven Tab:
/// Vor einem Tabwechsel wird es eingefügt ([`SchreibApp::settle_inserts`]).
pub(crate) struct Inserting {
    /// Seite und Stelle beim Einfügen (dazwischen kann gescrollt worden sein).
    target: Option<(PageId, Point)>,
    pt_per_px: f32,
    /// Meldung nach dem Einfügen (statt „Bild eingefügt“).
    done: Option<String>,
    rx: Receiver<ImageResult>,
}

/// Führt `job` in einem eigenen Thread aus. Lässt sich keiner starten oder
/// bricht er ab, meldet der Empfänger „getrennt“.
fn in_background<T: Send + 'static>(
    name: &str,
    job: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let started = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let _ = tx.send(job());
        });
    if let Err(e) = started {
        tracing::error!("Hintergrund-Thread „{name}“ startet nicht: {e}");
    }
    rx
}

fn aborted<T>() -> Result<T, String> {
    Err("Vorgang abgebrochen".to_owned())
}

/// Ergebnis nach kurzem Warten; `None`: Es dauert noch.
fn wait_briefly<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.recv_timeout(GRACE) {
        Ok(r) => Some(r),
        Err(RecvTimeoutError::Timeout) => None,
        Err(RecvTimeoutError::Disconnected) => Some(aborted()),
    }
}

/// Ergebnis ohne Warten; `None`: Es dauert noch.
fn ready<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(aborted()),
    }
}

impl SchreibApp {
    /// Lädt `path` und zeigt die Datei, sobald sie da ist.
    pub(super) fn begin_open(&mut self, path: &Path, how: OpenAs) {
        if self.opening.iter().any(|o| o.path == path && o.how == how) {
            return;
        }
        let file = path.to_path_buf();
        let quiet = how == OpenAs::Refresh;
        let before = self
            .tab_index_of(path)
            .and_then(|i| self.tab_ref(i))
            .and_then(|t| t.seen);
        let rx = in_background("oeffnen", move || {
            // Stand vor dem Lesen: Ändert sich die Datei währenddessen, fällt es beim Speichern auf.
            let stamp = docfile::stamp(&file);
            let loaded = match how {
                OpenAs::Refresh | OpenAs::Discard => docfile::load_changed(&file, before),
                OpenAs::Edit | OpenAs::ReadOnly | OpenAs::Float => docfile::load(&file, None),
            };
            loaded.map(|l| (l, stamp))
        });
        // Reihenfolge einhalten: Nur warten, wenn nichts anderes vorher dran ist.
        if self.opening.is_empty()
            && let Some(result) = wait_briefly(&rx)
        {
            self.finish_open(path, how, result);
            return;
        }
        if !quiet {
            self.set_status(
                format!("Öffne „{}“ …", super::file_name_of(path, "Datei")),
                false,
            );
        }
        self.opening.push(Opening {
            path: path.to_path_buf(),
            how,
            rx,
        });
    }

    /// Wartet auf alle Dateien, die gerade geöffnet werden. Nötig, bevor
    /// Dateien umbenannt, verschoben oder weggelegt werden.
    pub(crate) fn settle_openings(&mut self) {
        for o in std::mem::take(&mut self.opening) {
            let result = o.rx.recv().unwrap_or_else(|_| aborted());
            self.finish_open(&o.path, o.how, result);
        }
    }

    fn finish_open(&mut self, path: &Path, how: OpenAs, result: LoadResult) {
        let own_message = self
            .status
            .as_ref()
            .is_some_and(|(m, ..)| m.starts_with("Öffne „"));
        if own_message {
            self.status = None;
        }
        match result {
            Ok((loaded, stamp)) => match how {
                OpenAs::Refresh => self.refresh_tab(path, loaded, stamp, false),
                OpenAs::Discard => self.refresh_tab(path, loaded, stamp, true),
                _ => self.show_loaded(path, how, loaded, stamp),
            },
            Err(e) if how == OpenAs::Refresh => self.refresh_failed(path, &e),
            Err(e) => {
                if how == OpenAs::Edit && self.tab_index_of(path).is_none() {
                    crate::filelock::release(path);
                }
                self.set_status(format!("Öffnen fehlgeschlagen: {e}"), true);
            }
        }
    }

    /// Bereitet ein Bild mit `prepare` auf und fügt es bei `at` (Bildschirm)
    /// oder in der Mitte der Ansicht ein.
    pub(super) fn begin_insert(
        &mut self,
        name: String,
        at: Option<Pos2>,
        pt_per_px: f32,
        done: Option<String>,
        prepare: impl FnOnce() -> Result<Prepared, String> + Send + 'static,
    ) {
        let target = self
            .insert_target(at)
            .and_then(|(i, pt)| self.tab.doc.pages.get(i).map(|p| (p.id, pt)));
        let rx = in_background("bild", move || {
            // Auch die Prüfsumme des Bildes entsteht hier.
            prepare().map(|p| (Asset::new(p.kind, name, p.data), p.px))
        });
        let ins = Inserting {
            target,
            pt_per_px,
            done,
            rx,
        };
        if self.inserting.is_empty()
            && let Some(result) = wait_briefly(&ins.rx)
        {
            self.finish_insert(ins, result);
            return;
        }
        self.set_status("Bild wird eingefügt …", false);
        self.inserting.push(ins);
    }

    /// Wartet auf Bilder, die noch aufbereitet werden, und fügt sie ein
    /// (vor Speichern, Tabwechsel und Beenden).
    pub(super) fn settle_inserts(&mut self) {
        for ins in std::mem::take(&mut self.inserting) {
            let result = ins.rx.recv().unwrap_or_else(|_| aborted());
            self.finish_insert(ins, result);
        }
    }

    fn finish_insert(&mut self, ins: Inserting, result: ImageResult) {
        match result {
            Ok((asset, px)) => {
                let target = ins.target.and_then(|(id, pt)| {
                    let i = self.tab.doc.pages.iter().position(|p| p.id == id)?;
                    Some((i, pt))
                });
                if self.insert_prepared(asset, px, target, ins.pt_per_px)
                    && let Some(msg) = ins.done
                {
                    self.set_status(msg, false);
                }
            }
            Err(e) => self.set_status(format!("Bild konnte nicht eingefügt werden: {e}"), true),
        }
    }

    /// Übernimmt fertige Ergebnisse, aber nie mitten in einem Strich.
    /// Einmal je Frame aufrufen.
    pub(super) fn poll_loading(&mut self, ctx: &egui::Context) {
        if self.opening.is_empty() && self.inserting.is_empty() {
            return;
        }
        let busy = self.editing() || ctx.input(|i| i.pointer.any_down());
        while !busy && let Some(result) = self.inserting.first().and_then(|i| ready(&i.rx)) {
            let ins = self.inserting.remove(0);
            self.finish_insert(ins, result);
        }
        while !busy && let Some(result) = self.opening.first().and_then(|o| ready(&o.rx)) {
            let o = self.opening.remove(0);
            self.finish_open(&o.path, o.how, result);
        }
        if !self.opening.is_empty() || !self.inserting.is_empty() {
            ctx.request_repaint_after(POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_jobs_are_ready_at_once_and_slow_ones_later() {
        let quick = in_background("test", || Ok::<_, String>(1));
        assert_eq!(wait_briefly(&quick), Some(Ok(1)));

        let (go, wait) = crossbeam_channel::bounded::<()>(1);
        let slow = in_background("test", move || {
            let _ = wait.recv();
            Ok::<_, String>(2)
        });
        assert_eq!(wait_briefly(&slow), None);
        assert_eq!(ready(&slow), None);
        let _ = go.send(());
        assert_eq!(slow.recv(), Ok(Ok(2)));
    }

    #[test]
    fn a_crashed_job_becomes_an_error() {
        let rx = in_background("test", || -> Result<i32, String> {
            std::panic::resume_unwind(Box::new("defekt"))
        });
        assert!(matches!(wait_briefly(&rx), Some(Err(_))));
        assert!(matches!(ready(&rx), Some(Err(_))));
    }
}

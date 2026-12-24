//! Meldungen mit Knopf: Was gerade gelöscht oder verschoben wurde, lässt sich
//! direkt aus der Meldung zurückholen, auch ohne Tastatur für Strg+Z.

use super::SchreibApp;
use super::paper_presets::CustomPaper;
use crate::settings::Preset;
use ink_core::Rgba;
use ink_core::id::DocumentId;
use std::path::PathBuf;

/// Was der Knopf in der Meldung zurücknimmt.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TakeBack {
    /// Der letzte Schritt in diesem Dokument, solange danach nichts geschah.
    Step { doc: DocumentId, revision: u64 },
    /// Gelöschte Stiftfarbe an ihrer alten Stelle.
    Color { at: usize, color: Rgba },
    /// Gelöschtes Preset an seiner alten Stelle.
    Preset { at: usize, preset: Box<Preset> },
    /// Gelöschte eigene Seitenvorlage an ihrer alten Stelle.
    Paper { at: usize, preset: Box<CustomPaper> },
    /// Verschobene oder weggelegte Notiz (auch Ordner) mit ihrem alten Pfad.
    File { now: PathBuf, before: PathBuf },
}

impl TakeBack {
    pub(crate) const fn label(&self) -> &'static str {
        match self {
            Self::Step { .. } => "Rückgängig",
            Self::Color { .. } | Self::Preset { .. } | Self::Paper { .. } | Self::File { .. } => {
                "Zurückholen"
            }
        }
    }
}

impl SchreibApp {
    /// Meldung mit Knopf, der `what` zurücknimmt.
    pub(crate) fn set_status_with(&mut self, msg: impl Into<String>, what: TakeBack) {
        self.set_status(msg, false);
        self.take_back = Some(what);
    }

    /// Meldung zum letzten Schritt im Dokument, mit „Rückgängig“.
    pub(crate) fn set_status_undo(&mut self, msg: impl Into<String>) {
        let what = TakeBack::Step {
            doc: self.tab.doc.id,
            revision: self.tab.history.revision(),
        };
        self.set_status_with(msg, what);
    }

    /// Der Knopf der gezeigten Meldung, falls er noch etwas bewirkt.
    pub(crate) fn take_back_label(&self) -> Option<&'static str> {
        let what = self.take_back.as_ref()?;
        if let TakeBack::Step { doc, revision } = what
            && (*doc != self.tab.doc.id || *revision != self.tab.history.revision())
        {
            return None;
        }
        Some(what.label())
    }

    pub(crate) fn take_back(&mut self) {
        self.status = None;
        match self.take_back.take() {
            Some(TakeBack::Step { .. }) => self.undo(),
            Some(TakeBack::Color { at, color }) => {
                let list = &mut self.settings.favorites;
                // Inzwischen neu gewählt? Dann stünde sie sonst doppelt da.
                if !list.contains(&color) {
                    list.insert(at.min(list.len()), color);
                    self.settings_changed();
                }
            }
            Some(TakeBack::Preset { at, preset }) => {
                let list = &mut self.settings.presets;
                list.insert(at.min(list.len()), *preset);
                self.settings_changed();
            }
            Some(TakeBack::File { now, before }) => {
                self.settle_openings();
                self.settle_saves();
                match crate::library::put_back(&now, &before) {
                    Ok(path) => self.path_moved(&now, &path),
                    Err(e) => self.set_status(format!("Zurückholen fehlgeschlagen: {e}"), true),
                }
                self.library.refresh();
                // Es kann auch ein Sticker gewesen sein: Ablage neu einlesen.
                if self.stickers.list.take().is_some() {
                    self.ensure_stickers();
                }
            }
            Some(TakeBack::Paper { at, preset }) => self.restore_paper_preset(at, *preset),
            None => {}
        }
    }
}

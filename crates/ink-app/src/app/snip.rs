//! Bildschirmausschnitt über das Windows-Snipping-Tool: Der Knopf startet den
//! Ausschnittmodus (`ms-screenclip:`), die App bleibt offen. Liegt beim
//! Zurückkehren ein neues Bild in der Zwischenablage (auch nach Win+Umschalt+S
//! oder dem oberen Stiftknopf), wird es an der sichtbaren Stelle eingefügt.

use super::SchreibApp;
use std::time::{Duration, Instant};

/// Eigenes Kopieren so kurz vor dem Fokusverlust zählt nicht als fremder Ausschnitt.
const OWN_COPY_WINDOW: Duration = Duration::from_secs(2);
/// So lange nach dem Start des Snipping Tools gilt die Rückkehr als „Ausschnitt fertig“.
const SNIP_SESSION: Duration = Duration::from_secs(120);
/// So lange wird nach der Rückkehr noch auf die Zwischenablage gewartet.
const CLIPBOARD_GRACE: Duration = Duration::from_millis(1500);
const CLIPBOARD_POLL: Duration = Duration::from_millis(100);

/// Beobachtet Fokus und Zwischenablage für das automatische Einfügen.
#[derive(Debug, Default)]
pub(crate) struct ClipWatch {
    /// Fokus im letzten Frame (`None` = noch kein Frame).
    focused: Option<bool>,
    /// Die App hatte schon einmal den Fokus.
    seen_focus: bool,
    /// Zählerstand der Zwischenablage beim Fokusverlust.
    seq_at_blur: Option<u32>,
    /// Die App hat selbst kurz vor dem Fokusverlust kopiert.
    own_copy_at_blur: bool,
    /// Letztes eigenes Kopieren in die System-Zwischenablage.
    pub(crate) last_own_copy: Option<Instant>,
    /// Bereits verarbeiteter Zählerstand (nicht doppelt einfügen).
    handled: Option<u32>,
    /// Wann die App das Snipping Tool gestartet hat.
    launched_at: Option<Instant>,
    /// Nach der Rückkehr bis hierhin auf ein Bild in der Zwischenablage warten.
    wait_until: Option<Instant>,
}

/// Eingaben der Entscheidung „Zwischenablage automatisch einfügen?“.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AutoPaste {
    pub(crate) enabled: bool,
    pub(crate) first_focus: bool,
    pub(crate) own_copy: bool,
    pub(crate) seq_at_blur: Option<u32>,
    pub(crate) seq_now: Option<u32>,
    pub(crate) handled: Option<u32>,
}

impl AutoPaste {
    /// Nur wenn sich die Zwischenablage seit dem Fokusverlust geändert hat,
    /// nicht beim ersten Fokus, nicht doppelt und nicht nach eigenem Kopieren.
    pub(crate) fn decide(self) -> bool {
        let changed = matches!((self.seq_at_blur, self.seq_now), (Some(a), Some(n)) if a != n);
        self.enabled
            && !self.first_focus
            && !self.own_copy
            && changed
            && self.handled != self.seq_now
    }
}

impl SchreibApp {
    /// Startet das Windows-Snipping-Tool im Ausschnittmodus. Die App bleibt offen.
    pub(crate) fn open_snipping_tool(&mut self) {
        if !cfg!(windows) {
            self.set_status("Das Snipping Tool gibt es nur unter Windows", true);
            return;
        }
        self.commit_stroke();
        self.end_erase();
        match std::process::Command::new("explorer.exe")
            .arg("ms-screenclip:")
            .spawn()
        {
            Ok(_) => self.clip_watch.launched_at = Some(Instant::now()),
            Err(e) => self.set_status(format!("Snipping Tool ließ sich nicht starten: {e}"), true),
        }
    }

    pub(crate) fn watch_clipboard(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        let w = &mut self.clip_watch;
        // Nach dem Snipping Tool kann die Zwischenablage erst kurz nach der
        // Rückkehr gefüllt sein: dann noch einen Moment weiter nachsehen.
        if focused
            && w.focused == Some(true)
            && let Some(until) = w.wait_until
        {
            if Instant::now() > until {
                w.wait_until = None;
            } else {
                let seq_now = ink_input::system::clipboard_sequence();
                if seq_now.is_some() && seq_now != w.seq_at_blur && seq_now != w.handled {
                    w.wait_until = None;
                    w.handled = seq_now;
                    self.insert_clipboard_snip(ctx);
                } else {
                    ctx.request_repaint_after(CLIPBOARD_POLL);
                }
                return;
            }
        }
        let Some(was) = w.focused.replace(focused) else {
            w.seen_focus = focused;
            return;
        };
        if was && !focused {
            w.seq_at_blur = ink_input::system::clipboard_sequence();
            w.own_copy_at_blur = w
                .last_own_copy
                .is_some_and(|t| t.elapsed() < OWN_COPY_WINDOW);
            return;
        }
        if was || !focused {
            return;
        }
        let first_focus = !w.seen_focus;
        w.seen_focus = true;
        let seq_now = ink_input::system::clipboard_sequence();
        let decision = AutoPaste {
            enabled: self.settings.snip_from_clipboard,
            first_focus,
            own_copy: w.own_copy_at_blur,
            seq_at_blur: w.seq_at_blur,
            seq_now,
            handled: w.handled,
        }
        .decide();
        let own_copy = w.own_copy_at_blur;
        w.own_copy_at_blur = false;
        if !decision {
            // Snipping Tool gestartet, Zwischenablage aber noch unverändert:
            // kurz weiter nachsehen (Abbrechen im Snipping Tool = nichts passiert).
            if w.launched_at.is_some_and(|t| t.elapsed() < SNIP_SESSION)
                && seq_now == w.seq_at_blur
                && !own_copy
                && self.settings.snip_from_clipboard
            {
                w.wait_until = Some(Instant::now() + CLIPBOARD_GRACE);
                ctx.request_repaint_after(CLIPBOARD_POLL);
            }
            return;
        }
        w.handled = seq_now;
        w.launched_at = None;
        self.insert_clipboard_snip(ctx);
    }

    /// Bild aus der Zwischenablage an der sichtbaren Stelle einfügen (volle Auflösung).
    fn insert_clipboard_snip(&mut self, ctx: &egui::Context) {
        if self.tab.is_placeholder() || self.show_library {
            return;
        }
        let Some((width, height, rgba)) = read_clipboard_image() else {
            return;
        };
        let pt_per_px = super::insert::PT_PER_PX / ctx.pixels_per_point().max(0.1);
        match crate::images::prepare_rgba(width, height, rgba) {
            Ok(p) => {
                if self.insert_prepared("Bildschirmausschnitt.png", p, None, pt_per_px) {
                    self.set_status(snip_status(self), false);
                }
            }
            Err(e) => self.set_status(
                format!("Ausschnitt konnte nicht eingefügt werden: {e}"),
                true,
            ),
        }
    }
}

/// „Bildschirmausschnitt eingefügt – Strg+Z macht es rückgängig“ (mit dem
/// tatsächlich belegten Kürzel).
fn snip_status(app: &SchreibApp) -> String {
    match crate::shortcuts::binding(&app.settings.shortcuts, crate::shortcuts::Action::Undo) {
        Some(b) => format!(
            "Bildschirmausschnitt eingefügt – {} macht es rückgängig",
            b.label()
        ),
        None => "Bildschirmausschnitt eingefügt".to_owned(),
    }
}

/// Bild aus der System-Zwischenablage (Breite, Höhe, RGBA); `None`, wenn keins da ist.
fn read_clipboard_image() -> Option<(u32, u32, Vec<u8>)> {
    let mut cb = arboard::Clipboard::new()
        .map_err(|e| tracing::warn!("Zwischenablage nicht verfügbar: {e}"))
        .ok()?;
    let img = cb.get_image().ok()?;
    let w = u32::try_from(img.width).ok()?;
    let h = u32::try_from(img.height).ok()?;
    Some((w, h, img.bytes.into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> AutoPaste {
        AutoPaste {
            enabled: true,
            first_focus: false,
            own_copy: false,
            seq_at_blur: Some(10),
            seq_now: Some(11),
            handled: None,
        }
    }

    #[test]
    fn auto_paste_only_when_clipboard_changed() {
        assert!(base().decide());
        assert!(
            !AutoPaste {
                seq_now: Some(10),
                ..base()
            }
            .decide()
        );
        // Ohne Zählerstand (andere Plattform) nie.
        assert!(
            !AutoPaste {
                seq_now: None,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                seq_at_blur: None,
                ..base()
            }
            .decide()
        );
    }

    #[test]
    fn auto_paste_respects_setting_first_focus_own_mode_and_duplicates() {
        assert!(
            !AutoPaste {
                enabled: false,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                first_focus: true,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                own_copy: true,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                handled: Some(11),
                ..base()
            }
            .decide()
        );
        // Ein älterer, schon eingefügter Stand hindert einen neuen nicht.
        assert!(
            AutoPaste {
                handled: Some(9),
                ..base()
            }
            .decide()
        );
    }
}

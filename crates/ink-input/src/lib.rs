//! Stifteingabe mit Druck, Neigung und Radierer-Erkennung.
//!
//! Auf Windows wird das Fenster der App per `SetWindowSubclass` erweitert und
//! die Pointer-API (`WM_POINTER*`, `GetPointerPenInfoHistory`) direkt
//! ausgewertet. Das liefert alle Zwischenpunkte mit Sub-Pixel-Genauigkeit,
//! Druck, Neigung sowie die Radierer-Rückseite des Stifts.
//!
//! Stift-Ereignisse über der Schreibfläche ([`PenInput::set_capture_rect`])
//! werden verbraucht, damit sie nicht zusätzlich als Maus-/Touch-Ereignisse
//! bei der UI ankommen. Außerhalb (Toolbar, Menüs) bedient der Stift die UI
//! wie gewohnt.
//!
//! Die Ereignisse landen in einem Kanal; die App holt sie beim nächsten Frame
//! mit [`PenInput::drain`] ab. Eingabe und Rendering sind damit entkoppelt.
//!
//! Auf anderen Plattformen liefert [`PenInput::attach`]
//! [`AttachError::Unsupported`]; die App nutzt dann die Ereignisse von egui.

pub mod convert;
pub mod memory;
pub mod system;
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

use crossbeam_channel::{Receiver, Sender};
use raw_window_handle::HasWindowHandle;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Phase eines Stiftpunkts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenPhase {
    /// Stift schwebt über dem Display (kein Kontakt).
    Hover,
    /// Erster Kontaktpunkt.
    Down,
    /// Weiterer Punkt mit Kontakt.
    Move,
    /// Stift abgehoben.
    Up,
    /// Eingabe vom System abgebrochen (z. B. Fokuswechsel).
    Cancel,
    /// Stift hat den Erfassungsbereich verlassen.
    Leave,
}

/// Ein Abtastpunkt des Stifts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenSample {
    pub pointer_id: u32,
    pub phase: PenPhase,
    /// Position im Client-Bereich des Fensters in physischen Pixeln (Sub-Pixel-genau).
    pub pos_px: [f32; 2],
    /// Normierter Druck `0..=1`; 0 im Schwebezustand.
    pub pressure: f32,
    /// `true`, wenn der Stift Druck meldet. Sonst ist `pressure` geschätzt (1.0 bei Kontakt).
    pub has_pressure: bool,
    /// Neigung in Grad, `-90..=90` (0 wenn unbekannt).
    pub tilt_x: i8,
    pub tilt_y: i8,
    /// Drehung in Grad `0..360` (0 wenn unbekannt).
    pub rotation: u16,
    /// Radierer-Rückseite aktiv (gedrückt oder umgedreht schwebend).
    pub eraser: bool,
    /// Seitentaste gedrückt.
    pub barrel: bool,
    /// Zeitstempel des Systems in Millisekunden.
    pub time_ms: u32,
    /// Zeitpunkt, zu dem die Fensterprozedur die Nachricht erhalten hat.
    pub received: std::time::Instant,
    /// Anzahl der Punkte, die mit derselben Nachricht kamen (zusammengefasste Events).
    pub batch: u16,
}

#[derive(Debug)]
pub enum AttachError {
    /// Plattform ohne natives Stift-Backend.
    Unsupported,
    /// Fenster-Handle nicht verfügbar oder kein Win32-Fenster.
    NoWindowHandle(String),
    /// Systemaufruf fehlgeschlagen.
    Os(String),
}

impl std::fmt::Display for AttachError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "kein natives Stift-Backend für diese Plattform"),
            Self::NoWindowHandle(e) => write!(f, "Fenster-Handle nicht verfügbar: {e}"),
            Self::Os(e) => write!(f, "Systemfehler: {e}"),
        }
    }
}

impl std::error::Error for AttachError {}

/// Mauszeiger über der Schreibfläche (nur mit nativem Backend wirksam).
///
/// Der Systemzeiger wird vom Betriebssystem an der jeweils aktuellsten
/// Position gezeichnet (Hardware-Cursor), unabhängig davon, wie schnell die
/// App rendert. Für die Radierer-Vorschau beim Schweben ist das die Variante
/// mit der geringsten Latenz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenCursor {
    /// Normaler Zeiger der UI.
    #[default]
    Default,
    /// Kein Zeiger (die App zeichnet selbst eine Vorschau).
    Hidden,
    /// Kreis mit diesem Durchmesser in physischen Pixeln.
    Circle { diameter_px: u32 },
}

impl PenCursor {
    /// Größter Kreis, der als Systemzeiger dargestellt wird.
    pub const MAX_DIAMETER_PX: u32 = 240;
}

/// Zustand, den sich App und Fenster-Hook teilen.
#[derive(Default)]
pub(crate) struct Shared {
    /// Bereich (Client-Pixel: x0, y0, x1, y1), in dem Stift-Kontakte verbraucht werden.
    capture_rect: Mutex<Option<[f32; 4]>>,
    /// Aussparungen im Capture-Bereich (offene Menüs über der Schreibfläche):
    /// dort bedient der Stift die Oberfläche wie eine Maus.
    capture_holes: Mutex<Vec<[f32; 4]>>,
    pen_in_range: AtomicBool,
    cursor: Mutex<PenCursor>,
    /// Neuester Punkt (für eine Vorschau mit der allerneuesten Position).
    latest: Mutex<Option<PenSample>>,
    /// Diagnose: WM_SETCURSOR-Nachrichten insgesamt / davon mit eigenem Zeiger beantwortet.
    pub(crate) setcursor_seen: AtomicU64,
    pub(crate) setcursor_applied: AtomicU64,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Shared {
    pub(crate) fn capture_contains(&self, p: [f32; 2]) -> bool {
        let rect = self.capture_rect.lock().map(|g| *g).unwrap_or(None);
        let inside =
            |[x0, y0, x1, y1]: [f32; 4]| p[0] >= x0 && p[0] < x1 && p[1] >= y0 && p[1] < y1;
        rect.is_some_and(inside)
            && !self
                .capture_holes
                .lock()
                .map(|h| h.iter().copied().any(inside))
                .unwrap_or(false)
    }

    pub(crate) fn set_in_range(&self, v: bool) {
        self.pen_in_range.store(v, Ordering::Relaxed);
    }

    pub(crate) fn set_latest(&self, s: PenSample) {
        if let Ok(mut g) = self.latest.lock() {
            *g = Some(s);
        }
    }

    pub(crate) fn cursor(&self) -> PenCursor {
        self.cursor.lock().map(|g| *g).unwrap_or_default()
    }
}

/// Wird nach neuen Stiftpunkten aufgerufen, um einen neuen Frame anzufordern.
pub type Waker = Box<dyn Fn() + Send + Sync>;

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Sink {
    pub(crate) tx: Sender<PenSample>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) waker: Waker,
}

/// Verbindung zum nativen Stift-Backend eines Fensters.
pub struct PenInput {
    rx: Receiver<PenSample>,
    shared: Arc<Shared>,
    #[cfg(windows)]
    _hook: windows::Hook,
}

impl PenInput {
    /// Hängt sich an das Fenster und beginnt, Stift-Ereignisse zu sammeln.
    #[allow(unused_variables)]
    pub fn attach(window: &impl HasWindowHandle, waker: Waker) -> Result<Self, AttachError> {
        #[cfg(windows)]
        {
            let (tx, rx) = crossbeam_channel::unbounded();
            let shared = Arc::new(Shared::default());
            let sink = Sink {
                tx,
                shared: Arc::clone(&shared),
                waker,
            };
            let hook = windows::Hook::install(window, sink)?;
            Ok(Self {
                rx,
                shared,
                _hook: hook,
            })
        }
        #[cfg(not(windows))]
        {
            Err(AttachError::Unsupported)
        }
    }

    /// Legt fest, wo Stift-Kontakte für die Schreibfläche verbraucht werden
    /// (Client-Pixel). `None` lässt alle Ereignisse zur UI durch.
    pub fn set_capture_rect(&self, rect: Option<[f32; 4]>) {
        if let Ok(mut g) = self.shared.capture_rect.lock() {
            *g = rect;
        }
    }

    /// Bereiche im Capture-Rechteck (Client-Pixel), in denen Stift-Kontakte
    /// trotzdem zur UI gehen, z. B. offene Menüs über der Schreibfläche.
    pub fn set_capture_holes(&self, holes: &[[f32; 4]]) {
        if let Ok(mut g) = self.shared.capture_holes.lock()
            && g.as_slice() != holes
        {
            g.clear();
            g.extend_from_slice(holes);
        }
    }

    /// Ist der Stift gerade in Reichweite des Displays? (Für Handflächenerkennung.)
    #[must_use]
    pub fn pen_in_range(&self) -> bool {
        self.shared.pen_in_range.load(Ordering::Relaxed)
    }

    /// Legt den Zeiger über der Schreibfläche fest. Gibt `true` zurück, wenn
    /// das Backend ihn darstellen kann (sonst muss die App selbst zeichnen).
    pub fn set_cursor(&self, cursor: PenCursor) -> bool {
        if let PenCursor::Circle { diameter_px } = cursor
            && (diameter_px == 0 || diameter_px > PenCursor::MAX_DIAMETER_PX)
        {
            return false;
        }
        let changed = match self.shared.cursor.lock() {
            Ok(mut g) => {
                let changed = *g != cursor;
                *g = cursor;
                changed
            }
            Err(_) => return false,
        };
        #[cfg(windows)]
        {
            if changed {
                self._hook.apply_cursor(&self.shared);
            }
            true
        }
        #[cfg(not(windows))]
        {
            let _ = changed;
            false
        }
    }

    /// Der zuletzt eingegangene Punkt (unabhängig davon, ob er schon abgeholt wurde).
    #[must_use]
    pub fn latest(&self) -> Option<PenSample> {
        self.shared.latest.lock().ok().and_then(|g| *g)
    }

    /// Diagnose: (WM_SETCURSOR gesehen, davon mit eigenem Zeiger beantwortet,
    /// Zustand des Systemzeigers: `Some((sichtbar, unterdrückt))` unter Windows).
    #[must_use]
    pub fn cursor_diagnostics(&self) -> (u64, u64, Option<(bool, bool)>) {
        let seen = self.shared.setcursor_seen.load(Ordering::Relaxed);
        let applied = self.shared.setcursor_applied.load(Ordering::Relaxed);
        #[cfg(windows)]
        let state = windows::system_cursor_state();
        #[cfg(not(windows))]
        let state = None;
        (seen, applied, state)
    }

    /// Alle seit dem letzten Aufruf eingegangenen Punkte in zeitlicher Reihenfolge.
    pub fn drain(&self) -> impl Iterator<Item = PenSample> + '_ {
        self.rx.try_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_rect_hit_test() {
        let s = Shared::default();
        assert!(!s.capture_contains([5.0, 5.0]));
        *s.capture_rect.lock().unwrap() = Some([0.0, 0.0, 10.0, 10.0]);
        assert!(s.capture_contains([5.0, 5.0]));
        assert!(!s.capture_contains([10.0, 5.0]));
        assert!(!s.capture_contains([-0.1, 5.0]));
        // Aussparung (offenes Menü): dort geht der Stift zur UI.
        s.capture_holes.lock().unwrap().push([2.0, 2.0, 4.0, 4.0]);
        assert!(!s.capture_contains([3.0, 3.0]));
        assert!(s.capture_contains([5.0, 5.0]));
    }

    #[cfg(not(windows))]
    #[test]
    fn attach_unsupported_off_windows() {
        struct NoWindow;
        impl HasWindowHandle for NoWindow {
            fn window_handle(
                &self,
            ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError>
            {
                Err(raw_window_handle::HandleError::Unavailable)
            }
        }
        assert!(matches!(
            PenInput::attach(&NoWindow, Box::new(|| {})),
            Err(AttachError::Unsupported)
        ));
    }
}

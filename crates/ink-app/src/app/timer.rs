//! Prüfungs-Timer: Countdown in der Werkzeugleiste.

use super::SchreibApp;
use std::time::{Duration, Instant};

/// Laufender oder pausierter Countdown.
pub(crate) struct ExamTimer {
    total: Duration,
    /// Endzeitpunkt, solange er läuft.
    end: Option<Instant>,
    /// Restzeit, solange er pausiert.
    paused: Duration,
    /// Ablauf wurde bereits gemeldet.
    announced: bool,
}

impl ExamTimer {
    fn new(total: Duration) -> Self {
        Self {
            total,
            end: Some(Instant::now() + total),
            paused: total,
            announced: false,
        }
    }

    fn remaining(&self) -> Duration {
        match self.end {
            Some(end) => end.saturating_duration_since(Instant::now()),
            None => self.paused,
        }
    }

    fn running(&self) -> bool {
        self.end.is_some()
    }

    fn toggle_pause(&mut self) {
        match self.end {
            Some(_) => {
                self.paused = self.remaining();
                self.end = None;
            }
            None => self.end = Some(Instant::now() + self.paused),
        }
    }

    fn add(&mut self, d: Duration) {
        self.total += d;
        match &mut self.end {
            Some(end) => *end += d,
            None => self.paused += d,
        }
        self.announced = false;
    }
}

/// „mm:ss“ bzw. „h:mm:ss“.
pub(crate) fn format_clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

impl SchreibApp {
    pub(crate) fn start_timer(&mut self, minutes: u32) {
        self.timer = Some(ExamTimer::new(Duration::from_secs(u64::from(minutes) * 60)));
        self.set_status(format!("Prüfungs-Timer: {minutes} Minuten"), false);
    }

    /// Menüeinträge zum Starten (im „⋯“-Menü).
    pub(crate) fn timer_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let mut started = false;
        crate::menu_ui::menu_button(ui, "Prüfungs-Timer", |ui| {
            for m in [10, 15, 30, 45, 60, 90, 120] {
                if ui.button(format!("{m} Minuten")).clicked() {
                    self.start_timer(m);
                    started = true;
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Eigene");
                ui.add(
                    egui::DragValue::new(&mut self.timer_custom_min)
                        .range(1..=600)
                        .suffix(" min"),
                );
                if ui.button("Start").clicked() {
                    self.start_timer(self.timer_custom_min);
                    started = true;
                }
            });
        });
        started
    }

    /// Anzeige rechts in der Werkzeugleiste (nur wenn ein Timer läuft).
    pub(crate) fn timer_widget(&mut self, ui: &mut egui::Ui) {
        let Some(t) = &mut self.timer else {
            return;
        };
        let left = t.remaining();
        let done = left.is_zero();
        let warn = !done && left < Duration::from_secs(5 * 60);
        let color = if done {
            egui::Color32::from_rgb(0xE5, 0x39, 0x35)
        } else if warn {
            egui::Color32::from_rgb(0xE3, 0x74, 0x00)
        } else {
            crate::theme::pal(ui).ink
        };
        let text = if done {
            "Zeit um!".to_owned()
        } else if t.running() {
            format_clock(left)
        } else {
            format!("{} (Pause)", format_clock(left))
        };
        let resp = ui
            .add(
                egui::Button::new(egui::RichText::new(text).color(color).strong().monospace())
                    .frame(false),
            )
            .on_hover_text(format!(
                "Prüfungs-Timer ({} gesamt) – antippen für Pause, +5 min, Stopp",
                format_clock(t.total)
            ));
        let mut stop = false;
        crate::menu_ui::menu(&resp, |ui| {
            if !done
                && ui
                    .button(if t.running() { "Pause" } else { "Fortsetzen" })
                    .clicked()
            {
                t.toggle_pause();
            }
            if ui.button("+5 Minuten").clicked() {
                t.add(Duration::from_secs(5 * 60));
                if t.end.is_none() && done {
                    t.toggle_pause();
                }
            }
            if ui.button("Timer beenden").clicked() {
                stop = true;
            }
        });
        let announce = done && !t.announced;
        if announce {
            t.announced = true;
        }
        if t.running() && !done {
            // Sekundengenau aktualisieren, ohne Dauer-Neuzeichnen.
            let next = Duration::from_millis(u64::from(left.subsec_millis()) + 20);
            ui.ctx().request_repaint_after(next);
        }
        if stop {
            self.timer = None;
        }
        if announce {
            self.set_status("Prüfungs-Timer: Die Zeit ist um.", true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_format_and_pause() {
        assert_eq!(format_clock(Duration::from_secs(65)), "01:05");
        assert_eq!(format_clock(Duration::from_secs(3725)), "1:02:05");
        let mut t = ExamTimer::new(Duration::from_secs(600));
        t.toggle_pause();
        assert!(!t.running());
        let left = t.remaining();
        assert!(left <= Duration::from_secs(600) && left > Duration::from_secs(598));
        t.add(Duration::from_secs(300));
        assert_eq!(t.remaining(), left + Duration::from_secs(300));
        t.toggle_pause();
        assert!(t.running());
    }
}

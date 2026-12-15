//! Diagnose der Eingabe-Latenz (Radierer-Vorschau).
//!
//! Aktivierung: Umgebungsvariable `SCHREIBAPP_LATENZ=1` (Datei neben der Exe)
//! oder `SCHREIBAPP_LATENZ=<Pfad>`. Ohne die Variable kostet das nichts.
//!
//! Protokoll (eine Zeile je Eintrag, Zeiten in ms seit Start):
//! - `E t recv phase x y batch ptime` – jedes Stift-Event, wenn die App es abholt
//!   (`recv` = Eingang in der Fensterprozedur, `batch` = Punkte pro Nachricht).
//! - `F t dt n age_newest age_used submit_prev mode x y cursor` – jeder Frame:
//!   Abstand zum letzten Frame, abgeholte Events, Alter des neuesten Events und
//!   der Kreisposition beim Zeichnen, Eingang→GPU-Übergabe des Vorframes,
//!   Vorschau-Art, Kreisposition, Zustand des Systemzeigers.
//! - `S …` – Zusammenfassung je Sekunde.

use ink_input::PenSample;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub struct LatencyLog {
    out: BufWriter<File>,
    pub path: PathBuf,
    start: Instant,
    last_frame: Option<Instant>,
    /// Zeitpunkt der GPU-Übergabe des letzten Frames (vom Renderer gesetzt).
    pub stamp: Arc<Mutex<Option<Instant>>>,
    /// Eingang des neuesten Events, das im letzten Frame verwendet wurde.
    prev_used_recv: Option<Instant>,
    frame_events: usize,
    newest_recv: Option<Instant>,
    sec: Window,
}

#[derive(Default)]
struct Window {
    start: Option<Instant>,
    events: usize,
    frames: usize,
    batches: usize,
    batch_sum: usize,
    age_sum: f64,
    age_max: f64,
    age_n: usize,
    submit_sum: f64,
    submit_max: f64,
    submit_n: usize,
    frame_dt_max: f64,
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

impl LatencyLog {
    /// Legt das Protokoll an, falls `SCHREIBAPP_LATENZ` gesetzt ist.
    pub fn from_env() -> Option<Self> {
        let v = std::env::var_os("SCHREIBAPP_LATENZ")?;
        let path = if v == "1" {
            let dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("."));
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            dir.join(format!("latenz-{stamp}.log"))
        } else {
            PathBuf::from(v)
        };
        let file = match File::create(&path) {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(%e, ?path, "Latenz-Protokoll kann nicht angelegt werden");
                return None;
            }
        };
        tracing::info!(?path, "Latenz-Protokoll aktiv");
        let mut log = Self {
            out: BufWriter::new(file),
            path,
            start: Instant::now(),
            last_frame: None,
            stamp: Arc::new(Mutex::new(None)),
            prev_used_recv: None,
            frame_events: 0,
            newest_recv: None,
            sec: Window::default(),
        };
        let _ = writeln!(
            log.out,
            "# E t recv phase x y batch ptime | F t dt n age_newest age_used submit_prev mode x y cursor"
        );
        Some(log)
    }

    fn t(&self, i: Instant) -> f64 {
        ms(i.saturating_duration_since(self.start))
    }

    pub fn header(&mut self, line: &str) {
        let _ = writeln!(self.out, "# {line}");
    }

    /// Ein abgeholtes Stift-Event.
    pub fn event(&mut self, s: &PenSample) {
        let now = Instant::now();
        let _ = writeln!(
            self.out,
            "E {:.2} {:.2} {:?} {:.1} {:.1} {} {}",
            self.t(now),
            self.t(s.received),
            s.phase,
            s.pos_px[0],
            s.pos_px[1],
            s.batch,
            s.time_ms
        );
        self.frame_events += 1;
        self.sec.events += 1;
        self.sec.batches += 1;
        self.sec.batch_sum += usize::from(s.batch);
        if self.newest_recv.is_none_or(|r| s.received > r) {
            self.newest_recv = Some(s.received);
        }
    }

    /// Ende eines Frames; `used` = Eingang des Events, dessen Position der Kreis nutzt.
    pub fn frame(
        &mut self,
        used: Option<Instant>,
        mode: &str,
        pos: Option<[f32; 2]>,
        cursor: &str,
    ) {
        let now = Instant::now();
        let dt = self.last_frame.map_or(0.0, |l| ms(now - l));
        self.last_frame = Some(now);
        // Übergabe an die GPU des vorigen Frames relativ zu dessen neuestem Event.
        let submit = match (self.stamp.lock().ok().and_then(|g| *g), self.prev_used_recv) {
            (Some(st), Some(r)) if st >= r => Some(ms(st - r)),
            _ => None,
        };
        let age_newest = self
            .newest_recv
            .map(|r| ms(now.saturating_duration_since(r)));
        let age_used = used.map(|r| ms(now.saturating_duration_since(r)));
        let f = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
        let (x, y) = pos.map_or((f64::NAN, f64::NAN), |p| (f64::from(p[0]), f64::from(p[1])));
        let _ = writeln!(
            self.out,
            "F {:.2} {dt:.2} {} {} {} {} {mode} {x:.1} {y:.1} {cursor}",
            self.t(now),
            self.frame_events,
            f(age_newest),
            f(age_used),
            f(submit),
        );
        self.prev_used_recv = used;
        let w = &mut self.sec;
        w.frames += 1;
        w.frame_dt_max = w.frame_dt_max.max(dt);
        if let Some(a) = age_used {
            w.age_sum += a;
            w.age_max = w.age_max.max(a);
            w.age_n += 1;
        }
        if let Some(sv) = submit {
            w.submit_sum += sv;
            w.submit_max = w.submit_max.max(sv);
            w.submit_n += 1;
        }
        self.frame_events = 0;
        self.newest_recv = None;
        let start = *w.start.get_or_insert(now);
        if now - start >= std::time::Duration::from_secs(1) {
            let secs = (now - start).as_secs_f64();
            let avg = |s: f64, n: usize| if n == 0 { 0.0 } else { s / n as f64 };
            let line = format!(
                "S events/s {:.0} | frames/s {:.0} | Punkte je Nachricht {:.2} | Alter Kreisposition beim Zeichnen avg {:.1} max {:.1} ms | Eingang→GPU-Übergabe avg {:.1} max {:.1} ms | längster Frame-Abstand {:.1} ms",
                w.events as f64 / secs,
                w.frames as f64 / secs,
                avg(w.batch_sum as f64, w.batches),
                avg(w.age_sum, w.age_n),
                w.age_max,
                avg(w.submit_sum, w.submit_n),
                w.submit_max,
                w.frame_dt_max,
            );
            let _ = writeln!(self.out, "{line}");
            let _ = self.out.flush();
            *w = Window {
                start: Some(now),
                ..Window::default()
            };
        }
    }
}

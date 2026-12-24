//! Strich-Replay: eine Seite Strich für Strich nachspielen (ohne Audio).
//!
//! Reine Ansicht: das Dokument bleibt unverändert. Die Reihenfolge ist die
//! Elementreihenfolge der Seite, die Dauer eines Strichs kommt aus den
//! Zeitstempeln seiner Punkte (`t_ms`). Fertige Striche landen über einen
//! eigenen [`ChunkedMesh`] auf der GPU (beim Vorwärtslaufen wird nur
//! angehängt), nur der gerade entstehende Strich wird pro Frame tesselliert.

use super::SchreibApp;
use crate::canvas::PageSlot;
use egui::{Rect, vec2};
use ink_core::document::Item;
use ink_core::mesh_cache::ChunkedMesh;
use ink_core::tessellate::{self, LayeredMesh, TessOptions};
use ink_core::{PageId, Stroke, StrokePoint};
use ink_render::{ChunkDraw, PageView};
use std::sync::Arc;
use std::time::Instant;

/// Pause zwischen zwei Strichen (ms Wiedergabezeit bei 1×).
pub(crate) const GAP_MS: u32 = 180;
/// Ein Strich dauert in der Wiedergabe mindestens/höchstens so lange.
pub(crate) const MIN_STROKE_MS: u32 = 60;
pub(crate) const MAX_STROKE_MS: u32 = 4000;
/// Ersatzdauer je Punkt für Striche ohne Zeitstempel (Formen, ältere Daten).
const FALLBACK_MS_PER_POINT: u32 = 6;
/// Wählbare Geschwindigkeiten.
pub(crate) const SPEEDS: [f32; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];

/// Echte Schreibdauer eines Strichs laut Zeitstempeln (0 = keine Zeitangaben).
fn recorded_ms(points: &[StrokePoint]) -> u32 {
    match (points.first(), points.last()) {
        (Some(a), Some(b)) => b.t_ms.saturating_sub(a.t_ms),
        _ => 0,
    }
}

/// Dauer eines Strichs in der Wiedergabe.
#[must_use]
pub(crate) fn stroke_duration(points: &[StrokePoint]) -> u32 {
    let rec = recorded_ms(points);
    let d = if rec > 0 {
        rec
    } else {
        u32::try_from(points.len())
            .unwrap_or(u32::MAX)
            .saturating_mul(FALLBACK_MS_PER_POINT)
    };
    d.clamp(MIN_STROKE_MS, MAX_STROKE_MS)
}

/// Wie viele Punkte eines Strichs nach `local` ms (Wiedergabezeit seit
/// Strichbeginn) gezeichnet sind. Überlange Striche laufen gerafft.
#[must_use]
pub(crate) fn points_at(points: &[StrokePoint], local: u32) -> usize {
    let dur = stroke_duration(points);
    if local >= dur {
        return points.len();
    }
    let rec = recorded_ms(points);
    if rec == 0 {
        // Gleichmäßig über die Dauer verteilt.
        let n = points.len() as u64 * u64::from(local) / u64::from(dur.max(1));
        return (n as usize + 1).min(points.len());
    }
    let t0 = points.first().map_or(0, |p| p.t_ms);
    let real = u64::from(local) * u64::from(rec) / u64::from(dur.max(1));
    let n = points
        .iter()
        .take_while(|p| u64::from(p.t_ms.saturating_sub(t0)) <= real)
        .count();
    n.max(1)
}

/// Zeitachse der Wiedergabe: Beginn und Dauer jedes Strichs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Timeline {
    starts: Vec<u32>,
    durations: Vec<u32>,
    total: u32,
}

/// Stand der Wiedergabe zu einem Zeitpunkt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Position {
    /// Vollständig gezeichnete Striche (die ersten `done`).
    pub done: usize,
    /// Gerade entstehender Strich: Index und Wiedergabezeit seit seinem Beginn.
    pub partial: Option<(usize, u32)>,
}

impl Timeline {
    #[must_use]
    pub(crate) fn new(durations: Vec<u32>) -> Self {
        let mut starts = Vec::with_capacity(durations.len());
        let mut t: u32 = 0;
        for (i, d) in durations.iter().enumerate() {
            if i > 0 {
                t = t.saturating_add(GAP_MS);
            }
            starts.push(t);
            t = t.saturating_add(*d);
        }
        Self {
            starts,
            durations,
            total: t,
        }
    }

    #[must_use]
    pub(crate) fn total(&self) -> u32 {
        self.total
    }

    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.starts.len()
    }

    /// Beginn des Strichs `i` (für „Strich vor/zurück“).
    #[must_use]
    pub(crate) fn start_of(&self, i: usize) -> u32 {
        self.starts.get(i).copied().unwrap_or(self.total)
    }

    /// Stand zum Zeitpunkt `t` (ms).
    #[must_use]
    pub(crate) fn at(&self, t: u32) -> Position {
        // Erster Strich, der nach `t` beginnt.
        let begun = self.starts.partition_point(|&s| s <= t);
        if begun == 0 {
            return Position {
                done: 0,
                partial: None,
            };
        }
        let i = begun - 1;
        let local = t - self.starts[i];
        if local >= self.durations[i] {
            Position {
                done: begun,
                partial: None,
            }
        } else {
            Position {
                done: i,
                partial: Some((i, local)),
            }
        }
    }
}

/// Netz des entstehenden Strichs und Lage seiner Seite.
pub(super) type WetDraw = (Arc<LayeredMesh>, PageView);

/// Laufende Wiedergabe.
pub(crate) struct Replay {
    page: usize,
    page_id: PageId,
    strokes: Vec<Stroke>,
    timeline: Timeline,
    /// Wiedergabezeit in ms.
    t: f64,
    playing: bool,
    speed: f32,
    last_tick: Option<Instant>,
    chunks: ChunkedMesh,
    /// Striche, die zuletzt in `chunks` übernommen wurden.
    synced: Option<usize>,
}

impl SchreibApp {
    /// Replay der aktuellen Seite starten.
    pub(crate) fn start_replay(&mut self) {
        self.commit_stroke();
        self.end_erase();
        let page_idx = self.tab.current_page;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let strokes: Vec<Stroke> = page
            .visible_items()
            .filter_map(Item::as_stroke)
            .cloned()
            .collect();
        if strokes.is_empty() {
            self.set_status("Auf dieser Seite gibt es keine Striche", true);
            return;
        }
        let timeline = Timeline::new(strokes.iter().map(|s| stroke_duration(&s.points)).collect());
        self.replay = Some(Replay {
            page: page_idx,
            page_id: page.id,
            strokes,
            timeline,
            t: 0.0,
            playing: true,
            speed: 1.0,
            last_tick: None,
            chunks: ChunkedMesh::default(),
            synced: None,
        });
    }

    pub(crate) fn stop_replay(&mut self) {
        self.replay = None;
    }

    /// Replay läuft: Schreiben ist aus, die Leiste liegt über der Fläche.
    pub(super) fn replay_active(&self) -> bool {
        self.replay.is_some()
    }

    /// Zeit fortschreiben (einmal pro Frame) und beenden, wenn die Seite weg ist.
    pub(super) fn replay_tick(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.replay else {
            return;
        };
        if self.tab.doc.pages.get(r.page).map(|p| p.id) != Some(r.page_id) {
            self.replay = None;
            return;
        }
        let now = Instant::now();
        if r.playing {
            if let Some(last) = r.last_tick {
                let dt = now.duration_since(last).as_secs_f64() * 1000.0;
                // Große Sprünge (Fenster im Hintergrund) nicht nachholen.
                r.t += dt.min(250.0) * f64::from(r.speed);
            }
            r.last_tick = Some(now);
            if r.t >= f64::from(r.timeline.total()) {
                r.t = f64::from(r.timeline.total());
                r.playing = false;
                r.last_tick = None;
            }
            ctx.request_repaint();
        } else {
            r.last_tick = None;
        }
    }

    /// Seite des Replays (deren gespeicherte Striche nicht gezeichnet werden).
    pub(super) fn replay_page(&self) -> Option<usize> {
        self.replay.as_ref().map(|r| r.page)
    }

    /// Blöcke der fertigen Striche und das Netz des entstehenden Strichs.
    pub(super) fn replay_draw(
        &mut self,
        slots: &[PageSlot],
    ) -> Option<(Vec<ChunkDraw>, Option<WetDraw>)> {
        let r = self.replay.as_mut()?;
        let pos = r.timeline.at(r.t as u32);
        if r.synced != Some(pos.done) {
            let done: Vec<&Stroke> = r.strokes.iter().take(pos.done).collect();
            r.chunks.sync(&done, &mut self.mesh_counter);
            r.synced = Some(pos.done);
        }
        let chunks = r
            .chunks
            .chunks()
            .iter()
            .map(|c| ChunkDraw {
                key: c.key,
                revision: c.revision,
                mesh: Arc::clone(&c.mesh),
            })
            .collect();
        let wet = pos.partial.and_then(|(i, local)| {
            let s = r.strokes.get(i)?;
            let slot = slots.get(r.page)?;
            let n = points_at(&s.points, local);
            let mut part = Stroke::new(s.style.clone());
            part.points = s.points[..n].to_vec();
            let mut mesh = LayeredMesh::default();
            tessellate::tessellate_stroke(&mut mesh, &part, TessOptions::default());
            Some((
                Arc::new(mesh),
                PageView {
                    origin: self.tab.camera.page_origin_in_canvas(slot),
                    zoom: self.tab.camera.zoom,
                },
            ))
        });
        Some((chunks, wet))
    }

    /// Schwebende Leiste: Abspielen/Pause, Schieber, Geschwindigkeit, Beenden.
    pub(super) fn replay_bar(&mut self, ctx: &egui::Context, canvas: Rect) {
        if self.replay.is_none() {
            return;
        }
        let p = crate::theme::palette(ctx);
        let mut close = false;
        let width = (canvas.width() - 48.0).clamp(280.0, 640.0);
        let bar = egui::Area::new(egui::Id::unique("strich_replay"))
            .anchor(egui::Align2::CENTER_BOTTOM, self.bottom.offset(24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::theme::float_frame(p)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        let Some(r) = &mut self.replay else {
                            return;
                        };
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.strong("Replay");
                            let total = r.timeline.total();
                            let at_end = r.t as u32 >= total;
                            let label = if r.playing {
                                "⏸"
                            } else if at_end {
                                "⟲"
                            } else {
                                "▶"
                            };
                            if ui
                                .add(egui::Button::new(label).min_size(vec2(36.0, 30.0)))
                                .on_hover_text(if r.playing { "Pause" } else { "Abspielen" })
                                .clicked()
                            {
                                if !r.playing && at_end {
                                    r.t = 0.0;
                                }
                                r.playing = !r.playing;
                                r.last_tick = None;
                            }
                            let pos = r.timeline.at(r.t as u32);
                            let shown = pos.done + usize::from(pos.partial.is_some());
                            if ui
                                .add(egui::Button::new("⏮").min_size(vec2(30.0, 30.0)))
                                .on_hover_text("Strich zurück")
                                .clicked()
                            {
                                r.t = f64::from(r.timeline.start_of(shown.saturating_sub(2)));
                                if shown <= 1 {
                                    r.t = 0.0;
                                }
                            }
                            if ui
                                .add(egui::Button::new("⏭").min_size(vec2(30.0, 30.0)))
                                .on_hover_text("Strich vor")
                                .clicked()
                            {
                                let next = r.timeline.start_of(shown);
                                r.t = f64::from(next.saturating_add(stroke_duration(
                                    r.strokes.get(shown).map_or(&[][..], |s| &s.points),
                                )))
                                .min(f64::from(total));
                            }
                            ui.label(format!("{shown} / {}", r.timeline.len()));
                            let mut secs = r.t as f32 / 1000.0;
                            let slider = ui.add(
                                crate::theme::slider(&mut secs, 0.0..=total as f32 / 1000.0)
                                    .show_value(false),
                            );
                            if slider.changed() {
                                r.t = f64::from(secs * 1000.0);
                                r.last_tick = None;
                            }
                            egui::ComboBox::from_id_salt("replay_tempo")
                                .width(64.0)
                                .selected_text(speed_label(r.speed))
                                .show_ui(ui, |ui| {
                                    for s in SPEEDS {
                                        ui.selectable_value(&mut r.speed, s, speed_label(s));
                                    }
                                });
                            if ui.button("Beenden").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        self.bottom.add(ctx, bar.response.rect.top());
        if close {
            self.stop_replay();
        }
    }
}

fn speed_label(s: f32) -> String {
    if s < 1.0 {
        "0,5×".to_owned()
    } else {
        format!("{s:.0}×")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(times: &[u32]) -> Vec<StrokePoint> {
        times
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                let mut p = StrokePoint::new(i as f32, 0.0, 0.5);
                p.t_ms = t;
                p
            })
            .collect()
    }

    #[test]
    fn durations_come_from_timestamps_and_are_clamped() {
        assert_eq!(stroke_duration(&pts(&[0, 100, 300])), 300);
        // Ohne Zeitstempel: nach Punktzahl, mindestens MIN_STROKE_MS.
        assert_eq!(stroke_duration(&pts(&[0, 0])), MIN_STROKE_MS);
        assert_eq!(stroke_duration(&pts(&[5; 50])), 50 * FALLBACK_MS_PER_POINT);
        assert_eq!(stroke_duration(&pts(&[0, 60_000])), MAX_STROKE_MS);
        assert_eq!(stroke_duration(&[]), MIN_STROKE_MS);
    }

    #[test]
    fn timeline_places_strokes_with_gaps() {
        let tl = Timeline::new(vec![100, 200, 100]);
        assert_eq!(tl.len(), 3);
        assert_eq!(tl.total(), 100 + GAP_MS + 200 + GAP_MS + 100);
        assert_eq!(tl.start_of(1), 100 + GAP_MS);
        assert_eq!(tl.start_of(9), tl.total());
        assert_eq!(
            tl.at(0),
            Position {
                done: 0,
                partial: Some((0, 0))
            }
        );
        assert_eq!(
            tl.at(50),
            Position {
                done: 0,
                partial: Some((0, 50))
            }
        );
        // In der Pause: erster Strich fertig, der zweite noch nicht begonnen.
        assert_eq!(
            tl.at(150),
            Position {
                done: 1,
                partial: None
            }
        );
        assert_eq!(
            tl.at(100 + GAP_MS + 20),
            Position {
                done: 1,
                partial: Some((1, 20))
            }
        );
        assert_eq!(
            tl.at(tl.total()),
            Position {
                done: 3,
                partial: None
            }
        );
        assert_eq!(
            tl.at(u32::MAX),
            Position {
                done: 3,
                partial: None
            }
        );
        let empty = Timeline::new(Vec::new());
        assert_eq!(empty.total(), 0);
        assert_eq!(
            empty.at(10),
            Position {
                done: 0,
                partial: None
            }
        );
    }

    #[test]
    fn partial_stroke_follows_timestamps() {
        let p = pts(&[0, 10, 20, 30, 100]);
        assert_eq!(points_at(&p, 0), 1);
        assert_eq!(points_at(&p, 15), 2);
        assert_eq!(points_at(&p, 30), 4);
        assert_eq!(points_at(&p, 99), 4);
        assert_eq!(points_at(&p, 100), 5);
        // Überlange Striche laufen gerafft: Hälfte der Dauer = Hälfte der Zeit.
        let long = pts(&[0, 5000, 10_000]);
        assert_eq!(points_at(&long, MAX_STROKE_MS / 2), 2);
        // Ohne Zeitstempel gleichmäßig.
        let flat = pts(&[0; 20]);
        let d = stroke_duration(&flat);
        assert_eq!(points_at(&flat, d / 2), 11);
        assert_eq!(points_at(&flat, d), 20);
    }
}

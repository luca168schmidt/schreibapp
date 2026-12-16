//! Stift-Einstellungen für Strichart und Linienenden (im Stift-Popover).
//!
//! Die Knöpfe zeigen eine kleine Probe, gezeichnet mit derselben Zerlegung wie
//! auf der Seite (`ink_core::line_style::layout`).

use crate::app::SchreibApp;
use crate::theme;
use egui::{Sense, Vec2};
use ink_core::line_style::{self, Decor, LineDash, LineEnds};
use ink_core::{StrokePoint, StrokeStyle};

/// Breite und Höhe eines Probe-Knopfs.
const SAMPLE: Vec2 = Vec2::new(40.0, 26.0);

/// Zeilen „Linie“ und „Enden“ (eigenes Raster im Stil der Stift-Einstellungen).
/// Gibt zurück, ob sich etwas geändert hat.
pub(crate) fn line_settings(app: &mut SchreibApp, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    egui::Grid::new("stift-linie")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            let style = app.settings.active_style_mut();
            ui.label("Linie");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for dash in LineDash::ALL {
                    let probe = StrokeStyle {
                        dash,
                        ends: LineEnds::None,
                        ..style.clone()
                    };
                    if sample_button(ui, &probe, style.dash == dash)
                        .on_hover_text(dash.label())
                        .clicked()
                    {
                        style.dash = dash;
                        changed = true;
                    }
                }
            });
            ui.end_row();
            ui.label("Enden");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for ends in LineEnds::ALL {
                    let probe = StrokeStyle {
                        dash: LineDash::Solid,
                        ends,
                        ..style.clone()
                    };
                    if sample_button(ui, &probe, style.ends == ends)
                        .on_hover_text(ends.label())
                        .clicked()
                    {
                        style.ends = ends;
                        changed = true;
                    }
                }
            });
            ui.end_row();
        });
    let extra = app.settings.active_extra_mut();
    changed |= ui
        .checkbox(&mut extra.straight, "Gerade Linie")
        .on_hover_text("Jeder Strich wird automatisch eine gerade Linie")
        .changed();
    changed
}

/// Knopf mit Linienprobe; Hover/Auswahl wie bei den Symbol-Knöpfen.
fn sample_button(ui: &mut egui::Ui, style: &StrokeStyle, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(SAMPLE, Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    let radius = f32::from(theme::RADIUS_M).min(SAMPLE.y * 0.35);
    if selected {
        painter.rect_filled(rect, radius, theme::accent_soft(p.dark));
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, p.hover_tint);
    }
    let color = if selected { theme::accent() } else { p.ink };
    // Probe in festen Maßen (Breite 1,6), unabhängig von der Stiftbreite.
    let probe = StrokeStyle {
        width: 1.6,
        pressure_sensitivity: 0.0,
        ..style.clone()
    };
    let y = rect.center().y;
    let (x0, x1) = (rect.left() + 7.0, rect.right() - 7.0);
    let pts: Vec<StrokePoint> = (0..=12)
        .map(|i| StrokePoint::new(x0 + (x1 - x0) * i as f32 / 12.0, y, 1.0))
        .collect();
    let styled = line_style::layout(&pts, &probe);
    let to = |q: ink_core::Point| egui::pos2(q.x, q.y);
    for run in &styled.runs {
        if run.len() == 1 {
            painter.circle_filled(to(run[0].pos()), 0.9, color);
        } else {
            painter.add(egui::Shape::line(
                run.iter().map(|q| to(q.pos())).collect(),
                egui::Stroke::new(1.6, color),
            ));
        }
    }
    for d in &styled.decor {
        match d {
            Decor::Disc { center, radius } => {
                painter.circle_filled(to(*center), radius.min(3.0), color);
            }
            Decor::Poly(poly) => {
                painter.add(egui::Shape::convex_polygon(
                    poly.iter().map(|&q| to(q)).collect(),
                    color,
                    egui::Stroke::NONE,
                ));
            }
        }
    }
    resp
}

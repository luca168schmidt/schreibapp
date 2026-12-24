//! Stift-Einstellungen für Strichart und Linienenden (im Stift-Popover).
//!
//! Die Knöpfe zeigen eine kleine Probe, gezeichnet mit derselben Zerlegung wie
//! auf der Seite (`ink_core::line_style::layout`).

use crate::app::SchreibApp;
use crate::settings::PenExtra;
use crate::theme;
use egui::{Sense, Vec2};
use ink_core::fill::{FillPattern, ShapeFill};
use ink_core::line_style::{self, Decor, LineDash, LineEnds};
use ink_core::shapes::Shape;
use ink_core::{StrokePoint, StrokeStyle};

/// Breite und Höhe eines Probe-Knopfs.
const SAMPLE: Vec2 = Vec2::new(40.0, 26.0);

/// Breite der Beschriftungen im Stift-Popover. Das Popover besteht aus mehreren
/// Rastern; mit gleicher Breite stehen ihre Knöpfe und Regler untereinander.
pub(crate) const LABEL_COL: f32 = 60.0;

/// Zeilen „Linie“ und „Enden“ (eigenes Raster im Stil der Stift-Einstellungen).
/// Gibt zurück, ob sich etwas geändert hat.
pub(crate) fn line_settings(app: &mut SchreibApp, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    egui::Grid::new("stift-linie")
        .num_columns(2)
        .min_col_width(LABEL_COL)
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
    changed |= fill_settings(app, ui);
    let extra = app.settings.active_extra_mut();
    changed |= ui
        .checkbox(&mut extra.straight, "Gerade Linie")
        .on_hover_text("Jeder Strich wird automatisch eine gerade Linie")
        .changed();
    let extra = app.settings.active_extra_mut();
    changed |= ui
        .checkbox(&mut extra.curve, "Kurve")
        .on_hover_text(
            "Jeder Strich wird eine glatte Kurve; mit dem Lasso ausgewählt lässt sie sich \
             über ihre Punkte anpassen",
        )
        .changed();
    changed |= ui
        .checkbox(&mut app.settings.writing_guide, "Hilfslinie beim Schreiben")
        .on_hover_text("Zeigt beim Schreiben die Grundlinie der aktuellen Zeile")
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

/// Füllung für eine erkannte Form gemäß Stifteinstellung (nur geschlossene
/// Formen; Farbe = Stiftfarbe mit der Deckkraft der Füllung).
pub(crate) fn shape_fill(
    extra: &PenExtra,
    shape: &Shape,
    style: &StrokeStyle,
) -> Option<ShapeFill> {
    let closed = matches!(shape, Shape::Ellipse { .. } | Shape::Polygon { .. });
    if !closed || extra.fill == FillPattern::None {
        return None;
    }
    let alpha = f32::from(style.color.a) * extra.fill_opacity.clamp(0.05, 1.0);
    Some(ShapeFill {
        color: ink_core::Rgba {
            a: alpha.round().clamp(1.0, 255.0) as u8,
            ..style.color
        },
        pattern: extra.fill,
    })
}

/// Zeile „Füllung“ (für erkannte Formen) mit Deckkraft.
fn fill_settings(app: &mut SchreibApp, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    let ink = app.settings.active_style().color;
    let extra = app.settings.active_extra_mut();
    egui::Grid::new("stift-fuellung")
        .num_columns(2)
        .min_col_width(LABEL_COL)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Füllung");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for pattern in FillPattern::ALL {
                    if fill_button(ui, pattern, ink, extra.fill == pattern)
                        .on_hover_text(pattern.label())
                        .clicked()
                    {
                        extra.fill = pattern;
                        changed = true;
                    }
                }
            });
            ui.end_row();
            if extra.fill != FillPattern::None {
                ui.label("Deckkraft");
                let mut pct = extra.fill_opacity * 100.0;
                if ui
                    .add(
                        crate::theme::slider(&mut pct, 5.0..=100.0)
                            .suffix(" %")
                            .max_decimals(0),
                    )
                    .on_hover_text("Gilt für Formen, die beim Halten des Stifts erkannt werden")
                    .changed()
                {
                    extra.fill_opacity = pct / 100.0;
                    changed = true;
                }
                ui.end_row();
            }
        });
    changed
}

/// Knopf mit Füllprobe (kleines Quadrat).
fn fill_button(
    ui: &mut egui::Ui,
    pattern: FillPattern,
    ink: ink_core::Rgba,
    selected: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(SAMPLE, Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    let radius = f32::from(theme::RADIUS_M).min(SAMPLE.y * 0.35);
    if selected {
        painter.rect_filled(rect, radius, theme::accent_soft(p.dark));
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, p.hover_tint);
    }
    let line = if selected { theme::accent() } else { p.ink };
    let sq = egui::Rect::from_center_size(rect.center(), Vec2::splat(SAMPLE.y - 10.0));
    let fill = egui::Color32::from_rgba_unmultiplied(ink.r, ink.g, ink.b, 110);
    let probe: Vec<StrokePoint> = [
        sq.left_top(),
        sq.right_top(),
        sq.right_bottom(),
        sq.left_bottom(),
        sq.left_top(),
    ]
    .iter()
    .map(|q| StrokePoint::new(q.x, q.y, 1.0))
    .collect();
    let shape_fill = ShapeFill {
        color: ink,
        pattern,
    };
    let g = ink_core::fill::geometry(&probe, &shape_fill, 0.8);
    let mut mesh = egui::Mesh::default();
    for &q in &g.polygon {
        mesh.colored_vertex(egui::pos2(q.x, q.y), fill);
    }
    for t in &g.triangles {
        let idx = |i: usize| u32::try_from(i).unwrap_or(0);
        mesh.add_triangle(idx(t[0]), idx(t[1]), idx(t[2]));
    }
    for q in &g.quads {
        let b = u32::try_from(mesh.vertices.len()).unwrap_or(0);
        for &v in q {
            mesh.colored_vertex(egui::pos2(v.x, v.y), line);
        }
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b, b + 2, b + 3);
    }
    if !mesh.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
    painter.rect_stroke(
        sq,
        2.0,
        egui::Stroke::new(1.2, line),
        egui::StrokeKind::Middle,
    );
    resp
}

/// Knopf „Handschrift aufräumen“ in der Auswahlleiste (nur bei Schrift in der
/// Auswahl). Gezeichnet im Stil der Symbolknöpfe: krumme Zeile über gerader Linie.
pub(crate) fn tidy_button(app: &mut SchreibApp, ui: &mut egui::Ui) {
    if !app.selection_has_writing() {
        return;
    }
    let size = theme::ICON_BUTTON;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    if resp.hovered() {
        let radius = f32::from(theme::RADIUS_M).min(size * 0.35);
        painter.rect_filled(rect, radius, p.hover_tint);
    }
    let c = rect.center();
    let s = size / 40.0;
    let stroke = egui::Stroke::new(1.6 * s, p.ink);
    // Krumme Schriftzeile …
    let wave: Vec<egui::Pos2> = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            let x = c.x - 11.0 * s + 22.0 * s * t;
            let y = c.y - 5.0 * s + (t * std::f32::consts::TAU * 1.5).sin() * 2.5 * s - t * 3.0 * s;
            egui::pos2(x, y)
        })
        .collect();
    painter.add(egui::Shape::line(wave, stroke));
    // … wird zur geraden Zeile.
    painter.line_segment(
        [
            egui::pos2(c.x - 11.0 * s, c.y + 7.0 * s),
            egui::pos2(c.x + 11.0 * s, c.y + 7.0 * s),
        ],
        egui::Stroke::new(1.6 * s, theme::accent()),
    );
    if resp
        .on_hover_text("Handschrift aufräumen: gerade ausrichten und gleichmäßiger machen (Rückgängig stellt das Original her)")
        .clicked()
    {
        app.tidy_selection();
    }
}

/// Kurven-Stift: macht aus dem fertigen Strich eine Kurve durch wenige
/// Stützpunkte (Abweichung etwa 2 Bildschirmpunkte). `false` bei zu kurzen Strichen.
pub(crate) fn make_curve(stroke: &mut ink_core::Stroke, unit: f32) -> bool {
    let raw: Vec<ink_core::Point> = stroke.points.iter().map(StrokePoint::pos).collect();
    let ctrl = ink_core::curve::controls_from(&raw, 2.0 * unit);
    if ctrl.len() < 2 {
        return false;
    }
    ink_core::curve::apply(stroke, ctrl);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::Point;

    #[test]
    fn curve_pen_turns_strokes_into_editable_curves() {
        let mut s = ink_core::Stroke::new(StrokeStyle::default());
        for i in 0..=100 {
            let x = i as f32;
            s.push(StrokePoint::new(x, (x / 20.0).sin() * 15.0, 0.5), 0.0);
        }
        assert!(make_curve(&mut s, 1.0));
        let ctrl = s.curve.clone().unwrap();
        assert!(ctrl.len() >= 3 && ctrl.len() <= ink_core::curve::MAX_CONTROLS);
        // Anfang und Ende bleiben.
        assert_eq!(s.points[0].pos(), Point::new(0.0, 0.0));
        let mut dot = ink_core::Stroke::new(StrokeStyle::default());
        dot.push(StrokePoint::new(1.0, 1.0, 0.5), 0.0);
        assert!(!make_curve(&mut dot, 1.0));
        assert!(dot.curve.is_none());
    }

    #[test]
    fn only_closed_shapes_get_a_fill() {
        let extra = PenExtra {
            fill: FillPattern::Hatch,
            fill_opacity: 0.5,
            ..PenExtra::default()
        };
        let style = StrokeStyle::default();
        let rect = Shape::Polygon {
            corners: vec![
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(10.0, 10.0),
            ],
        };
        let f = shape_fill(&extra, &rect, &style).unwrap();
        assert_eq!(f.pattern, FillPattern::Hatch);
        assert_eq!(f.color.a, 128);
        let line = Shape::Line {
            a: Point::new(0.0, 0.0),
            b: Point::new(10.0, 0.0),
        };
        assert!(shape_fill(&extra, &line, &style).is_none());
        let none = PenExtra::default();
        assert!(shape_fill(&none, &rect, &style).is_none());
    }
}

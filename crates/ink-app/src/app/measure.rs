//! Messwerkzeug: Punkte antippen (Stift/Maus), Länge, Fläche oder Winkel
//! ablesen und als Beschriftung auf die Seite übernehmen. Der Maßstab wird je
//! Seite kalibriert (Maßstab 1 : n oder bekannte Strecke).

use super::{InputSource, SchreibApp};
use crate::canvas::PageSlot;
use egui::{Color32, Pos2, Rect, Stroke, vec2};
use ink_core::document::TextItem;
use ink_core::measure::{self, MeasureScale};
use ink_core::{Item, ItemId, Point, StrokePoint};

/// Fangradius vorhandener Punkte (Bildschirmpunkte).
const GRAB_SCREEN: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum MeasureMode {
    #[default]
    Length,
    Area,
    Angle,
}

impl MeasureMode {
    const ALL: [Self; 3] = [Self::Length, Self::Area, Self::Angle];

    const fn label(self) -> &'static str {
        match self {
            Self::Length => "Länge",
            Self::Area => "Fläche",
            Self::Angle => "Winkel",
        }
    }

    const fn hint(self) -> &'static str {
        match self {
            Self::Length => "Punkte antippen – die Strecke (auch mit Knicken) wird gemessen",
            Self::Area => "Ecken der Fläche nacheinander antippen",
            Self::Angle => "Punkt auf dem ersten Schenkel, Scheitel, Punkt auf dem zweiten",
        }
    }
}

/// Eingabe im Kalibrier-Dialog.
#[derive(Debug, Clone)]
struct CalibForm {
    page: usize,
    by_ratio: bool,
    ratio: f64,
    unit: usize,
    /// Gemessene Bezugsstrecke in Punkt (aus der aktuellen Längenmessung).
    ref_pt: Option<f64>,
    ref_value: f64,
    ref_unit: String,
}

/// Zustand des Messwerkzeugs.
#[derive(Debug, Clone, Default)]
pub(crate) struct Measure {
    mode: MeasureMode,
    page: usize,
    points: Vec<Point>,
    /// Gezogener Punkt (Quelle, Zeiger, Index).
    drag: Option<(InputSource, u64, usize)>,
    calib: Option<CalibForm>,
}

/// Messwert der Punkte als Text (ohne Punkte: `None`).
fn value_text(mode: MeasureMode, points: &[Point], scale: &MeasureScale) -> Option<String> {
    match mode {
        MeasureMode::Length => {
            (points.len() >= 2).then(|| scale.format_length(measure::polyline_length(points)))
        }
        MeasureMode::Area => {
            (points.len() >= 3).then(|| scale.format_area(measure::polygon_area(points)))
        }
        MeasureMode::Angle => match points {
            [a, v, b] => measure::angle_deg(*a, *v, *b).map(|d| format!("{}°", measure::number(d))),
            _ => None,
        },
    }
}

/// Linienzug, der beim Beschriften als Strich eingefügt wird.
fn outline(mode: MeasureMode, points: &[Point]) -> Vec<Point> {
    let mut out = points.to_vec();
    if mode == MeasureMode::Area && points.len() >= 3 {
        out.push(points[0]);
    }
    out
}

/// Ankerpunkt der Beschriftung (Mitte unten des Textes).
fn label_anchor(mode: MeasureMode, points: &[Point]) -> Point {
    match (mode, points) {
        (MeasureMode::Area, _) => measure::centroid(points),
        (MeasureMode::Angle, [_, v, _]) => *v + Point::new(0.0, -8.0),
        (_, [.., a, b]) => (*a + *b) * 0.5 + Point::new(0.0, -6.0),
        _ => points.first().copied().unwrap_or(Point::ZERO),
    }
}

impl SchreibApp {
    pub(crate) fn measure_active(&self) -> bool {
        self.measure.is_some()
    }

    /// Kalibrier-Dialog offen (der Stift bedient ihn wie eine Maus).
    pub(crate) fn measure_dialog_open(&self) -> bool {
        self.measure.as_ref().is_some_and(|m| m.calib.is_some())
    }

    /// Messwerkzeug ein-/ausschalten.
    pub(crate) fn toggle_measure(&mut self) {
        if self.measure.take().is_none() {
            self.measure = Some(Measure {
                page: self.tab.current_page,
                ..Measure::default()
            });
            self.set_status(
                "Messen: Punkte mit dem Stift oder der Maus antippen, Punkte lassen sich ziehen",
                false,
            );
        }
    }

    fn page_scale(&self, page: usize) -> MeasureScale {
        self.tab
            .doc
            .pages
            .get(page)
            .and_then(|p| p.scale.clone())
            .unwrap_or_default()
    }

    /// Stift/Maus gedrückt, während das Messwerkzeug aktiv ist. `true` = verbraucht.
    pub(super) fn measure_down(
        &mut self,
        canvas: Rect,
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) -> bool {
        if source == InputSource::Touch {
            return false;
        }
        let slots = self.tab.slots();
        let Some((page, pt)) = self.tab.camera.hit_page(canvas, &slots, screen) else {
            return false;
        };
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let Some(m) = &mut self.measure else {
            return false;
        };
        if m.calib.is_some() {
            return true;
        }
        if m.page != page {
            m.page = page;
            m.points.clear();
        }
        // Vorhandenen Punkt anfassen?
        let grab = GRAB_SCREEN / zoom;
        if let Some(i) = m.points.iter().position(|p| p.distance(pt) <= grab) {
            m.drag = Some((source, pointer_id, i));
            return true;
        }
        if m.mode == MeasureMode::Angle && m.points.len() >= 3 {
            m.points.clear();
        }
        m.points.push(pt);
        m.drag = Some((source, pointer_id, m.points.len() - 1));
        true
    }

    pub(super) fn measure_dragging(&self, source: InputSource, pointer_id: u64) -> bool {
        self.measure
            .as_ref()
            .and_then(|m| m.drag)
            .is_some_and(|(s, p, _)| s == source && p == pointer_id)
    }

    pub(super) fn measure_move(&mut self, canvas: Rect, screen: Pos2) {
        let slots = self.tab.slots();
        let Some(m) = &mut self.measure else {
            return;
        };
        let (Some((_, _, i)), Some(slot)) = (m.drag, slots.get(m.page)) else {
            return;
        };
        let pt = self.tab.camera.page_point(canvas, slot, screen);
        if let Some(p) = m.points.get_mut(i) {
            *p = pt;
        }
    }

    pub(super) fn measure_up(&mut self) {
        if let Some(m) = &mut self.measure {
            m.drag = None;
        }
    }

    /// Punkte, Linien und Messwert zeichnen; Bedienleiste und Kalibrier-Dialog.
    pub(crate) fn measure_ui(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[PageSlot],
    ) {
        let Some(m) = &self.measure else {
            return;
        };
        let scale = self.page_scale(m.page);
        let value = value_text(m.mode, &m.points, &scale);
        if let Some(slot) = slots.get(m.page) {
            let to = |p: Point| {
                self.tab
                    .camera
                    .doc_to_screen(canvas, slot.rect.min + vec2(p.x, p.y))
            };
            let accent = crate::theme::accent();
            let line = Stroke::new(2.0, accent);
            let pts: Vec<Pos2> = outline(m.mode, &m.points).into_iter().map(to).collect();
            if m.mode == MeasureMode::Area && m.points.len() >= 3 {
                painter.add(egui::Shape::convex_polygon(
                    pts.clone(),
                    accent.gamma_multiply(0.12),
                    Stroke::NONE,
                ));
            }
            painter.add(egui::Shape::line(pts, line));
            for p in &m.points {
                let s = to(*p);
                painter.circle(s, 5.0, Color32::WHITE, Stroke::new(2.0, accent));
            }
            if let Some(v) = &value {
                let at = to(label_anchor(m.mode, &m.points)) + vec2(0.0, -10.0);
                let galley = painter.layout_no_wrap(
                    v.clone(),
                    egui::FontId::proportional(15.0),
                    Color32::WHITE,
                );
                let r = Rect::from_center_size(at, galley.size() + vec2(12.0, 6.0));
                painter.rect_filled(r, 6.0, accent);
                painter.galley(r.min + vec2(6.0, 3.0), galley, Color32::WHITE);
            }
        }
        self.measure_bar(ctx, value, &scale);
        self.calib_dialog(ctx);
    }

    fn measure_bar(&mut self, ctx: &egui::Context, value: Option<String>, scale: &MeasureScale) {
        let p = crate::theme::palette(ctx);
        let mut action = None;
        let bar = egui::Area::new(egui::Id::unique("messwerkzeug"))
            .anchor(egui::Align2::CENTER_BOTTOM, self.bottom.offset(24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::theme::float_frame(p)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        let Some(m) = &mut self.measure else {
                            return;
                        };
                        ui.horizontal(|ui| {
                            ui.strong("Messen");
                            for mode in MeasureMode::ALL {
                                if ui
                                    .selectable_label(m.mode == mode, mode.label())
                                    .on_hover_text(mode.hint())
                                    .clicked()
                                    && m.mode != mode
                                {
                                    m.mode = mode;
                                    m.points.clear();
                                }
                            }
                            ui.separator();
                            ui.label(
                                egui::RichText::new(value.as_deref().unwrap_or("–"))
                                    .strong()
                                    .size(16.0),
                            );
                            ui.separator();
                            ui.label(egui::RichText::new(scale.describe()).weak())
                                .on_hover_text("Maßstab dieser Seite");
                            if ui.button("Kalibrieren …").clicked() {
                                action = Some("calib");
                            }
                            if ui
                                .add_enabled(value.is_some(), egui::Button::new("Beschriften"))
                                .on_hover_text("Messlinie und Wert auf die Seite schreiben")
                                .clicked()
                            {
                                action = Some("label");
                            }
                            if ui.button("Neu").clicked() {
                                m.points.clear();
                            }
                            if ui.button("Fertig").clicked() {
                                action = Some("done");
                            }
                        });
                        ui.label(egui::RichText::new(m.mode.hint()).small().weak());
                    });
            });
        self.bottom.add(ctx, bar.response.rect.top());
        match action {
            Some("calib") => self.open_calibration(),
            Some("label") => self.measure_label(ctx),
            Some("done") => self.measure = None,
            _ => {}
        }
    }

    fn open_calibration(&mut self) {
        let Some(m) = &self.measure else {
            return;
        };
        let page = m.page;
        let ref_pt = (m.mode == MeasureMode::Length && m.points.len() >= 2)
            .then(|| measure::polyline_length(&m.points));
        let cur = self.tab.doc.pages.get(page).and_then(|p| p.scale.clone());
        let unit = cur
            .as_ref()
            .and_then(|s| measure::UNITS.iter().position(|(u, _)| *u == s.unit))
            .unwrap_or(2);
        let form = CalibForm {
            page,
            by_ratio: ref_pt.is_none(),
            ratio: cur.as_ref().and_then(|s| s.ratio).unwrap_or(100.0),
            unit,
            ref_pt,
            ref_value: 1.0,
            ref_unit: cur.map_or_else(|| "m".to_owned(), |s| s.unit),
        };
        if let Some(m) = &mut self.measure {
            m.calib = Some(form);
        }
    }

    fn calib_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.measure.as_mut().and_then(|m| m.calib.take()) else {
            return;
        };
        // None = offen lassen, Some(None) = schließen, Some(Some(s)) = Maßstab setzen.
        let mut result: Option<Option<Option<MeasureScale>>> = None;
        let mut invalid = false;
        egui::Modal::new(egui::Id::unique("massstab-dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(format!("Maßstab von Seite {}", f.page + 1));
            ui.add_space(6.0);
            ui.radio_value(&mut f.by_ratio, true, "Maßstab");
            ui.add_enabled_ui(f.by_ratio, |ui| {
                ui.horizontal(|ui| {
                    ui.label("1 :");
                    ui.add(
                        crate::theme::number(&mut f.ratio)
                            .range(0.001..=1_000_000.0)
                            .speed(1.0),
                    );
                    egui::ComboBox::from_id_salt("massstab-einheit")
                        .selected_text(measure::UNITS.get(f.unit).map_or("m", |u| u.0))
                        .show_ui(ui, |ui| {
                            for (i, (u, _)) in measure::UNITS.iter().enumerate() {
                                ui.selectable_value(&mut f.unit, i, *u);
                            }
                        });
                });
                ui.label(
                    egui::RichText::new("z. B. 1 : 100 in m – 1 cm auf dem Papier = 1 m").weak(),
                );
            });
            ui.add_space(6.0);
            ui.radio_value(&mut f.by_ratio, false, "Bekannte Strecke");
            ui.add_enabled_ui(!f.by_ratio, |ui| match f.ref_pt {
                Some(len) => {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "Gemessene Strecke ({} cm auf dem Papier) ist",
                            measure::number(len * measure::MM_PER_PT / 10.0)
                        ));
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            crate::theme::number(&mut f.ref_value)
                                .range(0.000_001..=1e9)
                                .speed(0.1),
                        );
                        ui.add(crate::theme::text_field(&mut f.ref_unit).desired_width(60.0))
                            .on_hover_text("Einheit, z. B. m, cm oder px");
                        ui.label("lang");
                    });
                }
                None => {
                    ui.label(
                        egui::RichText::new(
                            "Erst im Modus „Länge“ eine bekannte Strecke messen \
                             (z. B. Maßstabsleiste eines Plans), dann hier kalibrieren.",
                        )
                        .weak(),
                    );
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Übernehmen").clicked() {
                    let s = if f.by_ratio {
                        measure::UNITS
                            .get(f.unit)
                            .and_then(|(u, _)| MeasureScale::from_ratio(f.ratio, u))
                    } else {
                        f.ref_pt
                            .and_then(|l| MeasureScale::from_reference(l, f.ref_value, &f.ref_unit))
                    };
                    match s {
                        Some(s) => result = Some(Some(Some(s))),
                        None => invalid = true,
                    }
                }
                if ui
                    .button("Zurücksetzen")
                    .on_hover_text("cm auf dem Papier")
                    .clicked()
                {
                    result = Some(Some(None));
                }
                if ui.button("Abbrechen").clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    result = Some(None);
                }
            });
        });
        if invalid {
            self.set_status("Maßstab: bitte eine gültige Zahl und Einheit angeben", true);
        }
        match result {
            None => {
                if let Some(m) = &mut self.measure {
                    m.calib = Some(f);
                }
            }
            Some(None) => {}
            Some(Some(scale)) => {
                if let Some(tx) = measure::set_scale(&self.tab.doc, f.page, scale) {
                    self.apply(tx, "Maßstab");
                    self.set_status("Maßstab der Seite gesetzt", false);
                }
            }
        }
    }

    /// Messlinie und Wert als Strich + Textfeld (gruppiert) auf die Seite schreiben.
    fn measure_label(&mut self, ctx: &egui::Context) {
        let Some(m) = &self.measure else {
            return;
        };
        let scale = self.page_scale(m.page);
        let Some(text) = value_text(m.mode, &m.points, &scale) else {
            return;
        };
        let style = self.settings.active_style();
        let group = ItemId::new();
        let mut stroke = ink_core::Stroke::new(style);
        stroke.points = outline(m.mode, &m.points)
            .into_iter()
            .map(|p| StrokePoint::new(p.x, p.y, 0.5))
            .collect();
        let size = self.settings.text_size;
        let width =
            ctx.fonts_mut(|f| {
                f.layout_no_wrap(
                    text.clone(),
                    egui::FontId::proportional(size),
                    Color32::BLACK,
                )
            })
            .size()
            .x + 4.0;
        let anchor = label_anchor(m.mode, &m.points);
        let height = size * TextItem::LINE_HEIGHT;
        let at = Point::new(anchor.x - width * 0.5, anchor.y - height);
        let label = TextItem::new(
            text.clone(),
            vec![text],
            size,
            self.settings.text_color,
            width,
            at,
        );
        let mut items = vec![Item::Stroke(stroke), Item::Text(label)];
        for it in &mut items {
            it.extra_mut().set_group(Some(group));
        }
        let page_idx = m.page;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        if let Some((tx, _)) = ink_core::selection::paste_items(page, &items, Point::ZERO) {
            self.apply(tx, "Messung beschriften");
            if let Some(m) = &mut self.measure {
                m.points.clear();
            }
            self.set_status("Messung auf die Seite geschrieben", false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_per_mode() {
        let s = MeasureScale::default();
        let cm = 72.0 / 2.54;
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(2.0 * cm, 0.0),
            Point::new(2.0 * cm, 1.5 * cm),
        ];
        assert_eq!(value_text(MeasureMode::Length, &pts[..1], &s), None);
        assert_eq!(
            value_text(MeasureMode::Length, &pts, &s).as_deref(),
            Some("3,5 cm")
        );
        assert_eq!(
            value_text(MeasureMode::Area, &pts, &s).as_deref(),
            Some("1,5 cm²")
        );
        assert_eq!(
            value_text(MeasureMode::Angle, &pts, &s).as_deref(),
            Some("90°")
        );
        // Fläche wird geschlossen beschriftet.
        assert_eq!(outline(MeasureMode::Area, &pts).len(), 4);
        assert_eq!(outline(MeasureMode::Length, &pts).len(), 3);
        let a = label_anchor(MeasureMode::Length, &pts);
        assert!((a.x - 2.0 * cm).abs() < 1e-3);
    }
}

//! Lasso-Werkzeug: Auswahl einkreisen, dann verschieben, skalieren, drehen,
//! umfärben, kopieren, ausschneiden, einfügen, duplizieren und löschen.
//!
//! Während des Ziehens werden die ausgewählten Elemente live im Dokument
//! ersetzt (wie beim Radierer) und beim Loslassen als ein Undo-Schritt
//! aufgezeichnet.

use super::{InputSource, SchreibApp};
use crate::canvas::PageSlot;
use crate::settings::Tool;
use egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};
use ink_core::document::ImageItem;
use ink_core::edit;
use ink_core::history::{Change, Transaction};
use ink_core::selection::{self, Affine};
use ink_core::{Item, ItemId, Point, Rgba};
use std::collections::HashSet;

/// Radius der Anfasser (Bildschirmpunkte).
const HANDLE_R: f32 = 7.0;
/// Trefferradius der Anfasser (größer, damit der Stift sie leicht trifft).
const HANDLE_HIT: f32 = 16.0;
/// Abstand des Dreh-Anfassers über der Auswahl.
const ROTATE_OFFSET: f32 = 30.0;
/// Rand um die Auswahl.
const PAD: f32 = 6.0;
/// Text, der beim Kopieren in die System-Zwischenablage gelegt wird. Strg+V
/// erkennt daran, dass die eigene Auswahl eingefügt werden soll.
const CLIPBOARD_MARKER: &str = "Schreibapp-Auswahl";

/// Ausgewählte Elemente einer Seite.
pub(crate) struct Selection {
    pub(crate) page: usize,
    pub(crate) ids: HashSet<ItemId>,
}

#[derive(Clone, Copy)]
enum DragKind {
    Move,
    Scale {
        anchor: Point,
    },
    Rotate {
        center: Point,
        start_angle: f32,
    },
    /// Bildrand verschieben: welche Kanten (links, oben, rechts, unten).
    Crop {
        edges: [bool; 4],
    },
    /// „Platz einfügen“: nur senkrecht verschieben.
    Space,
    /// Stützpunkt einer Kurve verschieben.
    CurvePoint {
        index: usize,
    },
}

enum LassoState {
    /// Lasso wird gezeichnet (Seitenkoordinaten).
    Drawing { page: usize, points: Vec<Point> },
    /// Auswahl wird gezogen. `originals`: (Ebene, Index, Element vor dem Ziehen).
    Dragging {
        kind: DragKind,
        start: Point,
        originals: Vec<(usize, usize, Item)>,
    },
}

/// Laufende Lasso-Eingabe (Stift oder Maus).
pub(super) struct LassoInput {
    pub(super) source: InputSource,
    pub(super) pointer_id: u32,
    state: LassoState,
}

enum Handle {
    Corner(usize),
    Rotate,
}

fn elements(n: usize) -> String {
    if n == 1 {
        "1 Element".to_owned()
    } else {
        format!("{n} Elemente")
    }
}

fn angle_of(v: Point) -> f32 {
    v.y.atan2(v.x)
}

impl SchreibApp {
    pub(crate) fn set_tool(&mut self, tool: Tool) {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        if tool != Tool::Text {
            self.commit_text();
        }
        if tool != Tool::Lasso {
            self.tab.selection = None;
            self.crop_mode = false;
            self.disarm_free_crop();
        }
        if self.settings.tool != tool {
            self.settings.tool = tool;
            self.settings_changed();
        }
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.tab
            .selection
            .as_ref()
            .is_some_and(|s| !s.ids.is_empty())
    }

    pub(crate) fn selection_count(&self) -> usize {
        self.tab.selection.as_ref().map_or(0, |s| s.ids.len())
    }

    /// SVG-Export der aktuellen Auswahl (`None` ohne Auswahl).
    pub(crate) fn selection_svg_export(&self) -> Option<ink_pdf::ExportKind> {
        let sel = self.tab.selection.as_ref().filter(|s| !s.ids.is_empty())?;
        Some(ink_pdf::ExportKind::Svg {
            page: sel.page,
            items: Some(sel.ids.iter().copied().collect()),
        })
    }

    pub(crate) fn clipboard_len(&self) -> usize {
        self.clipboard.len()
    }

    /// Seite, auf der die laufende Lasso-Eingabe stattfindet.
    pub(crate) fn lasso_page(&self) -> Option<usize> {
        let input = self.lasso.as_ref()?;
        match &input.state {
            LassoState::Drawing { page, .. } => Some(*page),
            LassoState::Dragging { .. } => self.tab.selection.as_ref().map(|s| s.page),
        }
    }

    /// Umgebendes Rechteck der Auswahl in Seitenkoordinaten.
    fn selection_page_rect(&self) -> Option<(usize, ink_core::Rect)> {
        let sel = self.tab.selection.as_ref()?;
        let page = self.tab.doc.pages.get(sel.page)?;
        let r = selection::selection_bounds(page, &sel.ids);
        (!r.is_empty()).then_some((sel.page, r))
    }

    fn page_to_screen(&self, canvas: Rect, slot: &PageSlot, p: Point) -> Pos2 {
        self.tab
            .camera
            .doc_to_screen(canvas, slot.rect.min + vec2(p.x, p.y))
    }

    /// Auswahlrahmen auf dem Bildschirm (mit Rand).
    pub(super) fn selection_screen_rect(&self, canvas: Rect, slots: &[PageSlot]) -> Option<Rect> {
        let (page, r) = self.selection_page_rect()?;
        let slot = slots.get(page)?;
        let a = self.page_to_screen(canvas, slot, r.min);
        let b = self.page_to_screen(canvas, slot, r.max);
        Some(Rect::from_two_pos(a, b).expand(PAD))
    }

    fn hit_handle(rect: Rect, p: Pos2) -> Option<Handle> {
        let rot = pos2(rect.center().x, rect.top() - ROTATE_OFFSET);
        if rot.distance(p) <= HANDLE_HIT {
            return Some(Handle::Rotate);
        }
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        corners
            .iter()
            .position(|c| c.distance(p) <= HANDLE_HIT)
            .map(Handle::Corner)
    }

    /// Stift/Maus setzt mit dem Lasso-Werkzeug auf.
    pub(super) fn lasso_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u32,
    ) {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();

        if let Some(index) = self.hit_curve_handle(canvas, slots, screen)
            && let Some(slot) = self.tab.selection.as_ref().and_then(|s| slots.get(s.page))
        {
            let pt = self.tab.camera.page_point(canvas, slot, screen);
            let originals = self.selected_originals();
            self.lasso = Some(LassoInput {
                source,
                pointer_id,
                state: LassoState::Dragging {
                    kind: DragKind::CurvePoint { index },
                    start: pt,
                    originals,
                },
            });
            return;
        }

        if self.crop_mode {
            if let Some(edges) = self.hit_crop_handle(canvas, slots, screen)
                && let Some((page, ..)) = self.single_image()
                && let Some(slot) = slots.get(page)
            {
                let pt = self.tab.camera.page_point(canvas, slot, screen);
                let originals = self.selected_originals();
                self.lasso = Some(LassoInput {
                    source,
                    pointer_id,
                    state: LassoState::Dragging {
                        kind: DragKind::Crop { edges },
                        start: pt,
                        originals,
                    },
                });
                return;
            }
            self.crop_mode = false;
        }

        // Bild frei zuschneiden: das Lasso wird immer gezeichnet.
        if self.free_crop_armed() {
            self.tab.selection = None;
            if let Some((page, pt)) = self.tab.camera.hit_page(canvas, slots, screen) {
                self.lasso = Some(LassoInput {
                    source,
                    pointer_id,
                    state: LassoState::Drawing {
                        page,
                        points: vec![pt],
                    },
                });
            }
            return;
        }

        if self.settings.lasso_space {
            self.tab.selection = None;
            if let Some((page, pt)) = self.tab.camera.hit_page(canvas, slots, screen)
                && let Some(p) = self.tab.doc.pages.get(page)
            {
                let ids: HashSet<ItemId> =
                    selection::items_below(p, pt.y, self.settings.lasso_filter)
                        .into_iter()
                        .collect();
                if !ids.is_empty() {
                    self.tab.selection = Some(Selection { page, ids });
                    let originals = self.selected_originals();
                    self.lasso = Some(LassoInput {
                        source,
                        pointer_id,
                        state: LassoState::Dragging {
                            kind: DragKind::Space,
                            start: pt,
                            originals,
                        },
                    });
                }
            }
            return;
        }

        if self.selection_drag_down(canvas, slots, screen, source, pointer_id) {
            return;
        }

        // Neues Lasso: alte Auswahl aufheben.
        self.tab.selection = None;
        if let Some((page, pt)) = self.tab.camera.hit_page(canvas, slots, screen) {
            self.lasso = Some(LassoInput {
                source,
                pointer_id,
                state: LassoState::Drawing {
                    page,
                    points: vec![pt],
                },
            });
        }
    }

    /// Trifft `screen` die Auswahl (Rahmen oder Anfasser), beginnt das Ziehen
    /// (Verschieben, Skalieren, Drehen). `false`: nicht getroffen.
    fn selection_drag_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u32,
    ) -> bool {
        self.selection_drag_kind(canvas, slots, screen)
            .is_some_and(|(kind, pt)| self.start_selection_drag(kind, pt, source, pointer_id))
    }

    /// Welche Art Ziehen ein Kontakt bei `screen` auf der Auswahl beginnen
    /// würde (und wo auf der Seite); `None`: Auswahl nicht getroffen.
    fn selection_drag_kind(
        &self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
    ) -> Option<(DragKind, Point)> {
        let srect = self.selection_screen_rect(canvas, slots)?;
        let (page, prect) = self.selection_page_rect()?;
        let slot = slots.get(page)?;
        let pt = self.tab.camera.page_point(canvas, slot, screen);
        let corners = [
            prect.min,
            Point::new(prect.max.x, prect.min.y),
            prect.max,
            Point::new(prect.min.x, prect.max.y),
        ];
        let center = (prect.min + prect.max) * 0.5;
        let kind = match Self::hit_handle(srect, screen) {
            Some(Handle::Corner(i)) => Some(DragKind::Scale {
                anchor: corners[(i + 2) % 4],
            }),
            Some(Handle::Rotate) => Some(DragKind::Rotate {
                center,
                start_angle: angle_of(pt - center),
            }),
            None => srect.contains(screen).then_some(DragKind::Move),
        };
        kind.map(|k| (k, pt))
    }

    fn start_selection_drag(
        &mut self,
        kind: DragKind,
        start: Point,
        source: InputSource,
        pointer_id: u32,
    ) -> bool {
        let originals = self.selected_originals();
        if originals.is_empty() {
            return false;
        }
        self.lasso = Some(LassoInput {
            source,
            pointer_id,
            state: LassoState::Dragging {
                kind,
                start,
                originals,
            },
        });
        true
    }

    /// Stift/Maus setzt mit einem anderen Werkzeug als dem Lasso auf, während
    /// noch eine Auswahl besteht (z. B. per Seitentaste entstanden). Trifft der
    /// Kontakt die Auswahl und darf ziehen, wird sie wie mit dem Lasso bewegt
    /// (`true`); sonst wird sie aufgehoben und das Werkzeug arbeitet im selben
    /// Aufsetzen normal (`false`, siehe [`super::barrel::floating_down`]).
    pub(super) fn floating_selection_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u32,
        may_drag: bool,
    ) -> bool {
        use super::barrel::{FloatingDown, SelectionHit, floating_down};
        let drag = if self.tab.selection.is_some() && self.settings.tool != Tool::Lasso {
            self.selection_drag_kind(canvas, slots, screen)
        } else {
            None
        };
        let hit = match (self.tab.selection.is_some(), drag.is_some()) {
            (false, _) => SelectionHit::NoSelection,
            (true, true) => SelectionHit::Inside,
            (true, false) => SelectionHit::Outside,
        };
        match floating_down(self.settings.tool, hit, may_drag) {
            FloatingDown::Ignore => false,
            FloatingDown::Drag
                if drag.is_some_and(|(kind, pt)| {
                    self.start_selection_drag(kind, pt, source, pointer_id)
                }) =>
            {
                true
            }
            FloatingDown::Drag | FloatingDown::ClearAndContinue => {
                self.tab.selection = None;
                self.crop_mode = false;
                false
            }
        }
    }

    /// Finger beginnt, die Auswahl zu ziehen (Verschieben, Skalieren, Drehen
    /// über [`Self::apply_drag`]); abgeschlossen wird mit [`Self::lasso_up`] als
    /// ein Undo-Schritt. `false`: keine Auswahl.
    pub(super) fn begin_touch_drag(&mut self, pointer_id: u32) -> bool {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        let originals = self.selected_originals();
        if originals.is_empty() {
            return false;
        }
        self.lasso = Some(LassoInput {
            source: InputSource::Touch,
            pointer_id,
            state: LassoState::Dragging {
                kind: DragKind::Move,
                start: Point::ZERO,
                originals,
            },
        });
        true
    }

    fn selected_originals(&self) -> Vec<(usize, usize, Item)> {
        let Some(sel) = &self.tab.selection else {
            return Vec::new();
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (li, layer) in page.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            for (at, item) in layer.items.iter().enumerate() {
                if sel.ids.contains(&item.id()) {
                    out.push((li, at, item.clone()));
                }
            }
        }
        out
    }

    /// Wird gerade die Auswahl gezogen (nicht das Lasso gezeichnet)?
    pub(super) fn selection_dragging(&self) -> bool {
        self.lasso
            .as_ref()
            .is_some_and(|l| matches!(l.state, LassoState::Dragging { .. }))
    }

    /// Bewegung während der Lasso-Eingabe (`pt` in Koordinaten von [`Self::lasso_page`]).
    pub(crate) fn lasso_move(&mut self, pt: Point) {
        let unit = self.units_per_screen_pt();
        let Some(input) = &mut self.lasso else {
            return;
        };
        match &mut input.state {
            LassoState::Drawing { points, .. } if self.settings.lasso_rect => {
                let start = points.first().copied().unwrap_or(pt);
                *points = selection::rect_lasso(start, pt);
            }
            LassoState::Drawing { points, .. } => {
                if points.last().is_none_or(|q| q.distance(pt) > 1.5 * unit) {
                    points.push(pt);
                }
            }
            LassoState::Dragging { kind, start, .. } => {
                if let DragKind::Crop { edges } = *kind {
                    self.apply_crop(edges, pt);
                    return;
                }
                if let DragKind::CurvePoint { index } = *kind {
                    self.apply_live(|orig| super::curve_edit::moved(orig, index, pt));
                    return;
                }
                let t = match *kind {
                    DragKind::Move => Affine::translate(pt - *start),
                    DragKind::Space => Affine::translate(Point::new(0.0, pt.y - start.y)),
                    DragKind::Scale { anchor } => {
                        let v0 = *start - anchor;
                        let v = pt - anchor;
                        let len2 = v0.x * v0.x + v0.y * v0.y;
                        let s = if len2 > f32::EPSILON {
                            ((v.x * v0.x + v.y * v0.y) / len2).clamp(0.05, 50.0)
                        } else {
                            1.0
                        };
                        Affine::scale_about(anchor, s, s)
                    }
                    DragKind::Rotate {
                        center,
                        start_angle,
                    } => {
                        // In festen Winkelschritten (15°) einrasten.
                        let a = super::snap::snap_angle(angle_of(pt - center) - start_angle);
                        Affine::rotate_about(center, a)
                    }
                    DragKind::Crop { .. } | DragKind::CurvePoint { .. } => Affine::IDENTITY,
                };
                self.apply_drag(&t);
            }
        }
    }

    /// Ersetzt die gezogenen Elemente live durch ihre abgebildeten Kopien.
    pub(super) fn apply_drag(&mut self, t: &Affine) {
        self.apply_live(|orig| orig.transformed(t));
    }

    /// Zuschneiden: die gewählten Kanten folgen dem Stift (in Bildkoordinaten).
    fn apply_crop(&mut self, edges: [bool; 4], pt: Point) {
        self.apply_live(|orig| {
            let Item::Image(img) = orig else {
                return orig.clone();
            };
            let full = img.with_crop(ImageItem::FULL);
            let Some(inv) = full.placement.inverse() else {
                return orig.clone();
            };
            let q = inv.apply(pt);
            let mut c = img.crop;
            let min = 0.02;
            if edges[0] {
                c[0] = q.x.clamp(0.0, c[2] - min);
            }
            if edges[1] {
                c[1] = q.y.clamp(0.0, c[3] - min);
            }
            if edges[2] {
                c[2] = q.x.clamp(c[0] + min, 1.0);
            }
            if edges[3] {
                c[3] = q.y.clamp(c[1] + min, 1.0);
            }
            Item::Image(img.with_crop(c))
        });
    }

    /// Ersetzt die gezogenen Elemente live durch `f(Original)`.
    fn apply_live(&mut self, f: impl Fn(&Item) -> Item) {
        let Some(LassoInput {
            state: LassoState::Dragging { originals, .. },
            ..
        }) = &self.lasso
        else {
            return;
        };
        let Some(sel) = &mut self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get_mut(sel.page) else {
            return;
        };
        let mut ids = HashSet::with_capacity(originals.len());
        for (li, at, orig) in originals {
            if let Some(slot) = page.layers.get_mut(*li).and_then(|l| l.items.get_mut(*at)) {
                // Neue ID, damit der Netz-Cache die Änderung bemerkt.
                *slot = f(orig).with_new_id();
                ids.insert(slot.id());
            }
        }
        sel.ids = ids;
        let id = page.id;
        self.mark_dirty(id);
    }

    /// Stift/Maus hebt ab: Lasso auswerten bzw. Ziehen als Undo-Schritt abschließen.
    pub(crate) fn lasso_up(&mut self) {
        let Some(input) = self.lasso.take() else {
            return;
        };
        match input.state {
            LassoState::Drawing { page, points } => {
                if self.finish_free_crop(page, &points) {
                    return;
                }
                let Some(p) = self.tab.doc.pages.get(page) else {
                    return;
                };
                let ids: HashSet<ItemId> =
                    selection::lasso_hits_filtered(p, &points, self.settings.lasso_filter)
                        .into_iter()
                        .collect();
                // Gruppen werden immer ganz ausgewählt.
                let ids = selection::expand_to_groups(p, &ids);
                self.tab.selection = (!ids.is_empty()).then_some(Selection { page, ids });
            }
            LassoState::Dragging {
                originals, kind, ..
            } => {
                let space = matches!(kind, DragKind::Space);
                let Some(sel) = &self.tab.selection else {
                    return;
                };
                let Some(page) = self.tab.doc.pages.get(sel.page) else {
                    return;
                };
                let mut changes = Vec::new();
                for (li, at, orig) in originals {
                    let Some(layer) = page.layers.get(li) else {
                        continue;
                    };
                    let Some(now) = layer.items.get(at) else {
                        continue;
                    };
                    if *now != orig {
                        changes.push(Change::ReplaceItem {
                            page: page.id,
                            layer: layer.id,
                            at,
                            old: orig,
                            new: now.clone(),
                        });
                    }
                }
                if !changes.is_empty() {
                    self.tab.history.record_applied(Transaction::new(changes));
                    self.tab.dirty = true;
                }
                if space {
                    self.tab.selection = None;
                }
            }
        }
    }

    /// Genau ein ausgewähltes Bild: (Seite, Ebene, Index, Bild).
    pub(crate) fn single_image(&self) -> Option<(usize, usize, usize, ImageItem)> {
        let sel = self.tab.selection.as_ref()?;
        if sel.ids.len() != 1 {
            return None;
        }
        let page = self.tab.doc.pages.get(sel.page)?;
        for (li, layer) in page.layers.iter().enumerate() {
            for (at, item) in layer.items.iter().enumerate() {
                if let Item::Image(img) = item
                    && sel.ids.contains(&img.id)
                {
                    return Some((sel.page, li, at, img.clone()));
                }
            }
        }
        None
    }

    /// Anfasser beim Zuschneiden: Ecken und Kantenmitten mit den Kanten, die sie bewegen.
    fn crop_handles(&self, canvas: Rect, slots: &[PageSlot]) -> Vec<(Pos2, [bool; 4])> {
        let Some((page, _, _, img)) = self.single_image() else {
            return Vec::new();
        };
        let Some(slot) = slots.get(page) else {
            return Vec::new();
        };
        let c = img.corners().map(|p| self.page_to_screen(canvas, slot, p));
        let mid = |a: Pos2, b: Pos2| a + (b - a) * 0.5;
        vec![
            (c[0], [true, true, false, false]),
            (c[1], [false, true, true, false]),
            (c[2], [false, false, true, true]),
            (c[3], [true, false, false, true]),
            (mid(c[0], c[1]), [false, true, false, false]),
            (mid(c[1], c[2]), [false, false, true, false]),
            (mid(c[2], c[3]), [false, false, false, true]),
            (mid(c[3], c[0]), [true, false, false, false]),
        ]
    }

    fn hit_crop_handle(&self, canvas: Rect, slots: &[PageSlot], p: Pos2) -> Option<[bool; 4]> {
        self.crop_handles(canvas, slots)
            .into_iter()
            .filter(|(h, _)| h.distance(p) <= HANDLE_HIT)
            .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
            .map(|(_, e)| e)
    }

    /// Zuschneiden ein-/ausschalten (nur bei genau einem ausgewählten Bild).
    pub(crate) fn toggle_crop(&mut self) {
        self.lasso_up();
        self.crop_mode = !self.crop_mode && self.single_image().is_some();
    }

    /// Zuschnitt des ausgewählten Bildes aufheben (ein Undo-Schritt).
    pub(crate) fn reset_crop(&mut self) {
        self.lasso_up();
        let Some((page_idx, li, at, img)) = self.single_image() else {
            return;
        };
        if img.crop == ImageItem::FULL {
            return;
        }
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let Some(layer) = page.layers.get(li) else {
            return;
        };
        let new = Item::Image(img.with_crop(ImageItem::FULL)).with_new_id();
        let id = new.id();
        let tx = Transaction::new(vec![Change::ReplaceItem {
            page: page.id,
            layer: layer.id,
            at,
            old: Item::Image(img),
            new,
        }]);
        self.execute_with_selection(tx, page_idx, [id].into_iter().collect(), "Zuschnitt");
    }

    /// Färbt die Auswahl um (Lasso-Werkzeug oder per Seitentaste entstandene
    /// Auswahl). `false`: keine Auswahl.
    pub(crate) fn recolor_selection(&mut self, color: Rgba) -> bool {
        if !self.has_selection() {
            return false;
        }
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return false;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return false;
        };
        let (tx, ids) = selection::recolor_items(page, &sel.ids, color);
        self.execute_with_selection(tx, sel.page, ids, "Umfärben");
        true
    }

    /// Strichstärke der Auswahl ändern (Faktor; Text und Bilder bleiben).
    pub(crate) fn scale_selection_width(&mut self, factor: f32) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let (tx, ids) = selection::scale_stroke_widths(page, &sel.ids, factor);
        self.execute_with_selection(tx, sel.page, ids, "Strichstärke");
    }

    /// Auswahl in den Vordergrund (`true`) oder Hintergrund holen.
    pub(crate) fn reorder_selection(&mut self, to_front: bool) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let tx = selection::reorder_items(page, &sel.ids, to_front);
        let (page_idx, ids) = (sel.page, sel.ids.clone());
        self.execute_with_selection(
            tx,
            page_idx,
            ids,
            if to_front {
                "Vordergrund"
            } else {
                "Hintergrund"
            },
        );
    }

    /// Deckkraft (0–255) von Strichen und Text der Auswahl setzen.
    pub(crate) fn set_selection_opacity(&mut self, alpha: u8) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let (tx, ids) = selection::set_opacity(page, &sel.ids, alpha);
        self.execute_with_selection(tx, sel.page, ids, "Deckkraft");
    }

    /// Gehört etwas in der Auswahl zu einer Gruppe?
    pub(crate) fn selection_grouped(&self) -> bool {
        self.tab.selection.as_ref().is_some_and(|sel| {
            self.tab
                .doc
                .pages
                .get(sel.page)
                .is_some_and(|p| selection::has_group(p, &sel.ids))
        })
    }

    /// Gruppiert die Auswahl bzw. hebt ihre Gruppen auf (ein Undo-Schritt).
    pub(crate) fn toggle_selection_group(&mut self) {
        self.lasso_up();
        let grouped = self.selection_grouped();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        if grouped {
            let (tx, ids) = selection::ungroup_items(page, &sel.ids);
            self.execute_with_selection(tx, sel.page, ids, "Gruppierung aufheben");
            self.set_status("Gruppierung aufgehoben", false);
        } else if sel.ids.len() < 2 {
            self.set_status("Zum Gruppieren mindestens zwei Elemente auswählen", true);
        } else {
            let (tx, ids) = selection::group_items(page, &sel.ids);
            let n = ids.len();
            self.execute_with_selection(tx, sel.page, ids, "Gruppieren");
            self.set_status(format!("{} gruppiert", elements(n)), false);
        }
    }

    /// Link der Auswahl (erster gefundener).
    pub(crate) fn selection_link(&self) -> Option<String> {
        let sel = self.tab.selection.as_ref()?;
        selection::link_of(self.tab.doc.pages.get(sel.page)?, &sel.ids)
    }

    /// Link der Auswahl setzen (`None`/leer entfernt ihn).
    pub(crate) fn set_selection_link(&mut self, link: Option<&str>) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let (tx, ids) = selection::set_link(page, &sel.ids, link);
        self.execute_with_selection(tx, sel.page, ids, "Link");
    }

    /// Alle sichtbaren Elemente der Seite auswählen.
    pub(crate) fn select_all_on(&mut self, page_idx: usize) {
        self.lasso_up();
        self.crop_mode = false;
        let ids: HashSet<ItemId> = self
            .tab
            .doc
            .pages
            .get(page_idx)
            .map(|p| p.visible_items().map(Item::id).collect())
            .unwrap_or_default();
        if ids.is_empty() {
            self.set_status("Auf dieser Seite ist nichts zum Auswählen", true);
            return;
        }
        let n = ids.len();
        self.tab.selection = Some(Selection {
            page: page_idx,
            ids,
        });
        self.set_status(format!("{} ausgewählt", elements(n)), false);
    }

    /// Wählt das oberste Element unter `screen` aus (`true`, falls getroffen).
    pub(super) fn select_item_at(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
    ) -> bool {
        let Some((page_idx, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            return false;
        };
        let tol = 8.0 * self.units_per_screen_pt();
        let Some(id) = self
            .tab
            .doc
            .pages
            .get(page_idx)
            .and_then(|p| selection::item_at(p, pt, tol))
        else {
            return false;
        };
        self.lasso_up();
        self.crop_mode = false;
        let one: HashSet<ItemId> = [id].into_iter().collect();
        let ids = match self.tab.doc.pages.get(page_idx) {
            Some(p) => selection::expand_to_groups(p, &one),
            None => one,
        };
        self.tab.selection = Some(Selection {
            page: page_idx,
            ids,
        });
        true
    }

    /// Klebeband über die Auswahl legen (oberstes Element); das Band wird ausgewählt.
    pub(crate) fn tape_selection(&mut self) {
        let Some((page_idx, r)) = self.selection_page_rect() else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let pad = 3.0;
        let r = ink_core::Rect::new(r.min - Point::new(pad, pad), r.max + Point::new(pad, pad));
        let tape = Item::Text(ink_core::document::TextItem::tape_over(
            r,
            ink_core::Rgba::rgb(0x8E, 0xC5, 0xE8),
        ));
        if let Some((tx, ids)) = selection::paste_items(page, &[tape], Point::ZERO) {
            self.execute_with_selection(tx, page_idx, ids.into_iter().collect(), "Abdecken");
            self.set_status(
                "Abgedeckt – Antippen deckt auf; ⋯ → Lernen → Alle zudecken",
                false,
            );
        }
    }

    pub(super) fn execute_with_selection(
        &mut self,
        tx: Transaction,
        page: usize,
        ids: HashSet<ItemId>,
        what: &str,
    ) {
        if tx.changes.is_empty() {
            return;
        }
        match self.tab.history.execute(&mut self.tab.doc, tx) {
            Ok(pages) => {
                self.invalidate(&pages);
                self.tab.dirty = true;
                self.tab.selection = (!ids.is_empty()).then_some(Selection { page, ids });
            }
            Err(e) => self.set_status(format!("{what} fehlgeschlagen: {e}"), true),
        }
    }

    pub(crate) fn delete_selection(&mut self) {
        self.lasso_up();
        let Some(sel) = self.tab.selection.take() else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let tx = edit::remove_items(page, &sel.ids);
        let n = tx.changes.len();
        self.execute_with_selection(tx, sel.page, HashSet::new(), "Löschen");
        self.set_status(format!("{} gelöscht", elements(n)), false);
    }

    pub(crate) fn copy_selection(&mut self, ctx: &egui::Context) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        self.clipboard = selection::collect_items(page, &sel.ids);
        // Bilddaten mitnehmen, damit das Einfügen auch in anderen Notizen klappt.
        self.clipboard_assets = self
            .clipboard
            .iter()
            .filter_map(|it| match it {
                Item::Image(img) => self.tab.doc.assets.get(&img.asset).cloned(),
                _ => None,
            })
            .collect();
        // Markierung in die System-Zwischenablage, damit Strg+V hier ankommt.
        ctx.copy_text(CLIPBOARD_MARKER.to_owned());
        self.clip_watch.last_own_copy = Some(std::time::Instant::now());
        let n = self.clipboard.len();
        self.set_status(format!("{} kopiert", elements(n)), false);
    }

    pub(crate) fn cut_selection(&mut self, ctx: &egui::Context) {
        self.copy_selection(ctx);
        let n = self.clipboard.len();
        self.delete_selection();
        self.set_status(format!("{} ausgeschnitten", elements(n)), false);
    }

    pub(crate) fn duplicate_selection(&mut self) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let items = selection::collect_items(page, &sel.ids);
        let offset = 12.0 * self.units_per_screen_pt();
        if let Some((tx, ids)) = selection::paste_items(page, &items, Point::new(offset, offset)) {
            let page_idx = sel.page;
            self.execute_with_selection(tx, page_idx, ids.into_iter().collect(), "Duplizieren");
        }
    }

    /// Fügt die kopierten Elemente in der Mitte der aktuellen Ansicht ein.
    pub(crate) fn paste_clipboard(&mut self) {
        let items = self.clipboard.clone();
        let assets = self.clipboard_assets.clone();
        self.insert_items_centered(&items, assets, "Einfügen");
    }

    /// Fügt Elemente (samt Bilddaten) mittig in der Ansicht ein und wählt sie aus.
    pub(crate) fn insert_items_centered(
        &mut self,
        items: &[Item],
        assets: Vec<ink_core::asset::Asset>,
        what: &str,
    ) {
        if items.is_empty() {
            return;
        }
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        for a in assets {
            self.tab.doc.add_asset(a);
        }
        let anchor = self
            .insert_at
            .take()
            .filter(|(p, _)| *p < self.tab.doc.pages.len());
        let page_idx = anchor.map_or_else(
            || {
                self.tab
                    .current_page
                    .min(self.tab.doc.pages.len().saturating_sub(1))
            },
            |(p, _)| p,
        );
        let slots = self.tab.slots();
        let Some(slot) = slots.get(page_idx) else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let mut bounds = ink_core::Rect::EMPTY;
        for it in items {
            let b = it.bounds();
            bounds.include_point(b.min);
            bounds.include_point(b.max);
        }
        let canvas = self.last_canvas;
        let target = if let Some((_, pt)) = anchor {
            pt
        } else if canvas.width() > 0.0 {
            self.tab.camera.page_point(canvas, slot, canvas.center())
        } else {
            (bounds.min + bounds.max) * 0.5
        };
        // Nicht über den Seitenrand hinaus.
        let pr = page.rect();
        let half = Point::new(bounds.width() * 0.5, bounds.height() * 0.5);
        let target = Point::new(
            target.x.clamp(
                half.x.min(pr.max.x * 0.5),
                (pr.max.x - half.x).max(pr.max.x * 0.5),
            ),
            target.y.clamp(
                half.y.min(pr.max.y * 0.5),
                (pr.max.y - half.y).max(pr.max.y * 0.5),
            ),
        );
        let offset = target - (bounds.min + bounds.max) * 0.5;
        if let Some((tx, ids)) = selection::paste_items(page, items, offset) {
            let n = ids.len();
            if self.settings.tool != Tool::Lasso {
                self.settings.tool = Tool::Lasso;
                self.settings_changed();
            }
            self.execute_with_selection(tx, page_idx, ids.into_iter().collect(), what);
            self.set_status(format!("{} eingefügt", elements(n)), false);
        }
    }

    /// Strg+C/X/V/D, Entf, Esc für die Auswahl. Text-Eingabefelder haben Vorrang.
    pub(crate) fn selection_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) || self.show_library {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Copy if self.has_selection() => self.copy_selection(ctx),
                egui::Event::Cut if self.has_selection() => self.cut_selection(ctx),
                egui::Event::Paste(text) if text.trim() == CLIPBOARD_MARKER => {
                    self.paste_clipboard();
                }
                egui::Event::PasteImage(img) => self.paste_image(&img),
                egui::Event::Key {
                    key: egui::Key::Delete | egui::Key::Backspace,
                    pressed: true,
                    ..
                } if self.has_selection() => self.delete_selection(),
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.lasso_up();
                    if self.crop_mode {
                        self.crop_mode = false;
                    } else {
                        self.tab.selection = None;
                    }
                }
                egui::Event::Key {
                    key: egui::Key::D,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command && self.has_selection() => self.duplicate_selection(),
                _ => {}
            }
        }
    }

    fn crop_overlay(&mut self, painter: &egui::Painter, canvas: Rect, slots: &[PageSlot]) {
        let accent = crate::theme::accent();
        let Some((page, _, _, img)) = self.single_image() else {
            return;
        };
        let Some(slot) = slots.get(page) else {
            return;
        };
        let origin = slot.rect.min;
        let cam = self.tab.camera;
        let to_screen = |p: Point| cam.doc_to_screen(canvas, origin + vec2(p.x, p.y));
        // Abgeschnittene Teile blass zeigen.
        self.images
            .paint_uncropped(painter, &self.tab.doc, &img, to_screen);
        let c = img.corners().map(to_screen);
        let mut border = c.to_vec();
        border.push(c[0]);
        painter.add(egui::Shape::line(border, egui::Stroke::new(2.0, accent)));
        for (h, edges) in self.crop_handles(canvas, slots) {
            let corner = edges.iter().filter(|e| **e).count() == 2;
            let size = if corner {
                vec2(12.0, 12.0)
            } else {
                vec2(10.0, 10.0)
            };
            let r = Rect::from_center_size(h, size);
            painter.rect_filled(r, 2.0, Color32::WHITE);
            painter.rect_stroke(
                r,
                2.0,
                egui::Stroke::new(2.0, accent),
                egui::StrokeKind::Middle,
            );
        }
    }

    /// Lasso-Linie, Auswahlrahmen und Anfasser über der Seite.
    pub(crate) fn lasso_overlay(
        &mut self,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[PageSlot],
    ) {
        let accent = crate::theme::accent();
        if let Some(LassoInput {
            state: LassoState::Drawing { page, points },
            ..
        }) = &self.lasso
            && let Some(slot) = slots.get(*page)
            && points.len() > 1
        {
            let pts: Vec<Pos2> = points
                .iter()
                .map(|p| self.page_to_screen(canvas, slot, *p))
                .collect();
            let s = egui::Stroke::new(1.6, accent);
            painter.extend(egui::Shape::dashed_line(&pts, s, 6.0, 4.0));
            if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
                painter.line_segment([*b, *a], egui::Stroke::new(1.0, accent.gamma_multiply(0.4)));
            }
            return;
        }
        if let Some(LassoInput {
            state:
                LassoState::Dragging {
                    kind: DragKind::Space,
                    start,
                    originals,
                },
            ..
        }) = &self.lasso
            && let Some(sel) = &self.tab.selection
            && let Some(slot) = slots.get(sel.page)
        {
            // Verschiebung aus dem ersten Element ablesen.
            let dy = originals
                .first()
                .and_then(|(li, at, orig)| {
                    let now = self
                        .tab
                        .doc
                        .pages
                        .get(sel.page)?
                        .layers
                        .get(*li)?
                        .items
                        .get(*at)?;
                    Some(now.bounds().min.y - orig.bounds().min.y)
                })
                .unwrap_or(0.0);
            let w = self
                .tab
                .doc
                .pages
                .get(sel.page)
                .map_or(0.0, |p| p.size.dimensions().0);
            let y0 = start.y.min(start.y + dy);
            let y1 = start.y.max(start.y + dy);
            let a0 = self.page_to_screen(canvas, slot, Point::new(0.0, y0));
            let a1 = self.page_to_screen(canvas, slot, Point::new(w, y1));
            painter.rect_filled(Rect::from_two_pos(a0, a1), 0.0, accent.gamma_multiply(0.08));
            for y in [start.y, start.y + dy] {
                let l = self.page_to_screen(canvas, slot, Point::new(0.0, y));
                let r = self.page_to_screen(canvas, slot, Point::new(w, y));
                painter.extend(egui::Shape::dashed_line(
                    &[l, r],
                    egui::Stroke::new(1.6, accent),
                    6.0,
                    4.0,
                ));
            }
            return;
        }
        if self.crop_mode {
            if self.single_image().is_none() {
                self.crop_mode = false;
            } else {
                self.crop_overlay(painter, canvas, slots);
                return;
            }
        }
        let Some(r) = self.selection_screen_rect(canvas, slots) else {
            // Auswahl leer geworden (z. B. durch Rückgängig).
            if self.tab.selection.is_some() && self.lasso.is_none() {
                self.tab.selection = None;
            }
            return;
        };
        self.curve_overlay(painter, canvas, slots);
        painter.rect_filled(r, 4.0, accent.gamma_multiply(0.06));
        let border = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        painter.extend(egui::Shape::dashed_line(
            &border,
            egui::Stroke::new(1.4, accent),
            6.0,
            4.0,
        ));
        let rot = pos2(r.center().x, r.top() - ROTATE_OFFSET);
        painter.line_segment(
            [pos2(r.center().x, r.top()), rot],
            egui::Stroke::new(1.2, accent),
        );
        let handle = egui::Stroke::new(1.6, accent);
        for c in [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
        ] {
            painter.circle(c, HANDLE_R, Color32::WHITE, handle);
        }
        painter.circle(rot, HANDLE_R, Color32::WHITE, handle);
        // Dreh-Symbol: kleiner Bogen im Anfasser.
        let arc: Vec<Pos2> = (0..=10)
            .map(|i| {
                let t = -2.6 + 3.8 * i as f32 / 10.0;
                rot + Vec2::angled(t) * (HANDLE_R * 0.5)
            })
            .collect();
        painter.add(egui::Shape::line(arc, egui::Stroke::new(1.2, accent)));
    }
}

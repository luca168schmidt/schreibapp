//! Langes Drücken auf Knöpfe, Farben, Kacheln und Listeneinträge.
//!
//! egui kennt es nur für Berührung (Finger, Stift) und erst nach 0,8 s. Auf der
//! Seite reichen 0,5 s; hier gilt dasselbe, mit demselben Ring, der sich beim
//! Halten schließt. Ein gehaltenes Element löst beim Loslassen keinen Klick aus.

use egui::{Color32, Context, Id, Pos2, Response, Stroke, vec2};

/// So lange gilt ein Druck als langes Drücken.
pub(crate) const LONG_PRESS_SECS: f64 = 0.5;
/// Erst danach erscheint der Ring, sonst blitzt er bei jedem Antippen auf.
pub(crate) const RING_DELAY_SECS: f64 = 0.12;
/// Länger ist für alle übrigen Knöpfe kein Klick mehr (Vorgabe von egui).
const CLICK_SECS: f64 = 0.8;
/// So weit darf der Zeiger beim Halten verrutschen (wie bei egui).
const STILL: f32 = 6.0;
/// So weit muss er nach dem Halten wandern, damit es ein Ziehen wird.
const LIFT: f32 = 12.0;
/// Abstand der Schritte, solange ein Knopf gehalten wird.
const REPEAT_SECS: f64 = 0.15;
/// Haltering: Radius am Anfang und am Ende.
const RING_R0: f32 = 14.0;
const RING_R1: f32 = 30.0;

/// Der laufende Druck auf ein Element.
#[derive(Debug, Clone, Copy)]
struct Press {
    id: Id,
    /// Beginn (Zeit von egui); unterscheidet zwei Drücke auf dasselbe Element.
    start: f64,
    /// Zeitpunkt, zu dem das Halten zuletzt etwas ausgelöst hat.
    fired: Option<f64>,
    /// Nach dem Halten schon losgezogen?
    lifted: bool,
}

/// Der Zeiger in diesem Bild.
struct Pointer {
    now: f64,
    /// Beginn des Drucks mit Finger, Stift oder linker Maustaste.
    start: Option<f64>,
    /// Weg seit dem Aufsetzen.
    moved: f32,
    touch: bool,
    at: Option<Pos2>,
}

fn pointer(ctx: &Context) -> Pointer {
    ctx.input(|i| {
        let p = &i.pointer;
        Pointer {
            now: i.time,
            start: p.press_start_time().filter(|_| p.primary_down()),
            moved: match (p.press_origin(), p.latest_pos()) {
                (Some(a), Some(b)) => a.distance(b),
                _ => 0.0,
            },
            touch: i.any_touches(),
            at: p.press_origin(),
        }
    })
}

fn key() -> Id {
    Id::unique("langes-druecken")
}

/// Der laufende Druck, falls er diesem Element gilt.
fn current(resp: &Response, p: &Pointer) -> Option<Press> {
    let start = p.start?;
    resp.ctx
        .data(|d| d.get_temp::<Press>(key()))
        .filter(|s| s.id == resp.id && s.start == start)
}

fn store(ctx: &Context, press: Press) {
    ctx.data_mut(|d| d.insert_temp(key(), press));
}

/// Einmal je Bild vor der Oberfläche: Ohne Druck gilt wieder die übliche Dauer.
pub(crate) fn begin_frame(ctx: &Context) {
    if !ctx.input(|i| i.pointer.any_down()) {
        ctx.options_mut(|o| o.input_options.max_click_duration = CLICK_SECS);
    }
}

/// Fortschritt des Haltens 0…1; `None`, solange noch kein Ring zu sehen ist.
pub(crate) fn progress(held: f64) -> Option<f32> {
    (held >= RING_DELAY_SECS).then(|| {
        ((held - RING_DELAY_SECS) / (LONG_PRESS_SECS - RING_DELAY_SECS)).clamp(0.0, 1.0) as f32
    })
}

/// Verfolgt den Druck auf `resp`. `true` in dem Bild, in dem das Halten auslöst.
fn track(resp: &Response, mouse: bool, color: Color32) -> bool {
    let ctx = &resp.ctx;
    let p = pointer(ctx);
    let Some(start) = p.start else {
        return false;
    };
    let mut press = current(resp, &p);
    if press.is_none() && resp.is_pointer_button_down_on() && p.now - start < LONG_PRESS_SECS {
        let new = Press {
            id: resp.id,
            start,
            fired: None,
            lifted: false,
        };
        store(ctx, new);
        press = Some(new);
    }
    let Some(press) = press else {
        return false;
    };
    if press.fired.is_some() || p.moved > STILL || !(p.touch || mouse) {
        return false;
    }
    // Ab jetzt wertet egui den Druck schon nach 0,5 s nicht mehr als Klick und
    // meldet dann bei Berührung selbst langes Drücken (Kontextmenüs).
    ctx.options_mut(|o| o.input_options.max_click_duration = LONG_PRESS_SECS);
    ctx.request_repaint();
    let held = p.now - start;
    if held > LONG_PRESS_SECS {
        store(
            ctx,
            Press {
                fired: Some(p.now),
                ..press
            },
        );
        return true;
    }
    if let (Some(done), Some(at)) = (progress(held), p.at) {
        // Unter kleinen Knöpfen sitzt der Ring mittig, sonst an der Druckstelle.
        let small = resp.rect.width().max(resp.rect.height()) < 60.0;
        let at = if small { resp.rect.center() } else { at };
        let layer = egui::LayerId::new(egui::Order::Tooltip, key());
        paint_ring(&ctx.layer_painter(layer), at, done, color);
    }
    false
}

/// Lange gedrückt (Finger, Stift, Maus) oder rechts geklickt; einmal je Druck.
pub(crate) fn held(resp: &Response) -> bool {
    held_in(resp, crate::theme::accent())
}

/// Wie [`held`], mit eigener Farbe für den Ring (Rot fürs Löschen).
pub(crate) fn held_in(resp: &Response, ring: Color32) -> bool {
    let right = resp.secondary_clicked() && resp.ctx.input(|i| !i.pointer.primary_down());
    track(resp, true, ring) || right
}

/// Für Elemente mit Kontextmenü: Finger und Stift öffnen es durch langes Drücken.
/// Die Maus hat dafür die rechte Taste und zieht nach dem Halten wie gewohnt.
pub(crate) fn opens_menu(resp: &Response) {
    track(resp, false, crate::theme::accent());
}

/// Zieht der Finger ein gehaltenes Element weg, ohne loszulassen? Einmal `true`.
pub(crate) fn lifted(resp: &Response) -> bool {
    let p = pointer(&resp.ctx);
    match current(resp, &p) {
        Some(s) if s.fired.is_some() && !s.lifted && p.moved > LIFT => {
            store(&resp.ctx, Press { lifted: true, ..s });
            true
        }
        _ => false,
    }
}

/// Halten wiederholt (Rückgängig): `true` in jedem Bild, in dem ein Schritt fällig ist.
pub(crate) fn repeats(resp: &Response) -> bool {
    if track(resp, true, Color32::TRANSPARENT) {
        return true;
    }
    let p = pointer(&resp.ctx);
    let Some(s) = current(resp, &p) else {
        return false;
    };
    let Some(last) = s.fired.filter(|_| resp.contains_pointer()) else {
        return false;
    };
    resp.ctx.request_repaint();
    if p.now - last < REPEAT_SECS {
        return false;
    }
    store(
        &resp.ctx,
        Press {
            fired: Some(p.now),
            ..s
        },
    );
    true
}

/// Kennung des Scrollbereichs, der gleich mit `.id_salt(salt)` in `ui` entsteht.
/// `ScrollArea` macht aus `salt` erst ein `IdSalt` und leitet daraus die Kennung ab.
pub(crate) fn scroll_area_id(ui: &egui::Ui, salt: &str) -> Id {
    ui.make_persistent_id(egui::IdSalt::new(salt))
}

/// Beginnt hier ein Wischen mit Finger oder Stift? Dann scrollt es `area` (Kennung
/// des Scrollbereichs) mit Schwung, statt das Element zu ziehen.
pub(crate) fn swipe_scrolls(resp: &Response, area: Id) -> bool {
    let swipe = resp.drag_started() && resp.ctx.input(|i| i.any_touches());
    if swipe {
        resp.ctx.set_dragged_id(area.with("area"));
    }
    swipe
}

/// Während etwas gezogen wird: Nah am oberen oder unteren Rand des Scrollbereichs
/// rollt der Inhalt weiter, sonst käme man nur an die gerade sichtbaren Ziele.
pub(crate) fn scroll_at_edges(ui: &egui::Ui) {
    let Some(at) = ui.input(|i| i.pointer.latest_pos().filter(|_| i.pointer.any_down())) else {
        return;
    };
    let view = ui.clip_rect();
    if !view.x_range().contains(at.x) {
        return;
    }
    let speed = edge_speed(view.y_range(), at.y);
    if speed != 0.0 {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let delta = vec2(0.0, speed * dt);
        ui.scroll_with_delta_animation(delta, egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

/// Punkte je Sekunde, positiv = nach oben rollen. Je näher am Rand, desto schneller.
fn edge_speed(view: egui::Rangef, y: f32) -> f32 {
    /// So breit ist die Randzone, höchstens ein Viertel der Höhe.
    const ZONE: f32 = 48.0;
    const FASTEST: f32 = 900.0;
    let zone = ZONE.min(view.span() * 0.25);
    if zone <= 0.0 {
        return 0.0;
    }
    let up = ((view.min + zone - y) / zone).clamp(0.0, 1.0);
    let down = ((y - view.max + zone) / zone).clamp(0.0, 1.0);
    (up - down) * FASTEST
}

/// Ring an der Druckstelle, der sich im Uhrzeigersinn schließt.
pub(crate) fn paint_ring(painter: &egui::Painter, at: Pos2, progress: f32, color: Color32) {
    if color == Color32::TRANSPARENT {
        return;
    }
    if crate::theme::anim_time(painter.ctx()) <= 0.0 {
        let stroke = Stroke::new(3.0, color.gamma_multiply(0.7));
        painter.circle_stroke(at, RING_R1 * 0.8, stroke);
        return;
    }
    let r = RING_R0 + (RING_R1 - RING_R0) * progress;
    painter.circle_filled(at, r, color.gamma_multiply(0.10 * progress));
    painter.circle_stroke(at, r, Stroke::new(2.0, color.gamma_multiply(0.25)));
    let n = 48;
    let end = progress * std::f32::consts::TAU;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + end * i as f32 / n as f32;
            at + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(3.0, color)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Rect, Sense, TouchPhase, pos2};

    /// Was in einer Folge von Bildern mit dem Element passiert ist.
    #[derive(Debug, Default, PartialEq)]
    struct Seen {
        held: usize,
        clicked: usize,
        lifted: usize,
        repeats: usize,
        menu: bool,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Held,
        Menu,
        Repeat,
    }

    /// Drückt `secs` lang auf ein Element (60 Bilder je Sekunde), wandert danach um
    /// `then` Punkte weiter und lässt los.
    fn press(kind: Kind, touch: bool, secs: f64, then: f32) -> Seen {
        let ctx = egui::Context::default();
        let mut seen = Seen::default();
        let at = pos2(50.0, 50.0);
        let frames = (secs * 60.0).round() as usize;
        let mut show = |n: usize, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(n as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                begin_frame(ui.ctx());
                let rect = Rect::from_center_size(pos2(50.0, 50.0), vec2(40.0, 40.0));
                let resp = ui.interact(rect, Id::unique("knopf"), Sense::click());
                match kind {
                    Kind::Held => seen.held += usize::from(held(&resp)),
                    Kind::Menu => {
                        crate::menu_ui::context_menu(&resp, |ui| {
                            seen.menu = true;
                            ui.label("Menü");
                        });
                    }
                    Kind::Repeat => seen.repeats += usize::from(repeats(&resp)),
                }
                seen.lifted += usize::from(lifted(&resp));
                seen.clicked += usize::from(resp.clicked());
            });
            out.textures_delta.clear();
        };
        let events = |phase, pos: Pos2| {
            let mut v = Vec::new();
            if touch {
                v.push(Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase,
                    pos,
                    force: None,
                });
            }
            v.push(Event::PointerMoved(pos));
            if phase != TouchPhase::Move {
                v.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: phase == TouchPhase::Start,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            v
        };
        show(0, Vec::new());
        show(1, events(TouchPhase::Start, at));
        for n in 0..frames {
            show(2 + n, Vec::new());
        }
        let end = at + vec2(then, 0.0);
        if then > 0.0 {
            show(2 + frames, events(TouchPhase::Move, end));
        }
        show(3 + frames, events(TouchPhase::End, end));
        show(4 + frames, Vec::new());
        seen
    }

    #[test]
    fn a_short_press_is_a_click_and_nothing_else() {
        for touch in [false, true] {
            let seen = press(Kind::Held, touch, 0.3, 0.0);
            let click = Seen {
                clicked: 1,
                ..Seen::default()
            };
            assert_eq!(seen, click, "Berührung {touch}");
        }
    }

    #[test]
    fn holding_fires_once_and_never_clicks() {
        for touch in [false, true] {
            for secs in [0.6, 0.75, 2.0] {
                let seen = press(Kind::Held, touch, secs, 0.0);
                let once = Seen {
                    held: 1,
                    ..Seen::default()
                };
                assert_eq!(seen, once, "Berührung {touch}, {secs} s");
            }
        }
    }

    #[test]
    fn a_context_menu_opens_by_touch_after_half_a_second_and_stays_open() {
        assert!(!press(Kind::Menu, true, 0.4, 0.0).menu);
        let seen = press(Kind::Menu, true, 0.6, 0.0);
        assert!(seen.menu && seen.clicked == 0, "{seen:?}");
        // Mit der Maus öffnet nur die rechte Taste.
        assert!(!press(Kind::Menu, false, 0.7, 0.0).menu);
    }

    #[test]
    fn dragging_after_holding_lifts_the_element_once() {
        assert_eq!(press(Kind::Menu, true, 0.6, 40.0).lifted, 1);
        assert_eq!(press(Kind::Menu, true, 0.6, 4.0).lifted, 0);
        assert_eq!(press(Kind::Menu, true, 0.2, 40.0).lifted, 0);
    }

    #[test]
    fn holding_repeats_after_the_first_step() {
        assert_eq!(press(Kind::Repeat, true, 0.3, 0.0).repeats, 0);
        // 0,5 s bis zum ersten, dann alle 0,15 s ein weiterer Schritt.
        let n = press(Kind::Repeat, false, 1.2, 0.0).repeats;
        assert!((4..=6).contains(&n), "{n}");
    }

    /// Wischt über eine Liste und meldet, wie weit sie gescrollt ist und ob ein
    /// Eintrag gezogen wurde.
    fn swipe(touch: bool) -> (f32, bool) {
        let ctx = egui::Context::default();
        let (mut offset, mut carried) = (0.0, false);
        let mut show = |n: usize, y: Option<(TouchPhase, f32)>| {
            let mut events = Vec::new();
            if let Some((phase, y)) = y {
                let pos = pos2(50.0, y);
                if touch {
                    events.push(Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(1),
                        phase,
                        pos,
                        force: None,
                    });
                }
                events.push(Event::PointerMoved(pos));
                if phase != TouchPhase::Move {
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: phase == TouchPhase::Start,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200.0, 400.0))),
                time: Some(n as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                begin_frame(ui.ctx());
                let area = scroll_area_id(ui, "liste");
                let shown = egui::ScrollArea::vertical()
                    .id_salt("liste")
                    .show(ui, |ui| {
                        for i in 0..20 {
                            let size = vec2(100.0, 90.0);
                            let (_, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                            if !swipe_scrolls(&resp, area) {
                                resp.dnd_set_drag_payload(i);
                            }
                        }
                    });
                assert_eq!(shown.id, area);
                offset = shown.state.clamped_offset().y;
                carried |= egui::DragAndDrop::has_any_payload(ui.ctx());
            });
            out.textures_delta.clear();
        };
        show(0, None);
        show(1, None);
        show(2, Some((TouchPhase::Start, 350.0)));
        for n in 0..15 {
            let y = 350.0 - 20.0 * (n + 1) as f32;
            show(3 + n, Some((TouchPhase::Move, y)));
        }
        show(18, Some((TouchPhase::End, 50.0)));
        (offset, carried)
    }

    #[test]
    fn a_finger_scrolls_the_list_and_the_mouse_drags_the_entry() {
        let (offset, carried) = swipe(true);
        assert!(offset > 200.0 && !carried, "{offset} {carried}");
        assert_eq!(swipe(false), (0.0, true));
    }

    #[test]
    fn dragging_near_an_edge_scrolls_towards_it() {
        let view = egui::Rangef::new(100.0, 700.0);
        assert_eq!(edge_speed(view, 400.0), 0.0);
        assert!(edge_speed(view, 110.0) > edge_speed(view, 140.0));
        assert!(edge_speed(view, 690.0) < 0.0);
        // Über den Rand hinaus wird es nicht noch schneller.
        assert_eq!(edge_speed(view, 40.0), edge_speed(view, 100.0));
        assert_eq!(edge_speed(egui::Rangef::new(5.0, 5.0), 5.0), 0.0);
    }

    #[test]
    fn the_ring_appears_late_and_closes_in_time() {
        assert_eq!(progress(0.05), None);
        assert_eq!(progress(RING_DELAY_SECS), Some(0.0));
        assert_eq!(progress(LONG_PRESS_SECS), Some(1.0));
        assert_eq!(progress(3.0), Some(1.0));
    }
}

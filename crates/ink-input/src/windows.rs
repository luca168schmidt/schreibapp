//! Windows-Backend: Fenster-Subclassing und Pointer-API.
//!
//! Alle `unsafe`-Blöcke dieser Crate befinden sich hier.

use crate::convert::{self, pen};
use crate::{AttachError, PenCursor, PenPhase, PenSample, Shared, Sink};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, ScreenToClient,
};
use windows_sys::Win32::UI::Controls::{
    FEEDBACK_PEN_BARRELVISUALIZATION, FEEDBACK_PEN_PRESSANDHOLD, FEEDBACK_PEN_RIGHTTAP,
    SetWindowFeedbackSetting,
};
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerDeviceRects, GetPointerPenInfoHistory, GetPointerType, POINTER_PEN_INFO,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::TabletPC::{
    TABLET_DISABLE_PENBARRELFEEDBACK, TABLET_DISABLE_PENTAPFEEDBACK, TABLET_DISABLE_PRESSANDHOLD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSOR_SUPPRESSED, CURSORINFO, CreateIconIndirect, DestroyCursor,
    GetCursorInfo, GetCursorPos, HCURSOR, HTCLIENT, ICONINFO, IDC_ARROW, LoadCursorW, PT_PEN,
    RemovePropW, SetCursor, SetPropW, WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN,
    WM_POINTERENTER, WM_POINTERLEAVE, WM_POINTERUP, WM_POINTERUPDATE, WM_SETCURSOR,
};

/// Eindeutige ID unseres Subclass-Hooks.
const SUBCLASS_ID: usize = 0x5348_4E54; // "SHNT"
/// Maximale Anzahl an Zwischenpunkten pro Nachricht.
const HISTORY_CAP: usize = 128;

/// Zustand des Hooks, lebt so lange wie das Fenster bzw. der [`Hook`].
struct HookState {
    sink: Sink,
    /// Zeiger-ID, deren Kontakt gerade von der Schreibfläche verbraucht wird.
    capturing: Option<u32>,
    history: Vec<POINTER_PEN_INFO>,
    /// Zwischengespeicherter Kreis-Zeiger (Durchmesser, Handle).
    circle: Option<(u32, HCURSOR)>,
}

/// Entfernt den Hook beim Drop wieder.
pub(crate) struct Hook {
    hwnd: HWND,
    state: *mut HookState,
}

// Der Hook wird nur auf dem Fenster-Thread benutzt; die App hält ihn nur, um
// ihn beim Beenden zu entfernen. Rohzeiger sind dafür nicht Send/Sync.
// SAFETY: `state` wird ausschließlich von der Fensterprozedur (UI-Thread) und
// beim Drop (ebenfalls UI-Thread, eframe-App) angefasst.
unsafe impl Send for Hook {}

impl Hook {
    pub(crate) fn install(window: &impl HasWindowHandle, sink: Sink) -> Result<Self, AttachError> {
        let handle = window
            .window_handle()
            .map_err(|e| AttachError::NoWindowHandle(e.to_string()))?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return Err(AttachError::NoWindowHandle("kein Win32-Fenster".into()));
        };
        let hwnd = win32.hwnd.get() as HWND;
        let state = Box::into_raw(Box::new(HookState {
            sink,
            capturing: None,
            history: vec![POINTER_PEN_INFO::default(); HISTORY_CAP],
            circle: None,
        }));
        // SAFETY: `hwnd` ist ein gültiges Fenster dieses Threads; `state` bleibt
        // gültig, bis der Hook entfernt wird (Drop oder WM_NCDESTROY).
        let ok =
            unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, state as usize) };
        if ok == 0 {
            // SAFETY: Der Hook wurde nicht installiert, wir besitzen `state` allein.
            drop(unsafe { Box::from_raw(state) });
            return Err(AttachError::Os("SetWindowSubclass fehlgeschlagen".into()));
        }
        // SAFETY: gültiges Fenster dieses Threads.
        unsafe { disable_pen_feedback(hwnd) };
        tracing::info!("Windows-Stifteingabe aktiv (Pointer API)");
        Ok(Self { hwnd, state })
    }
}

impl Hook {
    /// Setzt den gewünschten Zeiger sofort, falls er gerade über der Schreibfläche steht.
    pub(crate) fn apply_cursor(&self, shared: &Shared) {
        // SAFETY: Wird vom UI-Thread aufgerufen, auf dem auch die Fensterprozedur
        // läuft; sie ist in diesem Moment nicht aktiv (kein Aliasing).
        let state = unsafe { &mut *self.state };
        // SAFETY: gültiges Fenster dieses Threads.
        unsafe {
            if cursor_in_capture(self.hwnd, shared) {
                set_cursor(state, shared.cursor());
            }
        }
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: Entfernt unseren Hook; schlägt fehl, wenn das Fenster bereits
        // zerstört ist – dann hat WM_NCDESTROY den Zustand schon freigegeben.
        let removed = unsafe { RemoveWindowSubclass(self.hwnd, Some(subclass_proc), SUBCLASS_ID) };
        if removed != 0 {
            // SAFETY: Fenster lebt noch (Hook ließ sich entfernen).
            unsafe { remove_pen_property(self.hwnd) };
            // SAFETY: Nach dem Entfernen greift die Fensterprozedur nicht mehr zu.
            let state = unsafe { Box::from_raw(self.state) };
            if let Some((_, h)) = state.circle {
                // SAFETY: Handle stammt aus CreateIconIndirect und wird nicht mehr benutzt.
                unsafe { DestroyCursor(h) };
            }
        }
    }
}

/// Name der Fenster-Eigenschaft, mit der der Tablet-Dienst Stiftgesten pro
/// Fenster abschaltet (nullterminiertes UTF-16).
const TABLET_PROPERTY_NAME: &str = "MicrosoftTabletPenServiceProperty";
const TABLET_PROPERTY: [u16; TABLET_PROPERTY_NAME.len() + 1] = utf16z(TABLET_PROPERTY_NAME);

/// ASCII-Text als nullterminiertes UTF-16 (zur Übersetzungszeit).
const fn utf16z<const N: usize>(s: &str) -> [u16; N] {
    let bytes = s.as_bytes();
    let mut out = [0u16; N];
    let mut i = 0;
    while i < bytes.len() && i + 1 < N {
        out[i] = bytes[i] as u16;
        i += 1;
    }
    out
}

/// Schaltet die Rückmeldungen von Windows für den Stift in diesem Fenster ab:
/// Kreis beim Drücken der Seitentaste, Rechtsklick per Seitentaste und
/// „Gedrückt halten = Rechtsklick“. So kann die App die Seitentaste selbst
/// belegen (Lasso), ohne dass ein Kontextmenü oder Ring erscheint.
///
/// # Safety
/// `hwnd` muss ein gültiges Fenster des aufrufenden Threads sein.
unsafe fn disable_pen_feedback(hwnd: HWND) {
    let off: windows_sys::core::BOOL = 0;
    let size = std::mem::size_of::<windows_sys::core::BOOL>() as u32;
    for feedback in [
        FEEDBACK_PEN_BARRELVISUALIZATION,
        FEEDBACK_PEN_RIGHTTAP,
        FEEDBACK_PEN_PRESSANDHOLD,
    ] {
        // SAFETY: Zeiger auf einen BOOL mit passender Größe, lebt über den Aufruf.
        let ok =
            unsafe { SetWindowFeedbackSetting(hwnd, feedback, 0, size, (&raw const off).cast()) };
        if ok == 0 {
            tracing::warn!("SetWindowFeedbackSetting({feedback}) fehlgeschlagen");
        }
    }
    // Älterer Weg über den Tablet-Dienst (wirkt auch auf Wisp/Ink-Gesten).
    let flags = TABLET_DISABLE_PRESSANDHOLD
        | TABLET_DISABLE_PENTAPFEEDBACK
        | TABLET_DISABLE_PENBARRELFEEDBACK;
    // SAFETY: nullterminierter Name; der Wert ist eine Bitmaske, kein Zeiger.
    let ok = unsafe {
        SetPropW(
            hwnd,
            TABLET_PROPERTY.as_ptr(),
            std::ptr::without_provenance_mut(flags as usize),
        )
    };
    if ok == 0 {
        tracing::warn!("MicrosoftTabletPenServiceProperty konnte nicht gesetzt werden");
    }
}

/// Entfernt die Fenster-Eigenschaft aus [`disable_pen_feedback`] wieder.
///
/// # Safety
/// `hwnd` muss ein Fenster des aufrufenden Threads sein (darf schon zerstört sein).
unsafe fn remove_pen_property(hwnd: HWND) {
    // SAFETY: nullterminierter Name; ein fehlender Eintrag ist kein Fehler.
    unsafe { RemovePropW(hwnd, TABLET_PROPERTY.as_ptr()) };
}

const fn loword(w: WPARAM) -> u32 {
    (w & 0xFFFF) as u32
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Fenster wird zerstört: Hook entfernen und Zustand freigeben.
        unsafe {
            RemoveWindowSubclass(hwnd, Some(subclass_proc), id);
            remove_pen_property(hwnd);
            drop(Box::from_raw(data as *mut HookState));
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
    }

    if msg == WM_SETCURSOR && data != 0 && loword(lparam as WPARAM) == HTCLIENT {
        // SAFETY: siehe unten (HookState, UI-Thread).
        let state = unsafe { &mut *(data as *mut HookState) };
        let shared = std::sync::Arc::clone(&state.sink.shared);
        shared
            .setcursor_seen
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let wanted = shared.cursor();
        // SAFETY: gültiges Fenster dieses Threads.
        if wanted != PenCursor::Default && unsafe { cursor_in_capture(hwnd, &shared) } {
            // SAFETY: wie oben.
            unsafe { set_cursor(state, wanted) };
            shared
                .setcursor_applied
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return 1;
        }
    }

    let is_pointer = matches!(
        msg,
        WM_POINTERDOWN
            | WM_POINTERUPDATE
            | WM_POINTERUP
            | WM_POINTERENTER
            | WM_POINTERLEAVE
            | WM_POINTERCAPTURECHANGED
    );
    if is_pointer && data != 0 {
        // SAFETY: `data` zeigt auf unseren HookState (siehe `install`); die
        // Fensterprozedur läuft nur auf dem UI-Thread, daher kein Aliasing.
        let state = unsafe { &mut *(data as *mut HookState) };
        // SAFETY: Aufrufe der Pointer-API mit gültigem Fenster.
        if unsafe { handle_pointer(state, hwnd, msg, wparam) } {
            return 0;
        }
    }
    // SAFETY: Standardweiterleitung an die ursprüngliche Fensterprozedur.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Verarbeitet eine Pointer-Nachricht. Gibt `true` zurück, wenn sie verbraucht wurde.
unsafe fn handle_pointer(state: &mut HookState, hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    let pointer_id = loword(wparam);
    let mut ptype = 0;
    // SAFETY: gültiger Ausgabezeiger.
    if unsafe { GetPointerType(pointer_id, &mut ptype) } == 0 || ptype != PT_PEN {
        return false;
    }

    match msg {
        WM_POINTERENTER => {
            state.sink.shared.set_in_range(true);
            return false;
        }
        WM_POINTERLEAVE => {
            state.sink.shared.set_in_range(false);
            let leave = leave_sample(pointer_id, PenPhase::Leave);
            state.sink.shared.set_latest(leave);
            send(state, leave);
            return false;
        }
        WM_POINTERCAPTURECHANGED => {
            if state.capturing == Some(pointer_id) {
                state.capturing = None;
                send(state, leave_sample(pointer_id, PenPhase::Cancel));
                return true;
            }
            return false;
        }
        _ => {}
    }

    // Alle seit der letzten Nachricht angefallenen Punkte holen (neueste zuerst).
    let mut count = u32::try_from(state.history.len()).unwrap_or(1);
    // SAFETY: Puffer hat `count` Einträge.
    if unsafe { GetPointerPenInfoHistory(pointer_id, &mut count, state.history.as_mut_ptr()) } == 0
    {
        return false;
    }
    let n = (count as usize).min(state.history.len());
    if n == 0 {
        return false;
    }

    // Umrechnung Bildschirm → Client.
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: gültiger Ausgabezeiger.
    unsafe { ScreenToClient(hwnd, &mut origin) };
    let device = state.history[0].pointerInfo.sourceDevice;
    // SAFETY: `device` stammt aus der Pointer-API.
    let rects = unsafe { device_rects(device) };

    let newest = state.history[0];
    let newest_pos = to_client(&newest, rects, origin);
    let newest_phase = convert::phase_from_flags(newest.pointerInfo.pointerFlags);

    let consume = match newest_phase {
        PenPhase::Down => {
            if state.sink.shared.capture_contains(newest_pos) {
                state.capturing = Some(pointer_id);
                true
            } else {
                false
            }
        }
        PenPhase::Move | PenPhase::Up | PenPhase::Cancel => state.capturing == Some(pointer_id),
        PenPhase::Hover | PenPhase::Leave => false,
    };

    let received = std::time::Instant::now();
    let batch = u16::try_from(n).unwrap_or(u16::MAX);
    let newest_sample = PenSample {
        received,
        batch,
        ..make_sample(pointer_id, &newest, newest_phase, newest_pos)
    };
    state.sink.shared.set_latest(newest_sample);
    if consume || newest_phase == PenPhase::Hover {
        for i in (0..n).rev() {
            let info = state.history[i];
            let phase = convert::phase_from_flags(info.pointerInfo.pointerFlags);
            let sample = PenSample {
                received,
                batch,
                ..make_sample(pointer_id, &info, phase, to_client(&info, rects, origin))
            };
            send(state, sample);
        }
    }

    if matches!(newest_phase, PenPhase::Up | PenPhase::Cancel)
        && state.capturing == Some(pointer_id)
    {
        state.capturing = None;
    }
    consume
}

/// Steht der Systemzeiger über der Schreibfläche?
unsafe fn cursor_in_capture(hwnd: HWND, shared: &Shared) -> bool {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: gültige Ausgabezeiger, gültiges Fenster.
    unsafe {
        if GetCursorPos(&mut p) == 0 || ScreenToClient(hwnd, &mut p) == 0 {
            return false;
        }
    }
    shared.capture_contains([p.x as f32, p.y as f32])
}

unsafe fn set_cursor(state: &mut HookState, wanted: PenCursor) {
    // SAFETY: Systemaufrufe mit gültigen bzw. Null-Handles.
    unsafe {
        match wanted {
            PenCursor::Default => {
                SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW));
            }
            PenCursor::Hidden => {
                SetCursor(std::ptr::null_mut());
            }
            PenCursor::Circle { diameter_px } => {
                let handle = match state.circle {
                    Some((d, h)) if d == diameter_px => Some(h),
                    _ => create_circle_cursor(diameter_px).inspect(|&h| {
                        if let Some((_, old)) = state.circle.replace((diameter_px, h)) {
                            SetCursor(h);
                            DestroyCursor(old);
                        }
                    }),
                };
                SetCursor(handle.unwrap_or(std::ptr::null_mut()));
            }
        }
    }
}

/// Erzeugt einen runden Zeiger (dunkler Ring mit hellem Innenrand, leicht
/// gefüllt) mit Hotspot in der Mitte. Kantenglättung über den Alphakanal.
fn create_circle_cursor(diameter_px: u32) -> Option<HCURSOR> {
    let size = diameter_px.clamp(4, PenCursor::MAX_DIAMETER_PX) + 4;
    let n = size as usize;
    let c = size as f32 / 2.0;
    let r = diameter_px as f32 / 2.0;
    let mut pixels = vec![0u32; n * n];
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            // Abstand zur Ringmitte → Deckung des 1,5 px breiten dunklen Rings.
            let dark = (1.25 - (d - r).abs()).clamp(0.0, 1.0);
            // Heller Ring direkt innen für Kontrast auf dunkler Tinte.
            let light = (1.0 - (d - (r - 1.5)).abs()).clamp(0.0, 1.0) * (1.0 - dark);
            let fill = if d < r - 1.5 { 0.12 } else { 0.0 };
            let a = (dark * 0.9 + light * 0.8 + fill).min(1.0);
            if a <= 0.0 {
                continue;
            }
            let v = ((light * 0.8 + fill) * 255.0 / a.max(1e-3)).clamp(40.0, 255.0) as u32;
            let v = if dark > light { 60 } else { v };
            let a8 = (a * 255.0) as u32;
            pixels[y * n + x] = (a8 << 24) | (v << 16) | (v << 8) | v;
        }
    }
    let side = i32::try_from(size).ok()?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: gültige BITMAPINFO; `bits` erhält einen Zeiger auf n*n*4 Bytes.
    unsafe {
        let color = CreateDIBSection(
            std::ptr::null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if color.is_null() || bits.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), n * n);
        let mask_bytes = vec![0u8; n.div_ceil(16) * 2 * n];
        let mask = CreateBitmap(side, side, 1, 1, mask_bytes.as_ptr().cast());
        let icon = ICONINFO {
            fIcon: 0,
            xHotspot: size / 2,
            yHotspot: size / 2,
            hbmMask: mask,
            hbmColor: color,
        };
        let cursor = CreateIconIndirect(&icon);
        DeleteObject(color);
        if !mask.is_null() {
            DeleteObject(mask);
        }
        (!cursor.is_null()).then_some(cursor)
    }
}

unsafe fn device_rects(device: HANDLE) -> Option<([i32; 4], [i32; 4])> {
    let mut dev = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut disp = dev;
    // SAFETY: gültige Ausgabezeiger.
    if unsafe { GetPointerDeviceRects(device, &mut dev, &mut disp) } == 0 {
        return None;
    }
    Some((
        [dev.left, dev.top, dev.right, dev.bottom],
        [disp.left, disp.top, disp.right, disp.bottom],
    ))
}

fn to_client(
    info: &POINTER_PEN_INFO,
    rects: Option<([i32; 4], [i32; 4])>,
    origin: POINT,
) -> [f32; 2] {
    let pi = &info.pointerInfo;
    let screen = rects
        .and_then(|(dev, disp)| {
            convert::himetric_to_screen(
                [pi.ptHimetricLocation.x, pi.ptHimetricLocation.y],
                dev,
                disp,
            )
        })
        .unwrap_or([pi.ptPixelLocation.x as f32, pi.ptPixelLocation.y as f32]);
    [screen[0] + origin.x as f32, screen[1] + origin.y as f32]
}

fn make_sample(
    pointer_id: u32,
    info: &POINTER_PEN_INFO,
    phase: PenPhase,
    pos_px: [f32; 2],
) -> PenSample {
    let has_pressure = info.penMask & pen::MASK_PRESSURE != 0;
    let in_contact = matches!(phase, PenPhase::Down | PenPhase::Move);
    let pressure = if has_pressure {
        convert::normalize_pressure(info.pressure)
    } else if in_contact {
        1.0
    } else {
        0.0
    };
    PenSample {
        pointer_id,
        phase,
        pos_px,
        pressure,
        has_pressure,
        tilt_x: if info.penMask & pen::MASK_TILT_X != 0 {
            convert::clamp_tilt(info.tiltX)
        } else {
            0
        },
        tilt_y: if info.penMask & pen::MASK_TILT_Y != 0 {
            convert::clamp_tilt(info.tiltY)
        } else {
            0
        },
        rotation: if info.penMask & pen::MASK_ROTATION != 0 {
            u16::try_from(info.rotation % 360).unwrap_or(0)
        } else {
            0
        },
        eraser: info.penFlags & (pen::FLAG_ERASER | pen::FLAG_INVERTED) != 0,
        barrel: info.penFlags & pen::FLAG_BARREL != 0,
        time_ms: info.pointerInfo.dwTime,
        received: std::time::Instant::now(),
        batch: 1,
    }
}

fn leave_sample(pointer_id: u32, phase: PenPhase) -> PenSample {
    PenSample {
        pointer_id,
        phase,
        pos_px: [0.0, 0.0],
        pressure: 0.0,
        has_pressure: false,
        tilt_x: 0,
        tilt_y: 0,
        rotation: 0,
        eraser: false,
        barrel: false,
        time_ms: 0,
        received: std::time::Instant::now(),
        batch: 1,
    }
}

/// Zustand des Systemzeigers: (sichtbar, vom System unterdrückt wegen Stift/Touch).
pub(crate) fn system_cursor_state() -> Option<(bool, bool)> {
    let mut info = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: gültiger Ausgabezeiger mit gesetzter Größe.
    if unsafe { GetCursorInfo(&mut info) } == 0 {
        return None;
    }
    Some((
        info.flags & CURSOR_SHOWING != 0,
        info.flags & CURSOR_SUPPRESSED != 0,
    ))
}

fn send(state: &HookState, sample: PenSample) {
    if state.sink.tx.send(sample).is_ok() {
        (state.sink.waker)();
    }
}

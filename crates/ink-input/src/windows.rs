//! Windows-Backend: Fenster-Subclassing und Pointer-API.
//!
//! Alle `unsafe`-Blöcke dieser Crate befinden sich hier.

use crate::convert::{self, pen};
use crate::{AttachError, PenPhase, PenSample, Sink};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerDeviceRects, GetPointerPenInfoHistory, GetPointerType, POINTER_PEN_INFO,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PT_PEN, WM_NCDESTROY, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERENTER,
    WM_POINTERLEAVE, WM_POINTERUP, WM_POINTERUPDATE,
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
        tracing::info!("Windows-Stifteingabe aktiv (Pointer API)");
        Ok(Self { hwnd, state })
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: Entfernt unseren Hook; schlägt fehl, wenn das Fenster bereits
        // zerstört ist – dann hat WM_NCDESTROY den Zustand schon freigegeben.
        let removed = unsafe { RemoveWindowSubclass(self.hwnd, Some(subclass_proc), SUBCLASS_ID) };
        if removed != 0 {
            // SAFETY: Nach dem Entfernen greift die Fensterprozedur nicht mehr zu.
            drop(unsafe { Box::from_raw(self.state) });
        }
    }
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
            drop(Box::from_raw(data as *mut HookState));
            return DefSubclassProc(hwnd, msg, wparam, lparam);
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
            send(state, leave_sample(pointer_id, PenPhase::Leave));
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

    if consume || newest_phase == PenPhase::Hover {
        for i in (0..n).rev() {
            let info = state.history[i];
            let phase = convert::phase_from_flags(info.pointerInfo.pointerFlags);
            let sample = make_sample(pointer_id, &info, phase, to_client(&info, rects, origin));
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
    }
}

fn send(state: &HookState, sample: PenSample) {
    if state.sink.tx.send(sample).is_ok() {
        (state.sink.waker)();
    }
}

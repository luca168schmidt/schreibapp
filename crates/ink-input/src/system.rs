//! Kleine Windows-Systemfunktionen: Fenster nach vorne holen lassen,
//! Dateizuordnungen (nur für den angemeldeten Benutzer, `HKCU`),
//! Bildschirmfoto des eigenen Monitors und Zählerstand der Zwischenablage.
//!
//! Auf anderen Plattformen sind die Funktionen wirkungslos bzw. melden einen Fehler.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Ein Registry-Eintrag unter `HKEY_CURRENT_USER`: Schlüssel, Wertname (`None` =
/// Standardwert), Text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegValue {
    pub key: String,
    pub name: Option<String>,
    pub data: String,
}

/// Erlaubt jedem Prozess (konkret: der schon laufenden Schreibapp), sein Fenster
/// in den Vordergrund zu holen. Muss der zweite Start aufrufen, bevor er die
/// Datei an die laufende Instanz übergibt – sonst blinkt nur die Taskleiste.
pub fn allow_foreground_any() {
    imp::allow_foreground_any();
}

/// Schreibt die Einträge (legt Schlüssel bei Bedarf an).
///
/// # Errors
/// Windows-Fehlercode als Text, wenn ein Eintrag nicht geschrieben werden konnte.
pub fn write_registry(values: &[RegValue]) -> Result<(), String> {
    imp::write_registry(values)
}

/// Löscht die Schlüssel samt Unterschlüsseln bzw. einzelne Werte.
/// Fehlende Einträge sind kein Fehler.
///
/// # Errors
/// Windows-Fehlercode als Text.
pub fn delete_registry(keys: &[String], values: &[(String, String)]) -> Result<(), String> {
    imp::delete_registry(keys, values)
}

/// Liest einen Textwert (`None` = Standardwert des Schlüssels).
#[must_use]
pub fn read_registry(key: &str, name: Option<&str>) -> Option<String> {
    imp::read_registry(key, name)
}

/// Teilt dem Explorer mit, dass sich Dateizuordnungen geändert haben.
pub fn notify_associations_changed() {
    imp::notify_associations_changed();
}

/// Bildschirmfoto eines Monitors: RGBA, Zeilen von oben nach unten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    /// Breite und Höhe in physischen Pixeln.
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

/// Win32-Fensterhandle als Zahl (zum Aufbewahren in der App); `None`, wenn das
/// Fenster kein Win32-Fenster ist.
#[must_use]
pub fn window_id(window: &impl HasWindowHandle) -> Option<isize> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Fotografiert den ganzen Monitor, auf dem das Fenster liegt (bei einem
/// minimierten Fenster: auf dem es zuletzt lag).
///
/// # Errors
/// Fehlertext, wenn ein GDI-Aufruf scheitert oder die Plattform kein Windows ist.
pub fn capture_window_monitor(window: isize) -> Result<Screenshot, String> {
    imp::capture_window_monitor(window)
}

/// Zählerstand der Zwischenablage: ändert sich bei jedem Kopieren (in jedem
/// Programm). `None`, wenn das System ihn nicht liefert.
#[must_use]
pub fn clipboard_sequence() -> Option<u32> {
    imp::clipboard_sequence()
}

/// Wandelt GDI-Pixel (BGRA, Alpha undefiniert) in deckendes RGBA um.
#[cfg_attr(not(windows), allow(dead_code))]
fn bgra_to_rgba(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use super::{RegValue, Screenshot};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::Graphics::Gdi as gdi;
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
        RegSetKeyValueW,
    };
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn allow_foreground_any() {
        // SAFETY: einfache API ohne Zeiger.
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
        }
    }

    pub(super) fn write_registry(values: &[RegValue]) -> Result<(), String> {
        for v in values {
            let key = wide(&v.key);
            let name = v.name.as_deref().map(wide);
            let data = wide(&v.data);
            let bytes = u32::try_from(data.len() * 2).map_err(|e| e.to_string())?;
            // SAFETY: alle Zeiger zeigen auf nullterminierte UTF-16-Puffer, die bis
            // zum Ende des Aufrufs leben; `bytes` ist die Länge von `data` in Bytes.
            let rc = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                    REG_SZ,
                    data.as_ptr().cast(),
                    bytes,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(format!("Registry {}: Fehler {rc}", v.key));
            }
        }
        Ok(())
    }

    pub(super) fn delete_registry(
        keys: &[String],
        values: &[(String, String)],
    ) -> Result<(), String> {
        for (k, n) in values {
            let (kw, nw) = (wide(k), wide(n));
            // SAFETY: nullterminierte Puffer, leben bis zum Ende des Aufrufs.
            let rc = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, kw.as_ptr(), nw.as_ptr()) };
            if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
                return Err(format!("Registry {k}\\{n}: Fehler {rc}"));
            }
        }
        for k in keys {
            let kw = wide(k);
            // SAFETY: nullterminierter Puffer, lebt bis zum Ende des Aufrufs.
            let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, kw.as_ptr()) };
            if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
                return Err(format!("Registry {k}: Fehler {rc}"));
            }
        }
        Ok(())
    }

    pub(super) fn read_registry(key: &str, name: Option<&str>) -> Option<String> {
        let kw = wide(key);
        let nw = name.map(wide);
        let mut buf = vec![0u16; 2048];
        let mut len = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: Puffer und Längenangabe passen zusammen; Typ wird nicht abgefragt.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                kw.as_ptr(),
                nw.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let chars = usize::try_from(len).ok()? / 2;
        buf.truncate(chars);
        while buf.last() == Some(&0) {
            buf.pop();
        }
        Some(String::from_utf16_lossy(&buf))
    }

    pub(super) fn clipboard_sequence() -> Option<u32> {
        // SAFETY: einfache API ohne Parameter.
        let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        // 0 = kein Zugriff auf die Zwischenablage (z. B. andere Fensterstation).
        (n != 0).then_some(n)
    }

    /// Gibt die GDI-Objekte in jedem Fall wieder frei.
    struct Gdi {
        screen: gdi::HDC,
        mem: gdi::HDC,
        bitmap: gdi::HBITMAP,
    }

    impl Drop for Gdi {
        fn drop(&mut self) {
            // SAFETY: Handles stammen aus GetDC/CreateCompatibleDC/CreateCompatibleBitmap
            // und werden genau einmal freigegeben; null wird übersprungen.
            unsafe {
                if !self.bitmap.is_null() {
                    gdi::DeleteObject(self.bitmap);
                }
                if !self.mem.is_null() {
                    gdi::DeleteDC(self.mem);
                }
                if !self.screen.is_null() {
                    gdi::ReleaseDC(std::ptr::null_mut(), self.screen);
                }
            }
        }
    }

    pub(super) fn capture_window_monitor(window: isize) -> Result<Screenshot, String> {
        use windows_sys::Win32::Foundation::HWND;
        let hwnd = window as HWND;
        // SAFETY: MonitorFromWindow verträgt auch ungültige Handles (liefert dann
        // mit DEFAULTTONEAREST den Hauptmonitor).
        let monitor = unsafe { gdi::MonitorFromWindow(hwnd, gdi::MONITOR_DEFAULTTONEAREST) };
        if monitor.is_null() {
            return Err("Bildschirm des Fensters nicht gefunden".into());
        }
        // SAFETY: MONITORINFO ist ein reines C-Struct; Nullen sind gültig.
        let mut info: gdi::MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize =
            u32::try_from(std::mem::size_of::<gdi::MONITORINFO>()).map_err(|e| e.to_string())?;
        // SAFETY: `info` ist beschreibbar und `cbSize` gesetzt.
        if unsafe { gdi::GetMonitorInfoW(monitor, &mut info) } == 0 {
            return Err("Bildschirmgröße nicht ermittelbar".into());
        }
        let r = info.rcMonitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return Err("Bildschirm hat keine Fläche".into());
        }
        let mut g = Gdi {
            screen: std::ptr::null_mut(),
            mem: std::ptr::null_mut(),
            bitmap: std::ptr::null_mut(),
        };
        // SAFETY: GetDC(null) liefert den Gerätekontext des ganzen Bildschirms;
        // Freigabe übernimmt `Gdi::drop`.
        g.screen = unsafe { gdi::GetDC(std::ptr::null_mut()) };
        if g.screen.is_null() {
            return Err("Bildschirm-Gerätekontext nicht verfügbar".into());
        }
        // SAFETY: gültiger Quell-Kontext; Ergebnisse werden geprüft und in `g` freigegeben.
        unsafe {
            g.mem = gdi::CreateCompatibleDC(g.screen);
            g.bitmap = gdi::CreateCompatibleBitmap(g.screen, w, h);
        }
        if g.mem.is_null() || g.bitmap.is_null() {
            return Err("Kein Speicher für das Bildschirmfoto".into());
        }
        // SAFETY: Bitmap in den Speicher-Kontext wählen, kopieren, alte Auswahl
        // wiederherstellen (GetDIBits verlangt eine nicht ausgewählte Bitmap).
        let copied = unsafe {
            let old = gdi::SelectObject(g.mem, g.bitmap);
            let ok = gdi::BitBlt(
                g.mem,
                0,
                0,
                w,
                h,
                g.screen,
                r.left,
                r.top,
                gdi::SRCCOPY | gdi::CAPTUREBLT,
            );
            gdi::SelectObject(g.mem, old);
            ok
        };
        if copied == 0 {
            return Err("Bildschirm konnte nicht kopiert werden".into());
        }
        let (wu, hu) = (
            u32::try_from(w).map_err(|e| e.to_string())?,
            u32::try_from(h).map_err(|e| e.to_string())?,
        );
        let len = usize::try_from(u64::from(wu) * u64::from(hu) * 4).map_err(|e| e.to_string())?;
        let mut rgba = vec![0u8; len];
        // SAFETY: BITMAPINFO ist ein reines C-Struct; Nullen sind gültig.
        let mut bmi: gdi::BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = u32::try_from(std::mem::size_of::<gdi::BITMAPINFOHEADER>())
            .map_err(|e| e.to_string())?;
        bmi.bmiHeader.biWidth = w;
        // Negativ = Zeilen von oben nach unten.
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = gdi::BI_RGB;
        // SAFETY: Puffer fasst genau w*h 32-Bit-Pixel, `bmi` beschreibt dieses Format.
        let lines = unsafe {
            gdi::GetDIBits(
                g.mem,
                g.bitmap,
                0,
                hu,
                rgba.as_mut_ptr().cast(),
                &mut bmi,
                gdi::DIB_RGB_COLORS,
            )
        };
        drop(g);
        if lines != h {
            return Err("Bildschirmfoto konnte nicht gelesen werden".into());
        }
        super::bgra_to_rgba(&mut rgba);
        Ok(Screenshot {
            size: [wu, hu],
            rgba,
        })
    }

    pub(super) fn notify_associations_changed() {
        // SAFETY: dokumentierter Aufruf ohne Elemente.
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{RegValue, Screenshot};

    pub(super) fn allow_foreground_any() {}

    pub(super) fn capture_window_monitor(_window: isize) -> Result<Screenshot, String> {
        Err("Bildschirmausschnitte gibt es nur unter Windows".into())
    }

    pub(super) fn clipboard_sequence() -> Option<u32> {
        None
    }

    pub(super) fn write_registry(_values: &[RegValue]) -> Result<(), String> {
        Err("Dateizuordnungen gibt es nur unter Windows".into())
    }

    pub(super) fn delete_registry(
        _keys: &[String],
        _values: &[(String, String)],
    ) -> Result<(), String> {
        Ok(())
    }

    pub(super) fn read_registry(_key: &str, _name: Option<&str>) -> Option<String> {
        None
    }

    pub(super) fn notify_associations_changed() {}
}

#[cfg(test)]
mod pixel_tests {
    use super::*;

    #[test]
    fn gdi_pixels_become_opaque_rgba() {
        let mut px = vec![10, 20, 30, 0, 1, 2, 3, 77];
        bgra_to_rgba(&mut px);
        assert_eq!(px, vec![30, 20, 10, 255, 3, 2, 1, 255]);
    }

    #[cfg(not(windows))]
    #[test]
    fn capture_reports_error_off_windows() {
        assert!(capture_window_monitor(0).is_err());
        assert_eq!(clipboard_sequence(), None);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn registry_roundtrip_in_test_key() {
        let key = r"Software\Schreibapp-Test\Zuordnung ä".to_owned();
        write_registry(&[RegValue {
            key: key.clone(),
            name: None,
            data: r#""C:\Pfad mit Ü\schreibapp.exe" "%1""#.into(),
        }])
        .unwrap();
        assert_eq!(
            read_registry(&key, None).as_deref(),
            Some(r#""C:\Pfad mit Ü\schreibapp.exe" "%1""#)
        );
        delete_registry(&[r"Software\Schreibapp-Test".to_owned()], &[]).unwrap();
        assert_eq!(read_registry(&key, None), None);
    }
}

//! Kleine Windows-Systemfunktionen: Fenster nach vorne holen lassen,
//! Dateizuordnungen (nur für den angemeldeten Benutzer, `HKCU`),
//! Bildschirmfoto des eigenen Monitors und Zählerstand der Zwischenablage.
//!
//! Auf anderen Plattformen sind die Funktionen wirkungslos bzw. melden einen Fehler.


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

/// Zählerstand der Zwischenablage: ändert sich bei jedem Kopieren (in jedem
/// Programm). `None`, wenn das System ihn nicht liefert.
#[must_use]
pub fn clipboard_sequence() -> Option<u32> {
    imp::clipboard_sequence()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use super::RegValue;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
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
    use super::RegValue;

    pub(super) fn allow_foreground_any() {}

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
mod clipboard_tests {
    #[cfg(not(windows))]
    #[test]
    fn clipboard_sequence_is_none_off_windows() {
        assert_eq!(super::clipboard_sequence(), None);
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

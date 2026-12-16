//! Speicherverbrauch des eigenen Prozesses (für die Leistungsanzeige).

/// Arbeitsspeicher des Prozesses in Bytes (Working Set bzw. RSS), falls ermittelbar.
#[must_use]
pub fn process_memory_bytes() -> Option<u64> {
    imp::current()
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    pub(super) fn current() -> Option<u64> {
        let size = u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS>()).ok()?;
        // SAFETY: Die Struktur ist reine Daten (Nullen gültig); GetCurrentProcess
        // liefert ein Pseudo-Handle, das nicht geschlossen werden muss.
        let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
        counters.cb = size;
        let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
        (ok != 0).then_some(counters.WorkingSetSize as u64)
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn current() -> Option<u64> {
        // /proc/self/statm: Gesamt- und residente Seiten.
        let text = std::fs::read_to_string("/proc/self/statm").ok()?;
        let resident: u64 = text.split_whitespace().nth(1)?.parse().ok()?;
        Some(resident * 4096)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn memory_is_plausible_where_available() {
        if let Some(b) = super::process_memory_bytes() {
            assert!(b > 1024 * 1024, "unter 1 MB ist unplausibel: {b}");
        }
    }
}

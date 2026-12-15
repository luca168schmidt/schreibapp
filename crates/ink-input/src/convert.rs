//! Plattformunabhängige Umrechnungen der Rohdaten (testbar auf jedem System).

use crate::PenPhase;

/// Rechnet eine HIMETRIC-Koordinate des Digitizers in Bildschirmpixel um.
///
/// `device` und `display` sind die Rechtecke aus `GetPointerDeviceRects`
/// (`left, top, right, bottom`). Liefert `None`, wenn das Gerät eine leere
/// Fläche meldet.
#[must_use]
pub fn himetric_to_screen(him: [i32; 2], device: [i32; 4], display: [i32; 4]) -> Option<[f32; 2]> {
    let dev_w = (device[2] - device[0]) as f32;
    let dev_h = (device[3] - device[1]) as f32;
    if dev_w <= 0.0 || dev_h <= 0.0 {
        return None;
    }
    let disp_w = (display[2] - display[0]) as f32;
    let disp_h = (display[3] - display[1]) as f32;
    let x = display[0] as f32 + (him[0] - device[0]) as f32 * disp_w / dev_w;
    let y = display[1] as f32 + (him[1] - device[1]) as f32 * disp_h / dev_h;
    Some([x, y])
}

/// Bits von `POINTER_FLAGS`, die wir auswerten.
pub mod flags {
    pub const INCONTACT: u32 = 0x0000_0004;
    pub const DOWN: u32 = 0x0001_0000;
    pub const UP: u32 = 0x0004_0000;
    pub const CANCELED: u32 = 0x0000_8000;
}

/// Bits von `penFlags` bzw. `penMask`.
pub mod pen {
    pub const FLAG_BARREL: u32 = 1;
    pub const FLAG_INVERTED: u32 = 2;
    pub const FLAG_ERASER: u32 = 4;
    pub const MASK_PRESSURE: u32 = 1;
    pub const MASK_ROTATION: u32 = 2;
    pub const MASK_TILT_X: u32 = 4;
    pub const MASK_TILT_Y: u32 = 8;
}

/// Bestimmt die Phase aus den Pointer-Flags.
#[must_use]
pub fn phase_from_flags(f: u32) -> PenPhase {
    if f & flags::CANCELED != 0 {
        PenPhase::Cancel
    } else if f & flags::DOWN != 0 {
        PenPhase::Down
    } else if f & flags::UP != 0 {
        PenPhase::Up
    } else if f & flags::INCONTACT != 0 {
        PenPhase::Move
    } else {
        PenPhase::Hover
    }
}

/// Windows meldet Druck als `0..=1024`.
#[must_use]
pub fn normalize_pressure(raw: u32) -> f32 {
    (raw.min(1024) as f32) / 1024.0
}

#[must_use]
pub fn clamp_tilt(raw: i32) -> i8 {
    // Nach dem Klemmen auf -90..=90 ist die Umwandlung verlustfrei.
    i8::try_from(raw.clamp(-90, 90)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn himetric_maps_linearly() {
        let device = [0, 0, 26_000, 17_000];
        let display = [100, 50, 2_700, 1_750];
        assert_eq!(
            himetric_to_screen([0, 0], device, display),
            Some([100.0, 50.0])
        );
        assert_eq!(
            himetric_to_screen([26_000, 17_000], device, display),
            Some([2_700.0, 1_750.0])
        );
        let [x, y] = himetric_to_screen([13_000, 8_500], device, display).unwrap();
        assert!((x - 1_400.0).abs() < 1e-3 && (y - 900.0).abs() < 1e-3);
        // Sub-Pixel-Genauigkeit bleibt erhalten.
        let [x, _] = himetric_to_screen([5, 0], device, display).unwrap();
        assert!(x > 100.0 && x < 101.0);
        assert_eq!(himetric_to_screen([1, 1], [0, 0, 0, 10], display), None);
    }

    #[test]
    fn phases() {
        assert_eq!(
            phase_from_flags(flags::DOWN | flags::INCONTACT),
            PenPhase::Down
        );
        assert_eq!(phase_from_flags(flags::INCONTACT), PenPhase::Move);
        assert_eq!(phase_from_flags(flags::UP), PenPhase::Up);
        assert_eq!(phase_from_flags(0), PenPhase::Hover);
        assert_eq!(
            phase_from_flags(flags::CANCELED | flags::UP),
            PenPhase::Cancel
        );
    }

    #[test]
    fn pressure_and_tilt() {
        assert_eq!(normalize_pressure(0), 0.0);
        assert_eq!(normalize_pressure(512), 0.5);
        assert_eq!(normalize_pressure(5000), 1.0);
        assert_eq!(clamp_tilt(-200), -90);
        assert_eq!(clamp_tilt(45), 45);
    }
}

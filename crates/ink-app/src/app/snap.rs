//! Einrasten beim Drehen: Winkel nahe an Vielfachen von [`STEP_DEG`] werden
//! auf diese gelegt (magnetisch – dazwischen bleibt freies Drehen möglich).
//! Gilt für Lasso-Drehen mit dem Stift-Anfasser, Zwei-Finger-Drehen und die
//! Zeichenhilfen (Lineal, Geodreieck).

/// Winkelschritt, auf den eingerastet wird.
pub(super) const STEP_DEG: f32 = 15.0;
/// Fangbereich um jeden Schritt.
pub(super) const TOLERANCE_DEG: f32 = 3.0;

/// Winkel `a` (Bogenmaß) auf das nächste Vielfache von `step` legen, falls er
/// höchstens `tolerance` davon entfernt ist.
#[must_use]
pub(super) fn snap_with(a: f32, step: f32, tolerance: f32) -> f32 {
    if !a.is_finite() || step <= 0.0 {
        return a;
    }
    let snapped = (a / step).round() * step;
    if (a - snapped).abs() <= tolerance {
        snapped
    } else {
        a
    }
}

/// [`snap_with`] mit den Standardwerten (15°, ±3°).
#[must_use]
pub(super) fn snap_angle(a: f32) -> f32 {
    snap_with(a, STEP_DEG.to_radians(), TOLERANCE_DEG.to_radians())
}

/// Einrasten für schrittweise Drehungen (Zwei-Finger-Geste): summiert die
/// rohen Drehschritte und liefert je Schritt die Drehung, die den
/// eingerasteten Gesamtwinkel herstellt.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct RotationSnap {
    raw: f32,
    applied: f32,
}

impl RotationSnap {
    /// Nimmt einen rohen Drehschritt auf und gibt den anzuwendenden Schritt zurück.
    pub(super) fn step(&mut self, delta: f32) -> f32 {
        if !delta.is_finite() {
            return 0.0;
        }
        self.raw += delta;
        let target = snap_angle(self.raw);
        let out = target - self.applied;
        self.applied = target;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(d: f32) -> f32 {
        d.to_radians()
    }

    #[test]
    fn snaps_near_multiples_of_15_degrees() {
        assert!((snap_angle(deg(44.0)) - deg(45.0)).abs() < 1e-5);
        assert!((snap_angle(deg(-31.0)) - deg(-30.0)).abs() < 1e-5);
        assert!((snap_angle(deg(1.5)) - 0.0).abs() < 1e-6);
        // Dazwischen bleibt der Winkel frei.
        assert!((snap_angle(deg(37.0)) - deg(37.0)).abs() < 1e-6);
        assert!(snap_angle(f32::NAN).is_nan());
    }

    #[test]
    fn stepwise_rotation_snaps_total() {
        let mut s = RotationSnap::default();
        // 10 Schritte à 4,4° = 44° → eingerastet 45°.
        let total: f32 = (0..10).map(|_| s.step(deg(4.4))).sum();
        assert!((total - deg(45.0)).abs() < 1e-4, "{}", total.to_degrees());
        // Weiter auf 52,8°: wieder frei.
        let total2 = total + s.step(deg(8.8));
        assert!((total2 - deg(52.8)).abs() < 1e-4);
        // Zurück auf 0: eingerastet.
        let total3 = total2 + s.step(deg(-52.0));
        assert!(total3.abs() < 1e-5);
    }
}

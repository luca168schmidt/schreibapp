//! Werkzeugleiste bei wenig Platz (Hochformat, halber Bildschirm): was zuerst
//! zusammenklappt, damit nichts übereinander liegt.
//!
//! Die Leiste misst jedes Bild, wie breit sie ausgeklappt wäre. Passt das
//! nicht, klappt sie so viele Teile ein wie nötig, die seltensten zuerst.
//! Eingeklappte Knöpfe stehen oben im „⋯“-Menü.

/// Teile der Leiste, die einklappen können.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fold {
    /// Suchfeld: hängt dann unter dem Suchknopf.
    Search,
    /// Aktionen zur Auswahl: Menü „Auswahl“.
    Selection,
    Present,
    Snip,
    Zoom,
    Sticker,
    /// Farbpunkte: nur die aktuelle Farbe, die übrigen im Popover.
    Colors,
    Laser,
    Ruler,
    Text,
    /// Stifte, die gerade nicht gewählt sind.
    Pens,
}

impl Fold {
    /// Reihenfolge des Einklappens.
    const ORDER: [Self; 11] = [
        Self::Search,
        Self::Selection,
        Self::Present,
        Self::Snip,
        Self::Zoom,
        Self::Sticker,
        Self::Colors,
        Self::Laser,
        Self::Ruler,
        Self::Text,
        Self::Pens,
    ];
}

/// Eingeklappte Teile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Folded(u16);

impl Folded {
    #[must_use]
    pub fn has(self, f: Fold) -> bool {
        self.0 & Self::bit(f) != 0
    }

    const fn bit(f: Fold) -> u16 {
        1 << f as u16
    }

    const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Summe der Einsparungen (`saving` je Teil) aller eingeklappten Teile.
    pub fn saved(self, saving: impl Fn(Fold) -> f32) -> f32 {
        Fold::ORDER
            .into_iter()
            .filter(|&f| self.has(f))
            .map(saving)
            .sum()
    }
}

/// So viel Luft muss sein, bevor etwas wieder ausklappt. Ohne sie könnte die
/// Leiste an der Grenze wegen Messfehlern jedes Bild hin und her klappen.
const SLACK: f32 = 1.0;

/// Welche Teile einklappen, damit `full` (Breite ganz ausgeklappt) in `free`
/// passt. `saving` nennt die Einsparung je Teil, 0 = gerade nicht zu sehen.
pub(crate) fn plan(full: f32, free: f32, before: Folded, saving: impl Fn(Fold) -> f32) -> Folded {
    let fit = |free: f32| {
        let mut width = full;
        let mut folded = Folded::default();
        for f in Fold::ORDER {
            if width <= free {
                break;
            }
            let s = saving(f);
            if s > 0.0 {
                width -= s;
                folded.0 |= Folded::bit(f);
            }
        }
        folded
    };
    let (least, roomy) = (fit(free), fit(free - SLACK));
    if !before.contains(least) {
        least
    } else if roomy.contains(before) {
        before
    } else {
        roomy
    }
}

/// So viele Farbpunkte bleiben stehen, bevor andere Knöpfe einklappen.
const DOTS_KEPT: usize = 5;

/// Wie viele von `dots` Farbpunkten (je `width` breit) nicht mehr in die Leiste
/// passen, damit `full` in `free` passt. Mehr eigene Farben verdrängen so keine
/// Werkzeuge; im „+“-Menü stehen immer alle.
pub(crate) fn hidden_dots(full: f32, free: f32, dots: usize, width: f32, before: usize) -> usize {
    let need = |free: f32| {
        let count = ((full - free).max(0.0) / width).ceil() as usize;
        count.min(dots.saturating_sub(DOTS_KEPT))
    };
    // Wie bei `plan`: erst mit etwas Luft wieder mehr zeigen.
    before.clamp(need(free), need(free - SLACK))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_colors_never_push_out_tools() {
        // Alles passt: alle Punkte zu sehen.
        assert_eq!(hidden_dots(1000.0, 1100.0, 20, 30.0, 0), 0);
        // 100 zu breit: vier Punkte weniger, dann passt es ohne Einklappen.
        assert_eq!(hidden_dots(1000.0, 900.0, 20, 30.0, 0), 4);
        assert_eq!(
            plan(1000.0 - 4.0 * 30.0, 900.0, Folded::default(), saving),
            Folded::default()
        );
        // Fünf Punkte bleiben, erst danach klappen Knöpfe ein.
        assert_eq!(hidden_dots(1000.0, 300.0, 20, 30.0, 0), 15);
        assert_eq!(hidden_dots(1000.0, 300.0, 5, 30.0, 0), 0);
        assert_eq!(hidden_dots(1000.0, 300.0, 0, 30.0, 3), 0);
    }

    #[test]
    fn the_number_of_dots_does_not_flicker_at_the_limit() {
        for before in [0, 1] {
            let hidden = hidden_dots(1000.0, 1000.4, 12, 30.0, before);
            assert_eq!(hidden, before);
            assert_eq!(hidden_dots(1000.0, 1000.4, 12, 30.0, hidden), hidden);
        }
        assert_eq!(hidden_dots(1000.0, 1002.0, 12, 30.0, 1), 0);
    }

    fn saving(f: Fold) -> f32 {
        match f {
            Fold::Search | Fold::Selection => 0.0,
            Fold::Colors => 150.0,
            _ => 42.0,
        }
    }

    #[test]
    fn nothing_folds_while_everything_fits() {
        let p = plan(1000.0, 1100.0, Folded::default(), saving);
        assert_eq!(p, Folded::default());
        assert_eq!(p.saved(saving), 0.0);
    }

    #[test]
    fn rare_buttons_fold_first_and_only_as_many_as_needed() {
        let p = plan(1000.0, 930.0, Folded::default(), saving);
        assert!(p.has(Fold::Present) && p.has(Fold::Snip));
        assert!(!p.has(Fold::Zoom) && !p.has(Fold::Colors));
        assert!(!p.has(Fold::Search), "nicht zu sehen, spart nichts");
        assert_eq!(p.saved(saving), 84.0);
    }

    #[test]
    fn the_folded_bar_fits_at_every_width() {
        for free in 540..1100 {
            let free = free as f32;
            let p = plan(1000.0, free, Folded::default(), saving);
            assert!(1000.0 - p.saved(saving) <= free, "{free}: {p:?}");
        }
    }

    /// An der Grenze darf ein kleiner Messfehler nichts umklappen.
    #[test]
    fn a_small_measuring_error_changes_nothing() {
        for free in 540..1100 {
            let free = free as f32;
            for (first, second) in [(1000.0, 1000.5), (1000.0, 999.5)] {
                let p = plan(first, free, Folded::default(), saving);
                let again = plan(second, free, p, saving);
                assert_eq!(plan(first, free, again, saving), again, "{free}");
                assert_eq!(plan(second, free, again, saving), again, "{free}");
            }
        }
    }
}

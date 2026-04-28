//! Checks that a signal cannot see the future, whatever produced it.

use crate::data::Panel;

#[derive(Clone, Copy, Debug)]
pub struct Leak {
    /// Share of compared values that changed. Zero means that nothing leaked.
    pub changed: f64,
    pub cuts: usize,
}

/// Hide everything after a day and compute the signal again. If a value before that day changes,
/// the signal was using data that did not exist yet. This works on any function, so it also covers
/// mistakes that the compiler cannot know about.
pub fn detect(signal: impl Fn(&Panel) -> Vec<f64>, panel: &Panel, cuts: usize) -> Leak {
    /// Days checked before each cut.
    const LOOK: usize = 40;
    let t = panel.days.len();
    let full = signal(panel);
    let (mut compared, mut changed) = (0, 0);
    for c in 1..=cuts {
        let cut = t * (c + 1) / (cuts + 2);
        let short = signal(&panel.until(cut));
        for a in 0..panel.assets.len() {
            for d in cut.saturating_sub(LOOK)..cut {
                let (x, y) = (full[a * t + d], short[a * cut + d]);
                compared += 1;
                let equal = (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-9 * x.abs().max(1.0);
                changed += usize::from(!equal);
            }
        }
    }
    Leak { changed: f64::from(changed as u32) / f64::from(compared.max(1) as u32), cuts }
}

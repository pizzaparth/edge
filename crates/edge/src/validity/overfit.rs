//! Tests that look at every attempt at once. `trials` holds one row of returns per attempt.

use serde::{Deserialize, Serialize};

use crate::backtest::resample::bootstrap_index;
use crate::math::fp::{ln, sq};
use crate::math::random::Random;
use crate::math::stats::line;

/// Returns of every attempt, in equal blocks of days.
#[derive(Clone, Debug, Default)]
pub struct History {
    length: usize,
    data: Vec<f32>,
}

impl History {
    /// Every row must have the same length.
    pub fn push(&mut self, row: &[f32]) {
        if self.data.is_empty() {
            self.length = row.len();
        }
        assert_eq!(self.length, row.len(), "attempts must cover the same days");
        self.data.extend_from_slice(row);
    }

    pub fn len(&self) -> usize {
        self.data.len().checked_div(self.length).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn row(&self, i: usize) -> &[f32] {
        &self.data[i * self.length..(i + 1) * self.length]
    }

    fn rows(&self) -> impl Iterator<Item = &[f32]> {
        self.data.chunks_exact(self.length)
    }
}

/// Result of the test for backtest overfitting.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Overfit {
    /// Chance that the best attempt in one half of the data is below the median in the other.
    pub probability: f64,
    /// Chance that it loses money there.
    pub loss: f64,
    /// Slope of the result in the second half on the result in the first.
    pub slope: f64,
    /// Yearly Sharpe ratio of each winner, in the half that chose it and in the other.
    pub points: Vec<(f64, f64)>,
}

/// Blocks of time. There are 924 ways to choose half of twelve.
const BLOCKS: usize = 12;

/// Combinatorially symmetric cross-validation (Bailey, Borwein, Lopez de Prado, Zhu). Picks the
/// winner on every choice of half the blocks, and checks how it ranks on the other half.
/// `per_year` is the number of returns in a year.
pub fn overfitting(trials: &History, per_year: f64) -> Overfit {
    let count = trials.len();
    let (length, blocks) = (trials.length, BLOCKS);
    let size = length / blocks;
    let mut sum = vec![0.0; count * blocks];
    let mut square = vec![0.0; count * blocks];
    for (i, row) in trials.rows().enumerate() {
        for b in 0..blocks {
            for &r in &row[b * size..(b + 1) * size] {
                sum[i * blocks + b] += f64::from(r);
                square[i * blocks + b] += f64::from(r) * f64::from(r);
            }
        }
    }
    let half = (size * blocks) as f64 / 2.0;
    let ratio = |s: f64, q: f64| {
        let m = s / half;
        let v = q / half - m * m;
        if v > 1e-18 { m / v.sqrt() * per_year.sqrt() } else { 0.0 }
    };
    let mut outside = vec![0.0; count];
    let mut points = vec![];
    let mut low = 0;
    // Bit b of `chosen` says whether block b is in-sample.
    for chosen in 0u32..1 << blocks {
        if chosen.count_ones() as usize != blocks / 2 {
            continue;
        }
        let (mut best, mut best_ratio) = (0, f64::NEG_INFINITY);
        for i in 0..count {
            let (mut s, mut q) = ([0.0; 2], [0.0; 2]);
            for b in 0..blocks {
                let side = (chosen >> b & 1) as usize;
                s[side] += sum[i * blocks + b];
                q[side] += square[i * blocks + b];
            }
            let inside = ratio(s[1], q[1]);
            outside[i] = ratio(s[0], q[0]);
            if inside > best_ratio {
                (best, best_ratio) = (i, inside);
            }
        }
        let mine = outside[best];
        let below = outside.iter().filter(|v| **v < mine).count() as f64;
        let ties = outside.iter().filter(|v| **v == mine).count() as f64;
        let place = (below + (ties + 1.0) / 2.0) / (count + 1) as f64;
        low += usize::from(place <= 0.5);
        points.push((best_ratio, mine));
    }
    let n = points.len() as f64;
    let (inside, after): (Vec<f64>, Vec<f64>) = points.iter().copied().unzip();
    let slope = line(&inside, &after).0;
    Overfit {
        probability: low as f64 / n,
        loss: after.iter().filter(|v| **v < 0.0).count() as f64 / n,
        slope: if slope.is_finite() { slope } else { 0.0 },
        points,
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Ability {
    pub statistic: f64,
    pub p: f64,
    /// The same question for the attempt that was chosen, which is often not the best one. Every
    /// attempt is assumed to have no skill, however bad it looks, so this is the stricter of the
    /// two (White's reality check, with each attempt measured in its own standard errors).
    #[serde(default)]
    pub chosen: Option<f64>,
}

/// Hansen's test for superior predictive ability. Asks whether the best attempt beats zero once
/// the number of attempts, and the links between them, are taken into account.
pub fn superior_ability(
    trials: &History,
    chosen: Option<usize>,
    samples: usize,
    seed: u32,
) -> Ability {
    const BLOCK: f64 = 4.0;
    let (count, length) = (trials.len(), trials.length);
    let n = length as f64;
    let mean: Vec<f64> =
        trials.rows().map(|row| row.iter().fold(0.0, |s, &r| s + f64::from(r)) / n).collect();
    let mut rng = Random::new(seed);
    let mut index = vec![0u32; length];
    let mut boot = vec![0.0; count * samples];
    let mut times = vec![0f32; length];
    for b in 0..samples {
        bootstrap_index(BLOCK, &mut rng, &mut index);
        times.fill(0.0);
        for &i in &index {
            times[i as usize] += 1.0;
        }
        for (i, row) in trials.rows().enumerate() {
            let s = row.iter().zip(&times).fold(0.0, |s, (&r, &c)| s + f64::from(r) * f64::from(c));
            boot[i * samples + b] = s / n - mean[i];
        }
    }
    let limit = (2.0 * ln(ln(n))).sqrt();
    let mut statistic = 0.0;
    let mut highest = vec![0.0; samples];
    let mut plain = vec![0.0; samples];
    let mut mine = None;
    for (i, row) in boot.chunks_exact(samples).enumerate() {
        let sd = (row.iter().fold(0.0, |s, v| s + v * v) / samples as f64).sqrt();
        if sd.is_nan() || sd <= 1e-15 {
            continue;
        }
        let z = mean[i] / sd;
        statistic = f64::max(statistic, z);
        if chosen == Some(i) {
            mine = Some(z);
        }
        // Clearly bad attempts keep their negative mean, so adding them does not weaken the test.
        let centre = if z < -limit { z } else { 0.0 };
        for ((h, p), v) in highest.iter_mut().zip(&mut plain).zip(row) {
            *h = f64::max(*h, v / sd + centre);
            *p = f64::max(*p, v / sd);
        }
    }
    let share = |luck: &[f64], z: f64| {
        (luck.iter().filter(|h| **h >= z).count() + 1) as f64 / (samples + 1) as f64
    };
    // An attempt that never moved has no statistic, and no skill either.
    let chosen = chosen.map(|_| mine.map_or(1.0, |z| share(&plain, z)));
    Ability { statistic, p: share(&highest, statistic), chosen }
}

/// Average correlation between pairs of attempts. Large sets use a sample of pairs.
pub fn average_correlation(trials: &History) -> f64 {
    let (count, length) = (trials.len(), trials.length);
    let rows: Vec<Vec<f64>> = trials
        .rows()
        .map(|row| {
            let n = length as f64;
            let m = row.iter().fold(0.0, |s, &r| s + f64::from(r)) / n;
            let v = row.iter().fold(0.0, |s, &r| s + sq(f64::from(r) - m)) / (n - 1.0);
            let sd = v.sqrt();
            row.iter().map(|&r| if sd > 1e-12 { (f64::from(r) - m) / sd } else { 0.0 }).collect()
        })
        .collect();
    let step = (count * count.saturating_sub(1) / 2 / 3000).max(1);
    let pairs = (0..count).flat_map(|i| (i + 1..count).map(move |j| (i, j))).step_by(step);
    let (mut sum, mut used) = (0.0, 0.0);
    for (i, j) in pairs {
        sum += rows[i].iter().zip(&rows[j]).fold(0.0, |s, (a, b)| s + a * b) / (length - 1) as f64;
        used += 1.0;
    }
    if used > 0.0 { sum / used } else { 0.0 }
}

/// Adjust p-values for the number of tests, controlling the chance of any false alarm.
pub fn holm(p: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; p.len()];
    let mut running = 0.0;
    for (r, i) in ascending(p).into_iter().enumerate() {
        running = f64::max(running, f64::min(1.0, p[i] * (p.len() - r) as f64));
        out[i] = running;
    }
    out
}

/// The strictest and simplest adjustment.
pub fn bonferroni(p: &[f64]) -> Vec<f64> {
    p.iter().map(|v| f64::min(1.0, v * p.len() as f64)).collect()
}

/// Benjamini and Hochberg's adjustment, which controls the share of false alarms.
pub fn false_discovery(p: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; p.len()];
    let mut running = 1.0;
    for (r, i) in ascending(p).into_iter().enumerate().rev() {
        running = f64::min(running, p[i] * p.len() as f64 / (r + 1) as f64);
        out[i] = running;
    }
    out
}

fn ascending(p: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|a, b| p[*a].total_cmp(&p[*b]));
    order
}

//! Tests that look at every attempt at once. `trials` holds one row of returns per attempt.

use crate::random::Random;
use crate::resample::bootstrap_index;

/// Number of ways to choose half of `blocks`.
pub fn split_count(blocks: usize) -> usize {
    (0..blocks / 2).fold(1, |c, i| c * (blocks - i) / (i + 1))
}

/// Combinatorially symmetric cross-validation (Bailey, Borwein, Lopez de Prado, Zhu). For each
/// choice of half the blocks, writes the in-sample and out-of-sample ratio of the winner and its
/// relative rank out of sample.
pub fn cross_validate(
    trials: &[f32],
    length: usize,
    blocks: usize,
    per_year: f64,
    out: &mut [f64],
) {
    let count = trials.len() / length;
    let size = length / blocks;
    let mut sum = vec![0.0; count * blocks];
    let mut square = vec![0.0; count * blocks];
    for (i, row) in trials.chunks_exact(length).enumerate() {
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
    let mut rows = out.as_chunks_mut::<3>().0.iter_mut();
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
        let row = rows.next().expect("one row for each split");
        row[0] = best_ratio;
        row[1] = mine;
        row[2] = (below + (ties + 1.0) / 2.0) / (count + 1) as f64;
    }
}

/// Hansen's test for superior predictive ability. Returns the statistic and its p-value.
pub fn superior_ability(
    trials: &[f32],
    length: usize,
    samples: usize,
    block: f64,
    seed: u32,
) -> (f64, f64) {
    let count = trials.len() / length;
    let n = length as f64;
    let mean: Vec<f64> = trials
        .chunks_exact(length)
        .map(|row| row.iter().fold(0.0, |s, &r| s + f64::from(r)) / n)
        .collect();
    let mut rng = Random::new(seed);
    let mut index = vec![0u32; length];
    let mut boot = vec![0.0; count * samples];
    let mut times = vec![0f32; length];
    for b in 0..samples {
        bootstrap_index(block, &mut rng, &mut index);
        times.fill(0.0);
        for &i in &index {
            times[i as usize] += 1.0;
        }
        for (i, row) in trials.chunks_exact(length).enumerate() {
            let s = row.iter().zip(&times).fold(0.0, |s, (&r, &c)| s + f64::from(r) * f64::from(c));
            boot[i * samples + b] = s / n - mean[i];
        }
    }
    let limit = (2.0 * n.ln().ln()).sqrt();
    let mut statistic = 0.0;
    let mut highest = vec![0.0; samples];
    for (i, row) in boot.chunks_exact(samples).enumerate() {
        let sd = (row.iter().fold(0.0, |s, v| s + v * v) / samples as f64).sqrt();
        if sd.is_nan() || sd <= 1e-15 {
            continue;
        }
        let z = mean[i] / sd;
        statistic = f64::max(statistic, z);
        // Clearly bad attempts keep their negative mean, so adding them does not weaken the test.
        let centre = if z < -limit { z } else { 0.0 };
        for (h, v) in highest.iter_mut().zip(row) {
            *h = f64::max(*h, v / sd + centre);
        }
    }
    let above = highest.iter().filter(|h| **h >= statistic).count();
    (statistic, (above + 1) as f64 / (samples + 1) as f64)
}

/// Average correlation between pairs of attempts, using every `step`th pair.
pub fn average_correlation(trials: &[f32], length: usize, step: usize) -> f64 {
    let rows: Vec<Vec<f64>> = trials
        .chunks_exact(length)
        .map(|row| {
            let n = length as f64;
            let m = row.iter().fold(0.0, |s, &r| s + f64::from(r)) / n;
            let v = row.iter().fold(0.0, |s, &r| s + (f64::from(r) - m).powi(2)) / (n - 1.0);
            let sd = v.sqrt();
            row.iter().map(|&r| if sd > 1e-12 { (f64::from(r) - m) / sd } else { 0.0 }).collect()
        })
        .collect();
    let (mut sum, mut used, mut seen) = (0.0, 0u32, 0);
    for i in 0..rows.len() {
        for j in i + 1..rows.len() {
            if seen % step == 0 {
                let dot = rows[i].iter().zip(&rows[j]).fold(0.0, |s, (a, b)| s + a * b);
                sum += dot / (length - 1) as f64;
                used += 1;
            }
            seen += 1;
        }
    }
    if used > 0 { sum / f64::from(used) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(count: usize, length: usize, winner: Option<usize>) -> Vec<f32> {
        let mut rng = Random::new(5);
        (0..count * length)
            .map(|i| {
                let lift = if Some(i / length) == winner { 0.003 } else { 0.0 };
                (0.01 * rng.normal() + lift) as f32
            })
            .collect()
    }

    #[test]
    fn a_real_winner_stays_on_top() {
        assert_eq!(split_count(12), 924);
        let mut out = vec![0.0; 924 * 3];
        cross_validate(&noise(30, 480, Some(7)), 480, 12, 52.0, &mut out);
        assert!(out.chunks(3).filter(|r| r[2] <= 0.5).count() < 20);
    }

    #[test]
    fn the_ability_test_tells_noise_from_skill() {
        assert!(superior_ability(&noise(20, 300, None), 300, 200, 4.0, 1).1 > 0.05);
        assert!(superior_ability(&noise(20, 300, Some(3)), 300, 200, 4.0, 1).1 < 0.02);
    }
}

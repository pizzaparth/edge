//! Stationary bootstrap (Politis and Romano) and Monte Carlo paths. Blocks of random length keep
//! the short-term dependence that shuffling single days would destroy.

use crate::random::Random;

pub fn bootstrap_index(block: f64, rng: &mut Random, out: &mut [u32]) {
    let n = out.len();
    let jump = 1.0 / block;
    let mut i = rng.below(n);
    for slot in out {
        *slot = i as u32;
        i = if rng.uniform() < jump {
            rng.below(n)
        } else if i + 1 == n {
            0
        } else {
            i + 1
        };
    }
}

pub fn sharpe(returns: impl ExactSizeIterator<Item = f64>) -> f64 {
    let n = returns.len() as f64;
    let (mut sum, mut square) = (0.0, 0.0);
    for r in returns {
        sum += r;
        square += r * r;
    }
    let m = sum / n;
    let v = (square - n * m * m) / (n - 1.0);
    if v > 1e-20 { m / v.sqrt() * 252f64.sqrt() } else { 0.0 }
}

/// Replay returns in a new order many times. Writes the Sharpe ratio and deepest drawdown of each
/// path, and the equity of each path at every `step` days (marks by paths, starting with 1).
pub fn monte_carlo(
    returns: &[f64],
    paths: usize,
    block: f64,
    seed: u32,
    step: usize,
    ratios: &mut [f64],
    falls: &mut [f64],
    levels: &mut [f64],
) {
    let mut rng = Random::new(seed);
    let mut index = vec![0u32; returns.len()];
    let marks = levels.len() / paths;
    for p in 0..paths {
        bootstrap_index(block, &mut rng, &mut index);
        let (mut equity, mut peak, mut deepest) = (1.0, 1.0, 0.0);
        levels[p] = 1.0;
        for (i, &k) in index.iter().enumerate() {
            equity *= 1.0 + returns[k as usize];
            peak = f64::max(peak, equity);
            deepest = f64::min(deepest, equity / peak - 1.0);
            let mark = (i + 1) / step;
            if (i + 1) % step == 0 && mark < marks {
                levels[mark * paths + p] = equity;
            }
        }
        ratios[p] = sharpe(index.iter().map(|&k| returns[k as usize]));
        falls[p] = deepest;
    }
}

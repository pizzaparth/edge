//! Splitting and resampling: walk-forward, purged cross-validation, and Monte Carlo.

use serde::Serialize;

use super::metrics::sharpe;
use crate::math::random::Random;
use crate::math::stats::{sorted, sorted_quantile};

/// Row numbers for one stationary bootstrap sample (Politis and Romano). Blocks of random length
/// keep the short-term dependence that shuffling single days would destroy.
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonteCarlo {
    pub paths: usize,
    /// 95% range of the Sharpe ratio.
    pub sharpe_low: f64,
    pub sharpe_high: f64,
    pub drawdown_typical: f64,
    /// One path in twenty was worse than this.
    pub drawdown_bad: f64,
    /// Share of paths that ended with a loss.
    pub loss: f64,
    /// Days between the points of the bands.
    pub step: usize,
    /// Equity at the 5th, 25th, 50th, 75th, and 95th percentile along the path.
    pub bands: [Vec<f64>; 5],
}

/// Replay returns in a new order many times.
pub fn monte_carlo(returns: &[f64], paths: usize, seed: u32) -> MonteCarlo {
    const BLOCK: f64 = 21.0;
    const POINTS: usize = 60;
    let n = returns.len();
    let step = (n / POINTS).max(1);
    let mut rng = Random::new(seed);
    let mut index = vec![0u32; n];
    let mut path = vec![0.0; n];
    let mut levels = vec![Vec::with_capacity(paths); n / step + 1];
    let (mut ratios, mut falls) = (vec![], vec![]);
    for _ in 0..paths {
        bootstrap_index(BLOCK, &mut rng, &mut index);
        let (mut equity, mut peak, mut deepest) = (1.0, 1.0, 0.0);
        levels[0].push(1.0);
        for (i, &k) in index.iter().enumerate() {
            path[i] = returns[k as usize];
            equity *= 1.0 + path[i];
            peak = f64::max(peak, equity);
            deepest = f64::min(deepest, equity / peak - 1.0);
            if (i + 1) % step == 0 {
                levels[(i + 1) / step].push(equity);
            }
        }
        ratios.push(sharpe(&path));
        falls.push(deepest);
    }
    let (ratios, falls) = (sorted(ratios), sorted(falls));
    let levels: Vec<Vec<f64>> = levels.into_iter().map(sorted).collect();
    let end = levels.last().expect("at least the starting level");
    MonteCarlo {
        paths,
        sharpe_low: sorted_quantile(&ratios, 0.025),
        sharpe_high: sorted_quantile(&ratios, 0.975),
        drawdown_typical: sorted_quantile(&falls, 0.5),
        drawdown_bad: sorted_quantile(&falls, 0.05),
        loss: end.iter().filter(|v| **v < 1.0).count() as f64 / paths as f64,
        step,
        bands: [0.05, 0.25, 0.5, 0.75, 0.95]
            .map(|q| levels.iter().map(|l| sorted_quantile(l, q)).collect()),
    }
}

/// A training period and the test period that follows it. Ranges exclude their end.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fold {
    pub train: (usize, usize),
    pub test: (usize, usize),
    /// The variant that did best in training.
    pub chosen: usize,
    pub train_sharpe: f64,
    pub test_sharpe: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WalkForward {
    pub folds: Vec<Fold>,
    /// Returns of the test periods, joined together.
    pub returns: Vec<f64>,
    /// Day on which the joined returns start.
    pub from: usize,
}

/// Pick the best variant on each training period, and record what it earned next. The variants
/// must not look ahead, which no compiled strategy does.
pub fn walk_forward(variants: &[Vec<f64>], train: usize, test: usize, gap: usize) -> WalkForward {
    let n = variants[0].len();
    let mut folds = vec![];
    let mut returns = vec![];
    let mut from = train + gap;
    while from + test / 2 <= n {
        let past = (from - gap - train, from - gap);
        let next = (from, n.min(from + test));
        let (chosen, train_sharpe) = variants
            .iter()
            .map(|v| sharpe(&v[past.0..past.1]))
            .enumerate()
            .fold((0, f64::NEG_INFINITY), |a, b| if b.1 > a.1 { b } else { a });
        let earned = &variants[chosen][next.0..next.1];
        returns.extend_from_slice(earned);
        let test_sharpe = sharpe(earned);
        folds.push(Fold { train: past, test: next, chosen, train_sharpe, test_sharpe });
        from += test;
    }
    WalkForward { folds, returns, from: train + gap }
}

type Ranges = Vec<(usize, usize)>;

/// Combinatorial purged cross-validation. Cuts the days into groups, and uses every choice of
/// `test_groups` groups as a test set. `purge` days before each test range are dropped, because
/// their outcomes overlap it, and `embargo` days after it, because they are still correlated.
/// Returns the training and test ranges of each split.
pub fn purged_splits(
    n: usize,
    groups: usize,
    test_groups: usize,
    purge: usize,
    embargo: usize,
) -> Vec<(Ranges, Ranges)> {
    let edge = |g: usize| (g * n + groups / 2) / groups;
    combinations(groups, test_groups)
        .into_iter()
        .map(|chosen| {
            let mut test: Ranges = vec![];
            for g in chosen {
                match test.last_mut() {
                    Some(last) if last.1 == edge(g) => last.1 = edge(g + 1),
                    _ => test.push((edge(g), edge(g + 1))),
                }
            }
            let mut train: Ranges = vec![];
            let mut from = 0;
            for &(a, b) in &test {
                if a > from + purge {
                    train.push((from, a - purge));
                }
                from = b + embargo;
            }
            if from < n {
                train.push((from, n));
            }
            (train, test)
        })
        .collect()
}

/// Every way to choose `k` of `n` items.
pub fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    (0u32..1 << n)
        .filter(|bits| bits.count_ones() as usize == k)
        .map(|bits| (0..n).filter(|i| bits >> i & 1 == 1).collect())
        .collect()
}

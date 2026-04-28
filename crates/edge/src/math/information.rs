//! Information theory. Results are in nats.

use super::fp::ln;
use super::random::Random;
use super::special::digamma;
use super::stats::ranks;

/// Entropy of a set of counts, with the Miller-Madow correction for small samples.
pub fn entropy(counts: &[f64]) -> f64 {
    let n = counts.iter().fold(0.0, |s, c| s + c);
    let used = counts.iter().filter(|c| **c > 0.0).count() as f64;
    let h = counts.iter().filter(|c| **c > 0.0).fold(0.0, |h, c| h - c / n * ln(c / n));
    h + (used - 1.0) / (2.0 * n)
}

/// Bin values so that each bin holds about the same number of points. Missing values have none.
pub fn quantile_bins(x: &[f64], bins: usize) -> Vec<Option<usize>> {
    let r = ranks(x);
    let n = r.iter().filter(|v| !v.is_nan()).count() as f64;
    r.iter()
        .map(|v| (!v.is_nan()).then(|| (((v - 0.5) / n * bins as f64) as usize).min(bins - 1)))
        .collect()
}

/// Mutual information between two series, from equal-frequency bins.
pub fn mutual_information(x: &[f64], y: &[f64], bins: usize) -> f64 {
    let (a, b) = (quantile_bins(x, bins), quantile_bins(y, bins));
    binned_information(a.iter().copied().zip(b), bins)
}

fn binned_information(
    pairs: impl Iterator<Item = (Option<usize>, Option<usize>)>,
    bins: usize,
) -> f64 {
    let mut joint = vec![0.0; bins * bins];
    let (mut pa, mut pb) = (vec![0.0; bins], vec![0.0; bins]);
    for (a, b) in pairs {
        let (Some(a), Some(b)) = (a, b) else { continue };
        joint[a * bins + b] += 1.0;
        pa[a] += 1.0;
        pb[b] += 1.0;
    }
    f64::max(0.0, entropy(&pa) + entropy(&pb) - entropy(&joint))
}

/// Nearest-neighbour mutual information (Kraskov, algorithm 1). Slower, with little bias.
pub fn kraskov_information(x: &[f64], y: &[f64], k: usize) -> f64 {
    let n = x.len();
    let mut sum = 0.0;
    let mut near = Vec::with_capacity(k + 1);
    for i in 0..n {
        near.clear();
        for j in (0..n).filter(|&j| j != i) {
            let d = f64::max((x[i] - x[j]).abs(), (y[i] - y[j]).abs());
            if near.len() < k || d < near[k - 1] {
                near.insert(near.partition_point(|&e| e <= d), d);
                near.truncate(k);
            }
        }
        let reach = near[k - 1];
        let count =
            |s: &[f64]| (0..n).filter(|&j| j != i && (s[i] - s[j]).abs() < reach).count() as f64;
        sum += digamma(count(x) + 1.0) + digamma(count(y) + 1.0);
    }
    digamma(k as f64) + digamma(n as f64) - sum / n as f64
}

#[derive(Clone, Copy, Debug)]
pub struct InformationTest {
    pub p: f64,
    /// Information beyond what unrelated series with the same shape would show.
    pub excess: f64,
}

/// Compare mutual information with what shifted copies give. Shifting keeps the autocorrelation
/// of each series, which a plain shuffle would destroy.
pub fn information_test(
    x: &[f64],
    y: &[f64],
    bins: usize,
    shifts: usize,
    seed: u32,
) -> InformationTest {
    let keep = || x.iter().zip(y).filter(|(a, b)| !a.is_nan() && !b.is_nan());
    let a = quantile_bins(&keep().map(|p| *p.0).collect::<Vec<_>>(), bins);
    let b = quantile_bins(&keep().map(|p| *p.1).collect::<Vec<_>>(), bins);
    let n = a.len();
    let observed = binned_information(a.iter().copied().zip(b.iter().copied()), bins);
    let mut rng = Random::new(seed);
    let (mut above, mut sum) = (0, 0.0);
    for _ in 0..shifts {
        let shift = 1 + rng.below(n.saturating_sub(1).max(1));
        let moved = b.iter().copied().cycle().skip(shift);
        let v = binned_information(a.iter().copied().zip(moved), bins);
        sum += v;
        above += usize::from(v >= observed);
    }
    InformationTest {
        p: (above + 1) as f64 / (shifts + 1) as f64,
        excess: observed - sum / shifts as f64,
    }
}

/// Transfer entropy: how much the past of `x` says about the next `y`, beyond the past of `y`.
pub fn transfer_entropy(x: &[f64], y: &[f64], bins: usize) -> f64 {
    let (a, b) = (quantile_bins(x, bins), quantile_bins(y, bins));
    let mut cube = vec![0.0; bins * bins * bins];
    let (mut next_past, mut past_both) = (vec![0.0; bins * bins], vec![0.0; bins * bins]);
    let mut past = vec![0.0; bins];
    for t in 1..a.len() {
        let (Some(next), Some(own), Some(other)) = (b[t], b[t - 1], a[t - 1]) else { continue };
        cube[(next * bins + own) * bins + other] += 1.0;
        next_past[next * bins + own] += 1.0;
        past_both[own * bins + other] += 1.0;
        past[own] += 1.0;
    }
    f64::max(0.0, entropy(&next_past) + entropy(&past_both) - entropy(&cube) - entropy(&past))
}

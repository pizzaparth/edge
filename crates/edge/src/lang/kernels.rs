//! Window kernels look back through time, and cross kernels compare assets on one day.
//!
//! A window that contains a missing value gives a missing result. Running sums are rebuilt from
//! scratch every 128 days, at fixed positions, so rounding cannot build up and a result never
//! depends on how much data follows it.

use super::ir::{Cross, Window};

const REBUILD: usize = 128;
/// When a running sum falls this far below its peak, mostly rounding is left. Start again.
const CANCELLED: f64 = 1e-9;
/// A spread this small against the squared mean is rounding, not movement.
const FLAT: f64 = 1e-14;

/// Call `step` for each day that ends a full window. `step` receives the day and whether running
/// totals must be rebuilt.
fn each_window(
    n: usize,
    out: &mut [f64],
    present: impl Fn(usize) -> bool,
    mut step: impl FnMut(usize, bool) -> f64,
) {
    let mut run = 0;
    for d in 0..out.len() {
        if !present(d) {
            run = 0;
            out[d] = f64::NAN;
            continue;
        }
        run += 1;
        out[d] = if run < n { f64::NAN } else { step(d, run == n || d.is_multiple_of(REBUILD)) };
    }
}

fn window(x: &[f64], d: usize, n: usize) -> &[f64] {
    &x[d + 1 - n..=d]
}

/// Left-to-right sum starting from zero. `Iterator::sum` starts from negative zero.
fn total(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |s, v| s + v)
}

pub fn mean(out: &mut [f64], x: &[f64], n: usize) {
    let mut sum = 0.0;
    each_window(
        n,
        out,
        |d| !x[d].is_nan(),
        |d, rebuild| {
            if rebuild {
                sum = total(window(x, d, n));
            } else {
                sum += x[d] - x[d - n];
            }
            sum / n as f64
        },
    );
}

pub fn sum(out: &mut [f64], x: &[f64], n: usize) {
    mean(out, x, n);
    for v in out {
        *v *= n as f64;
    }
}

pub fn deviation(out: &mut [f64], x: &[f64], n: usize) {
    let count = n as f64;
    let (mut m, mut s, mut peak) = (0.0, 0.0, 0.0);
    each_window(
        n,
        out,
        |d| !x[d].is_nan(),
        |d, rebuild| {
            let mut rebuild = rebuild;
            if !rebuild {
                let (add, drop) = (x[d], x[d - n]);
                let next = m + (add - drop) / count;
                s += (add - drop) * (add - next + drop - m);
                m = next;
                if s > peak {
                    peak = s;
                } else if s < CANCELLED * peak {
                    rebuild = true;
                }
            }
            if rebuild {
                let w = window(x, d, n);
                m = total(w) / count;
                s = w.iter().fold(0.0, |s, v| s + (v - m) * (v - m));
                peak = s;
            }
            let v = s / (count - 1.0);
            if v > FLAT * m * m { v.sqrt() } else { 0.0 }
        },
    );
}

/// Largest value in the window, or the smallest when `sign` is -1. Keeps a queue of candidates
/// that could still become the answer, so each value is handled once.
pub fn extreme(out: &mut [f64], x: &[f64], n: usize, sign: f64) {
    let mut queue = vec![0usize; x.len()];
    let (mut head, mut tail, mut run) = (0, 0, 0);
    for d in 0..x.len() {
        let v = x[d];
        if v.is_nan() {
            (head, tail, run) = (0, 0, 0);
            out[d] = f64::NAN;
            continue;
        }
        while tail > head && sign * x[queue[tail - 1]] <= sign * v {
            tail -= 1;
        }
        queue[tail] = d;
        tail += 1;
        if queue[head] + n <= d {
            head += 1;
        }
        run += 1;
        out[d] = if run >= n { x[queue[head]] } else { f64::NAN };
    }
}

/// Keep the window sorted, and turn it and the newest value into a result.
fn sorted(out: &mut [f64], x: &[f64], n: usize, read: impl Fn(&[f64], f64) -> f64) {
    let mut w: Vec<f64> = Vec::with_capacity(n + 1);
    for d in 0..x.len() {
        let v = x[d];
        if v.is_nan() {
            w.clear();
            out[d] = f64::NAN;
            continue;
        }
        if w.len() == n {
            let old = x[d - n];
            w.remove(w.partition_point(|&e| e < old));
        }
        w.insert(w.partition_point(|&e| e < v), v);
        out[d] = if w.len() == n { read(&w, v) } else { f64::NAN };
    }
}

/// Position within the window, from 0 for the lowest to 1 for the highest. Ties share a place.
pub fn rank(out: &mut [f64], x: &[f64], n: usize) {
    sorted(out, x, n, |w, v| {
        if w.len() == 1 {
            return 0.5;
        }
        let from = w.partition_point(|&e| e < v);
        let to = from + w[from..].partition_point(|&e| e <= v);
        (from + to - 1) as f64 / 2.0 / (w.len() - 1) as f64
    });
}

pub fn median(out: &mut [f64], x: &[f64], n: usize) {
    sorted(out, x, n, |w, _| {
        let half = w.len() / 2;
        if w.len() % 2 == 1 { w[half] } else { (w[half - 1] + w[half]) / 2.0 }
    });
}

pub fn exponential(out: &mut [f64], x: &[f64], n: usize) {
    let k = 2.0 / (n as f64 + 1.0);
    let (mut run, mut value) = (0, 0.0);
    for (out, &v) in out.iter_mut().zip(x) {
        if v.is_nan() {
            run = 0;
            *out = f64::NAN;
            continue;
        }
        value = if run == 0 { v } else { value + k * (v - value) };
        run += 1;
        *out = if run >= n { value } else { f64::NAN };
    }
}

/// Slope per day of a straight line fitted to the window.
pub fn slope(out: &mut [f64], x: &[f64], n: usize) {
    let count = n as f64;
    let centre = (count - 1.0) / 2.0;
    let spread = count * (count * count - 1.0) / 12.0;
    let (mut sum, mut moment) = (0.0, 0.0);
    each_window(
        n,
        out,
        |d| !x[d].is_nan(),
        |d, rebuild| {
            if rebuild {
                (sum, moment) = (0.0, 0.0);
                for (k, &v) in window(x, d, n).iter().enumerate() {
                    sum += v;
                    moment += k as f64 * v;
                }
            } else {
                let drop = x[d - n];
                moment += drop - sum + (count - 1.0) * x[d];
                sum += x[d] - drop;
            }
            (moment - centre * sum) / spread
        },
    );
}

/// Sums of squares and products around the mean of two series, passed to `read`.
fn comoment(out: &mut [f64], x: &[f64], y: &[f64], n: usize, read: impl Fn(f64, f64, f64) -> f64) {
    let count = n as f64;
    let flat = FLAT * count;
    let (mut mx, mut my, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut peak_x, mut peak_y) = (0.0, 0.0);
    each_window(
        n,
        out,
        |d| !x[d].is_nan() && !y[d].is_nan(),
        |d, rebuild| {
            let mut rebuild = rebuild;
            if !rebuild {
                let (u, v, u0, v0) = (x[d], y[d], x[d - n], y[d - n]);
                let nx = mx + (u - u0) / count;
                let ny = my + (v - v0) / count;
                xx += (u - u0) * (u - nx + u0 - mx);
                yy += (v - v0) * (v - ny + v0 - my);
                xy += (u - nx) * (v - my) - (u0 - nx) * (v0 - my);
                (mx, my) = (nx, ny);
                if xx > peak_x {
                    peak_x = xx;
                }
                if yy > peak_y {
                    peak_y = yy;
                }
                rebuild = xx < CANCELLED * peak_x || yy < CANCELLED * peak_y;
            }
            if rebuild {
                let (wx, wy) = (window(x, d, n), window(y, d, n));
                mx = total(wx) / count;
                my = total(wy) / count;
                (xx, yy, xy) = (0.0, 0.0, 0.0);
                for (a, b) in wx.iter().zip(wy) {
                    let (u, v) = (a - mx, b - my);
                    xx += u * u;
                    yy += v * v;
                    xy += u * v;
                }
                (peak_x, peak_y) = (xx, yy);
            }
            if xx > flat * mx * mx && yy > flat * my * my { read(xx, yy, xy) } else { f64::NAN }
        },
    );
}

pub fn correlation(out: &mut [f64], x: &[f64], y: &[f64], n: usize) {
    comoment(out, x, y, n, |xx, yy, xy| (xy / (xx * yy).sqrt()).clamp(-1.0, 1.0));
}

/// Slope of `y` on `x`.
pub fn beta(out: &mut [f64], y: &[f64], x: &[f64], n: usize) {
    comoment(out, y, x, n, |_, xx, xy| xy / xx);
}

pub fn cross_mean(out: &mut [f64], x: &[f64], days: usize) {
    let mut sum = vec![0.0; days];
    let mut count = vec![0u32; days];
    for row in x.chunks_exact(days) {
        for d in 0..days {
            if !row[d].is_nan() {
                sum[d] += row[d];
                count[d] += 1;
            }
        }
    }
    for d in 0..days {
        sum[d] = if count[d] > 0 { sum[d] / f64::from(count[d]) } else { f64::NAN };
    }
    out.chunks_exact_mut(days).for_each(|row| row.copy_from_slice(&sum));
}

pub fn cross_deviation(out: &mut [f64], x: &[f64], days: usize) {
    let mut m = vec![0.0; days];
    let mut s = vec![0.0; days];
    let mut count = vec![0.0; days];
    for row in x.chunks_exact(days) {
        for d in 0..days {
            let v = row[d];
            if v.is_nan() {
                continue;
            }
            count[d] += 1.0;
            let delta = v - m[d];
            m[d] += delta / count[d];
            s[d] += delta * (v - m[d]);
        }
    }
    for d in 0..days {
        s[d] = if count[d] > 1.0 { (s[d] / (count[d] - 1.0)).sqrt() } else { f64::NAN };
    }
    out.chunks_exact_mut(days).for_each(|row| row.copy_from_slice(&s));
}

/// 0 for the lowest asset of the day and 1 for the highest. Ties share their average place.
pub fn cross_rank(out: &mut [f64], x: &[f64], days: usize) {
    let assets = x.len() / days;
    let mut order: Vec<(f64, usize)> = Vec::with_capacity(assets);
    for d in 0..days {
        order.clear();
        for a in 0..assets {
            let v = x[a * days + d];
            if v.is_nan() {
                out[a * days + d] = f64::NAN;
                continue;
            }
            let at = order.partition_point(|e| e.0 <= v);
            order.insert(at, (v, a));
        }
        let n = order.len();
        let mut i = 0;
        while i < n {
            let mut j = i;
            while j + 1 < n && order[j + 1].0 == order[i].0 {
                j += 1;
            }
            let r = if n == 1 { 0.5 } else { (i + j) as f64 / 2.0 / (n - 1) as f64 };
            for &(_, a) in &order[i..=j] {
                out[a * days + d] = r;
            }
            i = j + 1;
        }
    }
}

impl Window {
    pub const ALL: [Window; 11] = [
        Window::Mean,
        Window::Std,
        Window::Sum,
        Window::Lowest,
        Window::Highest,
        Window::Rank,
        Window::Median,
        Window::Ema,
        Window::Slope,
        Window::Corr,
        Window::Beta,
    ];

    /// Run over every asset. Only `Corr` and `Beta` read the second input.
    pub fn run(self, out: &mut [f64], x: &[f64], y: &[f64], days: usize, n: usize) {
        let rows = out.chunks_exact_mut(days).zip(x.chunks_exact(days)).zip(y.chunks_exact(days));
        for ((out, x), y) in rows {
            match self {
                Window::Mean => mean(out, x, n),
                Window::Std => deviation(out, x, n),
                Window::Sum => sum(out, x, n),
                Window::Lowest => extreme(out, x, n, -1.0),
                Window::Highest => extreme(out, x, n, 1.0),
                Window::Rank => rank(out, x, n),
                Window::Median => median(out, x, n),
                Window::Ema => exponential(out, x, n),
                Window::Slope => slope(out, x, n),
                Window::Corr => correlation(out, x, y, n),
                Window::Beta => beta(out, x, y, n),
            }
        }
    }
}

impl Cross {
    pub const ALL: [Cross; 3] = [Cross::Mean, Cross::Std, Cross::Rank];

    pub fn run(self, out: &mut [f64], x: &[f64], days: usize) {
        match self {
            Cross::Mean => cross_mean(out, x, days),
            Cross::Std => cross_deviation(out, x, days),
            Cross::Rank => cross_rank(out, x, days),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::random::Random;

    fn series(seed: u32, n: usize) -> Vec<f64> {
        let mut rng = Random::new(seed);
        (0..n).map(|i| if i % 97 == 40 { f64::NAN } else { rng.normal() }).collect()
    }

    fn check(kernel: impl Fn(&mut [f64], &[f64], usize), direct: impl Fn(&[f64]) -> f64) {
        let x = series(3, 700);
        for n in [2, 5, 20] {
            let mut out = vec![0.0; x.len()];
            kernel(&mut out, &x, n);
            for d in 0..x.len() {
                let full = d + 1 >= n && window(&x, d, n).iter().all(|v| !v.is_nan());
                assert_eq!(out[d].is_nan(), !full, "day {d}, window {n}");
                if full {
                    let want = direct(window(&x, d, n));
                    assert!((out[d] - want).abs() < 1e-11, "day {d}: {} against {want}", out[d]);
                }
            }
        }
    }

    fn average(w: &[f64]) -> f64 {
        total(w) / w.len() as f64
    }

    #[test]
    fn windows_match_a_direct_calculation() {
        check(mean, average);
        check(sum, total);
        check(deviation, |w| {
            let m = average(w);
            (w.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (w.len() - 1) as f64).sqrt()
        });
        check(|o, x, n| extreme(o, x, n, 1.0), |w| w.iter().copied().fold(f64::MIN, f64::max));
        check(|o, x, n| extreme(o, x, n, -1.0), |w| w.iter().copied().fold(f64::MAX, f64::min));
        check(rank, |w| {
            let last = w[w.len() - 1];
            w.iter().filter(|v| **v < last).count() as f64 / (w.len() - 1) as f64
        });
        check(slope, |w| {
            let c = (w.len() - 1) as f64 / 2.0;
            let top: f64 = w.iter().enumerate().map(|(i, v)| (i as f64 - c) * v).sum();
            top / (0..w.len()).map(|i| (i as f64 - c) * (i as f64 - c)).sum::<f64>()
        });
    }

    #[test]
    fn a_flat_window_has_no_spread() {
        let mut x = series(1, 60);
        x.iter_mut().for_each(|v| *v = if v.is_nan() { 0.0 } else { *v });
        x.extend([0.3; 40]);
        let mut out = vec![0.0; x.len()];
        deviation(&mut out, &x, 10);
        assert!(out[75..].iter().all(|v| *v == 0.0));
        correlation(&mut out, &x, &x, 10);
        assert!(out[75..].iter().all(|v| v.is_nan()));
    }

    #[test]
    fn ranks_share_ties() {
        let x = [1.0, 2.0, 2.0, f64::NAN, 5.0];
        let mut out = [0.0; 5];
        cross_rank(&mut out, &x, 1);
        assert_eq!(out[..3], [0.0, 0.5, 0.5]);
        assert!(out[3].is_nan());
        assert_eq!(out[4], 1.0);
    }
}

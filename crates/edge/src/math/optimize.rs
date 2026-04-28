//! Small optimisers that need no derivatives.

pub struct Minimum {
    pub x: Vec<f64>,
    pub value: f64,
}

/// Nelder-Mead simplex search, restarted once from the first solution.
pub fn minimize(
    f: impl Fn(&[f64]) -> f64,
    start: &[f64],
    step: impl Fn(f64) -> f64,
    tolerance: f64,
    max_iterations: usize,
) -> Minimum {
    let n = start.len();
    let safe = |x: Vec<f64>| {
        let v = f(&x);
        (x, if v.is_nan() { f64::INFINITY } else { v })
    };
    let mut best = safe(start.to_vec());
    for _ in 0..2 {
        let mut simplex = vec![best.clone()];
        for i in 0..n {
            let mut p = best.0.clone();
            p[i] += step(p[i]);
            simplex.push(safe(p));
        }
        for _ in 0..max_iterations {
            simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
            let (low, high) = (&simplex[0], &simplex[n]);
            let spread =
                low.0.iter().zip(&high.0).fold(0.0, |m, (a, b)| f64::max(m, (a - b).abs()));
            if (high.1 - low.1).abs() <= tolerance * (low.1.abs() + tolerance) && spread < 1e-7 {
                break;
            }
            let centre: Vec<f64> = (0..n)
                .map(|i| simplex[..n].iter().fold(0.0, |s, p| s + p.0[i]) / n as f64)
                .collect();
            let along =
                |t: f64| safe(centre.iter().zip(&high.0).map(|(c, h)| c + t * (h - c)).collect());
            let reflected = along(-1.0);
            if reflected.1 < low.1 {
                let expanded = along(-2.0);
                simplex[n] = if expanded.1 < reflected.1 { expanded } else { reflected };
            } else if reflected.1 < simplex[n - 1].1 {
                simplex[n] = reflected;
            } else {
                let contracted = along(if reflected.1 < high.1 { -0.5 } else { 0.5 });
                if contracted.1 < high.1.min(reflected.1) {
                    simplex[n] = contracted;
                } else {
                    let base = low.0.clone();
                    for p in &mut simplex[1..] {
                        let x = p.0.iter().zip(&base).map(|(v, b)| b + 0.5 * (v - b)).collect();
                        *p = safe(x);
                    }
                }
            }
        }
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        best = simplex.swap_remove(0);
    }
    Minimum { x: best.0, value: best.1 }
}

/// Golden-section search on an interval.
pub fn minimize_scalar(f: impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let g = (5f64.sqrt() - 1.0) / 2.0;
    let mut a = hi - g * (hi - lo);
    let mut b = lo + g * (hi - lo);
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..200 {
        if hi - lo <= 1e-10 * (1.0 + lo.abs()) {
            break;
        }
        if fa < fb {
            hi = b;
            (b, fb) = (a, fa);
            a = hi - g * (hi - lo);
            fa = f(a);
        } else {
            lo = a;
            (a, fa) = (b, fb);
            b = lo + g * (hi - lo);
            fb = f(b);
        }
    }
    (lo + hi) / 2.0
}

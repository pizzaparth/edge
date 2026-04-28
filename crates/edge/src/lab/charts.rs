//! Small SVG charts for reports, as text.

use std::fmt::Write;

use crate::data::date;

const WIDTH: f64 = 720.0;
const LEFT: f64 = 52.0;
const RIGHT: f64 = 14.0;
const TOP: f64 = 10.0;
const BOTTOM: f64 = 24.0;

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Round values that divide a range into about four steps.
fn ticks(lo: f64, hi: f64) -> Vec<f64> {
    let raw = (hi - lo) / 4.0;
    let power = crate::math::fp::pow(10.0, crate::math::fp::log10(raw).floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * power)
        .find(|s| *s >= raw)
        .unwrap_or(raw);
    let first = (lo / step).ceil() as i64;
    let last = (hi / step + 1e-9).floor() as i64;
    (first..=last).map(|i| i as f64 * step).collect()
}

pub struct Line<'a> {
    pub label: &'a str,
    pub values: &'a [f64],
    pub days: &'a [i32],
    pub height: f64,
    pub format: &'a dyn Fn(f64) -> String,
    /// Shade the space between the line and zero.
    pub area: bool,
    /// First locked day, as an index.
    pub locked: usize,
}

pub fn line(c: &Line) -> String {
    let n = c.values.len();
    let mut lo = c.values.iter().copied().fold(f64::INFINITY, f64::min);
    let mut hi = c.values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if n < 2 || !lo.is_finite() || !hi.is_finite() {
        return String::new();
    }
    let pad = if hi > lo { (hi - lo) * 0.04 } else { 0.01 };
    lo -= pad;
    hi = if c.area { hi.max(0.0) } else { hi + pad };
    let x = |i: usize| LEFT + i as f64 / (n - 1) as f64 * (WIDTH - LEFT - RIGHT);
    let y = |v: f64| TOP + (hi - v) / (hi - lo) * (c.height - TOP - BOTTOM);
    let mut path = String::new();
    for i in (0..n).step_by((n / 700).max(1)).filter(|i| !c.values[*i].is_nan()) {
        let command = if path.is_empty() { 'M' } else { 'L' };
        let _ = write!(path, "{command}{:.1} {:.1}", x(i), y(c.values[i]));
    }
    let label = escape(c.label);
    let mut out =
        format!("<svg viewBox=\"0 0 {WIDTH} {}\" role=\"img\" aria-label=\"{label}\">", c.height);
    if c.locked > 0 && c.locked < n {
        let from = x(c.locked);
        let _ = write!(
            out,
            "<rect class=\"locked\" x=\"{from:.1}\" y=\"{TOP}\" width=\"{:.1}\" height=\"{}\"/><text x=\"{:.1}\" y=\"{}\">Locked</text>",
            x(n - 1) - from,
            c.height - TOP - BOTTOM,
            from + 6.0,
            TOP + 14.0
        );
    }
    for v in ticks(lo, hi) {
        let _ = write!(
            out,
            "<line class=\"grid\" x1=\"{LEFT}\" x2=\"{}\" y1=\"{1:.1}\" y2=\"{1:.1}\"/><text x=\"{2}\" y=\"{3:.1}\" text-anchor=\"end\">{4}</text>",
            WIDTH - RIGHT,
            y(v),
            LEFT - 8.0,
            y(v) + 4.0,
            escape(&(c.format)(v))
        );
    }
    for q in 0..=4 {
        let i = q * (n - 1) / 4;
        let anchor = ["start", "middle", "middle", "middle", "end"][q];
        let month = &date::format(c.days[i])[..7];
        let _ = write!(
            out,
            "<text x=\"{:.1}\" y=\"{}\" text-anchor=\"{anchor}\">{month}</text>",
            x(i),
            c.height - 6.0
        );
    }
    if c.area {
        let _ = write!(
            out,
            "<path class=\"area\" d=\"{path}L{:.1} {2:.1}L{:.1} {2:.1}Z\"/>",
            x(n - 1),
            x(0),
            y(0.0)
        );
    }
    let class = if c.area { "line down" } else { "line" };
    let _ = write!(out, "<path class=\"{class}\" d=\"{path}\"/></svg>");
    out
}

pub fn bars(label: &str, rows: &[(String, f64)], format: &dyn Fn(f64) -> String) -> String {
    const ROW: f64 = 26.0;
    const NAMES: f64 = 190.0;
    let height = rows.len() as f64 * ROW + 8.0;
    let hi = rows.iter().map(|r| r.1).fold(0.0, f64::max);
    let lo = rows.iter().map(|r| r.1).fold(0.0, f64::min);
    let range = if hi > lo { hi - lo } else { 1.0 };
    let x = |v: f64| NAMES + (v - lo) / range * (WIDTH - NAMES - 60.0);
    let zero = x(0.0);
    let mut out = format!(
        "<svg viewBox=\"0 0 {WIDTH} {height}\" role=\"img\" aria-label=\"{}\"><line class=\"grid\" x1=\"{zero:.1}\" x2=\"{zero:.1}\" y1=\"0\" y2=\"{height}\"/>",
        escape(label)
    );
    for (i, (name, v)) in rows.iter().enumerate() {
        let y = i as f64 * ROW + 6.0;
        let class = if *v < 0.0 { "bar down" } else { "bar" };
        let _ = write!(
            out,
            "<text x=\"{}\" y=\"{1:.1}\" text-anchor=\"end\">{2}</text><rect class=\"{class}\" x=\"{3:.1}\" y=\"{y:.1}\" width=\"{4:.1}\" height=\"16\" rx=\"2\"/><text x=\"{5:.1}\" y=\"{1:.1}\">{6}</text>",
            NAMES - 10.0,
            y + 13.0,
            escape(name),
            zero.min(x(*v)),
            (x(*v) - zero).abs().max(1.0),
            zero.max(x(*v)) + 6.0,
            escape(&format(*v))
        );
    }
    out + "</svg>"
}

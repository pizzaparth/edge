//! Point-in-time storage: remembers when each value became known, including revisions.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
struct Vintage {
    known: i32,
    effective: i32,
    value: f64,
}

#[derive(Clone, Debug, Default)]
pub struct PointInTime {
    /// Sorted by the day each value became known.
    rows: Vec<Vintage>,
}

impl PointInTime {
    /// Add a value that describes day `effective` and could first be read on day `known`.
    pub fn add(&mut self, effective: i32, known: i32, value: f64) {
        let at = self.rows.partition_point(|r| (r.known, r.effective) <= (known, effective));
        self.rows.insert(at, Vintage { known, effective, value });
    }

    fn readable(&self, day: i32) -> &[Vintage] {
        &self.rows[..self.rows.partition_point(|r| r.known <= day)]
    }

    /// The most recent value that could be read on `day`.
    pub fn latest(&self, day: i32) -> Option<f64> {
        // `max_by_key` returns the last of equal items, which is the newest revision.
        self.readable(day).iter().max_by_key(|r| r.effective).map(|r| r.value)
    }

    /// `latest` for each of these days, which must be in order. This takes one pass.
    pub fn latest_on(&self, days: &[i32]) -> Vec<Option<f64>> {
        let mut rows = self.rows.iter().peekable();
        let mut best: Option<&Vintage> = None;
        days.iter()
            .map(|&day| {
                while let Some(r) = rows.next_if(|r| r.known <= day) {
                    if best.is_none_or(|b| r.effective >= b.effective) {
                        best = Some(r);
                    }
                }
                best.map(|b| b.value)
            })
            .collect()
    }

    /// The history as it looked on `day`, with only the revisions published by then.
    pub fn as_of(&self, day: i32) -> BTreeMap<i32, f64> {
        self.readable(day).iter().map(|r| (r.effective, r.value)).collect()
    }
}

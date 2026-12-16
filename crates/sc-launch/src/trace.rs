use super::ReadAhead;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, ops::Range};

/// Observations for one package in one completed load. Supply a host revision
/// that identifies the package, ordered content, game build and city revision.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    revision: String,
    length: u64,
    reads: Vec<Range<u64>>,
}

pub struct LoadTrace(Trace);

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "invalid package read trace")
}

impl LoadTrace {
    pub fn new(revision: String, length: u64) -> io::Result<Self> {
        if revision.is_empty() || revision.len() > 1024 {
            return Err(invalid());
        }
        Ok(Self(Trace {
            revision,
            length,
            reads: Vec::new(),
        }))
    }

    /// Record successful reads in consumption order. False signals a full trace.
    pub fn record(&mut self, offset: u64, len: u64) -> io::Result<bool> {
        let end = offset.checked_add(len).ok_or_else(invalid)?;
        if end > self.0.length || len == 0 {
            return Err(invalid());
        }
        if self.0.reads.len() == 4096 {
            return Ok(false);
        }
        self.0.reads.push(offset..end);
        Ok(true)
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.0)?)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > 1 << 18 {
            return Err(invalid());
        }
        let data: Trace = serde_json::from_slice(bytes)?;
        let mut result = Self::new(data.revision, data.length)?;
        for r in data.reads {
            if !result.record(r.start, r.end.checked_sub(r.start).ok_or_else(invalid)?)? {
                return Err(invalid());
            }
        }
        Ok(result)
    }

    /// A range receives at most one vote per load. Earlier first use wins ties.
    /// Select unique bytes before sorting by file offset for sequential I/O.
    pub fn plan(traces: &[Self], min_loads: usize, mut budget: u64) -> io::Result<ReadAhead> {
        if min_loads == 0 || min_loads > traces.len() || traces.len() > 16 {
            return Err(invalid());
        }
        let first = &traces[0].0;
        let mut votes = BTreeMap::new();
        for Self(t) in traces {
            if t.revision != first.revision || t.length != first.length {
                return Err(invalid());
            }
            let mut seen = std::collections::BTreeSet::new();
            for (order, r) in t.reads.iter().enumerate() {
                let key = (r.start, r.end);
                if seen.insert(key) {
                    let (count, rank) = votes.entry(key).or_insert((0usize, 0usize));
                    *count += 1;
                    *rank += order;
                }
            }
        }
        let mut ranked: Vec<_> = votes
            .into_iter()
            .filter(|(_, (n, _))| *n >= min_loads)
            .collect();
        ranked.sort_unstable_by_key(|&(key, (n, order))| (std::cmp::Reverse(n), order, key));
        let mut chosen = BTreeMap::<u64, u64>::new();
        for ((mut start, end), _) in ranked {
            if budget == 0 || chosen.len() == 4096 {
                break;
            }
            // Coalesce any already-selected spans without charging them twice.
            let mut left = start;
            if let Some((&a, &b)) = chosen.range(..=start).next_back()
                && b >= start
            {
                left = a;
                start = b;
            }
            while start < end && budget > 0 {
                let next = chosen.range(start..).next().map(|(&a, &b)| (a, b));
                let stop = next
                    .map_or(end, |(a, _)| a.min(end))
                    .min(start.saturating_add(budget));
                budget -= stop - start;
                start = stop;
                if let Some((a, b)) = next
                    && a == stop
                {
                    chosen.remove(&a);
                    start = b;
                }
            }
            chosen.insert(left, start);
        }
        ReadAhead::from_observations(
            first.revision.clone(),
            first.length,
            chosen.into_iter().map(|(a, b)| a..b).collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn trace(ranges: &[(u64, u64)]) -> LoadTrace {
        let mut t = LoadTrace::new("city".into(), 1000).unwrap();
        for &(a, b) in ranges {
            assert!(t.record(a, b).unwrap());
        }
        LoadTrace::decode(&t.encode().unwrap()).unwrap()
    }
    #[test]
    fn count_loads_not_repetitions_and_prioritize_early_ranges() {
        let traces = [
            trace(&[(800, 100), (1, 10), (1, 10), (10, 30)]),
            trace(&[(800, 100), (10, 30)]),
        ];
        let p = LoadTrace::plan(&traces, 2, 110).unwrap();
        assert_eq!(p.ranges, vec![10..20, 800..900]);
    }
    #[test]
    fn overlapping_ranges_do_not_consume_the_budget_twice() {
        let t = trace(&[(20, 10), (50, 10), (10, 60), (100, 90)]);
        let p = LoadTrace::plan(&[t], 1, 65).unwrap();
        assert_eq!(p.ranges, vec![10..70, 100..105]);
    }
    #[test]
    fn stale_and_invalid_traces_fail_closed() {
        let mut t = LoadTrace::new("other".into(), 1000).unwrap();
        assert!(t.record(u64::MAX, 2).is_err());
        assert!(LoadTrace::plan(&[trace(&[]), t], 2, 100).is_err());
        assert!(
            LoadTrace::decode(br#"{"revision":"x","length":10,"reads":[{"start":9,"end":11}]}"#)
                .is_err()
        );
    }
}

//! Opt-in, read-only warmup for host-observed package ranges.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarmupStop {
    Finished,
    Budget,
    Cancelled,
    Stale,
}

#[derive(Debug)]
pub struct WarmupReport {
    pub bytes: u64,
    pub elapsed: Duration,
    pub stop: WarmupStop,
}

/// A host supplies its own content revision (including city/build identity).
/// The plan belongs to one package. No file paths are accepted from an archive.
pub struct ReadAhead {
    revision: String,
    length: u64,
    pub(crate) ranges: Vec<Range<u64>>,
}

impl ReadAhead {
    /// Merge overlapping observations before applying the byte budget.
    pub fn from_observations(
        revision: String,
        length: u64,
        mut ranges: Vec<Range<u64>>,
    ) -> io::Result<Self> {
        if revision.is_empty()
            || ranges.len() > 4096
            || ranges.iter().any(|r| r.start >= r.end || r.end > length)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid package observations",
            ));
        }
        ranges.sort_unstable_by_key(|r| r.start);
        let mut merged: Vec<Range<u64>> = Vec::new();
        for r in ranges {
            if let Some(last) = merged.last_mut()
                && last.end >= r.start
            {
                last.end = last.end.max(r.end);
            } else {
                merged.push(r);
            }
        }
        Ok(Self {
            revision,
            length,
            ranges: merged,
        })
    }

    /// Run on a worker with a separately opened read-only handle. Time and
    /// cancellation are checked between reads and cannot interrupt an OS read.
    pub fn run(
        &self,
        file: File,
        current_revision: &str,
        limit: u64,
        time: Duration,
        cancel: impl FnMut() -> bool,
    ) -> io::Result<WarmupReport> {
        self.run_with_buffer(
            file,
            current_revision,
            limit,
            time,
            cancel,
            &mut vec![0; 64 * 1024],
        )
    }

    /// Reuse one host-owned window across files without retaining any file handles.
    pub fn run_with_buffer(
        &self,
        mut file: File,
        current_revision: &str,
        limit: u64,
        time: Duration,
        mut cancel: impl FnMut() -> bool,
        buffer: &mut [u8],
    ) -> io::Result<WarmupReport> {
        if buffer.is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let start = Instant::now();
        let report = |bytes, stop| {
            Ok(WarmupReport {
                bytes,
                elapsed: start.elapsed(),
                stop,
            })
        };
        let metadata = file.metadata()?;
        if self.revision != current_revision || !metadata.is_file() || self.length != metadata.len()
        {
            return report(0, WarmupStop::Stale);
        }
        let mut bytes = 0;
        for range in &self.ranges {
            let mut position = range.start;
            while position < range.end {
                if cancel() {
                    return report(bytes, WarmupStop::Cancelled);
                }
                if bytes >= limit || start.elapsed() >= time {
                    return report(bytes, WarmupStop::Budget);
                }
                if position == range.start {
                    file.seek(SeekFrom::Start(position))?;
                }
                let size = (range.end - position)
                    .min(limit - bytes)
                    .min(buffer.len() as u64) as usize;
                let count = file.read(&mut buffer[..size])? as u64;
                if count == 0 {
                    return report(bytes, WarmupStop::Stale);
                }
                bytes += count;
                position += count;
            }
        }
        report(bytes, WarmupStop::Finished)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_warmup_merges_ranges_and_skips_invalidated_content() {
        let path = std::env::current_exe().unwrap();
        let open = || File::open(&path).unwrap();
        let size = open().metadata().unwrap().len();
        let plan = ReadAhead::from_observations("a".into(), size, vec![100..400, 0..200, 500..600])
            .unwrap();
        let run = |id, limit, time, stop| plan.run(open(), id, limit, time, || stop).unwrap();
        let time = Duration::from_secs(5);
        let complete = run("a", 600, time, false);
        assert_eq!((complete.bytes, complete.stop), (500, WarmupStop::Finished));
        let limited = run("a", 480, time, false);
        assert_eq!((limited.bytes, limited.stop), (480, WarmupStop::Budget));
        assert_eq!(run("b", 600, time, false).stop, WarmupStop::Stale);
        assert_eq!(run("a", 600, time, true).stop, WarmupStop::Cancelled);
        assert_eq!(run("a", 600, Duration::ZERO, false).bytes, 0);
        assert!(
            ReadAhead::from_observations("a".into(), size, vec![size..u64::MAX, 1..2]).is_err()
        );
    }
}

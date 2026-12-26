//! One persistent compute peer. Unlike audit snapshots, results cannot be sampled or dropped
//! individually. Both halves belong to the same caller and are returned in submission order.
use std::{
    io,
    sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
    thread,
    time::{Duration, Instant},
};

pub struct Tandem<T> {
    submit: SyncSender<T>,
    done: Receiver<T>,
    expired: bool,
}

impl<T: Send + 'static> Tandem<T> {
    pub fn start(name: &str, compute: fn(&mut T)) -> io::Result<Self> {
        let (submit, jobs) = sync_channel(1);
        let (results, done) = sync_channel(1);
        // Peer owns all its data. Closing the channels retires it even after a timeout.
        thread::Builder::new().name(name.into()).spawn(move || {
            while let Ok(mut part) = jobs.recv() {
                compute(&mut part);
                if results.send(part).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self {
            submit,
            done,
            expired: false,
        })
    }

    /// The local half can borrow the caller's snapshot. Only the peer's input
    /// crosses threads. Err returns the unsubmitted input without running local.
    /// Ok(None) discards both results on timeout/disconnect. Keep local pure,
    /// since it is not preempted when the budget expires.
    pub fn pair<R>(
        &mut self,
        second: T,
        budget: Duration,
        local: impl FnOnce() -> R,
    ) -> Result<Option<(R, T)>, T> {
        let start = Instant::now();
        if self.expired {
            match self.done.try_recv() {
                Ok(_) => self.expired = false,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Err(second),
            }
        }
        if budget.is_zero() {
            return Err(second);
        }
        if let Err(TrySendError::Disconnected(value) | TrySendError::Full(value)) =
            self.submit.try_send(second)
        {
            return Err(value);
        }
        // Also invalidate the reply if the caller unwinds.
        self.expired = true;
        let first = local();
        match self
            .done
            .recv_timeout(budget.saturating_sub(start.elapsed()))
        {
            Ok(second) => {
                self.expired = false;
                Ok((start.elapsed() <= budget).then_some((first, second)))
            }
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeout_is_atomic_and_a_late_reply_cannot_match_the_next_pair() {
        let (tx, rx) = sync_channel(1);
        let mut peer = Tandem::start("test-peer", |x: &mut (usize, Option<Receiver<()>>)| {
            if let Some(gate) = x.1.take() {
                gate.recv().unwrap();
            }
            x.0 += 1;
        })
        .unwrap();
        let job = |id| (id, None);
        let budget = Duration::from_secs(2);
        assert!(matches!(
            peer.pair((1, Some(rx)), Duration::from_millis(1), || 0),
            Ok(None)
        ));
        assert!(matches!(
            peer.pair(job(3), budget, || unreachable!()),
            Err((3, _))
        ));
        tx.send(()).unwrap();
        let start = Instant::now();
        loop {
            match peer.pair(job(5), budget, || 5) {
                Ok(Some((5, (6, _)))) => break,
                Err(_) if start.elapsed() < budget => thread::yield_now(),
                _ => panic!("invalid completion"),
            }
        }
    }
}

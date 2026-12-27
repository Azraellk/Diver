//! A song that is still arriving from the internet. It is only ever held in
//! memory, and is gone once nothing plays it.

use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use symphonia::core::io::MediaSource;

/// How long playback waits for more of the song before giving up.
const PATIENCE: Duration = Duration::from_secs(12);

#[derive(Default)]
struct Buffer {
    data: Vec<u8>,
    done: bool,
    failed: bool,
}

pub struct Remote {
    buffer: Mutex<Buffer>,
    arrived: Condvar,
    size: Option<u64>,
    pub(crate) seconds: f64,
}

impl std::fmt::Debug for Remote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Remote({} bytes)", self.len())
    }
}

impl Remote {
    /// `size` in bytes and `seconds` are what the service says about the song.
    pub fn new(size: Option<u64>, seconds: f64) -> Arc<Self> {
        Arc::new(Remote {
            buffer: Mutex::default(),
            arrived: Condvar::new(),
            size,
            seconds,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Buffer> {
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn len(&self) -> usize {
        self.lock().data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn push(&self, part: &[u8]) {
        self.lock().data.extend_from_slice(part);
        self.arrived.notify_all();
    }

    /// Says that nothing more will arrive, because it's complete or it failed.
    pub fn finish(&self, complete: bool) {
        let mut b = self.lock();
        b.done = true;
        b.failed = !complete;
        drop(b);
        self.arrived.notify_all();
    }

    /// A reader, and the switch that lets it jump around. Until that is on, the
    /// decoder reads in order, instead of first looking at the end of the song.
    pub(crate) fn reader(self: &Arc<Self>) -> (Reader, Arc<AtomicBool>) {
        let jumps = Arc::new(AtomicBool::new(false));
        let reader = Reader {
            remote: self.clone(),
            at: 0,
            jumps: jumps.clone(),
        };
        (reader, jumps)
    }
}

pub(crate) struct Reader {
    remote: Arc<Remote>,
    at: usize,
    jumps: Arc<AtomicBool>,
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        let mut b = self.remote.lock();
        while self.at >= b.data.len() && !b.done {
            let (next, wait) = self
                .remote
                .arrived
                .wait_timeout(b, PATIENCE)
                .unwrap_or_else(PoisonError::into_inner);
            b = next;
            if wait.timed_out() && self.at >= b.data.len() {
                return Err(Error::new(ErrorKind::TimedOut, "the song stopped arriving"));
            }
        }
        let rest = b.data.get(self.at..).unwrap_or_default();
        if rest.is_empty() && b.failed {
            return Err(Error::new(ErrorKind::ConnectionAborted, "the connection was lost"));
        }
        let n = rest.len().min(out.len());
        for (o, i) in out.iter_mut().zip(rest) {
            *o = *i;
        }
        self.at += n;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let from = |base: u64, by: i64| base.checked_add_signed(by);
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(by) => from(self.at as u64, by),
            SeekFrom::End(by) => self.byte_len().and_then(|len| from(len, by)),
        };
        let at = at.ok_or_else(|| Error::from(ErrorKind::InvalidInput))?;
        self.at = usize::try_from(at).map_err(|_| Error::from(ErrorKind::InvalidInput))?;
        Ok(at)
    }
}

impl MediaSource for Reader {
    fn is_seekable(&self) -> bool {
        self.jumps.load(Relaxed)
    }

    fn byte_len(&self) -> Option<u64> {
        let b = self.remote.lock();
        if b.done { Some(b.data.len() as u64) } else { self.remote.size }
    }
}

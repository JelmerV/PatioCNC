//! [`Ring`]: the fixed-size buffer the UI thread records into.

use super::{Event, Stamped};

/// A fixed-capacity ring of events. [`Ring::push`] never allocates: when the ring is full it overwrites the oldest event and
/// counts the drop. [`Ring::drain_into`] hands the events, oldest first, to the writer and reports the drops once.
#[derive(Debug)]
pub struct Ring {
    buf: Vec<Stamped>,
    /// The index of the oldest event.
    head: usize,
    len: usize,
    dropped: u32,
}

impl Ring {
    /// A ring holding at most `capacity` events (at least one), allocated now.
    pub fn new(capacity: usize) -> Ring {
        let capacity = capacity.max(1);
        Ring {
            buf: vec![
                Stamped {
                    t: 0,
                    event: Event::Undo,
                };
                capacity
            ],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Events lost to a full ring since the last drain.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Records `e`: no lock, no allocation. A full ring drops its oldest event.
    #[inline]
    pub fn push(&mut self, e: Stamped) {
        let cap = self.buf.len();
        if self.len == cap {
            self.buf[self.head] = e;
            self.head = (self.head + 1) % cap;
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.buf[(self.head + self.len) % cap] = e;
            self.len += 1;
        }
    }

    /// The events, oldest first, without removing them.
    pub fn iter(&self) -> impl Iterator<Item = &Stamped> {
        let cap = self.buf.len();
        (0..self.len).map(move |i| &self.buf[(self.head + i) % cap])
    }

    /// Moves every event, oldest first, to the end of `out` and empties the ring. When events were dropped, a
    /// [`Event::Dropped`] comes first, stamped with the oldest kept event's time (or `t` when none is left), so the reader
    /// knows the stream has a gap and the times still never go back.
    pub fn drain_into(&mut self, t: u64, out: &mut Vec<Stamped>) {
        if self.dropped > 0 {
            out.push(Stamped {
                t: self.iter().next().map_or(t, |e| e.t),
                event: Event::Dropped {
                    count: self.dropped,
                },
            });
        }
        out.extend(self.iter().copied());
        self.head = 0;
        self.len = 0;
        self.dropped = 0;
    }
}

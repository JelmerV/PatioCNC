//! The check that a chain of references ends: a file can make entities refer to each other in a ring, or in a chain as long as
//! the file. Every entity is looked at once, whatever the number of checks and whether they pass, so checking every solid of a
//! file costs one pass over it.
use super::{Entity, Node, Table};
use crate::step::MAX_DEPTH;

const UNKNOWN: u32 = 0;
/// Longer than [`MAX_DEPTH`]; lengths are not counted further.
const TOO_DEEP: u32 = MAX_DEPTH as u32 + 1;
/// From here on: place `mark - FAILED` in `failures`.
const FAILED: u32 = TOO_DEEP + 1;
/// On the chain that is being followed.
const OPEN: u32 = u32::MAX;

/// How long the longest chain of references from each entity is, for the entities looked at so far.
pub struct Depths {
    /// The number of entities on the longest chain, itself included, or one of the marks above.
    of: Vec<u32>,
    failures: Vec<String>,
}

/// An entity on the chain: the nodes of its values still to look at, and the longest chain behind it so far.
struct Step {
    slot: usize,
    next: usize,
    end: usize,
    below: u32,
}

impl Depths {
    pub fn new(table: &Table) -> Self {
        Depths {
            of: vec![UNKNOWN; table.slots.len()],
            failures: vec![],
        }
    }

    /// Refuses an entity from which the references run in a ring, longer than [`MAX_DEPTH`] entities, or to one the file does
    /// not have. After `Ok`, following references from it ends.
    pub fn check(&mut self, e: Entity) -> Result<(), String> {
        if self.of[e.slot] == UNKNOWN {
            self.walk(e.table, e.slot);
        }
        match self.of[e.slot] {
            TOO_DEEP => Err(format!(
                "{}: its references go deeper than {MAX_DEPTH} entities",
                e.label()
            )),
            m if m >= FAILED => Err(self.failures[(m - FAILED) as usize].clone()),
            _ => Ok(()),
        }
    }

    fn walk(&mut self, t: &Table, slot: usize) {
        let mut chain = vec![self.open(t, slot)];
        while let Some(at) = chain.last_mut() {
            if at.next == at.end {
                // everything behind it is known: it is one longer than the longest
                let depth = (at.below + 1).min(TOO_DEEP);
                self.of[at.slot] = depth;
                chain.pop();
                if let Some(up) = chain.last_mut() {
                    up.below = up.below.max(depth);
                }
                continue;
            }
            let node = t.nodes[at.next];
            at.next += 1;
            let Node::Reference(id) = node else {
                continue;
            };
            let from = Entity {
                table: t,
                slot: at.slot,
            };
            let Some(to) = t.get(id) else {
                let why = format!(
                    "{}: refers to #{id}, which the file does not have",
                    from.label()
                );
                return self.fail(&chain, Err(why));
            };
            match self.of[to.slot] {
                UNKNOWN => chain.push(self.open(t, to.slot)),
                OPEN => {
                    let why = format!(
                        "{}: refers back to itself through #{}",
                        to.label(),
                        from.id()
                    );
                    return self.fail(&chain, Err(why));
                }
                known if known >= FAILED => return self.fail(&chain, Ok(known)),
                known => at.below = at.below.max(known),
            }
        }
    }

    /// Everything on the chain leads to the failure: a new one, or one met before.
    fn fail(&mut self, chain: &[Step], what: Result<u32, String>) {
        let mark = what.unwrap_or_else(|why| {
            self.failures.push(why);
            FAILED + self.failures.len() as u32 - 1
        });
        for s in chain {
            self.of[s.slot] = mark;
        }
    }

    fn open(&mut self, t: &Table, slot: usize) -> Step {
        self.of[slot] = OPEN;
        let n = t.slots[slot].node as usize;
        Step {
            slot,
            next: n,
            end: t.after(n),
            below: 0,
        }
    }
}

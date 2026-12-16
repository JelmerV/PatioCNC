//! Generators for the tests of the registry, the index, the coordinator and the commands.
//!
//! [`Square`] keeps one square per shape group named `sq` or `sq:<shape id>`: as wide as the stock is thick, at the lower
//! left corner of shape `<shape id>` (or at the origin). So a square reads the stock's thickness and, with a source, that
//! shape, which can be another group's square: the index orders them, and two that read each other make a cycle.
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan,
};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};

/// How a [`Square`] misbehaves, for the error paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Every regeneration fails.
    Fail,
    /// The second regeneration it runs is cancelled.
    CancelSecond,
    /// Its plan replaces a shape that is not its member.
    Trespass,
}

pub struct Square {
    pub desc: GeneratorDescriptor,
    pub fault: Fault,
    /// Regenerations run, for "undo and redo never run a generator".
    pub calls: AtomicUsize,
}

impl Square {
    pub const fn new(id: &'static str, order: u16, mode: Mode) -> Self {
        Self {
            desc: GeneratorDescriptor {
                id: GeneratorId(id),
                name: "Finger joints",
                order,
                mode,
            },
            fault: Fault::None,
            calls: AtomicUsize::new(0),
        }
    }

    pub const fn faulty(id: &'static str, order: u16, fault: Fault) -> Self {
        let mut s = Self::new(id, order, Mode::Automatic);
        s.fault = fault;
        s
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Groups this generator keeps: `<id>` or `<id>:<source>`.
    fn source(&self, g: &ShapeGroup) -> Option<Option<ObjectId>> {
        let rest = g.name.strip_prefix(self.desc.id.0)?;
        if rest.is_empty() {
            return Some(None);
        }
        let n: u64 = rest.strip_prefix(':')?.parse().ok()?;
        Some(Some(ObjectId::from_wire(n)))
    }
}

/// The square of side `side` at `at`.
pub fn square(at: [f64; 2], side: f64) -> LoopData {
    crate::shapes::new_rect(at, [at[0] + side, at[1] + side], 0.0, None)
}

impl DynGenerator for Square {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &self.desc
    }

    fn instances(&self, d: &ProjectData) -> Vec<Instance> {
        d.groups
            .iter()
            .filter_map(|g| {
                let src = self.source(g)?;
                let mut dependencies = vec![Dependency::StockThickness];
                dependencies.extend(src.map(Dependency::Shape));
                Some(Instance {
                    key: g.id,
                    dependencies,
                    members: d
                        .loops
                        .iter()
                        .filter(|l| l.grp == Some(g.id))
                        .map(|l| l.id)
                        .collect(),
                })
            })
            .collect()
    }

    fn regenerate(&self, ctx: &GeneratorContext, key: i64) -> Result<RegenPlan, RegenError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        match self.fault {
            Fault::Fail => return Err(RegenError::Failed("broken".into())),
            Fault::CancelSecond if n % 2 == 1 => return Err(RegenError::Cancelled),
            _ => {}
        }
        if ctx.cancelled() {
            return Err(RegenError::Cancelled);
        }
        let d = ctx.data;
        let Some(src) = d
            .groups
            .iter()
            .find(|g| g.id == key)
            .and_then(|g| self.source(g))
        else {
            return Ok(RegenPlan::default());
        };
        let side = d.stock.t;
        if side > 100.0 {
            return Err(RegenError::Unfit(format!("{side} mm is too thick")));
        }
        let at = match src {
            Some(id) => match d.loops.iter().find(|l| l.id == id) {
                Some(l) => crate::shapes::bbox_many(std::iter::once(l))
                    .map_or([0.0, 0.0], |b| [b[0], b[1]]),
                None => return Err(RegenError::Unfit("the source is gone".into())),
            },
            None => [0.0, 0.0],
        };
        let mut want = square(at, side);
        want.grp = Some(key);
        let members: Vec<&LoopData> = d.loops.iter().filter(|l| l.grp == Some(key)).collect();
        let mut plan = RegenPlan::default();
        if self.fault == Fault::Trespass {
            if let Some(other) = d.loops.iter().find(|l| l.grp != Some(key)) {
                plan.members.push(Member::Replace(other.clone()));
            }
        }
        match members.split_first() {
            None => plan.members.push(Member::Add(want)),
            Some((first, rest)) => {
                want.id = first.id;
                want.ops = first.ops.clone();
                if **first != want {
                    plan.members.push(Member::Replace(want));
                }
                plan.members
                    .extend(rest.iter().map(|l| Member::Remove(l.id)));
            }
        }
        Ok(plan)
    }
}

/// A project with a square group per entry of `groups` (`(group id, name)`), each with one square of side 1 at the origin
/// (out of date, unless the stock is 1 mm thick), and a source rectangle with id 1.
pub fn project(groups: &[(i64, &str)]) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    d.loops.clear();
    let mut src = crate::shapes::new_rect([30.0, 40.0], [60.0, 50.0], 0.0, None);
    src.id = ObjectId::from_wire(1);
    d.loops.push(src);
    for (gid, name) in groups {
        d.groups.push(ShapeGroup {
            id: *gid,
            name: (*name).to_string(),
            locked: false,
            text: None,
            linked: None,
        });
        let mut l = square([0.0, 0.0], 1.0);
        l.grp = Some(*gid);
        d.loops.push(l);
    }
    crate::ids::normalize(&mut d);
    d
}

/// The id of the (first) shape of group `gid`.
pub fn member(d: &ProjectData, gid: i64) -> ObjectId {
    d.loops
        .iter()
        .find(|l| l.grp == Some(gid))
        .map_or(ObjectId::NONE, |l| l.id)
}

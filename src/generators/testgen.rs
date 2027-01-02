//! Generators for the tests of the registry, the index, the coordinator and the commands.
//!
//! [`Square`] keeps one square per shape group named `sq` or `sq:<shape id>`, in the drawing or in a Part: as wide as the
//! stock is thick, at the lower left corner of shape `<shape id>` (or at the origin). So a square reads the stock's
//! thickness and, with a source, that shape, which can be another group's square: the index orders them, and two that read
//! each other make a cycle. A name ending in `@<side>` saves a side of its own (set through [`SIDE`]'s form), which the
//! thickness no longer changes.
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan, SetScope,
};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::settings::{DefaultValue, FieldKind, FieldSpec, Values, When};

/// The settings of a square: its side.
pub static SIDE: [FieldSpec; 1] = [FieldSpec {
    key: "side",
    label: "Side",
    tip: None,
    kind: FieldKind::Length {
        min: 0.1,
        max: 1000.0,
        speed: 0.1,
        decimals: 2,
    },
    default: DefaultValue::Length(1.0),
    when: When::Always,
}];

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
    /// Its plan replaces the project's first operation, which it does not own.
    TakeOperation,
    /// Its plan replaces the project's relief, which it does not own.
    TakeRelief,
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

    /// Groups this generator keeps: `<id>` or `<id>:<source>`, each optionally with `@<side>`.
    fn source(&self, g: &ShapeGroup) -> Option<Option<ObjectId>> {
        let rest = g.name.strip_prefix(self.desc.id.0)?;
        let rest = rest.split('@').next().unwrap_or("");
        if rest.is_empty() {
            return Some(None);
        }
        let n: u64 = rest.strip_prefix(':')?.parse().ok()?;
        Some(Some(ObjectId::from_wire(n)))
    }

    /// The side a group saved, if any.
    fn saved_side(g: &ShapeGroup) -> Option<f64> {
        g.name.split_once('@').and_then(|(_, s)| s.parse().ok())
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

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let (Some(groups), Some(loops)) = (scope.groups(d), scope.loops(d)) else {
            return Vec::new();
        };
        groups
            .iter()
            .filter_map(|g| {
                let src = self.source(g)?;
                let mut dependencies = vec![Dependency::StockThickness];
                dependencies.extend(src.map(Dependency::Shape));
                Some(Instance {
                    key: g.id,
                    dependencies,
                    members: loops
                        .iter()
                        .filter(|l| l.grp == Some(g.id))
                        .map(|l| l.id)
                        .collect(),
                    group: Some(g.id),
                    ..Instance::default()
                })
            })
            .collect()
    }

    fn form(&self) -> Option<&'static [FieldSpec]> {
        Some(&SIDE)
    }

    /// Out of date when a member is not a square of the side it should have (cheap: no plan is made).
    fn stale(&self, d: &ProjectData, scope: SetScope, key: i64) -> Option<String> {
        let g = scope.groups(d)?.iter().find(|g| g.id == key)?;
        let side = Self::saved_side(g).unwrap_or(d.stock.t);
        let l = scope.loops(d)?.iter().find(|l| l.grp == Some(key))?;
        let b = crate::shapes::bbox(l)?;
        ((b[2] - b[0] - side).abs() > 1e-9).then(|| format!("not {side} mm wide"))
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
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
        let (loops, groups) = (ctx.loops(), ctx.groups());
        let Some(g) = groups.iter().find(|g| g.id == key) else {
            return Ok(RegenPlan::default());
        };
        let Some(src) = self.source(g) else {
            return Ok(RegenPlan::default());
        };
        let mut plan = RegenPlan::default();
        let side = match params.and_then(|v| v.length("side")) {
            Some(side) => {
                // new settings are saved with the set
                let base = g.name.split('@').next().unwrap_or("");
                plan.group = Some(ShapeGroup {
                    name: format!("{base}@{side}"),
                    ..g.clone()
                });
                side
            }
            None => Self::saved_side(g).unwrap_or(ctx.thickness(d.stock.t)),
        };
        if side > 100.0 {
            return Err(RegenError::Unfit(format!("{side} mm is too thick")));
        }
        let at = match src {
            Some(id) => match loops.iter().find(|l| l.id == id) {
                Some(l) => crate::shapes::bbox_many(std::iter::once(l))
                    .map_or([0.0, 0.0], |b| [b[0], b[1]]),
                None => return Err(RegenError::Unfit("the source is gone".into())),
            },
            None => [0.0, 0.0],
        };
        let mut want = square(at, side);
        want.grp = Some(key);
        let members: Vec<&LoopData> = loops.iter().filter(|l| l.grp == Some(key)).collect();
        match self.fault {
            Fault::Trespass => {
                if let Some(other) = loops.iter().find(|l| l.grp != Some(key)) {
                    plan.members.push(Member::Replace(other.clone()));
                }
            }
            Fault::TakeOperation => {
                if let Some(o) = d.ops.first() {
                    let mut o = o.clone();
                    o.name = "taken".into();
                    plan.operations.push(o);
                }
            }
            Fault::TakeRelief => {
                plan.relief = Some(crate::model::Relief {
                    name: "taken".into(),
                    nx: 1,
                    ny: 1,
                    res: 1.0,
                    zmax: 1.0,
                    hm: "AAA=".into(),
                    x: 0.0,
                    y: 0.0,
                    scale: 1.0,
                    edge: false,
                })
            }
            _ => {}
        }
        match members.split_first() {
            None => plan.members.push(Member::Add(want)),
            Some((first, rest)) => {
                want.id = first.id;
                want.ops = first.ops.clone();
                let xy = want.pts.to_vec();
                want.pts = first.pts.made_again(xy, (0..4).map(|k| (k, k)), false);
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
            generated: None,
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

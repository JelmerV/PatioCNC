//! Finger joints as a generator (Ext 5b): each cut of the Fingers tool (the shapes whose `FingerSpec` share an id) is a
//! generated set that reads the stock's thickness. A new thickness cuts the fingers again (`joints::refit`), in place: every
//! shape keeps its id and its operations, so tabs and order stay. A set moved, turned or mirrored as a whole is cut again
//! where and as it stands (Ext 5e, `joints::refit`). Shapes changed by hand since they were cut (resized, sheared, edited)
//! are detached: they forget their fingers, keep their outline, and the note says so. Fingers that do not fit the new
//! thickness stay as they were, and the note says so too. A set inside a Part follows like one in the drawing (O1, Ext 5f):
//! it is cut again in the Part's definition, so every instance of the Part follows. The finger metadata in the project file
//! is unchanged.
use std::collections::BTreeMap;

use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan, SetScope,
};
use crate::ids::ObjectId;
use crate::joints::{self, Refit};
use crate::model::{LoopData, ProjectData};
use crate::settings::Values;

/// The finger joint generator.
pub struct Fingers;

/// Its registry entry.
pub static FINGERS: Fingers = Fingers;

const DESCRIPTOR: GeneratorDescriptor = GeneratorDescriptor {
    id: GeneratorId("fingers"),
    name: "Finger joints",
    order: 10,
    mode: Mode::Automatic,
};

#[cfg(test)]
thread_local! {
    /// Regenerations run on this thread, for "undo and redo never cut the fingers again".
    pub(crate) static RUNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl DynGenerator for Fingers {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &DESCRIPTOR
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let mut sets: BTreeMap<i64, Vec<ObjectId>> = BTreeMap::new();
        for l in scope.loops(d).unwrap_or(&[]) {
            if let Some(s) = &l.fj {
                sets.entry(s.id).or_default().push(l.id);
            }
        }
        sets.into_iter()
            .map(|(key, members)| Instance {
                key,
                dependencies: vec![Dependency::StockThickness],
                members,
                ..Instance::default()
            })
            .collect()
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        _params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        #[cfg(test)]
        RUNS.with(|n| n.set(n.get() + 1));
        let group: Vec<&LoopData> = ctx
            .loops()
            .iter()
            .filter(|l| l.fj.as_ref().is_some_and(|s| s.id == key))
            .collect();
        let made_for = (group.iter().find_map(|l| l.fj.as_ref())).map_or(0.0, |s| s.depth);
        let t = ctx.thickness(made_for);
        // cut for this thickness already
        if group
            .iter()
            .all(|l| l.fj.as_ref().is_some_and(|s| (s.depth - t).abs() <= 1e-9))
        {
            return Ok(RegenPlan::default());
        }
        let mut notes = Vec::new();
        let members = match joints::refit(&group, t) {
            Refit::Done(ls) if ls.len() == group.len() => group
                .iter()
                .zip(ls)
                // only the outline and the finger settings are new: the name, lock, visibility, start point and array of the
                // shape are the person's, as are its id and operations
                .map(|(old, l)| {
                    Member::Replace(LoopData {
                        pts: l.pts,
                        fj: l.fj,
                        ..(*old).clone()
                    })
                })
                .collect(),
            Refit::Done(_) | Refit::Stale => {
                notes.push(crate::i18n::tr_n(
                    group.len() as u64,
                    "The fingers of {n} shape were changed by hand and were not cut again.",
                    "The fingers of {n} shapes were changed by hand and were not cut again.",
                ));
                group
                    .iter()
                    .map(|old| {
                        Member::Replace(LoopData {
                            fj: None,
                            ..(*old).clone()
                        })
                    })
                    .collect()
            }
            Refit::Unfit => {
                return Err(RegenError::Unfit(crate::i18n::tr_f(
                    "The fingers do not fit a material {t} mm thick: they stay as they were.",
                    &[("t", &t)],
                )))
            }
        };
        Ok(RegenPlan {
            members,
            notes,
            ..RegenPlan::default()
        })
    }
}

#[cfg(test)]
mod tests;

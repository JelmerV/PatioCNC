//! Boxes as a generator (Ext 5h): a box made with the Box tool keeps its settings in its group's record
//! (`model::BoxRecord`), and is made again from them when the stock's thickness changes (O2; unless it is kept as made) or
//! when it is edited with new settings (an explicit run with the Box form's values, which the record then saves).
//!
//! Each plate is found where it stands now (moved, turned or mirrored on its own: `joints::frame::locate` against the plate
//! as it was made) and the new plate is put in the same place; its shapes keep their ids, operations and tabs while their
//! number stays. A plate the box no longer has (fewer dividers) goes; a new one is added to the right of the box, clear of
//! the shapes that are there (`place`). A plate changed by hand (one that is a curve shape was: the box makes polylines) is
//! detached from the box (it leaves the group and keeps its outline) and the note says so, as it does when larger plates came to
//! lie over one another. A locked plate follows like any other (the lock stops changes by hand, as for finger joints). The outside cut the box made follows the thickness
//! (`t + CUT_BELOW`).
use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan, SetScope,
};
use crate::ids::ObjectId;
use crate::joints::frame::locate;
use crate::joints::{Panel, Side};
use crate::model::{BoxRecord, Generated, LoopData, PlateRef, ProjectData, ShapeGroup};
use crate::settings::{FieldContext, FieldSpec, Values};
use crate::tools::boxes::{self as tool, CUT_BELOW};
use crate::tools::TypedTool;

/// The box generator.
mod place;

pub struct Boxes;

/// Its registry entry.
pub static BOXES: Boxes = Boxes;

const DESCRIPTOR: GeneratorDescriptor = GeneratorDescriptor {
    id: GeneratorId("box"),
    name: "Box",
    order: 20,
    mode: Mode::Automatic,
};

/// The box records of a scope's groups.
fn records(groups: &[ShapeGroup]) -> impl Iterator<Item = (&ShapeGroup, &BoxRecord)> {
    groups.iter().filter_map(|g| match &g.generated {
        Some(Generated::Box(b)) => Some((g, b)),
        _ => None,
    })
}

/// Which plate of the box each panel is: its side, for a divider the way it splits the box, and its turn among those. A
/// panel's place in the list shifts when a lid or a divider comes or goes (the lid is second, the dividers across the width
/// come before those across the depth); this does not.
fn plate_ids(panels: &[Panel]) -> Vec<(Side, Option<bool>, usize)> {
    let mut ids: Vec<(Side, Option<bool>, usize)> = Vec::with_capacity(panels.len());
    for p in panels {
        let (side, split) = (p.side, p.pos.map(|(across_w, _)| across_w));
        let nth = ids
            .iter()
            .filter(|(s, a, _)| (*s, *a) == (side, split))
            .count();
        ids.push((side, split, nth));
    }
    ids
}

fn unfit(why: impl std::fmt::Display) -> RegenError {
    RegenError::Unfit(crate::i18n::tr_f(
        "The box cannot be made again: {why} It stays as it was.",
        &[("why", &why)],
    ))
}

impl DynGenerator for Boxes {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &DESCRIPTOR
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let (Some(groups), Some(loops)) = (scope.groups(d), scope.loops(d)) else {
            return Vec::new();
        };
        if records(groups).next().is_none() {
            return Vec::new();
        }
        let mut members = super::text::group_members(loops);
        records(groups)
            .map(|(g, b)| Instance {
                key: g.id,
                dependencies: if b.follow {
                    vec![Dependency::StockThickness]
                } else {
                    Vec::new()
                },
                members: members.remove(&g.id).unwrap_or_default(),
                owned_ops: b.cut.into_iter().collect(),
                group: Some(g.id),
                owns_relief: false,
            })
            .collect()
    }

    fn form(&self) -> Option<&'static [FieldSpec]> {
        Some(tool::FIELDS)
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        let d = ctx.data;
        let Some((g, rec)) = records(ctx.groups()).find(|(g, _)| g.id == key) else {
            return Ok(RegenPlan::default());
        };
        let t = ctx.thickness(rec.t);
        if params.is_none() && (!rec.follow || (rec.t - t).abs() <= 1e-9) {
            return Ok(RegenPlan::default());
        }
        if !(rec.t > 0.0) {
            return Err(unfit(crate::i18n::tr(
                "its record does not say how thick it was.",
            )));
        }
        let fctx = FieldContext { tools: &d.tools };
        let old_v = Values::from_saved(tool::FIELDS, &rec.settings, &fctx);
        let new_v = params.cloned().unwrap_or_else(|| old_v.clone());
        let old_p = tool::Boxes::params(&old_v).map_err(|e| unfit(e.message()))?;
        let new_p = tool::Boxes::params(&new_v).map_err(|e| unfit(e.message()))?;
        let old_dog = match (&old_p.dogbone, rec.dia) {
            (Some((relief, ..)), Some(dia)) => Some((dia, *relief)),
            _ => None,
        };
        let new_dog = new_p
            .dogbone
            .as_ref()
            .map(|(relief, from, typed)| (tool::cutter(d, from, *typed).0, *relief));
        let old_panels = crate::joints::box_panels(tool::spec_of(&old_p, rec.t)).map_err(unfit)?;
        let new_panels = crate::joints::box_panels(tool::spec_of(&new_p, t)).map_err(unfit)?;
        let (old_up, _) = tool::plates(&old_panels, old_dog, &[]);
        let (new_up, _) = tool::plates(&new_panels, new_dog, &[]);
        let (old_ids, new_ids) = (plate_ids(&old_panels), plate_ids(&new_panels));
        // where the plate that was panel `i` is among the new panels
        let now = |i: usize| {
            let id = old_ids.get(i)?;
            new_ids.iter().position(|n| n == id)
        };
        let loops = ctx.loops();
        let find = |id: ObjectId| loops.iter().find(|l| l.id == id);
        let mut plan = RegenPlan::default();
        let mut refs: Vec<PlateRef> = Vec::new();
        let mut handles = 0usize;
        let mut handle = || {
            handles += 1;
            crate::tools::added_handle(handles)
        };
        let mut detached = 0u64;
        // each plate's bounding box before and after, for the note about plates that came to overlap
        let mut stand: Vec<(Option<place::Bb>, place::Bb)> = Vec::new();
        let first = rec.plates.first().and_then(|p| find(p.outline));
        for pr in &rec.plates {
            let set: Vec<&LoopData> = std::iter::once(pr.outline)
                .chain(pr.holes.iter().copied())
                .filter_map(find)
                .collect();
            let located = old_up
                .get(pr.panel)
                .filter(|_| set.len() == 1 + pr.holes.len() && !set.iter().any(|l| l.is_native()))
                .and_then(|old| locate(old, &set));
            let Some(loc) = located else {
                // changed by hand: it leaves the box and keeps its outline
                detached += 1;
                plan.members.extend(set.iter().map(|l| {
                    Member::Replace(LoopData {
                        grp: None,
                        ..(*l).clone()
                    })
                }));
                continue;
            };
            let Some((panel, new)) = now(pr.panel).and_then(|n| Some((n, new_up.get(n)?))) else {
                plan.members
                    .extend(set.iter().map(|l| Member::Remove(l.id)));
                continue;
            };
            let mut ids = Vec::new();
            let mut used = vec![false; set.len()];
            let placed = loc.place(new);
            if let Some(bb) = crate::shapes::bbox_many(placed.iter()) {
                stand.push((crate::shapes::bbox_many(set.iter().copied()), bb));
            }
            for (k, mut l) in placed.into_iter().enumerate() {
                let was = old_up[pr.panel]
                    .get(k)
                    .and(loc.placed_index(k))
                    .and_then(|i| set.get(i).map(|s| (i, *s)));
                match was {
                    // made again: the outline is new, the shape and all that was set on it (its name, lock, start,
                    // operations, array) stay
                    Some((i, s)) => {
                        used[i] = true;
                        l = LoopData {
                            pts: l.pts,
                            c: l.c,
                            rc: l.rc,
                            cr: l.cr,
                            el: l.el,
                            pt: l.pt,
                            fj: l.fj,
                            grp: Some(key),
                            ..s.clone()
                        };
                    }
                    None => {
                        let like = set[0];
                        (l.grp, l.lay, l.ops) = (Some(key), like.lay, like.ops.clone());
                        (l.hide, l.lock) = (like.hide, like.lock);
                        l.id = handle();
                    }
                }
                ids.push(l.id);
                plan.members.push(match was {
                    Some(_) => Member::Replace(l),
                    None => Member::Add(l),
                });
            }
            plan.members.extend(
                set.iter()
                    .zip(&used)
                    .filter(|(_, u)| !**u)
                    .map(|(s, _)| Member::Remove(s.id)),
            );
            if let Some((outline, holes)) = ids.split_first() {
                refs.push(PlateRef {
                    panel,
                    outline: *outline,
                    holes: holes.to_vec(),
                });
            }
        }
        // plates the box did not have (more dividers): in a row to the right of the box
        let added = |panel: &usize| new_ids.get(*panel).is_some_and(|n| !old_ids.contains(n));
        if (0..new_up.len()).any(|p| added(&p)) {
            let bb = crate::shapes::bbox_many(loops.iter().filter(|l| l.grp == Some(key)))
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            let gap = tool::gap(new_dog);
            // what a new plate keeps clear of: the scope's shapes as this plan leaves them
            let mut taken: Vec<place::Bb> = loops
                .iter()
                .filter(|l| {
                    !plan.members.iter().any(|m| match m {
                        Member::Replace(r) => r.id == l.id,
                        Member::Remove(id) => *id == l.id,
                        Member::Add(_) => false,
                    })
                })
                .chain(plan.members.iter().filter_map(|m| match m {
                    Member::Replace(l) | Member::Add(l) => Some(l),
                    Member::Remove(_) => None,
                }))
                .filter_map(crate::shapes::bbox)
                .collect();
            // and of the other sheets, where it would be cut from another board
            if crate::sheets::several(d) && ctx.scope == SetScope::Drawing {
                let on = crate::sheets::Places::new(d).of(bb);
                taken.extend(
                    (crate::sheets::all(d).iter().enumerate())
                        .filter(|(k, _)| Some(*k) != on)
                        .map(|(_, s)| s.rect()),
                );
            }
            let mut x = bb[2] + gap;
            for (panel, shapes) in new_up.iter().enumerate().filter(|(p, _)| added(p)) {
                let Some(up) = crate::shapes::bbox_many(shapes.iter()) else {
                    continue;
                };
                let up = [up[0], up[1] + bb[1], up[2], up[3] + bb[1]];
                x = place::clear_dx(&up, x, &taken, gap);
                let at = [up[0] + x, up[1], up[2] + x, up[3]];
                taken.push(at);
                stand.push((None, at));
                let mut ids = Vec::new();
                for l in shapes {
                    let mut l = l.clone();
                    crate::shapes::translate(&mut l, x, bb[1]);
                    l.id = handle();
                    if let Some(f) = first {
                        (l.lay, l.ops) = (f.lay, f.ops.clone());
                    }
                    l.grp = Some(key);
                    ids.push(l.id);
                    plan.members.push(Member::Add(l));
                }
                x = at[2] + gap - up[0];
                if let Some((outline, holes)) = ids.split_first() {
                    refs.push(PlateRef {
                        panel,
                        outline: *outline,
                        holes: holes.to_vec(),
                    });
                }
            }
        }
        if let Some(op) = rec.cut.and_then(|c| d.ops.iter().find(|o| o.id == c)) {
            // it follows while it is still the depth the box gave it: one set by hand stays
            let depth = t + CUT_BELOW;
            let as_made = (op.p.depth - (rec.t + CUT_BELOW)).abs() <= 1e-9;
            if as_made && (op.p.depth - depth).abs() > 1e-9 {
                let mut op = op.clone();
                op.p.depth = depth;
                plan.operations.push(op);
            }
        }
        let record = BoxRecord {
            settings: match params {
                Some(v) => v.saved(),
                None => rec.settings.clone(),
            },
            plates: refs,
            t,
            dia: new_dog.map(|(dia, _)| dia),
            follow: if params.is_some() {
                new_p.follow
            } else {
                rec.follow
            },
            ..rec.clone()
        };
        plan.group = Some(ShapeGroup {
            generated: Some(Generated::Box(record)),
            ..g.clone()
        });
        if detached > 0 {
            plan.notes.push(crate::i18n::tr_n(
                detached,
                "{n} plate of the box was changed by hand and was not made again.",
                "{n} plates of the box were changed by hand and were not made again.",
            ));
        }
        if place::came_to_overlap(&stand) {
            plan.notes.push(
                crate::i18n::tr(
                    "Plates of the box now lie over one another: move them apart before you cut.",
                )
                .to_string(),
            );
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod tests;

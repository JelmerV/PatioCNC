//! A command on a group changes no outline that it does not say it changes. The features of a definition are rounded where the
//! placement that counts for it is ([`Frame::Group`]). When another copy comes first, or the copy is turned, the settings make the
//! same outlines up to that rounding: they are up to date as they are ([`tolerance`]) and a refresh leaves them alone. [`settle`] is
//! the last look at a command that takes a group apart or copies its definition.
use std::borrow::Cow;
use std::collections::HashSet;

use super::scope::{view, Frame};
use super::{has_linked, members, owners, refresh_with, Feature, Memo};
use crate::i18n::n_;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::opkind::OpKind;

/// How far apart, in 1/1000 mm, the same plug can be when it is made and rounded at two places: the pocket, the plug and the way back
/// into the definition's coordinates are rounded once each.
const PLUG: i64 = 2;
/// And another result: where a tile is cut off at a small angle, or an offset turns a corner, the rounding of the source counts more.
const RESULT: i64 = 10;

/// How far the outlines of `f` may be from what its settings make now, in 1/1000 mm. Nothing on the drawing. In a group they may have
/// been made where another copy is, or was. A plug put on a sheet has one place. For a plug that came out of a
/// turned group [`super::up_to_date`] has another measure, wherever it is.
pub(super) fn tolerance(f: &Feature, d: &ProjectData, frame: &Frame) -> i64 {
    match frame {
        Frame::Drawing => 0,
        Frame::Group(_) if on_sheet(f, d) => 0,
        Frame::Group(_) if matches!(f, Feature::InlayPlug { .. }) => PLUG,
        Frame::Group(_) => RESULT,
    }
}

/// Whether `f` is a plug put on a sheet.
pub(super) fn on_sheet(f: &Feature, d: &ProjectData) -> bool {
    matches!(f, Feature::InlayPlug { plug, .. } if (d.ops.iter()).any(|o| o.id == *plug && o.p.sheet.is_some()))
}

/// Why a command that would change a linked inlay does nothing.
pub(crate) const INLAY: &str = n_("The plug of a linked inlay in this group, or in another copy of it, would be made again in another place or shape than it has now. Correct the inlay first.");
/// Why a command does nothing that would change something else.
const OTHER: &str =
    n_("It would change shapes that are cut now, and that could not be put down to one linked feature.");

/// Makes `w`, which a command made of `before`, a project whose next refresh changes no outline of a linked feature and that cuts the
/// same outlines: a feature that would be drawn again loses its link, and is returned by name. An error is the reason why that cannot
/// be: an inlay would change, or something not known here. `before` has the copies the command works on as they are cut afterwards.
/// `memo` is the document's, and `follow` what a command's edit goes through before it is refreshed.
pub(crate) fn settle(
    before: &ProjectData,
    w: &mut ProjectData,
    memo: &Memo,
    follow: impl Fn(&mut ProjectData),
) -> Result<Vec<String>, &'static str> {
    let mut lost = vec![];
    let mut now = w.clone();
    follow(&mut now);
    loop {
        let mut then = now.clone();
        refresh_with(&mut then, &mut memo.clone());
        let (redrawn, free) = redrawn(before, &now, &then);
        if redrawn.is_empty() {
            // nothing else than such a plug, and what follows it, comes out of the refresh otherwise
            let after = if free { &now } else { &then };
            return match cut_outlines(before) == cut_outlines(after) {
                true => Ok(lost),
                false => Err(OTHER),
            };
        }
        for (part, id) in redrawn {
            for (d, say) in [(&mut now, true), (&mut *w, false)] {
                let groups = match part.is_none() {
                    true => Some(&mut d.groups),
                    false => (d.parts.iter_mut().find(|p| p.id == part)).map(|p| &mut p.groups),
                };
                let Some(g) = groups.and_then(|all| all.iter_mut().find(|g| g.id == id)) else {
                    return Err(OTHER);
                };
                if matches!(g.linked, Some(Feature::InlayPlug { .. })) {
                    return Err(INLAY);
                }
                g.linked = None;
                if say {
                    lost.push(g.name.clone());
                }
            }
        }
    }
}

/// The group editor's drawing `sub` with the features that nobody touched there as the Part has them (`opened`, the session before its
/// document drew it). That document draws each feature where the Part is placed, and rounds it there, or cannot hold back one that is
/// refused in the Part: neither is an edit.
pub(crate) fn as_opened<'a>(opened: &ProjectData, sub: &'a ProjectData) -> Cow<'a, ProjectData> {
    if !has_linked(&opened.groups) {
        return Cow::Borrowed(sub);
    }
    let mut drawn = opened.clone();
    refresh_with(&mut drawn, &mut Memo::default());
    // the document can have given what it drew other ids
    let same = |a: &[LoopData], b: &[LoopData]| {
        let id = ObjectId::NONE;
        a.len() == b.len()
            && (a.iter().zip(b))
                .all(|(a, b)| LoopData { id, ..a.clone() } == LoopData { id, ..b.clone() })
    };
    let mut out = Cow::Borrowed(sub);
    for g in opened.groups.iter().filter(|g| g.linked.is_some()) {
        let of = |d: &ProjectData| -> Vec<LoopData> { members(d, g.id).cloned().collect() };
        let (was, made) = (of(opened), of(&drawn));
        // with the numbers its corners have when what it follows was drawn again
        let now = drawn.groups.iter().find(|now| now.id == g.id);
        if was == made || !now.is_some_and(|g| sub.groups.contains(g)) || !same(&of(sub), &made) {
            continue;
        }
        let ProjectData { loops, groups, .. } = out.to_mut();
        for (made, was) in made.iter().zip(&was) {
            crate::shapes::numbers::made_again(groups, made, was);
        }
        let at = loops.iter().position(|l| l.grp == Some(g.id));
        loops.retain(|l| l.grp != Some(g.id));
        let at = at.unwrap_or(loops.len()).min(loops.len());
        loops.splice(at..at, was);
    }
    out
}

/// The linked features of `now` whose outlines are others in `then`, the same project after a refresh, with the definition each is
/// in (none: the drawing). Only those that follow no other of them: the others may come right with these.
///
/// An inlay in a group does not count, nor what follows it, when its plug was not cut before or is not now, or its group was cut more
/// than once, for which there was no program: its plug goes to its place on its sheet, or beside its pocket, for the copy that counts now. The
/// second value says that there is one.
fn redrawn(
    before: &ProjectData,
    now: &ProjectData,
    then: &ProjectData,
) -> (Vec<(ObjectId, i64)>, bool) {
    let mut out = vec![];
    let mut any_free = false;
    let was = crate::nesting::placed_counts(before, |i| !i.skip);
    let cut = crate::parts::cut_parts(now);
    let mut look = |part: ObjectId, a: (&[LoopData], &[ShapeGroup]), b: &[LoopData]| {
        if !has_linked(a.1) {
            return;
        }
        let of = |loops: &[LoopData], g: i64| -> Vec<(ObjectId, Vec<i64>)> {
            (loops.iter().filter(|l| l.grp == Some(g)))
                .map(|l| (l.id, l.pts.clone()))
                .collect()
        };
        let mut changed: Vec<&ShapeGroup> = (a.1.iter())
            .filter(|g| g.linked.is_some() && of(a.0, g.id) != of(b, g.id))
            // a plug on the drawing that nothing cuts may follow its pocket, which is an ordinary one
            .filter(|g| {
                part.is_real()
                    || !matches!(g.linked, Some(Feature::InlayPlug { .. }))
                    || (a.0.iter().filter(|l| l.grp == Some(g.id)))
                        .any(|l| now.ops.iter().any(|o| now.op_cuts(o, l)))
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let d = view(now, a.0, a.1);
        let owners = owners(&d, &super::links(&d));
        let follows = |g: &ShapeGroup, ids: &HashSet<i64>| {
            let mut from = (g.linked.iter()).flat_map(|f| f.sources().collect::<Vec<_>>());
            from.any(|s| {
                owners
                    .get(&s)
                    .is_some_and(|o| *o != g.id && ids.contains(o))
            })
        };
        if part.is_real() && !(was.get(&part) == Some(&1) && cut.contains(&part)) {
            let mut free: HashSet<i64> = (changed.iter())
                .filter(|g| matches!(g.linked, Some(Feature::InlayPlug { .. })))
                .map(|g| g.id)
                .collect();
            any_free |= !free.is_empty();
            while let Some(g) =
                (changed.iter()).find(|g| !free.contains(&g.id) && follows(g, &free))
            {
                free.insert(g.id);
            }
            changed.retain(|g| !free.contains(&g.id));
        }
        let ids: HashSet<i64> = changed.iter().map(|g| g.id).collect();
        let (rest, roots): (Vec<_>, Vec<_>) = changed.into_iter().partition(|g| follows(g, &ids));
        let roots = if roots.is_empty() { rest } else { roots };
        out.extend(roots.into_iter().map(|g| (part, g.id)));
    };
    look(ObjectId::NONE, (&now.loops, &now.groups), &then.loops);
    for p in &now.parts {
        let other = then.parts.iter().find(|q| q.id == p.id);
        look(p.id, (&p.loops, &p.groups), other.map_or(&[], |q| &q.loops));
    }
    (out, any_free)
}

/// What `d` cuts: the outlines with their operations, sorted, as the copies of a broken one can come before its shapes in the cutting
/// order. An outline that only a plug operation cuts is listed from its lowest point: that operation works on the area inside, so
/// where it starts is all the same to it.
fn cut_outlines(d: &ProjectData) -> Vec<(Vec<i64>, Vec<usize>)> {
    let e = crate::expand::cutting(d);
    let mut out = vec![];
    for l in &e.loops {
        let ops: Vec<usize> = (0..e.ops.len())
            .filter(|&k| e.op_cuts(&e.ops[k], l))
            .collect();
        if ops.is_empty() {
            continue;
        }
        let mut pts = l.pts.clone();
        if l.closed() && ops.iter().all(|&k| e.ops[k].p.kind == OpKind::Plug) {
            let first = (0..pts.len() / 2).min_by_key(|&k| (pts[2 * k], pts[2 * k + 1], k));
            pts.rotate_left(2 * first.unwrap_or(0));
        }
        out.push((pts, ops));
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::Selection;
    use crate::shapes::{blank_project, new_rect, translate, LinkedOffset, OffsetSide};

    fn drawing() -> ProjectData {
        let mut d = blank_project().data;
        let l = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
        d.loops = vec![l.clone(), l];
        translate(&mut d.loops[1], 60.0, 0.0);
        crate::ids::normalize(&mut d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        crate::shapes::add_operation(&mut d, &all, OpKind::Online);
        assert!(d.loops.iter().all(|l| l.ops.len() == 1));
        d
    }

    /// [`tolerance`] in a group is that of the kind, and no more: a change of the source is not taken for rounding.
    #[test]
    fn a_result_in_a_group_is_up_to_date_up_to_its_rounding() {
        let offset = |d: &ProjectData| Feature::Offset {
            offset: LinkedOffset {
                source: d.loops[0].id,
                distance_mm: 2.0,
                side: OffsetSide::Outside,
            },
        };
        for (inlay, most) in [(true, 2), (false, 10)] {
            let mut d = drawing();
            let made = if inlay {
                let pocket: Selection = [d.loops[0].id].into_iter().collect();
                d.loops[0].ops.clear();
                let made = super::super::add_inlay(&mut d, &pocket, None).unwrap();
                let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
                crate::shapes::put_plug_on_sheet(
                    &mut d,
                    pocket,
                    plug,
                    &crate::sheets::PlugPlace::BesidePocket,
                )
                .unwrap();
                made
            } else {
                let f = offset(&d);
                let made = super::super::put(&mut d, None, f, None).unwrap();
                let op = d.ops[0].id;
                crate::shapes::assign_to_op(&mut d.loops, &made, Some(op));
                made
            };
            super::super::refresh(&mut d);
            let mut all = made.clone();
            all.insert(d.loops[0].id);
            crate::parts::make_part(&mut d, &all, "G").unwrap();
            super::super::refresh(&mut d);
            for (by, stays) in [(most, true), (most + 1, false)] {
                let mut d = d.clone();
                for l in (d.parts[0].loops.iter_mut()).filter(|l| made.contains(&l.id)) {
                    l.pts[0] += by;
                }
                let was = d.clone();
                assert_eq!(super::super::check_cutting(&d).is_ok(), stays, "{by}");
                super::super::refresh(&mut d);
                assert_eq!(d == was, stays, "{by}");
            }
        }
    }

    /// Naming, hiding, locking or cutting a source otherwise is no reason to make its results again; another outline is.
    #[test]
    fn only_the_geometry_of_a_source_counts() {
        let d = drawing();
        let f = Feature::Fillet {
            source: d.loops[0].id,
            radius_mm: 1.0,
            corners: None,
            point_count: None,
        };
        let was = super::super::inputs_hash(&d, &f);
        let mut e = d.clone();
        let l = &mut e.loops[0];
        (l.name, l.hide, l.lock) = ("Named".into(), true, true);
        l.ops.clear();
        assert!(e != d && super::super::inputs_hash(&e, &f) == was);
        e.loops[0].pts[0] += 1;
        assert_ne!(super::super::inputs_hash(&e, &f), was);
    }

    /// The last look at a command does not ask why an outline is another one.
    #[test]
    fn a_command_that_changes_what_is_cut_is_refused() {
        let before = drawing();
        let memo = Memo::default();
        assert_eq!(
            settle(&before, &mut before.clone(), &memo, |_| {}),
            Ok(vec![])
        );
        let mut w = before.clone();
        translate(&mut w.loops[1], 0.001, 0.0);
        assert_eq!(settle(&before, &mut w, &memo, |_| {}), Err(OTHER));
        // also when that comes after it
        let after = |w: &mut ProjectData| translate(&mut w.loops[0], 0.001, 0.0);
        assert_eq!(
            settle(&before, &mut before.clone(), &memo, after),
            Err(OTHER)
        );
    }

    /// A plug that may come out otherwise, as its group was cut twice, hides no other change.
    #[test]
    fn a_plug_that_does_not_count_hides_no_other_change() {
        let mut d = drawing();
        d.loops[0].ops.clear();
        let pocket: Selection = [d.loops[0].id].into_iter().collect();
        let mut all = super::super::add_inlay(&mut d, &pocket, None).unwrap();
        for l in d.loops.iter_mut().filter(|l| l.grp.is_some()) {
            translate(l, 1.0, 0.0);
        }
        all.extend(&pocket);
        let one = crate::parts::make_part(&mut d, &all, "G").unwrap();
        crate::parts::duplicate_instance(&mut d, one, 0.0, 90.0).unwrap();
        let settled = |w: &mut ProjectData| settle(&d, w, &Memo::default(), |_| {});
        assert_eq!(settled(&mut d.clone()), Ok(vec![]));
        let mut w = d.clone();
        translate(&mut w.loops[0], 0.001, 0.0);
        assert_eq!(settled(&mut w), Err(OTHER));
    }

    #[test]
    fn a_feature_that_the_refresh_would_change_is_unlinked_and_an_inlay_refused() {
        let mut d = drawing();
        let offset = LinkedOffset {
            source: d.loops[0].id,
            distance_mm: 2.0,
            side: OffsetSide::Outside,
        };
        let made = super::super::put(&mut d, None, Feature::Offset { offset }, None).unwrap();
        let op = d.ops[0].id;
        crate::shapes::assign_to_op(&mut d.loops, &made, Some(op));
        let g = d.groups[0].id;
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(g)) {
            translate(l, 0.001, 0.0);
        }
        let mut w = d.clone();
        let lost = settle(&d, &mut w, &Memo::default(), |_| {}).unwrap();
        assert_eq!(lost, [d.groups[0].name.clone()]);
        assert!(w.groups[0].linked.is_none() && w.loops == d.loops);

        let mut d = drawing();
        let pocket: Selection = [d.loops[0].id].into_iter().collect();
        d.loops[0].ops.clear();
        super::super::add_inlay(&mut d, &pocket, None).unwrap();
        let g = d.groups[0].id;
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(g)) {
            translate(l, 1.0, 0.0);
        }
        let same = settle(&d, &mut d.clone(), &Memo::default(), |_| {});
        assert_eq!(same, Err(INLAY));
    }
}

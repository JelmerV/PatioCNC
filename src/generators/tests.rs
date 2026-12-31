//! Registry, index and coordinator (Ext 5a): deterministic order, cycles, cancellation, no-op, bounds, all-or-nothing.
use std::sync::atomic::AtomicBool;

use super::testgen::{member, project, square, Fault, Square};
use super::*;

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn thicker(d: &mut ProjectData, t: f64) -> Touched {
    d.stock.t = t;
    Touched::of([Dependency::StockThickness])
}

/// Renames group `gid` so its square follows shape `src`.
fn follows(d: &mut ProjectData, gid: i64, src: ObjectId) {
    if let Some(g) = d.groups.iter_mut().find(|g| g.id == gid) {
        g.name = format!("sq:{}", src.get());
    }
}

fn key(gid: i64) -> InstanceKey {
    InstanceKey::drawing(GeneratorId("sq"), gid)
}

#[test]
fn the_registry_is_valid_and_a_bad_one_is_refused() {
    assert_eq!(check_registry(REGISTRY), Ok(()));
    let a = Square::new("sq", 1, Mode::Automatic);
    let b = Square::new("sq", 2, Mode::Automatic);
    let c = Square::new("other", 1, Mode::Automatic);
    assert_eq!(
        check_registry(&[&a, &b]),
        Err(RegistryError::DuplicateId(GeneratorId("sq")))
    );
    assert_eq!(
        check_registry(&[&a, &c]),
        Err(RegistryError::Order(GeneratorId("other")))
    );
    assert_eq!(
        check_registry(&[&c, &a]),
        Err(RegistryError::Order(GeneratorId("sq")))
    );
    assert_eq!(check_registry(&[&c, &b]), Ok(()));
}

#[test]
fn a_thickness_change_regenerates_every_set_that_reads_it_keeping_ids() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq"), (7, "unrelated")]);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let touched = thicker(&mut d, 12.0);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(r.ran, [key(5), key(6)]);
    assert_eq!(r.changed, r.ran);
    assert!(r.findings.is_empty());
    assert_eq!(
        d.loops.iter().map(|l| l.id).collect::<Vec<_>>(),
        ids,
        "same shapes, same ids, same order"
    );
    for gid in [5, 6] {
        let l = d.loops.iter().find(|l| l.grp == Some(gid)).unwrap();
        assert_eq!(l.pts, square([0.0, 0.0], 12.0).pts);
    }
    assert_eq!(
        d.loops.iter().find(|l| l.grp == Some(7)).unwrap().pts,
        square([0.0, 0.0], 1.0).pts
    );
}

#[test]
fn the_order_follows_dependencies_then_registry_order_then_key_and_is_deterministic() {
    let a = Square::new("sq", 1, Mode::Automatic);
    let b = Square::new("zz", 2, Mode::Automatic);
    // 9 reads 8's square, 8 reads 3's square: 3, 8, 9 whatever their keys say. 2 and 4 are free: of the sets ready to
    // run, the earlier generator in the registry goes first, then the lower key, so the "zz" set waits for every "sq" one
    let mut d = project(&[(9, "sq"), (8, "sq"), (3, "sq"), (4, "zz"), (2, "sq")]);
    let (m3, m8) = (member(&d, 3), member(&d, 8));
    follows(&mut d, 8, m3);
    follows(&mut d, 9, m8);
    let index = DependencyIndex::build(&[&a, &b], &d);
    let touched = Touched::of([Dependency::StockThickness]);
    let order = index.plan(&touched, &[]).unwrap();
    let zz = InstanceKey::drawing(GeneratorId("zz"), 4);
    assert_eq!(order, [key(2), key(3), key(8), key(9), zz]);
    // the same project with its lists in another order plans the same
    let mut shuffled = d.clone();
    shuffled.groups.reverse();
    shuffled.loops.reverse();
    let again = DependencyIndex::build(&[&a, &b], &shuffled)
        .plan(&touched, &[])
        .unwrap();
    assert_eq!(again, order);
    // only the shape 3 reads: 3 runs, then what reads it, then what reads that
    let only = index
        .plan(&Touched::of([Dependency::Shape(m3)]), &[])
        .unwrap();
    assert_eq!(only, [key(8), key(9)]);
    // two Parts holding a set of the same key: the Part with the lower id first, wherever the Parts stand in the list
    let mut d = project(&[(6, "sq")]);
    let six: crate::selection::Selection = d
        .loops
        .iter()
        .filter(|l| l.grp == Some(6))
        .map(|l| l.id)
        .collect();
    crate::parts::make_part(&mut d, &six, "six").unwrap();
    let mut twin = d.parts[0].clone();
    twin.id = crate::ids::fresh(&mut d);
    for l in &mut twin.loops {
        l.id = crate::ids::fresh(&mut d);
    }
    let (first, second) = (d.parts[0].id, twin.id);
    assert!(first < second);
    d.parts.push(twin);
    let in_part = |part| InstanceKey {
        generator: GeneratorId("sq"),
        scope: SetScope::Part(part),
        key: 6,
    };
    let order = DependencyIndex::build(&[&a, &b], &d)
        .plan(&touched, &[])
        .unwrap();
    assert_eq!(order, [in_part(first), in_part(second)]);
    d.parts.reverse();
    let again = DependencyIndex::build(&[&a, &b], &d)
        .plan(&touched, &[])
        .unwrap();
    assert_eq!(again, order, "the Parts in another order");
}

#[test]
fn a_chain_sees_what_the_earlier_sets_made() {
    let g = Square::new("sq", 1, Mode::Automatic);
    // 5 follows the source rectangle, 4 follows 5's square
    let mut d = project(&[(5, "sq:1"), (4, "sq")]);
    let m5 = member(&d, 5);
    follows(&mut d, 4, m5);
    let touched = thicker(&mut d, 3.0);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(r.ran, [key(5), key(4)]);
    let at = |d: &ProjectData, gid| {
        d.loops
            .iter()
            .find(|l| l.grp == Some(gid))
            .unwrap()
            .pts
            .clone()
    };
    assert_eq!(at(&d, 5), square([30.0, 40.0], 3.0).pts);
    assert_eq!(
        at(&d, 4),
        square([30.0, 40.0], 3.0).pts,
        "read 5's new square, not its old one"
    );
}

#[test]
fn a_cycle_is_refused_before_anything_runs() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq"), (7, "sq")]);
    let (m5, m6) = (member(&d, 5), member(&d, 6));
    follows(&mut d, 5, m6);
    follows(&mut d, 6, m5);
    let before = d.clone();
    let touched = thicker(&mut d, 3.0);
    let staged = d.clone();
    let e = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert_eq!(e, CoordError::Cycle(vec![key(5), key(6)]));
    assert_eq!(g.calls(), 0, "not even the free set 7 ran");
    assert_eq!(d, staged);
    assert!(e.to_string().contains("loop"), "{e}");
    // a set that reads its own shape is no cycle
    let mut own = before;
    let m7 = member(&own, 7);
    follows(&mut own, 7, m7);
    own.groups.retain(|g| g.id == 7);
    let touched = thicker(&mut own, 3.0);
    assert_eq!(
        follow(&[&g], &mut own, &touched, &[], &never(), Limits::default())
            .unwrap()
            .ran,
        [key(7)]
    );
}

#[test]
fn nothing_touched_runs_nothing_and_an_up_to_date_set_changes_nothing() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq")]);
    let before = d.clone();
    let r = follow(
        &[&g],
        &mut d,
        &Touched::default(),
        &[],
        &never(),
        Limits::default(),
    )
    .unwrap();
    assert_eq!((r, g.calls()), (Regenerated::default(), 0));
    // touched, but the set is already right for it (1 mm squares, 1 mm stock)
    let touched = thicker(&mut d, 1.0);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!((r.ran.len(), r.changed.len()), (1, 0));
    assert_eq!(d.loops, before.loops);
    // what the staged project does not watch is never compared: an index of stock readers ignores the drawing
    let index = DependencyIndex::build(&[&g], &d);
    let mut moved = d.clone();
    moved.loops[0].pts.moving()[0] += 1000;
    assert!(Touched::between(&d, &moved, &index).is_empty());
    let mut thick = d.clone();
    thick.stock.t = 9.0;
    assert_eq!(
        Touched::between(&d, &thick, &index),
        Touched::of([Dependency::StockThickness])
    );
}

#[test]
fn touched_shapes_groups_and_operations_are_found_by_id() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq:1")]);
    let index = DependencyIndex::build(&[&g], &d);
    let src = ObjectId::from_wire(1);
    let mut after = d.clone();
    after.loops[0].pts.moving()[0] += 1000;
    assert_eq!(
        Touched::between(&d, &after, &index),
        Touched::of([Dependency::Shape(src)])
    );
    // removed and added shapes count too
    let mut after = d.clone();
    after.loops.remove(0);
    let mut extra = square([5.0, 5.0], 2.0);
    extra.id = ObjectId::from_wire(77);
    after.loops.push(extra);
    assert_eq!(
        Touched::between(&d, &after, &index),
        Touched::of([
            Dependency::Shape(src),
            Dependency::Shape(ObjectId::from_wire(77))
        ])
    );
    d.stock.w += 1.0;
    let index = DependencyIndex::build(&[&g], &d);
    assert!(
        Touched::between(&project(&[(5, "sq:1")]), &d, &index).is_empty(),
        "stock size is not watched"
    );
}

#[test]
fn an_explicit_generator_runs_only_when_asked_and_its_readers_follow() {
    let manual = Square::new("sq", 1, Mode::Explicit);
    let auto = Square::new("zz", 2, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "zz")]);
    let m5 = member(&d, 5);
    if let Some(g) = d.groups.iter_mut().find(|g| g.id == 6) {
        g.name = format!("zz:{}", m5.get());
    }
    let reg: [&dyn DynGenerator; 2] = [&manual, &auto];
    let touched = thicker(&mut d, 4.0);
    let r = follow(&reg, &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    let zz = InstanceKey::drawing(GeneratorId("zz"), 6);
    assert_eq!(r.ran, [zz], "the explicit set waits to be asked");
    let r = follow(
        &reg,
        &mut d,
        &Touched::default(),
        &[key(5).into()],
        &never(),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(
        r.ran,
        [key(5), zz],
        "asked for, it runs, and what reads it follows"
    );
}

#[test]
fn bounds_refuse_the_whole_edit() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq")]);
    let touched = thicker(&mut d, 2.0);
    let staged = d.clone();
    let one = Limits {
        instances: 1,
        ..Limits::default()
    };
    let e = follow(&[&g], &mut d, &touched, &[], &never(), one).unwrap_err();
    assert_eq!((e, g.calls()), (CoordError::Bounds(Bound::Instances(1)), 0));
    let few = Limits {
        members: 1,
        ..Limits::default()
    };
    let e = follow(&[&g], &mut d, &touched, &[], &never(), few).unwrap_err();
    assert_eq!(e, CoordError::Bounds(Bound::Members(1)));
    assert_eq!(d, staged, "the first set's square was put back");
}

#[test]
fn cancellation_applies_nothing() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq")]);
    let touched = thicker(&mut d, 2.0);
    let staged = d.clone();
    let stop = AtomicBool::new(true);
    assert_eq!(
        follow(&[&g], &mut d, &touched, &[], &stop, Limits::default()),
        Err(CoordError::Cancelled)
    );
    assert_eq!((g.calls(), &d), (0, &staged));
    // cancelled inside the second set: the first set's applied plan is put back
    let c = Square::faulty("sq", 1, Fault::CancelSecond);
    assert_eq!(
        follow(&[&c], &mut d, &touched, &[], &never(), Limits::default()),
        Err(CoordError::Cancelled)
    );
    assert_eq!((c.calls(), &d), (2, &staged));
}

#[test]
fn a_failed_or_trespassing_generator_refuses_the_edit() {
    let mut d = project(&[(5, "sq"), (6, "sq")]);
    let touched = thicker(&mut d, 2.0);
    let staged = d.clone();
    let f = Square::faulty("sq", 1, Fault::Fail);
    let e = follow(&[&f], &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(
        matches!(e, CoordError::Failed { instance, .. } if instance == key(5)),
        "{e:?}"
    );
    assert_eq!(d, staged);
    let t = Square::faulty("sq", 1, Fault::Trespass);
    let e = follow(&[&t], &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(
        matches!(e, CoordError::Invalid { instance, .. } if instance == key(5)),
        "{e:?}"
    );
    assert_eq!(d, staged, "the source rectangle is not taken over");
}

#[test]
fn an_unfit_set_keeps_its_shapes_and_says_why_while_the_others_follow() {
    let g = Square::new("sq", 1, Mode::Automatic);
    // 6's source is gone: unfit; 5 follows
    let mut d = project(&[(5, "sq"), (6, "sq:999")]);
    let touched = thicker(&mut d, 2.0);
    let before6 = d.loops.iter().find(|l| l.grp == Some(6)).cloned();
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(r.changed, [key(5)]);
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].instance, key(6));
    assert_eq!(r.note().as_deref(), Some("the source is gone"));
    assert_eq!(d.loops.iter().find(|l| l.grp == Some(6)).cloned(), before6);
}

#[test]
fn added_members_get_fresh_ids_and_removed_ones_take_their_tabs() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq")]);
    // 5 loses its square (a fresh one is added), 6 gets a second one (it is removed, with the tab on it)
    let m5 = member(&d, 5);
    d.loops.retain(|l| l.id != m5);
    let mut extra = square([9.0, 9.0], 1.0);
    extra.grp = Some(6);
    d.loops.push(extra);
    crate::ids::normalize(&mut d);
    let extra = d.loops.last().map(|l| l.id).unwrap();
    let tool = d.tools[0].id.clone();
    let mut op = crate::shapes::default_op_params(&tool);
    op.tab_pts = Some(vec![crate::model::TabPt {
        s: extra,
        place: crate::model::Place::new(1, 0.5),
    }]);
    d.ops.push(crate::model::Operation {
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: op,
    });
    let used: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let touched = thicker(&mut d, 2.0);
    follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    let new5 = member(&d, 5);
    assert!(
        !new5.is_none() && !used.contains(&new5),
        "a fresh id: {new5:?}"
    );
    assert_eq!(d.loops.iter().filter(|l| l.grp == Some(6)).count(), 1);
    assert_eq!(d.ops[0].p.tab_pts.as_deref(), Some(&[][..]));
}

/// A generator whose sets are given, for index shapes a real generator should never report.
struct Given(GeneratorDescriptor, Vec<Instance>);

impl DynGenerator for Given {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &self.0
    }
    fn instances(&self, _: &ProjectData, scope: SetScope) -> Vec<Instance> {
        match scope {
            SetScope::Drawing => self.1.clone(),
            SetScope::Part(_) => Vec::new(),
        }
    }
    fn regenerate(
        &self,
        _: &GeneratorContext,
        _: i64,
        _: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        Ok(RegenPlan::default())
    }
}

#[test]
fn a_shape_two_sets_claim_orders_its_readers_once() {
    // sets 1 and 2 both list shape 7 as theirs; set 3 reads it. The reader waits for the one owner the index keeps and
    // is released once: counting it for both claimants took its wait count below zero
    let shared = ObjectId::from_wire(7);
    let set = |key, dependencies: Vec<Dependency>, members: Vec<ObjectId>| Instance {
        key,
        dependencies,
        members,
        ..Instance::default()
    };
    let g = Given(
        Square::new("sq", 1, Mode::Automatic).desc,
        vec![
            set(1, vec![Dependency::StockThickness], vec![shared]),
            set(2, vec![Dependency::StockThickness], vec![shared]),
            set(
                3,
                vec![Dependency::StockThickness, Dependency::Shape(shared)],
                vec![],
            ),
        ],
    );
    let d = project(&[]);
    let index = DependencyIndex::build(&[&g], &d);
    let order = index
        .plan(&Touched::of([Dependency::StockThickness]), &[])
        .unwrap();
    assert_eq!(order, [key(1), key(2), key(3)]);
}

#[test]
fn a_refused_edit_puts_back_added_and_removed_members_with_their_tabs() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let bad = Square::faulty("zz", 2, Fault::Fail);
    let mut d = project(&[(5, "sq"), (6, "sq"), (7, "zz")]);
    // 5 has no square (one is added), 6 has a second one with a tab (it is removed), then "zz" fails
    let m5 = member(&d, 5);
    d.loops.retain(|l| l.id != m5);
    let mut extra = square([9.0, 9.0], 1.0);
    extra.grp = Some(6);
    d.loops.insert(1, extra);
    crate::ids::normalize(&mut d);
    let extra = d.loops[1].id;
    let tool = d.tools[0].id.clone();
    let mut op = crate::shapes::default_op_params(&tool);
    op.tab_pts = Some(vec![crate::model::TabPt {
        s: extra,
        place: crate::model::Place::new(1, 0.5),
    }]);
    d.ops.push(crate::model::Operation {
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: op,
    });
    let touched = thicker(&mut d, 2.0);
    let staged = d.clone();
    let reg: [&dyn DynGenerator; 2] = [&g, &bad];
    let e = follow(&reg, &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(matches!(e, CoordError::Failed { .. }), "{e:?}");
    assert_eq!(g.calls(), 2, "both squares had been applied");
    assert_eq!(d, staged, "shapes, their order, the tab and the id counter");
}

mod contract;
mod owned;

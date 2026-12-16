//! The contract of Ext 5f: sets in Parts, what a plan may change besides its shapes, explicit settings and staleness.
use std::sync::atomic::AtomicBool;

use crate::generators::testgen::{project, square, Fault, Square, SIDE};
use crate::generators::*;
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::settings::{FieldContext, FieldValue};

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn thicker(d: &mut ProjectData, t: f64) -> Touched {
    d.stock.t = t;
    Touched::of([Dependency::StockThickness])
}

fn sq(scope: SetScope, gid: i64) -> InstanceKey {
    InstanceKey {
        generator: GeneratorId("sq"),
        scope,
        key: gid,
    }
}

/// The squares of group `gid` in `scope`.
fn squares(d: &ProjectData, scope: SetScope, gid: i64) -> Vec<LoopData> {
    scope
        .loops(d)
        .unwrap_or(&[])
        .iter()
        .filter(|l| l.grp == Some(gid))
        .cloned()
        .collect()
}

/// A project with square groups 5 and 6 (and `more`) in the drawing, and group 6 then made into a Part (placed once): a
/// Part-scoped set 6 and drawing set 5.
fn with_part_and(more: &[(i64, &str)]) -> (ProjectData, SetScope) {
    let mut groups = vec![(5, "sq"), (6, "sq")];
    groups.extend_from_slice(more);
    let mut d = project(&groups);
    let six: crate::selection::Selection = d
        .loops
        .iter()
        .filter(|l| l.grp == Some(6))
        .map(|l| l.id)
        .collect();
    crate::parts::make_part(&mut d, &six, "six").expect("a Part");
    let part = d.parts.last().map(|p| p.id).expect("a Part");
    (d, SetScope::Part(part))
}

fn with_part() -> (ProjectData, SetScope) {
    with_part_and(&[])
}

#[test]
fn a_set_in_a_part_follows_in_the_parts_own_shapes() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let (mut d, part) = with_part();
    assert_eq!(
        squares(&d, SetScope::Drawing, 6),
        [],
        "group 6 went into the Part"
    );
    assert_eq!(squares(&d, part, 6).len(), 1);
    let index = DependencyIndex::build(&[&g], &d);
    assert!(index.instance(&sq(part, 6)).is_some());
    assert!(index.instance(&sq(SetScope::Drawing, 6)).is_none());
    let ids_before: Vec<ObjectId> = squares(&d, part, 6).iter().map(|l| l.id).collect();
    let touched = thicker(&mut d, 3.0);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(r.changed, [sq(SetScope::Drawing, 5), sq(part, 6)]);
    let six = squares(&d, part, 6);
    assert_eq!(
        six.iter().map(|l| l.id).collect::<Vec<_>>(),
        ids_before,
        "same id"
    );
    let b = crate::shapes::bbox(&six[0]).unwrap();
    assert!((b[2] - b[0] - 3.0).abs() < 1e-9, "{b:?}");
    assert_eq!(
        squares(&d, SetScope::Drawing, 6),
        [],
        "nothing added to the drawing"
    );
}

#[test]
fn the_same_key_in_the_drawing_and_a_part_are_two_sets() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let (mut d, part) = with_part();
    // a drawing group with the Part's group id
    d.groups.push(ShapeGroup {
        id: 6,
        name: "sq".into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    });
    let mut l = square([50.0, 50.0], 1.0);
    l.grp = Some(6);
    d.loops.push(l);
    crate::ids::normalize(&mut d);
    let touched = thicker(&mut d, 2.0);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(
        r.ran,
        [
            sq(SetScope::Drawing, 5),
            sq(SetScope::Drawing, 6),
            sq(part, 6)
        ]
    );
    assert_eq!(squares(&d, SetScope::Drawing, 6).len(), 1);
    assert_eq!(squares(&d, part, 6).len(), 1);
}

#[test]
fn a_refused_edit_puts_the_part_back_too() {
    let (mut d, part) = with_part_and(&[(7, "bad")]);
    let touched = thicker(&mut d, 3.0);
    let staged = d.clone();
    // the Part's set runs, then the second generator fails: nothing stays
    let ok = Square::new("sq", 1, Mode::Automatic);
    let bad = Square::faulty("bad", 2, Fault::Fail);
    let reg: [&dyn DynGenerator; 2] = [&ok, &bad];
    let e = follow(&reg, &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(matches!(e, CoordError::Failed { .. }), "{e:?}");
    assert_eq!(d, staged);
    assert_eq!(squares(&d, part, 6), squares(&staged, part, 6));
}

#[test]
fn a_plan_changes_no_operation_group_or_relief_it_does_not_own() {
    let mut d = project(&[(5, "sq")]);
    let tool = d.tools[0].id.clone();
    d.ops.push(crate::model::Operation {
        id: crate::ids::OperationId::from_wire(1).unwrap(),
        name: "mine".into(),
        p: crate::shapes::default_op_params(&tool),
    });
    let touched = thicker(&mut d, 2.0);
    let staged = d.clone();
    let op = Square::faulty("sq", 1, Fault::TakeOperation);
    let e = follow(&[&op], &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(
        matches!(e, CoordError::NotOwned { what: Owned::Operation(id), .. } if id.get() == 1),
        "{e:?}"
    );
    assert_eq!(d, staged);
    let relief = Square::faulty("sq", 1, Fault::TakeRelief);
    let e = follow(
        &[&relief],
        &mut d,
        &touched,
        &[],
        &never(),
        Limits::default(),
    )
    .unwrap_err();
    assert!(
        matches!(
            e,
            CoordError::NotOwned {
                what: Owned::Relief,
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(d, staged);
    assert!(!e.to_string().is_empty());
}

fn side(v: f64) -> Values {
    let mut p = Values::defaults(&SIDE);
    p.set("side", FieldValue::Length(v), &FieldContext::default())
        .unwrap();
    p
}

#[test]
fn explicit_settings_are_used_saved_with_the_set_and_kept() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq"), (6, "sq")]);
    let key = sq(SetScope::Drawing, 5);
    let ask = [Request {
        key,
        params: Some(side(7.0)),
    }];
    let r = follow(
        &[&g],
        &mut d,
        &Touched::default(),
        &ask,
        &never(),
        Limits::default(),
    )
    .unwrap();
    assert_eq!(r.changed, [key]);
    let b = crate::shapes::bbox(&squares(&d, SetScope::Drawing, 5)[0]).unwrap();
    assert!((b[2] - b[0] - 7.0).abs() < 1e-9, "{b:?}");
    assert_eq!(
        d.groups[0].name, "sq@7",
        "the settings are saved in the set's own group"
    );
    // the saved side stays when the thickness changes; the other set follows the thickness
    let touched = thicker(&mut d, 2.0);
    follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    let b = crate::shapes::bbox(&squares(&d, SetScope::Drawing, 5)[0]).unwrap();
    assert!((b[2] - b[0] - 7.0).abs() < 1e-9, "{b:?}");
    let b = crate::shapes::bbox(&squares(&d, SetScope::Drawing, 6)[0]).unwrap();
    assert!((b[2] - b[0] - 2.0).abs() < 1e-9, "{b:?}");
}

#[test]
fn settings_that_do_not_fit_the_form_are_refused_before_anything_runs() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq")]);
    let staged = d.clone();
    static OTHER: [crate::settings::FieldSpec; 0] = [];
    let ask = [Request {
        key: sq(SetScope::Drawing, 5),
        params: Some(Values::defaults(&OTHER)),
    }];
    let e = follow(
        &[&g],
        &mut d,
        &Touched::default(),
        &ask,
        &never(),
        Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(e, CoordError::Params { .. }), "{e:?}");
    assert_eq!((g.calls(), &d), (0, &staged));
    // a generator without a form takes no settings
    let f: &dyn DynGenerator = &fingers::FINGERS;
    let ask = [Request {
        key: InstanceKey::drawing(GeneratorId("fingers"), 1),
        params: Some(side(3.0)),
    }];
    let mut d = crate::shapes::blank_project().data;
    let (ls, _) = crate::joints::make_fingers(
        [0.0, 0.0, 50.0, 30.0],
        &crate::model::FingerSpec {
            id: 1,
            edges: [1, 0, 0, 0],
            width: 10.0,
            clearance: 0.0,
            depth: d.stock.t,
            dog: None,
            undercut: None,
        },
        None,
    )
    .unwrap();
    d.loops = ls;
    crate::ids::normalize(&mut d);
    let e = follow(
        &[f],
        &mut d,
        &Touched::default(),
        &ask,
        &never(),
        Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(e, CoordError::Params { .. }), "{e:?}");
}

#[test]
fn stale_sets_are_found_without_regenerating() {
    let g = Square::new("sq", 1, Mode::Explicit);
    let (mut d, part) = with_part();
    d.stock.t = 1.0;
    assert_eq!(stale_sets(&[&g], &d), []);
    d.stock.t = 4.0;
    let stale = stale_sets(&[&g], &d);
    assert_eq!(
        stale.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        [sq(SetScope::Drawing, 5), sq(part, 6)]
    );
    assert_eq!(stale[0].1, "not 4 mm wide");
    assert_eq!(g.calls(), 0, "no generator ran");
    assert_eq!(stale_sets(REGISTRY, &d), [], "finger sets never say");
}

#[test]
fn a_generator_reads_fonts_through_its_context() {
    struct OneFont;
    impl Assets for OneFont {
        fn font(&self, label: &str) -> Option<FontData> {
            (label == "Only").then_some(FontData::Line("futural"))
        }
    }
    let d = project(&[]);
    let cancel = never();
    let ctx = GeneratorContext::scoped(&d, SetScope::Drawing, &OneFont, &cancel);
    assert_eq!(ctx.assets().font("Only"), Some(FontData::Line("futural")));
    assert_eq!(ctx.assets().font("Other"), None);
    assert_eq!(ctx.loops().len(), d.loops.len());
}

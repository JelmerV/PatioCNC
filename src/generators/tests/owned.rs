//! What a set owns besides its shapes (an operation, its group, the relief): a plan's changes to them are applied, and put
//! back with everything else when a later set refuses the edit. And the checks on an explicit request's settings.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::generators::testgen::{project, square, Fault, Square};
use crate::generators::*;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartTabPt, ProjectData, Relief, ShapeGroup};
use crate::settings::{DefaultValue, FieldContext, FieldKind, FieldSpec, FieldValue, Values, When};

fn never() -> AtomicBool {
    AtomicBool::new(false)
}

fn op_id() -> OperationId {
    OperationId::from_wire(1).unwrap()
}

fn relief(zmax: f64) -> Relief {
    Relief {
        name: "made".into(),
        nx: 1,
        ny: 1,
        res: 1.0,
        zmax,
        hm: "AAA=".into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    }
}

/// Keeps, per shape group named `own…`, one square as wide as the stock is thick (further members are removed) and writes
/// the thickness into its group's name. A drawing set also owns operation 1, which it names after the thickness, and the
/// project's relief, which it makes that high.
struct Owner {
    desc: GeneratorDescriptor,
    /// A drawing set's plan also replaces the first shape of the first Part: not its member.
    reach_into_part: bool,
    calls: AtomicUsize,
}

impl Owner {
    fn new(reach_into_part: bool) -> Self {
        Self {
            desc: GeneratorDescriptor {
                id: GeneratorId("own"),
                name: "Box",
                order: 1,
                mode: Mode::Automatic,
            },
            reach_into_part,
            calls: AtomicUsize::new(0),
        }
    }
}

impl DynGenerator for Owner {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &self.desc
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let (Some(groups), Some(loops)) = (scope.groups(d), scope.loops(d)) else {
            return Vec::new();
        };
        let drawing = scope == SetScope::Drawing;
        groups
            .iter()
            .filter(|g| g.name.starts_with("own"))
            .map(|g| Instance {
                key: g.id,
                dependencies: vec![Dependency::StockThickness],
                members: loops
                    .iter()
                    .filter(|l| l.grp == Some(g.id))
                    .map(|l| l.id)
                    .collect(),
                owned_ops: if drawing { vec![op_id()] } else { vec![] },
                group: Some(g.id),
                owns_relief: drawing,
            })
            .collect()
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        _: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let t = ctx.data.stock.t;
        let mut plan = RegenPlan::default();
        let Some(g) = ctx.groups().iter().find(|g| g.id == key) else {
            return Ok(plan);
        };
        plan.group = Some(ShapeGroup {
            name: format!("own@{t}"),
            ..g.clone()
        });
        let members: Vec<&LoopData> = ctx.loops().iter().filter(|l| l.grp == Some(key)).collect();
        if let Some((first, rest)) = members.split_first() {
            let mut want = square([0.0, 0.0], t);
            (want.id, want.grp) = (first.id, Some(key));
            plan.members.push(Member::Replace(want));
            plan.members
                .extend(rest.iter().map(|l| Member::Remove(l.id)));
        }
        if ctx.scope == SetScope::Drawing {
            if let Some(o) = ctx.data.ops.iter().find(|o| o.id == op_id()) {
                plan.operations.push(Operation {
                    name: format!("t{t}"),
                    ..o.clone()
                });
            }
            plan.relief = Some(relief(t));
            if self.reach_into_part {
                if let Some(l) = ctx.data.parts.first().and_then(|p| p.loops.first()) {
                    let mut l = l.clone();
                    l.pts = Default::default();
                    plan.members.push(Member::Replace(l));
                }
            }
        }
        Ok(plan)
    }
}

/// Drawing set 5 with operation 1 and a relief; set 6 in a Part, with a second square that carries a Part tab; and a group
/// 7 for a generator `bad`.
fn owned_project() -> (ProjectData, InstanceKey, InstanceKey) {
    let mut d = project(&[(5, "own"), (6, "own"), (7, "bad")]);
    let mut extra = square([9.0, 9.0], 1.0);
    extra.grp = Some(6);
    d.loops.push(extra);
    crate::ids::normalize(&mut d);
    let six: crate::selection::Selection = d
        .loops
        .iter()
        .filter(|l| l.grp == Some(6))
        .map(|l| l.id)
        .collect();
    crate::parts::make_part(&mut d, &six, "six").unwrap();
    let tool = d.tools[0].id.clone();
    d.ops.push(Operation {
        id: op_id(),
        name: "cut".into(),
        p: crate::shapes::default_op_params(&tool),
    });
    d.relief = Some(relief(0.5));
    let part = &mut d.parts[0];
    assert_eq!(part.loops.len(), 2);
    part.tabs.push(PartTabPt {
        op: op_id(),
        s: part.loops[1].id,
        place: crate::model::Place::new(1, 0.5),
    });
    let key = |scope| InstanceKey {
        generator: GeneratorId("own"),
        scope,
        key: if scope == SetScope::Drawing { 5 } else { 6 },
    };
    let part = SetScope::Part(part.id);
    (d, key(SetScope::Drawing), key(part))
}

#[test]
fn a_plan_changes_the_operation_group_and_relief_its_set_owns() {
    let g = Owner::new(false);
    let (mut d, drawing, part) = owned_project();
    d.stock.t = 3.0;
    let touched = Touched::of([Dependency::StockThickness]);
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!(r.changed, [drawing, part]);
    assert_eq!(d.ops[0].name, "t3");
    assert_eq!(d.relief, Some(relief(3.0)));
    let group = |scope: SetScope, id: i64| {
        let g = scope.groups(&d).unwrap().iter().find(|g| g.id == id);
        g.map(|g| g.name.clone())
    };
    assert_eq!(group(SetScope::Drawing, 5).as_deref(), Some("own@3"));
    assert_eq!(group(part.scope, 6).as_deref(), Some("own@3"));
    // the Part's second square went, with the Part tab on it
    assert_eq!(d.parts[0].loops.len(), 1);
    assert_eq!(d.parts[0].tabs, []);
    // the same again changes nothing
    let r = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap();
    assert_eq!((r.ran.len(), r.changed.len()), (2, 0));
}

#[test]
fn a_refused_edit_puts_back_an_owned_operation_group_relief_and_a_parts_tabs() {
    let g = Owner::new(false);
    let bad = Square::faulty("bad", 2, Fault::Fail);
    let reg: [&dyn DynGenerator; 2] = [&g, &bad];
    let (mut d, ..) = owned_project();
    d.stock.t = 3.0;
    let staged = d.clone();
    let touched = Touched::of([Dependency::StockThickness]);
    let e = follow(&reg, &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert!(matches!(e, CoordError::Failed { .. }), "{e:?}");
    assert_eq!(
        g.calls.load(Ordering::SeqCst),
        2,
        "both owning sets had been applied"
    );
    assert_eq!(d.ops, staged.ops);
    assert_eq!(d.relief, staged.relief);
    assert_eq!(d.parts[0].tabs.len(), 1, "the Part tab is back");
    assert_eq!(d, staged);
}

#[test]
fn a_drawing_set_cannot_change_a_parts_shape() {
    let g = Owner::new(true);
    let (mut d, drawing, _) = owned_project();
    d.stock.t = 3.0;
    let staged = d.clone();
    let target = d.parts[0].loops[0].id;
    let touched = Touched::of([Dependency::StockThickness]);
    let e = follow(&[&g], &mut d, &touched, &[], &never(), Limits::default()).unwrap_err();
    assert_eq!(
        e,
        CoordError::Invalid {
            instance: drawing,
            id: target
        }
    );
    assert_eq!(d, staged);
}

#[test]
fn a_refusal_names_what_was_not_the_sets_own() {
    let instance = InstanceKey::drawing(GeneratorId("boxes"), 1);
    let say = |what| CoordError::NotOwned { instance, what }.to_string();
    let shape = CoordError::Invalid {
        instance,
        id: ObjectId::from_wire(1),
    }
    .to_string();
    let all = [
        say(Owned::Operation(op_id())),
        say(Owned::Group(1)),
        say(Owned::Relief),
        shape,
    ];
    for (i, a) in all.iter().enumerate() {
        assert!(!a.is_empty());
        assert!(all[..i].iter().all(|b| a != b), "{a}");
    }
    assert!(all[0].contains("operation") && all[1].contains("group") && all[2].contains("relief"));
    assert!(all[..3]
        .iter()
        .all(|m| !m.contains("shape it did not make")));
}

/// The form of a [`Square`] in everything but its limits.
static WIDE: [FieldSpec; 1] = [FieldSpec {
    key: "side",
    label: "Side",
    tip: None,
    kind: FieldKind::Length {
        min: 0.1,
        max: 1_000_000.0,
        speed: 0.1,
        decimals: 2,
    },
    default: DefaultValue::Length(1.0),
    when: When::Always,
}];

fn wide(v: f64) -> Values {
    let mut p = Values::defaults(&WIDE);
    p.set("side", FieldValue::Length(v), &FieldContext::default())
        .unwrap();
    p
}

fn ask(
    d: &mut ProjectData,
    g: &Square,
    key: i64,
    params: Option<Values>,
) -> Result<Regenerated, CoordError> {
    let request = [Request {
        key: InstanceKey::drawing(GeneratorId("sq"), key),
        params,
    }];
    follow(
        &[g],
        d,
        &Touched::default(),
        &request,
        &never(),
        Limits::default(),
    )
}

#[test]
fn settings_are_checked_by_the_generators_own_limits() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq")]);
    let staged = d.clone();
    // a form with the same fields and wider limits: its value is still held to the generator's 1000 mm
    let e = ask(&mut d, &g, 5, Some(wide(5000.0))).unwrap_err();
    assert!(matches!(e, CoordError::Params { .. }), "{e:?}");
    assert_eq!((g.calls(), &d), (0, &staged));
    // a value the generator's form takes is used, whichever declaration it came with
    let r = ask(&mut d, &g, 5, Some(wide(7.0))).unwrap();
    assert_eq!(r.changed.len(), 1);
    assert_eq!(d.groups[0].name, "sq@7");
}

#[test]
fn settings_for_a_set_that_is_gone_are_refused_and_a_bare_request_runs_nothing() {
    let g = Square::new("sq", 1, Mode::Automatic);
    let mut d = project(&[(5, "sq")]);
    let staged = d.clone();
    let e = ask(&mut d, &g, 99, Some(wide(7.0))).unwrap_err();
    assert!(
        matches!(&e, CoordError::Params { instance, .. } if instance.key == 99),
        "{e:?}"
    );
    assert!(!e.to_string().is_empty());
    assert_eq!(ask(&mut d, &g, 99, None), Ok(Regenerated::default()));
    assert_eq!((g.calls(), &d), (0, &staged));
    // the same in a project without any set, and through an edit
    let mut none = project(&[]);
    let before = none.clone();
    assert!(ask(&mut none, &g, 5, Some(wide(7.0))).is_err());
    assert_eq!(ask(&mut none, &g, 5, None), Ok(Regenerated::default()));
    let request = |params| {
        [Request {
            key: InstanceKey::drawing(GeneratorId("sq"), 5),
            params,
        }]
    };
    let cancel = never();
    let lim = Limits::default();
    let e = follow_edit(
        &[&g],
        &before,
        &mut none,
        &request(Some(wide(7.0))),
        &cancel,
        lim,
    );
    assert!(matches!(e, Err(CoordError::Params { .. })), "{e:?}");
    let ok = follow_edit(&[&g], &before, &mut none, &request(None), &cancel, lim);
    assert_eq!(ok, Ok(Regenerated::default()));
    assert_eq!(none, before);
}

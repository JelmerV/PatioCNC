//! The project panel's intents (Ext 2b-1): each typed batch gives the same project, `Changed`, note, step and label as
//! the project helper that decides it, run on a working copy with the reference repairs, as the panel's cards ran it
//! before; and the selection bar and the Part start drag, which left the working copy in the same step, do too.

use super::*;
use crate::commands::panel::{apply, Intent, Note};
use crate::ids::LayerId;
use crate::model::{Clamp, Layer, Relief, ShapeGroup};
use crate::multiop::{Edit, Field};
use crate::shapes::Membership;

fn op2() -> OperationId {
    OperationId::from_wire(2).expect("non-zero")
}
fn layer2() -> LayerId {
    LayerId::from_wire(1)
}

/// The fixture with what the Design cards show besides: a second operation (linked to a preset), a second layer, the
/// imported drawing 7 (circle 2), the empty drawing 8, a clamp, a backdrop and a 3D model.
fn panel_doc() -> Document {
    static FILE: std::sync::OnceLock<crate::model::ProjectFile> = std::sync::OnceLock::new();
    Document::new(FILE.get_or_init(panel_file).clone(), String::new())
}

fn panel_file() -> crate::model::ProjectFile {
    let mut f = file();
    let d = &mut f.data;
    let mut second = d.ops[0].clone();
    second.id = op2();
    second.p.tab_pts = None;
    second.p.preset = Some("Finish".into());
    d.ops.push(second);
    d.oid = 2;
    d.add_layer("Layer 2");
    for (id, name) in [(7, "logo.svg"), (8, "gone.dxf")] {
        d.groups.push(ShapeGroup {
            id,
            name: name.into(),
            locked: false,
            linked: None,
            generated: None,
            text: None,
        });
    }
    d.loops[1].grp = Some(7);
    d.clamps.push(Clamp {
        x: -30.0,
        y: 10.0,
        w: 30.0,
        h: 30.0,
        height: 20.0,
    });
    d.backdrop = Some(crate::backdrop::Backdrop {
        name: "photo.png".into(),
        x: 0.0,
        y: 0.0,
        w: 100.0,
        aspect: 0.5,
        opacity: 0.4,
        visible: true,
        locked: false,
        img: "AAAA".into(),
    });
    d.relief = Some(Relief {
        name: "model.stl".into(),
        nx: 2,
        ny: 2,
        res: 1.0,
        zmax: 5.0,
        hm: "AAAAAAAAAAA=".into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    f
}

/// The intent through its typed batch against its helper on a working copy: everything the person sees is the same.
fn matches_helper(intent: Intent) {
    matches_helper_on(panel_doc, intent);
}

fn matches_helper_on(make: fn() -> Document, intent: Intent) {
    let (mut a, mut b) = (make(), make());
    let before = a.data().clone();
    assert!(
        intent.changes(a.data()).is_some(),
        "{intent:?} has a typed batch"
    );
    let ra = run_continuous(&mut a, None, |d| intent.apply_to(d)).unwrap();
    let rb = apply(&mut b, &intent).unwrap();
    a.end_continuous();
    b.end_continuous();
    assert_eq!(ra.changed, rb.changed, "Changed of {intent:?}");
    assert_eq!(ra.value, rb.value, "note of {intent:?}");
    assert_ne!(*a.data(), before, "{intent:?} changes the project");
    assert_eq!(a.data(), b.data(), "data after {intent:?}");
    assert_eq!(a.history().undo_len(), b.history().undo_len());
    if ra.changed.any() {
        assert_eq!(b.history().undo_len(), 1, "{intent:?} is one step");
        assert_eq!(
            a.history().undo_label(0),
            b.history().undo_label(0),
            "label of {intent:?}"
        );
        assert_eq!(a.undo(Scope::All), b.undo(Scope::All));
        assert_eq!(a.data(), b.data(), "after undoing {intent:?}");
        assert_eq!(b.redo(Scope::All), a.redo(Scope::All));
        assert_eq!(a.data(), b.data(), "after redoing {intent:?}");
    }
}

#[test]
fn every_typed_intent_matches_its_project_helper() {
    let d = panel_doc();
    let d = d.data();
    let mut stock = d.stock.clone();
    stock.w += 25.0;
    stock.cut = "mdf".into();
    let mut clamps = d.clamps.clone();
    clamps[0].x = 5.0;
    clamps.push(clamps[0].clone());
    // the card's settings, with what an edit repairs: a manual tab on a shape the operation does not cut, and a layer
    // that is not there
    let mut op = d.ops[0].clone();
    op.p.depth += 1.5;
    op.name = "Outline".into();
    op.p.tab_pts.as_mut().unwrap().push(TabPt {
        s: ObjectId::from_wire(2),
        u: 0.25,
        v: 0.0,
    });
    op.p.layers = vec![layer2(), LayerId::from_wire(9)];
    let mut backdrop = d.backdrop.clone().unwrap();
    backdrop.opacity = 0.8;
    backdrop.locked = true;
    let mut relief = d.relief.clone().unwrap();
    relief.scale = 2.0;
    relief.x = 12.0;
    let first = d.all_layers().remove(0);
    let second = d.layers.iter().find(|l| l.id == layer2()).unwrap().clone();
    for intent in [
        Intent::Stock(stock),
        Intent::Clamps(clamps),
        Intent::Clamps(vec![]),
        Intent::AddOperation(sel(&[2]), OpKind::Pocket),
        Intent::AddOperation(sel(&[1, 12]), OpKind::Outside),
        Intent::Operation(Box::new(op)),
        Intent::Operations(vec![op1(), op2()], Edit::Depth(3.25)),
        Intent::Operations(vec![op2()], Edit::Flag(Field::Tabs, true)),
        Intent::Operations(vec![op1(), op2()], Edit::Conventional(true)),
        Intent::ActivateOperation(op2()),
        Intent::UnlinkPreset(op2()),
        Intent::Layer(Layer {
            name: "Outlines".into(),
            ..first
        }),
        Intent::Layer(Layer {
            hidden: true,
            color: "#ff8800".into(),
            ..second
        }),
        Intent::ActivateLayer(layer2()),
        Intent::LockGroup(7, true),
        Intent::FitGroup(7, [75.0, 35.0, 85.0, 45.0], [10.0, 10.0, 40.0, 25.0]),
        Intent::Backdrop(backdrop),
        Intent::Relief(relief),
    ] {
        matches_helper(intent);
    }
    // the first layer of a project that never stored one: setting something about it stores it
    let first = doc().data().all_layers().remove(0);
    assert!(doc().data().layers.is_empty());
    matches_helper_on(
        doc,
        Intent::Layer(Layer {
            locked: true,
            ..first
        }),
    );
}

#[test]
fn asking_for_what_is_there_makes_no_step_and_opens_no_gesture() {
    let mut doc = panel_doc();
    let d = doc.data().clone();
    for intent in [
        Intent::Stock(d.stock.clone()),
        Intent::Clamps(d.clamps.clone()),
        Intent::Operation(Box::new(d.ops[1].clone())),
        Intent::Operations(vec![op1(), op2()], Edit::Tool(d.ops[0].p.tool.clone())),
        Intent::Operations(vec![op1()], Edit::Flag(Field::Ramp, d.ops[0].p.ramp)),
        Intent::ActivateOperation(d.act.unwrap()),
        Intent::ActivateOperation(OperationId::from_wire(99).unwrap()),
        Intent::Layer(d.all_layers().remove(0)),
        Intent::Layer(d.layers.last().unwrap().clone()),
        Intent::ActivateLayer(d.active_layer),
        Intent::ActivateLayer(LayerId::from_wire(9)),
        Intent::LockGroup(7, false),
        Intent::FitGroup(7, [75.0, 35.0, 85.0, 45.0], [75.0, 35.0, 85.0, 45.0]),
        Intent::Backdrop(d.backdrop.clone().unwrap()),
        Intent::Relief(d.relief.clone().unwrap()),
        Intent::ShiftOperation(op1(), -1),
        Intent::ReorderOperation(op1(), 0),
        Intent::UseShapes(sel(&[1]), op1(), Membership::Add),
        Intent::Hidden(vec![ObjectId::from_wire(2)], false),
        Intent::RenamePart(ObjectId::from_wire(10), " ".into()),
    ] {
        assert_eq!(
            intent.changes(&d).map(|(c, _)| c.len()).unwrap_or(0),
            0,
            "{intent:?}"
        );
        let o = apply(&mut doc, &intent).unwrap();
        assert!(!o.changed.any(), "{intent:?}");
        assert!(!doc.in_continuous(), "{intent:?} opened a gesture");
    }
    assert_eq!(*doc.data(), d);
    assert_eq!(doc.history().undo_len(), 0);
    assert!(!doc.dirty());
}

#[test]
fn a_typed_value_is_one_step_and_a_button_is_a_step_of_its_own() {
    let mut doc = panel_doc();
    let before = doc.data().clone();
    let mut stock = before.stock.clone();
    for w in [310.0, 320.0, 330.0] {
        stock.w = w;
        apply(&mut doc, &Intent::Stock(stock.clone())).unwrap();
    }
    apply(&mut doc, &Intent::RemoveOperation(op2())).unwrap();
    apply(
        &mut doc,
        &Intent::Operations(vec![op1()], Edit::PassDepth(0.75)),
    )
    .unwrap();
    assert!(doc.in_continuous());
    doc.end_continuous();
    // the three frames of the width, the click on Remove (which closed them), and the depth typed after it
    assert_eq!(doc.history().undo_len(), 3);
    assert_eq!(doc.data().stock.w, 330.0);
    assert_eq!(doc.data().ops.len(), 1);
    assert_eq!(doc.data().ops[0].p.pass_depth, Some(0.75));
    // undo takes them back one at a time: the depth, then the removal alone (the width typed before it stays)
    assert!(doc.undo(Scope::All).is_some_and(Changed::any));
    assert_eq!(doc.data().ops.len(), 1);
    assert_eq!(doc.data().ops[0].p.pass_depth, before.ops[0].p.pass_depth);
    assert!(doc.undo(Scope::All).is_some_and(Changed::any));
    assert_eq!((doc.data().ops.len(), doc.data().stock.w), (2, 330.0));
    assert!(doc.undo(Scope::All).is_some_and(Changed::any));
    assert_eq!(*doc.data(), before);
}

#[test]
fn a_new_thickness_goes_through_the_refit_and_a_structural_intent_through_its_helper() {
    let mut doc = panel_doc();
    let mut stock = doc.data().stock.clone();
    stock.t += 2.0;
    let thicker = Intent::Stock(stock.clone());
    assert!(
        thicker.changes(doc.data()).is_none(),
        "the finger refit decides"
    );
    let o = apply(&mut doc, &thicker).unwrap();
    assert!(o.changed.rest && o.value.is_none());
    assert_eq!(doc.data().stock, stock);

    // removing an operation takes its links and tabs with it; the other operation becomes the current one
    apply(&mut doc, &Intent::RemoveOperation(op1())).unwrap();
    let d = doc.data();
    assert!(d.loops[0].ops.is_empty());
    assert_eq!(d.act, Some(op2()));

    // one place down is past the end: nothing; one place up of a list of one too
    let order: Vec<_> = d.ops.iter().map(|o| o.id).collect();
    for by in [1, -1] {
        assert!(!apply(&mut doc, &Intent::ShiftOperation(op2(), by))
            .unwrap()
            .changed
            .any());
    }
    assert_eq!(
        doc.data().ops.iter().map(|o| o.id).collect::<Vec<_>>(),
        order
    );

    // a new layer is named by its number and takes the new shapes
    apply(&mut doc, &Intent::AddLayer).unwrap();
    let d = doc.data();
    let new = d.layers.last().unwrap();
    assert_eq!(
        (new.name.as_str(), d.active_layer),
        ("Layer 3", new.id),
        "{:?}",
        d.layers
    );

    // an imported drawing becomes a Part named after its file
    apply(&mut doc, &Intent::GroupToPart(7)).unwrap();
    assert!(doc.data().parts.iter().any(|p| p.name == "logo"));

    // naming, hiding and locking reach the shapes they name
    let circle = ObjectId::from_wire(3);
    for intent in [
        Intent::Name(vec![circle], "Hole".into()),
        Intent::Hidden(vec![circle], true),
        Intent::Locked(vec![circle], true),
        Intent::Skip(vec![ObjectId::from_wire(12)], true),
        Intent::RenamePart(ObjectId::from_wire(10), "Foot".into()),
    ] {
        assert!(
            apply(&mut doc, &intent).unwrap().changed.any(),
            "{intent:?}"
        );
    }
    let d = doc.data();
    let l = d.loops.iter().find(|l| l.id == circle).unwrap();
    assert_eq!((l.name.as_str(), l.hide, l.lock), ("Hole", true, true));
    assert!(d.instances[0].skip);
    assert_eq!(d.parts[0].name, "Foot");
}

#[test]
fn a_new_operation_on_cut_geometry_says_the_geometry_is_reused() {
    let mut doc = panel_doc();
    let reused = apply(&mut doc, &Intent::AddOperation(sel(&[1]), OpKind::Outside)).unwrap();
    assert_eq!(reused.value, Some(Note::GeometryReused));
    let fresh = apply(&mut doc, &Intent::AddOperation(sel(&[3]), OpKind::Pocket)).unwrap();
    assert_eq!(fresh.value, None);
    assert_eq!(doc.data().ops.len(), 4);
    // an inlay adds its pair through the helper
    let inlay = Intent::AddOperation(sel(&[3]), OpKind::Inlay);
    assert!(inlay.changes(doc.data()).is_none());
}

#[test]
fn the_selection_bar_frame_matches_fitting_and_naming_on_a_working_copy() {
    let (old, new) = ([10.0, 10.0, 85.0, 45.0], [0.0, 5.0, 150.0, 40.0]);
    let unit = vec![ObjectId::from_wire(2), ObjectId::from_wire(1)];
    equivalent(
        &[1, 2],
        |d| {
            let s = d.selection().clone();
            let unit = unit.clone();
            let c = run_continuous(d, None, |p| {
                let mut refs: Vec<&mut LoopData> =
                    p.loops.iter_mut().filter(|l| s.contains(&l.id)).collect();
                shapes::fit_to_bbox(&mut refs, old, new);
                crate::objects::set_name(p, &unit, "Front panel");
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let s = d.selection().clone();
            let e = modify::BarEdit {
                fit: Some((old, new)),
                name: Some((unit.clone(), "Front panel".into())),
                link: None,
            };
            let c = modify::selection_bar_frame(d, &s, e).unwrap().changed;
            d.end_continuous();
            c
        },
    );
    // a placed Part takes the name as it is
    let inst = vec![ObjectId::from_wire(12)];
    equivalent(
        &[2],
        |d| {
            let inst = inst.clone();
            let c = run_continuous(d, None, |p| {
                crate::objects::set_name(p, &inst, "Left foot");
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let s = d.selection().clone();
            let e = modify::BarEdit {
                fit: None,
                name: Some((inst.clone(), "Left foot".into())),
                link: None,
            };
            let c = modify::selection_bar_frame(d, &s, e).unwrap().changed;
            d.end_continuous();
            c
        },
    );
    // a Used by chip attaches the selection: a click, so a step of its own
    equivalent(
        &[2],
        |d| {
            let s = d.selection().clone();
            run(d, None, |p| {
                shapes::edit_operation_shapes(p, &s, op1(), Membership::Add);
            })
            .unwrap()
            .changed
        },
        |d| {
            let s = d.selection().clone();
            let e = modify::BarEdit {
                fit: None,
                name: None,
                link: Some((op1(), Membership::Add)),
            };
            let c = modify::selection_bar_frame(d, &s, e).unwrap().changed;
            d.end_continuous();
            c
        },
    );
}

#[test]
fn dragging_a_part_shapes_start_matches_the_helper_and_is_one_step() {
    let (shape, inst) = (ObjectId::from_wire(11), ObjectId::from_wire(12));
    equivalent(
        &[],
        |d| {
            let c = run_continuous(d, None, |p| {
                crate::parts::set_feature_start(p, shape, inst, [50.0, 84.0]);
                crate::parts::set_feature_start(p, shape, inst, [46.0, 80.0])
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let mut c = Changed::default();
            for w in [[50.0, 84.0], [46.0, 80.0]] {
                let o = generate::drag_feature_start(d, shape, inst, w).unwrap();
                assert!(o.value);
                c = any(c, o.changed);
            }
            // the pointer has not moved: nothing, and the drag stays open
            let idle = generate::drag_feature_start(d, shape, inst, [46.0, 80.0]).unwrap();
            assert!(!idle.value && d.in_continuous());
            d.end_continuous();
            c
        },
    );
}

#[test]
fn an_operation_card_keeps_only_tabs_on_shapes_it_cuts_and_layers_that_exist() {
    let mut doc = panel_doc();
    let mut op = doc.data().ops[0].clone();
    op.p.tab_pts.as_mut().unwrap().push(TabPt {
        s: ObjectId::from_wire(2),
        u: 0.25,
        v: 0.0,
    });
    op.p.layers = vec![LayerId::from_wire(9), layer2()];
    apply(&mut doc, &Intent::Operation(Box::new(op))).unwrap();
    let p = &doc.data().ops[0].p;
    let tabs: Vec<u64> = p.tab_pts.iter().flatten().map(|t| t.s.get()).collect();
    assert_eq!(tabs, [1], "shape 2 is not cut by the operation");
    assert_eq!(p.layers, [layer2()]);
    // a card of an operation that is gone (removed in the same frame) asks for nothing
    let mut gone = doc.data().ops[0].clone();
    gone.id = OperationId::from_wire(99).unwrap();
    assert!(!apply(&mut doc, &Intent::Operation(Box::new(gone)))
        .unwrap()
        .changed
        .any());
}

fn order(doc: &Document) -> Vec<OperationId> {
    doc.data().ops.iter().map(|o| o.id).collect()
}

#[test]
fn structural_intents_change_what_they_name() {
    let mut doc = panel_doc();
    // one place down, back up, then dropped into the slot after the last
    for (intent, want) in [
        (Intent::ShiftOperation(op1(), 1), [op2(), op1()]),
        (Intent::ShiftOperation(op1(), -1), [op1(), op2()]),
        (Intent::ReorderOperation(op1(), 2), [op2(), op1()]),
        (Intent::ReorderOperation(op1(), 0), [op1(), op2()]),
    ] {
        assert!(apply(&mut doc, &intent).unwrap().changed.rest, "{intent:?}");
        assert_eq!(order(&doc), want, "{intent:?}");
    }
    // a Used by chip: the circle is cut by the second operation too, then not any more
    let circle = |doc: &Document| doc.data().loops[1].clone();
    apply(
        &mut doc,
        &Intent::UseShapes(sel(&[2]), op2(), Membership::Add),
    )
    .unwrap();
    assert!(circle(&doc).uses_operation(op2()) && !circle(&doc).uses_operation(op1()));
    apply(
        &mut doc,
        &Intent::UseShapes(sel(&[2]), op2(), Membership::Remove),
    )
    .unwrap();
    assert!(!circle(&doc).uses_operation(op2()));
    // the multi-operation card: a cutter and the switches, on every operation it names
    let other = doc.data().tools[1].id.clone();
    for edit in [
        Edit::Tool(other.clone()),
        Edit::Flag(Field::Ramp, false),
        Edit::Flag(Field::Helix, true),
        Edit::Flag(Field::Air, true),
        Edit::PassDepth(0.5),
    ] {
        let intent = Intent::Operations(vec![op1(), op2()], edit);
        assert!(apply(&mut doc, &intent).unwrap().changed.rest, "{intent:?}");
    }
    for o in &doc.data().ops {
        let p = &o.p;
        assert_eq!(
            (p.tool.as_str(), p.ramp, p.helix, p.air, p.pass_depth),
            (other.as_str(), false, true, true, Some(0.5))
        );
    }
    doc.end_continuous();
    // four reorders and two chips, a step each, then the five shared settings typed as one
    assert_eq!(doc.history().undo_len(), 7);
    for _ in 0..7 {
        assert!(doc.undo(Scope::All).is_some_and(Changed::any));
    }
    // everything is back but which operation is the current one: that is not part of a step
    let left = crate::document::derive_changes(panel_doc().data(), doc.data());
    assert!(
        matches!(left[..], [Change::SetActiveOperation(Some(id))] if id == op2()),
        "{left:?}"
    );
}

#[test]
fn part_tabs_and_presets_go_through_their_helpers() {
    let mut f = file();
    f.data.parts[0].loops[0].add_operation(op1());
    let mut doc = Document::new(f, String::new());
    // tabs on the Part's shape: four, then started again with two, then none
    for (seed, want) in [(Some(4), 4), (Some(2), 2), (None, 0)] {
        apply(&mut doc, &Intent::PartTabs(op1(), seed)).unwrap();
        assert_eq!(crate::parts::part_tab_count(doc.data(), op1()), want);
    }
    // a preset put back on the operation: its settings, the operation's own tab positions kept
    let op = doc.data().ops[0].clone();
    let mut params = op.p.clone();
    params.depth = 7.5;
    params.tab_pts = None;
    let preset = crate::op_presets::Preset {
        name: "Deep".into(),
        tools: doc.data().tools.clone(),
        params,
    };
    let o = apply(
        &mut doc,
        &Intent::ReapplyPreset(op1(), Box::new(preset.clone())),
    )
    .unwrap();
    assert!(o.changed.rest);
    let p = &doc.data().ops[0].p;
    assert_eq!((p.depth, &p.tab_pts), (7.5, &op.p.tab_pts));
    assert!(
        !apply(&mut doc, &Intent::ReapplyPreset(op1(), Box::new(preset)))
            .unwrap()
            .changed
            .any()
    );
}

#[test]
fn a_new_thickness_refits_the_fingers_in_the_same_step_or_says_why_not() {
    let spec = crate::model::FingerSpec {
        id: 1,
        edges: [2, 0, 0, 0],
        width: 10.0,
        clearance: 0.0,
        depth: 12.0,
        dog: None,
        undercut: None,
    };
    let (plate, _) = crate::joints::make_fingers([0.0, 0.0, 100.0, 50.0], &spec, None).unwrap();
    let mut f = file();
    f.data.loops.extend(plate);
    crate::ids::normalize(&mut f.data);
    let mut doc = Document::new(f, String::new());
    let before = doc.data().clone();
    let depths = |doc: &Document| -> Vec<f64> {
        let fj = doc.data().loops.iter().filter_map(|l| l.fj.as_ref());
        fj.map(|s| s.depth).collect()
    };
    assert_eq!(depths(&doc), [12.0]);
    let mut stock = before.stock.clone();
    stock.t = 9.0;
    let o = apply(&mut doc, &Intent::Stock(stock.clone())).unwrap();
    assert_eq!((o.value, depths(&doc)), (None, vec![9.0]));
    // fingers deeper than the plate is high do not fit: the thickness is set and the note says so
    stock.t = 80.0;
    let o = apply(&mut doc, &Intent::Stock(stock)).unwrap();
    assert!(matches!(o.value, Some(Note::Fingers(_))), "{:?}", o.value);
    assert_eq!(doc.data().stock.t, 80.0);
    doc.end_continuous();
    assert!(doc.undo(Scope::All).is_some_and(Changed::any));
    assert_eq!(
        *doc.data(),
        before,
        "thickness and fingers come back together"
    );
}

#[test]
fn a_card_of_something_that_is_gone_asks_for_nothing() {
    // no backdrop, no 3D model and no cutter for the operation: nothing to change
    let mut doc = doc();
    let (backdrop, relief) = {
        let d = panel_doc();
        (
            d.data().backdrop.clone().unwrap(),
            d.data().relief.clone().unwrap(),
        )
    };
    for intent in [Intent::Backdrop(backdrop), Intent::Relief(relief)] {
        assert!(
            !apply(&mut doc, &intent).unwrap().changed.any(),
            "{intent:?}"
        );
    }
    assert!(doc.data().backdrop.is_none() && doc.data().relief.is_none());
    // a pen-only project cannot add a pocket: the button is greyed out, and a stray intent adds nothing
    let mut f = file();
    f.data.tools.clear();
    let mut bare = Document::new(f, String::new());
    let intent = Intent::AddOperation(sel(&[2]), OpKind::Pocket);
    assert_eq!(
        intent.changes(bare.data()).map(|(c, _)| c.len()),
        Some(0),
        "no cutter"
    );
    assert!(!apply(&mut bare, &intent).unwrap().changed.any());
    assert_eq!(bare.data().ops.len(), 1);
}

#[test]
fn the_selection_bar_takes_a_name_away_when_only_spaces_are_typed() {
    let unit = vec![ObjectId::from_wire(1), ObjectId::from_wire(2)];
    let mut doc = doc();
    let named = |doc: &mut Document, name: &str| {
        let e = modify::BarEdit {
            fit: None,
            name: Some((unit.clone(), name.into())),
            link: None,
        };
        modify::selection_bar_frame(doc, &sel(&[1, 2]), e).unwrap()
    };
    assert!(named(&mut doc, "Front ").changed.any());
    let names = |doc: &Document| -> Vec<String> {
        doc.data().loops.iter().map(|l| l.name.clone()).collect()
    };
    assert_eq!(
        names(&doc),
        ["Front ", "", ""],
        "kept as typed, on the first"
    );
    assert!(named(&mut doc, "   ").changed.any());
    assert_eq!(names(&doc), ["", "", ""]);
    assert!(!named(&mut doc, "").changed.any());
}

/// The board on a plug's card: typing is one gesture, a larger sheet moves the next one along, a refusal says why and changes nothing.
#[test]
fn a_sheets_board_is_typed_as_one_gesture_and_moves_the_next_sheet() {
    use crate::commands::sheets;
    let mut doc = doc();
    let small = doc.data().stock.clone();
    let first = sheets::add(&mut doc, ObjectId::NONE).unwrap().value.id;
    sheets::add(&mut doc, ObjectId::NONE).unwrap();
    let before = doc.data().clone();
    let wide = |w: f64| {
        let stock = crate::model::Stock { w, ..small.clone() };
        Intent::Sheet(first, stock)
    };
    assert!(wide(small.w + 50.0).is_gesture());
    assert!(!apply(&mut doc, &wide(small.w)).unwrap().changed.any());
    for w in [small.w + 10.0, small.w + 50.0] {
        assert!(apply(&mut doc, &wide(w)).unwrap().changed.any());
    }
    doc.end_continuous();
    let now = &doc.data().sheets;
    assert_eq!(now[0].stock.w, small.w + 50.0);
    assert_eq!(now[1].x, before.sheets[1].x + 50.0);
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data().sheets, before.sheets, "one step");
    // the first, from the stock card
    for w in [small.w + 10.0, small.w + 80.0] {
        let stock = crate::model::Stock { w, ..small.clone() };
        let out = apply(&mut doc, &Intent::Stock(stock)).unwrap();
        assert!(out.changed.any() && out.value.is_none());
    }
    doc.end_continuous();
    assert_eq!(doc.data().stock.w, small.w + 80.0);
    assert_eq!(doc.data().sheets[0].x, before.sheets[0].x + 80.0);
    doc.undo(Scope::All).unwrap();
    assert_eq!(doc.data(), &before, "one step");
    let refused = apply(&mut doc, &wide(-5.0)).unwrap();
    assert!(!refused.changed.any());
    assert!(matches!(refused.value, Some(Note::Sheet(why)) if !why.is_empty()));
    let gone = Intent::Sheet(ObjectId::from_wire(9999), small.clone());
    assert!(matches!(
        apply(&mut doc, &gone).unwrap().value,
        Some(Note::Sheet(_))
    ));
}

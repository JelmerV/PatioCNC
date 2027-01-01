use super::*;
use crate::history::Scope;
use crate::model::{Operation, PartDef, PartInstance, PartTabPt, TabPt};
use crate::opkind::OpKind;
use crate::shapes;

fn example(kind: OpKind) -> (Document, OperationId) {
    let mut file = shapes::blank_project();
    let d = &mut file.data;
    let id = d.new_operation_id();
    let mut p = shapes::default_op_params(&d.tools[0].id);
    p.kind = kind;
    p.depth = 2.35;
    p.preset = Some("Finish".into());
    p.layers = vec![LayerId::FIRST];
    let mut outline = shapes::new_rect([10., 10.], [50., 50.], 0., Some(id));
    outline.id = ObjectId::from_wire(1);
    p.tabs = true;
    p.tab_pts = Some(vec![TabPt {
        s: outline.id,
        place: crate::model::Place::new(1, 0.5),
    }]);
    let mut by_layer = shapes::new_circle([30., 30.], 4., None);
    by_layer.id = ObjectId::from_wire(2);
    d.loops = vec![outline, by_layer];
    let mut feature = shapes::new_circle([0., 0.], 5., Some(id));
    feature.id = ObjectId::from_wire(3);
    let part = ObjectId::from_wire(4);
    d.parts.push(PartDef {
        id: part,
        tabs: vec![PartTabPt {
            op: id,
            s: feature.id,
            place: crate::model::Place::new(1, 0.0),
        }],
        loops: vec![feature],
        ..Default::default()
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(5),
        part,
        x: 100.,
        y: 70.,
        ..Default::default()
    });
    d.sid = 5;
    d.ops.push(Operation {
        id,
        name: "Finish".into(),
        p,
    });
    let next = d.new_operation_id();
    d.ops.push(Operation {
        id: next,
        name: "Last".into(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    d.oid = 40;
    d.act = Some(id);
    (Document::new(file, String::new()), id)
}

#[test]
fn duplicate_shares_geometry_and_copies_manual_tabs_in_one_step() {
    let (mut doc, id) = example(OpKind::Outside);
    let mut before = doc.data().clone();
    let copy = duplicate_operation(&mut doc, id).unwrap().value.unwrap();
    let d = doc.data();
    assert_eq!(copy.get(), 41);
    assert_eq!(d.act, Some(copy));
    assert_eq!(d.ops[1].id, copy);
    assert_eq!(d.ops[1].p, before.ops[0].p);
    assert_eq!(d.ops[1].name, before.ops[0].name);
    assert_eq!(d.ops[2], before.ops[1]);
    assert_eq!(d.ops[0], before.ops[0]);
    assert_eq!(d.loops.len(), 2);
    assert_eq!(d.loops[0].ops, [id, copy]);
    assert!(d.loops[1].ops.is_empty());
    assert!(d.op_cuts_by_layer(&d.ops[1], &d.loops[1]));
    assert_eq!(d.parts[0].loops[0].ops, [id, copy]);
    let tabs = &d.parts[0].tabs;
    assert_eq!(tabs.len(), 2);
    assert_eq!(
        tabs[1],
        PartTabPt {
            op: copy,
            ..tabs[0]
        }
    );
    assert_eq!(doc.history().undo_len(), 1);
    let mut after = d.clone();
    doc.undo(Scope::All).unwrap();
    // Counters retain reservations across undo, even after the copy disappears.
    before.oid = copy.get();
    assert_eq!(doc.data(), &before);
    // Active row is view state. Undo repairs the deleted id to the first row and redo keeps that focus.
    after.act = Some(id);
    doc.redo(Scope::All).unwrap();
    assert_eq!(doc.data(), &after);
}

#[test]
fn duplicate_never_creates_a_lone_inlay_half_or_reuses_a_missing_id() {
    for kind in [OpKind::Inlay, OpKind::Plug] {
        let (mut doc, id) = example(kind);
        let before = doc.data().clone();
        for source in [id, OperationId::allocated(10)] {
            assert_eq!(duplicate_operation(&mut doc, source).unwrap().value, None);
            assert_eq!(doc.data(), &before);
            assert_eq!(doc.history().undo_len(), 0);
        }
    }
}

/// A tool is chosen for a setting only when that setting takes it, as one step to undo; the others are left alone.
#[test]
fn a_new_tool_is_chosen_only_where_it_fits() {
    use crate::opkind::Setting;
    let tool = |id: &str, shape: &str, dia: f64| crate::model::Tool {
        id: id.into(),
        shape: shape.into(),
        dia,
        ..crate::toollib::seed_tools()[0].clone()
    };
    let (mut doc, op) = example(OpKind::Pocket);
    let mut d = doc.data().clone();
    d.tools = vec![
        tool("main", "flat", 6.0),
        tool("big", "flat", 8.0),
        tool("small", "flat", 2.0),
        tool("vee", "vbit", 6.0),
    ];
    d.ops[0].p.tool = "main".into();
    let mut file = shapes::blank_project();
    file.data = d;
    doc.replace(file, String::new());
    let mut choose = |s, ids: &[&str]| {
        let before = doc.history().undo_len();
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        let chosen = choose_tool(&mut doc, op, s, &ids).unwrap().value;
        let steps = doc.history().undo_len() - before;
        let p = &doc.data().ops[0].p;
        (chosen, steps, p.tool.clone(), p.rest.clone())
    };
    let main = || "main".to_string();
    // the corners need a smaller flat cutter than the main tool
    assert_eq!(
        choose(Setting::Rest, &["big", "vee"]),
        (false, 0, main(), None)
    );
    let small = Some("small".to_string());
    assert_eq!(
        choose(Setting::Rest, &["big", "small"]),
        (true, 1, main(), small.clone())
    );
    assert_eq!(
        choose(Setting::Tool, &["gone"]),
        (false, 0, main(), small.clone())
    );
    assert_eq!(
        choose(Setting::Tool, &["big"]),
        (true, 1, "big".into(), small)
    );
}

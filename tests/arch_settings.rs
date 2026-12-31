//! Characterization of operation settings and membership, pinned before typed operation payloads: what a kind change keeps,
//! whether settings of another kind reach the G-code, what a preset copies and keeps, how a new operation inherits from the last
//! one, and how deleting an operation, a shape or a layer repairs the references to it.
//!
//! These tests assert what the code does now; a test that pins a surprising behaviour says so in a
//! `// characterization: current behaviour, see ...` comment.
use patiocnc_core::document::Document;
use patiocnc_core::flute::Flute;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::LayerId;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{
    CustomFeeds, Hatch, OpParams, Operation, PartDef, PartInstance, PartTabPt, PlugPiece,
    ProjectData, ProjectFile, TabPt,
};
use patiocnc_core::op_presets::{self, Preset, Status};
use patiocnc_core::opkind::{self, OpKind, Setting};
use patiocnc_core::{generate, load_project, save_project, shapes, Units};
use std::collections::BTreeSet;

fn fixture(name: &str) -> ProjectFile {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// One rectangle (id 1) cut by one outside profile (id 1) with the first flat cutter.
fn profile_project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let tool = f
        .data
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let mut r = shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, OperationId::from_wire(1));
    r.id = ObjectId::from_wire(1);
    f.data.loops.push(r);
    f.data.ops.push(Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    f.data.oid = 1;
    f.data.act = OperationId::from_wire(1);
    f.data.sid = 1;
    f
}

#[test]
fn the_kind_choices_switch_only_between_the_profile_sides() {
    let profiles = [OpKind::Outside, OpKind::Inside, OpKind::Online];
    for k in OpKind::ALL {
        let c = k.choices();
        if k.is_profile() {
            assert_eq!(c, profiles, "{k:?}");
        } else {
            assert_eq!(
                c,
                [k],
                "{k:?}: a kind that is not a profile offers only itself"
            );
        }
    }
}

/// Settings of other kinds, all set on one profile.
fn with_foreign_settings(p: &mut OpParams, tool2: &str) {
    p.adaptive = true;
    p.adaptive_so = Some(15.0);
    p.troch = true;
    p.troch_so = Some(25.0);
    p.rest = Some(tool2.into());
    p.flat = Some(1.0);
    p.flat_pass = Some(0.5);
    p.flat_stock = Some(0.2);
    p.flat_cusp = Some(0.05);
    p.tool2 = Some(tool2.into());
    p.fit = Some(0.1);
    p.piece = Some(PlugPiece {
        x: 300.0,
        y: 0.0,
        w: 50.0,
        h: 50.0,
        t: 6.0,
        mat: "wood".into(),
        zr: "ll".into(),
        zm: "top".into(),
        zh: 0.0,
        same: false,
    });
    p.d_man = true;
    p.r_off = true;
    p.f_off = true;
    p.r_leave = Some(0.5);
    p.r_so = Some(30.0);
    p.f_so = Some(10.0);
    p.d_so = Some(8.0);
    p.f_dir = Some("xy".into());
    p.hatch = Some(Hatch::default());
    p.lift = Some(3.0);
    p.join = Some(1.0);
    p.repeat = Some(3);
    p.dwell = Some(0.5);
    p.flute = Some(Flute::default());
    p.custom2 = Some(CustomFeeds {
        rpm: Some(9000.0),
        ..CustomFeeds::default()
    });
}

#[test]
fn a_kind_change_keeps_every_other_setting_and_a_save_keeps_them_too() {
    let f = profile_project();
    let tool2 = f.data.tools[1].id.clone();
    let mut doc = Document::new(f, String::new());
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
        with_foreign_settings(&mut d.ops[0].p, &tool2)
    })
    .unwrap();
    let before = doc.data().ops[0].p.clone();
    // the card stores the new kind into `p.kind` and nothing else (gui/src/panels/project/cards/mod.rs)
    for k in [
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
        OpKind::Outside,
    ] {
        patiocnc_core::commands::scripted::run(&mut doc, None, |d| d.ops[0].p.kind = k).unwrap();
        let mut want = before.clone();
        want.kind = k;
        assert_eq!(doc.data().ops[0].p, want, "{k:?}: only the kind changed");
    }
    let back = load_project(&save_project(doc.file()).unwrap()).unwrap();
    assert_eq!(
        back.data.ops[0].p, before,
        "settings the kind does not show are saved and read back"
    );
    // the table hides them from the card
    for s in [
        Setting::Adaptive,
        Setting::Hatch,
        Setting::Lift,
        Setting::Repeat,
    ] {
        assert!(
            !opkind::shows(OpKind::Outside, s, &before),
            "{s:?} is not on a profile's card"
        );
    }
}

/// Ext 7e evidence (M15), and what it does and does not show. The kind is changed by writing the `kind` field alone, in a
/// document command, so the settings cannot differ through the write itself. What the round trip pins is everything around it:
/// with every setting of every kind set, nothing else in a commit (repair, normalization, the journal) writes a setting when the
/// kind changes, what the operation cuts with is the same once the kind is back, and the flat store keeps every field through a
/// save. The values a kind change does lose are written by other paths (the card's follow-ups; the model plan's 7e row and the
/// sprint devlog's evidence note).
#[test]
fn a_bare_kind_change_and_back_writes_no_other_setting_and_a_save_keeps_every_field() {
    let f = profile_project();
    let tool2 = f.data.tools[1].id.clone();
    let mut doc = Document::new(f, String::new());
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
        with_foreign_settings(&mut d.ops[0].p, &tool2)
    })
    .unwrap();
    let mut pairs = 0;
    for a in OpKind::ALL {
        patiocnc_core::commands::scripted::run(&mut doc, None, |d| d.ops[0].p.kind = a).unwrap();
        let before = doc.data().ops[0].p.clone();
        let cut = patiocnc_core::toolpath::op_keys(
            doc.data(),
            &patiocnc_core::model::Machine::default(),
            Units::Metric,
        );
        for b in OpKind::ALL.into_iter().filter(|b| *b != a) {
            for k in [b, a] {
                patiocnc_core::commands::scripted::run(&mut doc, None, |d| d.ops[0].p.kind = k)
                    .unwrap();
            }
            assert_eq!(doc.data().ops[0].p, before, "{a:?} -> {b:?} -> {a:?}");
            pairs += 1;
        }
        assert_eq!(
            patiocnc_core::toolpath::op_keys(
                doc.data(),
                &patiocnc_core::model::Machine::default(),
                Units::Metric
            ),
            cut,
            "{a:?}: what it cuts with is the same"
        );
        let back = load_project(&save_project(doc.file()).unwrap()).unwrap();
        assert_eq!(back.data.ops[0].p, before, "{a:?}: saved and read back");
    }
    assert_eq!(pairs, OpKind::ALL.len() * (OpKind::ALL.len() - 1));
}

/// Copies one group of settings from the second set onto the first.
type Probe = fn(&mut OpParams, &OpParams);

#[test]
fn settings_of_other_kinds_do_not_reach_a_profiles_gcode() {
    let base = profile_project();
    let tool2 = base.data.tools[1].id.clone();
    let lines = |d: &ProjectData| generate(d, Units::Metric).unwrap().lines;
    let plain = lines(&base.data);
    assert!(plain.len() > 10);
    // one at a time, so a difference names its setting
    let mut all = base.data.ops[0].p.clone();
    with_foreign_settings(&mut all, &tool2);
    let defaults = base.data.ops[0].p.clone();
    let mut reached = Vec::new();
    let probes: Vec<(&str, Probe)> = vec![
        ("adaptive", |p, a| {
            (p.adaptive, p.adaptive_so) = (a.adaptive, a.adaptive_so)
        }),
        ("troch", |p, a| {
            (p.troch, p.troch_so) = (a.troch, a.troch_so)
        }),
        ("rest", |p, a| p.rest = a.rest.clone()),
        ("flat", |p, a| {
            (p.flat, p.flat_pass, p.flat_stock, p.flat_cusp) =
                (a.flat, a.flat_pass, a.flat_stock, a.flat_cusp)
        }),
        ("tool2", |p, a| p.tool2 = a.tool2.clone()),
        ("fit", |p, a| p.fit = a.fit),
        ("piece", |p, a| p.piece = a.piece.clone()),
        ("relief", |p, a| {
            (p.d_man, p.r_off, p.f_off, p.r_leave, p.r_so, p.f_so, p.d_so) =
                (a.d_man, a.r_off, a.f_off, a.r_leave, a.r_so, a.f_so, a.d_so);
            p.f_dir = a.f_dir.clone();
        }),
        ("hatch", |p, a| p.hatch = a.hatch.clone()),
        ("lift", |p, a| p.lift = a.lift),
        ("join", |p, a| p.join = a.join),
        ("repeat", |p, a| p.repeat = a.repeat),
        ("dwell", |p, a| p.dwell = a.dwell),
        ("flute", |p, a| p.flute = a.flute.clone()),
        ("custom2", |p, a| p.custom2 = a.custom2.clone()),
    ];
    for (name, set) in probes {
        let mut d = base.data.clone();
        let mut p = defaults.clone();
        set(&mut p, &all);
        d.ops[0].p = p;
        if lines(&d) != plain {
            reached.push(name);
        }
    }
    assert!(
        reached.is_empty(),
        "settings of other kinds that change a profile's G-code: {reached:?}"
    );
    // and all of them at once
    let mut d = base.data.clone();
    d.ops[0].p = all;
    assert_eq!(lines(&d), plain);
}

// ------------------------------------------------------------------------------------------------------------------- presets

fn preset_project() -> (ProjectData, OperationId) {
    let mut d = fixture("two_ops_toolchange.project.json").data;
    let id = d.ops[0].id;
    let sid = d.loops[0].id;
    let o = &mut d.ops[0];
    o.name = "Mine".into();
    o.p.tabs = true;
    o.p.tab_pts = Some(vec![TabPt {
        s: sid,
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    o.p.surf = true;
    o.p.pause = Some("Flip".into());
    o.p.layers = vec![LayerId::FIRST];
    o.p.preset = Some("Old".into());
    o.p.piece = Some(PlugPiece {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        t: 1.0,
        mat: "wood".into(),
        zr: "ll".into(),
        zm: "top".into(),
        zh: 0.0,
        same: false,
    });
    (d, id)
}

#[test]
fn a_preset_captures_everything_but_the_projects_own_settings() {
    let (d, id) = preset_project();
    let op = d.ops.iter().find(|o| o.id == id).unwrap();
    let pr = Preset::capture("  Rough  ".into(), op, &d).unwrap();
    assert_eq!(pr.name, "Rough", "the name is trimmed");
    let mut want = op.p.clone();
    (
        want.tab_pts,
        want.piece,
        want.surf,
        want.pause,
        want.preset,
        want.layers,
    ) = (None, None, false, None, None, vec![]);
    assert_eq!(pr.params, want);
    let used: BTreeSet<&str> = [
        Some(op.p.tool.as_str()),
        op.p.tool2.as_deref(),
        op.p.rest.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert_eq!(
        pr.tools
            .iter()
            .map(|t| t.id.as_str())
            .collect::<BTreeSet<_>>(),
        used,
        "only the cutters it uses"
    );
    assert!(
        Preset::capture("   ".into(), op, &d).is_none(),
        "a blank name"
    );
    for k in [
        OpKind::Inlay,
        OpKind::Plug,
        OpKind::Relief,
        OpKind::Photo,
        OpKind::Flute,
    ] {
        let mut o = op.clone();
        o.p.kind = k;
        assert!(
            Preset::capture("X".into(), &o, &d).is_none(),
            "{k:?} has no presets"
        );
        assert!(!op_presets::supported(k));
    }
}

#[test]
fn applying_a_preset_makes_a_new_named_operation_on_the_selection() {
    let (mut d, id) = preset_project();
    let pr = Preset::capture(
        "Rough".into(),
        d.ops.iter().find(|o| o.id == id).unwrap(),
        &d,
    )
    .unwrap();
    let sel: patiocnc_core::selection::Selection = [d.loops[1].id].into_iter().collect();
    let tools = d.tools.len();
    let new = pr.apply(&mut d, &sel).unwrap();
    let o = d.ops.last().unwrap();
    assert_eq!(o.id, new);
    assert_eq!(o.name, "Rough", "the operation takes the preset's name");
    assert_eq!(o.p.preset.as_deref(), Some("Rough"));
    let mut want = pr.params.clone();
    want.preset = Some("Rough".into());
    assert_eq!(
        o.p, want,
        "the preset's settings, and none of the project's own"
    );
    assert_eq!((d.act, d.oid), (Some(new), new.get()));
    assert!(d.loops[1].uses_operation(new) && !d.loops[0].uses_operation(new));
    assert_eq!(d.tools.len(), tools, "equal cutters are reused");
    // nothing selected, or a selection of no shape: no operation
    assert!(pr.apply(&mut d, &BTreeSet::new()).is_none());
    assert!(pr
        .apply(
            &mut d,
            &[999].into_iter().map(ObjectId::from_wire).collect()
        )
        .is_none());
}

#[test]
fn a_preset_cutter_whose_id_is_taken_by_another_cutter_comes_in_under_a_numbered_id() {
    let (mut d, id) = preset_project();
    let pr = Preset::capture(
        "Rough".into(),
        d.ops.iter().find(|o| o.id == id).unwrap(),
        &d,
    )
    .unwrap();
    let tid = pr.params.tool.clone();
    d.tools.iter_mut().find(|t| t.id == tid).unwrap().dia += 1.0;
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    pr.apply(&mut d, &sel).unwrap();
    assert_eq!(d.ops.last().unwrap().p.tool, format!("{tid}-preset-1"));
    // the second time the imported cutter is equal, so it is reused
    pr.apply(&mut d, &sel).unwrap();
    assert_eq!(d.ops.last().unwrap().p.tool, format!("{tid}-preset-1"));
    assert_eq!(
        d.tools
            .iter()
            .filter(|t| t.id.starts_with(&format!("{tid}-preset-")))
            .count(),
        1
    );
    // a different cutter again under the same id gets the next number
    let mut pr2 = pr.clone();
    pr2.tools.iter_mut().find(|t| t.id == tid).unwrap().dia += 5.0;
    pr2.apply(&mut d, &sel).unwrap();
    assert_eq!(d.ops.last().unwrap().p.tool, format!("{tid}-preset-2"));
}

#[test]
fn a_preset_that_lacks_a_cutter_it_names_does_nothing() {
    let (mut d, id) = preset_project();
    let mut pr = Preset::capture(
        "Rough".into(),
        d.ops.iter().find(|o| o.id == id).unwrap(),
        &d,
    )
    .unwrap();
    pr.tools.clear();
    let before = d.clone();
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(pr.apply(&mut d, &sel).is_none());
    assert!(!pr.reapply(&mut d, id));
    assert_eq!(d, before);
}

#[test]
fn reapplying_a_preset_keeps_the_projects_settings_and_name_and_puts_the_kind_back() {
    let (mut d, id) = preset_project();
    let pr = Preset::capture(
        "Rough".into(),
        d.ops.iter().find(|o| o.id == id).unwrap(),
        &d,
    )
    .unwrap();
    let kept = d.ops.iter().find(|o| o.id == id).unwrap().clone();
    {
        let o = d.ops.iter_mut().find(|o| o.id == id).unwrap();
        o.p.kind = OpKind::Inside;
        o.p.depth += 2.0;
        o.p.adaptive = true;
    }
    assert!(pr.reapply(&mut d, id));
    let o = d.ops.iter().find(|o| o.id == id).unwrap();
    assert_eq!(o.name, "Mine", "the name stays");
    assert_eq!(o.p.kind, kept.p.kind, "the kind is a preset setting");
    assert_eq!((o.p.depth, o.p.adaptive), (kept.p.depth, kept.p.adaptive));
    assert_eq!(
        (&o.p.tab_pts, &o.p.piece, o.p.surf, &o.p.pause, &o.p.layers),
        (
            &kept.p.tab_pts,
            &kept.p.piece,
            kept.p.surf,
            &kept.p.pause,
            &kept.p.layers
        )
    );
    assert_eq!(
        o.p.preset.as_deref(),
        Some("Rough"),
        "the link moves to the reapplied preset"
    );
    assert!(
        !pr.reapply(&mut d, OperationId::from_wire(999).unwrap()),
        "an operation that does not exist"
    );
}

#[test]
fn preset_status_ignores_the_projects_own_settings_and_names_the_rest() {
    let (mut d, id) = preset_project();
    let pr = Preset::capture(
        "Rough".into(),
        d.ops.iter().find(|o| o.id == id).unwrap(),
        &d,
    )
    .unwrap();
    let presets = vec![pr];
    let o = d.ops.iter_mut().find(|o| o.id == id).unwrap();
    o.p.preset = Some("Rough".into());
    o.p.tab_pts = None;
    o.p.layers = vec![LayerId::from_wire(3)];
    o.p.surf = false;
    o.p.piece = None;
    let o = o.clone();
    assert_eq!(
        op_presets::status(&o, &presets, &d),
        Status::Matches("Rough".into())
    );
    let mut changed = o.clone();
    changed.p.adaptive = !o.p.adaptive;
    assert_eq!(
        op_presets::status(&changed, &presets, &d),
        Status::Differs("Rough".into(), vec!["adaptive".into()])
    );
    let mut kind_only = o.clone();
    kind_only.p.kind = OpKind::Pocket;
    // characterization: current behaviour, see `op_presets::status` -> `changes::changed_settings`, which lists no `type`
    // key: an operation whose kind differs from its preset's still matches it (and `reapply` would change its kind back).
    assert_eq!(
        op_presets::status(&kind_only, &presets, &d),
        Status::Matches("Rough".into())
    );
}

// -------------------------------------------------------------------------------------------------- operations and membership

#[test]
fn a_new_operation_inherits_the_last_ones_settings_but_not_its_project_links() {
    let (mut d, id) = preset_project();
    // make the operation from `preset_project` the last one
    let i = d.ops.iter().position(|o| o.id == id).unwrap();
    let last = d.ops.remove(i);
    d.ops.push(last.clone());
    let sel: patiocnc_core::selection::Selection = [d.loops[1].id].into_iter().collect();
    let from = shapes::add_operation(&mut d, &sel, OpKind::Inside).unwrap();
    let o = d.ops.last().unwrap();
    // characterization: current behaviour, see `shapes::add_operation`: asking for a profile side keeps the last operation's
    // profile side; callers that need a side set it afterwards (gui/src/boxgen.rs, gui/src/nest.rs).
    assert_eq!(o.p.kind, OpKind::Outside);
    assert!(o.name.is_empty(), "no name is inherited");
    assert_eq!(
        (o.p.pause.clone(), o.p.preset.clone(), o.p.layers.clone()),
        (None, None, vec![])
    );
    assert_eq!(
        (o.p.depth, o.p.tool.clone(), o.p.tabs),
        (last.p.depth, last.p.tool.clone(), last.p.tabs)
    );
    // the last operation's manual tabs are on a shape the new one does not cut: it starts with even tabs, not with an empty list
    assert_eq!((last.p.tab_pts.is_some(), &o.p.tab_pts), (true, &None));
    // characterization: current behaviour, see `shapes::add_operation`: the plug piece and surfacing flag come along
    assert_eq!(
        (o.p.piece.clone(), o.p.surf),
        (last.p.piece.clone(), last.p.surf)
    );
    shapes::repair_refs(&mut d);
    assert_eq!(d.ops.last().unwrap().p.tab_pts, None);
    // the operations that already cut the selection are reported
    let had: Vec<OperationId> = fixture("two_ops_toolchange.project.json").data.loops[1]
        .ops
        .clone();
    assert_eq!(from, had);
    assert_eq!(d.act, OperationId::from_wire(d.oid));
}

#[test]
fn removing_an_operation_directly_leaves_part_links_that_the_document_fix_up_removes() {
    let mut f = fixture("parts.project.json");
    let op = OperationId::from_wire(1).unwrap();
    assert!(f.data.parts[0].loops.iter().any(|l| l.uses_operation(op)));
    assert!(f.data.parts[0].tabs.iter().any(|t| t.op == op));
    let mut raw = f.data.clone();
    assert!(shapes::remove_operation(&mut raw, op));
    // characterization: current behaviour, see `shapes::remove_operation`, which unlinks top-level shapes only; Part shapes and
    // Part tabs keep the id of the removed operation until `shapes::repair_refs` runs (every `Document` edit runs it).
    assert!(raw.parts[0].loops.iter().any(|l| l.uses_operation(op)));
    assert!(raw.parts[0].tabs.iter().any(|t| t.op == op));
    f.data.act = OperationId::from_wire(2);
    let mut doc = Document::new(f, String::new());
    let before = doc.data().clone();
    patiocnc_core::commands::scripted::run(&mut doc, Some("Delete operation"), |d| {
        shapes::remove_operation(d, op)
    })
    .unwrap();
    let d = doc.data();
    assert!(!d.parts[0].loops.iter().any(|l| l.uses_operation(op)));
    assert!(!d.parts[0].tabs.iter().any(|t| t.op == op));
    assert!(!d.ops.iter().any(|o| o.id == op));
    doc.undo(Scope::All).unwrap();
    assert_eq!(
        doc.data(),
        &before,
        "one undo brings the operation, its links and its Part tabs back"
    );
}

#[test]
fn the_active_operation_after_a_removal_is_the_previous_one_but_after_a_repair_the_first() {
    let mut f = profile_project();
    let tool = f.data.tools[0].id.clone();
    for id in [2, 3] {
        let id = OperationId::from_wire(id).unwrap();
        f.data.ops.push(Operation {
            id,
            name: String::new(),
            p: shapes::default_op_params(&tool),
        });
    }
    let mut d = f.data.clone();
    d.act = OperationId::from_wire(3);
    shapes::remove_operation(&mut d, OperationId::from_wire(3).unwrap());
    assert_eq!(
        d.act,
        OperationId::from_wire(2),
        "remove_operation picks the operation before it"
    );
    let mut d = f.data.clone();
    d.act = OperationId::from_wire(3);
    d.ops.retain(|o| o.id != OperationId::from_wire(3).unwrap());
    shapes::repair_refs(&mut d);
    assert_eq!(
        d.act,
        OperationId::from_wire(1),
        "the repair picks the first operation"
    );
}

#[test]
fn deleting_a_shape_through_the_document_drops_its_tabs_and_undo_brings_both_back() {
    let mut f = profile_project();
    let mut c = shapes::new_circle([150.0, 50.0], 10.0, OperationId::from_wire(1));
    c.id = ObjectId::from_wire(2);
    f.data.loops.push(c);
    f.data.sid = 2;
    f.data.ops[0].p.tabs = true;
    f.data.ops[0].p.tab_pts = Some(vec![
        TabPt {
            s: ObjectId::from_wire(1),
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s: ObjectId::from_wire(2),
            place: patiocnc_core::model::Place::new(3, 0.5),
        },
    ]);
    for scope in [Scope::Drawing, Scope::All] {
        let mut doc = Document::new(f.clone(), String::new());
        let before = doc.data().clone();
        let gone: patiocnc_core::selection::Selection =
            [2].into_iter().map(ObjectId::from_wire).collect();
        patiocnc_core::commands::scripted::run(&mut doc, None, |d| shapes::delete_shapes(d, &gone))
            .unwrap();
        assert_eq!(
            doc.data().ops[0].p.tab_pts.as_deref(),
            Some(
                &[TabPt {
                    s: ObjectId::from_wire(1),
                    place: patiocnc_core::model::Place::new(1, 0.5),
                }][..]
            )
        );
        doc.undo(scope).unwrap();
        assert_eq!(doc.data(), &before, "{scope:?}");
    }
}

#[test]
fn removing_a_layer_unlinks_operations_and_moves_shapes_and_undo_reverts_it_whole() {
    let mut f = profile_project();
    let lay = f.data.add_layer("Cut");
    f.data.loops[0].lay = Some(lay);
    f.data.ops[0].p.layers = vec![lay];
    f.data.active_layer = lay;
    let mut doc = Document::new(f, String::new());
    let before = doc.data().clone();
    let patiocnc_core::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = patiocnc_core::commands::scripted::run(&mut doc, None, |d| d.remove_layer(lay)).unwrap();
    assert!(
        c.drawing && c.rest,
        "layers and shapes are drawing, the operation's layers are the rest"
    );
    let d = doc.data();
    assert!(d.ops[0].p.layers.is_empty());
    assert_eq!((d.loops[0].lay, d.active_layer), (None, LayerId::FIRST));
    doc.undo(Scope::Drawing).unwrap();
    assert_eq!(doc.data(), &before);
}

#[test]
fn a_layer_that_does_not_exist_is_forgotten_on_load_and_a_later_layer_of_that_id_is_not_cut() {
    let mut f = profile_project();
    f.data.ops[0].p.layers = vec![LayerId::FIRST, LayerId::from_wire(1)];
    f.data.loops[0].lay = Some(LayerId::from_wire(7));
    f.data.active_layer = LayerId::from_wire(7);
    let mut d = load_project(&save_project(&f).unwrap()).unwrap().data;
    // fixed (phase-0 baseline F5, decision M3): `shapes::repair_refs` forgets references to layers that are not there; the
    // first layer (0) always is
    assert_eq!(d.ops[0].p.layers, vec![LayerId::FIRST]);
    assert_eq!((d.loops[0].lay, d.active_layer), (None, LayerId::FIRST));
    // the next new layer takes id 1 and the operation does not cut it
    let mut c = shapes::new_circle([150.0, 50.0], 5.0, None);
    let id = d.add_layer("New");
    assert_eq!(id, LayerId::from_wire(1));
    c.lay = Some(id);
    d.loops.push(c);
    let last = d.loops.last().unwrap();
    assert!(d.cut_by(last).is_empty());
}

#[test]
fn edit_operation_shapes_replace_unlinks_part_shapes_outside_the_selection() {
    let mut d = fixture("parts.project.json").data;
    let op = OperationId::from_wire(1).unwrap();
    let before: Vec<bool> = d.parts[0]
        .loops
        .iter()
        .map(|l| l.uses_operation(op))
        .collect();
    assert!(before.iter().any(|&b| b));
    let mut c = shapes::new_circle([150.0, 140.0], 5.0, None);
    c.id = ObjectId::from_wire(9);
    d.loops.push(c);
    d.sid = 9;
    let sel: patiocnc_core::selection::Selection =
        [9].into_iter().map(ObjectId::from_wire).collect();
    assert!(shapes::edit_operation_shapes(
        &mut d,
        &sel,
        op,
        shapes::Membership::Replace
    ));
    assert!(d.loops.last().unwrap().uses_operation(op));
    assert!(
        d.parts[0].loops.iter().all(|l| !l.uses_operation(op)),
        "Replace takes the operation off every Part shape not selected"
    );
    assert!(
        d.parts[0].tabs.iter().all(|t| t.op != op),
        "and the Part tabs of the operation go with it"
    );
    assert_eq!(d.act, Some(op));
}

#[test]
fn a_part_defined_by_hand_round_trips_its_tabs_and_links() {
    let mut f = profile_project();
    let mut l = shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, OperationId::from_wire(1));
    l.id = ObjectId::from_wire(2);
    f.data.parts.push(PartDef {
        id: ObjectId::from_wire(3),
        name: "P".into(),
        loops: vec![l],
        tabs: vec![PartTabPt {
            op: OperationId::from_wire(1).unwrap(),
            s: ObjectId::from_wire(2),
            place: patiocnc_core::model::Place::new(1, 0.0),
        }],
        ..PartDef::default()
    });
    f.data.instances.push(PartInstance {
        id: ObjectId::from_wire(4),
        part: ObjectId::from_wire(3),
        x: 100.0,
        y: 80.0,
        ..PartInstance::default()
    });
    f.data.sid = 4;
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    assert_eq!(back, f);
}

//! The plug of an inlay on a sheet ([plan](../docs/plans/sheets.md)): where the commands put it, and compat(L-PROJ-06), how the piece of
//! stock that PutiaCNC gave a plug operation opens as a sheet. What a piece cut is worked out here without the core's code for it.
use patiocnc_core::commands::{self, scripted, sheets as cmd};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Clamp, FingerSpec, ProjectData, ProjectFile, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::persistence::Note;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked;
use patiocnc_core::sheets::{self, plug_stock, PlugPlace};
use patiocnc_core::{joints, load_project_with_report, parts, save_project, shapes, Units};
use serde_json::{json, Value};

const MOVES: [&str; 4] = ["G0", "G1", "G2", "G3"];

/// A 200 × 150 sheet with a pocket at (30, 40), 20 × 10 mm.
fn blank() -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (200.0, 150.0, 12.0);
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(&mut d);
    d
}

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

fn pocket_shape(d: &ProjectData) -> Selection {
    [d.loops[0].id].into()
}

fn op(d: &ProjectData, kind: OpKind) -> OperationId {
    d.ops.iter().find(|o| o.p.kind == kind).unwrap().id
}

/// Moves the shapes of the plug on the drawing.
fn move_plug(d: &mut ProjectData, plug: OperationId, dx: f64, dy: f64) {
    for l in d.loops.iter_mut().filter(|l| l.uses_operation(plug)) {
        shapes::translate(l, dx, dy);
    }
}

fn plug_box(d: &ProjectData) -> [f64; 4] {
    let plug = op(d, OpKind::Plug);
    shapes::bbox_many(d.loops.iter().filter(|l| l.uses_operation(plug))).unwrap()
}

/// An unlinked inlay with its plug as an older version left it on a piece at `at`: where the pocket is on the main stock.
fn unlinked(at: [f64; 2]) -> ProjectData {
    let mut d = blank();
    let sel = pocket_shape(&d);
    assert!(shapes::add_operation(&mut d, &sel, OpKind::Inlay).is_none());
    let plug = op(&d, OpKind::Plug);
    let b = plug_box(&d);
    move_plug(&mut d, plug, at[0] + 30.0 - b[0], at[1] + 40.0 - b[1]);
    d
}

fn piece(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y, "w": 180.0, "h": 120.0, "t": 8.0, "mat": "darkwood", "zr": "c", "zm": "top", "zh": 0.0})
}

/// The file of `d` as PutiaCNC wrote it, with `piece` on its plug operations in turn.
fn old_file(d: &ProjectData, pieces: &[Value]) -> String {
    assert!(d.sheets.is_empty());
    let file = ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut v: Value = serde_json::from_str(&save_project(&file).unwrap()).unwrap();
    (v["app"], v["v"]) = (json!("putia-cnc"), json!(2));
    let ops = v["data"]["ops"].as_array_mut().unwrap();
    let plugs = ops.iter_mut().filter(|o| o["p"]["type"] == "plug");
    for (o, p) in plugs.zip(pieces) {
        o["p"]["piece"] = p.clone();
    }
    v.to_string()
}

fn open(d: &ProjectData, pieces: &[Value]) -> (ProjectData, Vec<Note>) {
    let (f, notes) = load_project_with_report(&old_file(d, pieces)).unwrap();
    // what it opens as is what is saved, and that opens without a word
    let (again, silent) = load_project_with_report(&save_project(&f).unwrap()).unwrap();
    assert_eq!(again.data, f.data);
    assert_eq!(silent, []);
    (f.data, notes)
}

/// The moves of a program, comments left out.
fn motion(lines: &[String]) -> Vec<String> {
    let moves = |l: &&String| MOVES.iter().any(|g| l.starts_with(g));
    lines.iter().filter(moves).cloned().collect()
}

/// What PutiaCNC cut from the piece `p` of operation `plug`: a project with that stock and only the plug's shapes.
fn cut_before(d: &ProjectData, plug: OperationId, p: &Value) -> (Vec<String>, Vec<Clamp>) {
    let n = |k: &str| p[k].as_f64().unwrap();
    let same = p["same"] == true;
    let mut one = d.clone();
    one.sheets.clear();
    one.groups.clear();
    one.loops.retain(|l| l.uses_operation(plug));
    for l in &mut one.loops {
        l.grp = None;
        l.set_operation(Some(plug));
        shapes::translate(l, -n("x"), -n("y"));
    }
    one.stock.t = n("t");
    if !same {
        (one.stock.w, one.stock.h) = (n("w"), n("h"));
        one.stock.zr = p["zr"].as_str().unwrap().into();
        one.stock.zm = p["zm"].as_str().unwrap_or("top").into();
        one.stock.zh = p["zh"].as_f64().unwrap_or(0.0);
        for c in &mut one.clamps {
            (c.x, c.y) = (c.x - n("x"), c.y - n("y"));
        }
    }
    let lines = patiocnc_core::generate(&one, Units::Metric).unwrap().lines;
    (motion(&lines), one.clamps)
}

/// What PutiaCNC cut from the main stock: everything but the plugs.
fn main_before(d: &ProjectData) -> Vec<String> {
    let mut one = d.clone();
    let plug = |id: &OperationId| {
        d.ops
            .iter()
            .any(|o| o.id == *id && o.p.kind == OpKind::Plug)
    };
    one.sheets.clear();
    one.groups.clear();
    one.loops
        .retain(|l| l.ops.is_empty() || !l.ops.iter().all(plug));
    for l in &mut one.loops {
        l.grp = None;
        l.ops.retain(|id| !plug(id));
    }
    motion(&patiocnc_core::generate(&one, Units::Metric).unwrap().lines)
}

/// The moves of every sheet's program, by the number of the sheet.
fn now(d: &ProjectData) -> Vec<(usize, Vec<String>)> {
    (sheets::generate(d, Units::Metric).unwrap().iter())
        .map(|s| (s.index + 1, motion(&s.out.lines)))
        .collect()
}

// ---------- compat(L-PROJ-06) ----------

#[test]
fn a_piece_opens_as_a_sheet_and_cuts_the_same() {
    let clamp = Clamp {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
        height: 20.0,
    };
    for same in [false, true] {
        for at in [[210.0, 0.0], [210.4, -3.25], [-300.0, 20.0]] {
            let mut d = unlinked(at);
            d.clamps.push(clamp.clone());
            let mut p = piece(at[0], at[1]);
            if same {
                p["same"] = true.into();
            }
            let (new, notes) = open(&d, &[p.clone()]);
            assert_eq!(notes, [], "{same} {at:?}");
            let [s] = new.sheets.as_slice() else {
                panic!("one sheet beside the first");
            };
            assert_eq!([s.x, s.y], at.map(f64::round), "where the piece was");
            assert_eq!(s.stock.name, "Plug");
            assert_eq!(new.ops[1].p.sheet, Some(s.id));
            let (plug, clamps) = cut_before(&d, op(&d, OpKind::Plug), &p);
            assert_eq!(now(&new), [(1, main_before(&d)), (2, plug)]);
            // a piece that replaced the main stock had its size, zero and clamps
            if same {
                assert_eq!((s.stock.w, s.stock.h, s.stock.t), (200.0, 150.0, 8.0));
                assert_eq!((s.stock.zr.as_str(), &s.clamps), ("ll", &None));
            } else {
                assert_eq!((s.stock.w, s.stock.h, s.stock.t), (180.0, 120.0, 8.0));
                assert_eq!(
                    (s.stock.zr.as_str(), s.clamps.as_ref()),
                    ("c", Some(&clamps))
                );
            }
            assert_eq!(s.stock.mat, "darkwood");
        }
    }
}

/// Two plugs on pieces drawn at one place were two programs: they get two sheets, and each plug goes along with its own.
#[test]
fn two_pieces_at_one_place_become_two_sheets() {
    let mut d = unlinked([210.0, 0.0]);
    let other = shapes::new_rect([80.0, 20.0], [120.0, 90.0], 0.0, None);
    d.loops.push(other);
    patiocnc_core::ids::normalize(&mut d);
    let sel: Selection = [d.loops.last().unwrap().id].into();
    shapes::add_operation(&mut d, &sel, OpKind::Inlay);
    let second = d.ops[3].id;
    // from beside its pocket to the same piece
    move_plug(&mut d, second, 160.0, 10.0);
    let p = piece(210.0, 0.0);
    let want: Vec<_> = [d.ops[1].id, second]
        .map(|o| cut_before(&d, o, &p).0)
        .into();
    let (new, notes) = open(&d, &[p.clone(), p]);
    assert_eq!(notes, []);
    assert_eq!(new.sheets.len(), 2);
    let got = now(&new);
    assert_eq!(got.len(), 3);
    assert_eq!([&got[1].1, &got[2].1], [&want[0], &want[1]]);
    assert_eq!(got[0].1, main_before(&d));
}

/// Only the plug was cut from its piece, whatever else was drawn over it. Such a shape may not be cut from the sheet, so the sheet goes to
/// a free place; that the shape is not cut from the main stock any more is said by the name of its operation.
#[test]
fn a_shape_over_the_piece_is_not_cut_from_the_sheet_and_is_reported() {
    let mut d = unlinked([210.0, 0.0]);
    let mut over = shapes::new_rect([300.0, 60.0], [330.0, 80.0], 0.0, None);
    over.id = ObjectId::from_wire(70);
    d.loops.push(over);
    shapes::add_operation(&mut d, &[ObjectId::from_wire(70)].into(), OpKind::Pocket);
    d.ops[2].name = "Tray".into();
    let p = piece(210.0, 0.0);
    let (want, _) = cut_before(&d, d.ops[1].id, &p);
    let (new, notes) = open(&d, &[p]);
    assert_eq!(notes, [Note::BesideSheets(vec!["Tray".into()])]);
    assert!(notes[0].to_string().contains("Tray"));
    assert!(new.sheets[0].x > 330.0);
    assert_eq!(now(&new)[1], (2, want));
}

/// One shape cut by the plug and by another operation was cut from both boards.
#[test]
fn a_shape_the_plug_shares_is_cut_from_both() {
    let mut d = blank();
    let sel = pocket_shape(&d);
    shapes::add_operation(&mut d, &sel, OpKind::Inlay);
    let plug = op(&d, OpKind::Plug);
    d.loops.retain(|l| !l.uses_operation(plug));
    d.loops[0].add_operation(plug);
    let p = json!({"x": 0.0, "y": 0.0, "w": 180.0, "h": 120.0, "t": 8.0, "zr": "ll"});
    let (want, _) = cut_before(&d, plug, &p);
    let (new, notes) = open(&d, &[p]);
    assert_eq!(notes, []);
    assert_eq!(now(&new), [(1, main_before(&d)), (2, want)]);
}

#[test]
fn a_plug_that_leaves_its_sheet_is_reported_by_name() {
    let mut d = unlinked([210.0, 0.0]);
    let plug = d.ops[1].id;
    move_plug(&mut d, plug, 0.0, -45.0);
    d.ops[1].name = "Star plug".into();
    let (_, notes) = open(&d, &[piece(210.0, 0.0)]);
    assert_eq!(notes, [Note::PlugsOffSheets(vec!["Star plug".into()])]);
}

#[test]
fn a_piece_no_sheet_can_have_is_reported() {
    for (key, v) in [("w", 0.0), ("t", -1.0), ("h", 1e9)] {
        let mut p = piece(210.0, 0.0);
        p[key] = v.into();
        let (new, notes) = open(&unlinked([210.0, 0.0]), &[p]);
        assert!(new.sheets.is_empty() && new.ops[1].p.sheet.is_none());
        assert!(matches!(notes.as_slice(), [Note::LostBlanks(n)] if n.len() == 1));
    }
}

/// The plug of [`unlinked`] in a group, by layer, or both, however its shapes are held: it goes along with its piece, and what it shares
/// is cut from both boards.
#[test]
fn a_plug_in_groups_or_by_layer_keeps_its_board() {
    for at in [[210.0, 0.0], [0.0, 0.0]] {
        for case in [
            "group",
            "two groups",
            "part in a group",
            "layer",
            "layer in a group",
            "both layers",
        ] {
            let mut d = unlinked(at);
            let (pocket, plug) = (op(&d, OpKind::Inlay), op(&d, OpKind::Plug));
            let mut second = d.loops[1].clone();
            shapes::translate(&mut second, 60.0, 0.0);
            second.id = ObjectId::from_wire(70);
            d.loops.push(second);
            if case == "both layers" {
                // the pocket too: it cut the plug's outlines from the main stock
                d.loops[1].add_operation(pocket);
                d.loops[2].add_operation(pocket);
            }
            let p = piece(at[0], at[1]);
            let (want, _) = cut_before(&d, plug, &p);
            let main = main_before(&d);
            let layer = |d: &mut ProjectData| {
                let l = d.add_layer("Plugs");
                for s in &mut d.loops[1..] {
                    s.lay = Some(l);
                    s.remove_operation(plug);
                }
                d.ops[1].p.layers = vec![l];
                l
            };
            let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
            let group = |d: &mut ProjectData, of: &[ObjectId]| {
                parts::make_part(d, &of.iter().copied().collect(), "G").unwrap();
            };
            match case {
                "group" => group(&mut d, &ids),
                "two groups" => {
                    group(&mut d, &ids[1..2]);
                    group(&mut d, &ids[2..]);
                }
                "part in a group" => group(&mut d, &ids[..2]),
                "layer" => {
                    layer(&mut d);
                }
                "layer in a group" => {
                    layer(&mut d);
                    group(&mut d, &ids);
                }
                _ => {
                    let l = layer(&mut d);
                    for s in &mut d.loops[1..] {
                        s.remove_operation(pocket);
                    }
                    d.ops[0].p.layers = vec![l];
                }
            }
            let (new, notes) = open(&d, &[p]);
            let what = format!("{case} {at:?}");
            // the pocket's share of a plug drawn beside the stock is beside the sheets now, and is said
            let beside = case == "both layers" && at[0] > 0.0;
            assert_eq!(notes.len(), usize::from(beside), "{what}: {notes:?}");
            let got = now(&new);
            assert_eq!(got.len(), 2, "{what}");
            let sorted = |v: &[String]| {
                let mut v = v.to_vec();
                v.sort();
                v
            };
            assert_eq!(sorted(&got[1].1), sorted(&want), "{what}");
            if !beside {
                assert_eq!(sorted(&got[0].1), sorted(&main), "{what}");
            }
        }
    }
}

/// One shape in a group that both the pocket and the plug cut, with the plug's own holding tab.
#[test]
fn a_shape_shared_in_a_group_is_cut_from_both() {
    let mut d = blank();
    let sel = pocket_shape(&d);
    shapes::add_operation(&mut d, &sel, OpKind::Inlay);
    let plug = op(&d, OpKind::Plug);
    d.loops.retain(|l| !l.uses_operation(plug));
    d.loops[0].add_operation(plug);
    let p = json!({"x": 0.0, "y": 0.0, "w": 180.0, "h": 120.0, "t": 8.0, "zr": "ll"});
    let (want, _) = cut_before(&d, plug, &p);
    let main = main_before(&d);
    parts::make_part(&mut d, &sel, "G").unwrap();
    let shape = d.parts[0].loops[0].id;
    d.parts[0].tabs.push(patiocnc_core::model::PartTabPt {
        op: plug,
        s: shape,
        x: 0.0,
        y: 0.0,
    });
    let (new, notes) = open(&d, &[p]);
    assert_eq!(notes, []);
    assert_eq!(now(&new), [(1, main), (2, want)]);
    let [a, b] = new.parts[0].loops.as_slice() else {
        panic!("the shape and the plug's copy");
    };
    assert!(b.uses_operation(plug) && !a.uses_operation(plug));
    assert_eq!(new.parts[0].tabs[0].s, b.id);
}

/// A piece that cannot be read says nothing about what is cut from it: the file is refused, as with any other part of it.
#[test]
fn a_piece_that_cannot_be_read_refuses_the_file() {
    let d = unlinked([210.0, 0.0]);
    let good = piece(210.0, 0.0);
    let mut no_thickness = good.clone();
    no_thickness["t"] = Value::Null;
    for bad in [json!({"x": 0.0}), json!(3), no_thickness] {
        let e = load_project_with_report(&old_file(&d, &[bad])).unwrap_err();
        assert!(e.contains("piece:"), "{e}");
    }
    // on an operation that is no plug it never meant anything
    let mut v: Value = serde_json::from_str(&old_file(&d, &[good])).unwrap();
    v["data"]["ops"][0]["p"]["piece"] = json!({"x": "?"});
    let (f, notes) = load_project_with_report(&v.to_string()).unwrap();
    assert_eq!((f.data.sheets.len(), notes.len()), (1, 0));
}

// ---------- where the plug goes ----------

/// A linked inlay with its plug on a second sheet.
fn inlay() -> (Document, OperationId, OperationId) {
    let mut doc = doc(blank());
    let sel = pocket_shape(doc.data());
    commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
    let (a, b) = (op(doc.data(), OpKind::Inlay), op(doc.data(), OpKind::Plug));
    (doc, a, b)
}

fn put(doc: &mut Document, pocket: OperationId, plug: OperationId, to: &PlugPlace) {
    commands::project::put_plug_on_sheet(doc, pocket, plug, to).unwrap();
}

#[test]
fn a_new_inlay_has_its_plug_in_the_middle_of_a_sheet_of_its_own() {
    let (doc, _, plug) = inlay();
    let d = doc.data();
    let [s] = d.sheets.as_slice() else {
        panic!("one sheet beside the first");
    };
    let Stock { w, h, t, .. } = d.stock;
    assert_eq!((s.stock.w, s.stock.h, s.stock.t), (w, h, t));
    assert_ne!(s.stock.mat, d.stock.mat, "a contrasting wood");
    let b = plug_box(d);
    let middle = [(b[0] + b[2]) / 2.0 - s.x, (b[1] + b[3]) / 2.0 - s.y];
    assert_eq!(middle, [100.0, 75.0]);
    assert_eq!(
        d.ops.iter().find(|o| o.id == plug).unwrap().p.sheet,
        Some(s.id)
    );
}

/// Linked or not: off its sheet the sheet goes with it, one that is used stays, and undo is one step.
#[test]
fn a_plug_goes_from_sheet_to_sheet() {
    for is_linked in [true, false] {
        let (mut doc, pocket, plug) = if is_linked {
            inlay()
        } else {
            let mut d = blank();
            let sel = pocket_shape(&d);
            shapes::add_operation(&mut d, &sel, OpKind::Inlay);
            let (a, b) = (d.ops[0].id, d.ops[1].id);
            (doc(d), a, b)
        };
        put(&mut doc, pocket, plug, &PlugPlace::BesidePocket);
        assert!(doc.data().sheets.is_empty());
        assert_eq!(plug_box(doc.data()), [60.0, 40.0, 80.0, 50.0]);

        let alone = doc.data().clone();
        let own = plug_stock(&alone.stock);
        put(&mut doc, pocket, plug, &PlugPlace::New(own));
        let first = doc.data().sheets[0].clone();
        assert_eq!(doc.data().ops[1].p.sheet, Some(first.id));
        assert_eq!(sheets::jobs(doc.data())[1].data.loops.len(), 1);
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data().sheets, []);
        assert_eq!(doc.data().loops, alone.loops);
        doc.redo(Scope::All).unwrap();
        assert_eq!(doc.data().sheets, std::slice::from_ref(&first));

        // to a new one again: it takes the place of the first, by the same name
        let own = plug_stock(&alone.stock);
        put(&mut doc, pocket, plug, &PlugPlace::New(own));
        let [again] = &doc.data().sheets[..] else {
            panic!("one sheet for the plug");
        };
        assert_ne!(again.id, first.id);
        assert_eq!(again.stock.name, first.stock.name);
        doc.undo(Scope::All).unwrap();

        // to another: the first goes, unless something is cut from it
        let other = cmd::add(&mut doc, ObjectId::NONE).unwrap().value.id;
        put(&mut doc, pocket, plug, &PlugPlace::Sheet(other));
        let ids = |d: &ProjectData| d.sheets.iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(doc.data()), [other]);
        put(&mut doc, pocket, plug, &PlugPlace::Sheet(ObjectId::NONE));
        assert_eq!(doc.data().ops[1].p.sheet, Some(ObjectId::NONE));
        assert_eq!(ids(doc.data()), [other], "not made for a plug, so it stays");
        cmd::remove(&mut doc, other).unwrap();
        let gone =
            commands::project::put_plug_on_sheet(&mut doc, pocket, plug, &PlugPlace::Sheet(other));
        assert!(gone.is_err(), "that sheet is gone");
    }
}

/// On its pocket's own sheet a plug goes beside the pocket, or to the nearest place with room, and never over it.
#[test]
fn a_plug_on_the_sheet_of_its_pocket_keeps_off_the_pocket() {
    // (where the pocket is, and where the plug goes)
    for (at, want) in [
        ([90.0, 70.0], [120.0, 70.0]),
        ([175.0, 70.0], [180.0, 50.0]),
    ] {
        for is_linked in [true, false] {
            let mut d = blank();
            shapes::translate(&mut d.loops[0], at[0] - 30.0, at[1] - 40.0);
            let sel = pocket_shape(&d);
            let mut doc = doc(d);
            if is_linked {
                commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
            } else {
                commands::project::add_inlay(&mut doc, &sel).unwrap();
            }
            let (pocket, plug) = (op(doc.data(), OpKind::Inlay), op(doc.data(), OpKind::Plug));
            put(&mut doc, pocket, plug, &PlugPlace::Sheet(ObjectId::NONE));
            let b = plug_box(doc.data());
            assert_eq!([b[0], b[1]], want, "{is_linked}");
            assert_eq!(now(doc.data()).len(), 1);
        }
    }
}

/// Where no side of the pocket has room for it, the plug stays where it was.
#[test]
fn a_plug_with_no_room_beside_its_pocket_is_refused() {
    for is_linked in [true, false] {
        let mut d = blank();
        (d.stock.w, d.stock.h) = (60.0, 60.0);
        d.loops[0] = shapes::new_rect([10.0, 10.0], [45.0, 50.0], 0.0, None);
        patiocnc_core::ids::normalize(&mut d);
        let sel = pocket_shape(&d);
        let mut doc = doc(d);
        if is_linked {
            commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
        } else {
            commands::project::add_inlay(&mut doc, &sel).unwrap();
        }
        let (pocket, plug) = (op(doc.data(), OpKind::Inlay), op(doc.data(), OpKind::Plug));
        let was = doc.data().clone();
        let to = PlugPlace::Sheet(ObjectId::NONE);
        let e = commands::project::put_plug_on_sheet(&mut doc, pocket, plug, &to).unwrap_err();
        assert!(e.to_string().contains("no room for the plug"), "{e}");
        assert_eq!(doc.data(), &was);
    }
}

/// A plug fits on a smaller sheet when it is not larger than it: it is moved in from the edge.
#[test]
fn a_plug_goes_onto_a_smaller_sheet() {
    let mut d = blank();
    shapes::translate(&mut d.loops[0], 100.0, 60.0);
    let sel = pocket_shape(&d);
    shapes::add_operation(&mut d, &sel, OpKind::Inlay);
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let mut doc = doc(d);
    let small = Stock {
        w: 100.0,
        h: 80.0,
        ..plug_stock(&doc.data().stock)
    };
    put(&mut doc, pocket, plug, &PlugPlace::New(small));
    let (b, s) = (plug_box(doc.data()), doc.data().sheets[0].clone());
    assert_eq!([b[0] - s.x, b[1] - s.y], [80.0, 70.0]);
    assert_eq!(now(doc.data()).len(), 2);
}

/// What the Part editor does with sheets is in the project after Done as it was there, also where the drawing has less room.
#[test]
fn sheets_changed_in_the_part_editor_stay_changed() {
    let mut d = unlinked([60.0, 0.0]);
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    parts::make_part(&mut d, &all, "G").unwrap();
    let inst = d.instances[0].id;
    // where a new sheet would go
    let mut there = shapes::new_rect([300.0, 20.0], [330.0, 40.0], 0.0, None);
    there.id = ObjectId::from_wire(70);
    d.loops.push(there);
    let edit = |d: &mut ProjectData, f: &dyn Fn(&mut ProjectData)| {
        let mut sub = parts::edit_session(d, inst).unwrap();
        f(&mut sub);
        let want = now(&sub);
        assert!(parts::commit_session(d, inst, &sub));
        assert_eq!(now(d), want);
    };
    edit(&mut d, &|sub| {
        let own = plug_stock(&sub.stock);
        shapes::put_plug_on_sheet(sub, pocket, plug, &PlugPlace::New(own)).unwrap();
    });
    assert!(d.sheets[0].x > 330.0, "past the shape outside the group");
    assert_eq!(now(&d).len(), 2);

    let id = d.sheets[0].id;
    edit(&mut d, &|sub| {
        let mut doc = doc(sub.clone());
        let thin = Stock {
            t: 6.0,
            ..sub.sheets[0].stock.clone()
        };
        cmd::set_stock(&mut doc, id, thin).unwrap();
        // what a larger sheet would push away is not in this drawing
        let wide = Stock {
            w: 500.0,
            ..sub.stock.clone()
        };
        let refused = cmd::set_stock(&mut doc, ObjectId::NONE, wide).unwrap_err();
        assert_eq!(refused.to_string(), "Finish editing the group first");
        *sub = doc.data().clone();
    });
    assert_eq!((d.sheets[0].stock.t, d.stock.w), (6.0, 200.0));

    edit(&mut d, &|sub| {
        shapes::put_plug_on_sheet(sub, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    });
    assert_eq!(d.sheets, []);
}

/// The project of an open group: a pocket at the left of the first sheet, its plug and a plate in group "G", and a part right of the
/// sheet, where the next one would go.
fn opened() -> (ProjectData, ObjectId, [OperationId; 2]) {
    let mut d = unlinked([60.0, 0.0]);
    let ops = [d.ops[0].id, d.ops[1].id];
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    parts::make_part(&mut d, &all, "G").unwrap();
    let inst = d.instances[0].id;
    let mut there = shapes::new_rect([300.0, 20.0], [330.0, 40.0], 0.0, None);
    there.id = patiocnc_core::ids::fresh(&mut d);
    d.loops.push(there);
    (d, inst, ops)
}

fn cut_rect(d: &mut ProjectData, op: OperationId, x: f64, y: f64) -> ObjectId {
    let mut l = shapes::new_rect([x, y], [x + 10.0, y + 10.0], 0.0, Some(op));
    l.id = patiocnc_core::ids::fresh(d);
    d.loops.push(l);
    d.loops.last().unwrap().id
}

/// A sheet made while a group is open gets room that is free in the whole project, so closing the group moves nothing: not a group with
/// the inlay and parts on both sheets either, nor a second new sheet or what sticks out of it.
#[test]
fn a_sheet_made_in_the_part_editor_stays_where_it_was_made() {
    let (mut d, inst, [pocket, plug]) = opened();
    let mut sub = parts::edit_session(&d, inst).unwrap();
    let own = plug_stock(&sub.stock);
    shapes::put_plug_on_sheet(&mut sub, pocket, plug, &PlugPlace::New(own)).unwrap();
    let at = sub.sheets[0].x;
    assert!(at > 330.0, "past the shape outside the group");
    // all of the group, with a part at each end of the new sheet
    let parts_there = [at - 2.0, at + 185.0].map(|x| cut_rect(&mut sub, plug, x, 5.0));
    let mut all: Selection = sub.loops.iter().map(|l| l.id).collect();
    all.extend(parts_there);
    parts::make_part(&mut sub, &all, "Inner").unwrap();

    // opened in turn, that group sees the same, and gets a third sheet
    let inner = sub.instances[0].id;
    let mut deeper = parts::edit_session(&sub, inner).unwrap();
    let pocket = [cut_rect(&mut deeper, pocket, 150.0, 80.0)].into();
    let mut deep = doc(deeper);
    commands::project::add_inlay(&mut deep, &pocket).unwrap();
    let mut deeper = deep.data().clone();
    let ops: Vec<OperationId> = deeper.ops.iter().map(|o| o.id).collect();
    let own = PlugPlace::New(plug_stock(&deeper.stock));
    shapes::put_plug_on_sheet(&mut deeper, ops[2], ops[3], &own).unwrap();
    assert_eq!(deeper.sheets.len(), 2);
    let want = now(&deeper);
    assert_eq!(want.len(), 3);
    assert!(parts::commit_session(&mut sub, inner, &deeper));
    assert_eq!((&sub.sheets, now(&sub)), (&deeper.sheets, want.clone()));
    assert!(parts::commit_session(&mut d, inst, &sub));
    assert_eq!((&d.sheets, now(&d)), (&deeper.sheets, want));
}

/// A group that is linked, in an opened group: its copies outside change with it, and a new sheet keeps off them as they are now, a plug
/// too, also in a group opened in that one and after an undo.
#[test]
fn a_sheet_made_in_the_part_editor_keeps_off_linked_copies_that_grew() {
    use commands::{groups, modify, parts as pc};
    let (mut d, _, [pocket, plug]) = opened();
    let mut out = d.ops[0].clone();
    (out.id, out.p.kind) = (OperationId::from_wire(50).unwrap(), OpKind::Outside);
    let cut = out.id;
    d.ops.push(out);
    d.oid = 50;
    let q = cut_rect(&mut d, cut, 20.0, 110.0);
    let q = parts::make_part(&mut d, &[q].into(), "Q").unwrap();
    let held = d.instances.iter().map(|i| i.id).collect();
    let mut m = doc(d);
    // the copy lies right of the shape where the next sheet would go
    groups::duplicate_linked(&mut m, &[q].into(), [320.0, 0.0]).unwrap();
    groups::group(&mut m, &held).unwrap();
    let outer = m.data().instances.iter().map(|i| i.id).max().unwrap();

    let mut p = m.session(parts::edit_session(m.data(), outer).unwrap());
    let mut s = p.session(parts::edit_session(p.data(), q).unwrap());
    let far = shapes::new_rect([170.0, 110.0], [180.0, 120.0], 0.0, Some(cut));
    modify::add_shape(&mut s, far).unwrap();
    pc::commit_session(&mut p, q, "Q", s.data()).unwrap();
    let place = |p: &ProjectData| {
        let mut p = p.clone();
        let own = PlugPlace::New(plug_stock(&p.stock));
        shapes::put_plug_on_sheet(&mut p, pocket, plug, &own).unwrap();
        p
    };
    let made = place(p.data());
    assert!(made.sheets[0].x > 500.0, "{}", made.sheets[0].x);
    // a group beside it, opened in the opened one, knows it as well
    let other = (p.data().instances.iter().find(|i| i.id != q)).unwrap().id;
    let deeper = parts::edit_session(p.data(), other).unwrap();
    assert_eq!(place(&deeper).sheets[0].x, made.sheets[0].x);

    let want = now(&made);
    let mut done = m.data().clone();
    assert!(parts::commit_session(&mut done, outer, &made));
    assert_eq!((&done.sheets, now(&done)), (&made.sheets, want));

    p.undo(Scope::All).unwrap();
    let x = place(p.data()).sheets[0].x;
    assert!(x > 350.0 && x < 500.0, "as it was: {x}");
}

/// An opened group does not show the parts of others, but its plug keeps off them on a sheet that is there, and the sheet that it leaves
/// stays when they are cut from it.
#[test]
fn a_plug_in_an_opened_group_minds_what_is_outside() {
    let (mut d, inst, [pocket, plug]) = opened();
    let own = plug_stock(&d.stock);
    let id = cmd_add(&mut d, own);
    let s = d.sheets[0].clone();
    for (x, y) in [(35.0, 45.0), (150.0, 100.0)] {
        cut_rect(&mut d, pocket, s.x + x, s.y + y);
    }
    let mut sub = parts::edit_session(&d, inst).unwrap();
    shapes::put_plug_on_sheet(&mut sub, pocket, plug, &PlugPlace::Sheet(id)).unwrap();
    assert!(parts::commit_session(&mut d, inst, &sub));
    let boxes: Vec<[f64; 4]> = (patiocnc_core::expand::for_cutting(&d).data.loops.iter())
        .filter_map(shapes::bbox)
        .filter(|b| b[0] >= s.x)
        .collect();
    assert_eq!(boxes.len(), 3);
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[..i] {
            let apart = a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3];
            assert!(apart, "{a:?} {b:?}");
        }
    }

    let before = now(&d).len();
    let mut sub = parts::edit_session(&d, inst).unwrap();
    shapes::put_plug_on_sheet(&mut sub, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    assert_eq!(sub.sheets.len(), 1, "others are cut from it");
    assert!(parts::commit_session(&mut d, inst, &sub));
    assert_eq!((d.sheets.len(), now(&d).len(), before), (1, 2, 2));
}

/// A sheet of `stock` in the first free place.
fn cmd_add(d: &mut ProjectData, stock: Stock) -> ObjectId {
    let mut doc = doc(d.clone());
    let id = cmd::add(&mut doc, ObjectId::NONE).unwrap().value.id;
    cmd::set_stock(&mut doc, id, stock).unwrap();
    *d = doc.data().clone();
    id
}

/// A thickness typed in the Part editor reaches the finger joints outside the Part, as one typed outside it does.
#[test]
fn a_thickness_from_the_part_editor_reaches_the_other_finger_joints() {
    let mut d = unlinked([60.0, 0.0]);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    parts::make_part(&mut d, &all, "G").unwrap();
    let inst = d.instances[0].id;
    let spec = FingerSpec {
        id: 1,
        edges: [1, 0, 0, 0],
        width: 10.0,
        clearance: 0.0,
        depth: 12.0,
        dog: None,
        undercut: None,
    };
    let (made, _) = joints::make_fingers([20.0, 80.0, 100.0, 120.0], &spec, None).unwrap();
    d.loops.extend(made);
    patiocnc_core::ids::normalize(&mut d);
    let thin = Stock {
        t: 6.0,
        ..d.stock.clone()
    };
    let mut outside = doc(d.clone());
    cmd::set_stock(&mut outside, ObjectId::NONE, thin.clone()).unwrap();
    let depth = |d: &ProjectData| d.loops.iter().find_map(|l| l.fj.as_ref().map(|f| f.depth));
    assert_eq!((depth(&d), depth(outside.data())), (Some(12.0), Some(6.0)));

    let mut session = doc(parts::edit_session(&d, inst).unwrap());
    cmd::set_stock(&mut session, ObjectId::NONE, thin).unwrap();
    let mut done = doc(d);
    let sub = session.data().clone();
    commands::parts::commit_session(&mut done, inst, "G", &sub).unwrap();
    assert_eq!(done.data().loops, outside.data().loops);
    assert_eq!(done.data().stock.t, 6.0);
}

/// The setup sheet counts the shapes of an operation on whatever sheet they lie.
#[test]
fn the_setup_sheet_counts_the_plugs_shapes() {
    let (doc, _, _) = inlay();
    let d = doc.data();
    let parts = sheets::generate(d, Units::Metric).unwrap();
    let info = patiocnc_core::setupsheet::SheetInfo {
        version: "test".into(),
    };
    let html = patiocnc_core::setupsheet::html(d, &parts, Units::Metric, &info, "Inlay");
    let rows: Vec<&str> = (html.split("<tr>"))
        .filter(|r| r.contains("Inlay plug"))
        .collect();
    // the first page says on which sheet, the second sheet's own page only what it cuts
    let [job, own] = rows[..] else {
        panic!("{rows:?}")
    };
    assert!(job.contains("Inlay plug</td><td>2</td><td>1</td>"), "{job}");
    assert!(own.contains("Inlay plug</td><td>1</td>"), "{own}");
}

#[test]
fn a_sheet_that_is_used_stays_when_its_plug_goes() {
    let (mut doc, pocket, plug) = inlay();
    let s = doc.data().sheets[0].clone();
    scripted::run(&mut doc, None, |d| {
        let r = shapes::new_rect([s.x + 5.0, 5.0], [s.x + 15.0, 15.0], 0.0, Some(pocket));
        d.loops.push(r);
        d.ops[0].p.kind = OpKind::Pocket;
    })
    .unwrap();
    // (the pocket is no inlay any more, so only the plug's operation is taken away)
    scripted::run(&mut doc, None, |d| {
        shapes::remove_operation(d, plug);
    })
    .unwrap();
    assert_eq!(doc.data().sheets, [s]);
}

#[test]
fn deleting_the_plugs_operation_takes_its_sheet_along() {
    let (mut doc, _, plug) = inlay();
    scripted::run(&mut doc, None, |d| {
        shapes::remove_operation(d, plug);
    })
    .unwrap();
    assert!(doc.data().sheets.is_empty());
}

/// The plug stays where it is drawn when its sheet, or the sheet of its pocket, is taken away; it follows a sheet that gets another size.
#[test]
fn a_linked_plug_when_sheets_change() {
    let (doc, _, plug) = inlay();
    let on = |doc: &Document| {
        let d = doc.data();
        assert_eq!(linked::check_cutting(d), Ok(()));
        (
            plug_box(d),
            d.ops.iter().find(|o| o.id == plug).unwrap().p.sheet,
        )
    };
    let s = doc.data().sheets[0].clone();
    let (was, _) = on(&doc);

    let mut resized = Document::new(doc.file().clone(), String::new());
    let wide = Stock {
        w: 260.0,
        ..resized.data().stock.clone()
    };
    cmd::set_stock(&mut resized, ObjectId::NONE, wide).unwrap();
    let by = resized.data().sheets[0].x - s.x;
    assert!(by > 0.0);
    let moved = [was[0] + by, was[1], was[2] + by, was[3]];
    assert_eq!(on(&resized), (moved, Some(s.id)));

    let mut without = Document::new(doc.file().clone(), String::new());
    cmd::remove(&mut without, s.id).unwrap();
    assert_eq!(on(&without), (was, None));

    // the first goes and the plug's becomes the first, at the drawing's corner
    let mut promoted = Document::new(doc.file().clone(), String::new());
    cmd::remove(&mut promoted, ObjectId::NONE).unwrap();
    assert!(promoted.data().sheets.is_empty());
    let there = [was[0] - s.x, was[1] - s.y, was[2] - s.x, was[3] - s.y];
    assert_eq!(on(&promoted), (there, Some(ObjectId::NONE)));
}

/// The names of the files and what the programs call their sheets.
#[test]
fn the_files_and_programs_name_the_sheets() {
    let (mut doc, _, _) = inlay();
    let id = doc.data().sheets[0].id;
    cmd::rename(&mut doc, id, "Star, dark (oak) 2").unwrap();
    let d = doc.data();
    let suffix = |k| sheets::file_suffix(d, k);
    assert_eq!(
        [suffix(0), suffix(1)],
        ["-sheet-1", "-sheet-2-star-dark-oak-2"]
    );
    let out = sheets::generate(d, Units::Metric).unwrap();
    let says = |k: usize, t: &str| out[k].out.lines.iter().any(|l| l.contains(t));
    assert!(says(0, "Sheet 1: 200 x 150 x 12 mm"));
    assert!(says(1, "Sheet 2 Star dark oak 2: 200 x 150 x 12 mm"));
    for o in &out {
        assert!(o.out.lines.iter().all(|l| l.is_ascii()));
        assert!(o.out.lines.iter().filter(|l| l.contains("Zero:")).count() == 1);
    }
    let one = blank();
    assert_eq!(sheets::file_suffix(&one, 0), "");
}

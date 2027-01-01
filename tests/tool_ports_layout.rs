//! Ext 4b: Nest on the stock, Finger joint and Box as registered tools (E2). Each plan commits the same project, selection and
//! undo label as the GUI's own code did before the registry (kept here as the reference, on the core commands it called);
//! the preview equals the commit, and what the windows said is now the plan's notes.
use patiocnc_core::commands::generate::add_box;
use patiocnc_core::commands::modify::{nest as nest_command, Placement};
use patiocnc_core::commands::{parts, tools::commit};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::joints::{self, BoxSpec, Edge, Relief};
use patiocnc_core::model::{FingerSpec, LoopData, Operation, Points, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::{
    boxes, corners, find, fingers, fit_joints, nest, ShapeTool, ToolContext, ToolPlan, Unavailable,
};

fn with_id(mut l: LoopData, id: u64) -> LoopData {
    l.id = ObjectId::from_wire(id);
    l
}

fn document(f: ProjectFile, sel: &[u64]) -> Document {
    let mut doc = Document::new(f, String::new());
    doc.set_selection(sel.iter().map(|&i| ObjectId::from_wire(i)).collect());
    doc
}

fn values(t: &dyn ShapeTool, set: &[(&str, FieldValue)]) -> Values {
    let mut v = Values::defaults(t.descriptor().fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default()).unwrap();
    }
    v
}

/// Field values to set.
type Form = Vec<(&'static str, FieldValue)>;

fn choice(k: &'static str) -> FieldValue {
    FieldValue::Choice(k)
}

fn flag(b: bool) -> FieldValue {
    FieldValue::Bool(b)
}

fn len(v: f64) -> FieldValue {
    FieldValue::Length(v)
}

/// Plans `t` on `d`, checks that the preview is what the commit writes, commits, and returns the plan.
fn run(d: &mut Document, t: &dyn ShapeTool, v: &Values) -> ToolPlan {
    let p = t.plan(&ToolContext::of(d), v).unwrap();
    let (after, after_sel) = p.preview(d.data());
    commit(d, &p).unwrap();
    assert_eq!(d.data(), &after, "the preview is what Apply writes");
    assert_eq!(d.selection(), &after_sel);
    p
}

// ------------------------------------------------------------------------------------------------------------- Nest

/// Stock 100 × 60 with a clamp; 1–3: rectangles; 4: a frame (5 is its hole, cut right through by operation 1); 6: a small
/// square that fits the hole; 7: an open line.
fn nest_file() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 100.0;
    d.stock.h = 60.0;
    d.stock.t = 6.0;
    let tool = d.tools[0].id.clone();
    let mut p = shapes::default_op_params(&tool);
    p.kind = OpKind::Inside;
    p.depth = 6.0;
    d.ops.push(Operation {
        id: OperationId::from_wire(1).expect("non-zero"),
        name: String::new(),
        p,
    });
    d.oid = 1;
    d.clamps.push(patiocnc_core::model::Clamp {
        x: 45.0,
        y: 0.0,
        w: 10.0,
        h: 8.0,
        height: 20.0,
    });
    let line = shapes::new_poly(&[[0.0, 0.0], [5.0, 3.0]], false, None).expect("a line");
    d.loops = vec![
        with_id(shapes::new_rect([70.0, 40.0], [90.0, 55.0], 0.0, None), 1),
        with_id(shapes::new_rect([10.0, 10.0], [40.0, 20.0], 0.0, None), 2),
        with_id(shapes::new_rect([50.0, 5.0], [60.0, 50.0], 0.0, None), 3),
        with_id(shapes::new_rect([0.0, 30.0], [30.0, 58.0], 0.0, None), 4),
        with_id(
            shapes::new_rect([4.0, 34.0], [26.0, 54.0], 0.0, OperationId::from_wire(1)),
            5,
        ),
        with_id(shapes::new_rect([60.0, 0.0], [70.0, 10.0], 0.0, None), 6),
        with_id(line, 7),
    ];
    patiocnc_core::ids::normalize(d);
    f
}

/// Nest as the GUI ran it before the registry (`App::nest_selection`), on `commands::modify::nest`.
fn old_nest(
    doc: &mut Document,
    gap: f64,
    margin: f64,
    turn: bool,
    shape: bool,
    step: f64,
    holes: bool,
) -> Option<String> {
    let mut units = patiocnc_core::tools::align::units(doc.data(), doc.selection());
    // changed since: the loose hole (5) moves with the frame it lies in (4)
    let of = |id: u64| {
        units
            .iter()
            .position(|u| u.contains(&ObjectId::from_wire(id)))
    };
    if let (Some(frame), Some(hole)) = (of(4), of(5)) {
        let hole = units[hole].clone();
        units[frame].extend(&hole);
        units.retain(|u| *u != hole);
    }
    let d = doc.data().clone();
    let boxes: Vec<[f64; 4]> = units
        .iter()
        .filter_map(|u| patiocnc_core::parts::selection_bbox(&d, &u.iter().copied().collect()))
        .collect();
    if boxes.len() != units.len() {
        return Some("Nothing to nest.".into());
    }
    let m = margin.max(0.0);
    let sheet = [m, m, d.stock.w - m, d.stock.h - m];
    let clamps: Vec<[f64; 4]> = d
        .clamps
        .iter()
        .map(|c| [c.x, c.y, c.x + c.w, c.y + c.h])
        .collect();
    let (moves, left_out): (Vec<(usize, f64, f64, f64)>, usize) = if shape {
        let parts: Vec<patiocnc_core::nest::Part> = units
            .iter()
            .zip(&boxes)
            .map(|(u, b)| {
                let ls: Vec<&LoopData> = d.loops.iter().filter(|l| u.contains(&l.id)).collect();
                let closed: Vec<usize> = (0..ls.len())
                    .filter(|&k| ls[k].closed() && ls[k].pts.len() >= 6)
                    .collect();
                let mut part = patiocnc_core::nest::Part::default();
                for (k, l) in ls.iter().enumerate() {
                    if !closed.contains(&k) {
                        // changed since: a box around it, which did not turn with it
                        part.outline.push(shapes::points(l));
                        continue;
                    }
                    let p0 = shapes::points(l)[0];
                    let depth = closed
                        .iter()
                        .filter(|&&j| j != k && shapes::point_in_loop(ls[j], p0))
                        .count();
                    let poly = shapes::points(l);
                    if depth == 0 {
                        part.outline.push(poly);
                    } else if depth % 2 == 1 {
                        let through = holes
                            && d.ops.iter().any(|o| {
                                l.uses_operation(o.id)
                                    && o.p.kind == OpKind::Inside
                                    && o.p.depth >= d.stock.t - 1e-6
                            });
                        if through {
                            part.holes.push(poly);
                        }
                    } else if holes {
                        part.islands.push(poly);
                    }
                }
                let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let mv = |ps: &Vec<patiocnc_core::nest::Poly>| -> Vec<patiocnc_core::nest::Poly> {
                    ps.iter()
                        .map(|p| p.iter().map(|q| [q[0] - c[0], q[1] - c[1]]).collect())
                        .collect()
                };
                patiocnc_core::nest::Part {
                    outline: mv(&part.outline),
                    holes: mv(&part.holes),
                    islands: mv(&part.islands),
                }
            })
            .collect();
        let step = step.clamp(5.0, 180.0);
        let angles: Vec<f64> = if turn {
            (0..(360.0 / step).floor() as usize)
                .map(|k| k as f64 * step)
                .collect()
        } else {
            vec![0.0]
        };
        let blocked: Vec<_> = clamps
            .iter()
            .map(|&c| patiocnc_core::nest::Part::from_box(c))
            .collect();
        let r = patiocnc_core::nest::pack(&patiocnc_core::nest::Problem {
            parts: &parts,
            sheet,
            gap,
            angles: &angles,
            blocked: &blocked,
        });
        (
            r.placed
                .iter()
                .map(|p| (p.item, p.angle, p.x, p.y))
                .collect(),
            r.left_out.len(),
        )
    } else {
        let dims: Vec<(f64, f64)> = boxes.iter().map(|b| (b[2] - b[0], b[3] - b[1])).collect();
        let r = patiocnc_core::nest::nest(&dims, sheet, gap, turn, &clamps);
        (
            r.placed
                .iter()
                .map(|p| (p.item, if p.turned { 90.0 } else { 0.0 }, p.x, p.y))
                .collect(),
            r.left_out.len(),
        )
    };
    if moves.is_empty() {
        return Some("None fits".into());
    }
    let moves: Vec<Placement> = moves
        .iter()
        .map(|&(item, angle, x, y)| Placement {
            unit: units[item].iter().copied().collect(),
            bbox: boxes[item],
            angle,
            at: [x, y],
        })
        .collect();
    nest_command(doc, &moves).unwrap();
    (left_out > 0).then(|| format!("{left_out} left out"))
}

#[test]
fn nest_equals_the_command_before_the_registry() {
    let all = [1, 2, 3, 4, 5, 6, 7];
    // (gap, margin, outlines, holes, step or turn)
    let cases: [(f64, f64, bool, bool, &'static str, bool); 6] = [
        (4.0, 2.0, true, true, nest::STEP_90, true),
        (4.0, 2.0, true, false, nest::STEP_NONE, false),
        (2.0, 1.0, true, true, nest::STEP_45, true),
        (3.0, 3.0, false, true, nest::STEP_90, false),
        (3.0, 3.0, false, true, nest::STEP_90, true),
        (6.0, 3.0, true, true, nest::STEP_15, true),
    ];
    let base = nest_file();
    for (gap, margin, outlines, holes, step, turn) in cases {
        let mut old = document(base.clone(), &all);
        let deg: f64 = match step {
            nest::STEP_NONE => 0.0,
            s => s.parse().unwrap(),
        };
        let old_turn = if outlines { deg > 0.0 } else { turn };
        let said = old_nest(
            &mut old,
            gap,
            margin,
            old_turn,
            outlines,
            deg.max(5.0),
            holes,
        );
        let mut new = document(base.clone(), &all);
        let v = values(
            &nest::NEST,
            &[
                (nest::GAP, len(gap)),
                (nest::MARGIN, len(margin)),
                (nest::OUTLINES, flag(outlines)),
                (nest::HOLES, flag(holes)),
                (nest::STEP, choice(step)),
                (nest::TURN, flag(turn)),
            ],
        );
        let p = run(&mut new, &nest::NEST, &v);
        // the one difference: what did not fit goes beside the stock when a nested part takes its place
        let mut aside = 0;
        for (a, b) in old.data().loops.iter().zip(&new.data().loops) {
            if a != b {
                assert!(shapes::bbox(b).unwrap()[0] >= base.data.stock.w, "{b:?}");
                aside += 1;
            }
        }
        assert_eq!(old.selection(), new.selection());
        assert_eq!(new.history().undo_len(), 1);
        assert_ne!(new.data().loops, base.data.loops, "the parts moved");
        assert_eq!(aside > 0, p.note_ids().contains(&nest::PUT_ASIDE));
        assert_eq!(said.is_some(), !p.note_ids().is_empty(), "{said:?}");
        assert_eq!(new.history().undo_label(0), "Nest shapes");
    }
}

/// The boxes of the shapes of `d`, by id.
fn boxes_of(d: &Document) -> Vec<(u64, [f64; 4])> {
    let b = |l| shapes::bbox(l).unwrap();
    d.data().loops.iter().map(|l| (l.id.get(), b(l))).collect()
}

/// Rectangles `[x0, y0, x1, y1]` on stock `w` by `h` by 6, ids from 1; an Inside (1) and an Outside (2) operation, 6 deep.
fn plates(w: f64, h: f64, rects: &[[f64; 4]]) -> ProjectFile {
    let mut f = nest_file();
    let d = &mut f.data;
    (d.stock.w, d.stock.h) = (w, h);
    d.clamps.clear();
    let mut outside = d.ops[0].clone();
    outside.id = OperationId::from_wire(2).expect("non-zero");
    outside.p.kind = OpKind::Outside;
    d.ops.push(outside);
    d.oid = 2;
    d.loops = rects
        .iter()
        .zip(1..)
        .map(|(r, id)| with_id(shapes::new_rect([r[0], r[1]], [r[2], r[3]], 0.0, None), id))
        .collect();
    patiocnc_core::ids::normalize(d);
    f
}

#[test]
fn nest_keeps_clear_of_what_is_not_selected_unless_told_not_to() {
    // 1 lies in the lower left corner and is not selected
    let file = plates(
        100.0,
        60.0,
        &[[3.0, 3.0, 43.0, 43.0], [60.0, 30.0, 80.0, 45.0]],
    );
    for outlines in [true, false] {
        let mut d = document(file.clone(), &[2]);
        let v = [(nest::OUTLINES, flag(outlines))];
        run(&mut d, &nest::NEST, &values(&nest::NEST, &v));
        let b = boxes_of(&d);
        assert_eq!(b[0].1, [3.0, 3.0, 43.0, 43.0], "what is not selected stays");
        assert!(
            b[1].1[0] >= 49.0 - 1e-6 && b[1].1[0] < 49.1,
            "beside it, at the gap: {b:?}"
        );
        let mut d = document(file.clone(), &[2]);
        let v = [(nest::OUTLINES, flag(outlines)), (nest::CLEAR, flag(false))];
        run(&mut d, &nest::NEST, &values(&nest::NEST, &v));
        assert_eq!(boxes_of(&d)[1].1[..2], [3.0, 3.0], "on top of it, as asked");
    }
}

#[test]
fn nest_puts_what_does_not_fit_aside_only_when_its_place_is_taken() {
    // room for one of the two big ones: they lie on each other, so the other one goes beside the stock
    let big = [5.0, 5.0, 85.0, 50.0];
    let mut d = document(plates(100.0, 60.0, &[big, big]), &[1, 2]);
    let p = run(&mut d, &nest::NEST, &values(&nest::NEST, &[]));
    assert_eq!(p.note_ids(), [nest::PUT_ASIDE]);
    let b = boxes_of(&d);
    assert_eq!(b[0].1[..2], [3.0, 3.0]);
    assert!(b[1].1[0] >= 100.0, "beside the stock: {b:?}");
    // one that is out of the way already stays there
    let far = [200.0, 5.0, 280.0, 50.0];
    let mut d = document(plates(100.0, 60.0, &[big, far]), &[1, 2]);
    let p = run(&mut d, &nest::NEST, &values(&nest::NEST, &[]));
    assert_eq!(p.note_ids(), [nest::LEFT_OUT]);
    assert_eq!(boxes_of(&d)[1].1, far);
}

#[test]
fn nest_uses_a_hole_that_the_outside_profile_of_the_part_cuts() {
    // a plate as large as the room there is, with a hole; both in one group
    let rects = [
        [3.0, 3.0, 97.0, 57.0],
        [20.0, 10.0, 70.0, 50.0],
        [200.0, 0.0, 220.0, 20.0],
    ];
    for (ops, fits) in [
        ([2, 2], true),
        ([2, 1], true),
        ([2, 0], false),
        ([0, 2], false),
    ] {
        let mut f = plates(100.0, 60.0, &rects);
        for (l, op) in f.data.loops.iter_mut().zip(ops) {
            l.ops = OperationId::from_wire(op).into_iter().collect();
        }
        let mut d = document(f, &[]);
        let plate = [1, 2].map(ObjectId::from_wire).into();
        let plate = parts::make_part(&mut d, &plate).unwrap().value.unwrap();
        d.set_selection([plate, ObjectId::from_wire(3)].into());
        run(&mut d, &nest::NEST, &values(&nest::NEST, &[]));
        let placed = patiocnc_core::parts::placed_shapes(d.data(), |_| true);
        let hole = placed.iter().find(|(_, l)| l.id.get() == 2).unwrap();
        let (hole, small) = (shapes::bbox(&hole.1).unwrap(), boxes_of(&d)[0].1);
        let inside = small[0] >= hole[0] + 6.0 - 1e-6
            && small[1] >= hole[1] + 6.0 - 1e-6
            && small[2] <= hole[2] - 6.0 + 1e-6
            && small[3] <= hole[3] - 6.0 + 1e-6;
        assert_eq!(inside, fits, "operations {ops:?}: {small:?} in {hole:?}");
    }
}

#[test]
fn nest_with_half_turns_keeps_the_grain() {
    // upright strips that would only all fit lying down
    let strip = [0.0, 0.0, 10.0, 50.0];
    let mut d = document(plates(60.0, 60.0, &[strip; 5]), &[1, 2, 3, 4, 5]);
    let v = values(&nest::NEST, &[(nest::STEP, choice(nest::STEP_180))]);
    run(&mut d, &nest::NEST, &v);
    let upright = |b: &[f64; 4]| (b[3] - b[1] - 50.0).abs() < 1e-6;
    assert!(boxes_of(&d).iter().all(|(_, b)| upright(b)));
}

#[test]
fn nest_says_why_nothing_moves_and_refuses_a_locked_selection() {
    let mut d = document(nest_file(), &[1]);
    let v = values(&nest::NEST, &[(nest::MARGIN, len(40.0))]);
    let p = nest::NEST.plan(&ToolContext::of(&d), &v).unwrap();
    assert!(p.edits.is_empty() && p.note_ids() == [nest::NO_ROOM]);
    // a part bigger than the stock stays where it is
    let mut f = nest_file();
    f.data.loops.push(with_id(
        shapes::new_rect([0.0, 0.0], [300.0, 10.0], 0.0, None),
        9,
    ));
    let mut big = document(f, &[9]);
    let p = nest::NEST
        .plan(&ToolContext::of(&big), &values(&nest::NEST, &[]))
        .unwrap();
    assert!(p.edits.is_empty() && p.note_ids() == [nest::NONE_FITS, nest::TOO_LARGE]);
    assert!(commit(&mut big, &p).is_ok());
    assert_eq!(big.history().undo_len(), 0);
    // nothing selected keeps the window shut; a locked shape is refused in it
    d.set_selection(Default::default());
    assert_eq!(
        nest::NEST.available(&ToolContext::of(&d)),
        Err(Unavailable::NoSelection)
    );
    let mut f = nest_file();
    f.data.loops[0].lock = true;
    let locked = document(f, &[1]);
    assert!(matches!(
        nest::NEST.available(&ToolContext::of(&locked)),
        Err(Unavailable::Refused(_))
    ));
    // the selection stays, and undo puts the parts back
    let mut d = document(nest_file(), &[1, 2, 3]);
    let before = d.data().clone();
    run(&mut d, &nest::NEST, &values(&nest::NEST, &[]));
    assert_eq!(d.selection().len(), 3);
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data(), &before);
}

// ------------------------------------------------------------------------------------------------------ Finger joint

/// Stock 3 thick; 1: a rectangle in operation 1 (its cutter is the project's first tool); 2: a circle; 3: a rectangle too
/// small for 6 mm fingers.
fn finger_file() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.t = 3.0;
    let tool = d.tools[0].id.clone();
    d.ops.push(Operation {
        id: OperationId::from_wire(1).expect("non-zero"),
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    d.oid = 1;
    d.loops = vec![
        with_id(
            shapes::new_rect([10.0, 20.0], [70.0, 60.0], 0.0, OperationId::from_wire(1)),
            1,
        ),
        with_id(shapes::new_circle([100.0, 100.0], 3.0, None), 2),
        with_id(shapes::new_rect([0.0, 100.0], [60.0, 105.0], 0.0, None), 3),
    ];
    patiocnc_core::ids::normalize(d);
    f
}

/// The outline of each selected rectangle of `doc` with fingers, by its id.
fn with_fingers(
    doc: &Document,
    edges: [Edge; 4],
    width: f64,
    clearance: f64,
    dog: Option<f64>,
    undercut: f64,
) -> Vec<LoopData> {
    let d = doc.data();
    let depth = d.stock.t;
    let idx: Vec<usize> = patiocnc_core::ids::positions(d, doc.selection())
        .into_iter()
        .filter(|&i| d.loops[i].rc.is_some() && d.loops[i].closed())
        .collect();
    let next = d
        .loops
        .iter()
        .filter_map(|l| l.fj.as_ref().map(|s| s.id))
        .max()
        .unwrap_or(0);
    let mut made = vec![];
    for (k, i) in idx.into_iter().enumerate() {
        let l = &d.loops[i];
        let bx = shapes::bbox(l).unwrap();
        let spec = FingerSpec {
            id: next + 1 + k as i64,
            edges: edges.map(Edge::code),
            width,
            clearance,
            depth,
            dog,
            undercut: (dog.is_some() && undercut > 0.0).then_some(undercut),
        };
        let (mut ls, _) = joints::make_fingers(bx, &spec, l.first_operation()).unwrap();
        assert_eq!(ls.len(), 1);
        let plate = ls.remove(0);
        // the shape goes on, whatever its outline is
        made.push(LoopData {
            pts: plate.pts,
            fj: plate.fj,
            rc: None,
            ..l.clone()
        });
    }
    made
}

#[test]
fn finger_joint_cuts_the_fingers_into_the_selected_rectangles() {
    let dia = corners::operation_dia(&finger_file().data, &[ObjectId::from_wire(1)].into())
        .expect("the operation's cutter");
    let tabs_slots = [
        (fingers::BOTTOM, choice(fingers::TABS)),
        (fingers::TOP, choice(fingers::SLOTS)),
        (fingers::WIDTH, len(8.0)),
    ];
    // (form, edges, width, dogbone diameter, undercut)
    let cases: Vec<(Form, [Edge; 4], Option<f64>, f64)> = vec![
        (
            vec![],
            [Edge::Tabs, Edge::Flat, Edge::Flat, Edge::Flat],
            None,
            0.0,
        ),
        (
            tabs_slots.to_vec(),
            [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
            None,
            0.0,
        ),
        (
            [tabs_slots.as_slice(), &[(fingers::DOGBONE, flag(true))]].concat(),
            [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
            Some(dia),
            0.0,
        ),
        (
            [
                tabs_slots.as_slice(),
                &[
                    (fingers::DOGBONE, flag(true)),
                    (fingers::CUTTER, choice(corners::FROM_SIZE)),
                    (fingers::DIAMETER, len(2.0)),
                    (fingers::UNDERCUT, len(0.1)),
                ],
            ]
            .concat(),
            [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
            Some(2.0),
            0.1,
        ),
    ];
    let base = finger_file();
    for (set, edges, dog, undercut) in cases {
        let width = match set.iter().find(|(k, _)| *k == fingers::WIDTH) {
            Some((_, FieldValue::Length(w))) => *w,
            _ => 10.0,
        };
        let mut new = document(base.clone(), &[1, 2]);
        let made = with_fingers(&new, edges, width, 0.05, dog, undercut);
        let mut want = new.data().clone();
        let cut: Vec<ObjectId> = made.iter().map(|l| l.id).collect();
        let undo = new.history().undo_len();
        for l in made {
            let i = want.loops.iter().position(|x| x.id == l.id).unwrap();
            want.loops[i] = l;
        }
        let p = run(
            &mut new,
            &fingers::FINGERS,
            &values(&fingers::FINGERS, &set),
        );
        // (which points have a number is no part of what the tool draws)
        let mut got = new.data().clone();
        for l in want.loops.iter_mut().chain(&mut got.loops) {
            l.pts = Points::new(l.pts.to_vec());
        }
        assert_eq!(got, want);
        assert!(new.selection().iter().eq(&cut), "{:?}", new.selection());
        assert_eq!(new.history().undo_len(), undo + 1);
        assert_eq!(p.note_ids(), [fingers::MADE]);
        assert!(!p.warns());
        assert_eq!(new.history().undo_label(0), "Finger joints");
    }
}

#[test]
fn finger_joint_needs_a_rectangle_and_says_what_does_not_fit() {
    let d = document(finger_file(), &[2]);
    assert_eq!(
        fingers::FINGERS.available(&ToolContext::of(&d)),
        Err(Unavailable::Needs("Select a rectangle"))
    );
    let d = document(finger_file(), &[1]);
    let flat = values(
        &fingers::FINGERS,
        &[(fingers::BOTTOM, choice(fingers::FLAT))],
    );
    let p = fingers::FINGERS.plan(&ToolContext::of(&d), &flat).unwrap();
    assert!(p.edits.is_empty() && p.note_ids() == [fingers::ALL_FLAT]);
    let d = document(finger_file(), &[3]);
    let v = values(&fingers::FINGERS, &[(fingers::WIDTH, len(6.0))]);
    let p = fingers::FINGERS.plan(&ToolContext::of(&d), &v).unwrap();
    assert!(p.edits.is_empty() && p.note_ids() == [fingers::NO_FIT]);
    // the typed size stands in for a shape in no operation, and says so
    let mut f = finger_file();
    f.data.loops[0].ops.clear();
    let d = document(f, &[1]);
    let v = values(&fingers::FINGERS, &[(fingers::DOGBONE, flag(true))]);
    let p = fingers::FINGERS.plan(&ToolContext::of(&d), &v).unwrap();
    assert!(
        p.note_ids().contains(&fingers::NO_CUTTER),
        "{:?}",
        p.note_ids()
    );
}

// -------------------------------------------------------------------------------------------------------------- Box

/// Stock 400 × 300 × 3; a square already drawn.
fn box_file(pens_only: bool) -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 400.0;
    d.stock.h = 300.0;
    d.stock.t = 3.0;
    if pens_only {
        for t in &mut d.tools {
            t.shape = "pen".into();
        }
    }
    d.loops = vec![with_id(
        shapes::new_rect([0.0, 0.0], [20.0, 20.0], 0.0, None),
        1,
    )];
    patiocnc_core::ids::normalize(d);
    f
}

/// Box as the GUI ran it before the registry (`App::add_box`), on `commands::generate::add_box`.
fn old_box(doc: &mut Document, b: BoxSpec, dogbone: Option<(f64, Relief)>, cut: bool) {
    let panels = joints::box_panels(b).unwrap();
    let d = doc.data().clone();
    let origin = shapes::bbox_many(d.loops.iter())
        .map(|bx| [bx[2] + 10.0, bx[1]])
        .unwrap_or([0.0, 0.0]);
    let max_w = if d.stock.w > 0.0 {
        d.stock.w.max(b.w.max(b.d) + 1.0)
    } else {
        600.0
    };
    let gap = 12.0_f64.max(dogbone.map_or(0.0, |(dia, _)| dia * 4.0));
    let pos = joints::layout(&panels, gap, max_w);
    let mut made = Vec::new();
    for (p, o) in panels.iter().zip(&pos) {
        let pts: Vec<[f64; 2]> = p
            .outline
            .iter()
            .map(|q| [q[0] + o[0] + origin[0], q[1] + o[1] + origin[1]])
            .collect();
        let mut loops = vec![shapes::new_poly(&pts, true, None).unwrap()];
        for h in &p.holes {
            let hp: Vec<[f64; 2]> = h
                .iter()
                .map(|q| [q[0] + o[0] + origin[0], q[1] + o[1] + origin[1]])
                .collect();
            loops.extend(shapes::new_poly(&hp, true, None));
        }
        let refs: Vec<&LoopData> = loops.iter().collect();
        match dogbone
            .and_then(|(dia, style)| joints::reliefs(&refs, dia, joints::Cut::Outside, None, style))
        {
            Some((ls, _)) => made.extend(ls),
            None => made.extend(loops),
        }
    }
    doc.stamp_layer(&mut made);
    add_box(doc, made, cut.then_some(b.t + 0.2)).unwrap();
}

#[test]
fn box_equals_the_command_before_the_registry() {
    let spec = |div_w, div_d, lid| BoxSpec {
        w: 120.0,
        d: 80.0,
        h: 50.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.05,
        lid,
        div_w,
        div_d,
    };
    let first_cutter = box_file(false).data.tools[0].dia;
    // (form, the box, its reliefs, outside cut, pens only)
    type Case = (Form, BoxSpec, Option<(f64, Relief)>, bool, bool);
    let cases: Vec<Case> = vec![
        (vec![], spec(0, 0, false), None, true, false),
        (
            vec![(boxes::CUT, flag(false))],
            spec(0, 0, false),
            None,
            false,
            false,
        ),
        (
            vec![
                (boxes::LID, flag(true)),
                (boxes::DIV_W, FieldValue::Count(1)),
                (boxes::DIV_D, FieldValue::Count(2)),
            ],
            spec(1, 2, true),
            None,
            true,
            false,
        ),
        (
            vec![(boxes::DOGBONE, flag(true))],
            spec(0, 0, false),
            Some((first_cutter, Relief::Dogbone)),
            true,
            false,
        ),
        (
            vec![
                (boxes::DOGBONE, flag(true)),
                (boxes::RELIEF, choice(corners::TBONE)),
                (boxes::CUTTER, choice(corners::FROM_SIZE)),
                (boxes::DIAMETER, len(6.0)),
            ],
            spec(0, 0, false),
            Some((6.0, Relief::TBone)),
            true,
            false,
        ),
        (vec![], spec(0, 0, false), None, true, true),
    ];
    for (set, b, dog, cut, pens) in cases {
        let base = box_file(pens);
        let mut old = document(base.clone(), &[1]);
        old_box(&mut old, b, dog, cut);
        let mut new = document(base, &[1]);
        let p = run(&mut new, &boxes::BOX, &values(&boxes::BOX, &set));
        // since Ext 5h the plates are a group that keeps the box's record; without it they are what the command made
        let mut plain = new.data().clone();
        let g = plain.groups.pop().expect("the box's group");
        let Some(patiocnc_core::model::Generated::Box(rec)) = &g.generated else {
            panic!("no box record")
        };
        assert_eq!(rec.t, 3.0);
        assert_eq!(rec.cut.is_some(), cut && !pens);
        let made: Vec<_> = plain
            .loops
            .iter()
            .filter(|l| l.grp == Some(g.id))
            .map(|l| l.id)
            .collect();
        assert_eq!(g.generated.as_ref().map(|r| r.shapes()), Some(made));
        for l in &mut plain.loops {
            l.grp = None;
        }
        assert_eq!(old.data(), &plain);
        assert_eq!(old.selection(), new.selection());
        assert_eq!(old.history().undo_len(), new.history().undo_len());
        assert_eq!(new.history().undo_label(0), "Add box");
        let ids = p.note_ids();
        assert_eq!(ids[0], boxes::PLATES);
        assert_eq!(ids.contains(&boxes::CUT_MADE), cut && !pens, "{ids:?}");
        assert_eq!(ids.contains(&boxes::NO_CUT_TOOL), cut && pens, "{ids:?}");
    }
}

#[test]
fn box_works_with_nothing_selected_and_says_why_it_cannot_be_made() {
    let mut d = document(box_file(false), &[]);
    assert_eq!(boxes::BOX.available(&ToolContext::of(&d)), Ok(()));
    let p = run(&mut d, &boxes::BOX, &values(&boxes::BOX, &[]));
    assert_eq!(
        d.selection().len(),
        d.data().loops.len() - 1,
        "the plates are selected"
    );
    assert!(!p.warns());
    // plates thinner than four times the material cannot be made
    let d = document(box_file(false), &[]);
    let v = values(&boxes::BOX, &[(boxes::HEIGHT, len(8.0))]);
    let p = boxes::BOX.plan(&ToolContext::of(&d), &v).unwrap();
    assert!(p.edits.is_empty() && p.note_ids() == [boxes::NO_BOX]);
}

#[test]
fn every_layout_tool_is_registered() {
    for id in [nest::ID, fingers::ID, fit_joints::ID, boxes::ID] {
        assert!(find(id).is_some(), "{id:?}");
    }
}

#[test]
fn nest_goes_on_from_its_plan_to_tighter_ones_that_apply_as_they_are() {
    use patiocnc_core::tools::{ShapeTool, StopFlag, ToolContext};
    let rects = [
        [0.0, 0.0, 31.0, 17.0],
        [0.0, 0.0, 23.0, 41.0],
        [0.0, 0.0, 37.0, 11.0],
        [0.0, 0.0, 19.0, 29.0],
        [0.0, 0.0, 13.0, 43.0],
    ];
    let mut doc = document(plates(120.0, 90.0, &rects), &[1, 2, 3, 4, 5]);
    let tool: &dyn ShapeTool = &nest::NEST;
    let mut v = Values::defaults(tool.descriptor().fields);
    let stop = StopFlag::default();
    let ctx = ToolContext::of(&doc);
    let mut search = tool.search(&ctx, &v, &stop).expect("by outlines");
    assert_eq!(search.status(), None);
    let mut plan = search.round().expect("the first round gives a plan");
    assert_eq!(Ok(&plan), tool.plan(&ctx, &v).as_ref());
    assert!(search.status().is_some());
    for _ in 0..3 {
        if let Some(better) = search.round() {
            plan = better;
        }
    }
    assert_eq!(plan, search.plan());
    let (after, _) = plan.preview(doc.data());
    patiocnc_core::commands::tools::commit(&mut doc, &plan).expect("current");
    assert_eq!(doc.data().loops, after.loops);
    // rows of boxes have one answer
    v.set(nest::OUTLINES, FieldValue::Bool(false), &Default::default())
        .unwrap();
    assert!(tool.search(&ToolContext::of(&doc), &v, &stop).is_none());
}

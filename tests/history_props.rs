//! Deterministic phase 1b coverage. The legacy snapshot engine is the scoped
//! oracle for commands whose drawing and project effects are independent.
use patiocnc_core::document::edit::{self, Change, ListEdit};
use patiocnc_core::history::journal::{Journal, StepError};
use patiocnc_core::history::{self, Kind, Scope};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{
    GridArray, LoopData, Operation, PartDef, PartInstance, PartTabPt, ProjectData, TabPt,
};
use patiocnc_core::shapes;

const SEQUENCES: u64 = 1_000;

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        // SplitMix64 keeps the sequence fixed across platforms and Rust versions.
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        (x ^ (x >> 31)) % n
    }
}

fn object(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

fn circle(n: u64, op: Option<OperationId>) -> LoopData {
    let mut shape = shapes::new_circle([n as f64, 10.0], 2.0, op);
    shape.id = object(n);
    shape
}

fn fixture() -> ProjectData {
    let mut d = shapes::blank_project().data;
    let op = OperationId::from_wire(1).unwrap();
    d.ops.push(Operation {
        id: op,
        name: "Contour".into(),
        p: shapes::default_op_params(&d.tools[0].id),
    });
    d.loops = vec![circle(1, Some(op)), circle(2, None)];
    d.act = Some(op);
    d.oid = 1;
    d.sid = 2;
    d
}

fn command(d: &ProjectData, rng: &mut Rng, tick: usize) -> (Vec<Change>, Option<ObjectId>) {
    let op = d.ops[0].id;
    let n = d.sid + 1;
    let mut outline = d.loops.iter().find(|s| s.id == object(1)).unwrap().clone();
    match rng.next(6) {
        0 => (vec![Change::SetNotes(format!("Setup {tick}"))], None),
        1 => {
            let mut independent = d.loops.iter().find(|s| s.id == object(2)).unwrap().clone();
            shapes::translate(&mut independent, 1.0, 0.0);
            (
                vec![Change::Shape(ListEdit::Replace {
                    id: independent.id,
                    value: independent,
                })],
                None,
            )
        }
        2 => {
            let at = usize::from(d.loops[0].id == outline.id);
            (
                vec![Change::Shape(ListEdit::Move {
                    id: outline.id,
                    to: at,
                })],
                None,
            )
        }
        3 => {
            let array = GridArray {
                id: n as i64,
                ..GridArray::default()
            };
            let mut value = circle(n, None);
            value.arr = Some(array.id);
            (
                vec![
                    Change::Shape(ListEdit::Insert {
                        at: d.loops.len(),
                        value,
                    }),
                    Change::Array(ListEdit::Insert {
                        at: d.arrays.len(),
                        value: array,
                    }),
                    Change::SetShapeCounter(n),
                ],
                Some(object(n)),
            )
        }
        4 => {
            let part = PartDef {
                id: object(n),
                loops: vec![circle(n + 1, Some(op))],
                tabs: vec![PartTabPt {
                    op,
                    s: object(n + 1),
                    place: patiocnc_core::model::Place::new(1, 0.0),
                }],
                ..PartDef::default()
            };
            let instance = PartInstance {
                id: object(n + 2),
                part: part.id,
                ..PartInstance::default()
            };
            (
                vec![
                    Change::Part(ListEdit::Insert {
                        at: d.parts.len(),
                        value: part,
                    }),
                    Change::Instance(ListEdit::Insert {
                        at: d.instances.len(),
                        value: instance,
                    }),
                    Change::SetShapeCounter(n + 2),
                ],
                Some(object(n + 1 + rng.next(2))),
            )
        }
        _ => {
            shapes::translate(&mut outline, 0.0, 1.0);
            let mut value = d.ops[0].clone();
            let tabs = value.p.tab_pts.get_or_insert_with(Vec::new);
            tabs.push(TabPt {
                s: outline.id,
                place: patiocnc_core::model::Place::new(1, rng.next(100) as f64 / 100.0),
            });
            (
                vec![
                    Change::Shape(ListEdit::Replace {
                        id: outline.id,
                        value: outline,
                    }),
                    Change::Operation(Box::new(ListEdit::Replace { id: op, value })),
                ],
                None,
            )
        }
    }
}

fn compare_content(actual: &ProjectData, expected: &ProjectData, seed: u64, tick: usize) {
    // The fingerprint fields are exactly the persisted history content. View
    // and high-water marks are checked separately at the call sites.
    assert!(
        history::drawing_eq(actual, expected),
        "drawing: seed {seed}, step {tick}"
    );
    assert!(
        history::rest_eq(actual, expected),
        "project: seed {seed}, step {tick}"
    );
    assert_eq!(
        (actual.act, &actual.hidden_ops),
        (expected.act, &expected.hidden_ops)
    );
}

fn linear_sequences(sequences: u64) {
    for seed in 0..sequences {
        let mut rng = Rng(seed);
        let mut data = fixture();
        let mut selection = patiocnc_core::selection::Selection::from([object(1)]);
        let mut journal = Journal::default();
        let mut states = vec![(data.clone(), selection.clone())];
        for tick in 0..12 {
            let (batch, select) = command(&data, &mut rng, tick);
            let mut expected = data.clone();
            assert!(edit::apply(&mut expected, batch.clone())
                .unwrap()
                .changed
                .any());
            let expected_selection = select.map_or_else(
                || selection.clone(),
                |id| patiocnc_core::selection::Selection::from([id]),
            );
            assert!(journal
                .record(
                    &mut data,
                    &mut selection,
                    format!("Edit {tick}"),
                    batch,
                    select.map(|id| patiocnc_core::selection::Selection::from([id])),
                )
                .unwrap()
                .any());
            assert_eq!(data, expected);
            assert_eq!(selection, expected_selection);
            states.push((expected, expected_selection));
        }

        let counters = (data.sid, data.oid);
        for (tick, (expected, selected)) in states.iter().enumerate().rev().skip(1) {
            journal
                .undo(&mut data, &mut selection, Scope::All)
                .unwrap()
                .unwrap();
            compare_content(&data, expected, seed, tick);
            assert_eq!(&selection, selected, "seed {seed}, undo {tick}");
            assert_eq!((data.sid, data.oid), counters);
        }
        assert!(journal
            .undo(&mut data, &mut selection, Scope::All)
            .unwrap()
            .is_none());
        for (tick, (expected, selected)) in states.iter().enumerate().skip(1) {
            journal
                .redo(&mut data, &mut selection, Scope::All)
                .unwrap()
                .unwrap();
            compare_content(&data, expected, seed, tick);
            assert_eq!(&selection, selected, "seed {seed}, redo {tick}");
            assert_eq!((data.sid, data.oid), counters);
        }
        assert!(journal
            .redo(&mut data, &mut selection, Scope::All)
            .unwrap()
            .is_none());
    }
}

fn scoped_sequences(sequences: u64) {
    for seed in 0..sequences {
        let mut rng = Rng(seed);
        let mut data = fixture();
        let mut expected = data.clone();
        let mut selection = patiocnc_core::selection::Selection::from([object(1)]);
        let mut journal = Journal::default();
        let mut snapshots = oracle::Snapshots::default();
        for tick in 0..32 {
            match rng.next(8) {
                0..=3 => {
                    let (batch, _) = command(&data, &mut rng, tick);
                    // A legacy snapshot can carry an entire drawing or project
                    // from a discarded compound step into otherwise unrelated
                    // redo. The journal's branch regression tests cover that
                    // intentional difference. Compare the shared behavior here.
                    if snapshots
                        .redo
                        .iter()
                        .any(|entry| entry.kind == Some(Kind::Both))
                    {
                        continue;
                    }
                    snapshots.record(&expected);
                    edit::apply(&mut expected, batch.clone()).unwrap();
                    snapshots.classify(&expected);
                    journal
                        .record(
                            &mut data,
                            &mut selection,
                            format!("Edit {tick}"),
                            batch,
                            None,
                        )
                        .unwrap();
                }
                action => {
                    let scope = if action % 2 == 0 {
                        Scope::Drawing
                    } else {
                        Scope::All
                    };
                    let undo = action < 6;
                    let blocked = snapshots.blocked(scope, undo);
                    let stepped = snapshots.step(&mut expected, scope, undo);
                    let result = if undo {
                        journal.undo(&mut data, &mut selection, scope)
                    } else {
                        journal.redo(&mut data, &mut selection, scope)
                    };
                    if blocked {
                        assert!(
                            matches!(result, Err(StepError::MixedScope { .. })),
                            "seed {seed}, step {tick}: {result:?}"
                        );
                    } else {
                        assert_eq!(
                            result.unwrap().is_some(),
                            stepped,
                            "seed {seed}, step {tick}"
                        );
                    }
                }
            }
            compare_content(&data, &expected, seed, tick);
            assert_eq!((data.sid, data.oid), (expected.sid, expected.oid));
            assert_eq!(
                selection,
                patiocnc_core::selection::Selection::from([object(1)])
            );
        }
    }
}

#[test]
fn seeded_mixed_transactions_undo_and_redo_exactly() {
    linear_sequences(SEQUENCES);
}

#[test]
fn seeded_scoped_replay_matches_independent_snapshot_history() {
    scoped_sequences(SEQUENCES);
}

#[test]
#[ignore = "extended seeded replay"]
fn stress_journal_sequences() {
    linear_sequences(SEQUENCES * 10);
    scoped_sequences(SEQUENCES * 10);
}

#[test]
fn scoped_round_trip_preserves_mixed_live_and_temporarily_removed_selections() {
    for seed in 0..SEQUENCES {
        let mut rng = Rng(seed);
        let mut data = fixture();
        let (batch, Some(inserted)) = command(&data, &mut rng, 0) else {
            // Only array and Part insertions introduce new selectable identities.
            continue;
        };
        let mut journal = Journal::default();
        let mut selection = patiocnc_core::selection::Selection::new();
        journal
            .record(&mut data, &mut selection, "Insert", batch, None)
            .unwrap();
        let existing = object(1 + rng.next(2));
        let selected = patiocnc_core::selection::Selection::from([existing, inserted]);
        journal
            .record(
                &mut data,
                &mut selection,
                "Notes",
                vec![Change::SetNotes("Keep".into())],
                Some(selected.clone()),
            )
            .unwrap();
        let expected = data.clone();
        journal
            .undo(&mut data, &mut selection, Scope::Drawing)
            .unwrap()
            .unwrap();
        assert_eq!(
            selection,
            patiocnc_core::selection::Selection::from([existing]),
            "seed {seed}"
        );
        journal
            .redo(&mut data, &mut selection, Scope::Drawing)
            .unwrap()
            .unwrap();
        assert_eq!(selection, selected, "seed {seed}");
        assert_eq!(data, expected, "seed {seed}");
    }
}

/// The snapshot history production used before the journal (whole-project copies, restored by part), kept here as the
/// reference model for commands whose drawing and project effects are independent.
mod oracle {
    use patiocnc_core::history::{drawing_eq, rest_eq, Kind, Scope};
    use patiocnc_core::model::ProjectData;

    pub struct Entry {
        snap: ProjectData,
        pub kind: Option<Kind>,
    }

    #[derive(Default)]
    pub struct Snapshots {
        undo: Vec<Entry>,
        pub redo: Vec<Entry>,
    }

    fn matches(kind: Option<Kind>, s: Scope) -> bool {
        s == Scope::All || kind != Some(Kind::Project)
    }

    fn restore(cur: &mut ProjectData, snap: ProjectData, kind: Kind) {
        let (sid, oid, act, hidden) = (cur.sid, cur.oid, cur.act, cur.hidden_ops.clone());
        let mut out = snap;
        if kind == Kind::Project {
            out.loops = std::mem::take(&mut cur.loops);
            out.groups = std::mem::take(&mut cur.groups);
            out.layers = std::mem::take(&mut cur.layers);
            out.active_layer = cur.active_layer;
            out.arrays = std::mem::take(&mut cur.arrays);
            out.parts = std::mem::take(&mut cur.parts);
            out.instances = std::mem::take(&mut cur.instances);
            out.backdrop = cur.backdrop.take();
            out.relief = cur.relief.take();
        }
        if kind == Kind::Drawing {
            out.stock = cur.stock.clone();
            out.job = cur.job.clone();
            out.machine = cur.machine.take();
            out.ops = std::mem::take(&mut cur.ops);
            out.tools = std::mem::take(&mut cur.tools);
            out.clamps = std::mem::take(&mut cur.clamps);
            out.notes = std::mem::take(&mut cur.notes);
        }
        out.sid = sid.max(out.sid);
        out.oid = oid.max(out.oid);
        out.act = act;
        out.hidden_ops = hidden;
        *cur = out;
    }

    impl Snapshots {
        pub fn record(&mut self, d: &ProjectData) {
            self.undo.push(Entry {
                snap: d.clone(),
                kind: None,
            });
        }

        pub fn classify(&mut self, cur: &ProjectData) {
            let Some(e) = self.undo.last_mut().filter(|e| e.kind.is_none()) else {
                return;
            };
            let kind = match (!drawing_eq(&e.snap, cur), !rest_eq(&e.snap, cur)) {
                (false, false) => {
                    self.undo.pop();
                    return;
                }
                (true, false) => Kind::Drawing,
                (false, true) => Kind::Project,
                (true, true) => Kind::Both,
            };
            e.kind = Some(kind);
            self.redo.retain(|r| match kind {
                Kind::Both => false,
                Kind::Drawing => r.kind == Some(Kind::Project),
                Kind::Project => r.kind == Some(Kind::Drawing),
            });
        }

        fn next(list: &[Entry], s: Scope) -> Option<usize> {
            let i = list.iter().rposition(|e| matches(e.kind, s))?;
            let both = list[i].kind == Some(Kind::Both);
            let later_rest = list[i + 1..].iter().any(|e| e.kind != Some(Kind::Drawing));
            (s == Scope::All || !(both && later_rest)).then_some(i)
        }

        pub fn blocked(&self, s: Scope, undo: bool) -> bool {
            let list = if undo { &self.undo } else { &self.redo };
            list.iter().any(|e| matches(e.kind, s)) && Self::next(list, s).is_none()
        }

        pub fn step(&mut self, cur: &mut ProjectData, s: Scope, undo: bool) -> bool {
            let list = if undo { &mut self.undo } else { &mut self.redo };
            let Some(i) = Self::next(list, s) else {
                return false;
            };
            let e = list.remove(i);
            let kind = e.kind.unwrap_or(Kind::Both);
            let before = cur.clone();
            restore(cur, e.snap, kind);
            let other = if undo { &mut self.redo } else { &mut self.undo };
            other.push(Entry {
                snap: before,
                kind: Some(kind),
            });
            true
        }
    }
}

/// H2 for the pilot commands P1–P5 through the production `Document`: seeded sequences of moves, deletions with their
/// repairs, new operations, WCS choices and drags (committed or cancelled with Esc), values typed in the project panel as one
/// gesture, its buttons as steps of their own (operations added, removed and reordered, layers) and working-copy commands that
/// select their results (Duplicate, Mirror), with Edit-menu undo and redo. A linear
/// stack of whole projects is the oracle for content; every step is named exactly as the full before/after comparison
/// names it (`changes::label`); counters never go down and the selection only names objects that exist (M7).
fn pilot_command_sequences(sequences: u64) {
    use patiocnc_core::commands;
    use patiocnc_core::document::Document;
    use std::collections::BTreeSet;
    for seed in 0..sequences {
        let mut rng = Rng(seed);
        let mut file = shapes::blank_project();
        file.data = fixture();
        let mut doc = Document::new(file, String::new());
        let (mut undo, mut redo): (Vec<ProjectData>, Vec<ProjectData>) = (vec![], vec![]);
        let mut counters = (doc.data().sid, doc.data().oid);
        for tick in 0..24 {
            let before = doc.data().clone();
            let pick = |rng: &mut Rng, d: &ProjectData| -> BTreeSet<ObjectId> {
                if d.loops.is_empty() {
                    return BTreeSet::new();
                }
                let i = rng.next(d.loops.len() as u64) as usize;
                BTreeSet::from([d.loops[i].id])
            };
            // whether the step is named from its change (`changes::label`) rather than by its command
            let mut named_from_change = true;
            let changed = match rng.next(13) {
                0 => {
                    let s = pick(&mut rng, &before);
                    commands::translate_selection(&mut doc, &s, 1.5, -0.5)
                        .unwrap()
                        .changed
                }
                1 if before.loops.len() > 1 => {
                    let s = pick(&mut rng, &before);
                    commands::delete_selection(&mut doc, &s).unwrap().changed
                }
                2 => {
                    let s = pick(&mut rng, &before);
                    commands::add_operation(&mut doc, &s, patiocnc_core::opkind::OpKind::Pocket)
                        .unwrap()
                        .changed
                }
                3 => {
                    commands::set_job_wcs(&mut doc, rng.next(6) as u8)
                        .unwrap()
                        .changed
                }
                4 => {
                    let s = pick(&mut rng, &before);
                    let mut any = patiocnc_core::document::Changed::default();
                    for _ in 0..1 + rng.next(4) {
                        let c = commands::drag_selection(&mut doc, &s, 0.5, 0.25)
                            .unwrap()
                            .changed;
                        any.drawing |= c.drawing;
                        any.rest |= c.rest;
                    }
                    if rng.next(3) == 0 {
                        doc.cancel_continuous();
                        assert!(
                            history::drawing_eq(doc.data(), &before)
                                && history::rest_eq(doc.data(), &before),
                            "seed {seed}, step {tick}: Esc puts the drag back"
                        );
                        any = patiocnc_core::document::Changed::default();
                    } else {
                        doc.end_continuous();
                    }
                    any
                }
                5 => {
                    let n = doc.data().sid + 1;
                    let mut c = circle(n, None);
                    c.id = ObjectId::NONE;
                    commands::add_shapes(&mut doc, None, vec![c])
                        .unwrap()
                        .changed
                }
                6 => {
                    let stepped = doc.undo(Scope::All).is_some();
                    assert_eq!(stepped, !undo.is_empty(), "seed {seed}, step {tick}: undo");
                    if let Some(prev) = undo.pop() {
                        redo.push(before.clone());
                        same_content(doc.data(), &prev, seed, tick);
                    }
                    patiocnc_core::document::Changed::default()
                }
                // a value typed in the project panel: several frames of one gesture, committed or cancelled
                8 => {
                    use commands::panel::{apply, Intent};
                    for _ in 0..1 + rng.next(5) {
                        let d = doc.data();
                        let intent = if rng.next(2) == 0 {
                            let mut stock = d.stock.clone();
                            stock.w += 1.0;
                            Intent::Stock(stock)
                        } else {
                            Intent::Operations(
                                vec![d.ops[0].id],
                                patiocnc_core::multiop::Edit::PassDepth(0.5 + rng.next(4) as f64),
                            )
                        };
                        assert!(intent.is_gesture());
                        apply(&mut doc, &intent).unwrap();
                    }
                    if rng.next(3) == 0 {
                        doc.cancel_continuous();
                    } else {
                        doc.end_continuous();
                    }
                    let same = history::drawing_eq(doc.data(), &before)
                        && history::rest_eq(doc.data(), &before);
                    patiocnc_core::document::Changed {
                        drawing: !same,
                        rest: false,
                    }
                }
                // a button of the project panel: a step of its own, also when a typed value is still open before it
                11 => {
                    use commands::panel::{apply, Intent};
                    let d = doc.data();
                    let intent = match rng.next(4) {
                        0 => Intent::AddOperation(
                            pick(&mut rng, d),
                            patiocnc_core::opkind::OpKind::Pocket,
                        ),
                        1 if d.ops.len() > 1 => Intent::RemoveOperation(d.ops[d.ops.len() - 1].id),
                        2 => Intent::ShiftOperation(d.ops[0].id, 1),
                        _ => Intent::AddLayer,
                    };
                    assert!(!intent.is_gesture());
                    apply(&mut doc, &intent).unwrap();
                    assert!(!doc.in_continuous());
                    let same = history::drawing_eq(doc.data(), &before)
                        && history::rest_eq(doc.data(), &before);
                    patiocnc_core::document::Changed {
                        drawing: !same,
                        rest: false,
                    }
                }
                // commands built on a working copy that select their results, under their own names
                9 => {
                    named_from_change = false;
                    let s = pick(&mut rng, &before);
                    let o = commands::modify::duplicate(&mut doc, &s).unwrap();
                    assert_eq!(doc.selection(), &o.value);
                    o.changed
                }
                10 => {
                    named_from_change = false;
                    let s = pick(&mut rng, &before);
                    commands::modify::mirror(&mut doc, &s, rng.next(2) == 0)
                        .unwrap()
                        .changed
                }
                _ => {
                    if let Some(next) = redo.pop() {
                        assert!(
                            doc.redo(Scope::All).is_some(),
                            "seed {seed}, step {tick}: redo"
                        );
                        undo.push(before.clone());
                        same_content(doc.data(), &next, seed, tick);
                    }
                    patiocnc_core::document::Changed::default()
                }
            };
            if changed.any() {
                undo.push(before.clone());
                redo.clear();
                let i = doc.history().undo_len() - 1;
                if named_from_change {
                    assert_eq!(
                        doc.history().undo_label(i),
                        patiocnc_core::changes::label(&before, doc.data()),
                        "seed {seed}, step {tick}: label"
                    );
                }
            }
            assert_eq!(
                doc.history().undo_len(),
                undo.len(),
                "seed {seed}, step {tick}: one step per changing command"
            );
            assert!(doc.data().sid >= counters.0 && doc.data().oid >= counters.1);
            counters = (doc.data().sid, doc.data().oid);
            let live = patiocnc_core::ids::all_ids(doc.data());
            assert!(
                doc.selection().iter().all(|id| live.contains(id)),
                "seed {seed}, step {tick}: the selection names existing objects"
            );
        }
    }
}

#[test]
fn seeded_pilot_command_sequences_match_a_linear_snapshot_history() {
    pilot_command_sequences(200);
}

/// Drawing and rest equal (view fields are never restored by undo or redo).
fn same_content(actual: &ProjectData, expected: &ProjectData, seed: u64, tick: usize) {
    assert!(
        history::drawing_eq(actual, expected),
        "drawing: seed {seed}, step {tick}"
    );
    assert!(
        history::rest_eq(actual, expected),
        "project: seed {seed}, step {tick}"
    );
}

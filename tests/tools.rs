//! The registry's contract (E1) and the Offset pilot (E2): deterministic plans, preview equal to commit, stale plans refused,
//! one undo step, typed reasons, and the same result as the offset command had before the registry.
use patiocnc_core::commands::tools::{commit, CommitError};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::{self, ObjectId};
use patiocnc_core::model::LoopData;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::offset::{self, DIRECTION, DISTANCE, INWARD, KEEP};
use patiocnc_core::tools::{
    check_registry, find, Chord, PlanEdit, RegistryError, ShapeTool, ToolContext, ToolDescriptor,
    ToolError, ToolId, ToolPlan, Unavailable, REGISTRY,
};

/// A rectangle (with a manual tab of operation 1), an L-shaped outline that splits when shrunk, a small circle that vanishes
/// when shrunk by 3 mm and an open line.
fn doc() -> Document {
    static FILE: std::sync::OnceLock<patiocnc_core::model::ProjectFile> =
        std::sync::OnceLock::new();
    let mut doc = Document::new(FILE.get_or_init(file).clone(), String::new());
    doc.set_selection((1..=4).map(ObjectId::from_wire).collect());
    doc
}

fn file() -> patiocnc_core::model::ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    let tool = d.tools[0].id.clone();
    let op = patiocnc_core::ids::OperationId::from_wire(1).expect("non-zero");
    let mut r = shapes::new_rect([10.0, 10.0], [40.0, 30.0], 0.0, Some(op));
    r.id = ObjectId::from_wire(1);
    // two 10 mm squares joined by a 2 mm neck: shrinking by 1.5 mm leaves two pieces
    let mut dumbbell = shapes::new_poly(
        &[
            [100.0, 0.0],
            [110.0, 0.0],
            [110.0, 4.0],
            [120.0, 4.0],
            [120.0, 0.0],
            [130.0, 0.0],
            [130.0, 10.0],
            [120.0, 10.0],
            [120.0, 6.0],
            [110.0, 6.0],
            [110.0, 10.0],
            [100.0, 10.0],
        ],
        true,
        None,
    )
    .expect("a polygon");
    dumbbell.id = ObjectId::from_wire(2);
    let mut small = shapes::new_circle([80.0, 40.0], 2.0, None);
    small.id = ObjectId::from_wire(3);
    let mut line = shapes::new_poly(&[[0.0, 60.0], [20.0, 61.0]], false, None).expect("a line");
    line.id = ObjectId::from_wire(4);
    d.loops = vec![r, dumbbell, small, line];
    let mut p = shapes::default_op_params(&tool);
    p.tab_pts = Some(vec![patiocnc_core::model::TabPt {
        s: ObjectId::from_wire(1),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    d.ops.push(patiocnc_core::model::Operation {
        id: op,
        name: String::new(),
        p,
    });
    d.oid = 1;
    f
}

fn values(mm: f64, inward: bool, keep: bool) -> Values {
    let ctx = FieldContext::default();
    let mut v = Values::defaults(offset::DESCRIPTOR.fields);
    v.set(DISTANCE, FieldValue::Length(mm), &ctx).unwrap();
    v.set(
        DIRECTION,
        FieldValue::Choice(if inward { INWARD } else { offset::OUTWARD }),
        &ctx,
    )
    .unwrap();
    v.set(KEEP, FieldValue::Bool(keep), &ctx).unwrap();
    v
}

fn plan(doc: &Document, v: &Values) -> ToolPlan {
    offset::OFFSET.plan(&ToolContext::of(doc), v).unwrap()
}

/// Independent reference implementation: copies without operations, or the largest result in the place of its original and the others
/// with what it has. Tabs are left out.
fn reference_offset(doc: &mut Document, dist: f64, keep: bool) -> (usize, usize) {
    let sel = doc.selection().clone();
    let o = patiocnc_core::commands::scripted::run(doc, Some(tr("Offset")), |d| {
        let (mut open, mut vanished) = (0, 0);
        let mut added: Vec<LoopData> = vec![];
        let mut s = Selection::new();
        for pos in ids::positions(d, &sel) {
            let l = d.loops[pos].clone();
            if !l.closed() {
                open += 1;
                continue;
            }
            let mut res = shapes::offset_loop(&l, dist);
            if res.is_empty() {
                vanished += 1;
                continue;
            }
            if !keep {
                res.sort_by(|a, b| area(b).total_cmp(&area(a)));
                for r in &mut res {
                    (r.ops, r.name, r.lay) = (l.ops.clone(), l.name.clone(), l.lay);
                }
                let first = res.remove(0);
                d.loops[pos] = LoopData { id: l.id, ..first };
                s.insert(l.id);
            }
            added.extend(res);
        }
        let start = d.loops.len();
        d.loops.extend(added);
        ids::normalize(d);
        s.extend(d.loops[start..].iter().map(|l| l.id));
        (open, vanished, s)
    })
    .unwrap();
    let (open, vanished, s) = o.value;
    doc.set_selection(s);
    (open, vanished)
}

#[test]
fn the_registry_is_sound() {
    check_registry(REGISTRY).unwrap();
    let ids: Vec<&str> = REGISTRY.iter().map(|t| t.descriptor().id.0).collect();
    assert_eq!(
        ids,
        [
            "combine",
            "align",
            "corners",
            "offset",
            "clean",
            "to_curve",
            "nest",
            "fingers",
            "fit_joints",
            "box"
        ]
    );
    assert!(find(offset::ID).is_some());
    assert!(find(ToolId("nope")).is_none());
}

struct Fake(&'static ToolDescriptor);
impl ShapeTool for Fake {
    fn descriptor(&self) -> &'static ToolDescriptor {
        self.0
    }
    fn available(&self, _: &ToolContext) -> Result<(), Unavailable> {
        Ok(())
    }
    fn plan(&self, _: &ToolContext, _: &Values) -> Result<ToolPlan, ToolError> {
        Err(ToolError::WrongForm)
    }
}

fn fake(id: &'static str, order: u16, key: Option<char>) -> Fake {
    Fake(Box::leak(Box::new(ToolDescriptor {
        id: ToolId(id),
        order,
        shortcut: key.map(|key| Chord {
            command: true,
            shift: false,
            key,
        }),
        ..offset::DESCRIPTOR
    })))
}

#[test]
fn duplicate_ids_shortcut_clashes_and_disorder_are_refused() {
    let (a, b) = (fake("a", 1, Some('Q')), fake("b", 2, Some('Q')));
    assert_eq!(
        check_registry(&[&a, &b]),
        Err(RegistryError::ShortcutClash(ToolId("a"), ToolId("b")))
    );
    let (a, b) = (fake("a", 1, None), fake("a", 2, None));
    assert_eq!(
        check_registry(&[&a, &b]),
        Err(RegistryError::DuplicateId(ToolId("a")))
    );
    let (a, b) = (fake("a", 2, None), fake("b", 1, None));
    assert_eq!(
        check_registry(&[&a, &b]),
        Err(RegistryError::Order(ToolId("b")))
    );
    let a = fake("a", 1, Some('q'));
    assert_eq!(
        check_registry(&[&a]),
        Err(RegistryError::BadShortcut(ToolId("a")))
    );
    // same key with other modifiers is no clash
    let a = fake("a", 1, Some('Q'));
    let mut db = *fake("b", 2, Some('Q')).0;
    db.shortcut = Some(Chord {
        command: true,
        shift: true,
        key: 'Q',
    });
    let b = Fake(Box::leak(Box::new(db)));
    check_registry(&[&a, &b]).unwrap();
}

fn area(l: &LoopData) -> f64 {
    let p = shapes::points(l);
    let next = p.iter().cycle().skip(1);
    let twice: f64 = (p.iter().zip(next))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    (twice * 1e6).round()
}

/// The project without its tabs: those are in `offset_places.rs`.
fn bare(doc: &Document) -> patiocnc_core::model::ProjectData {
    let mut d = doc.data().clone();
    d.ops.iter_mut().for_each(|o| o.p.tab_pts = None);
    d
}

#[test]
fn offset_plans_match_the_reference_and_command() {
    for (mm, inward, keep) in [
        (1.0, false, true),
        (1.0, false, false),
        (1.5, true, false),
        (3.0, true, false),
        (3.0, true, true),
    ] {
        let mut old = doc();
        let dist = if inward { -mm } else { mm };
        let skips = reference_offset(&mut old, dist, keep);
        let mut new = doc();
        let p = plan(&new, &values(mm, inward, keep));
        commit(&mut new, &p).unwrap();
        for (a, b) in new.data().loops.iter().zip(&old.data().loops) {
            assert_eq!(a, b, "{mm} {inward} {keep}");
        }
        assert_eq!(bare(&new), bare(&old), "{mm} {inward} {keep}");
        assert_eq!(new.selection(), old.selection());
        assert_eq!(new.history().undo_len(), 1);
        assert_eq!(new.history().undo_label(0), old.history().undo_label(0));
        let msg = p.message().unwrap_or_default();
        let open = format!("{} open shape", skips.0);
        assert!(skips.0 == 0 || msg.contains(&open), "{msg}");
        assert_eq!(msg.contains("too small"), skips.1 > 0, "{msg}");
        assert_eq!(p.note_ids().len(), usize::from(skips.0 + skips.1 > 0));
        // and through the command the GUI and tests call
        let mut cmd = doc();
        let sel = cmd.selection().clone();
        let o = patiocnc_core::commands::modify::offset(&mut cmd, &sel, dist, keep).unwrap();
        assert_eq!(cmd.data(), new.data());
        assert_eq!(cmd.selection(), old.selection());
        assert_eq!((o.value.open, o.value.vanished), skips);
    }
}

#[test]
fn shrinking_splits_a_shape() {
    let mut d = doc();
    let id = ObjectId::from_wire(2);
    d.set_selection([id].into_iter().collect());
    let p = plan(&d, &values(1.5, true, false));
    assert!(
        matches!(&p.edits[..], [PlanEdit::Beside { shapes, .. }] if shapes.len() == 2),
        "{:?}",
        p.edits
    );
    let o = commit(&mut d, &p).unwrap();
    assert_eq!(o.value.len(), 2);
    assert!(o.value.contains(&id));
}

#[test]
fn plans_are_deterministic_and_preview_equals_commit() {
    let mut d = doc();
    let v = values(1.5, true, false);
    let (a, b) = (plan(&d, &v), plan(&d, &v));
    assert_eq!(a, b);
    let sid = d.data().sid;
    let (after, sel) = a.preview(d.data());
    // the preview consumed no document id
    assert_eq!(d.data().sid, sid);
    let before = d.data().clone();
    commit(&mut d, &a).unwrap();
    assert_eq!(d.data(), &after);
    assert_eq!(d.selection(), &sel);
    // one undo step puts everything back
    assert_eq!(d.history().undo_len(), 1);
    assert_eq!(d.history().undo_label(0), "Offset");
    d.undo(Scope::All).unwrap();
    // the id counter stays at its high-water mark (history design); the content is back
    assert_eq!(d.data().loops, before.loops);
    assert_eq!(d.data().ops, before.ops);
    d.redo(Scope::All).unwrap();
    assert_eq!(d.data(), &after);
}

#[test]
fn a_stale_plan_is_refused() {
    let v = values(1.0, false, true);
    // the document changed
    let mut d = doc();
    let p = plan(&d, &v);
    let sel = d.selection().clone();
    patiocnc_core::commands::modify::offset(&mut d, &sel, 2.0, true).unwrap();
    let before = d.data().clone();
    assert_eq!(commit(&mut d, &p), Err(CommitError::Stale));
    assert_eq!(d.data(), &before);
    // the selection changed
    let mut d = doc();
    let p = plan(&d, &v);
    d.set_selection([ObjectId::from_wire(1)].into_iter().collect());
    assert_eq!(commit(&mut d, &p), Err(CommitError::Stale));
    // a fresh plan commits
    let p = plan(&d, &v);
    assert!(commit(&mut d, &p).is_ok());
    // other settings make another key, the same settings the same one
    let d = doc();
    assert_ne!(plan(&d, &v).key, plan(&d, &values(2.0, false, true)).key);
    assert_eq!(plan(&d, &v).key, plan(&d, &values(1.0, false, true)).key);
}

#[test]
fn unavailable_states_have_typed_reasons() {
    let mut d = doc();
    d.set_selection(Selection::new());
    let v = values(1.0, false, true);
    assert_eq!(
        offset::OFFSET.available(&ToolContext::of(&d)),
        Err(Unavailable::NoSelection)
    );
    assert_eq!(
        offset::OFFSET.plan(&ToolContext::of(&d), &v),
        Err(ToolError::Unavailable(Unavailable::NoSelection))
    );
    // a shape on a locked layer
    let mut f = d.file().clone();
    f.data.layers = vec![patiocnc_core::model::Layer {
        id: patiocnc_core::ids::LayerId::FIRST,
        name: "Layer 1".into(),
        color: String::new(),
        hidden: false,
        locked: true,
    }];
    let mut d = Document::new(f, String::new());
    d.set_selection([ObjectId::from_wire(1)].into_iter().collect());
    let why = offset::OFFSET.available(&ToolContext::of(&d)).unwrap_err();
    assert!(
        matches!(why, Unavailable::Refused(k) if k.contains("locked")),
        "{why:?}"
    );
    // values of another form
    let other = Values::defaults(&[]);
    let mut d = doc();
    d.set_selection([ObjectId::from_wire(1)].into_iter().collect());
    assert_eq!(
        offset::OFFSET.plan(&ToolContext::of(&d), &other),
        Err(ToolError::WrongForm)
    );
}

#[test]
fn notes_read_as_before() {
    let d = doc();
    let p = plan(&d, &values(3.0, true, false));
    assert_eq!(
        p.message().as_deref(),
        Some("1 open shape cannot be offset; 1 shape is too small to shrink by 3 mm.")
    );
}

fn values_dir(mm: f64, dir: &'static str, keep: bool) -> Values {
    let ctx = FieldContext::default();
    let mut v = Values::defaults(offset::DESCRIPTOR.fields);
    v.set(DISTANCE, FieldValue::Length(mm), &ctx).unwrap();
    v.set(DIRECTION, FieldValue::Choice(dir), &ctx).unwrap();
    v.set(KEEP, FieldValue::Bool(keep), &ctx).unwrap();
    v
}

#[test]
fn offset_both_creates_outward_and_inward_in_one_step() {
    // Single rectangle: keep = true adds 2 shapes (outward + inward), original stays.
    let mut d = doc();
    let rect_id = ObjectId::from_wire(1);
    d.set_selection([rect_id].into_iter().collect());
    let rect = d.data().loops[0].clone();
    let want_out = shapes::offset_loop(&rect, 1.5);
    let want_in = shapes::offset_loop(&rect, -1.5);
    assert_eq!(want_out.len(), 1);
    assert_eq!(want_in.len(), 1);

    let p = plan(&d, &values_dir(1.5, offset::BOTH, true));
    assert!(p.message().is_none());
    let (after, sel) = p.preview(d.data());
    let before_count = d.data().loops.len();
    let o = commit(&mut d, &p).unwrap();
    assert_eq!(d.data(), &after);
    assert_eq!(d.selection(), &sel);
    assert_eq!(o.value.len(), 2);
    assert_eq!(d.data().loops.len(), before_count + 2);
    assert!(d.data().loops.iter().any(|l| l.id == rect_id));
    assert_eq!(d.data().loops[0].ops, rect.ops);
    assert!(d.data().loops[before_count..]
        .iter()
        .all(|l| l.ops.is_empty()));
    assert_eq!(d.data().loops[before_count].pts, want_out[0].pts);
    assert_eq!(d.data().loops[before_count + 1].pts, want_in[0].pts);

    // Single rectangle: keep = false puts the outward one in its place and adds the other.
    let mut d = doc();
    d.set_selection([rect_id].into_iter().collect());
    let before_count = d.data().loops.len();
    let p = plan(&d, &values_dir(1.5, offset::BOTH, false));
    assert!(matches!(p.edits[0], PlanEdit::Beside { id, .. } if id == rect_id));
    let o = commit(&mut d, &p).unwrap();
    assert_eq!(o.value.len(), 2);
    assert_eq!(d.data().loops.len(), before_count + 1);
    let now = &d.data().loops[0];
    assert_eq!(
        (now.id, &now.ops, &now.pts),
        (rect_id, &rect.ops, &want_out[0].pts)
    );
    assert_eq!(d.history().undo_len(), 1);
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().loops[0], rect);

    // Small circle (r = 2) with distance 3 mm: outward succeeds, inward vanishes and is reported.
    let mut d = doc();
    let small_id = ObjectId::from_wire(3);
    d.set_selection([small_id].into_iter().collect());
    let p = plan(&d, &values_dir(3.0, offset::BOTH, false));
    assert_eq!(
        p.message().as_deref(),
        Some("1 shape is too small to shrink by 3 mm.")
    );
    commit(&mut d, &p).unwrap();
    assert_eq!(d.selection(), &[small_id].into_iter().collect());
}

#[test]
fn offset_corner_styles_control_outer_corners() {
    let mut d = doc();
    let rect_id = ObjectId::from_wire(1);
    d.set_selection([rect_id].into_iter().collect());
    let ctx = FieldContext::default();

    let run = |style: &'static str| -> usize {
        let mut v = values_dir(2.0, offset::OUTWARD, true);
        v.set(offset::CORNERS, FieldValue::Choice(style), &ctx)
            .unwrap();
        let p = plan(&d, &v);
        match &p.edits[0] {
            PlanEdit::Add { shape, .. } => shape.native().expect("a curve").contour().segs.len(),
            other => panic!("expected Add, got {other:?}"),
        }
    };

    assert_eq!(run(offset::SHARP), 4, "sharp keeps 4 corners");
    assert_eq!(run(offset::BEVEL), 8, "bevel cuts each corner flat");
    assert_eq!(run(offset::ROUND), 8, "round has an arc at each corner");
}

#[test]
fn offset_copies_creates_concentric_offsets() {
    let mut d = doc();
    let rect_id = ObjectId::from_wire(1); // 30 x 20 rectangle
    d.set_selection([rect_id].into_iter().collect());
    let ctx = FieldContext::default();

    // 3 copies outward + inward = 6 new loops
    let mut v = values_dir(2.0, offset::BOTH, true);
    v.set(offset::COPIES, FieldValue::Count(3), &ctx).unwrap();
    let p = plan(&d, &v);
    assert!(p.message().is_none());
    assert_eq!(p.edits.len(), 6);

    // 5 copies inward at 3 mm on 30 x 20 rect: 3, 6, 9 mm fit; 12, 15 mm vanish -> 3 loops, no "step 1 vanished" warning
    let mut v = values_dir(3.0, offset::INWARD, true);
    v.set(offset::COPIES, FieldValue::Count(5), &ctx).unwrap();
    let p = plan(&d, &v);
    assert!(p.message().is_none());
    assert_eq!(p.edits.len(), 3);
}

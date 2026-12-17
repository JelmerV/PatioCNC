use super::*;
use crate::fit_joints::Override;

#[test]
fn overrides_survive_the_features_text_and_unreadable_entries_are_left_out() {
    let mut m = BTreeMap::new();
    m.insert(
        0xdead_beef_u64,
        Override {
            off: true,
            ..Override::default()
        },
    );
    m.insert(
        7,
        Override {
            fit: Some(Fit::Custom(0.25)),
            width_anchor: Some(WidthAnchor::Left),
            depth_anchor: Some(DepthAnchor::KeepInside),
            ..Override::default()
        },
    );
    m.insert(
        9,
        Override {
            fit: Some(Fit::Slip),
            ..Override::default()
        },
    );
    m.insert(11, Override::default());
    let s = encode(&m);
    assert_eq!(s, "7:fit=0.25,w=l,d=i 9:fit=slip deadbeef:off");
    m.remove(&11);
    assert_eq!(decode(&s), m);
    assert_eq!(decode("zz:off 5 6:nonsense 8:off,fit=nan"), {
        let mut x = BTreeMap::new();
        x.insert(
            8,
            Override {
                off: true,
                ..Override::default()
            },
        );
        x
    });
}

#[test]
fn the_form_gives_the_settings_back_that_a_set_keeps() {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        3,
        Override {
            off: true,
            ..Override::default()
        },
    );
    for (design_mm, target, fit) in [
        (None, Target::Stock, Fit::Snug),
        (Some(6.0), Target::Fixed(4.5), Fit::Custom(0.15)),
        (Some(3.0), Target::Stock, Fit::Press),
    ] {
        let each = SetGroup {
            target,
            fit,
            width_anchor: WidthAnchor::Right,
            depth_anchor: DepthAnchor::KeepInside,
            depth_offset_mm: 0.5,
        };
        let p = FitParams {
            design_mm,
            groups: vec![each.clone(); 2],
            overrides: overrides.clone(),
        };
        let v = values_of(&p);
        let back = params(&v).unwrap();
        assert_eq!(back.fit_params(2), p);
        assert_eq!(back.each, each);
    }
    // a key switched on again with the set's fit leaves no override
    let v = values_of(&FitParams {
        overrides,
        ..FitParams::default()
    });
    assert_eq!(with_feature(&v, 3, true, None, false), "");
    assert_eq!(
        with_feature(&v, 3, false, Some(Fit::Loose), false),
        "3:off,fit=loose"
    );
    // a feature that starts off: "on" is the choice that is kept, and off again leaves no override
    let on = with_feature(&v, 3, true, None, true);
    assert_eq!(on, "3:on");
    assert!(decode(&on)[&3].on);
    let mut w = v.clone();
    w.set(FEATURES, FieldValue::Text(on), &FieldContext::default())
        .unwrap();
    assert_eq!(with_feature(&w, 3, false, None, true), "");
}

/// slotfit's box sample joined with Clean up, on stock 4 mm thick, every shape selected.
fn sample() -> crate::document::Document {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/fit_joints/box-3mm.svg"
    );
    let loops = crate::svg::import(&std::fs::read(path).unwrap())
        .unwrap()
        .loops;
    let o = crate::cleanup::Options {
        join: true,
        duplicates: true,
        tiny: true,
        tol: 0.05,
    };
    let mut f = crate::shapes::blank_project();
    f.data.loops = crate::cleanup::clean(&loops, None, o).0;
    f.data.stock.t = 4.0;
    crate::ids::normalize(&mut f.data);
    let mut doc = crate::document::Document::new(f, String::new());
    doc.set_selection(doc.data().loops.iter().map(|l| l.id).collect());
    doc
}

fn runs() -> (usize, usize) {
    use crate::generators::fit_joints::memo;
    (
        memo::DETECTIONS.with(std::cell::Cell::get),
        memo::ADJUSTS.with(std::cell::Cell::get),
    )
}

#[test]
fn a_typed_value_costs_one_detection_and_one_fit_for_the_plan_and_the_window_together() {
    use crate::tools::ShapeTool;
    let doc = sample();
    let mut v = Values::defaults(FIELDS);
    let ctx = FieldContext::default();
    let plan = |v: &Values| FIT_JOINTS.plan(&ToolContext::of(&doc), v).unwrap();
    crate::generators::fit_joints::memo::clear();
    let (d, a) = runs();
    let first = plan(&v);
    let shown = found(doc.data(), doc.selection(), Some(&v)).unwrap();
    assert_eq!(runs(), (d + 1, a + 1), "the plan and the window share one");
    // another value typed (the sample has finger edges only: an offset makes them deeper): the same detection, one more fit
    v.set(DEPTH_OFFSET, FieldValue::Length(0.5), &ctx).unwrap();
    let second = plan(&v);
    let deeper = found(doc.data(), doc.selection(), Some(&v)).unwrap();
    assert_eq!(runs(), (d + 1, a + 2));
    assert_ne!(first.edits, second.edits);
    assert_ne!(shown.marks, deeper.marks);
    // and what is kept is what a new run gives
    crate::generators::fit_joints::memo::clear();
    assert_eq!(plan(&v), second);
    assert_eq!(
        found(doc.data(), doc.selection(), Some(&v)).unwrap(),
        deeper
    );
}

#[test]
fn moving_the_selected_set_places_its_marks_again_without_detecting_or_fitting() {
    use crate::commands::{modify, tools::commit, translate_selection};
    use crate::tools::ShapeTool;
    let mut doc = sample();
    let v = Values::defaults(FIELDS);
    let plan = FIT_JOINTS.plan(&ToolContext::of(&doc), &v).unwrap();
    commit(&mut doc, &plan).unwrap();
    let sel = doc.selection().clone();
    // the overlay's marks of the selected set, and the window's while it edits the set
    let at = |doc: &crate::document::Document| {
        (
            found(doc.data(), &sel, None).unwrap(),
            found(doc.data(), &sel, Some(&v)).unwrap(),
        )
    };
    let (first, _) = at(&doc);
    let (d, a) = runs();
    // each frame of a drag is an edit: a nudge, a move, a turn, a mirror of the whole set
    for step in 0..6 {
        match step {
            0..=2 => {
                translate_selection(&mut doc, &sel, 1.5, -0.25).unwrap();
            }
            3 => {
                modify::rotate(&mut doc, &sel, [0.0, 0.0], 33.0).unwrap();
            }
            4 => {
                modify::mirror(&mut doc, &sel, true).unwrap();
            }
            _ => {
                translate_selection(&mut doc, &sel, -40.0, 12.0).unwrap();
            }
        }
        let (set, edited) = at(&doc);
        assert_eq!(set.lost, None, "step {step}");
        assert!(set.marks.iter().all(|m| !m.lines.is_empty()), "step {step}");
        assert_ne!(
            set.marks, first.marks,
            "step {step}: where the set stands now"
        );
        assert_eq!(set.rows, first.rows);
        assert_eq!(edited.rows, first.rows);
    }
    assert_eq!(runs(), (d, a), "nothing detected or fitted again");
    // a change of what the fit reads does fit again
    let mut s = doc.data().stock.clone();
    s.t = 5.0;
    crate::commands::project::set_stock(&mut doc, s, false).unwrap();
    at(&doc);
    assert_eq!(runs().0, d, "the design is the same");
    assert!(runs().1 > a);
}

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
    assert_eq!(with_feature(&v, 3, true, None), "");
    assert_eq!(
        with_feature(&v, 3, false, Some(Fit::Loose)),
        "3:off,fit=loose"
    );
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

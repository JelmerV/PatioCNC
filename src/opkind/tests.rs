use super::*;

fn params(kind: OpKind) -> OpParams {
    let mut p = crate::shapes::default_op_params("t");
    p.kind = kind;
    p
}

#[test]
fn kinds_round_trip_through_their_strings() {
    for k in OpKind::ALL {
        assert_eq!(OpKind::parse(k.as_str()), Some(k));
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(json, format!("\"{}\"", k.as_str()));
        assert_eq!(serde_json::from_str::<OpKind>(&json).unwrap(), k);
    }
    assert_eq!(
        OpKind::parse("Pocket"),
        None,
        "the strings are case-sensitive"
    );
}

#[test]
fn an_unknown_kind_names_the_string() {
    let e = serde_json::from_str::<OpKind>("\"foo\"")
        .unwrap_err()
        .to_string();
    assert!(e.contains("unknown type \"foo\""), "{e}");
}

#[test]
fn choosing_a_clearing_tool_gives_a_v_carve_its_flat_floor() {
    let mut p = params(K::VCarve);
    p.depth = 4.0;
    p.tool2 = Some("f3".into());
    on_change(K::VCarve, S::Tool2, &mut p);
    assert_eq!(p.flat, Some(2.0));
    // a floor already set stays
    p.flat = Some(1.0);
    on_change(K::VCarve, S::Tool2, &mut p);
    assert_eq!(p.flat, Some(1.0));
    // cleared: nothing follows
    let mut q = params(K::VCarve);
    on_change(K::VCarve, S::Tool2, &mut q);
    assert_eq!(q.flat, None);
    // an inlay's flat end mill sets no floor
    let mut r = params(K::Inlay);
    r.tool2 = Some("f3".into());
    on_change(K::Inlay, S::Tool2, &mut r);
    assert_eq!(r.flat, None);
}

#[test]
fn typing_a_relief_depth_stops_it_following_the_model() {
    let mut p = params(K::Relief);
    assert!(depth_follows_model(&p));
    on_change(K::Relief, S::Depth, &mut p);
    assert!(p.d_man && !depth_follows_model(&p));
    let mut q = params(K::Pocket);
    on_change(K::Pocket, S::Depth, &mut q);
    assert!(!q.d_man);
}

#[test]
fn custom_feeds_of_the_second_tool_follow_the_toggle() {
    let mut p = params(K::Inlay);
    p.custom = Some(CustomFeeds::default());
    on_change(K::Inlay, S::Custom, &mut p);
    assert!(p.custom2.is_some(), "an inlay has two tools");
    p.custom = None;
    on_change(K::Inlay, S::Custom, &mut p);
    assert!(p.custom2.is_none());
    let mut q = params(K::Pocket);
    q.custom = Some(CustomFeeds::default());
    on_change(K::Pocket, S::Custom, &mut q);
    assert!(q.custom2.is_none(), "a pocket has one tool");
    let mut v = params(K::VCarve);
    v.tool2 = Some("f3".into());
    v.flat = Some(1.0);
    v.custom = Some(CustomFeeds::default());
    on_change(K::VCarve, S::Custom, &mut v);
    assert!(
        v.custom2.is_some(),
        "a V-carve with a floor-clearing end mill has two tools"
    );
}

#[test]
fn default_values_are_stored_as_not_set() {
    let mut p = params(K::Draw);
    p.repeat = Some(1);
    p.dwell = Some(0.0);
    on_change(K::Draw, S::Repeat, &mut p);
    on_change(K::Draw, S::Dwell, &mut p);
    assert_eq!((p.repeat, p.dwell), (None, None));
    p.repeat = Some(3);
    on_change(K::Draw, S::Repeat, &mut p);
    assert_eq!(p.repeat, Some(3));
    let mut v = params(K::VCarve);
    v.flat_stock = Some(0.0);
    on_change(K::VCarve, S::FlatStock, &mut v);
    assert_eq!(v.flat_stock, None);
    let mut ph = params(K::Photo);
    ph.f_so = Some(100.0);
    on_change(K::Photo, S::FinishStepover, &mut ph);
    assert_eq!(ph.f_so, None);
    // a relief's finishing stepover of 100 % is a value of its own
    let mut r = params(K::Relief);
    r.f_so = Some(100.0);
    on_change(K::Relief, S::FinishStepover, &mut r);
    assert_eq!(r.f_so, Some(100.0));
}

#[test]
fn defaults_lie_in_their_ranges() {
    for k in OpKind::ALL {
        for s in [
            S::Lift,
            S::Repeat,
            S::Dwell,
            S::Join,
            S::WallLeave,
            S::CornerSlow,
            S::HelixCircle,
            S::HelixAngle,
            S::Adaptive,
            S::Trochoidal,
            S::TabCount,
            S::TabWidth,
            S::TabHeight,
            S::HatchAngle,
            S::Fit,
            S::RoughLeave,
            S::PassDepth,
            S::RoughStepover,
            S::FinishStepover,
        ] {
            let (lo, hi) = range(k, s);
            let d = default(k, s).unwrap();
            assert!(lo <= d && d <= hi, "{k:?} {s:?}: {d} outside {lo}..{hi}");
        }
    }
    assert_eq!(default_lead(None), 3.0);
    assert_eq!(default_lead(Some(0.5)), 1.0);
    assert_eq!(default_lead(Some(6.0)), 6.0);
}

#[test]
fn every_kind_shows_depth_and_tool_and_a_profile_offers_the_three_sides() {
    for k in OpKind::ALL {
        let p = params(k);
        assert!(shows(k, S::Depth, &p) && shows(k, S::Tool, &p), "{k:?}");
        assert!(k.choices().contains(&k), "{k:?}");
        assert_eq!(k.choices().len(), if k.is_profile() { 3 } else { 1 });
        assert!(!settings(k).is_empty());
    }
}

#[test]
fn a_bore_shows_its_helix_angle_and_takes_a_cutter_that_is_full_width_at_the_tip() {
    let p = params(K::Bore);
    assert!(shows(K::Bore, S::BoreAngle, &p) && shows(K::Bore, S::PassDepth, &p));
    for k in OpKind::ALL {
        assert_eq!(shows(k, S::BoreAngle, &params(k)), k == K::Bore, "{k:?}");
    }
    for hidden in [
        S::Tabs,
        S::Helix,
        S::HelixAngle,
        S::Lead,
        S::Ramp,
        S::Finish,
    ] {
        assert!(!shows(K::Bore, hidden, &p), "{hidden:?}");
    }
    let tool = |shape: &str| {
        let mut t = crate::shapes::seed_tools().remove(0);
        t.shape = shape.into();
        t
    };
    for (shape, fits) in [
        ("flat", true),
        ("bull", true),
        ("ball", false),
        ("vbit", false),
        ("pen", false),
    ] {
        assert_eq!(K::Bore.tool_fits(&tool(shape)), fits, "{shape}");
    }
    assert!(!K::Bore.is_profile() && K::Bore.choices() == [K::Bore]);
}

/// The pen's pause after it goes down is not called "Rest": that word is the rest tool's, and one translation key cannot
/// mean both (Italian read "Pausa" for the rest tool).
#[test]
fn the_pen_pause_and_the_rest_tool_have_their_own_labels() {
    let dwell = Setting::Dwell.spec(OpKind::Draw).unwrap().label;
    assert_eq!(dwell, "Pause");
    for k in OpKind::ALL {
        if let Ok(rest) = Setting::Rest.spec(k) {
            assert_ne!(rest.label, dwell, "{k:?}");
        }
    }
}

/// The operation's card, the generator's note and the check of the program agree on what goes too deep: the depth that is cut, which
/// *Cut through* sets, not the one typed before it was turned on.
#[test]
fn the_card_warns_of_the_depth_that_is_cut() {
    use crate::checks::{self, Kind, THROUGH_SLACK};
    use crate::toolpath::NoteCode;
    let file = include_str!("../../tests/data/outside_holes.project.json");
    let made = |through, below: f64, offset| {
        let mut d = crate::load_project(file).unwrap().data;
        d.ops.truncate(1);
        let (t, p) = (d.stock.t, &mut d.ops[0].p);
        (p.through, p.depth, p.through_offset) = (through, t + below, offset);
        p.air = false;
        let out = crate::generate(&d, crate::Units::Metric).unwrap();
        let found = checks::run(&d, &out);
        let table = found.iter().any(|f| f.kind == Kind::Spoilboard);
        let noted = |n: &crate::toolpath::Note| n.code == NoteCode::DepthExceedsStock;
        assert_eq!(out.notes.iter().any(noted), table, "{below} {offset:?}");
        (depth::too_deep_for_stock(&d.ops[0].p, t), table)
    };
    assert_eq!(made(true, 9., None), (false, false));
    assert_eq!(made(true, -1., Some(0.3)), (false, false));
    assert_eq!(made(true, -1., Some(0.5)), (true, true));
    assert_eq!(made(true, -1., Some(0.7)), (true, true));
    assert_eq!(made(false, 0., Some(9.)), (false, false));
    assert_eq!(made(false, 0.7, None), (true, true));
    assert_eq!(made(false, 0.2, None), (false, false));
    // both sides of the one limit
    for (past, too_deep) in [(0.0, false), (0.004, false), (0.006, true)] {
        let below = THROUGH_SLACK + past;
        assert_eq!(made(true, -1., Some(below)), (too_deep, too_deep));
        assert_eq!(made(false, below, None), (too_deep, too_deep));
    }
}

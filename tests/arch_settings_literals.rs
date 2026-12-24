//! Ext 7a: the values the strategies fall back on and clamp to, against the operation table (`opkind::default`,
//! `opkind::range`). Judged on the G-code: a setting left unset writes the same program as the table's default typed in, and a
//! value beyond the card's limits writes the same program as the limit, where the strategy agrees with the table.
//!
//! These tests assert what the code does now; a pinned disagreement says so in a
//! `// characterization: current behaviour, see ...` comment. The strategies keep their literals until they read a resolved
//! operation (Ext 7b–7c).
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Operation, ProjectData, Relief};
use patiocnc_core::opkind::{self, OpKind, Setting};
use patiocnc_core::{generate, load_project, shapes, Units};

fn tool(d: &ProjectData, shape: &str, max_dia: f64) -> String {
    d.tools
        .iter()
        .find(|t| t.shape == shape && t.dia <= max_dia)
        .unwrap_or_else(|| panic!("no {shape} up to {max_dia} mm"))
        .id
        .clone()
}

/// One operation of `kind` with a flat end mill on `shapes`, in a 120 x 80 x 12 mm stock.
fn one_op(
    kind: OpKind,
    shapes_of: impl Fn(Option<OperationId>) -> Vec<patiocnc_core::model::LoopData>,
) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (120.0, 80.0, 12.0);
    let mut p = shapes::default_op_params(&tool(&d, "flat", 6.5));
    p.kind = kind;
    p.depth = 6.0;
    p.pass_depth = Some(2.0);
    let id = OperationId::from_wire(1);
    d.ops.push(Operation {
        name: String::new(),
        id: id.unwrap(),
        p,
    });
    d.loops = shapes_of(id);
    d.oid = 1;
    d.act = id;
    d
}

/// A rectangle and a narrow slot, so corners, tabs and clearing rings all show.
fn rects(id: Option<OperationId>) -> Vec<patiocnc_core::model::LoopData> {
    vec![
        shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, id),
        shapes::new_rect([90.0, 20.0], [110.0, 60.0], 0.0, id),
    ]
}

fn circle(id: Option<OperationId>) -> Vec<patiocnc_core::model::LoopData> {
    vec![shapes::new_circle([60.0, 40.0], 12.0, id)]
}

/// The pen drawing of the hardware test, its real (second) operation.
fn draw() -> ProjectData {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/hardware_pen_test.project.json");
    let mut d = load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data;
    d.ops.remove(0);
    d
}

/// An inlay pocket and plug on one rectangle, as the Inlay command makes them; the plug is the second operation.
fn inlay() -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (120.0, 80.0, 12.0);
    let mut r = shapes::new_rect([20.0, 20.0], [60.0, 50.0], 0.0, None);
    r.id = patiocnc_core::ids::ObjectId::from_wire(1);
    d.loops.push(r);
    d.sid = 1;
    let sel = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(&mut d, &sel, OpKind::Inlay).is_none());
    assert_eq!(d.ops[1].p.kind, OpKind::Plug);
    d
}

/// A 20 mm pyramid relief, roughed with a flat end mill and finished with a ball nose.
fn relief() -> ProjectData {
    let (a, b, c, e, top) = (
        [0.0f32, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 0.0],
        [10.0f32, 10.0, 10.0],
    );
    let mut stl = vec![0u8; 80];
    let tris = [
        [a, b, top],
        [b, c, top],
        [c, e, top],
        [e, a, top],
        [a, c, b],
        [a, e, c],
    ];
    stl.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        stl.extend([0u8; 12]);
        for v in t {
            for x in v {
                stl.extend(x.to_le_bytes());
            }
        }
        stl.extend([0u8; 2]);
    }
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (40.0, 40.0, 12.0);
    let mut rel = Relief::from_stl(&stl, "pyramid", 0.5).unwrap();
    (rel.x, rel.y) = (10.0, 10.0);
    d.relief = Some(rel);
    let mut p = shapes::default_op_params(&tool(&d, "ball", 4.0));
    p.kind = OpKind::Relief;
    (p.depth, p.d_man, p.pass_depth) = (6.0, true, Some(1.5));
    let rough = tool(&d, "flat", 3.5);
    // a stepover of its own that is not the table's
    d.tools.iter_mut().find(|t| t.id == rough).unwrap().so = 30.0;
    p.tool2 = Some(rough);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    d
}

/// Whether two settings of operation `op` write the same program. Both must write one.
fn same(d: &ProjectData, op: usize, a: impl Fn(&mut OpParams), b: impl Fn(&mut OpParams)) -> bool {
    let run = |f: &dyn Fn(&mut OpParams)| {
        let mut d = d.clone();
        f(&mut d.ops[op].p);
        generate(&d, Units::Metric).unwrap().lines
    };
    let (x, y) = (run(&a), run(&b));
    assert!(x.len() > 10 && y.len() > 10);
    x == y
}

fn dflt(kind: OpKind, s: Setting) -> f64 {
    opkind::default(kind, s).unwrap()
}

fn lo(kind: OpKind, s: Setting) -> f64 {
    opkind::range(kind, s).0
}

fn hi(kind: OpKind, s: Setting) -> f64 {
    opkind::range(kind, s).1
}

// ------------------------------------------------------------------------------------------------------------------- profiles

#[test]
fn a_profiles_tabs_and_helix_fall_back_on_the_tables_defaults() {
    use OpKind::Outside as K;
    let mut d = one_op(K, rects);
    (d.ops[0].p.tabs, d.ops[0].p.helix) = (true, true);
    // each of them reaches the program
    assert!(!same(&d, 0, |p| p.tab_n = None, |p| p.tab_n = Some(6.0)));
    assert!(!same(&d, 0, |p| p.tab_w = None, |p| p.tab_w = Some(8.0)));
    assert!(!same(&d, 0, |p| p.tab_h = None, |p| p.tab_h = Some(3.0)));
    assert!(!same(
        &d,
        0,
        |p| p.helix_d = None,
        |p| p.helix_d = Some(150.0)
    ));
    assert!(!same(
        &d,
        0,
        |p| p.helix_a = None,
        |p| p.helix_a = Some(6.0)
    ));
    assert!(same(
        &d,
        0,
        |p| p.tab_n = None,
        |p| p.tab_n = Some(dflt(K, Setting::TabCount))
    ));
    assert!(same(
        &d,
        0,
        |p| p.tab_w = None,
        |p| p.tab_w = Some(dflt(K, Setting::TabWidth))
    ));
    assert!(same(
        &d,
        0,
        |p| p.tab_h = None,
        |p| p.tab_h = Some(dflt(K, Setting::TabHeight))
    ));
    assert!(same(
        &d,
        0,
        |p| p.helix_d = None,
        |p| p.helix_d = Some(dflt(K, Setting::HelixCircle))
    ));
    assert!(same(
        &d,
        0,
        |p| p.helix_a = None,
        |p| p.helix_a = Some(dflt(K, Setting::HelixAngle))
    ));
    // and the helix is clamped to the card's limits
    for s in [Setting::HelixCircle, Setting::HelixAngle] {
        let set = move |v: f64| {
            move |p: &mut OpParams| match s {
                Setting::HelixCircle => p.helix_d = Some(v),
                _ => p.helix_a = Some(v),
            }
        };
        assert!(
            same(&d, 0, set(lo(K, s) * 0.5), set(lo(K, s))),
            "{s:?} below"
        );
        assert!(
            same(&d, 0, set(hi(K, s) * 2.0), set(hi(K, s))),
            "{s:?} above"
        );
    }
    // characterization: current behaviour, see toolpath::strategy::prepare_cut: the tab height is not clamped to the card's
    // lowest (0.2 mm): a lower one cuts lower tabs
    let h = lo(K, Setting::TabHeight);
    assert!(!same(
        &d,
        0,
        |p| p.tab_h = Some(h / 2.0),
        |p| p.tab_h = Some(h)
    ));
}

// ------------------------------------------------------------------------------------------------------------------- pockets

#[test]
fn a_pockets_clearing_falls_back_on_and_is_clamped_to_the_table() {
    use OpKind::Pocket as K;
    for (s, on) in [(Setting::Adaptive, true), (Setting::Trochoidal, false)] {
        let mut d = one_op(K, rects);
        (d.ops[0].p.adaptive, d.ops[0].p.troch) = (on, !on);
        let set = move |v: Option<f64>| {
            move |p: &mut OpParams| {
                if on {
                    p.adaptive_so = v
                } else {
                    p.troch_so = v
                }
            }
        };
        assert!(
            !same(&d, 0, set(None), set(Some(dflt(K, s) * 1.5))),
            "{s:?} reaches the program"
        );
        assert!(
            same(&d, 0, set(None), set(Some(dflt(K, s)))),
            "{s:?} default"
        );
        assert!(
            same(&d, 0, set(Some(lo(K, s) / 2.0)), set(Some(lo(K, s)))),
            "{s:?} below"
        );
        assert!(
            same(&d, 0, set(Some(hi(K, s) * 2.0)), set(Some(hi(K, s)))),
            "{s:?} above"
        );
    }
}

#[test]
fn the_corner_slowdown_is_not_held_to_the_cards_limits() {
    use OpKind::Pocket as K;
    let d = one_op(K, rects);
    let (l, h) = opkind::range(K, Setting::CornerSlow);
    // characterization: current behaviour, see toolpath::strategy::prepare_cut: any percentage between 0 and 100 slows the
    // corners, the card allows 10 to 95
    assert!(!same(
        &d,
        0,
        |p| p.cslow = Some(l / 2.0),
        |p| p.cslow = Some(l)
    ));
    assert!(!same(
        &d,
        0,
        |p| p.cslow = Some((h + 100.0) / 2.0),
        |p| p.cslow = Some(h)
    ));
    // and the table's value is the one it gets when it is turned on, not what it is when not set
    assert!(!same(
        &d,
        0,
        |p| p.cslow = None,
        |p| p.cslow = Some(dflt(K, Setting::CornerSlow))
    ));
}

// ------------------------------------------------------------------------------------------------------------------- bore

#[test]
fn a_bores_helix_angle_falls_back_on_and_is_clamped_to_the_table() {
    use OpKind::Bore as K;
    let s = Setting::BoreAngle;
    let d = one_op(K, circle);
    assert!(!same(
        &d,
        0,
        |p| p.helix_a = None,
        |p| p.helix_a = Some(6.0)
    ));
    assert!(same(
        &d,
        0,
        |p| p.helix_a = None,
        |p| p.helix_a = Some(dflt(K, s))
    ));
    assert!(same(
        &d,
        0,
        |p| p.helix_a = Some(lo(K, s) / 2.0),
        |p| p.helix_a = Some(lo(K, s))
    ));
    assert!(same(
        &d,
        0,
        |p| p.helix_a = Some(hi(K, s) * 2.0),
        |p| p.helix_a = Some(hi(K, s))
    ));
}

// ------------------------------------------------------------------------------------------------------------------- draw

#[test]
fn a_drawings_lift_repeat_and_dwell_follow_the_table() {
    use OpKind::Draw as K;
    let d = draw();
    assert_eq!(d.ops[0].p.kind, K);
    assert!(!same(&d, 0, |p| p.lift = None, |p| p.lift = Some(1.0)));
    assert!(!same(&d, 0, |p| p.repeat = None, |p| p.repeat = Some(2)));
    assert!(!same(&d, 0, |p| p.dwell = None, |p| p.dwell = Some(1.0)));
    assert!(same(
        &d,
        0,
        |p| p.lift = None,
        |p| p.lift = Some(dflt(K, Setting::Lift))
    ));
    assert!(same(
        &d,
        0,
        |p| p.repeat = None,
        |p| p.repeat = Some(dflt(K, Setting::Repeat) as u32)
    ));
    assert!(same(
        &d,
        0,
        |p| p.dwell = None,
        |p| p.dwell = Some(dflt(K, Setting::Dwell))
    ));
    let (rl, rh) = opkind::range(K, Setting::Repeat);
    assert!(same(
        &d,
        0,
        |p| p.repeat = Some(0),
        |p| p.repeat = Some(rl as u32)
    ));
    assert!(same(
        &d,
        0,
        |p| p.repeat = Some(rh as u32 + 5),
        |p| p.repeat = Some(rh as u32)
    ));
    let dh = hi(K, Setting::Dwell);
    assert!(same(
        &d,
        0,
        |p| p.dwell = Some(dh * 2.0),
        |p| p.dwell = Some(dh)
    ));
    // characterization: current behaviour, see toolpath::strategy::draw: a pen lift under the card's lowest (0.1 mm) is
    // used as it is
    let l = lo(K, Setting::Lift);
    assert!(!same(
        &d,
        0,
        |p| p.lift = Some(l / 2.0),
        |p| p.lift = Some(l)
    ));
    // characterization: current behaviour, see toolpath::strategy::draw: an unset join never joins, while the table's 0.5 mm
    // is the gap a turned-on join starts with; this drawing has no gap that short, so both write the same program
    assert!(same(
        &d,
        0,
        |p| p.join = None,
        |p| p.join = Some(dflt(K, Setting::Join))
    ));
}

// ------------------------------------------------------------------------------------------------------------------- inlay plug

#[test]
fn a_plugs_fit_falls_back_on_the_table_but_has_no_upper_limit() {
    use OpKind::Plug as K;
    let d = inlay();
    // (the room under the plug; 0.3 mm since M23)
    assert!(!same(&d, 1, |p| p.fit = None, |p| p.fit = Some(0.5)));
    assert!(same(
        &d,
        1,
        |p| p.fit = None,
        |p| p.fit = Some(dflt(K, Setting::Fit))
    ));
    assert!(same(
        &d,
        1,
        |p| p.fit = Some(-1.0),
        |p| p.fit = Some(lo(K, Setting::Fit))
    ));
    // characterization: current behaviour, see toolpath::strategy::inlay: a room under the plug over the card's largest (2 mm) is
    // used as it is
    let h = hi(K, Setting::Fit);
    // (not a whole millimetre more: with 3 mm of room nothing of a plug 3 mm deep is left, and the plug is refused)
    assert!(!same(&d, 1, |p| p.fit = Some(h + 0.5), |p| p.fit = Some(h)));
}

// ------------------------------------------------------------------------------------------------------------------- relief

#[test]
fn a_reliefs_roughing_leave_falls_back_on_and_is_clamped_to_the_table() {
    use OpKind::Relief as K;
    let s = Setting::RoughLeave;
    let d = relief();
    assert!(!same(
        &d,
        0,
        |p| p.r_leave = None,
        |p| p.r_leave = Some(1.0)
    ));
    assert!(same(
        &d,
        0,
        |p| p.r_leave = None,
        |p| p.r_leave = Some(dflt(K, s))
    ));
    assert!(same(
        &d,
        0,
        |p| p.r_leave = Some(-1.0),
        |p| p.r_leave = Some(lo(K, s))
    ));
    assert!(same(
        &d,
        0,
        |p| p.r_leave = Some(hi(K, s) * 2.0),
        |p| p.r_leave = Some(hi(K, s))
    ));
    // characterization: current behaviour, see toolpath::strategy::relief: an unset stepover is the tool's own, not the
    // table's (which is what the card shows with no tool to follow)
    let so = d
        .tools
        .iter()
        .find(|t| Some(&t.id) == d.ops[0].p.tool2.as_ref())
        .unwrap()
        .so;
    assert_ne!(so, dflt(K, Setting::RoughStepover));
    assert!(same(&d, 0, |p| p.r_so = None, |p| p.r_so = Some(so)));
    assert!(!same(
        &d,
        0,
        |p| p.r_so = None,
        |p| p.r_so = Some(dflt(K, Setting::RoughStepover))
    ));
}

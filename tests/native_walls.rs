//! CV3c: native arcs restored on compensated walls and as helices export through the independent cross-check, with a lead and
//! on a post that writes helical arcs (review of #250: a feed that went nowhere before the first arc was left in the program).
//! Cut through (main's #262) on a native shape takes the same native path as the depth it stands for.
use crate::common::replay_problems;
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::{Dialect, Package, PropValue};
use patiocnc_core::toolpath::generate_with;
use patiocnc_core::{generate, ids, machines, shapes, Units};
use std::collections::BTreeMap;

/// A circle of radius `r` about (50, 50) as a native contour of two half arcs.
fn native_circle(r: f64) -> LoopData {
    let c = patiocnc_core::curve::Contour::new([50.0 + r, 50.0])
        .arc([50.0 - r, 50.0], 1.0)
        .arc([50.0 + r, 50.0], 1.0)
        .close()
        .expect("a circle");
    let mut l =
        shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None).expect("a shape");
    l.set_native(c, None).expect("native");
    l
}

/// One operation of `kind` on a native circle with the 6 mm tool, ramping in, arcs on.
fn job(kind: OpKind, r: f64, lead: Option<f64>) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops = vec![native_circle(r)];
    ids::normalize(&mut d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    shapes::add_operation(&mut d, &sel, kind);
    let tool = d
        .tools
        .iter()
        .find(|t| (t.dia - 6.0).abs() < 0.01)
        .expect("a 6 mm tool")
        .id
        .clone();
    let p = &mut d.ops[0].p;
    p.kind = kind;
    p.tool = tool;
    p.depth = 3.0;
    p.pass_depth = Some(1.0);
    p.ramp = true;
    p.tabs = false;
    p.lead = lead;
    machines::set_prop(
        d.machine.get_or_insert_with(Default::default),
        "arcs",
        PropValue::Bool(true),
    );
    d
}

/// The built-in GRBL post with helical arcs (as `tests/bore.rs` builds it).
fn helical() -> Package {
    let src = Dialect::Grbl
        .source()
        .replace("arcs = \"xy\" ", "arcs = \"helical\" ")
        .replace(
            "on_circular = \"{G} {X} {Y} {I} {J} {F}\"",
            "on_circular = \"{G} {X} {Y} {Z} {I} {J} {F}\"",
        );
    assert!(src.contains("arcs = \"helical\"") && src.contains("{Z} {I}"));
    Package::load("test:native_walls/post.toml", &src).expect("a post")
}

fn arcs(text: &[String]) -> usize {
    text.iter()
        .filter(|l| l.starts_with("G2 ") || l.starts_with("G3 "))
        .count()
}

#[test]
fn walls_with_a_lead_export_with_arcs() {
    for kind in [OpKind::Outside, OpKind::Inside] {
        for r in [25.0, 6.0] {
            for units in [Units::Metric, Units::Imperial] {
                for dir in ["climb", "conv"] {
                    let mut d = job(kind, r, Some(3.0));
                    d.ops[0].p.dir = dir.into();
                    let what = format!("{kind:?} r{r} {units:?} {dir}");
                    let o = generate(&d, units).unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert!(arcs(&o.lines) > 0, "{what}: no arcs");
                    let bad = replay_problems(&d, &o, units);
                    assert!(bad.is_empty(), "{what}: {bad:?}");
                }
            }
        }
    }
}

#[test]
fn native_helices_export_on_a_helical_post() {
    let props: BTreeMap<String, PropValue> = [("arcs".to_string(), PropValue::Bool(true))].into();
    for kind in [
        OpKind::Online,
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Pocket,
    ] {
        for r in [25.0, 6.0] {
            let d = job(kind, r, None);
            let o = generate_with(&d, Units::Metric, &helical(), &props)
                .unwrap_or_else(|e| panic!("{kind:?} r{r}: {e}"));
            // the ramp down a wide wall is one or more helical arcs (a 3 mm wall radius enters another way)
            let helix = o
                .lines
                .iter()
                .any(|l| (l.starts_with("G2 ") || l.starts_with("G3 ")) && l.contains(" Z"));
            assert!(helix || r < 10.0, "{kind:?} r{r}: no helix");
            let bad = replay_problems(&d, &o, Units::Metric);
            assert!(bad.is_empty(), "{kind:?} r{r}: {bad:?}");
        }
    }
}

/// Cut through (main's #262, merged into the native curves sprint): its depth, the stock's thickness and the offset, is
/// resolved before generation, so a native wall cut through is the program of the same native wall at that depth, its
/// arcs restored, and it replays clean.
#[test]
fn cut_through_a_native_wall_is_the_wall_at_that_depth() {
    for kind in [OpKind::Outside, OpKind::Inside, OpKind::Pocket] {
        let mut set = job(kind, 25.0, None);
        let t = set.stock.t;
        assert!(t > 1.0, "a stock to cut through");
        set.ops[0].p.depth = t + 0.2;
        let mut through = job(kind, 25.0, None);
        through.ops[0].p.through = true;
        through.ops[0].p.through_offset = Some(0.2);
        assert!(set.loops[0].is_native() && through.loops[0].is_native());
        let a = generate(&set, Units::Metric).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        let b = generate(&through, Units::Metric).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_eq!(a.lines, b.lines, "{kind:?}");
        assert!(arcs(&b.lines) > 0, "{kind:?}: no arcs");
        let bad = replay_problems(&through, &b, Units::Metric);
        assert!(bad.is_empty(), "{kind:?}: {bad:?}");
    }
}

use super::super::tests::{env, new_op, tool};
use super::super::*;
use crate::model::CustomFeeds;

fn tools(main: Option<Tool>, second: Option<Tool>, detail: Option<Tool>) -> OpTools {
    OpTools {
        main,
        second,
        detail,
    }
}

fn relief_of(p: &OpParams, t: &OpTools, e: &OpEnv) -> ReliefSettings {
    let op = resolve(p, t, e).unwrap();
    assert!(op.cut().is_none() && op.photo().is_none());
    op.relief().unwrap().clone()
}

fn photo_of(p: &OpParams, t: &OpTools, e: &OpEnv) -> PhotoSettings {
    let op = resolve(p, t, e).unwrap();
    assert!(op.cut().is_none() && op.relief().is_none());
    op.photo().unwrap().clone()
}

fn feeds(feed: f64) -> Option<CustomFeeds> {
    Some(CustomFeeds {
        feed: Some(feed),
        ..Default::default()
    })
}

/// A new relief: finishing and roughing on, the model's height for its depth, the roughing end mill and the detail tool as the
/// roles name them.
#[test]
fn a_new_relief_resolves_to_its_defaults() {
    let e = env(5.0);
    let mut p = new_op(OpKind::Relief);
    let s = relief_of(&p, &tools(Some(tool("ball")), None, None), &e);
    assert_eq!(
        s,
        ReliefSettings {
            manual_depth: None,
            stock: StockSize {
                w: 200.0,
                h: 100.0,
                t: 18.0
            },
            heights: Heights {
                z0: 0.0,
                safe_z: 5.0,
                hop: 1.0
            },
            leave: 0.3,
            main: Some(tool("ball")),
            held: Held::default(),
            finish: Some(ReliefFinish {
                usable: true,
                stepover: 40.0,
                lines: Lines::X
            }),
            rough: Some(ReliefRough { mill: None }),
            detail: None,
        }
    );
    // a relief with no tool at all: finishing cannot be used, the strategy says to choose one
    let s = relief_of(&p, &tools(None, None, None), &e);
    assert_eq!((s.main, s.finish.unwrap().usable), (None, false));
    p.d_man = true;
    assert_eq!(
        relief_of(&p, &tools(None, None, None), &e).manual_depth,
        Some(3.0)
    );
}

#[test]
fn relief_settings_hold_their_effective_values() {
    let e = env(0.4);
    let mut p = new_op(OpKind::Relief);
    p.tool2 = Some("r".into());
    p.rest = Some("d".into());
    p.r_leave = Some(9.0);
    p.f_so = Some(12.0);
    p.r_so = Some(55.0);
    p.d_so = Some(-1.0);
    p.pass_depth = Some(0.8);
    p.f_dir = Some("xy".into());
    p.air = true;
    let all = tools(Some(tool("ball")), Some(tool("flat")), Some(tool("ball")));
    let s = relief_of(&p, &all, &e);
    assert_eq!(s.leave, 5.0, "at most 5 mm");
    assert_eq!(
        s.heights,
        Heights {
            z0: 10.0,
            safe_z: 10.4,
            hop: 0.4
        },
        "an air cut lifts by the depth as entered"
    );
    let f = s.finish.unwrap();
    assert_eq!((f.stepover, f.lines), (12.0, Lines::Both));
    assert_eq!(
        s.rough.unwrap().mill.unwrap(),
        RoughMill {
            tool: tool("flat"),
            held: Held::default(),
            pass: 0.8,
            stepover: 55.0
        }
    );
    assert_eq!(
        s.detail.unwrap(),
        ReliefDetail {
            tool: tool("ball"),
            stepover: 40.0
        },
        "a non-positive detail stepover is the tool's"
    );
    for (dir, lines) in [
        (None, Lines::X),
        (Some("y"), Lines::Y),
        (Some("z"), Lines::X),
    ] {
        p.f_dir = dir.map(Into::into);
        assert_eq!(
            relief_of(&p, &all, &e).finish.unwrap().lines,
            lines,
            "{dir:?}"
        );
    }

    // roughing off: no end mill; finishing off: no detail tool, no finishing feeds
    p.r_off = true;
    assert_eq!(relief_of(&p, &all, &e).rough, None);
    p.r_off = false;
    p.f_off = true;
    p.custom = feeds(4000.0);
    let s = relief_of(&p, &all, &e);
    assert_eq!((s.finish, s.detail), (None, None));
    assert_eq!(
        (s.main, s.held),
        (Some(tool("ball")), Held::default()),
        "the finishing tool's feeds apply only to finishing"
    );

    // the finishing tool's values are checked before its own feeds; the feeds are held to the machine's limits
    p.f_off = false;
    let mut limited = env(5.0);
    limited.limits.feed_max = Some(2500.0);
    p.custom2 = feeds(3000.0);
    let s = relief_of(&p, &all, &limited);
    assert_eq!(s.main.unwrap().feed, 2500.0);
    assert!(s.held.what.contains("feed"), "{}", s.held.what);
    let m = s.rough.unwrap().mill.unwrap();
    assert_eq!(m.tool.feed, 2500.0);
    assert!(m.held.what.contains("feed"), "{}", m.held.what);
    let mut no_feed = tool("ball");
    no_feed.feed = 0.0;
    let s = relief_of(&p, &tools(Some(no_feed), None, None), &e);
    assert!(
        !s.finish.unwrap().usable,
        "custom feeds do not make a tool usable"
    );
}

#[test]
fn photo_settings_hold_their_effective_values() {
    let e = env(5.0);
    let mut p = new_op(OpKind::Photo);
    let vbit = tools(Some(tool("vbit")), None, None);
    assert_eq!(
        photo_of(&p, &vbit, &e),
        PhotoSettings {
            tool: Some(tool("vbit")),
            held: Held::default(),
            stock: StockSize {
                w: 200.0,
                h: 100.0,
                t: 18.0
            },
            heights: Heights {
                z0: 0.0,
                safe_z: 5.0,
                hop: 1.0
            },
            spacing_pct: 100.0,
            lines: Some(Lines::X),
        }
    );
    assert_eq!(photo_of(&p, &tools(None, None, None), &e).tool, None);
    for (so, pct) in [
        (Some(5.0), 20.0),
        (Some(900.0), 400.0),
        (Some(0.0), 100.0),
        (Some(150.0), 150.0),
    ] {
        p.f_so = so;
        assert_eq!(photo_of(&p, &vbit, &e).spacing_pct, pct, "{so:?}");
    }
    for (dir, lines) in [
        (Some("y"), Some(Lines::Y)),
        (Some("xy"), Some(Lines::Both)),
        (Some("z"), None),
    ] {
        p.f_dir = dir.map(Into::into);
        assert_eq!(photo_of(&p, &vbit, &e).lines, lines, "{dir:?}");
    }
    p.custom = feeds(4000.0);
    let mut limited = env(5.0);
    limited.limits.feed_max = Some(2500.0);
    let s = photo_of(&p, &vbit, &limited);
    assert_eq!(s.tool.unwrap().feed, 2500.0);
    assert!(s.held.what.contains("feed"), "{}", s.held.what);
}

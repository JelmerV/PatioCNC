use super::*;
use crate::model::{Hatch, Limits, ProjectData};
use crate::toolpath::input::{self, PlanEnv};
use crate::toolpath::tests::test_module_start;

pub(super) fn tool(shape: &str) -> Tool {
    serde_json::from_value(serde_json::json!({
        "id": "t", "shape": shape, "dia": 0.5, "rpm": 10000.0, "feed": 1500.0, "plunge": 300.0, "so": 40.0, "pd": 1.5,
    }))
    .unwrap()
}

pub(super) fn env(safe: f64) -> OpEnv {
    OpEnv {
        stock_w: 200.0,
        stock_h: 100.0,
        stock_t: 18.0,
        safe,
        limits: Limits::default(),
    }
}

fn with(main: Option<Tool>) -> OpTools {
    OpTools {
        main,
        ..Default::default()
    }
}

/// A new operation of `kind`, as the shape menu makes it.
pub(super) fn new_op(kind: OpKind) -> OpParams {
    let mut p = crate::shapes::default_op_params("t");
    p.kind = kind;
    p
}

fn draw_of(p: &OpParams, safe: f64) -> DrawSettings {
    resolve(p, &with(Some(tool("pen"))), &env(safe))
        .unwrap()
        .draw()
        .unwrap()
        .clone()
}

#[test]
fn a_new_draw_operation_resolves_to_the_defaults() {
    let p = new_op(OpKind::Draw);
    let op = resolve(&p, &with(Some(tool("pen"))), &env(5.0)).unwrap();
    assert_eq!(
        op.common,
        CommonSettings {
            op_kind: OpKind::Draw,
            depth: 3.0,
            air: false,
            pause: None
        }
    );
    assert_eq!(
        op.kind,
        KindSettings::Draw(Box::new(DrawSettings {
            pen: tool("pen"),
            z0: 0.0,
            safe_z: 5.0,
            pen_down: 3.0,
            lift: 2.0,
            hatch: None,
            join: 0.0,
            repeat: 1,
            dwell: None,
        }))
    );
    assert!(op.cut().is_none() && op.drill().is_none());
}

#[test]
fn draw_settings_hold_their_effective_values() {
    let mut p = new_op(OpKind::Draw);
    p.depth = -1.0;
    p.lift = Some(9.0);
    p.join = Some(-1.0);
    p.repeat = Some(50);
    p.dwell = Some(45.0);
    p.hatch = Some(Hatch {
        gap: Some(0.01),
        ..Hatch::default()
    });
    let d = draw_of(&p, 3.0);
    assert_eq!(d.pen_down, 0.0, "the pen never stays above the paper");
    assert_eq!(d.lift, 3.0, "never above the safe height");
    assert_eq!((d.join, d.repeat, d.dwell), (0.0, 20, Some(30.0)));
    let h = d.hatch.unwrap();
    assert_eq!(
        (h.angle, h.gap, h.cross, h.outline),
        (45.0, 0.05, false, true)
    );

    p.lift = Some(0.0);
    p.repeat = Some(0);
    p.dwell = Some(0.0);
    p.hatch = Some(Hatch::default());
    let d = draw_of(&p, 0.0);
    assert_eq!(
        d.lift, 0.1,
        "a zero lift is the default, held to a safe height of at least 0.1 mm"
    );
    assert_eq!((d.repeat, d.dwell), (1, None));
    assert_eq!(d.hatch.unwrap().gap, 0.5, "no gap: the pen's line width");

    p.air = true;
    p.depth = 0.5;
    let d = draw_of(&p, 5.0);
    assert_eq!((d.z0, d.safe_z), (10.0, 15.0));
    // only the operation's own flag makes an air run: there is no project-wide one (slice 8.4)
    p.air = false;
    let op = resolve(&p, &with(Some(tool("pen"))), &env(5.0)).unwrap();
    assert!(!op.common.air);
    assert_eq!(op.draw().unwrap().z0, 0.0);
}

#[test]
fn draw_refuses_what_it_cannot_draw_with() {
    let p = new_op(OpKind::Draw);
    let e = env(5.0);
    assert_eq!(resolve(&p, &with(None), &e), Err(vec![Diag::NoPen]));
    let mut flat = tool("flat");
    assert_eq!(
        resolve(&p, &with(Some(flat.clone())), &e),
        Err(vec![Diag::NotAPen])
    );
    flat.plunge = 0.0;
    assert_eq!(
        resolve(&p, &with(Some(flat)), &e),
        Err(vec![Diag::NotAPen, Diag::PenSpeeds])
    );
    let mut pen = tool("pen");
    pen.feed = f64::NAN;
    assert_eq!(
        resolve(&p, &with(Some(pen)), &e),
        Err(vec![Diag::PenSpeeds])
    );
    assert_eq!(
        Diag::NoPen.text(2),
        "Operation 3: choose a pen (Manage… to create one)"
    );
}

#[test]
fn drill_settings_hold_the_common_cut_and_the_hop() {
    let mut p = new_op(OpKind::Drill);
    let op = resolve(&p, &with(Some(tool("flat"))), &env(5.0)).unwrap();
    let (cut, drill) = op.drill().unwrap();
    assert_eq!(op.cut(), Some(cut));
    assert_eq!(
        *cut,
        CommonCutSettings {
            tool: tool("flat"),
            held: Held::default(),
            z0: 0.0,
            safe_z: 5.0,
            pass: 1.5,
            ramp: true,
            dir: CutDir::Climb,
        },
        "no peck: the tool's depth per pass"
    );
    assert_eq!(drill.hop, 1.0);
    assert_eq!(
        resolve(&p, &with(Some(tool("flat"))), &env(0.4))
            .unwrap()
            .drill()
            .unwrap()
            .1
            .hop,
        0.4
    );

    p.pass_depth = Some(0.7);
    p.air = true;
    p.custom = Some(CustomFeeds {
        feed: Some(4000.0),
        plunge: Some(-1.0),
        ..Default::default()
    });
    let mut e = env(5.0);
    e.limits.feed_max = Some(2500.0);
    let op = resolve(&p, &with(Some(tool("flat"))), &e).unwrap();
    let cut = op.cut().unwrap();
    assert_eq!((cut.pass, cut.z0, cut.safe_z), (0.7, 10.0, 15.0));
    assert_eq!((cut.tool.feed, cut.tool.plunge), (2500.0, 300.0));
    assert!(cut.held.what.contains("feed"), "{}", cut.held.what);
}

#[test]
fn cutting_kinds_refuse_what_they_cannot_cut_with() {
    let e = env(5.0);
    for kind in [
        OpKind::Drill,
        OpKind::Outside,
        OpKind::Pocket,
        OpKind::VCarve,
        OpKind::Bore,
        OpKind::Inlay,
        OpKind::Plug,
        OpKind::Flute,
    ] {
        let mut p = new_op(kind);
        assert_eq!(resolve(&p, &with(None), &e), Err(vec![Diag::NoTool]));
        assert_eq!(
            resolve(&p, &with(Some(tool("pen"))), &e),
            Err(vec![Diag::PenCannotCut])
        );
        p.depth = 0.0;
        assert_eq!(
            resolve(&p, &with(Some(tool("flat"))), &e),
            Err(vec![Diag::Depth])
        );
    }
    // the kinds that cut a height map word their own refusals: the model comes first
    for kind in [OpKind::Relief, OpKind::Photo] {
        let op = resolve(&new_op(kind), &with(None), &e).unwrap();
        assert!(op.cut().is_none(), "{kind:?}");
    }
    // a flute needs no stepover; a cutting kind does
    let mut no_so = tool("flat");
    no_so.so = 0.0;
    assert!(resolve(&new_op(OpKind::Flute), &with(Some(no_so.clone())), &e).is_ok());
    assert_eq!(
        resolve(&new_op(OpKind::Outside), &with(Some(no_so)), &e),
        Err(vec![Diag::CutValues])
    );
    let mut no_pass = tool("flat");
    no_pass.pd = 0.0;
    assert_eq!(
        resolve(&new_op(OpKind::Flute), &with(Some(no_pass)), &e),
        Err(vec![Diag::CutValues])
    );
}

#[test]
fn a_new_profile_and_pocket_resolve_to_the_defaults() {
    let e = env(5.0);
    let flat = tool("flat");
    for kind in [OpKind::Outside, OpKind::Inside, OpKind::Online] {
        let op = resolve(&new_op(kind), &with(Some(flat.clone())), &e).unwrap();
        let (cut, s) = op.profile().unwrap();
        assert_eq!(op.cut(), Some(cut));
        assert_eq!((cut.ramp, cut.dir), (true, CutDir::Climb));
        assert_eq!(op.wall(), Some(&s.wall));
        assert_eq!(s.wall, WallSettings::NONE, "{kind:?}");
        assert_eq!((s.tabs.as_ref(), s.lead, s.start_slack), (None, 0.0, 0.0));
        assert!(op.pocket().is_none() && op.drill().is_none());
    }
    let op = resolve(&new_op(OpKind::Pocket), &with(Some(flat)), &e).unwrap();
    let (_, s) = op.pocket().unwrap();
    assert_eq!(
        *s,
        PocketSettings {
            wall: WallSettings::NONE,
            clearing: Clearing::Rings,
            rest: None,
        }
    );
    assert!(op.profile().is_none());
}

/// The wall settings an outside or inside profile and a pocket share, with their effective values; a profile on the line has
/// none, and only a profile has tabs and a lead.
#[test]
fn wall_settings_hold_their_effective_values() {
    let mut p = new_op(OpKind::Outside);
    p.corners = Some("tbone".into());
    p.w_leave = Some(5.0);
    p.f_pass = Some(0.0);
    p.helix = true;
    p.helix_d = Some(1000.0);
    p.helix_a = Some(-1.0);
    p.cslow = Some(40.0);
    p.tabs = true;
    p.tab_h = Some(3.0);
    p.lead = Some(1.5);
    p.dir = "conv".into();
    p.ramp = false;
    let want = WallSettings {
        corners: Some(Corners::TBone),
        finish: Some(WallFinish {
            leave: 2.0,
            step: Some(0.0),
        }),
        helix: Some(Helix {
            dia_pct: 400.0,
            angle: 3.0,
        }),
        slow: 0.4,
    };
    let e = env(5.0);
    let flat = with(Some(tool("flat")));
    for kind in [
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
    ] {
        p.kind = kind;
        let op = resolve(&p, &flat, &e).unwrap();
        let cut = op.cut().unwrap();
        assert_eq!((cut.ramp, cut.dir), (false, CutDir::Conventional));
        let wall = op.wall().unwrap();
        if kind == OpKind::Online {
            assert_eq!(*wall, WallSettings::NONE);
        } else {
            assert_eq!(*wall, want, "{kind:?}");
        }
        match op.profile() {
            Some((_, s)) => {
                assert_eq!(
                    s.tabs,
                    Some(TabSettings {
                        height: 3.0,
                        width: 5.0,
                        count: 4.0
                    })
                );
                assert_eq!(s.lead, if kind == OpKind::Online { 0.0 } else { 1.5 });
                assert_eq!(s.start_slack, 5.0, "the stock to leave as entered");
            }
            None => assert_eq!(kind, OpKind::Pocket),
        }
    }
    p.kind = OpKind::Outside;
    p.corners = Some("dogbone".into());
    p.w_leave = Some(-1.0);
    p.cslow = Some(100.0);
    p.helix_d = Some(50.0);
    p.helix_a = Some(60.0);
    p.dir = "anything".into();
    let op = resolve(&p, &flat, &e).unwrap();
    let w = op.wall().unwrap();
    assert_eq!(w.corners, Some(Corners::Dogbone));
    assert_eq!((w.finish.as_ref(), w.slow), (None, 0.0));
    assert_eq!(
        w.helix,
        Some(Helix {
            dia_pct: 50.0,
            angle: 45.0
        })
    );
    assert_eq!(
        op.cut().unwrap().dir,
        CutDir::Climb,
        "an unknown direction climbs"
    );
    assert_eq!(op.profile().unwrap().1.start_slack, 0.0);
}

#[test]
fn pocket_clearing_and_rest_tool() {
    let mut p = new_op(OpKind::Pocket);
    let e = env(5.0);
    let clearing = |p: &OpParams| {
        resolve(p, &with(Some(tool("flat"))), &e)
            .unwrap()
            .pocket()
            .unwrap()
            .1
            .clearing
            .clone()
    };
    p.troch = true;
    assert_eq!(clearing(&p), Clearing::Trochoidal { step_pct: 20.0 });
    p.troch_so = Some(90.0);
    assert_eq!(clearing(&p), Clearing::Trochoidal { step_pct: 60.0 });
    p.adaptive = true;
    assert_eq!(
        clearing(&p),
        Clearing::Adaptive { stepover: 12.0 },
        "adaptive clearing wins over trochoidal"
    );
    p.adaptive_so = Some(1.0);
    assert_eq!(clearing(&p), Clearing::Adaptive { stepover: 2.0 });

    // the cleanup tool is the pocket's `rest`, never a `tool2` left from another kind
    p.tool2 = Some("other".into());
    let rest = |p: &OpParams, second: Option<Tool>| {
        let tools = OpTools {
            main: Some(tool("flat")),
            second,
            detail: None,
        };
        resolve(p, &tools, &e)
            .unwrap()
            .pocket()
            .unwrap()
            .1
            .rest
            .clone()
    };
    assert_eq!(rest(&p, None), None);
    p.rest = Some("small".into());
    assert_eq!(rest(&p, None), Some(RestTool::Missing));
    let mut small = tool("flat");
    small.dia = 0.2;
    assert_eq!(
        rest(&p, Some(small.clone())),
        Some(RestTool::Tool(Box::new(small)))
    );
}

/// A V-carve's flat depth, its flat end mill ("Clear with") and the floor's cusp, with their effective values; the end mill is
/// the V-carve's `tool2` only, and it clears only under a flat depth.
#[test]
fn vcarve_settings_hold_their_effective_values() {
    let e = env(5.0);
    let vbit = tool("vbit");
    let resolve_with = |p: &OpParams, second: Option<Tool>, e: &OpEnv| {
        let tools = OpTools {
            main: Some(vbit.clone()),
            second,
            detail: None,
        };
        let op = resolve(p, &tools, e).unwrap();
        assert_eq!(op.cut(), op.vcarve().map(|(c, _)| c));
        assert!(op.wall().is_none() && op.pocket().is_none());
        op.vcarve().unwrap().1.clone()
    };
    let mut p = new_op(OpKind::VCarve);
    let none = VCarveSettings {
        flat: None,
        clear: None,
        floor_cusp: None,
    };
    assert_eq!(resolve_with(&p, None, &e), none, "a new V-carve");
    p.rest = Some("t".into());
    p.flat_cusp = Some(-1.0);
    p.flat = Some(1e-7);
    assert_eq!(
        resolve_with(&p, None, &e),
        none,
        "a leftover cleanup tool, a non-positive cusp and flat depth"
    );

    // chosen without a flat depth, the end mill is idle whatever it is
    p.tool2 = Some("t".into());
    p.flat_cusp = Some(0.02);
    let s = resolve_with(&p, Some(tool("pen")), &e);
    assert_eq!(
        (s.flat, s.clear, s.floor_cusp),
        (None, Some(FlatClearing::Idle), Some(0.02))
    );

    p.flat = Some(1.0);
    let clear = |second: Option<Tool>, p: &OpParams, e: &OpEnv| {
        let s = resolve_with(p, second, e);
        assert_eq!(s.flat, Some(1.0));
        s.clear.unwrap()
    };
    assert_eq!(clear(None, &p, &e), FlatClearing::Missing);
    assert_eq!(clear(Some(tool("ball")), &p, &e), FlatClearing::Unfit);
    let mut no_pass = tool("flat");
    no_pass.pd = 0.0;
    assert_eq!(clear(Some(no_pass), &p, &e), FlatClearing::Unfit);
    let mill = |c: FlatClearing| match c {
        FlatClearing::Mill(m) => *m,
        other => panic!("{other:?}"),
    };
    let m = mill(clear(Some(tool("flat")), &p, &e));
    assert_eq!(
        m,
        FlatMill {
            tool: tool("flat"),
            held: Held::default(),
            pass: 1.5,
            wall_stock: 0.0,
        },
        "the end mill's own pass depth, no wall stock"
    );
    p.pass_depth = Some(0.8);
    assert_eq!(mill(clear(Some(tool("flat")), &p, &e)).pass, 0.8);
    p.flat_pass = Some(9.0);
    p.flat_stock = Some(0.3);
    let m = mill(clear(Some(tool("flat")), &p, &e));
    assert_eq!(
        (m.pass, m.wall_stock),
        (1.5, 0.3),
        "never deeper than the end mill's pass depth"
    );

    // the operation's own feeds for the end mill, held to the machine's limits; the V-bit's are `custom`
    p.custom2 = Some(CustomFeeds {
        feed: Some(4000.0),
        ..Default::default()
    });
    let mut limited = env(5.0);
    limited.limits.feed_max = Some(2500.0);
    let m = mill(clear(Some(tool("flat")), &p, &limited));
    assert_eq!(m.tool.feed, 2500.0);
    assert!(m.held.what.contains("feed"), "{}", m.held.what);
    assert_eq!(
        resolve(
            &p,
            &OpTools {
                main: Some(vbit.clone()),
                second: Some(tool("flat")),
                detail: None
            },
            &limited
        )
        .unwrap()
        .cut()
        .unwrap()
        .tool
        .feed,
        1500.0
    );
}

/// A bore's helix angle, with its default and limits, beside its common cutting settings.
#[test]
fn bore_settings_hold_the_helix_angle() {
    let e = env(5.0);
    let mut p = new_op(OpKind::Bore);
    let angle = |p: &OpParams| {
        let op = resolve(p, &with(Some(tool("flat"))), &e).unwrap();
        assert_eq!(op.cut(), op.bore().map(|(c, _)| c));
        op.bore().unwrap().1.angle
    };
    assert_eq!(angle(&p), 3.0, "a new bore");
    for (asked, got) in [
        (Some(0.0), 3.0),
        (Some(0.1), 0.5),
        (Some(60.0), 45.0),
        (Some(10.0), 10.0),
    ] {
        p.helix_a = asked;
        assert_eq!(angle(&p), got, "{asked:?}");
    }
}

/// Profile and Pocket settings survive a change of kind and back, as Draw's do: resolving never writes `OpParams`.
#[test]
fn wall_settings_survive_a_kind_change() {
    let mut p = new_op(OpKind::Pocket);
    p.w_leave = Some(0.3);
    p.corners = Some("dogbone".into());
    p.adaptive = true;
    p.rest = Some("t".into());
    let tools = OpTools {
        main: Some(tool("flat")),
        second: Some(tool("flat")),
        detail: None,
    };
    let e = env(5.0);
    let before = p.clone();
    let want = resolve(&p, &tools, &e).unwrap();
    p.kind = OpKind::Outside;
    let outside = resolve(&p, &tools, &e).unwrap();
    assert_eq!(outside.wall(), want.wall(), "the walls are shared");
    p.kind = OpKind::Pocket;
    assert_eq!(p, before);
    assert_eq!(resolve(&p, &tools, &e).unwrap(), want);
}

/// A Draw operation keeps its pen settings through a change of kind and back, and through a save and load: `OpParams` keeps what
/// was typed and resolving never writes it.
#[test]
fn draw_settings_survive_a_kind_change_and_a_round_trip() {
    let mut p = new_op(OpKind::Draw);
    p.lift = Some(4.0);
    p.repeat = Some(3);
    p.hatch = Some(Hatch {
        cross: true,
        ..Hatch::default()
    });
    let before = p.clone();
    let want = draw_of(&p, 5.0);
    assert_eq!(p, before, "resolving leaves the settings as typed");
    p.kind = OpKind::Outside;
    assert!(resolve(&p, &with(Some(tool("flat"))), &env(5.0))
        .unwrap()
        .draw()
        .is_none());
    p.kind = OpKind::Draw;
    assert_eq!(draw_of(&p, 5.0), want);
    let json = serde_json::to_string(&p).unwrap();
    let back: OpParams = serde_json::from_str(&json).unwrap();
    assert_eq!(back, before);
    assert_eq!(draw_of(&back, 5.0), want);
}

fn pen_project() -> ProjectData {
    crate::load_project(include_str!(
        "../../tests/data/hardware_pen_test.project.json"
    ))
    .unwrap()
    .data
}

/// The resolved settings of every operation of `d`, as the generator hands them to its strategy.
fn resolved(d: &ProjectData) -> Vec<Result<ResolvedOp, Vec<Diag>>> {
    let m = input::machine_of(d);
    input::resolve_all(
        d,
        OpEnv::of(d, &m),
        &PlanEnv::of(d, &m),
        crate::model::Units::Metric,
        &input::Reading::at(Default::default()),
    )
    .into_iter()
    .map(|i| i.prep.op)
    .collect()
}

#[test]
fn an_operation_made_from_a_preset_resolves_like_its_source() {
    let mut d = pen_project();
    let source = d.ops[1].clone();
    let preset = crate::op_presets::Preset::capture("Pen".into(), &source, &d).unwrap();
    let first = d.loops[0].id;
    preset
        .apply(&mut d, &crate::selection::Selection::from([first]))
        .unwrap();
    let ops = resolved(&d);
    let (src, made) = (ops[1].as_ref().unwrap(), ops[2].as_ref().unwrap());
    assert!(made.draw().is_some());
    assert_eq!(made, src);
}

#[test]
fn the_generator_input_holds_the_resolved_settings() {
    let d = pen_project();
    let ops = resolved(&d);
    assert_eq!(ops.len(), d.ops.len());
    let e = OpEnv::of(&d, &input::machine_of(&d));
    for (o, got) in d.ops.iter().zip(&ops) {
        let main = d.tools.iter().find(|t| t.id == o.p.tool);
        let tools = with(main.map(|t| input::cut_tool(t, &e.limits)));
        assert_eq!(*got, resolve(&o.p, &tools, &e));
    }
    let first = ops[0].as_ref().unwrap();
    assert!(first.common.air);
    assert_eq!(first.draw().unwrap().z0, 10.0);
    assert!(first.common.pause.as_deref().unwrap().starts_with("TEST 1"));
}

/// Every `.rs` file under `d`, at any depth.
fn rs_files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for ent in std::fs::read_dir(d).expect("read dir") {
        let p = ent.expect("dir entry").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Every strategy (Ext 7b: Draw, Drill; Ext 7c: the rest, the last being Bore) reads an operation's settings, tool and job values
/// only through its resolved operation (`OpInput::resolved`, `opsettings::ResolvedOp`), never from its authored parameters. The
/// prepare key hashes only the resolved operation, so a read past it would be a stale cache. A strategy with a folder of its own
/// (`vcarve/`) is checked in every file of it, and every registered kind's strategy file is among those checked.
#[test]
fn strategies_read_only_resolved_settings() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/strategy");
    let forbidden = ["o.p.", "params", "OpParams", "input.tools", "input.env"];
    let mut bad = Vec::new();
    // every strategy file beside `mod.rs`, which is checked below with the preamble every cutting kind shares
    let mut strategies: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .expect("read dir")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("rs") && !p.ends_with("mod.rs"))
        .collect();
    strategies.sort();
    for kind in OpKind::ALL {
        let file = match kind {
            OpKind::Outside | OpKind::Inside | OpKind::Online => "profile.rs",
            OpKind::Inlay | OpKind::Plug => "inlay.rs",
            k => &format!("{}.rs", k.as_str()),
        };
        assert!(
            strategies.iter().any(|p| p.ends_with(file)),
            "{kind:?}: no strategy file {file}"
        );
    }
    let mut files = Vec::new();
    for path in strategies {
        let name = path
            .strip_prefix(&dir)
            .unwrap_or(&path)
            .display()
            .to_string();
        let src = std::fs::read_to_string(&path).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        assert!(
            code.contains("input.resolved()"),
            "{name} does not read its resolved settings"
        );
        files.push(path.clone());
        let folder = path.with_extension("");
        if folder.is_dir() {
            rs_files(&folder, &mut files);
        }
    }
    assert!(
        files.iter().any(|f| f.ends_with("vcarve/route.rs")),
        "the V-carve's folder is checked"
    );
    for path in &files {
        let name = path.strip_prefix(&dir).unwrap_or(path).display();
        let src = std::fs::read_to_string(path).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        for (i, line) in code.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            for pat in forbidden {
                if t.contains(pat) {
                    bad.push(format!("{name}:{}: `{pat}` in `{t}`", i + 1));
                }
            }
        }
    }
    // the preamble every cutting kind shares reads no operation settings or tools at all (the V-carve passes its flat depth in)
    let src = std::fs::read_to_string(dir.join("mod.rs")).expect("read source");
    let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
    assert!(code.contains("input.resolved()"));
    for (i, line) in code.lines().enumerate() {
        let t = line.trim();
        for pat in ["o.p.", "params", "OpParams", "input.tools"] {
            if !t.starts_with("//") && t.contains(pat) {
                bad.push(format!("mod.rs:{}: `{pat}` in `{t}`", i + 1));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a ported strategy reads past its resolved settings:\n{}",
        bad.join("\n")
    );
}

/// An operation's settings are resolved once per generation: only `input::resolve` calls `opsettings::resolve`, and only it
/// builds an `OpInput` and its `PrepInput`, which every strategy reads them from.
#[test]
fn settings_are_resolved_once() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("src"), &mut files);
    rs_files(&root.join("gui/src"), &mut files);
    // the workspace's other crates (patio-verify) follow the same rule
    rs_files(&root.join("crates"), &mut files);
    assert!(
        files
            .iter()
            .any(|f| f.starts_with(root.join("crates/patio-verify/src"))),
        "patio-verify is scanned"
    );
    let (mut calls, mut builds) = (Vec::new(), Vec::new());
    // test-only files (a `tests.rs`, or under `tests/`, like this one) name the patterns without calling them
    files
        .retain(|f| !(f.ends_with("tests.rs") || f.components().any(|c| c.as_os_str() == "tests")));
    for f in &files {
        let src = std::fs::read_to_string(f).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
        for line in code.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
            let imports_resolve = line.starts_with("use ")
                && line.contains("opsettings::")
                && line
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .any(|w| w == "resolve");
            if line.contains("opsettings::resolve(") || imports_resolve {
                calls.push(rel.clone());
            }
            for name in ["OpInput", "PrepInput"] {
                // taking one apart (`let PrepInput { … } = self`) builds nothing
                if line.contains(&format!("{name} {{"))
                    && !["struct ", "impl"].iter().any(|w| line.contains(w))
                    && !line.starts_with(&format!("let {name} {{"))
                {
                    builds.push((name, rel.clone()));
                }
            }
        }
    }
    assert!(files.len() > 50, "the sources were not found");
    assert_eq!(
        calls,
        ["src/toolpath/input.rs"],
        "who resolves operation settings"
    );
    let input = "src/toolpath/input.rs".to_string();
    assert_eq!(
        builds,
        [("OpInput", input.clone()), ("PrepInput", input)],
        "who builds an OpInput and its PrepInput"
    );
}

#[test]
fn cut_through_syncs_depth_with_stock_thickness_and_offset() {
    let tools = OpTools {
        main: Some(tool("flat")),
        second: None,
        detail: None,
    };
    let mut e = env(5.0);
    e.stock_t = 18.0;

    for kind in [
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
        OpKind::Drill,
        OpKind::Bore,
    ] {
        let mut p = new_op(kind);
        p.depth = 4.0;
        p.through = true;
        p.through_offset = None;

        // Exact stock thickness when offset is None.
        let op = resolve(&p, &tools, &e).unwrap();
        assert!((op.common.depth - 18.0).abs() < 1e-9, "{kind:?}");

        // Positive offset cuts deeper than stock thickness.
        p.through_offset = Some(0.25);
        let op = resolve(&p, &tools, &e).unwrap();
        assert!((op.common.depth - 18.25).abs() < 1e-9, "{kind:?}");

        // Negative offset leaves material at the bottom (onion skin).
        p.through_offset = Some(-0.5);
        let op = resolve(&p, &tools, &e).unwrap();
        assert!((op.common.depth - 17.5).abs() < 1e-9, "{kind:?}");

        // Stock thickness change updates resolved depth automatically.
        let mut thinner = e;
        thinner.stock_t = 12.0;
        let op = resolve(&p, &tools, &thinner).unwrap();
        assert!((op.common.depth - 11.5).abs() < 1e-9, "{kind:?}");

        // Negative offset making effective depth <= 0 is refused with Diag::Depth.
        p.through_offset = Some(-12.0);
        assert_eq!(resolve(&p, &tools, &thinner), Err(vec![Diag::Depth]));

        // Unchecking through restores authored depth.
        p.through = false;
        let op = resolve(&p, &tools, &thinner).unwrap();
        assert!((op.common.depth - 4.0).abs() < 1e-9, "{kind:?}");
    }

    // Non-supporting kinds ignore `through` and keep their authored depth.
    let mut v = new_op(OpKind::VCarve);
    v.depth = 3.5;
    v.through = true;
    v.through_offset = Some(0.2);
    let op = resolve(&v, &tools, &e).unwrap();
    assert!((op.common.depth - 3.5).abs() < 1e-9);
}

#[test]
fn cut_through_toolpath_generation_updates_when_stock_thickness_changes() {
    use crate::model::Units;
    use crate::toolpath::{generate, generate_cached, Cache, Cancel};

    let mut d = crate::shapes::blank_project().data;
    d.stock.t = 10.0;
    let tool_id = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let op_id = crate::ids::OperationId::from_wire(1).unwrap();
    let mut p = crate::shapes::default_op_params(&tool_id);
    p.kind = OpKind::Outside;
    p.depth = 3.0;
    p.through = true;
    p.through_offset = Some(0.2);
    d.ops = vec![crate::model::Operation {
        name: String::new(),
        id: op_id,
        p,
    }];
    d.loops = vec![crate::shapes::new_rect(
        [20.0, 20.0],
        [60.0, 60.0],
        0.0,
        Some(op_id),
    )];
    crate::ids::normalize(&mut d);

    let min_z = |out: &crate::toolpath::Output| {
        out.moves
            .iter()
            .filter(|m| m.cut)
            .map(|m| m.from[2].min(m.to[2]))
            .fold(f64::INFINITY, f64::min)
    };

    let cache = Cache::default();
    let cancel = Cancel::new();

    let out1 = generate_cached(&d, Units::Metric, &cache, &cancel).unwrap();
    assert!(
        (min_z(&out1) - (-10.2)).abs() < 1e-6,
        "got {}",
        min_z(&out1)
    );

    // Change stock thickness: cached generation must invalidate and cut to new stock_t + offset.
    d.stock.t = 16.0;
    let out2_warm = generate_cached(&d, Units::Metric, &cache, &cancel).unwrap();
    let out2_cold = generate(&d, Units::Metric).unwrap();
    assert!(
        (min_z(&out2_warm) - (-16.2)).abs() < 1e-6,
        "got {}",
        min_z(&out2_warm)
    );
    assert_eq!(out2_warm.gcode(), out2_cold.gcode());
}

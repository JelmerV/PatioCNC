use super::*;
use crate::model::{Hatch, Limits, ProjectData};
use crate::toolpath::input::{self, PlanEnv};
use crate::toolpath::tests::test_module_start;

fn tool(shape: &str) -> Tool {
    serde_json::from_value(serde_json::json!({
        "id": "t", "shape": shape, "dia": 0.5, "rpm": 10000.0, "feed": 1500.0, "plunge": 300.0, "so": 40.0, "pd": 1.5,
    }))
    .unwrap()
}

fn env(safe: f64) -> OpEnv {
    OpEnv {
        stock_w: 200.0,
        stock_h: 100.0,
        stock_t: 18.0,
        safe,
        air: false,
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
fn new_op(kind: OpKind) -> OpParams {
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
    let mut e = env(5.0);
    e.air = true;
    p.air = false;
    let op = resolve(&p, &with(Some(tool("pen"))), &e).unwrap();
    assert!(op.common.air, "the job's air-cut flag counts");
    assert_eq!(op.draw().unwrap().z0, 10.0);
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
            held: String::new(),
            z0: 0.0,
            safe_z: 5.0,
            pass: 1.5,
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
    assert!(cut.held.contains("feed"), "{}", cut.held);
}

#[test]
fn cutting_kinds_refuse_what_they_cannot_cut_with() {
    let e = env(5.0);
    for kind in [OpKind::Drill, OpKind::Outside, OpKind::Pocket, OpKind::Bore] {
        let mut p = new_op(kind);
        assert_eq!(resolve(&p, &with(None), &e), Err(vec![Diag::NoTool]));
        assert_eq!(
            resolve(&p, &with(Some(tool("pen"))), &e),
            Err(vec![Diag::PenCannotCut])
        );
        p.depth = 0.0;
        assert_eq!(
            resolve(&p, &with(Some(tool("flat"))), &e),
            Err(vec![Diag::CutValues])
        );
    }
    for kind in [OpKind::Relief, OpKind::Photo, OpKind::Flute] {
        let op = resolve(&new_op(kind), &with(None), &e).unwrap();
        assert_eq!(op.kind, KindSettings::Unported);
    }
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
    )
    .into_iter()
    .map(|i| i.op)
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

/// The strategies ported to resolved settings (Ext 7b: Draw, Drill) read an operation's settings, tool and job values only
/// through its resolved operation (`OpInput::resolved`, `opsettings::ResolvedOp`), never from its authored parameters.
#[test]
fn ported_strategies_read_only_resolved_settings() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/toolpath/strategy");
    let forbidden = ["o.p.", "params", "OpParams", "input.tools", "input.env"];
    let mut bad = Vec::new();
    for name in ["draw.rs", "drill.rs"] {
        let src = std::fs::read_to_string(dir.join(name)).expect("read source");
        let code = test_module_start(&src).map_or(src.as_str(), |at| &src[..at]);
        assert!(
            code.contains("input.resolved()"),
            "{name} does not read its resolved settings"
        );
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
    assert!(
        bad.is_empty(),
        "a ported strategy reads past its resolved settings:\n{}",
        bad.join("\n")
    );
}

/// An operation's settings are resolved once per generation: only `input::resolve` calls `opsettings::resolve`, and only it
/// builds an `OpInput`, which every strategy reads them from.
#[test]
fn settings_are_resolved_once() {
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
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("src"), &mut files);
    rs_files(&root.join("gui/src"), &mut files);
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
            if line.contains("OpInput {")
                && !line.contains("struct OpInput")
                && !line.contains("impl")
            {
                builds.push(rel.clone());
            }
        }
    }
    assert!(files.len() > 50, "the sources were not found");
    assert_eq!(
        calls,
        ["src/toolpath/input.rs"],
        "who resolves operation settings"
    );
    assert_eq!(builds, ["src/toolpath/input.rs"], "who builds an OpInput");
}

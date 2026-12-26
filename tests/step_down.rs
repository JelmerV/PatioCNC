//! Step-down limits, read from the G-code text (R5.2: "step depth constraints").
//!
//! A profile or pocket cuts its depth in passes of at most the operation's pass depth (`passD`, or the tool's own `pd`). This
//! suite reads the final text with its own small modal reader (it does not use the generator's moves or the IR) and checks,
//! for one operation on one shape:
//!
//! - the deepest level the tool cuts along (a feed move in X/Y that keeps Z) is the operation's depth, and no feed move
//!   goes below it;
//! - in the order of the program, every feed move (plunges, ramps and helices included) ends at most one pass depth below
//!   the deepest Z any feed move before it reached (the top of the stock at first), so the tool never drops deeper at once
//!   than it was set to.
//!
//! The reader knows only Z, not where in X/Y the material was already cleared: a ramp along a closed path descends a little
//! on every move and levels off only at the bottom, and is held to its per-move drop and to the flat lap at the depth.
//! The finishing pass of the walls may go deeper per step than the passes before it, but it runs after them, so it never
//! steps below the deepest Z reached. Projects come from a seed: a failure names it and writes the project to the
//! temp folder as `patio-step-down-<seed>.project.json`.
//!
//!   cargo test --test integration step_down::                                       (40 seeds)
//!   COUNT=2000 cargo test --release --test integration step_down:: -- --ignored --nocapture
use patiocnc_core::model::{LoopData, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::PropValue;
use patiocnc_core::selection::Selection;
use patiocnc_core::{generate, shapes, Units};

/// Text coordinates are rounded to 3 decimals in mm and 4 in inches (0.00254 mm).
const TOL_MM: f64 = 0.003;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn f(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[(self.next() % v.len() as u64) as usize]
    }
}

/// One feed move of the text, in mm from the top of the stock.
#[derive(Debug, Clone, Copy)]
struct Feed {
    line: usize,
    from_z: f64,
    to_z: f64,
    /// It moves in X/Y (or is an arc) and keeps Z: the tool cuts along one level.
    level: bool,
}

/// A deliberately small modal reader: G0/G1/G2/G3, G20/G21, X/Y/Z words; comments in `()` and after `;` dropped.
fn feeds(lines: &[String], z_top: f64) -> Vec<Feed> {
    let (mut mode, mut scale) = (0u8, 1.0);
    let mut pos = [0.0_f64; 3];
    let mut out = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let mut text = String::new();
        let mut depth = 0;
        for c in raw.split(';').next().unwrap_or("").chars() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ if depth == 0 => text.push(c),
                _ => {}
            }
        }
        let mut to = pos;
        let (mut moved_xy, mut arc_words) = (false, false);
        for w in text.split_whitespace() {
            let (letter, value) = w.split_at(1);
            let Ok(v) = value.parse::<f64>() else {
                continue;
            };
            match letter.to_ascii_uppercase().as_str() {
                "G" => match v as i64 {
                    0..=3 => mode = v as u8,
                    20 => scale = 25.4,
                    21 => scale = 1.0,
                    _ => {}
                },
                "X" => {
                    to[0] = v * scale;
                    moved_xy = true;
                }
                "Y" => {
                    to[1] = v * scale;
                    moved_xy = true;
                }
                "Z" => to[2] = v * scale - z_top,
                "I" | "J" | "R" => arc_words = true,
                _ => {}
            }
        }
        let changed = to != pos || arc_words;
        if mode != 0 && changed {
            let arc = mode >= 2 && arc_words;
            out.push(Feed {
                line: i + 1,
                from_z: pos[2],
                to_z: to[2],
                level: (moved_xy || arc) && (to[2] - pos[2]).abs() < 1e-9,
            });
        }
        pos = to;
    }
    out
}

/// What is wrong with the text of a one-operation program that should cut `depth` in passes of at most `pass` mm.
fn step_problems(lines: &[String], z_top: f64, depth: f64, pass: f64) -> Vec<String> {
    let mut bad = Vec::new();
    let f = feeds(lines, z_top);
    let lowest = f
        .iter()
        .map(|m| m.from_z.min(m.to_z))
        .fold(f64::MAX, f64::min);
    if lowest < -depth - TOL_MM {
        let m = f
            .iter()
            .find(|m| m.from_z.min(m.to_z) < -depth - TOL_MM)
            .map_or(0, |m| m.line);
        bad.push(format!(
            "line {m}: feeds to Z {lowest:.4}, below the depth {:.4}",
            -depth
        ));
    }
    let deepest = f
        .iter()
        .filter(|m| m.level)
        .map(|m| m.to_z)
        .fold(0.0, f64::min);
    if (deepest + depth).abs() > TOL_MM {
        bad.push(format!(
            "the deepest level cut along is Z {deepest:.4}, the depth is {:.4}",
            -depth
        ));
    }
    // a ramp along the path descends a little on every move and levels off only at the bottom: what it has reached counts too
    let mut reached = 0.0_f64;
    for m in &f {
        if m.to_z < reached - pass - TOL_MM {
            bad.push(format!(
                "line {}: feeds to Z {:.4} after reaching only Z {reached:.4}: a step of {:.4} mm, the pass depth is {pass:.4}",
                m.line,
                m.to_z,
                reached - m.to_z
            ));
            break;
        }
        reached = reached.min(m.to_z);
    }
    bad
}

fn z_top(f: &ProjectFile) -> f64 {
    let st = &f.data.stock;
    if st.zm == "top" {
        0.0
    } else {
        st.t - st.zh
    }
}

/// A blank project with one shape and one operation of `kind` on it.
fn one_op(shape: LoopData, kind: OpKind) -> ProjectFile {
    let mut f = shapes::blank_project();
    f.data.stock.zm = "top".into(); // the depths below are read from the program as Z
    f.data.loops.push(shape);
    patiocnc_core::ids::normalize(&mut f.data);
    let sel: Selection = [f.data.loops[0].id].into_iter().collect();
    shapes::add_operation(&mut f.data, &sel, kind);
    // a new profile operation keeps the profile kind of the one before it (Outside in a blank project)
    f.data.ops[0].p.kind = kind;
    f
}

fn flat_tool(f: &ProjectFile, dia: f64) -> String {
    f.data
        .tools
        .iter()
        .find(|t| t.shape == "flat" && (t.dia - dia).abs() < 0.01)
        .unwrap_or_else(|| panic!("a {dia} mm flat end mill in the bundled tools"))
        .id
        .clone()
}

/// The pass depth the operation asks for: its own `passD` when set, else the tool's.
fn pass_of(f: &ProjectFile) -> f64 {
    let p = &f.data.ops[0].p;
    let tool = f.data.tools.iter().find(|t| t.id == p.tool).expect("tool");
    p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd)
}

/// The distinct Z levels (mm, rounded to the text's precision) the program cuts along, deepest last.
fn levels(lines: &[String]) -> Vec<f64> {
    let mut z: Vec<f64> = feeds(lines, 0.0)
        .iter()
        .filter(|m| m.level && m.to_z < -TOL_MM)
        .map(|m| (m.to_z * 1000.0).round() / 1000.0)
        .collect();
    z.sort_by(|a, b| b.total_cmp(a));
    z.dedup();
    z
}

#[test]
fn six_mm_in_two_mm_passes_cuts_three_even_levels() {
    let mut f = one_op(
        shapes::new_rect([20.0, 20.0], [80.0, 60.0], 0.0, None),
        OpKind::Outside,
    );
    let tool = flat_tool(&f, 6.0);
    let op = &mut f.data.ops[0].p;
    (op.depth, op.pass_depth, op.ramp, op.tabs, op.tool) = (6.0, Some(2.0), false, false, tool);
    for units in [Units::Metric, Units::Imperial] {
        let o = generate(&f.data, units).expect("generates");
        let want = [-2.0, -4.0, -6.0];
        let got = levels(&o.lines);
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < TOL_MM),
            "{units:?}: levels {got:?}, want {want:?}"
        );
        assert_eq!(step_problems(&o.lines, 0.0, 6.0, 2.0), Vec::<String>::new());
    }
}

#[test]
fn a_depth_that_does_not_divide_is_split_into_equal_passes_not_a_short_last_one() {
    // 5 mm at no more than 2 mm a pass: three passes of 1.667 mm, not 2 + 2 + 1
    let mut f = one_op(
        shapes::new_ellipse([20.0, 20.0], [90.0, 70.0], None),
        OpKind::Pocket,
    );
    let tool = flat_tool(&f, 6.0);
    let op = &mut f.data.ops[0].p;
    (op.depth, op.pass_depth, op.ramp, op.tool) = (5.0, Some(2.0), false, tool);
    let o = generate(&f.data, Units::Metric).expect("generates");
    let got = levels(&o.lines);
    let want = [-5.0 / 3.0, -10.0 / 3.0, -5.0];
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < TOL_MM),
        "levels {got:?}, want {want:?}"
    );
    assert_eq!(step_problems(&o.lines, 0.0, 5.0, 2.0), Vec::<String>::new());
}

#[test]
fn the_reader_sees_a_step_that_is_too_deep() {
    // the check must be able to fail: a hand-written program that drops 3 mm at once with a 2 mm pass depth
    let text: Vec<String> = [
        "G21 G90",
        "G0 X0 Y0 Z5",
        "G1 Z-2 F300",
        "G1 X10 F1000",
        "G0 Z5",
        "G0 X0 Y0",
        "G1 Z-5 F300",
        "G1 X10 F1000",
        "G0 Z5",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let bad = step_problems(&text, 0.0, 5.0, 2.0);
    assert!(bad.len() == 1 && bad[0].starts_with("line 7:"), "{bad:?}");
    // and the depth floor: a feed below the depth
    let bad = step_problems(&text, 0.0, 4.0, 4.0);
    assert!(bad.iter().any(|b| b.contains("below the depth")), "{bad:?}");
    // in inches the same text is 25.4 times deeper
    let mut inch = text.clone();
    inch[0] = "G20 G90".into();
    let bad = step_problems(&inch, 0.0, 127.0, 2.0 * 25.4);
    assert!(bad.len() == 1 && bad[0].starts_with("line 7:"), "{bad:?}");
}

fn random_shape(r: &mut Rng, kind: OpKind) -> LoopData {
    let (x, y) = (r.f(20.0, 60.0), r.f(20.0, 50.0));
    let (w, h) = (r.f(30.0, 110.0), r.f(30.0, 80.0));
    if kind == OpKind::Online && r.chance(0.5) {
        let pts = [
            [x, y],
            [x + w * 0.4, y + h],
            [x + w * 0.7, y + h * 0.2],
            [x + w, y + h * 0.8],
        ];
        return shapes::new_poly(&pts, false, None).expect("an open polyline");
    }
    match r.pick(&[0, 1, 2]) {
        0 => shapes::new_rect([x, y], [x + w, y + h], r.f(0.0, 8.0), None),
        1 => shapes::new_ellipse([x, y], [x + w, y + h], None),
        _ => {
            let pts = [
                [x, y],
                [x + w, y + h * 0.1],
                [x + w * 0.6, y + h * 0.5],
                [x + w * 0.9, y + h],
                [x + w * 0.1, y + h * 0.8],
            ];
            shapes::new_poly(&pts, true, None).expect("a closed polygon")
        }
    }
}

fn random_project(seed: u64) -> ProjectFile {
    let mut r = Rng::new(seed);
    let kind = *r.pick(&[
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
    ]);
    let mut f = one_op(random_shape(&mut r, kind), kind);
    let dia = *r.pick(&[3.0, 6.0]);
    let tool = flat_tool(&f, dia);
    let stock_t = f.data.stock.t;
    let p = &mut f.data.ops[0].p;
    p.tool = tool;
    p.depth = (r.f(0.5, stock_t) * 100.0).round() / 100.0;
    p.pass_depth = if r.chance(0.7) {
        Some((r.f(0.3, p.depth * 1.2) * 100.0).round() / 100.0)
    } else {
        None
    };
    p.ramp = r.chance(0.5);
    p.dir = r.pick(&["climb", "conv"]).to_string();
    p.lead = r.chance(0.3).then(|| r.f(1.0, 4.0));
    p.tabs = kind != OpKind::Pocket && r.chance(0.4);
    if p.tabs {
        p.tab_h = Some(r.f(0.5, 4.0));
        p.tab_n = Some(r.f(2.0, 6.0).round());
    }
    if kind != OpKind::Online {
        p.corners = r
            .chance(0.3)
            .then(|| r.pick(&["dogbone", "tbone"]).to_string());
        p.helix = r.chance(0.3);
        if r.chance(0.3) {
            p.w_leave = Some(r.f(0.1, 0.5));
            p.f_pass = Some(*r.pick(&[0.0, 1.0, 3.0]));
        }
    }
    if kind == OpKind::Pocket {
        match r.pick(&[0, 1, 2]) {
            1 => p.adaptive = true,
            2 => p.troch = true,
            _ => {}
        }
    }
    if r.chance(0.5) {
        patiocnc_core::machines::set_prop(
            f.data.machine.get_or_insert_with(Default::default),
            "arcs",
            PropValue::Bool(true),
        );
    }
    f
}

fn run(seeds: std::ops::Range<u64>) {
    let (mut made, mut refused) = (0usize, 0usize);
    let mut failures: Vec<(u64, Vec<String>)> = Vec::new();
    for seed in seeds {
        let f = random_project(seed);
        let (depth, pass) = (f.data.ops[0].p.depth, pass_of(&f));
        let mut bad = Vec::new();
        for units in [Units::Metric, Units::Imperial] {
            match generate(&f.data, units) {
                Ok(o) => {
                    made += 1;
                    for b in step_problems(&o.lines, z_top(&f), depth, pass) {
                        bad.push(format!("{units:?}: {b}"));
                    }
                }
                Err(e) => {
                    refused += 1;
                    eprintln!("seed {seed} {units:?} refused: {e}");
                }
            }
        }
        if !bad.is_empty() {
            failures.push((seed, bad));
        }
    }
    eprintln!("{made} programs checked, {refused} refused");
    // a run that is mostly refused checks nothing
    assert!(
        made >= (made + refused) * 9 / 10,
        "only {made} of {} generate",
        made + refused
    );
    if !failures.is_empty() {
        for (seed, bad) in failures.iter().take(10) {
            let path = std::env::temp_dir().join(format!("patio-step-down-{seed}.project.json"));
            std::fs::write(
                &path,
                serde_json::to_string(&random_project(*seed)).unwrap_or_default(),
            )
            .ok();
            eprintln!("seed {seed} ({}):", path.display());
            for b in bad {
                eprintln!("    {b}");
            }
        }
        panic!(
            "{} project(s) step deeper than their pass depth or miss their depth; first seeds: {:?}",
            failures.len(),
            failures.iter().take(10).map(|f| f.0).collect::<Vec<_>>()
        );
    }
}

#[test]
fn forty_random_profiles_and_pockets_keep_their_pass_depth() {
    run(0..40);
}

#[test]
#[ignore = "stress: run in release with COUNT=..."]
fn thousands_of_random_profiles_and_pockets_keep_their_pass_depth() {
    let n = std::env::var("COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    run(0..n);
}

/// A stock warning does not truncate a through cut. Read the actual passes relative
/// to the lifted surface, then check replay returns to stock coordinates: the cut's plan
/// is the kept outline grown by the cutter's radius from every origin, and traverses after
/// the first cut stay at the air lift plus the safe height.
#[test]
fn profile_depth_at_the_stock_boundary_across_origins_and_air_lifts() {
    use patiocnc_core::toolpath::NoteCode;
    let mut f =
        patiocnc_core::load_project(include_str!("data/outside_holes.project.json")).unwrap();
    f.data.loops.truncate(1);
    f.data.stock.t = 3.0;
    f.data.ops[0].p.ramp = false;
    let mut rng = Rng::new(845);
    // min x, min y, max x, max y of the kept outline, mm in stock coordinates
    let outline = patiocnc_core::shapes::bbox_many(f.data.loops.iter()).unwrap();
    let radius = f.data.tools[0].dia / 2.0;
    for zr in ["ll", "lr", "ul", "ur", "c"] {
        for (zm, zh) in [("top", 0.0), ("h", 0.0), ("h", 1.25)] {
            for air in [false, true] {
                for depth in [2.99, 3.0, 3.01, 3.3, 3.31] {
                    let d = &mut f.data;
                    d.stock.zr = zr.into();
                    d.stock.zm = zm.into();
                    d.stock.zh = zh;
                    d.job.safe = rng.f(2.0, 7.0);
                    let pass = rng.f(0.35, 1.25);
                    d.tools[0].pd = pass;
                    d.ops[0].p.depth = depth;
                    d.ops[0].p.air = air;
                    let units = *rng.pick(&[Units::Metric, Units::Imperial]);
                    let out = generate(d, units).unwrap();
                    let case = format!("{zr}/{zm}/{zh} air={air} depth={depth} {units:?}");
                    assert_eq!(
                        out.notes
                            .iter()
                            .any(|n| n.op == Some(0) && n.code == NoteCode::DepthExceedsStock),
                        depth > 3.3,
                        "{case}"
                    );
                    let lift = if air { 10.0 } else { 0.0 };
                    let top = if zm == "top" { 0.0 } else { d.stock.t - zh };
                    let bad = step_problems(&out.lines, top + lift, depth, pass);
                    assert!(bad.is_empty(), "{case}: {bad:?}");
                    let r = patiocnc_core::replay::replay(&out.lines, d);
                    assert!(r.unknown.is_empty(), "{case}");
                    let low = r
                        .moves
                        .iter()
                        .filter(|m| m.cut)
                        .map(|m| m.to[2])
                        .fold(f64::INFINITY, f64::min);
                    assert!((low - (lift - depth)).abs() <= TOL_MM, "{case}: {low}");
                    let mut plan = [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ];
                    for m in r.moves.iter().filter(|m| m.cut) {
                        plan = [
                            plan[0].min(m.to[0]),
                            plan[1].min(m.to[1]),
                            plan[2].max(m.to[0]),
                            plan[3].max(m.to[1]),
                        ];
                    }
                    let want = [
                        outline[0] - radius,
                        outline[1] - radius,
                        outline[2] + radius,
                        outline[3] + radius,
                    ];
                    for (got, want) in plan.iter().zip(want) {
                        assert!(
                            (got - want).abs() <= TOL_MM,
                            "{case}: plan {plan:?}, want {want:?}"
                        );
                    }
                    let first_cut = r.moves.iter().position(|m| m.cut).unwrap();
                    let mut traverses = 0;
                    for (i, m) in r
                        .moves
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| !m.cut && m.from[..2] != m.to[..2])
                    {
                        traverses += 1;
                        // the program's first lift is the job's safe height; after the first cut every traverse
                        // is at the operation's own safe height, above the air lift
                        let floor = if i < first_cut {
                            d.job.safe
                        } else {
                            lift + d.job.safe
                        };
                        assert!(m.from[2].min(m.to[2]) >= floor - TOL_MM, "{case}: {m:?}");
                    }
                    assert!(traverses > 0, "{case}");
                }
            }
        }
    }
}

#[test]
fn controller_rounding_on_both_sides_of_exact_half_steps() {
    use patiocnc_core::toolpath::to_fixed;
    // 1 / 2^(n+1) is exactly halfway between two decimal grid points
    // because 10^n / 2^(n+1) = 5^n / 2. Ties take the exact path.
    for decimals in 0..=6 {
        let scale = 10_u64.pow(decimals);
        let lower = 5_u64.pow(decimals) / 2;
        let half = 1.0 / (2_u64 << decimals) as f64;
        for sign in [-1.0, 1.0] {
            for (input, expected) in [
                (half.next_down(), lower),
                (half, lower + 1),
                (half.next_up(), lower + 1),
            ] {
                assert_eq!(
                    to_fixed(sign * input, decimals as usize),
                    sign * expected as f64 / scale as f64,
                    "input={input:?}, sign={sign}, decimals={decimals}"
                );
            }
        }
    }
    for raw in ["1.005", "-1.005", "2.675", "-2.675"] {
        let v = raw.parse::<f64>().unwrap();
        let expected: f64 = if v.abs() < 2.0 { 1.0 } else { 2.67 };
        assert_eq!(to_fixed(v, 2), expected.copysign(v));
    }
    assert_eq!(to_fixed(f64::from_bits(1), 4), 0.0);
    for v in [f64::MAX, f64::MIN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(to_fixed(v, 4), v);
    }
    assert!(to_fixed(f64::NAN, 4).is_nan());
}

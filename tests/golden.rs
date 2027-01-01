//! Golden tests: the generator's output for ten sample projects is compared with snapshots kept in tests/data.
//!
//! `NAME.project.json` is the input, `NAME.snapshot.nc` the reviewed G-code, `NAME.snapshot.json` holds the units and
//! the time estimate. When the generator changes on purpose, run
//! `UPDATE_SNAPSHOTS=1 cargo test --test integration golden::`, look at `git diff tests/data` and commit what you accept.
//! The text is first compared byte for byte, which is fast and what normally happens. Only when that fails are
//! coordinates compared with a tolerance, because trig functions can differ in the last digits between platforms;
//! everything else (line count, words, feeds) must still match exactly.
//!
//! The `matrix` module below is the larger, byte-exact set in tests/golden/ (see tests/golden/README.md): `UPDATE_GOLDEN=1`.
use patiocnc_core::{generate, load_project, Units};
use std::fs;
use std::path::PathBuf;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

fn check(name: &str, units: Units) {
    let proj =
        load_project(&fs::read_to_string(data(&format!("{name}.project.json"))).unwrap()).unwrap();
    let out = generate(&proj.data, units).unwrap_or_else(|e| panic!("{name}: {e}"));
    let nc = data(&format!("{name}.snapshot.nc"));
    let meta = data(&format!("{name}.snapshot.json"));
    let got = out.lines.join("\n");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        fs::write(&nc, &got).unwrap();
        let u = if units == Units::Imperial { "in" } else { "mm" };
        fs::write(
            &meta,
            format!(
                "{{\"units\":\"{u}\",\"time_s\":{:.1}}}\n",
                out.time_min * 60.0
            ),
        )
        .unwrap();
        return;
    }
    let want = fs::read_to_string(&nc)
        .unwrap_or_else(|_| panic!("{name}: no snapshot; run with UPDATE_SNAPSHOTS=1"));
    if got != want {
        compare_with_tolerance(name, units, &out.lines, &want);
    }
    let m: serde_json::Value = serde_json::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
    let want_s = m["time_s"].as_f64().unwrap();
    let got_s = out.time_min * 60.0;
    assert!(
        (want_s - got_s).abs() <= 0.5 + want_s * 0.001,
        "{name}: time {got_s:.1}s vs {want_s:.1}s"
    );
}

/// The fallback when the text is not byte-identical: same lines and words, XYZ on motion lines within rounding.
fn compare_with_tolerance(name: &str, units: Units, lines: &[String], want: &str) {
    let exp: Vec<&str> = want.split('\n').collect();
    assert_eq!(lines.len(), exp.len(), "{name}: line count");
    // 0.0011 mm: coordinates are printed with 3 decimals (4 in inches), so a last-digit rounding flip is the largest legitimate difference
    let tol = 0.0011 / units.factor();
    for (i, (a, b)) in exp.iter().zip(lines.iter()).enumerate() {
        let (ta, tb): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
        assert_eq!(ta.len(), tb.len(), "{name} line {i}: `{a}` vs `{b}`");
        let motion = a.starts_with("G0") || a.starts_with("G1");
        for (x, y) in ta.iter().zip(tb.iter()) {
            if motion && x.chars().next().is_some_and(|c| "XYZ".contains(c)) {
                let (vx, vy): (f64, f64) = (x[1..].parse().unwrap(), y[1..].parse().unwrap());
                assert!((vx - vy).abs() <= tol, "{name} line {i}: `{a}` vs `{b}`");
            } else {
                assert_eq!(x, y, "{name} line {i}: `{a}` vs `{b}`");
            }
        }
    }
}

/// The fallback is only reached when the bytes differ, so it gets its own cases: a last-digit flip passes...
#[test]
fn fallback_accepts_a_rounding_flip() {
    compare_with_tolerance(
        "flip",
        Units::Metric,
        &["G21".into(), "G1 X10.001 Y5 F800".into()],
        "G21\nG1 X10.002 Y5 F800",
    );
}
/// ...a real move change does not,
#[test]
#[should_panic(expected = "line 1")]
fn fallback_rejects_a_moved_point() {
    compare_with_tolerance(
        "moved",
        Units::Metric,
        &["G21".into(), "G1 X10.000 Y5 F800".into()],
        "G21\nG1 X10.002 Y5 F800",
    );
}
/// ...and nothing but coordinates gets a tolerance.
#[test]
#[should_panic(expected = "line 0")]
fn fallback_is_exact_outside_coordinates() {
    compare_with_tolerance(
        "feed",
        Units::Metric,
        &["G1 X10 F801".into()],
        "G1 X10 F800",
    );
}

#[test]
fn outside_ramp() {
    check("outside_ramp", Units::Metric);
}
#[test]
fn outside_holes() {
    check("outside_holes", Units::Metric);
}
#[test]
fn pocket_island() {
    check("pocket_island", Units::Metric);
}
#[test]
fn vcarve_circle() {
    check("vcarve_circle", Units::Metric);
}
#[test]
fn tabs() {
    check("tabs", Units::Metric);
}
#[test]
fn vbit_profile() {
    check("vbit_profile", Units::Metric);
}
#[test]
fn two_ops_toolchange() {
    check("two_ops_toolchange", Units::Metric);
}
#[test]
fn imperial_center() {
    check("imperial_center", Units::Imperial);
}
#[test]
fn flute_column() {
    check("flute_column", Units::Metric);
}

#[test]
fn rejects_other_files() {
    assert!(load_project(
        "{\"app\":\"something-else\",\"data\":{\"stock\":{\"w\":1,\"h\":1,\"t\":1}}}"
    )
    .is_err());
    assert!(load_project("not json").is_err());
}

#[test]
fn vcarve_with_flat_tool_is_an_error() {
    let mut proj =
        load_project(&fs::read_to_string(data("vcarve_circle.project.json")).unwrap()).unwrap();
    for t in proj.data.tools.iter_mut() {
        t.shape = "flat".into();
    }
    assert!(generate(&proj.data, Units::Metric)
        .unwrap_err()
        .contains("V-carve needs"));
}

/// The flat lap that levels the floor of a ramped profile is flagged, shares the last pass number, and only the last pass has one.
#[test]
fn ramp_levelling_lap_is_flagged() {
    let proj =
        load_project(&fs::read_to_string(data("outside_ramp.project.json")).unwrap()).unwrap();
    let out = generate(&proj.data, Units::Metric).unwrap();
    let last = out.moves.iter().map(|m| m.pass).max().unwrap();
    let lap: Vec<_> = out.moves.iter().filter(|m| m.lap).collect();
    assert!(!lap.is_empty(), "a ramped profile has a levelling lap");
    assert!(
        lap.iter()
            .all(|m| m.pass == last && m.cut && m.from[2] == m.to[2]),
        "the lap is flat and belongs to the last pass"
    );
    assert!(out.moves.iter().filter(|m| m.pass < last).all(|m| !m.lap));
}

/// The tool starts at the XY zero, wherever it is: a centre zero must not start the first rapid from the stock's corner.
#[test]
fn the_first_rapid_starts_from_the_xy_zero() {
    let mut proj =
        load_project(&fs::read_to_string(data("outside_ramp.project.json")).unwrap()).unwrap();
    proj.data.stock.zr = "c".into();
    let (w, h) = (proj.data.stock.w, proj.data.stock.h);
    let out = generate(&proj.data, Units::Metric).unwrap();
    let first = out
        .moves
        .iter()
        .find(|m| m.from[0] != m.to[0] || m.from[1] != m.to[1])
        .unwrap();
    assert!(
        (first.from[0] - w / 2.0).abs() < 1e-9 && (first.from[1] - h / 2.0).abs() < 1e-9,
        "{:?}",
        first.from
    );
    proj.data.stock.zr = "ll".into();
    let out = generate(&proj.data, Units::Metric).unwrap();
    let first = out
        .moves
        .iter()
        .find(|m| m.from[0] != m.to[0] || m.from[1] != m.to[1])
        .unwrap();
    assert_eq!([first.from[0], first.from[1]], [0.0, 0.0]);
}

// ================================================================================================================
// The golden matrix (tests/golden/README.md): the full output of every example project and every
// built-in sample, in every built-in dialect, both unit systems, arcs off and on, as one file and split per tool.
// Files live in tests/golden/<project>/; tests/golden/README.md explains them. `UPDATE_GOLDEN=1` rewrites them.
// ================================================================================================================
#[path = "sheets"]
mod matrix {
    /// `tests/sheets/fixtures.rs`: the same projects on one of several sheets.
    mod fixtures;

    use patiocnc_core::ids::{LayerId, OperationId};
    use patiocnc_core::model::{CustomFeeds, GridArray, Machine, Operation, ProjectData, Relief};
    use patiocnc_core::post::Dialect;
    use patiocnc_core::post::PropValue;
    use patiocnc_core::sample::{fill_kind, Kind};
    use patiocnc_core::sheets;
    use patiocnc_core::split::{generate_files, groups, Split};
    use patiocnc_core::{load_project, setup, shapes, Units};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// A file over this size is stored as a digest (SHA-256, size, first and last lines) instead of in full.
    const BIG: usize = 1 << 20;
    /// Lines kept at each end of a digest.
    const ENDS: usize = 200;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }
    fn golden_dir() -> PathBuf {
        root().join("tests").join("golden")
    }
    fn updating() -> bool {
        std::env::var_os("UPDATE_GOLDEN").is_some_and(|v| !v.is_empty() && v != "0")
    }

    /// The settings of the machine and job that the matrix keeps fixed and the option cases (below) change.
    #[derive(Clone, Copy)]
    struct Opts {
        /// Line numbers (the post property `line_numbers`).
        numbered: bool,
        /// The machine's own start and end lines (the post properties `start_code` / `end_code`).
        start: Option<&'static str>,
        end: Option<&'static str>,
        /// The work coordinate system (`job.wcs`); `None` keeps the project's.
        wcs: Option<u8>,
        /// Seconds the spindle gets to come up to speed (`Machine.spin_up`).
        spin_up: f64,
    }

    /// The fixed machine of the matrix.
    const PLAIN: Opts = Opts {
        numbered: false,
        start: None,
        end: None,
        wcs: None,
        spin_up: 2.0,
    };

    /// The machine every case runs on, so nothing depends on the local setup: the app's default machine with fixed
    /// values. The built-in post, units and arcs are the case's; `o` is `PLAIN` except for the option cases. Line numbers, arcs and the
    /// start and end code are set as the built-in post's properties.
    fn machine(post: Dialect, units: Units, arcs: bool, o: &Opts) -> Machine {
        let mut m = Machine {
            id: "golden".into(),
            name: "Golden test machine".into(),
            rapid: 2000.0,
            tsc: 1.2,
            x: 300.0,
            y: 200.0,
            z: 60.0,
            post: Some(post.post_ref()),
            safe: Some(5.0),
            inches: Some(units == Units::Imperial),
            spin_up: Some(o.spin_up),
            ..Machine::default()
        };
        let p = &mut m.post_props;
        if o.numbered {
            p.insert("line_numbers".into(), PropValue::Bool(true));
        }
        if arcs {
            p.insert("arcs".into(), PropValue::Bool(true));
        }
        if let Some(s) = o.start {
            p.insert("start_code".into(), PropValue::Text(s.into()));
        }
        if let Some(s) = o.end {
            p.insert("end_code".into(), PropValue::Text(s.into()));
        }
        m
    }

    /// Puts the case's machine on a project the way the app does when a machine is chosen (`machines::apply_to_project`): the
    /// project's machine copy decides the post, its properties and the safe Z.
    fn on_machine(
        d: &ProjectData,
        post: Dialect,
        units: Units,
        arcs: bool,
        o: &Opts,
    ) -> ProjectData {
        let mut d = d.clone();
        let mut m = machine(post, units, arcs, o);
        // the project's tool rack stays: it belongs to the machine the project was made on (only the rack cases have one)
        if let Some(own) = &d.machine {
            m.tool_table = own.tool_table.clone();
        }
        patiocnc_core::machines::apply_to_project(&mut d, &m);
        if let Some(w) = o.wcs {
            d.job.wcs = w;
        }
        d
    }

    /// The directory name of a built-in sample. No wildcard: a new sample kind must be added here (and so get goldens).
    fn sample_slug(k: Kind) -> &'static str {
        match k {
            Kind::NamePlate => "sample-name-plate",
            Kind::Box => "sample-box",
            Kind::Relief => "sample-relief",
            Kind::ShapedRelief => "sample-shaped-relief",
            Kind::Oval => "sample-oval",
            Kind::DiamondSign => "sample-diamond-inlay-sign",
            Kind::FlutedColumn => "sample-fluted-column",
            Kind::TwoSheets => "sample-two-sheets",
        }
    }

    /// A built-in sample as Generate → Sample projects makes it: a new project with the bundled tools, on the fixed machine,
    /// in the units of the case (the app makes the sample in the units it shows). Tool ids are made from the clock, so they
    /// are replaced with fixed ones; the G-code never shows them, but the project is then the same on every run.
    fn sample(k: Kind, units: Units) -> ProjectData {
        let mut f = shapes::blank_project();
        for (i, t) in f.data.tools.iter_mut().enumerate() {
            t.id = format!("t{:02}", i + 1);
        }
        f.data = on_machine(&f.data, Dialect::Grbl, units, false, &PLAIN);
        fill_kind(&mut f.data, units == Units::Imperial, k)
            .unwrap_or_else(|e| panic!("{}: {e}", sample_slug(k)));
        f.data
    }

    fn units_slug(u: Units) -> &'static str {
        if u == Units::Imperial {
            "imperial"
        } else {
            "metric"
        }
    }

    /// What one case writes: (file name, contents) for the G-code and its notes.
    fn case_files(
        d: &ProjectData,
        post: Dialect,
        units: Units,
        arcs: bool,
        o: &Opts,
    ) -> Vec<(String, String)> {
        let d = on_machine(d, post, units, arcs, o);
        let base = format!(
            "{}-{}-{}",
            post.key(),
            units_slug(units),
            if arcs { "arcs" } else { "noarcs" }
        );
        let notes = |n: &[patiocnc_core::toolpath::Note]| {
            n.iter()
                .map(|x| format!("{}\n", x.text))
                .collect::<String>()
        };
        let mut out = vec![];
        // one file: what `patio-gcode -o` and File → Export G-code write (a file per sheet)
        let parts = sheets::generate(&d, units).unwrap_or_else(|e| panic!("{base}: {e}"));
        for p in &parts {
            let name = format!("{base}{}", sheets::file_suffix(&d, p.index));
            out.push((format!("{name}.nc"), p.out.gcode()));
            out.push((format!("{name}.notes.txt"), notes(&p.out.notes)));
        }
        // per tool: the export window's "a file per tool", only where it makes more than one file of a sheet
        if groups(&d, Split::PerTool).len() > parts.len() {
            let files = generate_files(&d, units, Split::PerTool)
                .unwrap_or_else(|e| panic!("{base} per tool: {e}"));
            for (i, f) in files.iter().enumerate() {
                if files.iter().filter(|x| x.sheet == f.sheet).count() == 1 && parts.len() > 1 {
                    // the whole program of its sheet, which is above already
                    let whole = parts.iter().find(|p| p.index == f.sheet).unwrap();
                    assert_eq!(f.out.gcode(), whole.out.gcode(), "{base} per tool");
                    continue;
                }
                let name = format!("{base}-tool-{}", i + 1);
                out.push((format!("{name}.nc"), f.out.gcode()));
                out.push((format!("{name}.notes.txt"), notes(&f.out.notes)));
            }
        }
        out
    }

    /// Every case of one project, in the cross product dialect x units x arcs. `make` builds the project for the units.
    fn project_files(make: &dyn Fn(Units) -> ProjectData) -> Vec<(String, String)> {
        files_for(
            make,
            &PLAIN,
            &[Units::Metric, Units::Imperial],
            &[false, true],
        )
    }

    /// The files of one project in every dialect, for the given units and arcs settings, on the machine with options `o`.
    fn files_for(
        make: &dyn Fn(Units) -> ProjectData,
        o: &Opts,
        units: &[Units],
        arcs: &[bool],
    ) -> Vec<(String, String)> {
        files_in(make, o, units, arcs, &Dialect::ALL)
    }

    /// `files_for` in the given dialects only.
    fn files_in(
        make: &dyn Fn(Units) -> ProjectData,
        o: &Opts,
        units: &[Units],
        arcs: &[bool],
        posts: &[Dialect],
    ) -> Vec<(String, String)> {
        let mut all = vec![];
        for &units in units {
            let d = make(units);
            for &post in posts {
                for &arcs in arcs {
                    all.extend(case_files(&d, post, units, arcs, o));
                }
            }
        }
        all
    }

    // ---------- big files: a digest instead of the text ----------

    /// SHA-256 (the core's, `patiocnc_core::sha256`): only used for the few files over `BIG`.
    pub(super) fn sha256(data: &[u8]) -> String {
        patiocnc_core::sha256::hex(data)
    }

    const CUT: &str = "(... golden digest: middle lines left out ...)";

    /// The stored form of a file over `BIG`: a header with the hash, size and line count, the first and last `ENDS` lines.
    fn digest(text: &str) -> String {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut s = format!(
            "sha256 {}\nbytes {}\nlines {}\n",
            sha256(text.as_bytes()),
            text.len(),
            lines.len()
        );
        for l in &lines[..ENDS.min(lines.len())] {
            s += l;
            s.push('\n');
        }
        s += CUT;
        s.push('\n');
        for l in &lines[lines.len().saturating_sub(ENDS)..] {
            s += l;
            s.push('\n');
        }
        s
    }

    /// The text kept on disk for a generated file, and the name it is kept under.
    fn stored(name: &str, text: &str) -> (String, String) {
        if text.len() > BIG {
            (format!("{name}.digest"), digest(text))
        } else {
            (name.to_string(), text.to_string())
        }
    }

    // ---------- comparing ----------

    /// The first line where `want` and `got` differ, with two lines of context, or `None` when they are equal.
    pub(super) fn first_difference(file: &str, want: &str, got: &str) -> Option<String> {
        if want == got {
            return None;
        }
        let (w, g): (Vec<&str>, Vec<&str>) =
            (want.split('\n').collect(), got.split('\n').collect());
        let i = w
            .iter()
            .zip(&g)
            .position(|(a, b)| a != b)
            .unwrap_or(w.len().min(g.len()));
        let mut s = format!(
            "{file}: first difference at line {} (expected {} lines, got {})\n",
            i + 1,
            w.len(),
            g.len()
        );
        for (k, l) in w.iter().enumerate().take(i).skip(i.saturating_sub(2)) {
            s += &format!("           {:>6} | {}\n", k + 1, l);
        }
        s += &format!(
            "  expected {:>6} | {}\n",
            i + 1,
            w.get(i).copied().unwrap_or("<end of file>")
        );
        s += &format!(
            "  actual   {:>6} | {}\n",
            i + 1,
            g.get(i).copied().unwrap_or("<end of file>")
        );
        Some(s)
    }

    /// Whether a controller reads the line's comments as they were meant. GRBL ends a comment at the first `)` and takes the rest of
    /// the line for code, so brackets never nest; it also takes `!` (feed hold) and `~` (resume) out of the stream anywhere, comments
    /// included.
    fn comments_are_safe(line: &str) -> bool {
        let mut inside = false;
        for c in line.chars() {
            match c {
                '!' | '~' => return false,
                '(' if inside => return false,
                ')' if !inside => return false,
                '(' => inside = true,
                ')' => inside = false,
                // the rest of the line is a comment
                ';' if !inside => return !line.contains(['!', '~']),
                _ => {}
            }
        }
        !inside
    }

    #[test]
    fn unsafe_comments_are_told_apart() {
        for ok in [
            "G1 X1 (Pass 1)",
            "(a) G0 X1 (b)",
            "M0 ; Flip (now)",
            "G0 X1",
        ] {
            assert!(comments_are_safe(ok), "{ok}");
        }
        for bad in [
            "(At a tool change (!): x)",
            "(a) b)",
            "(a",
            "(Stop!)",
            "; Stop!",
        ] {
            assert!(!comments_are_safe(bad), "{bad}");
        }
    }

    /// Compares (or with UPDATE_GOLDEN rewrites) the files of one project in tests/golden/<slug>/. A file that is expected
    /// but missing, or on disk but no longer made, fails too.
    fn check_project(slug: &str, files: Vec<(String, String)>) {
        let dir = golden_dir().join(slug);
        let want: BTreeMap<String, String> = files.iter().map(|(n, t)| stored(n, t)).collect();
        assert_eq!(
            want.len(),
            files.len(),
            "{slug}: two cases write the same file name"
        );
        for (n, text) in &files {
            for l in text.lines() {
                assert!(comments_are_safe(l), "{slug}/{n}: {l}");
            }
        }
        if updating() {
            if dir.exists() {
                fs::remove_dir_all(&dir).unwrap();
            }
            fs::create_dir_all(&dir).unwrap();
            for (n, t) in &want {
                fs::write(dir.join(n), t).unwrap();
            }
            return;
        }
        let on_disk: Vec<String> = fs::read_dir(&dir)
            .map(|r| {
                r.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let mut bad: Vec<String> = vec![];
        for n in on_disk.iter().filter(|n| !want.contains_key(*n)) {
            bad.push(format!("{slug}/{n}: on disk but no case makes it"));
        }
        for (n, got) in &want {
            let path = dir.join(n);
            let Ok(exp) = fs::read_to_string(&path) else {
                bad.push(format!("{slug}/{n}: missing"));
                continue;
            };
            if let Some(d) = first_difference(&format!("tests/golden/{slug}/{n}"), &exp, got) {
                bad.push(d);
            }
        }
        if !bad.is_empty() {
            let shown = bad.len().min(10);
            panic!("{} of {} golden files differ for {slug} (showing {shown}):\n\n{}\n\nIf the change is intended, run `UPDATE_GOLDEN=1 cargo test --test integration golden::`, \
                    read `git diff tests/golden` and give the reason for every changed file in the commit message (tests/golden/README.md).",
                   bad.len(), want.len(), bad[..shown].join("\n"));
        }
    }

    fn check_sample(k: Kind) {
        check_project(sample_slug(k), project_files(&|u| sample(k, u)));
    }

    #[test]
    fn golden_sample_name_plate() {
        check_sample(Kind::NamePlate);
    }
    #[test]
    fn golden_sample_box() {
        check_sample(Kind::Box);
    }
    #[test]
    fn golden_sample_relief() {
        check_sample(Kind::Relief);
    }
    #[test]
    fn golden_sample_shaped_relief() {
        check_sample(Kind::ShapedRelief);
    }
    #[test]
    fn golden_sample_oval() {
        check_sample(Kind::Oval);
    }

    #[test]
    fn golden_sample_diamond_inlay_sign() {
        check_sample(Kind::DiamondSign);
    }

    #[test]
    fn golden_sample_fluted_column() {
        check_sample(Kind::FlutedColumn);
    }

    #[test]
    fn golden_sample_two_sheets() {
        check_sample(Kind::TwoSheets);
    }

    /// Every `*.project.json` under examples/, by its file name without `.project.json`.
    fn example_projects() -> Vec<(String, PathBuf)> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.to_string_lossy().ends_with(".project.json") {
                    out.push(p);
                }
            }
        }
        let mut v = vec![];
        walk(&root().join("examples"), &mut v);
        v.sort();
        v.into_iter()
            .map(|p| {
                (
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .trim_end_matches(".project.json")
                        .to_string(),
                    p,
                )
            })
            .collect()
    }

    #[test]
    fn golden_examples() {
        let ex = example_projects();
        assert!(!ex.is_empty(), "no *.project.json under examples/");
        for (slug, path) in ex {
            let d = load_project(&fs::read_to_string(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
                .data;
            check_project(&slug, project_files(&|_| d.clone()));
        }
    }

    // ---------- option cases: emitter paths the cross product above never reaches ----------
    //
    // The matrix forces the fixed machine's line numbers, start/end code, spin-up and work offset onto every project, and
    // none of its projects pauses, draws with a pen, uses a Corners tool, cuts trochoidal loops, carves a photo or has a
    // plug on a sheet of its own. These cases close that gap. Every
    // dialect; metric only unless the units change text the matrix does not show (see tests/golden/README.md).

    /// One option case: a small project, the machine options it runs with, and the units and arcs settings it is written in.
    struct Case {
        slug: &'static str,
        make: fn(Units) -> ProjectData,
        opts: Opts,
        units: &'static [Units],
        arcs: &'static [bool],
        posts: &'static [Dialect],
    }

    const ALL: &[Dialect] = &Dialect::ALL;
    const MACH: &[Dialect] = &[Dialect::Mach];

    const METRIC: &[Units] = &[Units::Metric];
    const NOARCS: &[bool] = &[false];
    const START: &str = "(start code: dust shoe down)\n  M8  \n\nG4 P1";
    const END: &str = "M9\n(end code: dust shoe up)";

    fn cases() -> Vec<Case> {
        vec![
            Case {
                slug: "opt-numbered",
                make: |_| small_job(false),
                opts: Opts {
                    numbered: true,
                    ..PLAIN
                },
                units: METRIC,
                arcs: &[false, true],
                posts: ALL,
            },
            Case {
                slug: "opt-start-end-code",
                make: |_| small_job(false),
                opts: Opts {
                    start: Some(START),
                    end: Some(END),
                    ..PLAIN
                },
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-start-end-code-numbered",
                make: |_| small_job(false),
                opts: Opts {
                    numbered: true,
                    start: Some(START),
                    end: Some(END),
                    ..PLAIN
                },
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-wcs-g56-spin0",
                make: |_| small_job(false),
                opts: Opts {
                    wcs: Some(2),
                    spin_up: 0.0,
                    ..PLAIN
                },
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-wcs-g59-1",
                make: |_| small_job(false),
                opts: Opts {
                    wcs: Some(6),
                    ..PLAIN
                },
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "pause",
                make: |_| load("hardware_m0_aircut"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "pen",
                make: pen,
                opts: PLAIN,
                units: &[Units::Metric, Units::Imperial],
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "pen-tool-change",
                make: |_| small_job(true),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "rest-pocket",
                make: rest_pocket,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "trochoidal",
                make: trochoidal,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "photo-vcarve",
                make: photo,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "plug-piece",
                make: plug_piece,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // tool numbers from the machine's tool rack (T5, T7) on the built-in Mach3 / LinuxCNC, the only built-in that writes them
            Case {
                slug: "rack",
                make: |_| load("rack_two_tools"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: MACH,
            },
            // one tool numbered on the tool (the second one used, T1), the other by first use: it skips 1 and is T2
            Case {
                slug: "rack-first-use",
                make: rack_first_use,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: MACH,
            },
            // a stop whose message has X and Y words ("move X10 Y2 away"), then a profile that starts where the last one ended
            // (no XY move between): the arc fitter takes the position from the program, not from the words of the stop line
            Case {
                slug: "arc-start-after-stop",
                make: |_| arc_start_after_stop(),
                opts: PLAIN,
                units: METRIC,
                arcs: &[true],
                posts: ALL,
            },
            // toolpath-pipeline phase 0: every path cut() and the operation branches take that the matrix above does not reach
            Case {
                slug: "opt-lead",
                make: lead_in_out,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-helix",
                make: helix_entry,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-corner-slow",
                make: corner_slow,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-finish-pass",
                make: finish_pass,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-adaptive",
                make: adaptive,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-manual-tabs",
                make: manual_tabs,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-start-points",
                make: start_points,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-open-line",
                make: open_line,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-drill-peck",
                make: drill_peck,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-bore",
                make: bore_holes,
                opts: PLAIN,
                units: METRIC,
                arcs: &[false, true],
                posts: ALL,
            },
            Case {
                slug: "opt-chamfer",
                make: chamfer_edges,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-vcarve-flat",
                make: vcarve_flat,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-tabs-lead",
                make: tabs_lead,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-tabs-helix",
                make: tabs_helix,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-ramp-so-45",
                make: |_| pocket_ramp_so(45.0),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-ramp-so-50",
                make: |_| pocket_ramp_so(50.0),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // toolpath-pipeline phase 5: corner relief (dogbone and T-bone) on a pocket and an inside profile with 90° and 60° corners
            Case {
                slug: "opt-corners-dogbone",
                make: |_| corners_relief("dogbone"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-corners-tbone",
                make: |_| corners_relief("tbone"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            Case {
                slug: "opt-corners-tbone-short",
                make: |_| corners_relief("tbone-short"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // three-step-workflow phase 0: a mirrored shape keeps its start point (a start point on a profile; the mirror of the
            // shape, not the old fraction, decides where the cut begins)
            Case {
                slug: "opt-mirror-start",
                make: mirror_start,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // three-step-workflow phase 0: a 2 x 2 live grid array of a rectangle with a profile (evenly spaced tabs) and a pocket;
            // the second column is mirrored left to right, so `expand::for_cutting` pins both the tab and the start-point mirroring
            Case {
                slug: "live-array",
                make: live_array,
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // three-step-workflow phase 7: `parts.project.json`, a linked Part (profile with two manual tabs, a pocket, two holes) placed
            // three times (as drawn, turned 90 degrees, mirrored) with the first in a live 1 x 2 grid: four placements cut as shapes
            Case {
                slug: "parts",
                make: |_| load("parts"),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
            // three-step-workflow phase 11: operations by layer. A profile cuts the "Cut out" layer: two rectangles on it that are linked to
            // nothing, and a third also linked to the profile by hand (cut once); a pocket on a circle by its link only
            Case {
                slug: "opt-layer-op",
                make: |_| layer_op(true),
                opts: PLAIN,
                units: METRIC,
                arcs: NOARCS,
                posts: ALL,
            },
        ]
    }

    fn check_case(slug: &str) {
        let c = cases()
            .into_iter()
            .find(|c| c.slug == slug)
            .unwrap_or_else(|| panic!("no case {slug}"));
        check_project(c.slug, files_in(&c.make, &c.opts, c.units, c.arcs, c.posts));
    }

    #[test]
    fn golden_opt_numbered() {
        check_case("opt-numbered");
    }
    #[test]
    fn golden_opt_start_end_code() {
        check_case("opt-start-end-code");
    }
    #[test]
    fn golden_opt_start_end_code_numbered() {
        check_case("opt-start-end-code-numbered");
    }
    #[test]
    fn golden_opt_wcs_g56_spin0() {
        check_case("opt-wcs-g56-spin0");
    }
    #[test]
    fn golden_opt_wcs_g59_1() {
        check_case("opt-wcs-g59-1");
    }
    #[test]
    fn golden_pause() {
        check_case("pause");
    }
    #[test]
    fn golden_pen() {
        check_case("pen");
    }
    #[test]
    fn golden_pen_tool_change() {
        check_case("pen-tool-change");
    }
    #[test]
    fn golden_rest_pocket() {
        check_case("rest-pocket");
    }
    #[test]
    fn golden_trochoidal() {
        check_case("trochoidal");
    }
    #[test]
    fn golden_photo_vcarve() {
        check_case("photo-vcarve");
    }
    #[test]
    fn golden_plug_piece() {
        check_case("plug-piece");
    }
    #[test]
    fn golden_rack() {
        check_case("rack");
    }
    #[test]
    fn golden_rack_first_use() {
        check_case("rack-first-use");
    }
    #[test]
    fn golden_arc_start_after_stop() {
        check_case("arc-start-after-stop");
    }
    #[test]
    fn golden_opt_lead() {
        check_case("opt-lead");
    }
    #[test]
    fn golden_opt_helix() {
        check_case("opt-helix");
    }
    #[test]
    fn golden_opt_corner_slow() {
        check_case("opt-corner-slow");
    }
    #[test]
    fn golden_opt_finish_pass() {
        check_case("opt-finish-pass");
    }
    #[test]
    fn golden_opt_adaptive() {
        check_case("opt-adaptive");
    }
    #[test]
    fn golden_opt_manual_tabs() {
        check_case("opt-manual-tabs");
    }
    #[test]
    fn golden_opt_start_points() {
        check_case("opt-start-points");
    }
    #[test]
    fn golden_opt_open_line() {
        check_case("opt-open-line");
    }
    #[test]
    fn golden_opt_drill_peck() {
        check_case("opt-drill-peck");
    }
    #[test]
    fn golden_opt_bore() {
        check_case("opt-bore");
    }
    #[test]
    fn golden_opt_chamfer() {
        check_case("opt-chamfer");
    }
    #[test]
    fn golden_opt_vcarve_flat() {
        check_case("opt-vcarve-flat");
    }
    #[test]
    fn golden_opt_tabs_lead() {
        check_case("opt-tabs-lead");
    }
    #[test]
    fn golden_opt_tabs_helix() {
        check_case("opt-tabs-helix");
    }
    #[test]
    fn golden_opt_ramp_so_45() {
        check_case("opt-ramp-so-45");
    }
    #[test]
    fn golden_opt_ramp_so_50() {
        check_case("opt-ramp-so-50");
    }
    #[test]
    fn golden_opt_corners_dogbone() {
        check_case("opt-corners-dogbone");
    }
    #[test]
    fn golden_opt_corners_tbone() {
        check_case("opt-corners-tbone");
    }
    #[test]
    fn golden_opt_corners_tbone_short() {
        check_case("opt-corners-tbone-short");
    }
    #[test]
    fn golden_opt_mirror_start() {
        check_case("opt-mirror-start");
    }
    #[test]
    fn golden_live_array() {
        check_case("live-array");
    }
    #[test]
    fn golden_parts() {
        check_case("parts");
    }
    #[test]
    fn golden_opt_layer_op() {
        check_case("opt-layer-op");
    }

    /// Cutting by layer is the same as linking every shape of the layer by hand, byte for byte.
    #[test]
    fn an_operation_by_layer_cuts_as_the_same_shapes_linked_by_hand() {
        let by_layer = files_in(&|_| layer_op(true), &PLAIN, METRIC, NOARCS, &[ALL[0]]);
        let by_hand = files_in(&|_| layer_op(false), &PLAIN, METRIC, NOARCS, &[ALL[0]]);
        assert_eq!(by_layer, by_hand);
    }

    /// Every case has its test above (a case without one would never be compared).
    #[test]
    fn every_case_has_a_test() {
        let src = include_str!("golden.rs");
        for c in cases() {
            assert!(
                src.contains(&format!("check_case(\"{}\")", c.slug)),
                "case {} has no #[test]",
                c.slug
            );
        }
    }

    fn load(name: &str) -> ProjectData {
        load_project(&fs::read_to_string(super::data(&format!("{name}.project.json"))).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .data
    }

    // ---------- the TX-35 package ----------

    /// `tests/data/tx35_two_tools.project.json` on the machine of `examples/machines/tx35` (its own post), with the post's
    /// `stop_spindle_before_tool_change` on (its default) and off: the file exactly as `patio-gcode --machine examples/machines/tx35 -o`
    /// writes it (`Output::program_text`: CRLF after every line), and its notes.
    fn tx35_files() -> Vec<(String, String)> {
        let dir = root().join("examples/machines/tx35");
        let (m, notes) = patiocnc_core::machines::read_folder(&dir, "examples/machines/tx35")
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(notes.is_empty(), "{notes:?}");
        let mut out = vec![];
        for on in [true, false] {
            let mut m = m.clone();
            patiocnc_core::machines::set_prop(
                &mut m,
                "stop_spindle_before_tool_change",
                PropValue::Bool(on),
            );
            let mut d = load("tx35_two_tools");
            patiocnc_core::machines::apply_to_project(&mut d, &m);
            let parts = sheets::generate(&d, Units::Metric).unwrap_or_else(|e| panic!("tx35: {e}"));
            assert_eq!(parts.len(), 1);
            let name = format!("tx35-stop-{}", if on { "on" } else { "off" });
            out.push((format!("{name}.nc"), parts[0].out.program_text()));
            out.push((
                format!("{name}.notes.txt"),
                parts[0]
                    .out
                    .notes
                    .iter()
                    .map(|x| format!("{x}\n"))
                    .collect(),
            ));
        }
        out
    }

    #[test]
    fn golden_tx35() {
        check_project("tx35", tx35_files());
    }

    /// A new project with the bundled tools, their ids pinned (the real ones come from the clock).
    /// Z0 stays on the stock top here: these cases freeze that zero, the samples the default one on the bed.
    fn blank() -> ProjectData {
        let mut d = shapes::blank_project().data;
        d.stock.zm = "top".into();
        for (i, t) in d.tools.iter_mut().enumerate() {
            t.id = format!("t{:02}", i + 1);
        }
        d
    }

    /// A small two-tool job on a 60 x 40 x 6 mm stock, 1 mm deep in one pass, no ramp: a 3 mm cutter round a 15 x 10 mm rectangle, then
    /// a 6 mm cutter inside a 16 mm circle (a tool change in every dialect, arcs to fit). With `pen`: a pause after the first
    /// operation (with the default message) and a pen drawing a rectangle between the two cutters, so `select_pen` changes from
    /// a cutter with the spindle stopped and `select_tool` changes back from the pen.
    fn small_job(pen: bool) -> ProjectData {
        let mut d = blank();
        d.stock.w = 60.0;
        d.stock.h = 40.0;
        d.stock.t = 6.0;
        let tool = |d: &ProjectData, n: &str| {
            d.tools
                .iter()
                .find(|t| t.name == n)
                .map(|t| t.id.clone())
                .unwrap_or_else(|| panic!("no {n}"))
        };
        let op = |id: i64, tool: String, kind: &str| {
            let mut p = shapes::default_op_params(&tool);
            p.kind = patiocnc_core::opkind::OpKind::parse(kind).unwrap();
            p.depth = 1.0;
            p.pass_depth = Some(1.0);
            p.ramp = false;
            Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            }
        };
        let (t3, t6) = (
            tool(&d, "3 mm flat end mill"),
            tool(&d, "6 mm flat end mill"),
        );
        d.ops.push(op(1, t3, "outside"));
        d.loops.push(shapes::new_rect(
            [5.0, 5.0],
            [20.0, 15.0],
            0.0,
            OperationId::from_wire(1),
        ));
        if pen {
            let p = load("hardware_pen_test").tools[0].clone();
            d.ops[0].p.pause = Some(String::new());
            d.ops.push(op(2, p.id.clone(), "draw"));
            d.ops[1].p.depth = 0.0;
            d.tools.push(p);
            d.loops.push(shapes::new_rect(
                [25.0, 5.0],
                [35.0, 15.0],
                0.0,
                OperationId::from_wire(2),
            ));
        }
        d.ops.push(op(3, t6, "inside"));
        d.loops.push(shapes::new_circle(
            [45.0, 25.0],
            8.0,
            OperationId::from_wire(3),
        ));
        d.oid = 3;
        d
    }

    /// The pen test (an air run, a pause without the spindle, the real drawing), with a pen-down dwell on the second operation
    /// (0.125 s, written with two decimals: `G4 P0.13`).
    fn pen(_: Units) -> ProjectData {
        let mut d = load("hardware_pen_test");
        d.ops[1].p.dwell = Some(0.125);
        d
    }

    /// A pocket with a 6 mm cutter and a 2 mm Corners tool (rest machining), as `PATIOCNC_SHOW_REST` makes it.
    fn rest_pocket(_: Units) -> ProjectData {
        let mut d = blank();
        let by = |d: &ProjectData, n: &str| {
            d.tools
                .iter()
                .find(|t| t.name == n)
                .map(|t| t.id.clone())
                .unwrap_or_else(|| panic!("no {n}"))
        };
        let mut p = shapes::default_op_params(&by(&d, "6 mm flat end mill"));
        p.kind = patiocnc_core::opkind::OpKind::Pocket;
        p.depth = 4.0;
        p.rest = Some(by(&d, "2 mm flat end mill"));
        d.stock.w = 100.0;
        d.stock.h = 80.0;
        d.stock.t = 10.0;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d.loops.push(shapes::new_rect(
            [20.0, 20.0],
            [80.0, 60.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d
    }

    /// Trochoidal clearing of the pocket with an island, as tests/trochoidal.rs makes it: with arcs off, only the loops are
    /// fitted as arcs (the per-range fitter).
    fn trochoidal(_: Units) -> ProjectData {
        let mut d = load("pocket_island");
        for o in d.ops.iter_mut() {
            o.p.troch = true;
            o.p.ramp = false;
            o.p.depth = 1.5;
            o.p.pass_depth = Some(1.5);
        }
        d
    }

    /// A photo V-carve of a 60 x 40 mm gradient on a 100 x 100 x 12 mm stock, as tests/photo_vcarve.rs makes it.
    fn photo(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 100.0;
        d.stock.t = 12.0;
        d.tools = setup::starter_tools(setup::ToolChoice {
            vbits: true,
            ..Default::default()
        });
        for (i, t) in d.tools.iter_mut().enumerate() {
            t.id = format!("t{:02}", i + 1);
        }
        let (nx, ny) = (240usize, 160usize);
        let mut b = Vec::new();
        for _ in 0..ny {
            for i in 0..nx {
                b.extend(((65535 - i * 65535 / (nx - 1)) as u16).to_le_bytes());
            }
        }
        d.relief = Some(Relief {
            name: "gradient".into(),
            nx,
            ny,
            res: 0.25,
            zmax: 3.0,
            hm: b64(&b).into(),
            x: 20.0,
            y: 30.0,
            scale: 1.0,
            edge: false,
        });
        shapes::add_operation(
            &mut d,
            &Default::default(),
            patiocnc_core::opkind::OpKind::Photo,
        )
        .expect("a photo operation");
        d
    }

    fn b64(d: &[u8]) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut o = String::new();
        for c in d.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            o.push(A[(n >> 18) as usize & 63] as char);
            o.push(A[(n >> 12) as usize & 63] as char);
            o.push(if c.len() > 1 {
                A[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            o.push(if c.len() > 2 {
                A[n as usize & 63] as char
            } else {
                '='
            });
        }
        o
    }

    /// The rack project without its rack: the 6 mm end mill (used second) has its own number 1, so the 1/8" end mill (used first) is
    /// numbered by first use and skips 1: T2.
    fn rack_first_use(_: Units) -> ProjectData {
        let mut d = load("rack_two_tools");
        if let Some(m) = d.machine.as_mut() {
            m.tool_table.clear();
        }
        let t = d
            .tools
            .iter_mut()
            .find(|t| t.name == "6 mm flat end mill")
            .expect("the 6 mm end mill");
        t.number = Some(1);
        d
    }

    /// Two profiles round the same 16 mm circle with the 3 mm cutter, 1 mm deep in one pass, no ramp, and a pause after the first whose
    /// message has X and Y words. The second profile starts where the first ended, so no XY move stands between the stop line and its
    /// cuts: the fitter must start the second circle from where the tool is, not from "X10 Y2" in the stop's text (GRBL `M0 ; move X10
    /// Y2 away`, Mach3 `M0 (move X10 Y2 away)`; Marlin writes "X 10" and was never read as a move).
    fn arc_start_after_stop() -> ProjectData {
        let mut d = blank();
        d.stock.w = 60.0;
        d.stock.h = 40.0;
        d.stock.t = 6.0;
        let t3 = d
            .tools
            .iter()
            .find(|t| t.name == "3 mm flat end mill")
            .map(|t| t.id.clone())
            .expect("the 3 mm end mill");
        let op = |id: i64| {
            let mut p = shapes::default_op_params(&t3);
            p.kind = patiocnc_core::opkind::OpKind::Outside;
            p.depth = 1.0;
            p.pass_depth = Some(1.0);
            p.ramp = false;
            Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            }
        };
        d.ops.push(op(1));
        d.ops[0].p.pause = Some("move X10 Y2 away".into());
        d.ops.push(op(2));
        d.loops.push(shapes::new_circle(
            [30.0, 20.0],
            8.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_circle(
            [30.0, 20.0],
            8.0,
            OperationId::from_wire(2),
        ));
        d.oid = 2;
        d
    }

    /// An inlay whose plug is cut from a second sheet, 8 mm thick: a file per sheet.
    fn plug_piece(_: Units) -> ProjectData {
        let mut d = blank();
        d.loops
            .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
        patiocnc_core::ids::normalize(&mut d);
        let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
        assert!(
            shapes::add_operation(&mut d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none()
        );
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        let board = patiocnc_core::model::Stock {
            t: 8.0,
            mat: "darkwood".into(),
            ..patiocnc_core::sheets::plug_stock(&d.stock)
        };
        shapes::put_plug_on_sheet(
            &mut d,
            pocket,
            plug,
            &patiocnc_core::sheets::PlugPlace::New(board),
        )
        .unwrap();
        d
    }

    fn tool_id(d: &ProjectData, name: &str) -> String {
        d.tools
            .iter()
            .find(|t| t.name == name)
            .map(|t| t.id.clone())
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// Lead-in and lead-out arcs on outside and inside profiles, plus a tight inside circle where no arc fits (`lead_skipped`).
    fn lead_in_out(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 80.0;
        d.stock.h = 55.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        for (id, kind) in [(1, "outside"), (2, "inside")] {
            let mut p = shapes::default_op_params(&t3);
            p.kind = patiocnc_core::opkind::OpKind::parse(kind).unwrap();
            p.depth = 3.0;
            p.pass_depth = Some(1.5);
            p.ramp = false;
            p.lead = Some(2.0);
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            });
        }
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [35.0, 35.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_circle(
            [57.5, 22.5],
            12.0,
            OperationId::from_wire(2),
        ));
        d.loops.push(shapes::new_circle(
            [57.5, 45.0],
            1.85,
            OperationId::from_wire(2),
        ));
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Helical entry on an outside profile (rectangle hitting `start_mid_edge`, plus a circle), a pocket with an island
    /// (outer ring helix, inner rings linking at depth), and a tight inside circle where no helix fits (`helix_skipped`).
    fn helix_entry(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        for (id, kind) in [(1, "outside"), (2, "pocket"), (3, "inside")] {
            let mut p = shapes::default_op_params(&t3);
            p.kind = patiocnc_core::opkind::OpKind::parse(kind).unwrap();
            p.depth = 3.0;
            p.pass_depth = Some(1.5);
            p.ramp = false;
            p.helix = true;
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            });
        }
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [35.0, 32.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_circle(
            [22.5, 46.0],
            6.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_rect(
            [45.0, 10.0],
            [90.0, 50.0],
            0.0,
            OperationId::from_wire(2),
        ));
        d.loops.push(shapes::new_rect(
            [60.0, 22.0],
            [74.0, 36.0],
            0.0,
            OperationId::from_wire(2),
        ));
        d.loops.push(shapes::new_circle(
            [8.0, 52.0],
            1.85,
            OperationId::from_wire(3),
        ));
        d.oid = 3;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Corner slowdown on the pocket with an island (`slow_moves`).
    fn corner_slow(_: Units) -> ProjectData {
        let mut d = load("pocket_island");
        for o in d.ops.iter_mut() {
            o.p.cslow = Some(50.0);
            o.p.ramp = false;
            o.p.depth = 3.0;
            o.p.pass_depth = Some(1.5);
        }
        d
    }

    /// Wall finishing pass (`w_leave = 0.3`): an outside profile at the roughing depths (`f_pass = None`) and a pocket at full depth (`f_pass = Some(0.0)`).
    fn finish_pass(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p1 = shapes::default_op_params(&t3);
        p1.kind = patiocnc_core::opkind::OpKind::Outside;
        p1.depth = 6.0;
        p1.d_man = true;
        p1.pass_depth = Some(2.0);
        p1.w_leave = Some(0.3);
        p1.ramp = false;
        let mut p2 = shapes::default_op_params(&t3);
        p2.kind = patiocnc_core::opkind::OpKind::Pocket;
        p2.depth = 6.0;
        p2.d_man = true;
        p2.pass_depth = Some(2.0);
        p2.w_leave = Some(0.3);
        p2.f_pass = Some(0.0);
        p2.ramp = false;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p: p1,
        });
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(2).unwrap(),
            p: p2,
        });
        d.loops.push(shapes::new_rect(
            [10.0, 15.0],
            [40.0, 45.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_rect(
            [55.0, 15.0],
            [90.0, 45.0],
            0.0,
            OperationId::from_wire(2),
        ));
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Adaptive clearing on a pocket with an island (light stepover, rounded inner rings).
    fn adaptive(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 80.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t6 = tool_id(&d, "6 mm flat end mill");
        let mut p = shapes::default_op_params(&t6);
        p.kind = patiocnc_core::opkind::OpKind::Pocket;
        p.depth = 3.0;
        p.pass_depth = Some(1.5);
        p.adaptive = true;
        p.adaptive_so = Some(18.0);
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [65.0, 48.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_rect(
            [30.0, 23.0],
            [44.0, 35.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Manual tabs on `outside_holes`, placed on the rectangle outline (as `tests/tabs.rs` places them).
    fn manual_tabs(_: Units) -> ProjectData {
        let mut d = load("outside_holes");
        let anchor = |loops: &[patiocnc_core::model::LoopData], pt: [f64; 2]| {
            let li = (0..loops.len())
                .min_by(|&a, &b| {
                    shapes::dist_to_loop(&loops[a], pt)
                        .total_cmp(&shapes::dist_to_loop(&loops[b], pt))
                })
                .unwrap();
            shapes::tab_anchor(loops, loops[li].id, pt).unwrap()
        };
        let tabs = vec![
            anchor(&d.loops, [70.0, 30.0]),
            anchor(&d.loops, [110.0, 55.0]),
        ];
        let op = &mut d.ops[0].p;
        op.depth = 3.0;
        op.pass_depth = Some(1.0);
        op.ramp = false;
        op.tabs = true;
        op.tab_w = Some(6.0);
        op.tab_h = Some(2.0);
        op.tab_pts = Some(tabs);
        d
    }

    /// Start points placed on closed shapes, in both cutting directions (`climb` and `conv`).
    fn start_points(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        for (id, kind, dir) in [(1, "outside", "climb"), (2, "inside", "conv")] {
            let mut p = shapes::default_op_params(&t3);
            p.kind = patiocnc_core::opkind::OpKind::parse(kind).unwrap();
            p.dir = dir.into();
            p.depth = 2.0;
            p.pass_depth = Some(1.0);
            p.ramp = false;
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            });
        }
        let mut r1 = shapes::new_rect([10.0, 10.0], [40.0, 40.0], 0.0, OperationId::from_wire(1));
        r1.start = shapes::places::round(&r1, 0.3);
        let mut r2 = shapes::new_rect([55.0, 10.0], [90.0, 45.0], 0.0, OperationId::from_wire(2));
        r2.start = shapes::places::round(&r2, 0.65);
        d.loops.push(r1);
        d.loops.push(r2);
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// An open L-shaped line cut back and forth over three depths (`at_end`).
    fn open_line(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 60.0;
        d.stock.h = 40.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params(&t3);
        p.kind = patiocnc_core::opkind::OpKind::Online;
        p.depth = 3.0;
        p.pass_depth = Some(1.0);
        p.ramp = false;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(
            shapes::new_poly(
                &[[10.0, 10.0], [40.0, 10.0], [40.0, 30.0]],
                false,
                OperationId::from_wire(1),
            )
            .unwrap(),
        );
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Drill with pecks: three circles visited nearest-first, a drill point, a hole wider than the tool and a non-circle (both noted).
    fn drill_peck(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 120.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params(&t3);
        p.kind = patiocnc_core::opkind::OpKind::Drill;
        p.depth = 6.0;
        p.pass_depth = Some(2.0);
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(shapes::new_circle(
            [100.0, 20.0],
            1.5,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_circle(
            [10.0, 10.0],
            1.5,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_circle(
            [12.0, 30.0],
            1.5,
            OperationId::from_wire(1),
        ));
        d.loops
            .push(shapes::new_point([40.0, 25.0], OperationId::from_wire(1)));
        d.loops.push(shapes::new_circle(
            [70.0, 35.0],
            5.0,
            OperationId::from_wire(1),
        ));
        d.loops.push(shapes::new_rect(
            [50.0, 10.0],
            [53.0, 13.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Bored holes on a 100 x 60 x 6 mm stock: a 4 mm cutter through a 7 mm hole (one helix) and a 20 mm hole (helix and rings,
    /// 3 mm a pass), then a 6 mm cutter 3 mm into a 10 mm and a 24 mm hole, conventional, with a 10 degree helix.
    fn bore_holes(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 60.0;
        d.stock.t = 6.0;
        let op = |tool: &str, depth: f64, pass: f64| {
            let mut p = shapes::default_op_params(tool);
            p.kind = patiocnc_core::opkind::OpKind::Bore;
            p.depth = depth;
            p.pass_depth = Some(pass);
            p
        };
        let through = op(&tool_id(&d, "4 mm flat end mill"), 6.0, 3.0);
        let mut blind = op(&tool_id(&d, "6 mm flat end mill"), 3.0, 1.5);
        blind.dir = "conv".into();
        blind.helix_a = Some(10.0);
        for (n, p) in [(1, through), (2, blind)] {
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(n).unwrap(),
                p,
            });
        }
        for (c, r, n) in [
            ([15.0, 15.0], 3.5, 1),
            ([45.0, 40.0], 10.0, 1),
            ([15.0, 42.0], 5.0, 2),
            ([80.0, 22.0], 12.0, 2),
        ] {
            d.loops
                .push(shapes::new_circle(c, r, OperationId::from_wire(n)));
        }
        d.oid = 2;
        d.act = OperationId::from_wire(2);
        d
    }

    /// Chamfers after the cuts that clear their sides, on a 100 x 60 x 6 mm stock: a 6 mm end mill pockets a 16 mm circle 4 mm deep
    /// and cuts a 35 x 40 mm part out with tabs; a 90° V-bit then breaks the part's outside 1 mm wide (automatic overrun, 1 mm) and
    /// the pocket's rim 0.8 mm wide (0.5 mm overrun, conventional).
    fn chamfer_edges(_: Units) -> ProjectData {
        use patiocnc_core::opkind::OpKind;
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 60.0;
        d.stock.t = 6.0;
        let mill = tool_id(&d, "6 mm flat end mill");
        let vbit = tool_id(&d, "90° V-bit (6 mm)");
        let op = |kind: OpKind, tool: &str, depth: f64| {
            let mut p = shapes::default_op_params(tool);
            p.kind = kind;
            p.depth = depth;
            p.tabs = false;
            p
        };
        let pocket = op(OpKind::Pocket, &mill, 4.0);
        let mut outline = op(OpKind::Outside, &mill, 6.2);
        outline.tabs = true;
        let edge = op(OpKind::Chamfer, &vbit, 1.0);
        let mut rim = op(OpKind::Chamfer, &vbit, 0.8);
        rim.side = Some("inside".into());
        rim.overrun = Some(0.5);
        rim.dir = "conv".into();
        for (n, p) in [(1, pocket), (2, outline), (3, edge), (4, rim)] {
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(n).unwrap(),
                p,
            });
        }
        let mut hole = shapes::new_circle([25.0, 30.0], 8.0, OperationId::from_wire(1));
        hole.ops.push(OperationId::from_wire(4).unwrap());
        d.loops.push(hole);
        let mut part = shapes::new_rect([55.0, 10.0], [90.0, 50.0], 0.0, OperationId::from_wire(2));
        part.ops.push(OperationId::from_wire(3).unwrap());
        d.loops.push(part);
        d.oid = 4;
        d.act = OperationId::from_wire(4);
        d
    }

    /// V-carve with a flat depth cleared by a flat end mill, and the V-bit cleaning the corners (`tests/vcarve_flat.rs`).
    fn vcarve_flat(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 100.0;
        d.stock.h = 80.0;
        d.stock.t = 12.0;
        let mut v = d
            .tools
            .iter()
            .find(|t| t.shape == "vbit")
            .expect("a V-bit")
            .clone();
        v.id = "v90".into();
        v.angle = 90.0;
        v.dia = 12.0;
        v.name = "90 deg V-bit".into();
        d.tools.push(v);
        let flat_id = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params("v90");
        p.kind = patiocnc_core::opkind::OpKind::VCarve;
        p.depth = 5.0;
        p.flat = Some(2.0);
        p.tool2 = Some(flat_id);
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(shapes::new_rect(
            [20.0, 20.0],
            [80.0, 60.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Holding tabs combined with lead-in/out arcs: lead wraps plain passes above the tab top and tabbed passes below it.
    fn tabs_lead(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 80.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params(&t3);
        p.kind = patiocnc_core::opkind::OpKind::Outside;
        p.depth = 3.0;
        p.pass_depth = Some(1.0);
        p.ramp = false;
        p.tabs = true;
        p.tab_h = Some(1.5);
        p.tab_w = Some(5.0);
        p.tab_n = Some(4.0);
        p.lead = Some(2.0);
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(shapes::new_rect(
            [20.0, 15.0],
            [60.0, 45.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Holding tabs combined with helical entry: passes above the tab top helix in, passes below plunge and lift over the tabs.
    fn tabs_helix(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 80.0;
        d.stock.h = 60.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params(&t3);
        p.kind = patiocnc_core::opkind::OpKind::Outside;
        p.depth = 3.0;
        p.pass_depth = Some(1.0);
        p.ramp = false;
        p.tabs = true;
        p.tab_h = Some(1.5);
        p.tab_w = Some(5.0);
        p.tab_n = Some(4.0);
        p.helix = true;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.push(shapes::new_rect(
            [20.0, 15.0],
            [60.0, 45.0],
            0.0,
            OperationId::from_wire(1),
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Ramped pocket with stepover `so` %: at 45 % inner rings link at depth and outer rings level every depth (`inner_plunge`);
    /// at 50 % inner rings ramp and only the last depth gets a levelling lap.
    fn pocket_ramp_so(so: f64) -> ProjectData {
        let mut d = load("pocket_island");
        for o in d.ops.iter_mut() {
            o.p.ramp = true;
            o.p.depth = 3.0;
            o.p.pass_depth = Some(1.5);
            o.p.custom = Some(CustomFeeds {
                so: Some(so),
                ..Default::default()
            });
        }
        d
    }

    /// Corner relief (`dogbone`, `tbone` or `tbone-short`) on a 40 x 20 mm pocket and an inside profile with 90° and 60° corners (6 mm flat cutter).
    fn corners_relief(style: &str) -> ProjectData {
        let mut d = blank();
        d.stock.w = 110.0;
        d.stock.h = 60.0;
        d.stock.t = 10.0;
        let t6 = tool_id(&d, "6 mm flat end mill");
        for (id, kind) in [(1, "pocket"), (2, "inside")] {
            let mut p = shapes::default_op_params(&t6);
            p.kind = patiocnc_core::opkind::OpKind::parse(kind).unwrap();
            p.depth = 4.0;
            p.pass_depth = Some(2.0);
            p.ramp = false;
            p.corners = Some(style.into());
            d.ops.push(Operation {
                name: String::new(),
                id: OperationId::from_wire(id).unwrap(),
                p,
            });
        }
        // Op 1: 40 x 20 mm rectangular pocket (90° corners, distinct wall lengths for T-bone wall choice)
        d.loops.push(shapes::new_rect(
            [10.0, 15.0],
            [50.0, 35.0],
            0.0,
            OperationId::from_wire(1),
        ));
        // Op 2: inside profile with 90° corners at (60, 15) and (60, 40), a 60° corner at (100, 15), and a 120° corner at top-right
        let top_right_x = 100.0 - 25.0 / 3.0_f64.sqrt();
        d.loops.push(
            shapes::new_poly(
                &[
                    [60.0, 15.0],
                    [100.0, 15.0],
                    [top_right_x, 40.0],
                    [60.0, 40.0],
                ],
                true,
                OperationId::from_wire(2),
            )
            .unwrap(),
        );
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// A profile with a start point, mirrored left to right in place (`shapes::mirror_selection`). The start is a fraction of the
    /// way round the outline and the mirror turns the loop round, so the mirrored shape must carry the mirrored start point, not the
    /// old fraction: without the fix the cut begins on the opposite edge (the second short side instead of the first).
    fn mirror_start(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 60.0;
        d.stock.h = 40.0;
        d.stock.t = 6.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut p = shapes::default_op_params(&t3);
        p.kind = patiocnc_core::opkind::OpKind::Outside;
        p.depth = 1.0;
        p.pass_depth = Some(1.0);
        p.ramp = false;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        let mut r = shapes::new_rect([10.0, 10.0], [40.0, 40.0], 0.0, OperationId::from_wire(1));
        r.start = shapes::places::round(&r, 0.2);
        d.loops.push(r);
        let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
        assert!(shapes::mirror_selection(
            &mut d.loops,
            &mut d.ops,
            &sel,
            true
        ));
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d
    }

    /// A 2 x 2 live grid of a 40 x 30 mm rectangle with a profile (four evenly spaced tabs) and a pocket, the second column mirrored
    /// left to right, and a start point on the rectangle. The copies are made by `expand::for_cutting`, so the mirrored column pins that a
    /// copy's tabs and start point go with it.
    fn live_array(_: Units) -> ProjectData {
        let mut d = blank();
        d.stock.w = 120.0;
        d.stock.h = 100.0;
        d.stock.t = 12.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut prof = shapes::default_op_params(&t3);
        prof.kind = patiocnc_core::opkind::OpKind::Outside;
        prof.depth = 3.0;
        prof.pass_depth = Some(1.5);
        prof.ramp = false;
        prof.tabs = true;
        prof.tab_n = Some(4.0);
        prof.tab_w = Some(5.0);
        prof.tab_h = Some(2.0);
        let mut pocket = shapes::default_op_params(&t3);
        pocket.kind = patiocnc_core::opkind::OpKind::Pocket;
        pocket.depth = 2.0;
        pocket.pass_depth = Some(2.0);
        pocket.ramp = false;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p: prof,
        });
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(2).unwrap(),
            p: pocket,
        });
        let mut r = shapes::new_rect([10.0, 10.0], [50.0, 40.0], 0.0, OperationId::from_wire(1));
        r.add_operation(OperationId::from_wire(2).unwrap());
        r.start = shapes::places::round(&r, 0.1);
        d.loops.push(r);
        patiocnc_core::arrays::create(
            &mut d,
            &[0],
            GridArray {
                cols: 2,
                rows: 2,
                sx: 10.0,
                sy: 10.0,
                mir_col_x: true,
                ..GridArray::default()
            },
        );
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// A 120 x 80 mm stock with a "Cut out" layer holding three 30 x 20 mm rectangles, the last also linked to the profile, and a circle
    /// on the first layer in a pocket. With `by_layer` the profile cuts the layer (`OpParams.layers`); without, the rectangles are
    /// linked to it by hand.
    fn layer_op(by_layer: bool) -> ProjectData {
        let mut d = blank();
        d.stock.w = 120.0;
        d.stock.h = 80.0;
        d.stock.t = 6.0;
        let t3 = tool_id(&d, "3 mm flat end mill");
        let mut prof = shapes::default_op_params(&t3);
        prof.kind = patiocnc_core::opkind::OpKind::Outside;
        prof.depth = 2.0;
        prof.pass_depth = Some(2.0);
        prof.ramp = false;
        let mut pocket = shapes::default_op_params(&t3);
        pocket.kind = patiocnc_core::opkind::OpKind::Pocket;
        pocket.depth = 1.0;
        pocket.pass_depth = Some(1.0);
        pocket.ramp = false;
        if by_layer {
            prof.layers = vec![LayerId::from_wire(1)];
        }
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p: prof,
        });
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(2).unwrap(),
            p: pocket,
        });
        d.layers.push(patiocnc_core::model::Layer {
            id: LayerId::from_wire(1),
            name: "Cut out".into(),
            color: String::new(),
            hidden: false,
            locked: false,
        });
        for (k, x) in [10.0, 45.0, 80.0].into_iter().enumerate() {
            let linked = !by_layer || k == 2;
            let mut r = shapes::new_rect(
                [x, 10.0],
                [x + 30.0, 30.0],
                0.0,
                if linked {
                    OperationId::from_wire(1)
                } else {
                    None
                },
            );
            r.lay = Some(LayerId::from_wire(1));
            d.loops.push(r);
        }
        d.loops.push(shapes::new_circle(
            [60.0, 55.0],
            10.0,
            OperationId::from_wire(2),
        ));
        patiocnc_core::ids::normalize(&mut d);
        d.oid = 2;
        d.act = OperationId::from_wire(1);
        d
    }

    /// Every directory in tests/golden/ belongs to a project that is still checked (a renamed example leaves none behind).
    #[test]
    fn golden_dirs_have_a_project() {
        if updating() {
            return;
        } // the other tests are writing them
        let mut known: Vec<String> = example_projects().into_iter().map(|(s, _)| s).collect();
        known.extend(
            [
                Kind::NamePlate,
                Kind::Box,
                Kind::Relief,
                Kind::ShapedRelief,
                Kind::Oval,
                Kind::DiamondSign,
                Kind::FlutedColumn,
                Kind::TwoSheets,
            ]
            .map(|k| sample_slug(k).to_string()),
        );
        known.extend(cases().iter().map(|c| c.slug.to_string()));
        known.push("tx35".into());
        for e in fs::read_dir(golden_dir())
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
        {
            let n = e.file_name().to_string_lossy().into_owned();
            assert!(
                known.contains(&n),
                "tests/golden/{n} has no project: remove it, or add the project back"
            );
        }
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn a_difference_names_the_line() {
        let d = first_difference("f.nc", "G21\nG0 Z5\nG1 X1", "G21\nG0 Z5\nG1 X2").unwrap();
        assert!(
            d.contains("line 3")
                && d.contains("expected      3 | G1 X1")
                && d.contains("actual        3 | G1 X2"),
            "{d}"
        );
        assert!(first_difference("f.nc", "a\nb", "a")
            .unwrap()
            .contains("<end of file>"));
        assert!(first_difference("f.nc", "a", "a").is_none());
    }
}

//! The TX-35 tool-changer package (`examples/machines/tx35/`), safe on the real machine and compared with its VCarve output
//! (`tests/data/tx35/`, read-only).
//!
//! - the comparison project (`tests/data/tx35_two_tools.project.json`) carries the folder's machine;
//! - an earlier program for it, with the five faults the safety checks were made for (`tests/fixtures/tx35-phase4a/`), is refused;
//! - the package's program, as the file is written (`Output::program_text`, CRLF), against the VCarve files: structurally, with the
//!   allowed differences listed in `ALLOWED`;
//! - goldens of the comparison project with `stop_spindle_before_tool_change` on and off (`tests/golden/tx35/`).
use patiocnc_core::machines::{apply_to_project, read_folder, set_prop};
use patiocnc_core::model::{Machine, ProjectData};
use patiocnc_core::post::{Package, Post, PropValue};
use patiocnc_core::program::Event;
use patiocnc_core::toolpath::Output;
use patiocnc_core::verify::{read, AtcCheck, AtcExpect};
use patiocnc_core::{load_project, save_project, Units};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn folder() -> PathBuf {
    root().join("examples/machines/tx35")
}
const PROJECT: &str = "tests/data/tx35_two_tools.project.json";

/// The machine in `examples/machines/tx35`, read as `patio-gcode --machine` reads it.
fn machine() -> Machine {
    let (m, notes) =
        read_folder(&folder(), "examples/machines/tx35").unwrap_or_else(|e| panic!("{e}"));
    assert!(notes.is_empty(), "{notes:?}");
    m
}

/// The comparison project on the folder's machine (as `--machine examples/machines/tx35` puts it on), with the spindle-stop property
/// set when `stop` says so.
fn project(stop: Option<bool>) -> ProjectData {
    let mut d = load_project(&std::fs::read_to_string(root().join(PROJECT)).unwrap())
        .unwrap()
        .data;
    let mut m = machine();
    if let Some(on) = stop {
        set_prop(
            &mut m,
            "stop_spindle_before_tool_change",
            PropValue::Bool(on),
        );
    }
    apply_to_project(&mut d, &m);
    d
}

/// The program as `patio-gcode -o` writes it: one part, no plug piece.
fn output(d: &ProjectData) -> Output {
    let mut parts =
        patiocnc_core::pieces::generate_parts(d, Units::Metric).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parts.len(), 1);
    parts.remove(0).out
}

/// Writes the comparison project: `rack_two_tools` (a pocket, then an outside profile of a circle with a ramped entry) with two tools
/// at VCarve's speeds (T11 at 14000 rpm first, then T10 at 18000 rpm), VCarve's feeds and safe Z, on the TX-35 machine of the folder
/// (whose rack names these tool ids). Run it after the package changes:
/// `cargo test --test integration tx35::write_the_comparison_project -- --ignored`.
#[test]
#[ignore]
fn write_the_comparison_project() {
    let mut f = load_project(
        &std::fs::read_to_string(root().join("tests/data/rack_two_tools.project.json")).unwrap(),
    )
    .unwrap();
    f.name =
        "TX-35: two tools at VCarve's speeds (T11 14000 rpm, T10 18000 rpm) and a circle".into();
    let d = &mut f.data;
    let (a, b) = (d.ops[0].p.tool.clone(), d.ops[1].p.tool.clone());
    for t in d.tools.iter_mut() {
        if t.id == a {
            t.id = "tx35-6mm-flat".into();
            t.name = "6 mm flat end mill".into();
            t.sys = "mm".into();
            t.dia = 6.0;
            t.rpm = 14000.0;
            t.feed = 2500.0;
            t.plunge = 2500.0;
            t.pd = 1.5;
        }
        if t.id == b {
            t.id = "tx35-3mm-flat".into();
            t.name = "3 mm flat end mill".into();
            t.sys = "mm".into();
            t.dia = 3.0;
            t.rpm = 18000.0;
            t.feed = 5000.0;
            t.plunge = 2500.0;
            t.pd = 1.0;
        }
    }
    d.ops[0].p.tool = "tx35-6mm-flat".into();
    d.ops[1].p.tool = "tx35-3mm-flat".into();
    d.job.safe = 14.28;
    apply_to_project(d, &machine());
    std::fs::write(root().join(PROJECT), save_project(&f).unwrap()).unwrap();
}

#[test]
fn the_comparison_project_carries_the_folders_machine() {
    let d = load_project(&std::fs::read_to_string(root().join(PROJECT)).unwrap())
        .unwrap()
        .data;
    let (copy, m) = (d.machine.clone().unwrap(), machine());
    assert_eq!(copy.post_package.as_ref().map(|p| &p.hash), m.post_package.as_ref().map(|p| &p.hash),
               "the project's copy of the TX-35 post differs from examples/machines/tx35: run write_the_comparison_project (see its comment)");
    assert_eq!(
        (
            copy.id.as_str(),
            copy.post.as_deref(),
            &copy.post_props,
            &copy.tool_table
        ),
        (
            m.id.as_str(),
            m.post.as_deref(),
            &m.post_props,
            &m.tool_table
        )
    );
    // the rack names the project's two tools: T11 at 14000 rpm, T10 at 18000 rpm
    for (slot, rpm) in [(11, 14000.0), (10, 18000.0)] {
        let s = m.tool_table.iter().find(|s| s.number == slot).unwrap();
        assert_eq!(
            d.tools.iter().find(|t| t.id == s.tool_id).map(|t| t.rpm),
            Some(rpm),
            "T{slot}"
        );
    }
    assert_eq!(d.job.safe, 14.28);
}

// ---------- the comparison with VCarve ----------

/// A VCarve reference output (`tests/data/tx35/vcarve/`), as committed: CRLF on every line.
fn vcarve(name: &str) -> String {
    std::fs::read_to_string(root().join("tests/data/tx35/vcarve").join(name)).unwrap()
}

/// The lines of a file whose every line ends with CR LF (the last one included).
fn crlf_lines(what: &str, text: &str) -> Vec<String> {
    assert!(
        text.ends_with("\r\n"),
        "{what}: the last line ends without CR LF"
    );
    let lines: Vec<String> = text[..text.len() - 2]
        .split("\r\n")
        .map(String::from)
        .collect();
    assert!(
        lines.iter().all(|l| !l.contains(['\r', '\n'])),
        "{what}: a line ends with a bare CR or LF"
    );
    lines
}

/// The words of a line without spaces: letter and number as written.
fn words(line: &str) -> Vec<(char, String)> {
    let mut out: Vec<(char, String)> = vec![];
    for c in line.chars() {
        if c.is_ascii_alphabetic() {
            out.push((c, String::new()));
        } else if let Some(w) = out.last_mut() {
            w.1.push(c);
        }
    }
    out
}
fn join(w: &[(char, String)]) -> String {
    w.iter().map(|(c, n)| format!("{c}{n}")).collect()
}
fn value(w: &[(char, String)], c: char) -> Option<f64> {
    w.iter().find(|x| x.0 == c).and_then(|x| x.1.parse().ok())
}

/// Both texts written the same way where VCarve's own output is not consistent, or writes what is in effect again (the normalisation
/// the fixtures' README asks for):
/// - no spaces (VCarve writes `G43 H11` in its header and `G43H10` at a tool change);
/// - `M03` as `M3`, and a spindle start as `M3S<rpm>` whatever the word order (VCarve: `M3S14000` in its header, `S18000M03` at a
///   tool change);
/// - VCarve's first feed move (its `FIRST_FEED_MOVE` block, `G1[X][Y][Z][F]`, after a rapid or when the feed changes) writes `G1`, the
///   feed and its axes even when they are in effect already (`G1X88.239Y172.581Z-2.000` then `G1X88.021Y172.697Z-2.000`); the package
///   writes each only when it changes (modal `G1`, X, Y, Z and F), so a `G1` while `G1` is in effect, and an axis or `F` that repeats
///   the value in effect, are left out. Both write them again after a tool change (the engine forgets its modal words there), so an
///   `M06` starts afresh; a machine-coordinate line (`G53`, `G28`) leaves the work position unknown.
///
/// Returns the lines and how many words that took out (none of the package's).
fn normalise(lines: &[String]) -> (Vec<String>, usize) {
    let (mut motion, mut feed, mut at, mut dropped) =
        (None::<u32>, None::<String>, [None::<String>, None, None], 0);
    let out = lines
        .iter()
        .map(|l| {
            let mut w = words(&l.replace(' ', ""));
            for x in w.iter_mut() {
                if x.0 == 'M' && x.1 == "03" {
                    x.1 = "3".into();
                }
            }
            if w.len() == 2
                && w.iter().any(|x| x.0 == 'M' && x.1 == "3")
                && w.iter().any(|x| x.0 == 'S')
            {
                w.sort_by_key(|x| x.0 != 'M');
            }
            if w.iter()
                .any(|x| x.0 == 'M' && x.1.parse::<u32>().ok() == Some(6))
            {
                motion = None;
                feed = None;
                at = [None, None, None];
            }
            if !moves(&w) && w.iter().any(|x| matches!(x.0, 'X' | 'Y' | 'Z')) {
                at = [None, None, None];
                return join(&w);
            }
            let before = w.len();
            let mut seen_g = None;
            w.retain(|x| {
                if x.0 == 'G' && matches!(x.1.as_str(), "0" | "1" | "2" | "3") {
                    let g: u32 = x.1.parse().unwrap();
                    let keep = !(g == 1 && motion == Some(1) && seen_g.is_none());
                    seen_g = Some(g);
                    return keep;
                }
                if x.0 == 'F' {
                    let keep = feed.as_deref() != Some(x.1.as_str());
                    feed = Some(x.1.clone());
                    return keep;
                }
                if let Some(a) = "XYZ".find(x.0) {
                    let keep = at[a].as_deref() != Some(x.1.as_str());
                    at[a] = Some(x.1.clone());
                    return keep;
                }
                true
            });
            if let Some(g) = seen_g {
                motion = Some(g);
            }
            dropped += before - w.len();
            join(&w)
        })
        .collect();
    (out, dropped)
}

/// A line moves in work coordinates (axis words, no G53 / G28).
fn moves(w: &[(char, String)]) -> bool {
    w.iter().any(|x| matches!(x.0, 'X' | 'Y' | 'Z'))
        && !w
            .iter()
            .any(|x| x.0 == 'G' && matches!(x.1.as_str(), "53" | "28"))
}

/// The parts of a normalised program: the header (up to the first `M06`), each tool-change block (from after the last cut before the
/// `M06` to the first move that moves Z alone after it, X and Y numbers as `#`), the footer (after the last cut), and the move lines in
/// between.
#[derive(Debug, Default)]
struct Parts {
    header: Vec<String>,
    changes: Vec<Vec<String>>,
    footer: Vec<String>,
    body: Vec<String>,
}

fn parts(lines: &[String]) -> Parts {
    let mut cut = vec![false; lines.len()];
    let mut motion = None;
    for (i, l) in lines.iter().enumerate() {
        let w = words(l);
        if let Some(g) = w
            .iter()
            .filter(|x| x.0 == 'G')
            .filter_map(|x| x.1.parse::<u32>().ok())
            .rfind(|g| *g <= 3)
        {
            motion = Some(g);
        }
        cut[i] = moves(&w) && matches!(motion, Some(1..=3));
    }
    let m6: Vec<usize> = (0..lines.len())
        .filter(|&i| {
            words(&lines[i])
                .iter()
                .any(|x| x.0 == 'M' && x.1.parse::<u32>().ok() == Some(6))
        })
        .collect();
    let abstract_xy = |l: &str| {
        let mut w = words(l);
        for x in w.iter_mut() {
            if matches!(x.0, 'X' | 'Y') {
                x.1 = "#".into();
            }
        }
        join(&w)
    };
    let mut p = Parts {
        header: lines[..m6[0]].to_vec(),
        ..Parts::default()
    };
    let mut body_from = m6[0];
    for &m in &m6 {
        let start = (0..m)
            .rev()
            .find(|&i| cut[i])
            .map_or(m6[0], |i| i + 1)
            .max(p.header.len());
        let end = (m + 1..lines.len())
            .find(|&i| {
                let w = words(&lines[i]);
                moves(&w)
                    && w.iter().all(|x| !matches!(x.0, 'X' | 'Y'))
                    && w.iter().any(|x| x.0 == 'Z')
            })
            .unwrap();
        p.body.extend(
            lines[body_from..start]
                .iter()
                .filter(|l| moves(&words(l)))
                .cloned(),
        );
        p.changes
            .push(lines[start..=end].iter().map(|l| abstract_xy(l)).collect());
        body_from = end + 1;
    }
    let last_cut = (0..lines.len()).rev().find(|&i| cut[i]).unwrap();
    p.body.extend(
        lines[body_from..=last_cut]
            .iter()
            .filter(|l| moves(&words(l)))
            .cloned(),
    );
    p.footer = lines[last_cut + 1..].to_vec();
    p
}

/// The word style of VCarve's move blocks (`TX-35_ATC.pp`: RAPID_MOVE `G0[X][Y][Z]`, FIRST_FEED_MOVE `G1[X][Y][Z][F]`, FEED_MOVE
/// `[X][Y][Z]`, the arcs `G2[X][Y][I][J][F]` / `G3…`, X/Y/Z/F modal, I/J always, X/Y/Z/I/J with 3 decimals and F with 1, padded), on
/// a normalised text: the letters of a move line in the order G X Y Z I J F and nothing else; G0, G2 and G3 on every rapid and arc,
/// G1 only when the motion changes to it, a line without a G only after G1; I and J on every arc and nowhere else; F only on a cut;
/// every number with its decimals. The first line that breaks one, with the rule; else how many move lines were read.
fn move_style(lines: &[String]) -> Result<usize, String> {
    let (mut motion, mut n) = (None::<u32>, 0);
    for (k, l) in lines.iter().enumerate() {
        let w = words(l);
        if !moves(&w) && !w.iter().any(|x| x.0 == 'F') {
            continue;
        }
        if w.iter()
            .any(|x| x.0 == 'G' && matches!(x.1.as_str(), "53" | "28"))
            || w.iter().any(|x| x.0 == 'G' && x.1 == "54")
        {
            continue;
        }
        let bad = |why: &str| Err(format!("line {} ({l}): {why}", k + 1));
        let rank = |c: char| "GXYZIJF".find(c);
        if w.iter().any(|x| rank(x.0).is_none())
            || w.windows(2).any(|p| rank(p[0].0) >= rank(p[1].0))
        {
            return bad(
                "letters out of the order G X Y Z I J F, a letter twice, or another letter",
            );
        }
        let g = w
            .iter()
            .find(|x| x.0 == 'G')
            .map(|x| x.1.parse::<u32>().unwrap());
        match g {
            Some(1) if motion == Some(1) => return bad("G1 while G1 is in effect"),
            Some(c) if c > 3 => return bad("a G code that is not a motion"),
            None if motion != Some(1) => {
                return bad("a line without G after G0, G2 or G3 (they are written on every line)")
            }
            _ => {}
        }
        let m = g.unwrap_or(1);
        motion = Some(m);
        let arc = matches!(m, 2 | 3);
        if arc != (w.iter().any(|x| x.0 == 'I') && w.iter().any(|x| x.0 == 'J'))
            || (!arc && w.iter().any(|x| matches!(x.0, 'I' | 'J')))
        {
            return bad("I and J on every arc, and only there");
        }
        if m == 0 && w.iter().any(|x| x.0 == 'F') {
            return bad("a feed on a rapid");
        }
        for (c, num) in &w {
            let dec = match c {
                'X' | 'Y' | 'Z' | 'I' | 'J' => 3,
                'F' => 1,
                _ => continue,
            };
            let ok = num.split_once('.').is_some_and(|(a, b)| {
                b.len() == dec
                    && b.bytes().all(|d| d.is_ascii_digit())
                    && a.trim_start_matches('-')
                        .bytes()
                        .all(|d| d.is_ascii_digit())
                    && !a.trim_start_matches('-').is_empty()
            });
            if !ok {
                return bad(&format!("{c}{num} is not written with {dec} decimals"));
            }
        }
        n += 1;
    }
    Ok(n)
}

/// Every arc's I and J are its centre from its start (incremental): the end is as far from that centre as the start, within the
/// rounding of three decimals. Returns how many arcs were checked.
fn arcs_are_incremental(what: &str, lines: &[String]) -> usize {
    let (mut pos, mut n) = ([None::<f64>; 2], 0);
    for l in lines {
        let w = words(l);
        if !moves(&w) {
            continue;
        }
        let to = [value(&w, 'X').or(pos[0]), value(&w, 'Y').or(pos[1])];
        if w.iter()
            .any(|x| x.0 == 'G' && matches!(x.1.as_str(), "2" | "3"))
        {
            let (Some(x0), Some(y0), Some(i), Some(j)) =
                (pos[0], pos[1], value(&w, 'I'), value(&w, 'J'))
            else {
                panic!("{what}: an arc without its start, I or J: {l}")
            };
            let (cx, cy) = (x0 + i, y0 + j);
            let (r0, r1) = (
                (x0 - cx).hypot(y0 - cy),
                (to[0].unwrap() - cx).hypot(to[1].unwrap() - cy),
            );
            assert!(
                (r0 - r1).abs() < 0.003,
                "{what}: {l}: I/J from the start give radius {r0} at the start and {r1} at the end"
            );
            n += 1;
        }
        pos = to;
    }
    n
}

/// What the TX-35 package may write differently from VCarve (spec, goal 1; `tests/data/tx35/README.md`). Anything else is a failure.
const ALLOWED: [&str; 4] = [
    "M5 before each M06 (stop_spindle_before_tool_change, default on): the spindle is stopped by the program, not by the tool-change macro",
    "the first tool without G54 X0 Y0, and its M06, G43 and spindle start before the first move in the order of every later tool change",
    "an M5 before the park at the end (VCarve leaves the stop to M30)",
    "a feed (start_feed, default F5000) on the first line, so the controller has one before the first move",
];

/// Two blocks, side by side, for a failure.
fn side_by_side(a: &[String], b: &[String]) -> String {
    (0..a.len().max(b.len()))
        .map(|i| {
            format!(
                "{:<28}| {}",
                a.get(i).map_or("", |s| s.as_str()),
                b.get(i).map_or("", |s| s.as_str())
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The package's program for the comparison project against one VCarve file: header, tool changes, footer, the form of the moves and
/// arcs. `stop`: the spindle-stop property.
fn compare(ours_text: &str, reference: &str, stop: bool) {
    let ours_raw = crlf_lines("PutiaCNC", ours_text);
    let theirs_raw = crlf_lines(reference, &vcarve(reference));
    let (ours, dropped) = normalise(&ours_raw);
    assert_eq!(dropped, 0, "the package writes G1 and F only when they change, so normalising takes nothing out of its text");
    let (theirs, _) = normalise(&theirs_raw);
    let (o, t) = (parts(&ours), parts(&theirs));
    let both = || {
        format!("allowed differences: {ALLOWED:#?}\n--- PutiaCNC (normalised) | {reference} (normalised)\n")
    };
    // the header, word for word, but allowed 4: the start feed on the first line
    let mut oh = o.header.clone();
    let first = words(&oh[0]);
    assert!(
        first.iter().any(|x| x.0 == 'F'),
        "{}the first line has no start feed: {}",
        both(),
        oh[0]
    );
    oh[0] = join(&first.into_iter().filter(|x| x.0 != 'F').collect::<Vec<_>>());
    let o = Parts { header: oh, ..o };
    assert_eq!(
        o.header,
        t.header,
        "{}header:\n{}",
        both(),
        side_by_side(&o.header, &t.header)
    );
    // the tool changes: the same tools at the same speeds, in the same order
    assert_eq!(
        o.changes.len(),
        t.changes.len(),
        "{}tool changes: {:?} | {:?}",
        both(),
        o.changes,
        t.changes
    );
    for (k, (a, b)) in o.changes.iter().zip(&t.changes).enumerate() {
        let mut a = a.clone();
        let mut b = b.clone();
        // allowed 1: M5 right before each M06 but the first (the spindle has not run yet), only with the property on
        let m = a.iter().position(|l| l.starts_with("M06")).unwrap();
        let stopped = m > 0 && a[m - 1] == "M5";
        assert_eq!(
            stopped,
            stop && k > 0,
            "{}tool change {}: M5 before M06 {}\n{}",
            both(),
            k + 1,
            if stop && k > 0 {
                "missing"
            } else {
                "not wanted"
            },
            side_by_side(&a, &b)
        );
        if stopped {
            a.remove(m - 1);
        }
        // allowed 2: the first tool: VCarve's header loads it with G54 X0 Y0 between, and its spindle start before G43
        if k == 0 {
            let g54 = b.iter().position(|l| l == "G54X#Y#").unwrap_or_else(|| {
                panic!(
                    "{}{reference}: no G54 X0 Y0 in the first tool's block",
                    both()
                )
            });
            b.remove(g54);
            let (mut sa, mut sb) = (a.clone(), b.clone());
            sa.sort();
            sb.sort();
            assert_eq!(
                sa,
                sb,
                "{}first tool: other lines\n{}",
                both(),
                side_by_side(&a, &b)
            );
            // ...in the order of VCarve's tool change: M06, G43, spindle
            assert!(
                a[0].starts_with("M06") && a[1].starts_with("G43H") && a[2].starts_with("M3S"),
                "{}first tool: M06, G43, spindle\n{}",
                both(),
                side_by_side(&a, &b)
            );
        } else {
            assert_eq!(
                a,
                b,
                "{}tool change {}:\n{}",
                both(),
                k + 1,
                side_by_side(&a, &b)
            );
        }
    }
    // the footer: allowed 3, an M5 before the park
    let mut f = o.footer.clone();
    assert_eq!(
        f.iter().filter(|l| *l == "M5").count(),
        1,
        "{}footer:\n{}",
        both(),
        side_by_side(&o.footer, &t.footer)
    );
    f.retain(|l| l != "M5");
    assert_eq!(
        f,
        t.footer,
        "{}footer:\n{}",
        both(),
        side_by_side(&o.footer, &t.footer)
    );
    // the moves: the word style of VCarve's move blocks (letters, order, decimals, modal words), which VCarve's own files keep too
    move_style(&theirs)
        .unwrap_or_else(|e| panic!("{reference} breaks the style it is the reference for: {e}"));
    let n = move_style(&ours).unwrap_or_else(|e| panic!("{}PutiaCNC's move: {e}", both()));
    assert!(n > 100, "{n} move lines");
}

#[test]
fn the_package_writes_what_vcarve_writes_but_the_allowed_differences() {
    for stop in [true, false] {
        let o = output(&project(Some(stop)));
        let text = o.program_text();
        for reference in ["flower.nc", "logo.nc"] {
            compare(&text, reference, stop);
        }
        // arcs as VCarve writes them: G2/G3 X Y I J, the centre from the start (checked on flower.nc's own arcs too)
        let lines = crlf_lines("PutiaCNC", &text);
        assert!(
            arcs_are_incremental("PutiaCNC", &lines) >= 2,
            "the circle is written as arcs"
        );
    }
    assert_eq!(
        arcs_are_incremental("flower.nc", &crlf_lines("flower.nc", &vcarve("flower.nc"))),
        4
    );
    for n in ["logo.nc", "LL_logo.nc"] {
        assert_eq!(
            arcs_are_incremental(n, &crlf_lines(n, &vcarve(n))),
            0,
            "{n} has no arcs (the fixtures' README says it has one: it is wrong)"
        );
        move_style(&normalise(&crlf_lines(n, &vcarve(n))).0).unwrap_or_else(|e| panic!("{n}: {e}"));
    }
}

/// `f` panics (the comparison or a rule fails), with a message that contains `want`.
fn fails_with(want: &str, f: impl FnOnce() + std::panic::UnwindSafe) {
    let e = std::panic::catch_unwind(f).expect_err("it should fail");
    let msg = e
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    assert!(msg.contains(want), "{want:?} not in: {msg}");
}

#[test]
fn the_comparison_fails_on_any_other_difference_and_prints_both() {
    let text = output(&project(Some(true))).program_text();
    let m6 = |t: &str| t.find("M06T10").unwrap();
    // no M5 before the second tool's M06 with the property on
    let t = text.replacen("M5\r\nM06T10", "M06T10", 1);
    fails_with("tool change 2: M5 before M06 missing", move || {
        compare(&t, "flower.nc", true)
    });
    // the spindle started twice, a wrong offset, a missing park lift, a header line changed
    let t = text.replacen("S18000M03\r\n", "S18000M03\r\nM3S18000\r\n", 1);
    fails_with("tool change 2:", move || compare(&t, "flower.nc", true));
    let t = format!(
        "{}{}",
        &text[..m6(&text)],
        text[m6(&text)..].replacen("G43H10", "G43H11", 1)
    );
    fails_with("G43H11", move || compare(&t, "logo.nc", true));
    let t = text.replacen("G0Z29.520\r\nG0X0.000Y0.000", "G0X0.000Y0.000", 1);
    fails_with("footer", move || compare(&t, "flower.nc", true));
    let t = text.replacen("G17 G80 G49 G0 G40 G90", "G17 G80 G49 G0 G90", 1);
    fails_with(
        "--- PutiaCNC (normalised) | flower.nc (normalised)",
        move || compare(&t, "flower.nc", true),
    );
    // with the property off the M5 must not be there
    fails_with("not wanted", move || compare(&text, "flower.nc", false));
}

#[test]
fn the_style_rules_catch_what_they_should() {
    let l = |s: &str| s.lines().map(String::from).collect::<Vec<_>>();
    assert_eq!(move_style(&l("G0X1.000Y2.000\nG0Z5.000\nG1Z-1.000F250.0\nX2.000F800.0\nY3.000\nG2X3.000Y4.000I1.000J0.000\nG1X4.000\nG0Z5.000")), Ok(8));
    for (bad, why) in [
        ("G0X1.000\nY2.000", "without G after G0"),
        ("G1X1.000\nG1X2.000", "G1 while G1"),
        ("G0Y1.000X2.000", "order"),
        ("G0X1.00", "3 decimals"),
        ("G1X1.000F800", "1 decimals"),
        ("G0X1.000F800.0", "feed on a rapid"),
        ("G2X1.000Y1.000", "I and J"),
        ("G1X1.000I1.000J0.000", "I and J"),
        ("G1X1.000S100", "another letter"),
        ("G1Z1.000Z2.000", "a letter twice"),
    ] {
        let e = move_style(&l(bad)).unwrap_err();
        assert!(e.contains(why), "{bad}: {e}");
    }
}

// ---------- the safety fixes, on the real package ----------

/// The program text as lines (the file without its CR LF).
fn text_lines(o: &Output) -> Vec<String> {
    crlf_lines("PutiaCNC", &o.program_text())
}
fn has(l: &str, c: char) -> bool {
    words(l).iter().any(|x| x.0 == c)
}
fn m6_at(t: &[String]) -> Vec<usize> {
    (0..t.len()).filter(|&i| t[i].starts_with("M06T")).collect()
}

#[test]
fn the_program_is_safe_at_every_tool_change() {
    for stop in [true, false] {
        let o = output(&project(Some(stop)));
        let t = text_lines(&o);
        let m6 = m6_at(&t);
        assert_eq!(m6.len(), 2);
        // (a) no work Z before the first G43 (the header lifts with G53 G0 Z0), and the program has no lift before its first tool change
        let g43 = t.iter().position(|l| l.starts_with("G43")).unwrap();
        assert!(
            t[..g43]
                .iter()
                .all(|l| !has(l, 'Z') || l.starts_with("G53")),
            "{:?}",
            &t[..g43]
        );
        let first_tool = o
            .program
            .events
            .iter()
            .position(|e| matches!(e, Event::ToolChange { .. }))
            .unwrap();
        assert!(
            !o.program.events[..first_tool]
                .iter()
                .any(|e| matches!(e, Event::Rapid { .. } | Event::Feed { .. })),
            "no move before the first tool"
        );
        for (k, &m) in m6.iter().enumerate() {
            // (b) the first move after M06, G43 and the spindle start: X and Y both, no Z; then Z alone
            let first = (m + 1..t.len())
                .find(|&i| has(&t[i], 'X') || has(&t[i], 'Y') || has(&t[i], 'Z'))
                .unwrap();
            assert!(
                has(&t[first], 'X')
                    && has(&t[first], 'Y')
                    && !has(&t[first], 'Z')
                    && t[first].starts_with("G0"),
                "after {}: {}",
                t[m],
                t[first]
            );
            assert!(
                t[first + 1].starts_with("G0Z")
                    && !has(&t[first + 1], 'X')
                    && !has(&t[first + 1], 'Y'),
                "after {}: {}",
                t[m],
                t[first + 1]
            );
            // (c) one M5 right before each M06 but the first, with the property on; none with it off
            let before = t[..m]
                .iter()
                .rev()
                .take_while(|l| !has(l, 'X') && !has(l, 'Y') && !has(l, 'Z'))
                .filter(|l| *l == "M5")
                .count();
            assert_eq!(
                before,
                usize::from(stop && k > 0),
                "{stop}: M5 before {}",
                t[m]
            );
            // (d) one spindle start per tool
            assert_eq!(
                t[m..first].iter().filter(|l| l.ends_with("M03")).count(),
                1,
                "{:?}",
                &t[m..first]
            );
            // the lift to the park height before every change but the first (VCarve's home Z)
            if k > 0 {
                assert_eq!(t[m - 1 - usize::from(stop)], "G0Z29.520");
            }
        }
        assert_eq!(t.iter().filter(|l| l.ends_with("M03")).count(), 2);
        // (e) the park: up to park_z, then across
        assert_eq!(
            &t[t.len() - 4..],
            ["M5", "G0Z29.520", "G0X0.000Y0.000", "M30"]
        );
        match o.program.events.last() {
            Some(Event::ProgramEnd { park: Some(p) }) => {
                assert_eq!((p.x(), p.y(), p.z()), (Some(0.0), Some(0.0), Some(29.52)))
            }
            e => panic!("{e:?}"),
        }
        // the export's notes: only the arcs
        assert_eq!(o.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["2 arcs written as G2/G3: shorter file; run an air cut first if this machine has not done arcs before."]);
    }
}

#[test]
fn the_phase_4a_program_is_refused_by_the_new_checks() {
    // the earlier program for rack_two_tools with the spec's manifest (tests/fixtures/tx35-phase4a), read as the export reads it
    let dir = root().join("tests/fixtures/tx35-phase4a");
    let lines = crlf_lines(
        "tx35-phase4a",
        &std::fs::read_to_string(dir.join("rack_two_tools.nc")).unwrap(),
    );
    let post = Package::load(
        "post.toml",
        &std::fs::read_to_string(dir.join("post.toml")).unwrap(),
    )
    .unwrap();
    let mut c = AtcCheck::new(AtcExpect {
        stop_before_change: Some(true),
        length_offset: true,
        tools: vec![(11, 11), (10, 10)],
    });
    read(&lines, &post.read_back(Units::Metric), &mut |f| c.fact(f));
    let f = c.failures().to_vec();
    let want = [
        // (a) the first lift is a work Z before any G43
        "G-code line 6 (G0Z5.000): a Z move in work coordinates before the first tool change and its G43",
        // (c) an M5 before the first M06, when the spindle never ran; two M5 before the second
        "G-code line 8 (M06T11): the M5 on line 7 stops a spindle that is not running",
        // (d) the template's S12000M03 and the program's M3 S12000
        "G-code line 11 (M3 S12000): the spindle is started again at the same speed (started on line 10",
        // (b) X, Y and Z together right after the change
        "G-code line 12 (G0X78.413Y21.588Z5.000): Z moves together with X or Y after the M6 on line 8",
        "G-code line 254 (M06T10): the M5 on line 253 stops a spindle that is not running",
        "G-code line 257 (M3 S10000): the spindle is started again at the same speed (started on line 256",
        "G-code line 258 (G0X120.295Y25.003Z5.000): Z moves together with X or Y after the M6 on line 254",
    ];
    assert_eq!(f.len(), want.len(), "{f:#?}");
    for (got, want) in f.iter().zip(want) {
        assert!(got.starts_with(want), "{got}\n  wanted: {want}");
    }
    // (e) its end has no park height: the cross-check refuses such an end (crosscheck::tests::a_park_with_a_height_goes_up_first_then_across)
    assert_eq!(&lines[lines.len() - 3..], ["M5", "G0X0.000Y0.000", "M30"]);
}

#[test]
fn a_pause_before_the_tool_change_stops_the_spindle_once() {
    // an operator pause after the pocket: lift, M5, M0; then the change writes no second M5 (the spindle is off already)
    for stop in [true, false] {
        let mut d = project(Some(stop));
        d.ops[0].p.pause = Some(String::new());
        let t = text_lines(&output(&d));
        let m = m6_at(&t)[1];
        assert_eq!(
            &t[m - 4..m],
            ["G0Z14.280", "M5", "M0", "G0Z29.520"],
            "{stop}"
        );
    }
}

#[test]
fn the_next_tool_can_be_preselected() {
    let mut d = project(None);
    set_prop(
        d.machine.as_mut().unwrap(),
        "preselect_next_tool",
        PropValue::Bool(true),
    );
    let t = text_lines(&output(&d));
    let m = m6_at(&t);
    assert_eq!(&t[m[0]..m[0] + 3], ["M06T11", "T10", "G43H11"]);
    assert_eq!(
        &t[m[1]..m[1] + 2],
        ["M06T10", "G43H10"],
        "the last tool has no next one"
    );
}

#[test]
fn the_park_is_never_below_the_safe_height() {
    let mut d = project(None);
    d.job.safe = 40.0;
    let o = output(&d);
    let t = text_lines(&o);
    assert_eq!(
        &t[t.len() - 4..],
        ["G0Z40.000", "M5", "G0X0.000Y0.000", "M30"],
        "parks at the last lift"
    );
    assert!(
        o.notes.iter().any(|n| n
            .contains("park height (park_z = 29.52 mm) is below the last lift")
            && n.contains("40 mm")),
        "{:?}",
        o.notes
    );
    // and no lift down before a tool change
    let m = m6_at(&t)[1];
    assert_eq!(&t[m - 2..m], ["G0Z40.000", "M5"]);
}

#[test]
fn an_air_cut_first_operation_goes_straight_to_its_start_after_the_first_tool() {
    // the air cut runs higher than the job's safe Z: after the first M06 the tool still goes across to the start first, then down to
    // the air-cut height on Z alone (no detour over X0 Y0)
    let mut d = project(None);
    d.ops[0].p.air = true;
    let t = text_lines(&output(&d));
    let m = m6_at(&t)[0];
    assert_eq!(
        &t[m..m + 5],
        [
            "M06T11",
            "G43H11",
            "S14000M03",
            "G0X23.000Y23.000",
            "G0Z24.280"
        ],
        "{:?}",
        &t[..16]
    );
}

#[test]
fn split_files_are_each_safe_on_their_own() {
    // each file of a split program starts with its own first tool (and passes the export's checks, which run on every file)
    for how in [
        patiocnc_core::split::Split::PerTool,
        patiocnc_core::split::Split::PerOperation,
    ] {
        let files = patiocnc_core::split::generate_files(&project(None), Units::Metric, how)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(files.len(), 2);
        for (k, f) in files.iter().enumerate() {
            let t = text_lines(&f.out);
            let m = m6_at(&t);
            assert_eq!(m.len(), 1, "file {}", k + 1);
            assert!(
                t[..m[0]]
                    .iter()
                    .all(|l| !has(l, 'Z') || l.starts_with("G53")),
                "file {}: no work Z before the tool",
                k + 1
            );
            assert_eq!(&t[t.len() - 3..], ["G0Z29.520", "G0X0.000Y0.000", "M30"]);
        }
    }
}

#[test]
fn the_summary_names_both_tools_their_slots_and_speeds() {
    let d = project(None);
    let rows = patiocnc_core::summary::describe(&d, &output(&d), Units::Metric, false);
    let get = |l: &str| {
        rows.iter()
            .find(|r| r.label == l)
            .map(|r| r.text.clone())
            .unwrap_or_else(|| panic!("no {l} in {rows:#?}"))
    };
    assert_eq!(
        get("Zero"),
        "XY0 = lower-left corner of stock, Z0 = top surface, in G54"
    );
    assert_eq!(
        get("Start"),
        "Starts the spindle at 14000 rpm, then moves to X23.000 Y23.000."
    );
    assert_eq!(get("Tools"), "T11 6 mm flat end mill at 14000 rpm, then T10 3 mm flat end mill at 18000 rpm. 1 tool change (M6).");
    assert!(get("Tool rack").contains("T11/H11, T10/H10"));
    assert_eq!(
        get("Cutting"),
        "Down to Z -3 mm. 2132 mm of cutting, about 1 min 0 s in all."
    );
    assert_eq!(
        get("End"),
        "Lifts to Z 29.52 mm, stops the spindle, goes to X0.000 Y0.000."
    );
    assert!(
        !rows.iter().any(|r| r.label == "Before you start"),
        "the header lifts in machine coordinates: {rows:#?}"
    );
    // a pause the post writes as a bare M0
    let mut d = project(None);
    d.ops[0].p.pause = Some("Check the clamps".into());
    let rows = patiocnc_core::summary::describe(&d, &output(&d), Units::Metric, false);
    assert!(
        rows.iter().any(|r| r.label == "Pauses"
            && r.text.contains("stops 1 time")
            && r.text.contains("an M0 with no message")),
        "{rows:#?}"
    );
}

// ---------- as a person runs it ----------

fn run(args: &[&str]) -> std::process::Output {
    let cfg = std::env::temp_dir().join(format!("patio-tx35-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&cfg).unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .args(args)
        .current_dir(root())
        .env("PATIOCNC_CONFIG_DIR", &cfg)
        .output()
        .unwrap()
}

#[test]
fn patio_gcode_writes_the_tx35_file_with_crlf_on_every_line() {
    let out = std::env::temp_dir().join(format!("patio-tx35-{}", std::process::id()));
    let r = run(&[
        PROJECT,
        "--machine",
        "examples/machines/tx35",
        "-o",
        out.to_str().unwrap(),
    ]);
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(r.status.success(), "{err}");
    let notes: Vec<&str> = err.lines().filter(|l| l.starts_with("note:")).collect();
    assert_eq!(notes, ["note: 2 arcs written as G2/G3: shorter file; run an air cut first if this machine has not done arcs before."], "{err}");
    let bytes = std::fs::read(out.with_extension("nc")).unwrap();
    let _ = std::fs::remove_file(out.with_extension("nc"));
    assert!(bytes.ends_with(b"\r\n"));
    let lf = bytes.iter().filter(|&&b| b == b'\n').count();
    let crlf = bytes.windows(2).filter(|w| w == b"\r\n").count();
    assert_eq!(
        (lf, crlf, bytes.iter().filter(|&&b| b == b'\r').count()),
        (306, 306, 306),
        "CR LF after every line, no bare CR or LF"
    );
    // the same file as the golden (stop on: the package's default)
    assert_eq!(
        bytes,
        std::fs::read(root().join("tests/golden/tx35/tx35-stop-on.nc")).unwrap()
    );
}

#[test]
fn check_post_lints_the_tx35_package() {
    let r = run(&["--check-post", "examples/machines/tx35"]);
    let (out, err) = (
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr),
    );
    assert!(r.status.success(), "{err}");
    assert!(
        err.contains("TX-35 ATC: arcs Xy")
            && err.contains("property park_z = 29.52")
            && err.contains("stop_spindle_before_tool_change = true, the machine's: true"),
        "{err}"
    );
    let t: Vec<&str> = out.lines().collect();
    assert_eq!(
        &t[..10],
        [
            "G0 G28 G91 F5000",
            "G54",
            "G17 G80 G49 G0 G40 G90",
            "G53 G0 Z0",
            "G21",
            "M06T1",
            "G43H1",
            "S18000M03",
            "G0X10.000Y-2.500",
            "G0Z5.000"
        ]
    );
    assert_eq!(t.last(), Some(&"M30"));
}

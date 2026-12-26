//! "What will this do?": a few plain lines about a generated program, read from the G-code itself and the project, for the person
//! standing at the machine: where the zero is, what the first moves do, which tools it asks for, how deep and how long, how it ends.
//!
//! The text is read word by word, with or without spaces between the words (`G0 X10 Y-2.5` as the built-ins write it, `G0X78.413Y21.588`,
//! `M06T10`, `S18000M03` and `M3S14000` as a tool-changer post such as the TX-35 writes it), lines that continue the last motion
//! without a G (`X23.000`), comments and the message of a stop left out.
use crate::i18n::{tr, tr_f, tr_n};
use crate::model::ProjectData;
use crate::modes::XyZero;
use crate::opkind::OpKind;
use crate::toolpath::Output;
use crate::Units;

pub use patio_verify::summary::{
    duration, inspect_text, inspect_text_until, stock_comment_at, stop_message, strip_number,
    RackedTool, SpindleStart, TextSummary,
};

/// One line of the summary. `warn` marks something to do or look at before starting.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub text: String,
    pub warn: bool,
}

fn row(label: &'static str, text: impl Into<String>, warn: bool) -> Row {
    Row {
        label,
        text: text.into(),
        warn,
    }
}

/// Whether the operation writes anything: it has shapes, or it is a relief. An operation with no shapes is skipped by the generator (as it is
/// in a file of a split program, where the other operations keep their place in the list but have no shapes), so the summary leaves it out.
fn runs(data: &ProjectData, o: &crate::model::Operation) -> bool {
    if matches!(o.p.kind, OpKind::Relief | OpKind::Photo) {
        data.relief.is_some()
    } else {
        data.loops.iter().any(|l| l.uses_operation(o.id))
    }
}

/// The zero in the program's stock comment ([`crate::toolpath::zero_text`]), which is always in English, in the language shown.
/// `None` for the words of a post of its own.
fn zero_told(comment: &str) -> Option<String> {
    let (xy, z) = comment
        .strip_prefix("XY0 = ")?
        .split_once(" of stock, Z0 = ")?;
    let corner = XyZero::ALL.into_iter().find(|c| c.words() == xy)?;
    let z = match z {
        "top surface" => tr("top surface").to_string(),
        "stock bottom" => tr("stock bottom").to_string(),
        _ => {
            let height = z.strip_prefix("stock bottom + ")?;
            tr_f("stock bottom + {height}", &[("height", &height)])
        }
    };
    Some(tr_f(
        "XY0 = {corner} of stock, Z0 = {z}",
        &[("corner", &crate::setupsheet::zero_name(corner)), ("z", &z)],
    ))
}

pub fn describe(data: &ProjectData, out: &Output, units: Units, piece: bool) -> Vec<Row> {
    describe_until(data, out, [units; 2], piece, &|| false).unwrap_or_default()
}

/// [`describe`] that gives up when `stop` says so (the generator's cancellation): `None` then. It reads the whole program, so it
/// asks `stop` every few thousand lines. `gap`: the units of the room under an air cut.
fn describe_until(
    data: &ProjectData,
    out: &Output,
    [units, gap]: [Units; 2],
    piece: bool,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Row>> {
    let un = units.name();
    let wcs = data.wcs_name();
    let ts = inspect_text_until(&out.lines, &out.program, wcs, stop)?;
    let mut rows = Vec::new();

    // zero: the header comment says it, for the main piece and for a plug piece alike; a post that writes no comments: the project
    let zero = ts.zero_comment.or_else(|| {
        (out.comments == crate::post::CommentStyle::None && !piece)
            .then(|| crate::toolpath::zero_text(&data.stock, units))
    });
    if let Some(z) = zero.map(|z| zero_told(&z).unwrap_or(z)) {
        // "in G54" only when the program selects it: a post without coordinate systems (Marlin, zero set with G92) writes none
        rows.push(row(
            tr("Zero"),
            if ts.selects_wcs {
                tr_f("{zero}, in {wcs}", &[("zero", &z), ("wcs", &wcs)])
            } else {
                z
            },
            false,
        ));
    }

    // the first sideways move with no lift before it: the tool goes wherever it stands
    if ts.first_xy.is_some() && !ts.lifted_before_first_xy {
        rows.push(row(tr("Before you start"), tr("Raise the tool clear of the stock and clamps. The program does not lift first: its first move travels sideways at the height the tool is at."), true));
    }

    // start: spindle (M3 S12000, M3S14000, S18000M03), dwell, first move
    if let Some(start) = &ts.spindle_start {
        let mut t = match &start.rpm {
            Some(r) => tr_f("Starts the spindle at {rpm} rpm", &[("rpm", r)]),
            None => tr("Starts the spindle").to_string(),
        };
        if let Some(w) = start.wait_p {
            t += &tr_f(" and waits {s} s", &[("s", &w)]);
        }
        if let Some(xy) = &ts.first_xy {
            t += &tr_f(", then moves to {xy}", &[("xy", xy)]);
        }
        rows.push(row(tr("Start"), t + ".", false));
    }

    // Marlin without spindle control: the operator runs it
    if ts.spindle_by_hand {
        rows.push(row(tr("Spindle"), tr("Not run by the program: it stops (M0) to ask you to start it at the speed shown, and again before a tool change and at the end to stop it. There is no work coordinate system: jog to the zero of the job and set it with G92 X0 Y0 Z0 first.").to_string(), true));
    }

    // a pen plotter: nothing spins
    let plotter = ts.plotter;
    if plotter {
        rows.push(row(tr("Spindle"), tr("Stays off: the pen draws. Put the paper under it, with its surface as the stock top, and make sure the pen is held so that it can lift and lower by Z alone.").to_string(), false));
    }

    // Use this file's actual changes, including split files, secondary cutters and rack assignments.
    let mut names: Vec<_> = out
        .program
        .tools_used()
        .into_iter()
        .map(|used| format!("T{} {}", used.tool.number, used.tool.name))
        .collect();
    let stops = &ts.stop_tool_changes;
    let changes = stops.len().max(ts.m6_changes);
    let racked = &ts.racked;
    if !racked.is_empty() {
        names = vec![racked
            .iter()
            .map(|rt| {
                let mut x = format!("T{}", rt.number);
                if !rt.name.is_empty() {
                    x += &format!(" {}", rt.name);
                }
                if let Some(s) = &rt.rpm {
                    x += &tr_f(" at {rpm} rpm", &[("rpm", s)]);
                }
                if let Some(h) = rt.offset.filter(|&h| h != rt.number) {
                    x += &format!(" (H{h})");
                }
                x
            })
            .collect::<Vec<_>>()
            .join(tr(", then "))];
    }
    let mut t = if names.is_empty() {
        String::new()
    } else {
        names.join(", ")
    };
    if changes == 0 {
        if !t.is_empty() {
            t += tr(". No tool change.");
        }
    } else if !stops.is_empty() {
        if !t.is_empty() {
            t += ". ";
        }
        t += &crate::i18n::tr_nf(
            changes as u64,
            "The program pauses {n} time for you to change the tool (to {tools}).",
            "The program pauses {n} times for you to change the tool (to {tools}).",
            &[("tools", &stops.join(tr(", then ")))],
        );
    } else {
        if !t.is_empty() {
            t += ". ";
        }
        t += &tr_n(
            changes as u64,
            "{n} tool change (M6).",
            "{n} tool changes (M6).",
        );
    }
    if !t.is_empty() {
        rows.push(row(tr("Tools"), t, false));
    }
    if !stops.is_empty() {
        rows.push(row(tr("At a tool change"), tr("Touch off Z0 again with the new tool before you resume: the controller does not know how long each tool is."), true));
    }
    if !racked.is_empty() {
        let slots = racked
            .iter()
            .map(|rt| match rt.offset {
                Some(h) => format!("T{}/H{h}", rt.number),
                None => format!("T{}", rt.number),
            })
            .collect::<Vec<_>>()
            .join(", ");
        rows.push(row(tr("Tool rack"), tr_f("The machine changes the tools itself and applies each tool's length offset (G43 H). Before you start, check that every tool is in its slot and its length is measured into its offset ({slots}): every depth after a tool change depends on it.", &[("slots", &slots)]), true));
    }

    // pauses the operator asked for (a tool change has its own row); a post that writes no comments writes a bare M0
    let pauses: Vec<String> = ts
        .pauses
        .iter()
        .map(|p| match p {
            Some(m) => format!("\u{201c}{m}\u{201d}"),
            None => tr("an M0 with no message").to_string(),
        })
        .collect();
    if !pauses.is_empty() {
        let n = pauses.len() as u64;
        let text = if plotter {
            crate::i18n::tr_nf(
                n,
                "The program stops {n} time: {what}. Resume it when you are ready.",
                "The program stops {n} times: {what}. Resume it when you are ready.",
                &[("what", &pauses.join(", "))],
            )
        } else {
            crate::i18n::tr_nf(n, "The program stops {n} time with the spindle off: {what}. Resume it when you are ready; the spindle starts again by itself.", "The program stops {n} times with the spindle off: {what}. Resume it when you are ready; the spindle starts again by itself.", &[("what", &pauses.join(", "))])
        };
        rows.push(row(tr("Pauses"), text, false));
    }

    // how deep, how much, how long
    let k = units.factor();
    let mut t = String::new();
    if let Some(deepest) = ts.deepest_cut_z {
        let z: [(&str, &dyn std::fmt::Display); 2] =
            [("z", &crate::toolpath::num(deepest)), ("un", &un)];
        t += &if plotter {
            tr_f("Pen down at Z {z} {un}. ", &z)
        } else {
            tr_f("Down to Z {z} {un}. ", &z)
        };
    }
    let len = crate::toolpath::num(crate::toolpath::to_fixed(
        out.cut_len_mm / k,
        if k == 1.0 { 0 } else { 1 },
    ));
    let all: [(&str, &dyn std::fmt::Display); 3] = [
        ("len", &len),
        ("un", &un),
        ("time", &duration(out.time_min)),
    ];
    t += &if plotter {
        tr_f("{len} {un} of drawing, about {time} in all.", &all)
    } else {
        tr_f("{len} {un} of cutting, about {time} in all.", &all)
    };
    rows.push(row(
        if plotter {
            tr("Drawing")
        } else {
            tr("Cutting")
        },
        t,
        false,
    ));

    // the end: the last lift, the spindle stop and the park among the last six lines
    let mut t = Vec::new();
    if let Some(z) = ts.end_lift_z {
        t.push(tr_f(
            "lifts to Z {z} {un}",
            &[("z", &crate::toolpath::num(z)), ("un", &un)],
        ));
    }
    if ts.end_spindle_stop {
        t.push(tr("stops the spindle").into());
    }
    if let Some(xy) = &ts.end_park_xy {
        t.push(tr_f("goes to {xy}", &[("xy", xy)]));
    }
    if !t.is_empty() {
        let mut s = t.join(", ");
        if let Some(c) = s.chars().next() {
            s = c.to_uppercase().collect::<String>() + &s[c.len_utf8()..];
        }
        rows.push(row(tr("End"), s + ".", false));
    }

    // air cut: nothing is cut
    if !piece {
        let air: Vec<String> = data
            .ops
            .iter()
            .enumerate()
            .filter(|(_, o)| runs(data, o) && o.p.air)
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        if !air.is_empty() {
            // rounded down: it is the least there is
            let room = (crate::opsettings::AIR_GAP / gap.factor() * 100.0).floor() / 100.0;
            rows.push(row(
                tr("Air cut"),
                crate::i18n::tr_nf(
                    air.len() as u64,
                    "Operation {ops} runs lifted off the stock: its lowest move stays at least {gap} {un} above it, so nothing is cut.",
                    "Operations {ops} run lifted off the stock: their lowest moves stay at least {gap} {un} above it, so nothing is cut.",
                    &[("ops", &air.join(", ")), ("gap", &crate::toolpath::num(room)), ("un", &gap.name())],
                ),
                true,
            ));
        }
    }

    // Visibility is carried onto the copies and placed instances that actually cut.
    if !piece
        && (data.layers.iter().any(|l| l.hidden)
            || (data.instances.iter())
                .chain(data.parts.iter().flat_map(|p| &p.children))
                .any(|i| i.hide)
            || data
                .loops
                .iter()
                .chain(data.parts.iter().flat_map(|p| &p.loops))
                .any(|l| l.hide))
    {
        let data = crate::expand::cutting(data);
        if data.layers.iter().any(|l| l.hidden) {
            let ops: Vec<String> =
                data.ops
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| {
                        o.p.kind != OpKind::Relief
                            && data.loops.iter().any(|l| {
                                l.uses_operation(o.id) && data.layer_hidden(data.layer_of(l))
                            })
                    })
                    .map(|(i, _)| (i + 1).to_string())
                    .collect();
            if !ops.is_empty() {
                rows.push(row(tr("Hidden layers"), crate::i18n::tr_nf(ops.len() as u64, "Operation {ops} cuts shapes on a hidden layer: hiding a layer only hides it from the drawing.", "Operations {ops} cut shapes on a hidden layer: hiding a layer only hides it from the drawing.", &[("ops", &ops.join(", "))]), true));
            }
        }
        if data.loops.iter().any(|l| l.hide) {
            let ops: Vec<String> = data
                .ops
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.p.kind != OpKind::Relief
                        && data.loops.iter().any(|l| {
                            l.uses_operation(o.id) && l.hide && !data.layer_hidden(data.layer_of(l))
                        })
                })
                .map(|(i, _)| (i + 1).to_string())
                .collect();
            if !ops.is_empty() {
                rows.push(row(tr("Hidden objects"), crate::i18n::tr_nf(ops.len() as u64, "Operation {ops} cuts hidden objects: hiding an object only hides it from the drawing.", "Operations {ops} cut hidden objects: hiding an object only hides it from the drawing.", &[("ops", &ops.join(", "))]), true));
            }
        }
    }

    Some(rows)
}

/// Writes the summary at the top of the program as comments, so whoever opens the file at the machine reads what it will do. The rows
/// are the ones of the "What this will do" box, in plain ASCII without brackets and wrapped to short lines. A warning's label is in
/// capitals: a mark such as `(!)` is not safe there, as GRBL ends a comment at the first `)` and holds the feed at a `!` even in a
/// comment. Nothing else in the program changes (the comments are ignored by every sender and by the 3D replay).
pub fn add_header(out: &mut Output, data: &ProjectData, units: Units, piece: bool) {
    add_header_until(out, data, units, piece, &|| false);
}

/// [`add_header`] that gives up when `stop` says so (the generator's cancellation), leaving `out` as it was: false then.
pub(crate) fn add_header_until(
    out: &mut Output,
    data: &ProjectData,
    units: Units,
    piece: bool,
    stop: &dyn Fn() -> bool,
) -> bool {
    if out.comments == crate::post::CommentStyle::None {
        return true;
    }
    // always in English: the file may be read at a machine set to any language, and a G-code comment is plain ASCII
    // (its line about an air cut gives the room under it in millimetres in every program, as it always has)
    let units = [units, Units::Metric];
    let Some(rows) = crate::i18n::english(|| describe_until(data, out, units, piece, stop)) else {
        return false;
    };
    let mut head = vec!["(Summary, written by PatioCNC)".to_string()];
    for r in &rows {
        let text: String = crate::toolpath::tool_label(
            &r.text
                .replace(['\u{201c}', '\u{201d}'], "'")
                .replace('\u{2019}', "'"),
        );
        let mut first = true;
        let mut line = String::new();
        let mut flush = |line: &mut String, first: &mut bool| {
            let lab = if *first {
                format!(
                    "{}:",
                    if r.warn {
                        r.label.to_ascii_uppercase()
                    } else {
                        r.label.to_string()
                    }
                )
            } else {
                String::new()
            };
            head.push(format!("({lab:<24}{line})").replace("  )", " )"));
            line.clear();
            *first = false;
        };
        for w in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + w.len() > 70 {
                flush(&mut line, &mut first);
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(w);
        }
        if !line.is_empty() {
            flush(&mut line, &mut first);
        }
    }
    let head: Vec<String> = head
        .into_iter()
        .filter_map(|l| crate::post::text::machine_line(out.comments, &l))
        .collect();
    // the header has no event: the source map shifts by its length (`Output::insert_lines`); numbered lines are numbered again from N10
    let numbered = out.numbered;
    if numbered {
        for l in out.lines.iter_mut() {
            *l = strip_number(l).to_string();
        }
    }
    out.insert_lines(0, head);
    if numbered {
        out.lines = crate::toolpath::number_lines(std::mem::take(&mut out.lines));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{generate, load_project};

    fn rows(name: &str, units: Units) -> Vec<Row> {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("tests/data/{name}.project.json"));
        let f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        let out = generate(&f.data, units).unwrap();
        describe(&f.data, &out, units, false)
    }
    fn get<'a>(r: &'a [Row], l: &str) -> Option<&'a Row> {
        r.iter().find(|x| x.label == l)
    }

    /// The header given up on (the generation cancelled) leaves the program as it was; never asked to stop, it is `add_header`'s.
    #[test]
    fn a_header_given_up_on_leaves_the_program_alone() {
        let d = load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let out = generate(&d, Units::Metric).unwrap();
        let mut whole = out.clone();
        add_header(&mut whole, &d, Units::Metric, false);
        let mut never = out.clone();
        let total = std::cell::Cell::new(0);
        assert!(add_header_until(
            &mut never,
            &d,
            Units::Metric,
            false,
            &|| {
                total.set(total.get() + 1);
                false
            }
        ));
        assert_eq!(never.lines, whole.lines);
        assert_eq!(never.source, whole.source);
        assert!(total.get() > 1, "the header never looks at the flag");
        // stopped at each look it makes: before the reading, and between the parts of the summary
        for after in 0..total.get() {
            let looks = std::cell::Cell::new(0);
            let mut part = out.clone();
            let stop = || {
                looks.set(looks.get() + 1);
                looks.get() > after
            };
            assert!(!add_header_until(
                &mut part,
                &d,
                Units::Metric,
                false,
                &stop
            ));
            assert_eq!(part.lines, out.lines, "stopped after {after} looks");
            assert_eq!(part.source, out.source);
        }
    }

    #[test]
    fn layer_assignments_warn_about_hidden_shapes_layers_and_part_instances() {
        let mut d = load_project(include_str!("../tests/data/outside_holes.project.json"))
            .unwrap()
            .data;
        crate::ids::normalize(&mut d);
        let layer = d.add_layer("Cut");
        for l in &mut d.loops {
            l.lay = Some(layer);
            l.ops.clear();
        }
        d.ops[0].p.layers = vec![layer];
        d.loops[0].hide = true;
        let check = |d: &ProjectData, warning| {
            let out = generate(d, Units::Metric).unwrap();
            assert!(get(&describe(d, &out, Units::Metric, false), warning).is_some());
        };
        check(&d, "Hidden objects");
        d.layer_mut(layer).unwrap().hidden = true;
        check(&d, "Hidden layers");
        d.layer_mut(layer).unwrap().hidden = false;
        d.loops[0].hide = false;
        let sel = d.loops.iter().map(|l| l.id).collect();
        crate::parts::make_part(&mut d, &sel, "Bracket").unwrap();
        d.instances[0].hide = true;
        check(&d, "Hidden objects");
        let out = crate::pieces::generate_parts(&d, Units::Metric).unwrap();
        assert!(out[0]
            .out
            .lines
            .iter()
            .any(|line| line.contains("cuts hidden objects")));
    }

    #[test]
    fn a_single_tool_job_is_summarised() {
        let r = rows("outside_holes", Units::Metric);
        assert!(get(&r, "Zero")
            .unwrap()
            .text
            .contains("lower-left corner of stock"));
        assert!(
            get(&r, "Zero").unwrap().text.ends_with(", in G54"),
            "{}",
            get(&r, "Zero").unwrap().text
        );
        assert!(
            get(&r, "Start").unwrap().text.contains("rpm")
                && get(&r, "Start").unwrap().text.contains("waits 2 s")
        );
        assert!(get(&r, "Tools").unwrap().text.contains("No tool change"));
        let c = &get(&r, "Cutting").unwrap().text;
        assert!(
            c.contains("Down to Z -") && c.contains("mm of cutting") && c.contains("in all"),
            "{c}"
        );
        assert!(get(&r, "End").unwrap().text.contains("stops the spindle"));
        // the program lifts to safe Z before its first sideways move, so there is nothing to warn about
        assert!(get(&r, "Before you start").is_none());
        assert!(get(&r, "Air cut").is_none());
    }

    #[test]
    fn a_program_without_a_lift_is_warned_about() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        let mut out = generate(&f.data, Units::Metric).unwrap();
        let at = out
            .lines
            .iter()
            .position(|x| x.starts_with("G0 Z"))
            .unwrap();
        out.lines.remove(at);
        let r = describe(&f.data, &out, Units::Metric, false);
        assert!(get(&r, "Before you start").unwrap().warn);
    }

    /// Every zero a job can have is said word for word as the G-code has it, but through the words that are translated.
    #[test]
    fn every_zero_is_read_from_the_program() {
        let mut st = crate::shapes::blank_project().data.stock;
        st.zh = 2.5;
        for corner in XyZero::ALL {
            st.zr = corner.wire().into();
            for zm in ["top", "h", "bottom"] {
                st.zm = zm.into();
                for units in [Units::Metric, Units::Imperial] {
                    let text = crate::toolpath::zero_text(&st, units);
                    assert_eq!(zero_told(&text), Some(text.clone()), "{text}");
                }
            }
        }
        assert_eq!(zero_told("XY0 = the middle of the vice"), None);
    }

    #[test]
    fn a_tool_change_is_announced() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        // the second operation takes the last shape and a tool of another diameter
        let mut t2 = f
            .data
            .tools
            .iter()
            .find(|t| t.id == f.data.ops[0].p.tool)
            .unwrap()
            .clone();
        t2.id = "t2".into();
        t2.name = "6 mm flat end mill".into();
        t2.dia = 6.0;
        f.data.tools.push(t2);
        let other = "t2".to_string();
        let mut o2 = f.data.ops[0].clone();
        o2.id = crate::ids::OperationId::from_wire(99).unwrap();
        o2.p.tool = other;
        f.data.ops.push(o2);
        f.data
            .loops
            .last_mut()
            .unwrap()
            .set_operation(crate::ids::OperationId::from_wire(99));
        let mut out = generate(&f.data, Units::Metric).unwrap();
        let t = describe(&f.data, &out, Units::Metric, false)
            .into_iter()
            .find(|x| x.label == "Tools")
            .unwrap()
            .text;
        assert!(
            t.contains("T1 ") && t.contains("T2 6 mm flat end mill"),
            "{t}"
        );
        add_header(&mut out, &f.data, Units::Metric, false);
        assert!(out.gcode().contains("T2 6 mm flat end mill"));
        assert!(
            t.contains("pauses 1 time") && t.contains("change the tool"),
            "{t}"
        );
    }

    #[test]
    fn an_air_cut_is_flagged_and_inches_are_used() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        f.data.ops[0].p.air = true;
        let out = generate(&f.data, Units::Imperial).unwrap();
        let r = describe(&f.data, &out, Units::Imperial, false);
        let air = get(&r, "Air cut").unwrap();
        assert!(air.warn && air.text.contains("Operation 1 runs"));
        // never more than the 2 mm there are; the text of the program keeps its words
        let mut text = out.clone();
        add_header(&mut text, &f.data, Units::Imperial, false);
        let head = text.lines[..20].join("\n");
        assert!(head.contains(" 2 mm above it"), "{head}");
        assert!(air.text.contains("at least 0.07 in above"), "{}", air.text);
        assert!(get(&r, "Cutting").unwrap().text.contains(" in of cutting"));
    }

    /// The air lift is 10 mm or the depth + 2 mm: the summary must not promise 10 mm of clearance, only the 2 mm the lowest
    /// move keeps (a clamp between 2 and 10 mm high is still hit).
    #[test]
    fn the_air_cut_row_states_the_clearance_the_lowest_move_keeps() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/outside_holes.project.json");
        let mut f = load_project(&std::fs::read_to_string(p).unwrap()).unwrap();
        f.data.ops[0].p.air = true;
        f.data.ops[0].p.depth = 12.0;
        let out = generate(&f.data, Units::Metric).unwrap();
        let text = get(&describe(&f.data, &out, Units::Metric, false), "Air cut")
            .unwrap()
            .text
            .clone();
        assert!(!text.contains("10 mm"), "{text}");
        assert!(text.contains("at least 2 mm above"), "{text}");
    }
}

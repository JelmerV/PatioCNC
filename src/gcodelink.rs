//! The G-code tab and the 3D preview point at the same place: a line of the text and a step of the preview are linked through
//! the source map (`Output.source`), the index of the program's event that wrote each line. So the link is the same for every post,
//! whatever its text looks like (words with or without spaces, modal motion, comments or none, a tool change written as one line or as
//! `M06T11` and `G43H11`), and nothing here or in the window reads the dialect.
//!
//! The preview's steps are read from the text itself (`replay`, which shares nothing with the generator or the posts); a step knows the
//! line it comes from. An event is one place: every line it wrote is highlighted while one of its steps is the current one, and a click on
//! any of its lines takes the preview to just before the event's first step. Lines with no event (the summary header, the comments a
//! split file adds, the machine's own start and end code) stand for themselves.
use std::ops::Range;

/// The lines written by the same event as `line`: the run of neighbouring lines that have its event in the source map (an event writes
/// its lines together). A line with no event, or beyond the map, is a run of its own.
pub fn event_lines(source: &[Option<usize>], line: usize) -> Range<usize> {
    let Some(Some(e)) = source.get(line).copied() else {
        return line..line + 1;
    };
    let mut a = line;
    while a > 0 && source[a - 1] == Some(e) {
        a -= 1;
    }
    let mut b = line + 1;
    while b < source.len() && source[b] == Some(e) {
        b += 1;
    }
    a..b
}

/// The step the preview goes to for a click on `line`: the first step that comes from the first line of `line`'s event or a later line
/// (`step_lines`: the line of each step, in order). `step_lines.len()` when no step follows.
pub fn step_for_line(source: &[Option<usize>], step_lines: &[usize], line: usize) -> usize {
    let start = event_lines(source, line).start;
    step_lines.partition_point(|&l| l < start)
}

/// The lines to highlight while the step at `step` is the current one: every line of the event its line belongs to.
pub fn lines_for_step(
    source: &[Option<usize>],
    step_lines: &[usize],
    step: usize,
) -> Option<Range<usize>> {
    step_lines.get(step).map(|&l| event_lines(source, l))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProjectData, Units};
    use crate::toolpath::Output;
    use std::path::Path;

    fn project(rel: &str) -> ProjectData {
        crate::load_project(
            &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap(),
        )
        .unwrap()
        .data
    }

    /// The output's source map against the post's own: as many entries as lines, the lines that have an event are exactly the lines the
    /// post wrote for it (numbering aside), in order, and every line the summary, a split or a sheet's name added has none.
    fn check_map(out: &Output, data: &ProjectData, _units: Units) {
        assert_eq!(out.source.len(), out.lines.len(), "one entry per line");
        let post = crate::post::for_machine(&data.machine_or_default()).unwrap();
        let m = data.machine_or_default();
        let r = crate::post::Post::render(
            &*post,
            &out.program,
            &crate::post::PostCtx {
                machine: &m,
                props: &m.post_props,
                safe_z: data.job.safe,
            },
        )
        .unwrap();
        assert_eq!(r.lines.len(), r.source.len());
        let strip = |l: &str| -> String {
            if !out.numbered {
                return l.to_string();
            }
            let b = l.as_bytes();
            let d = b.iter().skip(1).take_while(|c| c.is_ascii_digit()).count();
            if b.first() == Some(&b'N') && d > 0 {
                l[d + 2..].to_string()
            } else {
                l.to_string()
            }
        };
        let mine: Vec<(String, Option<usize>)> = out
            .lines
            .iter()
            .zip(&out.source)
            .map(|(l, s)| (strip(l), *s))
            .collect();
        let theirs: Vec<(String, Option<usize>)> = r
            .lines
            .iter()
            .zip(&r.source)
            .map(|(l, s)| (strip(l), *s))
            .collect();
        // the post's lines are the output's, in order, with the same events; the output has only lines without an event besides them
        let mut j = 0;
        for (l, s) in &mine {
            // (a file of one of several sheets renames its stock comment in place: the same line of the same event, other words)
            let renamed = |post: &str| post.contains("Stock ") && l.contains("Sheet ");
            if j < theirs.len() && *s == theirs[j].1 && (*l == theirs[j].0 || renamed(&theirs[j].0))
            {
                j += 1;
                continue;
            }
            assert!(s.is_none(), "a line with an event the post did not write there: {l:?} {s:?} (next post line {:?})", theirs.get(j));
        }
        assert_eq!(j, theirs.len(), "every line of the post is in the output");
    }

    #[test]
    fn the_source_map_follows_the_lines_after_the_header_a_split_and_a_second_sheet() {
        // numbered (the summary numbers its header and the program again)
        let mut d = project("tests/data/two_ops_toolchange.project.json");
        d.machine.as_mut().unwrap().post_props.insert(
            crate::post::LINE_NUMBERS.into(),
            crate::post::PropValue::Bool(true),
        );
        for units in [Units::Metric, Units::Imperial] {
            let parts = crate::sheets::generate(&d, units).unwrap();
            let out = &parts[0].out;
            assert!(
                out.numbered && out.lines[0].starts_with("N10 (Summary"),
                "{:?}",
                &out.lines[..2]
            );
            assert!(out.source[0].is_none() && out.source.iter().any(|s| s.is_some()));
            check_map(out, &d, units);
        }
        // split per tool and per operation: the file comments at the top and the "After this file" line have no event
        let d = project("tests/data/hardware_m0_aircut.project.json");
        for mode in [
            crate::split::Split::PerTool,
            crate::split::Split::PerOperation,
        ] {
            let files = crate::split::generate_files(&d, Units::Metric, mode).unwrap();
            assert!(files.len() > 1);
            for f in &files {
                assert!(
                    f.out
                        .lines
                        .iter()
                        .zip(&f.out.source)
                        .any(|(l, s)| l.starts_with("(File ") && s.is_none()),
                    "{:?}",
                    &f.out.lines[..12]
                );
                check_map(&f.out, &d, Units::Metric);
            }
            assert!(
                files[0]
                    .out
                    .lines
                    .iter()
                    .zip(&files[0].out.source)
                    .any(|(l, s)| l.starts_with("(After this file") && s.is_none())
                    || mode == crate::split::Split::PerTool
            );
        }
        // a plug on a second sheet: both files rename the stock comment in place (no shift) and have their own header
        let mut f = crate::shapes::blank_project();
        let d = &mut f.data;
        d.loops.push(crate::shapes::new_rect(
            [30.0, 40.0],
            [50.0, 50.0],
            0.0,
            None,
        ));
        crate::ids::normalize(d);
        let sel: crate::selection::Selection = [d.loops[0].id].into_iter().collect();
        assert!(crate::shapes::add_operation(d, &sel, crate::opkind::OpKind::Inlay).is_none());
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        let board = crate::model::Stock {
            t: 8.0,
            mat: "darkwood".into(),
            ..crate::sheets::plug_stock(&d.stock)
        };
        crate::shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::New(board))
            .unwrap();
        let parts = crate::sheets::generate(d, Units::Metric).unwrap();
        assert_eq!(parts.len(), 2);
        for p in &parts {
            check_map(&p.out, d, Units::Metric);
        }
        assert!(parts[1]
            .out
            .lines
            .iter()
            .zip(&parts[1].out.source)
            .any(|(l, s)| l.contains("Sheet 2") && s.is_some()));
    }

    #[test]
    fn the_tx35_program_links_its_lines_and_steps_through_the_source_map() {
        let d = project("tests/data/tx35_two_tools.project.json");
        let parts = crate::sheets::generate(&d, Units::Metric).unwrap();
        let out = &parts[0].out;
        check_map(out, &d, Units::Metric);
        // no comments, no spaces, modal moves: the text the preview plays
        let rp = crate::replay::replay(&out.lines, &d);
        let steps: Vec<usize> = rp.info.iter().map(|i| i.line).collect();
        assert!(!steps.is_empty());
        let at = |t: &str| {
            out.lines
                .iter()
                .position(|l| l == t)
                .unwrap_or_else(|| panic!("no line {t}"))
        };
        // the tool change is one event of two lines: a click on either goes to the same place, before the spindle starts
        let (m6, g43) = (at("M06T11"), at("G43H11"));
        assert_eq!(event_lines(&out.source, g43), m6..g43 + 1);
        assert_eq!(
            step_for_line(&out.source, &steps, g43),
            step_for_line(&out.source, &steps, m6)
        );
        let s = step_for_line(&out.source, &steps, m6);
        assert_eq!(out.lines[steps[s]], "S14000M03");
        // a modal move without a G is its own event and its own step
        let modal = out
            .lines
            .iter()
            .position(|l| l.starts_with('X') || l.starts_with('Y'))
            .expect("a line without a motion code");
        let s = step_for_line(&out.source, &steps, modal);
        assert_eq!(steps[s], modal, "{}", out.lines[modal]);
        assert_eq!(
            lines_for_step(&out.source, &steps, s),
            Some(modal..modal + 1)
        );
        // every step's highlight holds its own line, and a click on any highlighted line comes back to the first step of that event
        for (i, &l) in steps.iter().enumerate() {
            let r = lines_for_step(&out.source, &steps, i).unwrap();
            assert!(r.contains(&l));
            let back = step_for_line(&out.source, &steps, l);
            assert!(
                back <= i && steps[back] >= r.start,
                "step {i} line {l}: back to {back}"
            );
        }
        // the header written by VCarve's on_open is one event: G0 G28 G91 ... G21
        let open = event_lines(&out.source, 0);
        assert_eq!(
            (
                out.lines[open.start].as_str(),
                out.lines[open.end - 1].as_str()
            ),
            ("G0 G28 G91 F5000", "G21")
        );
    }

    #[test]
    fn lines_without_an_event_stand_for_themselves() {
        let source = [None, None, Some(3), Some(3), Some(4), None, Some(5)];
        assert_eq!(event_lines(&source, 0), 0..1);
        assert_eq!(event_lines(&source, 3), 2..4);
        assert_eq!(event_lines(&source, 5), 5..6);
        assert_eq!(event_lines(&source, 99), 99..100);
        let steps = [2, 3, 4, 6];
        assert_eq!(step_for_line(&source, &steps, 0), 0);
        assert_eq!(
            step_for_line(&source, &steps, 3),
            0,
            "the event's first step"
        );
        assert_eq!(step_for_line(&source, &steps, 5), 3);
        assert_eq!(step_for_line(&source, &steps, 6), 3);
        assert_eq!(lines_for_step(&source, &steps, 1), Some(2..4));
        assert_eq!(lines_for_step(&source, &steps, 9), None);
    }
}

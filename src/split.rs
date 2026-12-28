//! One program in several files: one per tool, or one per operation.
//!
//! Each file is made by the ordinary generator on a copy of the project that keeps all the operations in the list (so operation
//! numbers in the messages and the moves stay the project's own) but only the shapes of the operations that go in that file: the
//! others have no shapes and are skipped. So every file is a complete program: summary, spindle start, safe heights, the end.
//! A pause after the last operation of a file is the end of that file: it is not written as `M0`, the file ends with a comment that
//! says it, and the next file says what to do before starting it (change the tool, touch off Z0). With several sheets
//! (see [`crate::sheets`]) each sheet's program is split by itself, as the program of a one-sheet project with what lies on it.
use crate::ids::OperationId;
use crate::opkind::OpKind;
use std::collections::BTreeSet;

use crate::model::{ProjectData, Units};
use crate::toolpath::{generate_cached, tool_label, Cache, Cancel, GenError, Output};

/// How a program is cut into files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Split {
    /// One file, as always.
    #[default]
    One,
    /// A new file at every tool change.
    PerTool,
    /// One file for each operation.
    PerOperation,
}

impl Split {
    pub fn id(self) -> &'static str {
        match self {
            Split::One => "one",
            Split::PerTool => "tool",
            Split::PerOperation => "operation",
        }
    }
    pub fn from_id(s: &str) -> Split {
        match s {
            "tool" => Split::PerTool,
            "operation" => Split::PerOperation,
            _ => Split::One,
        }
    }
}

/// One file of a split program.
#[derive(Debug, Clone)]
pub struct SplitFile {
    /// The sheet it is cut from, as a place in `sheets::all`.
    pub sheet: usize,
    /// Positions (0-based, in the project's list) of the operations in this file.
    pub ops: Vec<usize>,
    /// The end of the file name, after the project's name: "-2-pocket", "-1-6-mm-flat-end-mill".
    pub suffix: String,
    /// What the file does, in a few words ("Operation 2: pocket", "6 mm flat end mill").
    pub label: String,
    pub out: Output,
}

/// An operation that takes two tools in one go (an inlay clears with a flat mill and cuts with a V-bit, a relief roughs and finishes, a V-carve with a flat depth clears the floor with a flat mill):
/// it cannot be cut in two, so it stands as a file of its own whatever the split.
fn two_tools(o: &crate::model::Operation) -> bool {
    (o.p.tool2.is_some() && matches!(o.p.kind, OpKind::Inlay | OpKind::Plug | OpKind::Relief))
        || o.p.roles().flat_mill().is_some()
}

/// What a split makes of one sheet.
struct Sheet<'a> {
    job: crate::sheets::Job<'a>,
    /// The job as it is cut, without links to what may be on another sheet.
    main: ProjectData,
    /// The operations of each file.
    groups: Vec<Vec<usize>>,
    /// What the files of this sheet have before their own ending.
    suffix: String,
}

fn sheets(data: &ProjectData, mode: Split) -> Vec<Sheet<'_>> {
    (crate::sheets::jobs(data).into_iter())
        .map(|job| {
            let mut main = crate::expand::cutting(&job.data).into_owned();
            for g in &mut main.groups {
                g.linked = None;
            }
            Sheet {
                groups: groups_of(&main, mode),
                suffix: crate::sheets::file_suffix(data, job.index),
                job,
                main,
            }
        })
        .collect()
}

/// The operations (positions in the project's list) that go in each file, in order, sheet after sheet. Only operations that cut something
/// count: those with shapes (or a relief) on that sheet. `Split::One` is one group per sheet.
pub fn groups(data: &ProjectData, mode: Split) -> Vec<Vec<usize>> {
    (sheets(data, mode).into_iter())
        .flat_map(|s| s.groups)
        .collect()
}

/// Whether a split makes other files than one per sheet: some sheet has two operations or more that can stand alone.
pub fn can_split(data: &ProjectData) -> bool {
    (sheets(data, Split::PerOperation).iter()).any(|s| s.groups.len() > 1)
}

/// [`groups`] of one sheet's job as it is cut.
fn groups_of(main: &ProjectData, mode: Split) -> Vec<Vec<usize>> {
    let active: Vec<usize> = (0..main.ops.len())
        .filter(|&k| crate::sheets::cuts_with(main, k))
        .collect();
    match mode {
        Split::One => {
            if active.is_empty() {
                vec![]
            } else {
                vec![active]
            }
        }
        Split::PerOperation => active.into_iter().map(|k| vec![k]).collect(),
        Split::PerTool => {
            let mut out: Vec<Vec<usize>> = vec![];
            let mut last: Option<String> = None;
            for k in active {
                let o = &main.ops[k];
                if two_tools(o) {
                    out.push(vec![k]);
                    last = None;
                    continue;
                }
                match (&last, out.last_mut()) {
                    (Some(t), Some(g)) if *t == o.p.tool => g.push(k),
                    _ => out.push(vec![k]),
                }
                last = Some(o.p.tool.clone());
            }
            out
        }
    }
}

pub(crate) fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in tool_label(s).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// A text safe inside a G-code comment: no brackets, plain ASCII.
fn comment_text(s: &str) -> String {
    tool_label(&s.replace(['(', ')'], ""))
}

fn tool_name(data: &ProjectData, id: &str) -> String {
    data.tools
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "the tool".into())
}

/// The label and the file name ending ("-2-pocket") of group `gi` of `n`.
fn name(
    main: &ProjectData,
    g: &[usize],
    gi: usize,
    n: usize,
    mode: Split,
    starting_tool: Option<&str>,
) -> (String, String) {
    let width = main.ops.len().to_string().len();
    let first = &main.ops[g[0]];
    // Keep filenames stable between the pre-generation preview and export,
    // including when a secondary tool turns out not to fit the geometry.
    let configured_tool = tool_name(main, &first.p.tool);
    let tool_first = starting_tool
        .map(|id| tool_name(main, id))
        .unwrap_or_else(|| configured_tool.clone());
    match mode {
        Split::PerOperation => (
            format!("Operation {}: {}", g[0] + 1, first.p.kind),
            format!(
                "-{:0w$}-{}",
                g[0] + 1,
                slug(first.p.kind.as_str()),
                w = width
            ),
        ),
        Split::PerTool => {
            let ops: Vec<String> = g.iter().map(|k| (k + 1).to_string()).collect();
            (
                format!(
                    "{} (operation{} {})",
                    tool_first,
                    if g.len() == 1 { "" } else { "s" },
                    ops.join(", ")
                ),
                format!(
                    "-{:0w$}-{}",
                    gi + 1,
                    slug(&configured_tool),
                    w = n.to_string().len()
                ),
            )
        }
        Split::One => ("Everything".to_string(), String::new()),
    }
}

/// One file a split would write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    /// As in [`SplitFile`].
    pub sheet: usize,
    pub ops: Vec<usize>,
    pub suffix: String,
    pub label: String,
}

/// What a split would write, before anything is generated.
pub fn plan(data: &ProjectData, mode: Split) -> Vec<PlannedFile> {
    let mut files = vec![];
    for s in sheets(data, mode) {
        for (i, ops) in s.groups.iter().enumerate() {
            let (label, suffix) = name(&s.main, ops, i, s.groups.len(), mode, None);
            files.push(PlannedFile {
                sheet: s.job.index,
                ops: ops.clone(),
                suffix: format!("{}{suffix}", s.suffix),
                label,
            });
        }
    }
    files
}

/// Makes the files of every sheet's program for `mode`, sheet after sheet. For `Split::One` that is one file per sheet.
pub fn generate_files(
    data: &ProjectData,
    units: Units,
    mode: Split,
) -> Result<Vec<SplitFile>, String> {
    generate_files_with(
        data,
        units,
        mode,
        None,
        &Cache::new(),
        &Cancel::never(),
        &mut |_, _| {},
    )
    .map_err(crate::toolpath::gen_err_string)
}

/// [`generate_files`] reusing `cache` (the one the toolpath on screen was made with: each file's operations are the same
/// operations, so their prepared shapes are found there instead of worked out again), stopping when `cancel` is set, and
/// calling `progress(done, total)` before each file and once all are made. `only`: the sheets to make files of, by their place in
/// `sheets::all`; `None` is all of them.
pub fn generate_files_with(
    data: &ProjectData,
    units: Units,
    mode: Split,
    only: Option<&[usize]>,
    cache: &Cache,
    cancel: &Cancel,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<SplitFile>, GenError> {
    crate::shapes::linked::check_cutting(data)
        .map_err(|e| GenError::failed(crate::toolpath::NoteCode::LinkedShape, e))?;
    let mut sheets = sheets(data, mode);
    sheets.retain(|s| only.is_none_or(|only| only.contains(&s.job.index)));
    let total = sheets.iter().map(|s| s.groups.len()).sum();
    let mut files: Vec<SplitFile> = vec![];
    for s in &sheets {
        for gi in 0..s.groups.len() {
            progress(files.len(), total);
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let made = s.file(gi, files.last(), mode, units, cache, cancel)?;
            files.push(made);
        }
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    progress(total, total);
    Ok(files)
}

impl Sheet<'_> {
    /// Makes file `gi`. `before`: the one made before it, which may be another sheet's.
    fn file(
        &self,
        gi: usize,
        before: Option<&SplitFile>,
        mode: Split,
        units: Units,
        cache: &Cache,
        cancel: &Cancel,
    ) -> Result<SplitFile, GenError> {
        let (main, g, n) = (&self.main, &self.groups[gi], self.groups.len());
        let keep: BTreeSet<OperationId> = g.iter().map(|&k| main.ops[k].id).collect();
        let mut d = main.clone();
        // the shapes of the other operations are left out, and so is what they would do (an operation without shapes writes nothing)
        crate::shapes::retain_operation_geometry(
            &mut d,
            &keep.iter().copied().collect::<Vec<_>>(),
            false,
        );
        for o in d.ops.iter_mut().filter(|o| !keep.contains(&o.id)) {
            o.p.kind = OpKind::Online;
            o.p.pause = None;
        }
        // a pause after the last operation is the end of the file (a group holds at least one operation), unless the program stays whole
        let last = g[g.len() - 1];
        let pause = if n > 1 {
            d.ops[last].p.pause.take()
        } else {
            None
        };
        let after = pause.map(|m| {
            let m = comment_text(&m);
            if m.trim().is_empty() {
                format!("Operation {} done: resume when ready", last + 1)
            } else {
                m
            }
        });
        let mut out = generate_cached(&d, units, cache, cancel)?;
        if !self.suffix.is_empty() {
            crate::sheets::name_program(&mut out.lines, self.job.index, &d.stock.name);
        }
        out.notes
            .retain(|x| x.code != crate::toolpath::NoteCode::NoShapes);
        if before.is_none() {
            crate::sheets::say_beside(&mut out, self.job.beside);
        }
        // a file without the Drill does not know that its points are drilled in another one
        crate::toolpath::settle_left_out(&mut out.notes, main);

        let begins = &main.ops[g[0]];
        let starting_tool = out
            .program
            .events
            .iter()
            .find_map(|event| match event {
                crate::program::Event::ToolChange { tool } => Some(tool.id.clone()),
                _ => None,
            })
            .unwrap_or_else(|| begins.p.tool.clone());
        let tool_first = tool_name(main, &starting_tool);
        let (label, suffix) = name(main, g, gi, n, mode, Some(&starting_tool));
        let suffix = format!("{}{suffix}", self.suffix);

        // what to do before this file, and what comes after it
        let mut top: Vec<String> = vec![];
        if n > 1 {
            top.push(format!(
                "(File {} of {}: {})",
                gi + 1,
                n,
                comment_text(&label)
            ));
            if gi > 0 {
                let left = before.and_then(|f| self.tool_after(gi - 1, f));
                let same = left == Some(starting_tool.as_str()) && !two_tools(begins);
                if same {
                    top.push("(Before you start: the same tool as the previous file; keep the same zero.)".into());
                } else {
                    top.push(format!(
                        "(Before you start: change to {} and touch off Z0 again.)",
                        comment_text(&tool_first)
                    ));
                }
            }
        }
        // lines added here have no event: `insert_lines` keeps the source map in step
        let top: Vec<String> = top
            .into_iter()
            .filter_map(|l| crate::post::text::machine_line(out.comments, &l))
            .collect();
        out.insert_lines(0, top);
        if let Some(m) = after {
            // before the lift and the stop at the end, so the program still ends with its own last line
            let at = out
                .lines
                .iter()
                .rposition(|x| x.trim_end().ends_with("M5"))
                .unwrap_or(out.lines.len());
            if let Some(l) =
                crate::post::text::comment_line(out.comments, &format!("After this file: {}", m))
            {
                out.insert_lines(at, vec![l]);
            }
        }
        if !crate::summary::add_header_until(&mut out, &d, units, &|| cancel.is_cancelled()) {
            return Err(crate::toolpath::GenError::Cancelled);
        }
        Ok(SplitFile {
            sheet: self.job.index,
            ops: g.clone(),
            suffix,
            label,
            out,
        })
    }

    /// The tool in the spindle after file `gi`, made as `file`: a pocket's Corners tool, say, not the tool the operation started with.
    /// `None` when its last operation takes two.
    fn tool_after<'f>(&'f self, gi: usize, file: &'f SplitFile) -> Option<&'f str> {
        let last = self.groups[gi].last().map(|&k| &self.main.ops[k])?;
        if two_tools(last) {
            return None;
        }
        let mut events = file.out.program.events.iter().rev();
        let last_change = events.find_map(|e| match e {
            crate::program::Event::ToolChange { tool } => Some(tool.id.as_str()),
            _ => None,
        });
        Some(last_change.unwrap_or(&last.p.tool))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> ProjectData {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/hardware_m0_aircut.project.json");
        crate::load_project(&std::fs::read_to_string(p).unwrap())
            .unwrap()
            .data
    }

    /// The export reuses the cache the toolpath on screen was made with: the files are the same as without it, the second run
    /// finds every operation's prepared shapes there, a set flag stops it, and the progress counts every file.
    #[test]
    fn files_from_a_shared_cache_match_and_stop_when_cancelled() {
        let d = project();
        let plain = generate_files(&d, Units::Metric, Split::PerOperation).unwrap();
        let cache = Cache::new();
        let mut seen = vec![];
        let first = generate_files_with(
            &d,
            Units::Metric,
            Split::PerOperation,
            None,
            &cache,
            &Cancel::never(),
            &mut |i, n| seen.push((i, n)),
        )
        .unwrap();
        let n = plain.len();
        assert!(n >= 2, "the project splits");
        assert_eq!(seen, (0..=n).map(|i| (i, n)).collect::<Vec<_>>());
        let runs = cache.stats().prepare_runs;
        let again = generate_files_with(
            &d,
            Units::Metric,
            Split::PerOperation,
            None,
            &cache,
            &Cancel::never(),
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(
            cache.stats().prepare_runs,
            runs,
            "a second export prepares nothing again"
        );
        for ((a, b), c) in plain.iter().zip(&first).zip(&again) {
            assert_eq!(a.suffix, b.suffix);
            assert_eq!(a.out.program_text(), b.out.program_text());
            assert_eq!(a.out.program_text(), c.out.program_text());
        }
        let cancel = Cancel::new();
        cancel.cancel();
        let r = generate_files_with(
            &d,
            Units::Metric,
            Split::PerOperation,
            None,
            &cache,
            &cancel,
            &mut |_, _| {},
        );
        assert!(matches!(r, Err(GenError::Cancelled)));
    }

    /// A file is streamed with exactly the text `program_text` gives, for both line endings.
    #[test]
    fn a_streamed_program_is_the_program_text() {
        let d = project();
        let mut out = generate_files(&d, Units::Metric, Split::One)
            .unwrap()
            .remove(0)
            .out;
        for le in [crate::post::LineEnding::Lf, crate::post::LineEnding::Crlf] {
            out.line_ending = le;
            let mut v = vec![];
            out.stream_program(&mut v).unwrap();
            assert_eq!(String::from_utf8(v).unwrap(), out.program_text(), "{le:?}");
        }
        let dir = std::env::temp_dir().join(format!("patio-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("job.nc");
        out.save_program(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), out.program_text());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_groups_follow_the_mode() {
        let d = project();
        assert_eq!(groups(&d, Split::One), vec![vec![0, 1, 2]]);
        assert_eq!(
            groups(&d, Split::PerOperation),
            vec![vec![0], vec![1], vec![2]]
        );
        // operations 1 and 2 use the same tool, 3 another one
        assert_eq!(groups(&d, Split::PerTool), vec![vec![0, 1], vec![2]]);
    }

    #[test]
    fn the_same_tool_twice_with_another_between_makes_three_files() {
        let mut d = project();
        d.ops[1].p.tool = d.tools[1].id.clone();
        d.ops[2].p.tool = d.tools[0].id.clone();
        assert_eq!(groups(&d, Split::PerTool), vec![vec![0], vec![1], vec![2]]);
    }

    #[test]
    fn operations_without_shapes_are_not_files() {
        let mut d = project();
        d.loops.retain(|l| l.first_operation() != Some(d.ops[1].id));
        assert_eq!(groups(&d, Split::PerOperation), vec![vec![0], vec![2]]);
        d.loops.clear();
        assert!(groups(&d, Split::PerOperation).is_empty());
        assert!(groups(&d, Split::One).is_empty());
    }

    /// Two operations, each with one rectangle of its own: the shapes were made in code, so both still have id 0.
    fn unnumbered_ids() -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        let (tool0, tool1) = (d.tools[0].id.clone(), d.tools[1].id.clone());
        d.loops
            .push(crate::shapes::new_rect([0.0, 0.0], [20.0, 20.0], 0.0, None));
        d.loops.push(crate::shapes::new_rect(
            [40.0, 0.0],
            [60.0, 20.0],
            0.0,
            None,
        ));
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p: crate::shapes::default_op_params(&tool0),
        });
        d.ops.push(crate::model::Operation {
            name: String::new(),
            id: OperationId::from_wire(2).unwrap(),
            p: crate::shapes::default_op_params(&tool1),
        });
        d.loops[0].set_operation(OperationId::from_wire(1));
        d.loops[1].set_operation(OperationId::from_wire(2));
        d.act = OperationId::from_wire(1);
        d
    }

    #[test]
    fn shapes_sharing_id_zero_are_not_dropped_together_when_split_per_tool() {
        let d = unnumbered_ids();
        assert_eq!(
            d.loops.iter().map(|l| l.id.get()).collect::<Vec<_>>(),
            vec![0, 0]
        );
        assert_eq!(groups(&d, Split::PerTool), vec![vec![0], vec![1]]);
        let files = generate_files(&d, Units::Metric, Split::PerTool).unwrap();
        assert_eq!(files.len(), 2, "one file per tool");
        for (i, f) in files.iter().enumerate() {
            assert!(
                f.out
                    .notes
                    .iter()
                    .all(|n| n.code != crate::toolpath::NoteCode::NoShapes),
                "file {} kept its shape: {:?}",
                i + 1,
                f.out.notes
            );
            assert!(
                f.out.moves.iter().any(|m| m.cut),
                "file {} cuts something",
                i + 1
            );
        }
    }

    #[test]
    fn names_are_plain_and_numbered_by_operation() {
        assert_eq!(slug("1/8\u{2033} flat end mill"), "1-8in-flat-end-mill");
        assert_eq!(slug("  6 mm   flat end mill "), "6-mm-flat-end-mill");
        let f = generate_files(&project(), Units::Metric, Split::PerOperation).unwrap();
        assert_eq!(
            f.iter().map(|x| x.suffix.as_str()).collect::<Vec<_>>(),
            ["-1-outside", "-2-pocket", "-3-outside"]
        );
        let t = generate_files(&project(), Units::Metric, Split::PerTool).unwrap();
        assert_eq!(
            t.iter().map(|x| x.suffix.as_str()).collect::<Vec<_>>(),
            ["-1-1-8in-flat-end-mill", "-2-6-mm-flat-end-mill"]
        );
    }
}

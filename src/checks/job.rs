//! Every warning about a finished job in one list: what the generator said while it made each program ([`Output::notes`]), what the
//! checks find in it ([`super::run`]) and, with [`warnings`], what is wrong with the drawing. The window, the setup sheet and the
//! command line all say this list, so that none of them knows of a warning another one leaves out.
use super::{numbers, Finding, Kind};
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::ProjectData;
use crate::post::ToolChangeMode;
use crate::program::{NumberFrom, ToolRef};
use crate::shapes;
use crate::sheets::{self, SheetOutput};
use crate::toolpath::note::{Category, Note, NoteCode, NoteLevel, Remedy};
use crate::toolpath::{tool_label, Output};
use crate::unit_text::in_units;
use crate::Units;

/// The program of one sheet, with what it was made from.
#[derive(Clone, Copy)]
pub struct Program<'a> {
    /// The sheet's place in `sheets::all`.
    pub index: usize,
    pub data: &'a ProjectData,
    pub out: &'a Output,
}

impl<'a> From<&'a SheetOutput> for Program<'a> {
    fn from(s: &'a SheetOutput) -> Self {
        Self {
            index: s.index,
            data: &s.data,
            out: &s.out,
        }
    }
}

/// The findings with the program they are about, as a place in the list of programs. What is true of the whole job, or of the settings of
/// an operation, is there once, with the first program that says it, and about no sheet when others say it too.
pub type Found = Vec<(usize, Finding)>;

/// The findings about the programs of the job `made`.
pub fn run(made: &ProjectData, programs: &[Program<'_>]) -> Found {
    collect(made, programs, true)
}

/// What is known when the checks stopped with an error: what the generator said, and that the checks did not run.
pub fn unchecked(made: &ProjectData, programs: &[Program<'_>]) -> Found {
    let mut found = collect(made, programs, false);
    found.push((0, not_run()));
    found
}

fn not_run() -> Finding {
    let msg = tr("The checks could not run. They run again after the next change.");
    finding(Kind::Unchecked, None, msg.into())
}

/// What the checks look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Drawing,
    Programs,
}

#[cfg(test)]
thread_local! {
    /// These checks stop with an error on this thread.
    pub(crate) static FAULT: std::cell::Cell<Option<Of>> = const { std::cell::Cell::new(None) };
}

/// What `check` finds. `None` when a fault in it stopped it: for a page or a program that is written all the same, and must say that
/// nobody looked.
pub fn survived<T>(_of: Of, check: impl FnOnce() -> T) -> Option<T> {
    let check = || {
        #[cfg(test)]
        assert_ne!(FAULT.get(), Some(_of), "a fault in a check");
        check()
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).ok()
}

/// All that is wrong with the job `made`, drawing included, the most serious first and of those operation by operation. When the
/// checks of the drawing or of the programs stop with an error, what is known without those, and that they did not run.
pub fn warnings(made: &ProjectData, parts: &[SheetOutput]) -> Found {
    if parts.is_empty() {
        return vec![];
    }
    let programs: Vec<Program<'_>> = parts.iter().map(Program::from).collect();
    let drawing = survived(Of::Drawing, || super::drawing(made));
    let checked = survived(Of::Programs, || run(made, &programs));
    let looked = drawing.is_some() || checked.is_none();
    let drawing = drawing.into_iter().flatten().filter(Finding::counts);
    let mut found: Found = drawing.map(|f| (0, f)).collect();
    found.extend(checked.unwrap_or_else(|| unchecked(made, &programs)));
    if !looked {
        found.push((0, not_run()));
    }
    found.sort_by_key(|(_, f)| (f.kind.rank(), f.op));
    found
}

impl Finding {
    /// The name of the sheet of `d` it is about, when `d` has several.
    pub fn sheet_name(&self, d: &ProjectData) -> Option<String> {
        let sheet = self.sheet.filter(|_| sheets::several(d))?;
        Some(sheets::label(d, sheet))
    }

    /// Its words, after the name of the sheet of `d` it is about.
    pub fn told(&self, d: &ProjectData) -> String {
        self.named(d, self.msg.clone())
    }

    fn named(&self, d: &ProjectData, said: String) -> String {
        match self.sheet_name(d) {
            Some(sheet) => tr_f("{sheet}: {rest}", &[("sheet", &sheet), ("rest", &said)]),
            None => said,
        }
    }
}

/// A finding about the job `made` in one sentence, with its lengths in `units` and the sheet it is about when there are several.
/// `names`: the names of the job's cutters ([`crate::unit_text::tool_names`]).
pub fn sentence(made: &ProjectData, f: &Finding, units: Units, names: &[String]) -> String {
    // its words are about the window, where the checks run again
    if f.kind == Kind::Unchecked {
        return f.kind.title().into();
    }
    f.named(made, in_units(&f.msg, units, names))
}

/// The findings of a list for a place that is too small for all of them: those that say the same clamps are hit by several operations
/// are one line. The places in `found` that each line is about, in the order of their first.
pub fn lines<P: PartialEq>(found: &[(P, &Finding)]) -> Vec<Vec<usize>> {
    let clamps = |f: &Finding| {
        let mut c = f.clamps.clone();
        c.sort_unstable();
        c
    };
    let mut lines: Vec<Vec<usize>> = vec![];
    for (i, (part, f)) in found.iter().enumerate() {
        let same = |line: &&mut Vec<usize>| {
            let (p, g) = &found[line[0]];
            // the return to the work zero is of no operation
            !f.clamps.is_empty()
                && f.mv.is_some()
                && g.mv.is_some()
                && (g.kind, p) == (f.kind, part)
                && clamps(g) == clamps(f)
                && f.op.is_some()
                && line.iter().all(|k| found[*k].1.op != f.op)
        };
        match lines.iter_mut().find(same) {
            Some(line) => line.push(i),
            None => lines.push(vec![i]),
        }
    }
    lines
}

/// The sentence of one of the [`lines`].
pub fn line(found: &[&Finding]) -> String {
    let mut ops: Vec<usize> = found.iter().filter_map(|f| f.op).collect();
    ops.sort_unstable();
    let clamps = found.first().map_or_else(String::new, |f| {
        let mut clamps = f.clamps.clone();
        clamps.sort_unstable();
        numbers(&clamps)
    });
    let args: [(&str, &dyn std::fmt::Display); 2] = [("list", &numbers(&ops)), ("clamps", &clamps)];
    match found {
        [] => String::new(),
        [one] => one.msg.clone(),
        [f, ..] if f.kind == Kind::Holder => tr_nf(
            f.clamps.len() as u64,
            "The tool holder of operations {list} runs into clamp {clamps}. Move the clamp, or let the tools stick out further.",
            "The tool holder of operations {list} runs into clamps {clamps}. Move the clamps, or let the tools stick out further.",
            &args,
        ),
        [f, ..] => tr_nf(
            f.clamps.len() as u64,
            "Operations {list} run into clamp {clamps}. Move the clamp or the shapes.",
            "Operations {list} run into clamps {clamps}. Move the clamps or the shapes.",
            &args,
        ),
    }
}

/// The notes of these programs that are only for information, without those that `found` says as a warning.
pub fn news<'a>(
    programs: impl Iterator<Item = &'a Output>,
    found: impl Iterator<Item = &'a Finding>,
) -> Vec<&'a Note> {
    let found: Vec<&Finding> = found.collect();
    let news = programs.flat_map(|out| &out.notes).filter(|n| !warns(n));
    news.filter(|n| {
        let said = n.sentence();
        !found.iter().any(|f| f.op == n.op && f.msg == said)
    })
    .collect()
}

/// What the `files` of a split job warn of and the one program of their sheet, with the notes that each file comes with, did not, in
/// sentences: once for all of them, or with the names of those it is about.
pub fn of_files(files: &[(String, &Output, &[Note])]) -> Vec<String> {
    // a line number of the G-code is no difference
    let same = |a: &Note, b: &Note| {
        let by_text = matches!(a.code, NoteCode::PostNote | NoteCode::Other);
        a.code == b.code && a.op == b.op && (!by_text || a.text == b.text)
    };
    let mut new: Vec<(String, Vec<&str>)> = vec![];
    for (name, out, known) in files {
        let of_file = out.notes.iter().filter(|n| warns(n));
        for n in of_file.filter(|n| !known.iter().any(|k| same(k, n))) {
            let text = n.sentence();
            match new.iter_mut().find(|(t, _)| *t == text) {
                Some((_, names)) if names.contains(&name.as_str()) => {}
                Some((_, names)) => names.push(name),
                None => new.push((text, vec![name])),
            }
        }
    }
    let every = files.len();
    new.into_iter()
        .map(|(text, names)| match names.len() {
            n if n == every && n > 1 => text,
            _ => format!("{}: {text}", names.join(", ")),
        })
        .collect()
}

/// Whether a note is a warning. An operation that made nothing is one, whatever the generator calls it.
fn warns(n: &Note) -> bool {
    n.level == NoteLevel::Warning || n.code == NoteCode::OpNoToolpath
}

fn finding(kind: Kind, op: Option<usize>, msg: String) -> Finding {
    Finding {
        kind,
        op,
        mv: None,
        at: [0.0; 3],
        count: 1,
        msg,
        clamps: vec![],
        remedy: None,
        sheet: None,
    }
}

/// The kind of a warning of the generator: what its title names.
fn kind_of(code: NoteCode) -> Kind {
    use NoteCode as N;
    match code {
        N::OpNoToolpath => Kind::NoToolpath,
        // through a blank thinner than the plug: into what the blank lies on
        N::InlayPlugTooTall => Kind::Spoilboard,
        N::DepthExceedsStock => Kind::DeeperThanStock,
        N::BesideSheets => Kind::BesideSheets,
        N::OutsideStock | N::PhotoOutsideStock | N::ReliefOutsideStock => Kind::OutsideStock,
        N::StockExceedsMachine => Kind::StockExceedsMachine,
        N::MachineLimits | N::CustomFeedsHeld | N::ReliefNoRoughingTool => Kind::ToolLoad,
        N::TabsSkipped | N::ManualTabsOffOutline => Kind::TabsLeftOut,
        N::InlayRoom | N::InlayTipRadius => Kind::PlugMismatch,
        N::PointsSkipped
        | N::OpenPathsSkipped
        | N::NeedsClosedShapes
        | N::BoreNonCircle
        | N::BoreHoleNotWider
        | N::InlayNoClosedShapes
        | N::InlayNothingToCutOut
        | N::InlayNoVbitPath
        | N::DrawNoClosedShapes => Kind::NotCut,
        N::PocketRestMissing
        | N::PocketRestNeedsFlat
        | N::PocketRestNotSmaller
        | N::PocketRestValues
        | N::PocketRestTooNarrow
        | N::PocketRestWholePocket
        | N::VcarveFlatMillMissing
        | N::VcarveFlatMillUnfit
        | N::VcarveFlatMillNoRoom
        | N::VcarveFlatMillNoRoomWallStock
        | N::VcarveFlatDepthUnset
        | N::InlayFloorTooNarrow
        | N::ReliefDetailNotSmaller
        | N::ReliefNothingToFinish => Kind::ToolNotUsed,
        N::DrillHoleWider
        | N::DrillNonCircle
        | N::CornerReliefNoRoom
        | N::NearDoubleOutline
        | N::VcarveFlatDepthClamped
        | N::InlayDepthLimited
        | N::CurveAccuracy
        | N::PhotoLinesTooFine => Kind::NotAsDrawn,
        N::PostNote => Kind::Post,
        c if c.category() == Category::Verification => Kind::Program,
        _ => Kind::Setting,
    }
}

/// A warning of the generator as a finding. Its place becomes the move of its operation that comes nearest, which the preview can go to.
fn of_note(n: &Note, out: &Output) -> Finding {
    let mut f = finding(kind_of(n.code), n.op, n.sentence());
    f.remedy = Some(n.remedy()).filter(|r| *r != Remedy::None);
    if let Some(at) = n.context().at {
        f.at = at;
        let off = |p: [f64; 3]| -> f64 { (0..3).map(|i| (p[i] - at[i]).powi(2)).sum() };
        let moves = out.moves.iter().enumerate();
        f.mv = moves
            .filter(|(_, m)| n.op.is_none_or(|k| m.op == k))
            .min_by(|(_, a), (_, b)| off(a.to).total_cmp(&off(b.to)))
            .map(|(i, _)| i);
    }
    f
}

fn collect(made: &ProjectData, programs: &[Program<'_>], check: bool) -> Found {
    let drawing = survived(Of::Drawing, || super::drawing(made)).unwrap_or_default();
    let drawn = |kind| drawing.iter().any(|f| f.kind == kind);
    let (outside, too_large) = (drawn(Kind::OutsideStock), drawn(Kind::StockExceedsMachine));
    let beside = drawn(Kind::BesideSheets);
    let several = sheets::several(made);
    let mut all: Vec<(usize, Finding, bool)> = vec![];
    for (part, program) in programs.iter().enumerate() {
        let Program { index, data, out } = *program;
        let mut checked = if check {
            super::run_sheet(made, index, data, out)
        } else {
            vec![]
        };
        let has = |op: Option<usize>, code: NoteCode| {
            let mut own = out.notes.iter().filter(|n| n.op == op);
            own.find(|n| n.code == code)
        };
        // the generator knows why: the depth of the plug in its blank
        for f in checked.iter_mut().filter(|f| f.kind == Kind::Spoilboard) {
            if let Some(n) = has(f.op, NoteCode::InlayPlugTooTall) {
                (f.msg, f.remedy) = (n.sentence(), Some(n.remedy()));
            }
        }
        let ops_of = |kind| -> Vec<_> {
            let of = checked.iter().filter(|f| f.kind == kind);
            of.map(|f| f.op).collect()
        };
        let (into_table, loose) = (ops_of(Kind::Spoilboard), ops_of(Kind::CutLoose));
        let idle = nothing_cut(data, out, &checked);
        let why: Vec<&Note> = idle.iter().filter_map(|(_, n)| *n).collect();
        // a pocket or an inside profile that cuts nothing does so because its tool fits in none of its shapes, and says that once
        checked.retain(|f| f.kind != Kind::TooSmall || !idle.iter().any(|(g, _)| g.op == f.op));
        // what is said of the machine, the job or the settings of an operation says the same of every program
        let shared = |n: &Note| match n.op {
            Some(_) => {
                let kind = kind_of(n.code);
                matches!(kind, Kind::Setting | Kind::ToolLoad | Kind::ToolNotUsed)
            }
            None => {
                let of = n.code.category();
                matches!(of, Category::Machine | Category::Post | Category::General)
            }
        };
        // the program of the sheet that an operation cuts on says what there is to say of it
        let elsewhere = |n: &Note| {
            let cuts = |d: &ProjectData| n.op.is_none_or(|k| sheets::cuts_with(d, k));
            !cuts(data) && programs.iter().any(|p| cuts(p.data))
        };
        let mut add = |mut f: Finding, shared: bool| {
            f.sheet = several.then_some(index);
            all.push((part, f, shared));
        };
        for f in checked {
            let shared = f.op.is_none() && f.mv.is_none() && f.kind != Kind::ZeroMismatch;
            add(f, shared);
        }
        for n in out.notes.iter().filter(|n| warns(n) && !elsewhere(n)) {
            let said = match n.code {
                NoteCode::DepthExceedsStock => {
                    into_table.contains(&n.op) || has(n.op, NoteCode::InlayPlugTooTall).is_some()
                }
                NoteCode::InlayPlugTooTall => into_table.contains(&n.op),
                NoteCode::TabsSkipped => loose.contains(&n.op),
                // the drawing says these in the same list, of every sheet
                NoteCode::OutsideStock => outside,
                NoteCode::StockExceedsMachine => too_large,
                NoteCode::BesideSheets => beside,
                NoteCode::OpenPathsSkipped
                | NoteCode::NeedsClosedShapes
                | NoteCode::InlayNoClosedShapes => {
                    let open = |f: &Finding| f.kind == Kind::OpenContour && f.op == n.op;
                    drawing.iter().any(open)
                }
                NoteCode::OpNoToolpath => true,
                _ => false,
            };
            if !said && !why.iter().any(|w| std::ptr::eq(*w, n)) {
                add(of_note(n, out), shared(n));
            }
        }
        for (f, _) in idle {
            add(f, false);
        }
    }
    let mut found = shared_once(all, programs);
    once_each(&mut found, &drawing);
    let post = crate::post::for_machine(&made.machine_or_default());
    if post.is_ok_and(|p| p.caps.tool_change == ToolChangeMode::Atc) {
        let clash = tool_numbers(programs);
        found.extend(clash.map(|msg| (0, finding(Kind::ToolNumbers, None, msg))));
    }
    found
}

/// Makes one line of what is `shared` by every program it can be said of, without a sheet. What only some of them have stays a line for
/// each, with its sheet.
fn shared_once(all: Vec<(usize, Finding, bool)>, programs: &[Program<'_>]) -> Found {
    let same = |f: &Finding, g: &Finding| {
        (g.kind, g.op, g.at, g.count, &g.msg) == (f.kind, f.op, f.at, f.count, &f.msg)
    };
    let mut found: Vec<(usize, Finding, bool)> = Vec::with_capacity(all.len());
    for (part, f, shared) in all {
        let twin = |(p, g, s): &&(usize, Finding, bool)| *p == part && *s && same(&f, g);
        if !shared || !found.iter().any(|g| twin(&g)) {
            found.push((part, f, shared));
        }
    }
    let mut out: Found = Vec::with_capacity(found.len());
    let mut said: Vec<Finding> = vec![];
    for (part, f, shared) in &found {
        if *shared && said.iter().any(|g| same(f, g)) {
            continue;
        }
        let has = |k: usize| found.iter().any(|(p, g, s)| *p == k && *s && same(f, g));
        let can = |p: &Program<'_>| f.op.is_none_or(|k| sheets::cuts_with(p.data, k));
        let every = programs.iter().enumerate().all(|(k, p)| has(k) || !can(p));
        let mut f = f.clone();
        if *shared && every && (0..programs.len()).any(|k| k != *part && has(k)) {
            said.push(f.clone());
            f.sheet = None;
        }
        out.push((*part, f));
    }
    out
}

/// Leaves out what the list says twice of one operation in the same words: once in one program, and not again when the check of the
/// drawing, whose warnings go in the same list, says it. Two different places are two findings.
fn once_each(found: &mut Found, drawing: &[Finding]) {
    let placed = |f: &Finding| f.mv.is_some() || f.at != [0.0; 3];
    let same = |f: &Finding, g: &Finding| (f.op, &f.msg, &f.clamps) == (g.op, &g.msg, &g.clamps);
    let mut kept: Found = Vec::with_capacity(found.len());
    for (part, f) in found.drain(..) {
        let here = |g: &Finding| g.sheet.is_none() || g.sheet == f.sheet;
        let drawn = |g: &Finding| g.counts() && here(g) && same(&f, g);
        if !placed(&f) && drawing.iter().any(drawn) {
            continue;
        }
        let twin = kept.iter_mut().map(|(p, g)| (*p, g)).find(|(p, g)| {
            let apart = placed(&f) && placed(g) && (f.mv, f.at) != (g.mv, g.at);
            *p == part && same(&f, g) && !apart
        });
        let Some((_, g)) = twin else {
            kept.push((part, f));
            continue;
        };
        if !placed(g) {
            (g.mv, g.at) = (f.mv, f.at);
        }
        if f.kind.rank() < g.kind.rank() {
            (g.kind, g.remedy) = (f.kind, f.remedy);
        }
    }
    *found = kept;
}

/// Says that the files of the job number their tools each in its own way, when one that is run after another takes the wrong tool
/// from the rack because of it.
fn tool_numbers(programs: &[Program<'_>]) -> Option<String> {
    let used: Vec<Vec<&ToolRef>> = (programs.iter())
        .map(|p| p.out.program.tools_used().iter().map(|u| u.tool).collect())
        .collect();
    let first =
        |a: &ToolRef, b: &ToolRef| a.from == NumberFrom::FirstUse || b.from == NumberFrom::FirstUse;
    let mut pairs = used.iter().enumerate().flat_map(|(i, one)| {
        let later = used[i + 1..].iter().flatten();
        later.flat_map(move |b| one.iter().map(move |a| (*a, *b)))
    });
    let (a, b) = pairs.find(|(a, b)| first(a, b) && (a.number == b.number) != (a.id == b.id))?;
    let args: [(&str, &dyn std::fmt::Display); 4] = [
        ("a", &tool_label(&a.name)),
        ("b", &tool_label(&b.name)),
        ("n", &a.number),
        ("m", &b.number),
    ];
    Some(if a.id == b.id {
        tr_f("The {a} is T{n} in one file and T{m} in another. Give the tools a slot in the machine's tool rack, so that each keeps its number.", &args)
    } else {
        tr_f("T{n} is the {a} in one file and the {b} in another. Give the tools a slot in the machine's tool rack, so that each keeps its number.", &args)
    })
}

/// The operations with something to cut in this program that cut nothing, each with the note that says why, if one does. What the
/// checks found (`checked`) can say it too.
fn nothing_cut<'a>(
    data: &ProjectData,
    out: &'a Output,
    checked: &[Finding],
) -> Vec<(Finding, Option<&'a Note>)> {
    let mut cuts = vec![false; data.ops.len()];
    for m in out.moves.iter().filter(|m| m.cut) {
        if let Some(c) = cuts.get_mut(m.op) {
            *c = true;
        }
    }
    let mut found = vec![];
    for (k, o) in data.ops.iter().enumerate().filter(|(k, _)| !cuts[*k]) {
        let mut shapes = data.loops.iter().filter(|l| l.uses_operation(o.id));
        // no shapes at all, or only open ones where closed ones are needed: the drawing says that
        let some = if o.p.kind.cuts_model() {
            true
        } else {
            shapes.any(|l| l.closed() || o.p.kind.takes_open_shapes())
        };
        if !some {
            continue;
        }
        let mine = || out.notes.iter().filter(|n| n.op == Some(k));
        // what is left out is why, when that is all there is
        let left_out = |code| {
            let mut own = data.loops.iter().filter(|l| l.uses_operation(o.id));
            matches!(code, NoteCode::PointsSkipped | NoteCode::OpenPathsSkipped)
                && own.all(|l| shapes::is_point(l) || !l.closed())
        };
        // the points come first: the open shapes beside them have their own line, from the drawing
        let why = (mine().find(|n| left_out(n.code)))
            .or_else(|| mine().find(|n| says_nothing_is_cut(n.code)));
        let small = checked
            .iter()
            .find(|f| f.kind == Kind::TooSmall && f.op == Some(k));
        let guess = mine().find(|n| n.code == NoteCode::OpNoToolpath);
        let mut f = match (why, small) {
            (Some(n), _) => of_note(n, out),
            (None, Some(small)) => small.clone(),
            (None, None) => match guess {
                Some(n) => of_note(n, out),
                None => finding(
                    Kind::NoToolpath,
                    Some(k),
                    tr_f("Operation {n} cuts nothing.", &[("n", &(k + 1))]),
                ),
            },
        };
        f.kind = Kind::NoToolpath;
        found.push((f, why));
    }
    found
}

/// Whether a note with this code says why, when nothing is cut. "Tool too large?" is only a guess.
fn says_nothing_is_cut(code: NoteCode) -> bool {
    matches!(
        code,
        NoteCode::ToolTooWideForShape
            | NoteCode::NeedsClosedShapes
            | NoteCode::InlayNoClosedShapes
            | NoteCode::ReliefNothingToFinish
            | NoteCode::ReliefNothingToRough
            | NoteCode::DrawNoClosedShapes
            | NoteCode::BoreNonCircle
            | NoteCode::BoreHoleNotWider
            | NoteCode::PhotoNothingCut
            | NoteCode::FluteNothingBelowSurface
            | NoteCode::DrawNothing
            | NoteCode::InlayNothingToCutOut
            | NoteCode::InlayNoVbitPath
    )
}

#[cfg(test)]
pub(crate) mod tests;

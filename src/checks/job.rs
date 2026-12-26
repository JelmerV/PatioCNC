//! Every warning about a finished job in one list: what the generator said while it made each program ([`Output::notes`]), what the
//! checks find in it ([`super::run`]) and, with [`warnings`], what is wrong with the drawing. The window, the setup sheet and the
//! command line all say this list, so that none of them knows of a warning another one leaves out.
use super::{Finding, Kind};
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;
use crate::pieces::{self, PartOutput, PieceJob};
use crate::toolpath::note::{Category, Note, NoteCode, NoteLevel, Remedy};
use crate::toolpath::Output;
use crate::unit_text::in_units;
use crate::Units;

/// A separate piece of stock with its program.
pub type Piece<'a> = (&'a PieceJob, &'a Output);
/// The findings with the program they are about: 0 the main one, then the pieces.
pub type Found = Vec<(usize, Finding)>;

/// The findings about the programs of the job `made`: `main` and that of each separate piece.
pub fn run(made: &ProjectData, main: &Output, pieces: &[Piece<'_>]) -> Found {
    collect(made, main, pieces, true)
}

/// What is known when the checks stopped with an error: what the generator said, and that the checks did not run.
pub fn unchecked(made: &ProjectData, main: &Output, pieces: &[Piece<'_>]) -> Found {
    let mut found = collect(made, main, pieces, false);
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
pub fn warnings(made: &ProjectData, parts: &[PartOutput]) -> Found {
    let Some((main, rest)) = parts.split_first() else {
        return vec![];
    };
    let pieces: Vec<Piece<'_>> = rest
        .iter()
        .filter_map(|p| Some((p.piece.as_ref()?, &p.out)))
        .collect();
    let drawing = survived(Of::Drawing, || super::drawing(made));
    let programs = survived(Of::Programs, || run(made, &main.out, &pieces));
    let looked = drawing.is_some() || programs.is_none();
    let drawing = drawing.into_iter().flatten().filter(Finding::counts);
    let mut found: Found = drawing.map(|f| (0, f)).collect();
    found.extend(programs.unwrap_or_else(|| unchecked(made, &main.out, &pieces)));
    if !looked {
        found.push((0, not_run()));
    }
    found.sort_by_key(|(_, f)| (f.kind.rank(), f.op));
    found
}

/// A finding in one sentence, with its lengths in `units` and the piece it is about when that is not the main stock. `names`: the
/// names of the job's cutters ([`crate::unit_text::tool_names`]).
pub fn sentence(
    parts: &[PartOutput],
    part: usize,
    f: &Finding,
    units: Units,
    names: &[String],
) -> String {
    // its words are about the window, where the checks run again
    if f.kind == Kind::Unchecked {
        return f.kind.title().into();
    }
    let said = in_units(&f.msg, units, names);
    match parts.get(part).and_then(|p| p.piece.as_ref()) {
        Some(piece) => tr_f(
            "{piece}: {rest}",
            &[
                ("piece", &pieces::piece_name(piece.op_index)),
                ("rest", &said),
            ],
        ),
        None => said,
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

/// The warnings among `notes` that the notes `known` have not: what the files of a split program say and the one program did not.
/// A line number of the G-code is no difference.
pub fn only_in<'a>(notes: impl Iterator<Item = &'a Note>, known: &[&Note]) -> Vec<&'a Note> {
    let same = |a: &Note, b: &Note| {
        let by_text = matches!(a.code, NoteCode::PostNote | NoteCode::Other);
        a.code == b.code && a.op == b.op && (!by_text || a.text == b.text)
    };
    let mut new: Vec<&Note> = vec![];
    for n in notes.filter(|n| warns(n)) {
        if !known.iter().chain(&new).any(|k| same(k, n)) {
            new.push(n);
        }
    }
    new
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
    }
}

/// A warning of the generator as a finding. Its place becomes the move of its operation that comes nearest, which the preview can go to.
fn of_note(n: &Note, out: &Output) -> Finding {
    let kind = match n.code {
        NoteCode::OpNoToolpath => Kind::NoToolpath,
        // through a blank thinner than the plug: into what the blank lies on
        NoteCode::InlayPlugTooTall => Kind::Spoilboard,
        c if c.category() == Category::Verification => Kind::Program,
        _ => Kind::Setting,
    };
    let mut f = finding(kind, n.op, n.sentence());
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

fn collect(made: &ProjectData, main: &Output, pieces: &[Piece<'_>], check: bool) -> Found {
    let drawing = survived(Of::Drawing, || super::drawing(made)).unwrap_or_default();
    let drawn = |kind| drawing.iter().any(|f| f.kind == kind);
    let (outside, too_large) = (drawn(Kind::OutsideStock), drawn(Kind::StockExceedsMachine));
    let main_data = pieces::split(made).0;
    let parts = std::iter::once((None, &main_data, main)).chain(
        pieces
            .iter()
            .map(|(job, out)| (Some(*job), &job.data, *out)),
    );
    let mut found: Found = vec![];
    for (part, (piece, data, out)) in parts.enumerate() {
        let checked = if check { super::run(data, out) } else { vec![] };
        let into_table: Vec<_> = checked
            .iter()
            .filter(|f| f.kind == Kind::Spoilboard)
            .map(|f| f.op)
            .collect();
        // what is said of the machine or the job says the same of every program
        let shared = |n: &Note| match n.code.category() {
            Category::Machine => n.code != NoteCode::StockExceedsMachine,
            Category::Post | Category::General => true,
            _ => n.op.is_some(),
        };
        let mut add = |f: Finding, shared: bool| {
            let same = |g: &Finding| {
                (g.kind, g.op, g.at, g.count, &g.msg) == (f.kind, f.op, f.at, f.count, &f.msg)
            };
            match found.iter_mut().find(|(_, g)| shared && same(g)) {
                // it goes with the program that cuts the operation
                Some(old) if f.op.is_some() && f.op == piece.map(|p| p.op_index) => old.0 = part,
                Some(_) => {}
                None => found.push((part, f)),
            }
        };
        for f in checked {
            let shared = f.op.is_none() && f.mv.is_none();
            add(f, shared);
        }
        for n in out.notes.iter().filter(|n| warns(n)) {
            let said = match n.code {
                NoteCode::DepthExceedsStock => into_table.contains(&n.op),
                // the drawing says these two in the same list, of every piece and of the main stock
                NoteCode::OutsideStock => outside,
                NoteCode::StockExceedsMachine => too_large && piece.is_none(),
                NoteCode::OpNoToolpath => true,
                _ => false,
            };
            if !said {
                add(of_note(n, out), shared(n));
            }
        }
        for f in nothing_cut(data, piece, out) {
            add(f, true);
        }
    }
    found
}

/// The operations with something to cut in this program that cut nothing.
fn nothing_cut(data: &ProjectData, piece: Option<&PieceJob>, out: &Output) -> Vec<Finding> {
    let mut cuts = vec![false; data.ops.len()];
    for m in out.moves.iter().filter(|m| m.cut) {
        if let Some(c) = cuts.get_mut(m.op) {
            *c = true;
        }
    }
    let mut found = vec![];
    for (k, o) in data.ops.iter().enumerate().filter(|(k, _)| !cuts[*k]) {
        let mut shapes = data.loops.iter().filter(|l| l.uses_operation(o.id));
        let here = match piece {
            Some(p) => p.op_index == k,
            None => !pieces::is_piece_op(o),
        };
        // no shapes at all, or only open ones where closed ones are needed: the drawing says that
        let some = if o.p.kind.cuts_model() {
            true
        } else {
            shapes.any(|l| l.closed() || o.p.kind.takes_open_shapes())
        };
        if !here || !some {
            continue;
        }
        let mine = || out.notes.iter().filter(|n| n.op == Some(k));
        if mine().any(|n| n.level == NoteLevel::Warning && says_nothing_is_cut(n.code)) {
            continue;
        }
        let said = mine().find(|n| says_nothing_is_cut(n.code));
        let said = said.or_else(|| mine().find(|n| n.code == NoteCode::OpNoToolpath));
        found.push(match said {
            Some(n) => Finding {
                kind: Kind::NoToolpath,
                ..of_note(n, out)
            },
            None => finding(
                Kind::NoToolpath,
                Some(k),
                tr_f("Operation {n} cuts nothing.", &[("n", &(k + 1))]),
            ),
        });
    }
    found
}

/// Whether a note with this code says why, when nothing is cut. "Tool too large?" is only a guess.
fn says_nothing_is_cut(code: NoteCode) -> bool {
    matches!(
        code,
        NoteCode::ToolTooWideForShape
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

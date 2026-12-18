//! The independent read-back of the final text (`verify`, `crosscheck` and the tool-changer checks) as coded notes and
//! refusals: each hazard kind its own code with the line it is on, each refusal the line (and program event) its sentence names.
use super::note::{Note, NoteCode, Unit};
use super::oppath::{Cancel, GenError};
use crate::i18n::tr_n;
use crate::model::Units;
use crate::post::{Post, PropValue, ToolChangeMode};
use crate::program::{Event, Program, ToolRef};

/// A refusal of the read-back as a coded failure, with the text line and the program event it names.
fn read_back_failure(code: NoteCode, f: crate::verify::Failure) -> GenError {
    let mut n = Note::error(code, f.text);
    if let Some(line) = f.line {
        n = n.line(line);
    }
    if let Some(event) = f.event {
        n = n.event(event);
    }
    n.into()
}

/// The final text read back by `verify` (which knows only the post's [`crate::verify::ReadBack`]): the hazards as notes, then the motion
/// cross-check against the program's events (`crosscheck`) and, for a tool-changer post, the ATC checks, all in one pass. A
/// cross-check or ATC failure is the error. The reading looks at `cancel` every few thousand lines (`verify::read_until`).
pub(super) fn read_back(
    program: &Program,
    text: &super::pipeline::Rendered,
    post: &dyn Post,
    props: &std::collections::BTreeMap<String, PropValue>,
    units: Units,
    cancel: &Cancel,
) -> Result<Vec<Note>, GenError> {
    let (lines, source) = (&text.lines, &text.source);
    let caps = post.caps();
    let mut rb = post.read_back(units);
    rb.numbered = text.numbered;
    let tools: Vec<&ToolRef> = program
        .events
        .iter()
        .filter_map(|e| match e {
            Event::ToolChange { tool } => Some(&**tool),
            _ => None,
        })
        .collect();
    rb.pens = tools
        .iter()
        .filter(|t| t.shape == "pen")
        .map(|t| t.number)
        .collect();
    let mut cc = crate::crosscheck::Checker::new_with(
        &program.events,
        source,
        &rb,
        crate::crosscheck::Tol::new(&rb, units.factor()),
        &crate::verify::CORE_I18N,
    );
    let mut atc = (caps.tool_change == ToolChangeMode::Atc).then(|| {
        crate::verify::AtcCheck::new_with(
            crate::verify::AtcExpect {
                stop_before_change: crate::post::bool_prop_of(
                    post,
                    props,
                    crate::post::STOP_SPINDLE_BEFORE_TOOL_CHANGE,
                ),
                length_offset: caps.length_offset,
                tools: tools.iter().map(|t| (t.number, t.offset())).collect(),
            },
            &crate::verify::CORE_I18N,
        )
    });
    let trace = crate::verify::read_until_with(
        lines,
        &rb,
        &mut |f| {
            cc.fact(f);
            if let Some(a) = atc.as_mut() {
                a.fact(f);
            }
        },
        &|| cancel.is_cancelled(),
        &crate::verify::CORE_I18N,
    )
    .ok_or(GenError::Cancelled)?;
    let machine_moves = cc.machine_moves;
    cc.finish()
        .map_err(|e| read_back_failure(NoteCode::Crosscheck, e))?;
    if let Some(a) = atc {
        a.finish()
            .map_err(|e| read_back_failure(NoteCode::ToolChangeCheck, e))?;
    }
    let mut notes: Vec<Note> = trace
        .hazards
        .into_iter()
        .zip(trace.found)
        .map(|(h, f)| {
            use crate::verify::HazardKind as K;
            let code = match f.kind {
                K::NotANumber => NoteCode::ReadbackNotANumber,
                K::SpindleOff => NoteCode::ReadbackSpindleOff,
                K::NoFeed => NoteCode::ReadbackNoFeed,
                K::NoSpeed => NoteCode::ReadbackNoSpeed,
                K::NoFirstLift => NoteCode::ReadbackNoFirstLift,
                K::SpindleRunning => NoteCode::ReadbackSpindleRunning,
            };
            let n = Note::signed(h)
                .code(code)
                .value("lines", f.count as f64, Unit::Count);
            match f.line {
                Some(line) => n.line(line),
                None => n,
            }
        })
        .collect();
    if machine_moves > 0 {
        notes.push(Note::signed(tr_n(machine_moves as u64, "The machine's own start or end code has {n} move: it is not checked against the toolpath; make sure it is safe.", "The machine's own start or end code has {n} moves: they are not checked against the toolpath; make sure they are safe.")).code(NoteCode::UncheckedMachineMoves).value("moves", machine_moves as f64, Unit::Count));
    }
    Ok(notes)
}

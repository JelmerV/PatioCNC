//! Photo V-carve operation: parallel variable-depth V-bit lines from a greyscale image.
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::plan::descent_feed;
use super::super::{num, to_fixed, ToolGeo};
use super::{
    custom_feeds_note, depth_exceeds_note, OpInput, Planned, Prepared, ResolvedTools, Strategy,
};
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::Lines;
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Photo;

struct PhotoPrep {
    tool: Tool,
    shape_label: &'static str,
    depth: f64,
    spacing: f64,
    z0: f64,
    sz: f64,
    hop: f64,
    sets: Vec<Vec<Vec<Vec<[f64; 3]>>>>,
}

/// Photo V-carve: the picture etched with a V-bit along parallel lines, deeper where it is darker (see `photo.rs`).
impl Strategy for Photo {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Photo]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        use crate::photo::{lines_cancel, Pass};
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let un = input.units.name();
        let ku = input.units.factor();
        let mut notes = Vec::new();
        let Some(rel) = input.relief else {
            return Err(GenError::failed(
                NoteCode::PhotoNoPicture,
                tr_f(
                    "Operation {n}: import a picture first (File menu, Import picture)",
                    &[("n", &(k + 1))],
                ),
            ));
        };
        let op = input.resolved()?;
        let ps = op.photo().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no photo settings", k + 1))
        })?;
        // with the operation's own feeds and speeds applied, which never change its shape
        let tool = ps.tool.as_ref().ok_or_else(|| {
            GenError::from(
                Note::error(
                    NoteCode::NoTool,
                    tr_f(
                        "Operation {n}: choose a tool (Manage… to create one)",
                        &[("n", &(k + 1))],
                    ),
                )
                .setting(Setting::Tool)
                .tool(ToolRole::Main, None),
            )
        })?;
        if !matches!(tool.shape.as_str(), "vbit" | "engrave" | "taper") {
            return Err(Note::error(
                NoteCode::PhotoNeedsVbit,
                tr_f(
                    "Operation {n}: Photo V-carve needs a V-bit or an engraving bit",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool)
            .tool(ToolRole::Main, Some(&tool.id))
            .into());
        }
        custom_feeds_note(&ps.held, &mut notes, k, "", Some(&tool.id));
        let depth = op.common.depth;
        if !(tool.dia > 0.0 && depth > 0.0 && tool.feed > 0.0 && tool.plunge > 0.0) {
            return Err(Note::error(
                NoteCode::CutValues,
                tr_f(
                    "Operation {n}: check tool, depth and feed values",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool)
            .tool(ToolRole::Main, Some(&tool.id))
            .into());
        }
        let (z0, sz, hop) = (ps.heights.z0, ps.heights.safe_z, ps.heights.hop);
        let geo = ToolGeo::new(tool);
        // the groove at full depth is as wide as the lines are far apart (at 100 %), so black leaves no flat wood between them
        let wmax = 2.0 * geo.r_at(depth);
        if !(wmax > 0.0) {
            return Err(Note::error(
                NoteCode::CutValues,
                tr_f(
                    "Operation {n}: check tool, depth and feed values",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool)
            .tool(ToolRole::Main, Some(&tool.id))
            .into());
        }
        let pct = ps.spacing_pct;
        let spacing = wmax * pct / 100.0;

        if depth > ps.stock.t + 1e-6 {
            notes.push(depth_exceeds_note(
                k,
                tr_f("⚠ {pre}depth exceeds stock thickness.", &[("pre", &pre)]),
                depth,
                ps.stock.t,
            ));
        }
        let (mw, mh) = rel.size();
        if rel.x() < -1e-6
            || rel.y() < -1e-6
            || rel.x() + mw > ps.stock.w + 1e-6
            || rel.y() + mh > ps.stock.h + 1e-6
        {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}the picture ({mw} x {mh} mm) extends beyond the stock.",
                        &[
                            ("pre", &pre),
                            ("mw", &format!("{:.0}", mw)),
                            ("mh", &format!("{:.0}", mh)),
                        ],
                    ),
                )
                .code(NoteCode::PhotoOutsideStock)
                .at([rel.x(), rel.y(), 0.0])
                .value("width", mw, Unit::Mm)
                .value("height", mh, Unit::Mm),
            );
        }
        if spacing < 0.15 {
            notes.push(
                Note::of_op(k, tr_f("⚠ {pre}the lines are only {v} {un} apart: that is finer than most machines can follow; use a bigger depth or a wider bit.", &[("pre", &pre), ("v", &format!("{:.2}", spacing / ku)), ("un", &un)]))
                    .code(NoteCode::PhotoLinesTooFine)
                    .setting(Setting::FinishStepover)
                    .tool(ToolRole::Main, Some(&tool.id))
                    .value("spacing", spacing, Unit::Mm),
            );
        }
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let tones = rel.tones();
        // no lines for a direction this version does not know
        let lines = ps.lines;
        let mut sets = Vec::new();
        let (p1, p2) = if lines == Some(Lines::Both) {
            (Pass::First, Pass::Second)
        } else {
            (Pass::Single, Pass::Single)
        };
        if matches!(lines, Some(Lines::X | Lines::Both)) {
            sets.push(
                lines_cancel(&tones, depth, spacing, true, 0.01, p1, cancel.flag())
                    .ok_or(GenError::Cancelled)?,
            );
        }
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if lines == Some(Lines::Y) {
            sets.push(
                lines_cancel(&tones, depth, spacing, false, 0.01, p1, cancel.flag())
                    .ok_or(GenError::Cancelled)?,
            );
        }
        if lines == Some(Lines::Both) {
            sets.push(
                lines_cancel(&tones, depth, spacing, false, 0.01, p2, cancel.flag())
                    .ok_or(GenError::Cancelled)?,
            );
        }
        let count: usize = sets.iter().map(|s| s.len()).sum();
        if count == 0 {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}the picture is too light: nothing is cut.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::PhotoNothingCut)
                .setting(Setting::Depth),
            );
        }
        if lines == Some(Lines::Both) {
            notes.push(
                Note::of_op(k, tr_f("{pre}lines in both directions: the second direction crosses only the darker parts, for deeper blacks.", &[("pre", &pre)]))
                    .code(NoteCode::PhotoBothDirections)
                    .setting(Setting::FinishLines),
            );
        }
        let bytes: usize = sets
            .iter()
            .flat_map(|s| s.iter())
            .flat_map(|line| line.iter())
            .map(|run| 24 + run.len() * std::mem::size_of::<[f64; 3]>())
            .sum();
        Ok(Prepared::new(
            notes,
            PhotoPrep {
                tool: tool.clone(),
                shape_label: geo.shape.label(),
                depth,
                spacing,
                z0,
                sz,
                hop,
                sets,
            },
            bytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(pp) = prep.inner.downcast_ref::<PhotoPrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Photo",
            ));
        };
        let k = input.k;
        let pause = input.resolved()?.common.pause.as_deref();
        let ku = input.units.factor();
        let imp = input.units == Units::Imperial;
        let un = input.units.name();
        let dec = if imp { 4 } else { 3 };
        let fnum = move |v: f64| num(to_fixed(v / ku, dec));
        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, pp.sz);
        b.op_comment(format!(
            "Operation {}: photo V-carve, {} {} {}, lines {} {} apart, up to {} {} deep",
            k + 1,
            pp.shape_label,
            fnum(pp.tool.dia),
            un,
            fnum(pp.spacing),
            un,
            fnum(pp.depth),
            un
        ));
        let mut count = 0u32;
        let mut first = true;
        for (si, set) in pp.sets.iter().enumerate() {
            if si == 1 {
                b.op_comment(format!(
                    "Operation {}: photo V-carve, second direction",
                    k + 1
                ));
            }
            for (li, line) in set.iter().enumerate() {
                cancel.check_every(li, 64)?;
                count += 1;
                b.pn = count;
                for run in line {
                    let a = run[0];
                    b.rapid(
                        None,
                        None,
                        Some(if first { pp.sz } else { pp.z0 + pp.hop }),
                        MoveKind::Retract,
                    );
                    b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
                    b.rapid(
                        None,
                        None,
                        Some(pp.z0 + pp.hop.min(0.5)),
                        MoveKind::Approach,
                    );
                    b.feed(
                        None,
                        None,
                        Some(pp.z0 + a[2]),
                        pp.tool.plunge,
                        MoveKind::Plunge,
                    );
                    first = false;
                    for w in run.windows(2) {
                        let (q, p) = (w[0], w[1]);
                        let drop = q[2] - p[2];
                        let len = (p[0] - q[0]).hypot(p[1] - q[1]).hypot(drop);
                        b.feed(
                            Some(p[0]),
                            Some(p[1]),
                            Some(pp.z0 + p[2]),
                            descent_feed(pp.tool.feed, pp.tool.plunge, len, drop),
                            MoveKind::Relief,
                        );
                    }
                }
            }
        }
        b.rapid(None, None, Some(pp.sz), MoveKind::Retract);
        b.pause(pause, k, pp.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        Ok(Planned {
            path,
            tools: ResolvedTools::main(pp.tool.clone()),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

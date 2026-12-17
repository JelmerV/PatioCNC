//! Photo V-carve operation: parallel variable-depth V-bit lines from a greyscale image.
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::{num, to_fixed, ToolGeo};
use super::{custom_feeds_note, OpInput, Planned, Prepared, ResolvedTools, Strategy};
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::OpKind;
use crate::opsettings::Lines;
use crate::role::ToolRole;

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
            return Err(tr_f(
                "Operation {n}: import a picture first (File menu, Import picture)",
                &[("n", &(k + 1))],
            )
            .into());
        };
        let op = input.resolved()?;
        let ps = op.photo().ok_or_else(|| {
            GenError::Failed(format!("internal: Op {}: no photo settings", k + 1))
        })?;
        // with the operation's own feeds and speeds applied, which never change its shape
        let tool = ps.tool.as_ref().ok_or_else(|| {
            tr_f(
                "Operation {n}: choose a tool (Manage… to create one)",
                &[("n", &(k + 1))],
            )
        })?;
        if !matches!(tool.shape.as_str(), "vbit" | "engrave" | "taper") {
            return Err(tr_f(
                "Operation {n}: Photo V-carve needs a V-bit or an engraving bit",
                &[("n", &(k + 1))],
            )
            .into());
        }
        custom_feeds_note(&ps.held, &mut notes, &pre, "");
        let depth = op.common.depth;
        if !(tool.dia > 0.0 && depth > 0.0 && tool.feed > 0.0 && tool.plunge > 0.0) {
            return Err(tr_f(
                "Operation {n}: check tool, depth and feed values",
                &[("n", &(k + 1))],
            )
            .into());
        }
        let (z0, sz, hop) = (ps.heights.z0, ps.heights.safe_z, ps.heights.hop);
        let geo = ToolGeo::new(tool);
        // the groove at full depth is as wide as the lines are far apart (at 100 %), so black leaves no flat wood between them
        let wmax = 2.0 * geo.r_at(depth);
        if !(wmax > 0.0) {
            return Err(tr_f(
                "Operation {n}: check tool, depth and feed values",
                &[("n", &(k + 1))],
            )
            .into());
        }
        let pct = ps.spacing_pct;
        let spacing = wmax * pct / 100.0;

        if depth > ps.stock.t + 1e-6 {
            notes.push(tr_f(
                "⚠ {pre}depth exceeds stock thickness.",
                &[("pre", &pre)],
            ));
        }
        let (mw, mh) = rel.size();
        if rel.x() < -1e-6
            || rel.y() < -1e-6
            || rel.x() + mw > ps.stock.w + 1e-6
            || rel.y() + mh > ps.stock.h + 1e-6
        {
            notes.push(tr_f(
                "⚠ {pre}the picture ({mw} x {mh} mm) extends beyond the stock.",
                &[
                    ("pre", &pre),
                    ("mw", &format!("{:.0}", mw)),
                    ("mh", &format!("{:.0}", mh)),
                ],
            ));
        }
        if spacing < 0.15 {
            notes.push(tr_f("⚠ {pre}the lines are only {v} {un} apart: that is finer than most machines can follow; use a bigger depth or a wider bit.", &[("pre", &pre), ("v", &format!("{:.2}", spacing / ku)), ("un", &un)]));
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
            notes.push(tr_f(
                "{pre}the picture is too light: nothing is cut.",
                &[("pre", &pre)],
            ));
        }
        if lines == Some(Lines::Both) {
            notes.push(tr_f("{pre}lines in both directions: the second direction crosses only the darker parts, for deeper blacks.", &[("pre", &pre)]));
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
        _cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(pp) = prep.inner.downcast_ref::<PhotoPrep>() else {
            return Err(GenError::Failed(
                "internal: wrong prepared state for Photo".into(),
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
            for line in set {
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
                    for p in &run[1..] {
                        b.feed(
                            Some(p[0]),
                            Some(p[1]),
                            Some(pp.z0 + p[2]),
                            pp.tool.feed,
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

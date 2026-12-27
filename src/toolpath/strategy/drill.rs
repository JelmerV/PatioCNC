//! Drill operation: nearest-first hole ordering and peck drilling.
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::order::{visit_order, Place};
use super::super::ToolGeo;
use super::{
    no_toolpath_note, op_header_comment, open_skipped_note, prepare_cut, tool_width, OpInput,
    Planned, PrepInput, PreparedState, ResolvedTools, TypedStrategy,
};
use crate::i18n::tr_nf;
use crate::model::Tool;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{CommonSettings, DrillSettings, ResolvedOp};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Drill;

pub(super) struct DrillReady {
    tool: Tool,
    geo: ToolGeo,
    holes: Vec<[f64; 2]>,
    zs: Vec<f64>,
    z0: f64,
    sz: f64,
    hop: f64,
}

pub(super) enum DrillPrep {
    Empty,
    Ready(Box<DrillReady>),
}

impl TypedStrategy for Drill {
    type Prepared = DrillPrep;

    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Drill]
    }

    fn prepare(
        &self,
        input: &PrepInput,
        cancel: &Cancel,
    ) -> Result<PreparedState<DrillPrep>, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, OpKind::Drill, "", &mut notes)? else {
            return Ok(PreparedState::new(notes, DrillPrep::Empty, 0));
        };
        let (_, drill) = settings(input.resolved()?)?;
        let mut holes: Vec<[f64; 2]> = Vec::new();
        let (mut wide, mut odd) = (0, 0);
        for (i, l) in setup
            .mine
            .iter()
            .filter(|l| l.closed() && l.pts().len() / 2 > 2)
            .enumerate()
        {
            cancel.check_every(i, 1024)?;
            let Some(b) = l.bbox() else { continue };
            // a native circle is drilled at its centre as drawn, any other shape at the centre of its box
            let circle = l.circle();
            holes.push(circle.map_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], |(c, _)| c));
            if circle.is_none() && !l.is_circle() && !l.is_point() {
                odd += 1;
            } else if (b[2] - b[0]).max(b[3] - b[1]) > setup.tool.dia * 1.1 + 1e-6 {
                wide += 1;
            }
        }
        if wide > 0 {
            notes.push(
                Note::of_op(k, tr_nf(wide as u64, "⚠ {pre}{n} hole is wider than the {v} {un} tool and comes out at the tool's size. Use Bore to cut it to size.", "⚠ {pre}{n} holes are wider than the {v} {un} tool and come out at the tool's size. Use Bore to cut them to size.", &[("pre", &pre), ("v", &tool_width(&setup.tool, input.units)), ("un", &input.units.name())]))
                    .code(NoteCode::DrillHoleWider)
                    .setting(Setting::Tool)
                    .tool(ToolRole::Main, Some(&setup.tool.id))
                    .value("holes", wide as f64, Unit::Count)
                    .value("diameter", setup.tool.dia, Unit::Mm),
            );
        }
        if odd > 0 {
            notes.push(
                Note::of_op(
                    k,
                    tr_nf(
                        odd as u64,
                        "⚠ {pre}{n} shape is not a circle: only a hole is drilled at its centre.",
                        "⚠ {pre}{n} shapes are not circles: only a hole is drilled at the centre of each.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::DrillNonCircle)
                .setting(Setting::Shapes)
                .value("shapes", odd as f64, Unit::Count),
            );
        }
        if !setup.open.is_empty() {
            notes.push(open_skipped_note(k, &pre, setup.open.len()));
        }
        if holes.is_empty() {
            if setup.open.is_empty() {
                notes.push(no_toolpath_note(k, &pre, &setup.tool, input.units));
            }
            return Ok(PreparedState::new(notes, DrillPrep::Empty, 0));
        }
        let bytes = holes.len() * std::mem::size_of::<[f64; 2]>()
            + setup.zs.len() * std::mem::size_of::<f64>();
        Ok(PreparedState::new(
            notes,
            DrillPrep::Ready(Box::new(DrillReady {
                tool: setup.tool,
                geo: setup.geo,
                holes,
                zs: setup.zs,
                z0: setup.z0,
                sz: setup.sz,
                hop: drill.hop,
            })),
            bytes,
        ))
    }

    fn plan(
        &self,
        prepared: &DrillPrep,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let DrillPrep::Ready(ready) = prepared else {
            return Ok(Planned::empty(from));
        };
        let k = input.k;
        let (common, _) = settings(input.resolved()?)?;
        let places: Vec<Place> = ready.holes.iter().map(|&h| Place::point(h)).collect();
        let route = visit_order(&places, [from[0], from[1]], cancel)?;

        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, ready.sz);
        b.op_comment(op_header_comment(
            k,
            OpKind::Drill,
            &ready.tool,
            &ready.geo,
            input.units,
        ));
        for (idx, h) in route.into_iter().map(|i| ready.holes[i]).enumerate() {
            b.pn = 0;
            b.rapid(
                None,
                None,
                Some(if idx > 0 {
                    ready.z0 + ready.hop
                } else {
                    ready.sz
                }),
                MoveKind::Retract,
            );
            b.rapid(Some(h[0]), Some(h[1]), None, MoveKind::Approach);
            b.rapid(None, None, Some(ready.z0 + 1.0), MoveKind::Approach);
            for (i, &z) in ready.zs.iter().enumerate() {
                b.pn = (i + 1) as u32;
                b.feed(
                    None,
                    None,
                    Some(ready.z0 + z),
                    ready.tool.plunge,
                    MoveKind::Plunge,
                );
                if i + 1 < ready.zs.len() {
                    // peck: out of the hole to clear the chips, then back down to just above the bottom
                    b.rapid(None, None, Some(ready.z0 + 1.0), MoveKind::Retract);
                    b.rapid(None, None, Some(ready.z0 + z + 0.3), MoveKind::Approach);
                }
            }
            b.rapid(None, None, Some(ready.z0 + ready.hop), MoveKind::Retract);
        }
        b.rapid(None, None, Some(ready.sz), MoveKind::Retract);
        b.pause(common.pause.as_deref(), k, ready.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        Ok(Planned {
            path,
            tools: ResolvedTools::main(ready.tool.clone()),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

/// The common and Drill settings of a resolved Drill operation (its cutting settings are `prepare_cut`'s).
fn settings(op: &ResolvedOp) -> Result<(&CommonSettings, &DrillSettings), GenError> {
    let (_, d) = op.drill().ok_or_else(|| {
        GenError::internal(format!(
            "internal: no Drill settings for {}",
            op.common.op_kind
        ))
    })?;
    Ok((&op.common, d))
}

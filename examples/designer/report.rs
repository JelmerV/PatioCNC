//! Inspect one immutable snapshot. The part index and operation IDs stay attached to every finding.
use super::Result;
use patiocnc_core::{
    checks, machines, role::ToolRoles, shapes, sheets, Output, ProjectData, Units,
};
use serde_json::{json, Value};

fn finding(d: &ProjectData, item: checks::Finding) -> Value {
    json!({"kind":format!("{:?}",item.kind),"message":item.msg,
        "operation":item.op.and_then(|i| d.ops.get(i)).map(|o|o.id),
        "at_mm":item.mv.map(|_|item.at),"move_index":item.mv,"count":item.count})
}

/// One sheet's program. `elsewhere` says of each operation whether another sheet has it.
fn describe(whole: &ProjectData, part: &sheets::SheetOutput, elsewhere: &[bool]) -> Value {
    let (d, out, sheet): (&ProjectData, &Output, usize) = (&part.data, &part.out, part.index + 1);
    let mut time = vec![0.; d.ops.len()];
    let mut cuts = vec![0usize; d.ops.len()];
    let mut lowest = vec![0.0_f64; d.ops.len()];
    let mut previous_tool = None;
    let mut tool_changes = 0usize;
    for m in &out.moves {
        if m.op >= time.len() {
            continue;
        }
        time[m.op] += m.dt;
        if m.cut {
            if let Some(id) = ToolRoles::of(&d.ops[m.op].p).id(m.role) {
                if previous_tool.is_some_and(|last| last != id) {
                    tool_changes += 1;
                }
                previous_tool = Some(id);
            }
            cuts[m.op] += 1;
            lowest[m.op] = lowest[m.op].min(m.from[2]).min(m.to[2]);
        }
    }
    let mut ops = vec![];
    for (i, op) in d.ops.iter().enumerate() {
        if elsewhere[i] && !d.loops.iter().any(|l| d.op_cuts(op, l)) {
            continue;
        }
        let members = d
            .loops
            .iter()
            .filter(|l| d.op_cuts(op, l))
            .map(|l| l.id)
            .collect::<Vec<_>>();
        let tools = ToolRoles::of(&op.p)
            .ids()
            .map(|id| {
                let t = d.tools.iter().find(|t| t.id == id);
                json!({"id":id,"name":t.map(|t|&t.name),"diameter_mm":t.map(|t|t.dia),
                "default_pass_mm":t.map(|t|t.pd),
                "flute_mm":t.filter(|t|t.flute>0.).map(|t|t.flute),
                "stickout_mm":t.filter(|t|t.stick>0.).map(|t|t.stick)})
            })
            .collect::<Vec<_>>();
        ops.push(json!({"id":op.id,"name":op.name,"kind":op.p.kind.as_str(),
            "shape_ids":members,"tools":tools,"depth_mm":op.p.depth,"pass_override_mm":op.p.pass_depth,
            "cut_moves":cuts[i],"no_cut_moves":cuts[i]==0,"air":op.p.air,
            "deepest_below_top_mm":(cuts[i]>0).then_some(-lowest[i]),"move_minutes":time[i]}));
    }
    let contours = d
        .loops
        .iter()
        .map(|l| {
            json!({"id":l.id,"name":l.name,
        "bounds_mm":shapes::bbox(l),"closed":l.closed(),"hidden":d.shape_hidden(l)})
        })
        .collect::<Vec<_>>();
    let notes = out
        .notes
        .iter()
        .map(|n| {
            json!({"severity":format!("{:?}",n.level),
        "code":format!("{:?}",n.code),"message":n.text,
        "operation":n.op.and_then(|k|d.ops.get(k)).map(|o|o.id)})
        })
        .collect::<Vec<_>>();
    let findings = checks::run_sheet(whole, part.index, d, out)
        .into_iter()
        .map(|f| finding(d, f))
        .collect::<Vec<_>>();
    json!({"sheet":sheet,"name":d.stock.name,
        "stock_mm":[d.stock.w,d.stock.h,d.stock.t],"xy_zero":d.stock.zr,
        "z_zero":d.stock.zm,"z_height_mm":d.stock.zh,"clamps":d.clamps.len(),
        "tool_transitions":tool_changes,"estimated_minutes":out.time_min,"cut_length_mm":out.cut_len_mm,
        "contours":contours,"operations":ops,"notes":notes,"findings":findings})
}

pub fn inspect(
    d: &ProjectData,
    hash: &str,
    import: &[String],
    dest: Option<&std::path::Path>,
) -> Result<Value> {
    let stock_ok = |s: &patiocnc_core::model::Stock| {
        [s.w, s.h, s.t]
            .iter()
            .all(|mm| (0.1..=10_000.).contains(mm))
            && s.w.max(s.h) <= 20. * s.w.min(s.h)
    };
    if !stock_ok(&d.stock) || d.sheets.iter().any(|s| !stock_ok(&s.stock)) {
        return Err(
            "unsupported review stock: expected 0.1–10000 mm and aspect ratio at most 20".into(),
        );
    }
    for op in &d.ops {
        for id in ToolRoles::of(&op.p).ids() {
            if d.tools.iter().filter(|t| t.id == id).count() != 1 {
                return Err(format!(
                    "operation {}: missing or ambiguous tool {id}",
                    op.id.get()
                ));
            }
        }
    }
    let mut setup =
        vec!["Simulation only. Confirm machine, stock, tooling and workholding.".to_owned()];
    if d.machine.is_none() {
        setup.push("No machine snapshot. Preview uses core defaults.".into());
    }
    if let Some(message) = machines::old_machine_note(d) {
        return Err(message);
    }
    let generated = sheets::generate(d, Units::Metric)?;
    let mut reports = vec![];
    if let Some(dir) = dest {
        std::fs::create_dir(dir).map_err(|e| format!("need a new preview directory: {e}"))?;
    }
    for (index, part) in generated.iter().enumerate() {
        let data = &part.data;
        let elsewhere: Vec<bool> = (d.ops.iter())
            .map(|op| {
                (generated.iter().filter(|p| p.index != part.index))
                    .any(|p| p.data.loops.iter().any(|l| p.data.op_cuts(op, l)))
            })
            .collect();
        let mut report = describe(d, part, &elsewhere);
        if let Some(dir) = dest {
            report["views"] = super::preview::render(dir, index, data, &part.out)?;
        }
        reports.push(report);
    }
    let drawing = checks::drawing(d)
        .into_iter()
        .map(|f| finding(d, f))
        .collect::<Vec<_>>();
    Ok(
        json!({"sha256":hash,"machine":d.machine.as_ref().map(|m|&m.name),
        "setup":setup,"import_notes":import,"drawing_findings":drawing,"sheets":reports}),
    )
}

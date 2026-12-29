//! The same feeder for a workshop that has cut it before: what the maker set in their own copy, on the new shapes.
use patiocnc_core::commands;
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{OpParams, ProjectData, ProjectFile, Stock, Tool};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::blank_project;

/// Takes over the machine, the job settings, the tools of the same kind and size, the pass depths of operations with the same name,
/// how deep a V-carve may go, the thickness of the red wood, and the board if every part fits on it.
pub fn take_over(new: &mut ProjectData, yours: &ProjectData) {
    new.machine.clone_from(&yours.machine);
    new.job = yours.job.clone();
    let same = |a: &Tool, b: &Tool| {
        a.shape == b.shape && a.angle == b.angle && (a.shape == "vbit" || a.dia == b.dia)
    };
    let mut renamed = vec![];
    for t in &mut new.tools {
        if let Some(y) = yours.tools.iter().find(|y| same(t, y)) {
            renamed.push((t.id.clone(), y.id.clone()));
            *t = y.clone();
        }
    }
    let id = |old: &str| renamed.iter().find(|r| r.0 == old).map(|r| r.1.clone());
    for n in 0..new.ops.len() {
        let o = &mut new.ops[n];
        o.p.tool = id(&o.p.tool).unwrap_or_else(|| o.p.tool.clone());
        o.p.tool2 = o.p.tool2.take().map(|t| id(&t).unwrap_or(t));
        let Some(y) = yours
            .ops
            .iter()
            .find(|y| y.name == o.name && y.p.kind == o.p.kind)
        else {
            continue;
        };
        o.p.pass_depth = y.p.pass_depth;
        if o.p.kind == OpKind::VCarve {
            o.p.depth = y.p.depth;
        }
        let sheet =
            |d: &ProjectData, p: &OpParams| d.sheets.iter().position(|s| p.sheet == Some(s.id));
        if let (Some(k), Some(y)) = (sheet(new, &new.ops[n].p), sheet(yours, &y.p)) {
            new.sheets[k].stock.t = yours.sheets[y].stock.t;
        }
    }
    if yours.stock.w >= new.stock.w && yours.stock.h >= new.stock.h {
        // the sheet of the red wood makes room for it
        let board = Stock {
            w: yours.stock.w,
            h: yours.stock.h,
            ..new.stock.clone()
        };
        let mut doc = Document::new(
            ProjectFile {
                data: new.clone(),
                ..blank_project()
            },
            String::new(),
        );
        if commands::sheets::set_stock(&mut doc, ObjectId::NONE, board).is_ok() {
            new.clone_from(doc.data());
        }
    }
}

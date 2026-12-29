//! The drawing's own checks, made without a toolpath. With several sheets a finding about one of them has its number.
use super::{bounds, Finding, Kind};
use crate::i18n::{tr_f, tr_n, tr_nf};
use crate::model::ProjectData;
use crate::shapes::S;
use crate::sheets;

pub(super) fn inspect(d: &ProjectData) -> Vec<Finding> {
    // a Part placed only by skipped instances is not cut at all: said once per Part, before the expansion drops it. The groups in one
    // go with it: only what the drawing, or a Part that is cut, places itself counts
    let cut = crate::parts::cut_parts(d);
    let held = (d.parts.iter().filter(|p| cut.contains(&p.id))).flat_map(|p| &p.children);
    let placed: std::collections::HashSet<_> =
        d.instances.iter().chain(held).map(|i| i.part).collect();
    let all_skipped: Vec<&str> = d
        .parts
        .iter()
        .filter(|p| placed.contains(&p.id) && !cut.contains(&p.id))
        .map(|p| p.name.as_str())
        .collect();
    let skipped_finding = all_skipped.first().map(|name| Finding {
        sheet: None,
        remedy: None,
        kind: Kind::AllSkipped,
        op: None,
        mv: None,
        at: [0.0; 3],
        count: all_skipped.len(),
        clamps: vec![],
        msg: tr_nf(
            all_skipped.len() as u64,
            "The group {part} is set not to be cut, so nothing in it is cut.",
            "{n} groups (first {part}) are set not to be cut, so nothing in them is cut.",
            &[("part", name)],
        ),
    });
    // the shapes as they are cut: live-array copies and the shapes of placed Part instances count, skipped instances do not
    let cut = crate::expand::cutting(d);
    let d: &ProjectData = &cut;
    let mm = |l: &crate::model::LoopData| {
        l.pts
            .get(..2)
            .map_or([0.0; 3], |p| [p[0] as f64 / S, p[1] as f64 / S, 0.0])
    };
    let finding =
        |kind: Kind, op: Option<usize>, at: [f64; 3], count: usize, msg: String| Finding {
            sheet: None,
            remedy: None,
            kind,
            op,
            mv: None,
            at,
            count,
            msg,
            clamps: vec![],
        };
    // a line of text is one thing, as in the lists
    let seen = |shapes: &[usize]| d.unit_count_of(shapes.iter().map(|&i| &d.loops[i]));
    let mut out = Vec::new();
    let shapes = bounds::shapes_beside_sheets(d);
    let mut beside = sheets::Beside::relief(d);
    beside.shapes = seen(&shapes);
    if let Some(said) = beside.text() {
        let first = shapes.first().map(|&i| mm(&d.loops[i]));
        let relief = || d.relief.as_ref().map(|r| [r.x, r.y, 0.0]);
        let at = first.or_else(relief).unwrap_or_default();
        out.push(finding(Kind::BesideSheets, None, at, beside.count(), said));
    }
    let two = bounds::shapes_on_two_sheets(d);
    if let Some(&first) = two.first() {
        let n = seen(&two);
        out.push(finding(
            Kind::OnTwoSheets,
            None,
            mm(&d.loops[first]),
            n,
            tr_n(
                n as u64,
                "{n} shape lies on two sheets. It is cut only from the one with most of it.",
                "{n} shapes lie on two sheets. Each is cut only from the one with most of it.",
            ),
        ));
    }
    let on_sheet = |k: usize, mut f: Finding| {
        if sheets::several(d) {
            f.sheet = Some(k);
        }
        f
    };
    let outside = bounds::beyond_their_sheet(d);
    let machine = d.machine.clone().unwrap_or_default();
    let boards = sheets::all(d);
    for (k, _) in boards.iter().enumerate() {
        let here = outside.iter().filter(|(_, on)| *on == k);
        let here: Vec<usize> = here.map(|(i, _)| *i).collect();
        let Some(&first) = here.first() else {
            continue;
        };
        let n = seen(&here);
        let f = finding(
            Kind::OutsideStock,
            None,
            mm(&d.loops[first]),
            n,
            tr_n(
                n as u64,
                "{n} shape reaches beyond the stock. Move it, or use a larger stock.",
                "{n} shapes reach beyond the stock. Move them, or use a larger stock.",
            ),
        );
        out.push(on_sheet(k, f));
    }
    for (k, sheet) in boards.iter().enumerate() {
        if let Some(why) = bounds::too_large(sheet.stock, &machine) {
            let f = finding(Kind::StockExceedsMachine, None, [0.0; 3], 1, why);
            out.push(on_sheet(k, f));
        }
    }
    let unused: Vec<usize> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !d.ops.iter().any(|o| l.uses_operation(o.id)))
        .map(|(i, _)| i)
        .collect();
    if let Some(&first) = unused.first() {
        let n = seen(&unused);
        out.push(finding(
            Kind::NoOperation,
            None,
            mm(&d.loops[first]),
            n,
            tr_n(
                n as u64,
                "{n} shape has no operation, so it is not cut.",
                "{n} shapes have no operation, so they are not cut.",
            ),
        ));
    }
    for (k, o) in d.ops.iter().enumerate() {
        let mine: Vec<&crate::model::LoopData> =
            d.loops.iter().filter(|l| l.uses_operation(o.id)).collect();
        if mine.is_empty() {
            // a relief and a photo cut a model or a picture and never have shapes
            if o.p.kind.cuts_model() {
                continue;
            }
            out.push(finding(
                Kind::EmptyOperation,
                Some(k),
                [0.0; 3],
                1,
                tr_f("Operation {n} has no shapes.", &[("n", &(k + 1))]),
            ));
            continue;
        }
        // the generator skips open paths in every operation that does not take them as they are
        if o.p.kind.takes_open_shapes() {
            continue;
        }
        let open: Vec<&&crate::model::LoopData> = mine.iter().filter(|l| !l.closed()).collect();
        if let Some(first) = open.first() {
            out.push(finding(
                Kind::OpenContour,
                Some(k),
                mm(first),
                open.len(),
                tr_nf(
                    open.len() as u64,
                    "Operation {op}: {n} open shape is left out: only closed shapes are cut here. Close it, or cut it with Profile on the line.",
                    "Operation {op}: {n} open shapes are left out: only closed shapes are cut here. Close them, or cut them with Profile on the line.",
                    &[("op", &(k + 1))],
                ),
            ));
        }
    }
    out.extend(skipped_finding);
    out
}

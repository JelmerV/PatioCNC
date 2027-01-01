//! A box and its lid on two sheets of another thickness: one operation cuts the plates from both, right through each.
use super::{floor_to, make_box};
use crate::i18n::{tr, tr_f};
use crate::model::{Operation, ProjectData};
use crate::opkind::OpKind;
use crate::shapes;
use crate::sheets::layout;

pub(super) fn fill(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    let (spec, margin) = make_box(d, inches)?;
    d.stock.name = tr("Box").into();
    let Some(outline) = d.ops.first_mut() else {
        return Err(tr("The stock is too small for the sample box.").into());
    };
    outline.p.through = true;
    let (cut, tool) = (outline.id, outline.p.tool.clone());
    let dia = d.tools.iter().find(|t| t.id == tool).map_or(3.0, |t| t.dia);

    // the lid lies on half the thickness of the box
    let (big, small) = if inches { (6.35, 1.5875) } else { (5.0, 1.0) };
    let size = |side: f64| ((side + 2.0 * margin) / big - 1e-9).ceil() * big;
    let mut stock = d.stock.clone();
    stock.name = tr("Lid").into();
    (stock.w, stock.h) = (size(spec.w), size(spec.d));
    stock.t = floor_to(spec.t / 2.0, small).max(small);
    let (w, h, t) = (stock.w, stock.h, stock.t);
    let at = layout::room_for(d, w, h).map_err(|e| e.text())?;
    layout::add(d, stock, at, None).map_err(|e| e.text())?;

    // a hole to lift it by, before the lid comes loose
    let mut p = shapes::default_op_params(&tool);
    p.kind = OpKind::Pocket;
    p.depth = t;
    p.through = true;
    let hole = d.new_operation_id();
    d.ops.insert(
        0,
        Operation {
            name: tr("Finger hole").into(),
            id: hole,
            p,
        },
    );
    let [cx, cy] = [at[0] + w / 2.0, at[1] + h / 2.0];
    let [rx, ry] = [spec.w / 2.0, spec.d / 2.0];
    let r = (dia * 1.5).max(9.0).min(ry / 2.0);
    let lid = shapes::new_rect([cx - rx, cy - ry], [cx + rx, cy + ry], 0.0, Some(cut));
    d.loops.push(lid);
    d.loops.push(shapes::new_circle([cx, cy], r, Some(hole)));

    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    d.notes = tr_f("SAMPLE BOX ON TWO SHEETS
An open box of {t} material and a lid of {lid}: two boards, so two sheets in one project.

Sheets
1. \"Box\", {w} x {h}: the five plates of a finger-joint box.
2. \"Lid\", {lw} x {lh}: the lid with a finger hole.

Operations
1. Pocket: the finger hole, right through. It cuts nothing from the first sheet, so its row says so while that sheet is the active one.
2. Profile (outside): cuts the plates and the lid out, right through the sheet each lies on, with holding tabs.

Look around
- Click a sheet in the list at the left. The 3D preview, the G-code tab and the Summary are about that sheet; the Summary also has the time of all.
- Drag the lid beside the sheets: it is no longer cut, and the drawing and the Checks list say so. Undo puts it back.
- Export G-code lists a file for each sheet. Take the tick off a sheet to leave it out.

Before cutting for real
- Every sheet is a program of its own. Put the board on the machine, set X0 Y0 at its lower-left corner and Z0 on the bed under it, then start the file of that sheet.
- Check the thickness of both sheets in Job setup: the depths follow it, and the fingers are made for that of the box.
- Tick \"Air cut (run without cutting)\" in each operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.", &[("t", &u(spec.t)), ("lid", &u(t)), ("w", &u(d.stock.w)), ("h", &u(d.stock.h)), ("lw", &u(w)), ("lh", &u(h))]);
    Ok(())
}

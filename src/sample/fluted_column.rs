//! The fluted column: the flat face of a column with carved flutes that run out towards the capital, a woven band on the base and on
//! the capital, and the outline cut free. Its flutes are drawn one up, one down, and every second is flipped (`Flute::flip`).
use super::{floor_to, pick_flat};
use crate::flute::{self, Curve, Flute, Profile, Shape, Wave};
use crate::i18n::{tr, tr_f};
use crate::ids::{ObjectId, OperationId};
use crate::model::{Operation, ProjectData, Tool};
use crate::opkind::OpKind;
use crate::shapes;

/// The ball nose of the flutes: the widest up to 7 mm. A project without one gets those of the starter set (then `true`).
fn pick_ball(d: &mut ProjectData) -> Result<(Tool, bool), String> {
    let widest = |d: &ProjectData| {
        d.tools
            .iter()
            .filter(|t| t.shape == "ball" && t.dia > 0.0 && t.dia <= 7.0)
            .max_by(|a, b| a.dia.total_cmp(&b.dia))
            .cloned()
    };
    if let Some(t) = widest(d) {
        return Ok((t, false));
    }
    let starter = crate::setup::starter_tools(crate::setup::ToolChoice {
        ball: true,
        ..Default::default()
    });
    d.tools
        .extend(starter.into_iter().filter(|t| t.shape == "ball"));
    let t = widest(d).ok_or(tr("There is no ball nose in the tool list."))?;
    Ok((t, true))
}

fn add_op(
    d: &mut ProjectData,
    name: &str,
    kind: OpKind,
    depth: f64,
    tool: &Tool,
    flute: Option<Flute>,
) -> OperationId {
    let mut p = shapes::default_op_params(&tool.id);
    p.kind = kind;
    p.depth = depth;
    p.tabs = kind == OpKind::Outside;
    p.flute = flute;
    let id = d.new_operation_id();
    d.ops.push(Operation {
        name: name.into(),
        id,
        p,
    });
    id
}

/// Draws a path and gives its id.
fn draw(
    d: &mut ProjectData,
    pts: &[[f64; 2]],
    closed: bool,
    op: OperationId,
) -> Result<ObjectId, String> {
    let mut l = shapes::new_poly(pts, closed, Some(op))
        .ok_or(tr("The machine is too small for the fluted column."))?;
    l.id = crate::ids::fresh(d);
    let id = l.id;
    d.loops.push(l);
    Ok(id)
}

pub(super) fn fill(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    let (mx, my, mz) = d
        .machine
        .as_ref()
        .map_or((300.0, 200.0, 60.0), |m| (m.x, m.y, m.z));
    // the widest flat end mill up to 6.5 mm reaches through the stock, else any flat one and a stock it reaches through
    let flat = d
        .tools
        .iter()
        .filter(|t| t.shape == "flat" && t.dia > 0.0 && t.dia <= 6.5)
        .max_by(|a, b| a.dia.total_cmp(&b.dia))
        .or_else(|| pick_flat(&d.tools))
        .ok_or(tr("There is no flat end mill in the tool list."))?
        .clone();
    let (ball, added) = pick_ball(d)?;
    let (big, small) = if inches { (6.35, 1.5875) } else { (5.0, 1.0) };
    d.stock.w = floor_to(mx.min(260.0).min(mx * 0.9), big).max(big * 12.0);
    d.stock.h = floor_to(my.min(110.0).min(my * 0.9), big).max(big * 10.0);
    let reach = (flat.dia * 3.0)
        .min(if inches { 12.7 } else { 12.0 })
        .max(small * 3.0);
    d.stock.t = floor_to((mz * 0.4).min(reach), small);
    // a machine that takes no such piece, or one too thin to leave tabs in, has no room for the column
    if d.stock.w > mx || d.stock.h > my || d.stock.t < small * 3.0 {
        return Err(tr("The machine is too small for the fluted column.").into());
    }
    // the column lies along X with its base at the left; round it there is room for the cutter that cuts it free
    let edge = floor_to(flat.dia + 5.0, small).max(small * 4.0);
    let (x0, x1) = (edge, d.stock.w - edge);
    let (y0, y1) = (edge, d.stock.h - edge);
    let block = floor_to((x1 - x0) * 0.14, small);
    let step = floor_to((y1 - y0) * 0.1, small).max(small * 2.0);
    let (sx0, sx1) = (x0 + block, x1 - block);
    let (sy0, sy1) = (y0 + step, y1 - step);
    // an odd number of flutes, with a flat rib of at least a third of the tool between two
    let shaft = sy1 - sy0;
    let n = ((shaft / (ball.dia * 1.35)) as usize).clamp(1, 7);
    let n = if n.is_multiple_of(2) { n - 1 } else { n };
    let depth = floor_to((ball.dia * 0.4).min(d.stock.t * 0.4), small / 2.0).max(small / 2.0);
    let run = (sx1 - sx0) - ball.dia * 2.0;
    if run < ball.dia * 4.0 || shaft < ball.dia * 1.5 {
        return Err(tr("The machine is too small for the fluted column.").into());
    }

    d.ops.clear();
    d.loops.clear();
    d.groups.clear();
    d.oid = 0;
    let long = floor_to(run * 0.4, big).max(big);
    let short = floor_to(ball.dia, small).max(small);
    let flutes = add_op(
        d,
        tr("Column flutes"),
        OpKind::Flute,
        depth,
        &ball,
        Some(Flute {
            profile: Profile::Taper {
                inl: long,
                out: short,
                curve: Curve::Smooth,
            },
            ..Flute::default()
        }),
    );
    let band_depth = (depth * 0.5).max(small / 2.0);
    let wave = Wave {
        shape: Shape::Sine,
        amp: floor_to(block * 0.2, small / 2.0).max(small / 2.0),
        len: floor_to((y1 - y0) / 5.0, small).max(small * 4.0),
        phase: 0.0,
    };
    let bands = add_op(
        d,
        tr("Woven bands"),
        OpKind::Flute,
        band_depth,
        &ball,
        Some(Flute {
            profile: Profile::Constant,
            side: Some(wave),
            ..Flute::default()
        }),
    );
    let t = d.stock.t;
    let cutout = add_op(d, tr("Column cutout"), OpKind::Outside, t, &flat, None);

    // drawn one from the capital to the base and the next back again; the second kind would come in at the base
    let mut turned = vec![];
    for i in 0..n {
        let y = sy0 + shaft * (i as f64 + 0.5) / n as f64;
        let (a, b) = ([sx1 - ball.dia, y], [sx0 + ball.dia, y]);
        if i % 2 == 0 {
            draw(d, &[a, b], false, flutes)?;
        } else {
            turned.push(draw(d, &[b, a], false, flutes)?);
        }
    }
    if let Some(f) = d.ops[0].p.flute.as_mut() {
        f.toggle_flip(&turned);
    }
    let inset = ball.dia.max(step * 0.5);
    for x in [x0 + block / 2.0, x1 - block / 2.0] {
        draw(d, &[[x, y0 + inset], [x, y1 - inset]], false, bands)?;
    }
    let outline = [
        [x0, y0],
        [sx0, y0],
        [sx0, sy0],
        [sx1, sy0],
        [sx1, y0],
        [x1, y0],
        [x1, y1],
        [sx1, y1],
        [sx1, sy1],
        [sx0, sy1],
        [sx0, y1],
        [x0, y1],
    ];
    draw(d, &outline, true, cutout)?;
    d.act = Some(flutes);

    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    let width = flute::cut_radius(&ball, depth) * 2.0;
    d.notes = tr_f("SAMPLE FLUTED COLUMN
The flat face of a column, {cw} x {ch}, on a piece of stock {sw} x {sh} x {st}. It lies on its side: the base is at the left and the capital at the right.

Operations
1. Column flutes: the {ball} carves {n} grooves, {depth} deep and {width} wide. Each comes in over {long} at the capital, where it runs out to nothing, and ends in a short slope of {short} at the base.
2. Woven bands: the same tool follows one line on the base and one on the capital, and weaves {amp} to either side of it.
3. Column cutout: the {flat} cuts the column free, leaving 4 small holding tabs so it stays in place.

Look around
- The flutes are drawn back and forth, one towards the base and the next towards the capital. A path comes in where it starts, so every second one is flipped to run out at the capital too: open the Column flutes operation, select a groove and press Flip selected paths to see it come in at the other end.
- The In tags on the drawing mark the end each flute comes in at.
- Open Woven bands and change the pattern under Advanced options: the drawing shows the woven line at once, before the toolpath is ready.

Before cutting for real
{added}- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in each operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- Check the Estimated time and the warnings bar under the view tabs, then Export the G-code from the File menu.", &[("cw", &u(x1 - x0)), ("ch", &u(y1 - y0)), ("sw", &u(d.stock.w)), ("sh", &u(d.stock.h)), ("st", &u(d.stock.t)), ("ball", &ball.name), ("flat", &flat.name), ("n", &n), ("depth", &u(depth)), ("width", &u(width)), ("long", &u(long)), ("short", &u(short)), ("amp", &u(wave.amp)), ("added", &if added { tr("- The ball nose bits of this sample (1/8 and 1/4 inch) were not in your tool list, so they were added to this project: check their feeds and speeds against your own bits.\n") } else { "" })]);
    Ok(())
}

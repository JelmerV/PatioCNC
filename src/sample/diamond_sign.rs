//! The showcase sign, with carved diamond recesses and a negative-space PatioCNC inlay.

use crate::i18n::tr;
use crate::ids::OperationId;
use crate::model::{LoopData, Operation, PlugPiece, ProjectData};
use crate::opkind::OpKind;
use crate::toolpath::ToolGeo;
use crate::{clip, pieces, shapes, svg};

const STOCK_W: f64 = 250.0;
const STOCK_H: f64 = 160.0;
const STOCK_T: f64 = 12.0;
const CENTER: [f64; 2] = [STOCK_W / 2.0, STOCK_H / 2.0];

pub(super) fn fill(d: &mut ProjectData) -> Result<(), String> {
    if let Some(machine) = &d.machine {
        if machine.x < STOCK_W || machine.y < STOCK_H || machine.z < STOCK_T + d.job.safe {
            return Err(tr("The diamond inlay sign needs a work area of 250 x 160 mm and Z travel for 12 mm of stock plus the safe height.").into());
        }
    }
    let flat = d
        .tools
        .iter()
        .filter(|t| t.shape == "flat" && t.dia > 0.0 && t.dia <= 6.0)
        .min_by(|a, b| (a.dia - 3.175).abs().total_cmp(&(b.dia - 3.175).abs()))
        .ok_or(tr(
            "The diamond inlay sign needs a flat end mill 6 mm or smaller.",
        ))?
        .id
        .clone();
    let vbit = d
        .tools
        .iter()
        .filter(|t| t.shape == "vbit" && t.dia > 0.0)
        .min_by(|a, b| (a.angle - 60.0).abs().total_cmp(&(b.angle - 60.0).abs()))
        .ok_or(tr("There is no V-bit in the tool list."))?;
    let v_profile = ToolGeo::new(vbit);
    // Leave room between the P and the triangular island at the bottom of the inlay.
    let inlay_depth = 2.5_f64.min(1.5 / v_profile.tn).min(v_profile.z_full);
    let pattern_depth = 5.2_f64.min(v_profile.z_full);
    let vbit = vbit.id.clone();
    let logo = svg::import(include_bytes!("../../assets/brand/patiocnc-mark.svg"))?;
    let scale = 48.0 / logo.height_mm;
    let mut mark = logo.loops;
    for outline in &mut mark {
        shapes::scale_about(outline, 0.0, 0.0, scale, scale);
        shapes::translate(
            outline,
            CENTER[0] - logo.width_mm * scale / 2.0,
            CENTER[1] - 24.0,
        );
    }

    d.stock.w = STOCK_W;
    d.stock.h = STOCK_H;
    d.stock.t = STOCK_T;
    d.stock.mat = "darkwood".into();
    d.ops.clear();
    d.loops.clear();
    d.groups.clear();
    d.oid = 0;

    let border = add_op(d, tr("Border and medallion"), OpKind::Online, 0.75, &vbit).id;
    d.loops.push(shapes::new_rect(
        [22.0, 22.0],
        [228.0, 138.0],
        9.0,
        Some(border),
    ));
    d.loops.push(shapes::new_ellipse(
        [80.0, 41.0],
        [170.0, 119.0],
        Some(border),
    ));
    let pattern = add_op(
        d,
        tr("Diamond recesses"),
        OpKind::VCarve,
        pattern_depth,
        &vbit,
    )
    .id;
    d.loops.extend(diamonds(pattern));

    let first_mark = d.loops.len();
    // Even-odd fill makes the colored artwork islands and the rounded white counter a pocket.
    d.loops
        .push(shapes::new_ellipse([83.0, 44.0], [167.0, 116.0], None));
    d.loops.extend(mark);
    crate::ids::normalize(d);
    let selected = d.loops[first_mark..].iter().map(|l| l.id.get()).collect();
    let first_inlay_op = d.ops.len();
    shapes::add_inlay(d, &selected);
    let pocket = d.ops[first_inlay_op].id;
    let plug = d.ops[first_inlay_op + 1].id;
    for (op, name) in d.ops[first_inlay_op..]
        .iter_mut()
        .zip([tr("Logo inlay pocket"), tr("Mirrored logo plugs")])
    {
        op.name = name.into();
        op.p.depth = inlay_depth;
        op.p.tool.clone_from(&vbit);
        op.p.tool2 = Some(flat.clone());
    }
    let piece = PlugPiece {
        w: 114.0,
        h: 102.0,
        t: 6.0,
        ..pieces::default_piece(&d.stock)
    };
    let [dx, dy] = [piece.w / 2.0 - CENTER[0], piece.h / 2.0 - CENTER[1]];
    shapes::put_plug_on_piece(d, pocket, plug, Some(piece));
    for outline in d.loops.iter_mut().filter(|l| l.uses_operation(plug)) {
        shapes::translate(outline, dx, dy);
    }

    let profile = add_op(d, tr("Sign cutout"), OpKind::Outside, STOCK_T, &flat);
    profile.p.tabs = true;
    let profile = profile.id;
    d.loops.push(shapes::new_rect(
        [15.0, 15.0],
        [235.0, 145.0],
        16.0,
        Some(profile),
    ));
    d.act = Some(pattern);
    d.notes = tr("DIAMOND INLAY SIGN
A 220 × 130 mm sign in dark wood, with a light wood inlay that fills the white areas of the PatioCNC medallion.

1. Border and medallion: a V-bit traces the narrow frame and the oval around the logo.
2. Diamond recesses: the V-bit carves inside closed diamonds that deepen toward their centers. Narrow ribs separate the facets, and the pattern is clipped around the oval.
3. Logo inlay pocket: the oval background and the rounded counter inside the P receive the light wood. The P and triangular accent stay in the dark stock. The flat end mill clears the wider areas.
4. Mirrored logo plugs: cut these from the separate 6 mm light wood blank. Export produces a main program and a plug program.
5. Sign cutout: the flat end mill profiles the outside, leaving four holding tabs.

Set XY zero at the lower-left corner and Z zero on top of each blank. Secure the light blank so both plugs stay held when cut free. Flip and dry-fit the plugs, then glue them into the pocket and sand the inlay flush before freeing the sign from its tabs.").into();
    Ok(())
}

fn add_op<'a>(
    d: &'a mut ProjectData,
    name: &str,
    kind: OpKind,
    depth: f64,
    tool: &str,
) -> &'a mut Operation {
    let mut p = shapes::default_op_params(tool);
    p.kind = kind;
    p.depth = depth;
    let id = d.new_operation_id();
    let index = d.ops.len();
    d.ops.push(Operation {
        name: name.into(),
        id,
        p,
    });
    &mut d.ops[index]
}

fn diamonds(op: OperationId) -> Vec<LoopData> {
    // The reference uses 30 × 45 mm diamonds and pitches about 20% larger.
    // Scale both dimensions by 24% for the sign and stagger every other row.
    const HALF_W_UM: i64 = 3_600;
    const HALF_H_UM: i64 = 5_400;
    const PITCH_X_UM: i64 = 8_640;
    const ROW_PITCH_UM: i64 = 6_480;
    let [cx, cy] = CENTER.map(|mm| (mm * 1_000.0) as i64);
    let mut cells = Vec::new();
    for row in -9_i64..=9 {
        let y = cy + row * ROW_PITCH_UM;
        let shift = row.rem_euclid(2) * PITCH_X_UM / 2;
        for col in -12..=12 {
            let x = cx + col * PITCH_X_UM + shift;
            cells.push(vec![
                [x + HALF_W_UM, y],
                [x, y + HALF_H_UM],
                [x - HALF_W_UM, y],
                [x, y - HALF_H_UM],
            ]);
        }
    }
    let field = shapes::new_rect([29.0, 26.0], [221.0, 134.0], 5.0, None);
    let keepout = shapes::new_ellipse([77.0, 38.0], [173.0, 122.0], None);
    let field = clip::boolean(
        clip::BoolKind::Difference,
        &[field.path()],
        &[keepout.path()],
    );
    clip::boolean(clip::BoolKind::Intersect, &cells, &field)
        .iter()
        .filter(|cell| clip::area(cell) > 3_000_000.0) // leave tiny edge slivers as stock
        .filter_map(|cell| {
            let points: Vec<_> = cell
                .iter()
                .map(|p| p.map(|um| um as f64 / 1_000.0))
                .collect();
            shapes::new_poly(&points, true, Some(op))
        })
        .collect()
}

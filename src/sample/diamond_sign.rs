//! The showcase sign, with carved diamond recesses and a negative-space PatioCNC inlay.

use crate::i18n::tr;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData, Stock};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::linked::{self, Feature};
use crate::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};
use crate::shapes::{LinkedOffset, OffsetSide};
use crate::toolpath::ToolGeo;
use crate::{shapes, svg};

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

    let cutout = add_shape(d, shapes::new_rect([23.0, 20.0], [227.0, 140.0], 7.0, None));
    let medallion = add_shape(d, shapes::new_circle(CENTER, 39.0, None));
    let border = add_op(d, tr("Border and medallion"), OpKind::Online, 0.75, &vbit).id;
    let frame = offset(d, cutout, OffsetSide::Inside, 3.0, Some(border))?;
    let ring = offset(d, medallion, OffsetSide::Outside, 3.0, Some(border))?;
    let field = offset(d, frame, OffsetSide::Inside, 3.0, None)?;
    let keepout = offset(d, ring, OffsetSide::Outside, 3.0, None)?;
    let pattern = add_op(
        d,
        tr("Diamond recesses"),
        OpKind::VCarve,
        pattern_depth,
        &vbit,
    )
    .id;
    let tile = diamond_tile(d, field, keepout)?;
    shapes::assign_to_op(&mut d.loops, &tile, Some(pattern));

    // Even-odd fill makes the colored artwork islands and the rounded white counter a pocket.
    let selection = std::iter::once(medallion)
        .chain(mark.into_iter().map(|outline| add_shape(d, outline)))
        .collect();
    let first_inlay_op = d.ops.len();
    let plug_shapes = linked::add_inlay(d, &selection, None)?;
    for (op, name) in d.ops[first_inlay_op..]
        .iter_mut()
        .zip([tr("Logo inlay pocket"), tr("Mirrored logo plugs")])
    {
        op.name = name.into();
        op.p.depth = inlay_depth;
        op.p.tool.clone_from(&vbit);
        op.p.tool2 = Some(flat.clone());
    }
    // the plugs' own sheet, just large enough for them: the inlay made one the size of the sign
    let board = d.ops[first_inlay_op + 1].p.sheet;
    let board = (board.and_then(|id| d.sheets.iter_mut().find(|s| s.id == id)))
        .ok_or(tr("There is no such sheet."))?;
    board.stock = Stock {
        w: 114.0,
        h: 102.0,
        t: 6.0,
        ..board.stock.clone()
    };
    let center = [board.stock.w / 2.0, board.stock.h / 2.0];
    let (group, feature) =
        linked::selected(d, &plug_shapes).ok_or(tr("The linked feature no longer exists."))?;
    let mut feature = feature.clone();
    if let Feature::InlayPlug { center_mm, .. } = &mut feature {
        *center_mm = center;
    }
    linked::put(d, Some(group), feature, None)?;

    let profile = add_op(d, tr("Sign cutout"), OpKind::Outside, STOCK_T, &flat);
    profile.p.tabs = true;
    let profile = profile.id;
    shapes::assign_to_op(&mut d.loops, &[cutout].into_iter().collect(), Some(profile));
    d.act = Some(pattern);
    d.notes = tr("DIAMOND INLAY SIGN
A 204 × 120 mm sign in dark wood, with a light wood inlay that fills the white areas of the PatioCNC medallion.

1. Border and medallion: a V-bit traces the frame 3 mm inside the cutout and the ring 3 mm outside the circular logo pocket.
2. Diamond recesses: the V-bit carves inside closed diamonds that deepen toward their centers. Narrow ribs separate the facets, and the live Tile Fill stops 3 mm inside the frame and 3 mm outside the ring. Select a diamond and use Edit Feature to see the tile settings.
3. Logo inlay pocket: the circular background and the rounded counter inside the P receive the light wood. The P and triangular accent stay in the dark stock. The flat end mill clears the wider areas.
4. Mirrored logo plugs: the linked plugs update with the pocket. Cut them from the second sheet, 6 mm light wood. Export produces a program for each sheet.
5. Sign cutout: the flat end mill profiles the outside, leaving four holding tabs.

Measure both blanks and enter their thickness: Job setup has that of the dark one, the plug operation that of the light one. Set XY zero at the lower-left corner of each blank and Z zero on the bed under it. Secure the light blank so both plugs stay held when cut free. Flip and dry-fit the plugs, then glue them into the pocket and sand the inlay flush before freeing the sign from its tabs.").into();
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

fn add_shape(d: &mut ProjectData, mut outline: LoopData) -> ObjectId {
    let id = crate::ids::fresh(d);
    outline.id = id;
    d.loops.push(outline);
    id
}

fn offset(
    d: &mut ProjectData,
    source: ObjectId,
    side: OffsetSide,
    distance_mm: f64,
    op: Option<OperationId>,
) -> Result<ObjectId, String> {
    let feature = Feature::Offset {
        offset: LinkedOffset {
            source,
            distance_mm,
            side,
        },
    };
    let result = linked::put(d, None, feature, None)?;
    shapes::assign_to_op(&mut d.loops, &result, op);
    result
        .first()
        .copied()
        .ok_or_else(|| tr("The linked feature has no resulting outlines.").into())
}

fn diamond_tile(
    d: &mut ProjectData,
    boundary: ObjectId,
    keepout: ObjectId,
) -> Result<Selection, String> {
    // Two staggered 7.2 × 10.8 mm diamonds reproduce the reference's 2:3 proportions.
    // Keep the editable master in the scrap beside the sign and anchor its repeats at the medallion center.
    let origin = [10.0, 80.0];
    let diamonds = [origin, [14.32, 86.48]];
    let sources = diamonds
        .into_iter()
        .map(|[x, y]| {
            let points = [[x + 3.6, y], [x, y + 5.4], [x - 3.6, y], [x, y - 5.4]];
            shapes::new_poly(&points, true, None)
                .map(|outline| add_shape(d, outline))
                .ok_or(tr("Could not fill the diamond field."))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fill = TileFill {
        boundary,
        keep_outs: vec![keepout],
        pattern: Pattern::Custom {
            shapes: sources,
            origin_mm: origin,
            size_mm: [8.64, 12.96],
        },
        offset_mm: [0.0; 2],
        rotation_deg: 0.0,
        edges: EdgeTreatment::Trim { min_area_mm2: 3.0 },
    };
    Ok(linked::put(d, None, Feature::Tile { fill }, None)?)
}

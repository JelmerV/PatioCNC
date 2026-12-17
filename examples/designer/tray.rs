//! Dimension chain from the designer walkthrough. All coordinates here are stock millimetres.
use patiocnc_core::{
    document::{Document, Draft},
    model::{LoopData, Operation},
    opkind::OpKind,
    shapes,
};

const X: f64 = 15.;
const Y: f64 = 20.;
const HEIGHT: f64 = 140.;
const RIM: f64 = 10.;
const DIVIDER: f64 = 8.;
const PHONE: f64 = 160. + 2. * 3.;
const NAMES: [&str; 3] = ["Outline", "Phone", "Keys"];

fn layout(width: u16) -> Result<[LoopData; 3], String> {
    let w = f64::from(width);
    let phone_right = X + RIM + PHONE;
    let key_left = phone_right + DIVIDER;
    if X + w - RIM - key_left < 44. || w > 270. {
        return Err("expected 238..270 mm to keep key clearance and blank margins".into());
    }
    let right = X + w;
    let top = Y + HEIGHT;
    let mut shapes = [
        shapes::new_rect([X, Y], [right, top], 20., None),
        shapes::new_rect([X + RIM, Y + RIM], [phone_right, top - RIM], 10., None),
        shapes::new_rect([key_left, Y + RIM], [right - RIM, top - RIM], 10., None),
    ];
    for (shape, name) in shapes.iter_mut().zip(NAMES) {
        shape.name = name.into();
    }
    Ok(shapes)
}

pub fn create(width: u16) -> Result<Document, String> {
    let mut doc = Document::new(shapes::blank_project(), String::new());
    let mut draft = Draft::new(doc.data());
    let tool = draft
        .tools()
        .iter()
        .find(|t| t.shape == "flat" && t.dia == 6.)
        .ok_or("starter library needs a 6 mm flat end mill")?
        .id
        .clone();
    let stock = draft.stock_mut();
    (stock.w, stock.h, stock.t) = (300., 180., 18.);
    stock.mat = "darkwood".into();
    *draft.notes_mut() = "Walnut organizer study. Starter tooling and nominal stock only. Confirm machine, actual stock, cutter reach, settings, tabs and workholding before machining.".into();
    let pocket = draft.new_operation_id();
    let outside = draft.new_operation_id();
    for (id, name, kind, depth) in [
        (pocket, "Pocket phone and keys", OpKind::Pocket, 8.),
        (outside, "Profile organizer", OpKind::Outside, 18.),
    ] {
        let mut p = shapes::default_op_params(&tool);
        p.kind = kind;
        p.depth = depth;
        p.tabs = kind == OpKind::Outside;
        draft.ops_mut().push(Operation {
            id,
            name: name.into(),
            p,
        });
    }
    *draft.act_mut() = Some(pocket);
    for (mut shape, op) in layout(width)?.into_iter().zip([outside, pocket, pocket]) {
        shape.id = draft.new_object_id();
        shape.add_operation(op);
        draft.loops_mut().push(shape);
    }
    doc.apply(Some("Build organizer"), draft.finish())
        .map_err(|e| e.to_string())?;
    Ok(doc)
}

// Narrow edit contract. Reject changed contours instead of replacing a user's drawing.
pub fn resize(doc: &mut Document, width: u16) -> Result<(), String> {
    let d = doc.data();
    let [pocket, outside] = d.ops.as_slice() else {
        return Err("expected two tray operations".into());
    };
    if d.loops.len() != 3
        || !d.parts.is_empty()
        || !d.arrays.is_empty()
        || !d.groups.is_empty()
        || !d.clamps.is_empty()
        || d.relief.is_some()
        || !d.layers.is_empty()
        || (d.stock.w, d.stock.h, d.stock.t) != (300., 180., 18.)
        || pocket.p.kind != OpKind::Pocket
        || outside.p.kind != OpKind::Outside
        || outside.p.tab_pts.is_some()
        || d.ops.iter().any(|op| !op.p.layers.is_empty())
    {
        return Err("resize requires the original tray layout and automatic tabs".into());
    }
    let bounds = d
        .loops
        .iter()
        .find(|l| l.name == NAMES[0])
        .and_then(shapes::bbox)
        .ok_or("missing outline")?;
    let old = layout((bounds[2] - bounds[0]).round() as u16)?;
    let mut draft = Draft::new(d);
    for ((mut expected, new), op) in old
        .into_iter()
        .zip(layout(width)?)
        .zip([outside, pocket, pocket])
    {
        let mut matches = draft
            .loops_mut()
            .iter_mut()
            .filter(|l| l.name == new.name);
        let shape = matches.next().ok_or("missing tray contour")?;
        expected.id = shape.id;
        expected.add_operation(op.id);
        if matches.next().is_some() || *shape != expected {
            return Err(format!("ambiguous or modified contour: {}", expected.name));
        }
        shape.pts = new.pts;
    }
    doc.apply(Some("Resize organizer"), draft.finish())
        .map_err(|e| e.to_string())?;
    Ok(())
}

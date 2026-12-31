//! The built-in projects in Generate → Sample projects. Each includes notes on its design and operations.
mod diamond_sign;
mod fluted_column;
mod two_sheets;

use crate::i18n::{tr, tr_f};
use crate::ids::OperationId;
use crate::linetext::line_text_loops;
use crate::model::{Operation, ProjectData, ShapeGroup, TextSpec, Tool};
use crate::opkind::OpKind;
use crate::shapes;
use crate::text::{Align, TextStyle};

fn floor_to(v: f64, step: f64) -> f64 {
    (v / step).floor() * step
}

/// The flat cutter for the plate: the one closest to 1/8″ (3.175 mm) between 2 and 6 mm, else any flat one.
fn pick_flat(tools: &[Tool]) -> Option<&Tool> {
    let flats = || tools.iter().filter(|t| t.shape == "flat");
    flats()
        .filter(|t| (2.0..=6.0).contains(&t.dia))
        .min_by(|a, b| (a.dia - 3.175).abs().total_cmp(&(b.dia - 3.175).abs()))
        .or_else(|| flats().next())
}

/// The lettering tool: a V-bit or engraving bit when there is one, else the smallest flat cutter.
fn pick_engraver(tools: &[Tool]) -> Option<&Tool> {
    tools
        .iter()
        .find(|t| t.shape == "engrave")
        .or_else(|| tools.iter().find(|t| t.shape == "vbit"))
        .or_else(|| {
            tools
                .iter()
                .filter(|t| t.shape == "flat")
                .min_by(|a, b| a.dia.total_cmp(&b.dia))
        })
}

/// Fills `d` (a new project that already has its machine and tools) with the sample. Sizes follow the machine's work area and
/// travel, rounded to round numbers in the display units. Returns an error when there is no cutter to use.
pub fn fill(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    let (mx, my, mz) = d
        .machine
        .as_ref()
        .map(|m| (m.x, m.y, m.z))
        .unwrap_or((300.0, 200.0, 60.0));
    let flat = pick_flat(&d.tools)
        .ok_or(tr("There is no flat end mill in the tool list."))?
        .clone();
    let engr = pick_engraver(&d.tools).unwrap_or(&flat).clone();
    // round numbers: whole 5 mm / quarter inches for sizes, whole mm / sixteenths for the thickness
    let (big, small) = if inches { (6.35, 1.5875) } else { (5.0, 1.0) };
    d.stock.w = floor_to(mx.min(200.0).min(mx * 0.9), big).max(big * 4.0);
    d.stock.h = floor_to(my.min(150.0).min(my * 0.9), big).max(big * 3.0);
    d.stock.t = floor_to((mz * 0.4).min(if inches { 12.7 } else { 12.0 }), small).max(small * 2.0);
    let w = floor_to((d.stock.w * 0.6).min(100.0), big).max(big * 2.0);
    let h = floor_to((w * 0.6).min(d.stock.h * 0.6), big).max(big);
    let (x0, y0) = ((d.stock.w - w) / 2.0, (d.stock.h - h) / 2.0);
    let r = (h * 0.2).min(10.0);
    let inset = (h * 0.15).max(flat.dia * 1.5);
    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    d.notes = tr_f("SAMPLE NAME PLATE
This project was made for your machine and tools: a plate of {pw} x {ph} on a piece of stock {sw} x {sh} x {st}.

Operations
1. Profile (outside): cuts the plate out, all the way through, leaving 4 small holding tabs so it stays in place.
2. Pocket: a shallow recess in the plate.
3. On line: engraves \"PatioCNC\" into the floor of the recess, along the lines of the letters.

Look around
- Press the Play button at the bottom to see the stock being cut.
- Click an operation to see its shapes; change the depth, the pass depth or the tool and watch the toolpath follow.
- Change the lettering: select the text in Design and press \"Edit text\".

Before cutting for real
- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in each operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- Check the Estimated time and the Checks list in the header, then Export the G-code from the File menu.", &[("pw", &u(w)), ("ph", &u(h)), ("sw", &u(d.stock.w)), ("sh", &u(d.stock.h)), ("st", &u(d.stock.t))]);
    // the operations: cut-out with tabs, a shallow recess, the lettering
    d.ops.clear();
    d.loops.clear();
    d.groups.clear();
    d.oid = 0;
    let op = |d: &mut ProjectData, kind: OpKind, depth: f64, tool: &Tool, tabs: bool| {
        let mut p = shapes::default_op_params(&tool.id);
        p.kind = kind;
        p.depth = depth;
        p.tabs = tabs;
        if kind != OpKind::Online {
            p.pass_depth = Some(d.stock.t / 6.0);
        } // a short first run
        let id = d.new_operation_id();
        d.ops.push(Operation {
            name: String::new(),
            id,
            p,
        });
        d.act = Some(id);
    };
    op(d, OpKind::Outside, d.stock.t, &flat, true);
    let recess = (d.stock.t * 0.2).clamp(0.5, 2.0);
    op(d, OpKind::Pocket, recess, &flat, false);
    // the lettering sits on the floor of the recess, so its depth is measured from the top of the stock: the recess plus 1 mm
    op(
        d,
        OpKind::Online,
        (recess + 1.0).min(d.stock.t),
        &engr,
        false,
    );
    d.loops.push(shapes::new_rect(
        [x0, y0],
        [x0 + w, y0 + h],
        r,
        OperationId::from_wire(1),
    ));
    let (px0, py0, px1, py1) = (x0 + inset, y0 + inset, x0 + w - inset, y0 + h - inset);
    if px1 - px0 > flat.dia * 2.0 && py1 - py0 > flat.dia * 2.0 {
        d.loops.push(shapes::new_rect(
            [px0, py0],
            [px1, py1],
            0.0,
            OperationId::from_wire(2),
        ));
    }
    // the lettering: as large as the recess allows, centred
    let text = "PatioCNC";
    let probe = line_text_loops(
        "futural",
        text,
        TextStyle::plain(10.0, 0.0, Align::Center),
        [0.0, 0.0],
        OperationId::from_wire(3),
    )?;
    if let Some(b) = shapes::bbox_many(probe.iter()) {
        let k = ((px1 - px0) * 0.8 / (b[2] - b[0]).max(1e-6))
            .min((py1 - py0) * 0.5 / (b[3] - b[1]).max(1e-6));
        let size = 10.0 * k;
        // a text group, like the Text tool makes: the letters set at the origin, then moved into place, so "Edit text" works on them
        let style = TextStyle::plain(size, size * 0.08, Align::Center);
        let mut letters = line_text_loops(
            "futural",
            text,
            style,
            [0.0, 0.0],
            OperationId::from_wire(3),
        )?;
        let (cx, cy) = (x0 + w / 2.0, y0 + h / 2.0 - size / 2.0);
        let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        for l in &mut letters {
            shapes::translate(l, cx, cy);
            l.grp = Some(gid);
        }
        let font = crate::linetext::fonts()
            .into_iter()
            .find(|f| f.0 == "futural")
            .map(|f| f.1.to_string())
            .unwrap_or_default();
        let spec = TextSpec {
            content: text.into(),
            font,
            size,
            spacing: style.spacing_mm,
            word_spacing: 0.0,
            kerning: false,
            align: Align::Center,
            flow: style.flow,
            radius: 0.0,
            arc_deg: 90.0,
            arc_in: false,
            fit_width: 0.0,
            shadow: [0.0, 0.0],
            path: vec![],
            outside: false,
            path_src: None,
        };
        d.groups.push(ShapeGroup {
            id: gid,
            name: format!("Text: {text}"),
            locked: false,
            linked: None,
            generated: None,
            text: Some(spec),
        });
        d.loops.extend(letters);
    }
    Ok(())
}

/// The oval sign (`examples/projects/oval-sign.project.json`): an oval plate with its name V-carved in the middle, a line along the top and one along
/// the bottom of the oval, an engraved border and four holding tabs. The lettering is stored as outlines, so it needs no fonts. The stock and the
/// drawing keep their size (about 260 x 170 mm), so the machine's work area has to take them; the tools are the user's own: a V-bit for the name, an
/// engraving bit (or the narrowest V-bit) for the small lines and the border, a flat end mill for the cut-out.
pub fn fill_oval(d: &mut ProjectData) -> Result<(), String> {
    let f = crate::load_project(include_str!("../examples/projects/oval-sign.project.json"))?;
    let src = f.data;
    let (mx, my, mz) = d
        .machine
        .as_ref()
        .map(|m| (m.x, m.y, m.z))
        .unwrap_or((300.0, 200.0, 60.0));
    if mx < src.stock.w || my < src.stock.h {
        return Err(tr_f(
            "The oval sign needs a work area of at least {v} x {v2} mm.",
            &[
                ("v", &format!("{:.0}", src.stock.w)),
                ("v2", &format!("{:.0}", src.stock.h)),
            ],
        ));
    }
    let flat = pick_flat(&d.tools)
        .ok_or(tr("There is no flat end mill in the tool list."))?
        .clone();
    // the name: the V-bit nearest 60 degrees; the fine work: an engraving bit, else the sharpest V-bit
    let vbit = d
        .tools
        .iter()
        .filter(|t| t.shape == "vbit")
        .min_by(|a, b| (a.angle - 60.0).abs().total_cmp(&(b.angle - 60.0).abs()))
        .cloned();
    let fine = d
        .tools
        .iter()
        .find(|t| t.shape == "engrave")
        .or_else(|| {
            d.tools
                .iter()
                .filter(|t| t.shape == "vbit")
                .min_by(|a, b| a.angle.total_cmp(&b.angle))
        })
        .cloned();
    let (vbit, fine) = match (vbit, fine) {
        (Some(v), Some(f)) => (v, f),
        (Some(v), None) => (v.clone(), v),
        (None, Some(f)) => (f.clone(), f),
        (None, None) => {
            return Err(tr("There is no V-bit or engraving bit in the tool list.").into())
        }
    };
    d.stock.w = src.stock.w;
    d.stock.h = src.stock.h;
    d.stock.t = src.stock.t.min((mz * 0.5).floor()).max(3.0);
    d.ops = src.ops;
    d.loops = src.loops;
    d.groups = src.groups;
    for o in d.ops.iter_mut() {
        let t = match o.id.get() {
            1 => &vbit,
            4 => &flat,
            _ => &fine,
        };
        o.p.tool = t.id.clone();
        if o.id.get() == 4 {
            o.p.depth = d.stock.t;
            o.p.pass_depth = Some((d.stock.t / 5.0).max(0.5));
        }
    }
    d.oid = 4;
    d.act = OperationId::from_wire(4);
    d.notes = tr_f("SAMPLE OVAL SIGN
An oval plate on a piece of stock {w} x {h} x {t} mm. The lettering is stored as outlines, so it looks the same on every computer.

Operations
1. V-carve: \"PatioCNC\" in the middle, with the {v}.
2. V-carve: \"design and CAM\" along the top of the oval and \"free open source software\" along the bottom, with the {f}.
3. On the line: a fine border engraved inside the edge of the oval, with the {f}.
4. Profile (outside): cuts the oval out with the {c}, leaving 4 small holding tabs.

Look around
- The 3D preview shows the stock being cut; use the Play button at the bottom.
- The two lines of small text follow the oval: select one in Design and press \"Edit text\" to change the words (it is set in Inter; when Inter is not on your computer, pick another font).
- Change the depth of the V-carve and see how wide the letters become.

Before cutting for real
- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in each operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- Check the Estimated time and the Checks list in the header, then Export the G-code from the File menu.", &[("w", &format!("{:.0}", d.stock.w)), ("h", &format!("{:.0}", d.stock.h)), ("t", &format!("{:.0}", d.stock.t)), ("v", &vbit.name), ("f", &fine.name), ("c", &flat.name)]);
    Ok(())
}

/// Which sample to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NamePlate,
    Box,
    Relief,
    ShapedRelief,
    Oval,
    DiamondSign,
    FlutedColumn,
    TwoSheets,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::NamePlate => tr("Sample name plate"),
            Kind::Box => tr("Sample finger-joint box"),
            Kind::Relief => tr("Sample 3D relief"),
            Kind::ShapedRelief => tr("Sample relief from shapes"),
            Kind::Oval => tr("Sample oval sign"),
            Kind::DiamondSign => tr("Diamond inlay sign"),
            Kind::FlutedColumn => tr("Sample fluted column"),
            Kind::TwoSheets => tr("Sample box on two sheets"),
        }
    }
}

pub fn fill_kind(d: &mut ProjectData, inches: bool, kind: Kind) -> Result<(), String> {
    let r = match kind {
        Kind::NamePlate => fill(d, inches),
        Kind::Box => fill_box(d, inches),
        Kind::Relief => fill_relief(d, inches),
        Kind::ShapedRelief => fill_shaped_relief(d, inches),
        Kind::Oval => fill_oval(d),
        Kind::DiamondSign => diamond_sign::fill(d),
        Kind::FlutedColumn => fluted_column::fill(d, inches),
        Kind::TwoSheets => two_sheets::fill(d, inches),
    };
    if r.is_ok() {
        crate::ids::normalize(d);
    }
    r
}

/// A six-petal rosette as a height map: the 3D relief sample needs no model file. Cells run from the bottom row up; 65535 is the top.
fn rosette(n: usize) -> Vec<u16> {
    let mut hm = vec![0u16; n * n];
    for j in 0..n {
        for i in 0..n {
            let (dx, dy) = (
                (i as f64 + 0.5) / n as f64 * 2.0 - 1.0,
                (j as f64 + 0.5) / n as f64 * 2.0 - 1.0,
            );
            let (r, th) = (dx.hypot(dy), dy.atan2(dx));
            let edge = 0.62 + 0.34 * (3.0 * th).cos().abs();
            let t = r / edge;
            // a round petal, with a small dimple in the middle
            let mut h = if t < 1.0 {
                (1.0 - t * t).powf(1.2)
            } else {
                0.0
            };
            h *= 1.0 - 0.25 * (-(r / 0.12).powi(2)).exp();
            hm[j * n + i] = (h.clamp(0.0, 1.0) * 65535.0).round() as u16;
        }
    }
    // the highest cell holds 65535
    let top = hm.iter().copied().max().unwrap_or(1).max(1) as f64;
    for v in hm.iter_mut() {
        *v = (*v as f64 / top * 65535.0).round() as u16;
    }
    hm
}

/// A 3D relief: a six-petal rosette carved in the stock with a flat end mill for the roughing, a ball nose for the finishing and, when
/// there is a smaller ball nose, a detail pass. The model is made here, so nothing has to be imported.
pub fn fill_relief(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    let (mx, my, mz) = d
        .machine
        .as_ref()
        .map(|m| (m.x, m.y, m.z))
        .unwrap_or((300.0, 200.0, 60.0));
    // the roughing cutter: the widest flat end mill up to 6.5 mm (the roughing is quicker with a wide one), else any flat one
    let flat = d
        .tools
        .iter()
        .filter(|t| t.shape == "flat" && t.dia <= 6.5)
        .max_by(|a, b| a.dia.total_cmp(&b.dia))
        .or_else(|| pick_flat(&d.tools))
        .ok_or(tr("There is no flat end mill in the tool list."))?
        .clone();
    // a project without a ball nose gets the two of the starter set (1/8 and 1/4 inch), so the sample can run
    let mut added = false;
    if !d.tools.iter().any(|t| t.shape == "ball" && t.dia <= 7.0) {
        for t in crate::setup::starter_tools(crate::setup::ToolChoice {
            ball: true,
            ..Default::default()
        })
        .into_iter()
        .filter(|t| t.shape == "ball")
        {
            d.tools.push(t);
            added = true;
        }
    }
    let mut balls: Vec<&Tool> = d
        .tools
        .iter()
        .filter(|t| t.shape == "ball" && t.dia <= 7.0)
        .collect();
    balls.sort_by(|a, b| b.dia.total_cmp(&a.dia));
    let ball = (*balls
        .first()
        .ok_or(tr("There is no ball nose in the tool list."))?)
    .clone();
    let detail = balls
        .iter()
        .find(|t| t.dia < ball.dia - 1e-6 && t.dia >= 0.5)
        .map(|t| (*t).clone());
    let (big, small) = if inches { (6.35, 1.5875) } else { (5.0, 1.0) };
    d.stock.w = floor_to(mx.min(90.0).min(mx * 0.9), big).max(big * 6.0);
    d.stock.h = floor_to(my.min(90.0).min(my * 0.9), big).max(big * 6.0);
    d.stock.t = floor_to((mz * 0.4).min(if inches { 12.7 } else { 12.0 }), small).max(small * 4.0);
    let s = floor_to((d.stock.w.min(d.stock.h) * 0.8).min(60.0), big).max(big * 3.0);
    let n = 160usize;
    let zmax = floor_to(
        (d.stock.t * 0.5).clamp(small * 2.0, if inches { 6.35 } else { 6.0 }),
        small,
    )
    .max(small);
    let mut bytes = Vec::with_capacity(n * n * 2);
    for v in rosette(n) {
        bytes.extend(v.to_le_bytes());
    }
    d.relief = Some(crate::model::Relief {
        name: "Rosette".into(),
        nx: n,
        ny: n,
        res: s / n as f64,
        zmax,
        hm: crate::relief::b64_encode(&bytes).into(),
        x: (d.stock.w - s) / 2.0,
        y: (d.stock.h - s) / 2.0,
        scale: 1.0,
        edge: false,
    });
    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    d.ops.clear();
    d.loops.clear();
    d.groups.clear();
    let mut p = shapes::default_op_params(&ball.id);
    p.kind = OpKind::Relief;
    p.depth = zmax;
    p.d_man = true;
    p.pass_depth = Some((zmax / 4.0).max(0.5));
    p.f_so = Some(20.0);
    p.d_so = Some(35.0); // a sample favours speed over a perfect surface
    p.tool2 = Some(flat.id.clone());
    p.rest = detail.as_ref().map(|t| t.id.clone());
    d.oid = 0;
    let id = d.new_operation_id();
    d.ops.push(Operation {
        name: String::new(),
        id,
        p,
    });
    d.act = Some(id);
    let steps = match &detail {
        Some(t) => tr_f("3. Detail: the {detail} finishes only the places the {ball} could not reach (the dimple in the middle and the corners where the petals meet the floor).\n", &[("detail", &t.name), ("ball", &ball.name)]),
        None => tr("3. Detail: add a smaller ball nose in the Detail row of the Finishing step to finish the corners the big one cannot reach.\n").into(),
    };
    d.notes = tr_f("SAMPLE 3D RELIEF
A six-petal rosette, {s} square and {h} high, carved into a piece of stock {sw} x {sh} x {st}. The model is made by the program, so nothing has to be imported: your own STL or OBJ files work the same way (File menu, Import 3D model).

Operations
1. Roughing: the {flat} takes most of the material away in layers, leaving a little for the finishing.
2. Finishing: the {ball} follows the surface line by line.
{steps}
Look around
- The 3D preview shows the stock being cut as the preview plays; use the Play button at the bottom.
- In the Finishing step, \"Lines\" chooses the direction of the finishing lines (along X, along Y, or both) and \"Stepover\" how far apart they are.
- Switch the Detail tool off with Remove, or Roughing off, and watch the toolpath and the time change.
- Move or resize the model under Imported in Job setup, in Design.

Before cutting for real
{added}- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in the operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- Check the Estimated time and the Checks list in the header, then Export the G-code from the File menu.", &[("s", &u(s)), ("h", &u(zmax)), ("sw", &u(d.stock.w)), ("sh", &u(d.stock.h)), ("st", &u(d.stock.t)), ("flat", &flat.name), ("ball", &ball.name), ("steps", &steps), ("added", &if added { tr("- The ball nose bits of this sample (1/8 and 1/4 inch) were not in your tool list, so they were added to this project: check their feeds and speeds against your own bits.\n") } else { "" })]);
    Ok(())
}

/// A cushion with a ring-shaped groove and a button in the middle, built from three closed shapes with "Relief from shapes" (Dome profile):
/// the shapes stay in the project, so the relief can be made again with another profile or height.
pub fn fill_shaped_relief(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    // the stock, the tools and the operation are those of the rosette sample
    fill_relief(d, inches)?;
    let (rx, ry, (s, _)) = {
        let r = d.relief.as_ref().ok_or(tr("no relief"))?;
        (r.x, r.y, r.size())
    };
    let zmax = d.relief.as_ref().map_or(3.0, |r| r.zmax);
    let c = [rx + s / 2.0, ry + s / 2.0];
    d.loops.clear();
    d.groups.clear();
    d.loops
        .push(shapes::new_rect([rx, ry], [rx + s, ry + s], s * 0.18, None));
    d.loops.push(shapes::new_circle(c, s * 0.27, None));
    d.loops.push(shapes::new_circle(c, s * 0.12, None));
    let refs: Vec<&crate::model::LoopData> = d.loops.iter().collect();
    let rel = crate::reliefshapes::from_shapes(
        &refs,
        &crate::reliefshapes::Params {
            height: zmax,
            profile: crate::reliefshapes::Profile::Dome,
            edge: 2.0,
            margin: 0.0,
        },
        "Shapes",
    )?;
    d.relief = Some(rel);
    let (flat, ball) = {
        let o = &d.ops[0].p;
        let name = |id: &str| {
            d.tools
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.name.clone())
                .unwrap_or_default()
        };
        (name(o.tool2.as_deref().unwrap_or("")), name(&o.tool))
    };
    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    d.notes = tr_f("SAMPLE RELIEF FROM SHAPES
A cushion {s} square and {h} high with a round groove and a button in the middle, carved into a piece of stock {sw} x {sh} x {st}. The 3D model was not imported: it was made from the three shapes on the 2D design tab (a rounded square, a circle inside it and a smaller circle inside that) with Generate > Relief from shapes.

How the shapes became a relief
- A shape inside another one is a hole in it, as in a pocket: the circle is a groove in the cushion, and the smallest circle, inside the hole, is a button standing in it.
- The profile is Dome: each shape is round over its whole width, highest along its middle. Flat, Rounded and Slope give other looks.
- The relief is fixed once made. To change it, select the three shapes and use Generate > Relief from shapes again: it replaces this one.

Operations
1. Roughing: the {flat} takes most of the material away in layers, leaving a little for the finishing.
2. Finishing: the {ball} follows the surface line by line.

Look around
- The 3D preview shows the stock being cut as the preview plays; use the Play button at the bottom.
- Select the shapes, open Generate > Relief from shapes, pick Rounded or Flat and compare the 3D preview.

Before cutting for real
- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in the operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- Check the Estimated time and the Checks list in the header, then Export the G-code from the File menu.", &[("s", &u(s)), ("h", &u(zmax)), ("sw", &u(d.stock.w)), ("sh", &u(d.stock.h)), ("st", &u(d.stock.t)), ("flat", &flat), ("ball", &ball)]);
    Ok(())
}

/// A small open box with finger joints: its five plates laid out on the stock, one outside cut through all of them with holding tabs,
/// and dogbone reliefs in the finger notches for the round cutter. The box is made as large as the stock takes it (up to 80 x 60 x 40 mm),
/// the plates are cut from the stock's own thickness and the fingers are twice as wide.
pub fn fill_box(d: &mut ProjectData, inches: bool) -> Result<(), String> {
    make_box(d, inches).map(|_| ())
}

/// [`fill_box`], with the box that was made and the room around its plates (mm).
fn make_box(d: &mut ProjectData, inches: bool) -> Result<(crate::joints::BoxSpec, f64), String> {
    use crate::joints::{box_panels, layout, reliefs, BoxSpec, Cut, Relief};
    let (mx, my, mz) = d
        .machine
        .as_ref()
        .map(|m| (m.x, m.y, m.z))
        .unwrap_or((300.0, 200.0, 60.0));
    let flat = pick_flat(&d.tools)
        .ok_or(tr("There is no flat end mill in the tool list."))?
        .clone();
    let (big, small) = if inches { (6.35, 1.5875) } else { (5.0, 1.0) };
    d.stock.w = floor_to(mx.min(200.0).min(mx * 0.9), big).max(big * 4.0);
    d.stock.h = floor_to(my.min(150.0).min(my * 0.9), big).max(big * 3.0);
    // the plates are cut right through: 6 mm (1/4 in) material, or thinner on a machine with little travel
    d.stock.t = floor_to((mz * 0.4).min(if inches { 6.35 } else { 6.0 }), small).max(small * 2.0);
    let t = d.stock.t;
    // room round every plate for the cutter, the dogbone reliefs of the finger notches, and a strip of waste that is wide enough to hold:
    // with less, two cuts side by side leave a sliver that breaks away and the holding tabs have nothing to hold to
    // On a small stock the largest box that fits with this room is tiny; below the point where the box would have to shrink a lot, the room
    // is cut down to the least that still leaves a strip between two plates (the old spacing).
    let spacings = [
        (8.0_f64.max(flat.dia * 2.5), 12.0_f64.max(flat.dia * 4.0)),
        (3.0_f64.max(flat.dia), 6.0_f64.max(flat.dia * 2.0)),
    ];
    // the largest box whose plates, laid out in rows, fit on the stock
    let mut found = None;
    'spacing: for (si, &(margin, gap)) in spacings.iter().enumerate() {
        let (mut w, mut dd, mut h) = (80.0, 60.0, 40.0);
        loop {
            let spec = BoxSpec {
                w,
                d: dd,
                h,
                t,
                finger: t * 2.0,
                clearance: 0.05,
                lid: false,
                div_w: 0,
                div_d: 0,
            };
            let made = box_panels(spec).map(|panels| {
                let pos = layout(&panels, gap, d.stock.w - 2.0 * margin);
                (panels, pos)
            });
            if let Ok((panels, pos)) = made {
                let top = panels
                    .iter()
                    .zip(&pos)
                    .map(|(p, o)| o[1] + p.h)
                    .fold(0.0, f64::max);
                let right = panels
                    .iter()
                    .zip(&pos)
                    .map(|(p, o)| o[0] + p.w)
                    .fold(0.0, f64::max);
                if top <= d.stock.h - 2.0 * margin && right <= d.stock.w - 2.0 * margin {
                    found = Some((spec, panels, pos, margin));
                    break 'spacing;
                }
            }
            // too big for the stock (or too small for the fingers): a little smaller, down to the smallest box that still has fingers
            if w <= t * 5.0 || dd <= t * 5.0 || h <= t * 3.0 {
                break;
            }
            // with the roomy spacing, a box under 40 mm wide is not worth it: try the tight one
            if si == 0 && w < 40.0 {
                break;
            }
            w = (w * 0.9).floor();
            dd = (dd * 0.9).floor();
            h = (h * 0.9).floor();
        }
    }
    let Some((spec, panels, pos, margin)) = found else {
        return Err(tr("The stock is too small for the sample box.").into());
    };
    d.ops.clear();
    d.loops.clear();
    d.groups.clear();
    let mut p = shapes::default_op_params(&flat.id);
    p.kind = OpKind::Outside;
    p.depth = t;
    p.tabs = true;
    d.oid = 0;
    let id = d.new_operation_id();
    d.ops.push(Operation {
        name: String::new(),
        id,
        p,
    });
    d.act = Some(id);
    for (pn, o) in panels.iter().zip(&pos) {
        let at = |q: &[f64; 2]| [q[0] + o[0] + margin, q[1] + o[1] + margin];
        let mut loops = Vec::new();
        if let Some(l) = shapes::new_poly(
            &pn.outline.iter().map(at).collect::<Vec<_>>(),
            true,
            OperationId::from_wire(1),
        ) {
            loops.push(l);
        }
        for hole in &pn.holes {
            if let Some(l) = shapes::new_poly(
                &hole.iter().map(at).collect::<Vec<_>>(),
                true,
                OperationId::from_wire(1),
            ) {
                loops.push(l);
            }
        }
        let refs: Vec<&crate::model::LoopData> = loops.iter().collect();
        match reliefs(
            &refs,
            flat.dia,
            Cut::Outside,
            OperationId::from_wire(1),
            Relief::Dogbone,
        ) {
            Some((ls, _)) => d.loops.extend(ls),
            None => d.loops.extend(loops),
        }
    }
    let u = |mm: f64| {
        if inches {
            format!("{} in", (mm / 25.4 * 1000.0).round() / 1000.0)
        } else {
            format!("{} mm", (mm * 100.0).round() / 100.0)
        }
    };
    d.notes = tr_f("SAMPLE FINGER-JOINT BOX
This project was made for your machine and tools: an open box {w} x {dd} x {h} outside, made of {t} material, cut from one piece of stock {sw} x {sh}.

What is on the stock
- The five plates of the box (bottom, front, back, left, right), laid out in rows.
- One operation, Profile (outside), cuts all the plates out, all the way through, leaving 4 small holding tabs on each so they stay in place.
- The notches of the fingers have small round reliefs (dogbones) in the corners, so a round cutter leaves room for the square corners of the fingers.

Look around
- The 3D preview shows the plates being cut as the preview plays.
- Open Edit, then \"Box with finger joints…\" to see the settings of this box. In the box window you can change the size, the finger width, the clearance, add a lid or dividers, and the plates follow.
- Draw a rectangle, select it and open Edit, then \"Finger joint…\" to put fingers on any other edge.

Before cutting for real
- The plates are cut from the thickness of the stock: measure your material, set Thickness in Job setup to it, and make the box again so the fingers fit. A fit that is too tight can be eased with Clearance.
- Put a piece of scrap under the tool, set X0 Y0 at the lower-left corner and Z0 on the bed under the stock.
- Check that the thickness in Job setup is that of your scrap: the depths count from it.
- Tick \"Air cut (run without cutting)\" in the operation for a first run: the tool then runs above the stock and nothing is cut. Untick it to cut.
- After cutting, break the plates off their tabs, sand the tab marks and glue the box together.", &[("w", &u(spec.w)), ("dd", &u(spec.d)), ("h", &u(spec.h)), ("t", &u(t)), ("sw", &u(d.stock.w)), ("sh", &u(d.stock.h))]);
    Ok((spec, margin))
}

#[cfg(test)]
mod tests;

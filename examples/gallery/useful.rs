//! Things to use every day: a cutting board and a storage box. They need a machine of about 400 x 400 mm.
use super::draw::*;
use patiocnc_core::commands::tools::commit;
use patiocnc_core::document::Document;
use patiocnc_core::ids::{self, OperationId};
use patiocnc_core::model::{Generated, LoopData, ProjectFile};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes;
use patiocnc_core::tools::{boxes, ShapeTool, ToolContext};

/// A board with a shallow juice groove. The handle and the lettering are in a band beside it, out of the way of the knife.
pub fn cutting_board() -> ProjectFile {
    let mut s = Sheet::new(400.0, 290.0, 20.0, "wood", "hardwood");
    let groove = s.op("Juice groove", OpKind::Online, 3.0, BALL_6);
    let grip = s.op("Handle", OpKind::Pocket, 20.0, FLAT_6);
    let out = s.op("Cut out", OpKind::Outside, 20.0, FLAT_6);
    let letters = s.op("Lettering", OpKind::Online, 0.8, VBIT);
    let grip_edge = s.chamfer("Edge of the handle", 1.5, "inside");
    let edge = s.chamfer("Edge of the board", 1.5, "outside");
    s.add(
        "Board",
        rect([10.0, 10.0], [380.0, 270.0], 24.0),
        &[out, edge],
    );
    s.add(
        "Juice groove",
        rect([26.0, 26.0], [348.0, 200.0], 12.0),
        &[groove],
    );
    s.add(
        "Handle",
        rect([145.0, 239.0], [110.0, 26.0], 13.0),
        &[grip, grip_edge],
    );
    s.line_text("Buon appetito", "scripts", 10.0, [370.0, 246.0], letters);
    s.done(
        "Cutting board",
        "CUTTING BOARD\nA cutting board of 380 x 270 mm from a 20 mm hardwood board. It needs a machine that travels about 390 x 280 mm.\n\
\n\
Operations\n\
1. On the line: the juice groove, 6 mm wide and 3 mm deep. The ball nose gives it a round bottom that wipes clean and leaves 17 mm of wood underneath.\n\
2. Pocket: the handle, right through the board, so that no loose piece is left beside the cutter.\n\
3. Profile (outside): cuts the board out and leaves 4 holding tabs.\n\
4. On the line, 60° V-bit: small lettering in the corner, 0.8 mm deep, in the band above the groove where no knife comes.\n\
5-6. Chamfer, the same V-bit: breaks the edges of the handle and the board.\n\
\n\
Make it yours\n\
- Select the lettering and press Edit text for a name or a date.\n\
- Use a closed-grained hardwood such as maple, beech or walnut. Sand the groove, wet the board once to raise the grain, sand again and finish with a food-safe oil.\n\
- The 6 mm end mill needs 22 mm of cutting length to go through 20 mm of wood.",
    )
}

/// Outside sizes of the box, and its material.
pub const BOX: [f64; 3] = [220.0, 145.0, 75.0];
pub const PLY: f64 = 6.0;

/// A storage box made with the Box tool, which can still change it.
pub fn finger_joint_box() -> ProjectFile {
    let s = Sheet::new(400.0, 360.0, PLY, "ply", "plywood");
    let cutter = s.tool(FLAT_3);
    let mut f = shapes::blank_project();
    f.data = s.d;
    let mut doc = Document::new(f, String::new());
    let mut v = Values::defaults(boxes::DESCRIPTOR.fields);
    let ctx = FieldContext::default();
    for (key, value) in [
        (boxes::WIDTH, FieldValue::Length(BOX[0])),
        (boxes::DEPTH, FieldValue::Length(BOX[1])),
        (boxes::HEIGHT, FieldValue::Length(BOX[2])),
        (boxes::FINGER, FieldValue::Length(15.0)),
        (boxes::CLEARANCE, FieldValue::Length(0.1)),
        (boxes::DIV_W, FieldValue::Count(2)),
        (boxes::DOGBONE, FieldValue::Bool(true)),
    ] {
        v.set(key, value, &ctx).expect("a field of the Box form");
    }
    let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).expect("a box");
    commit(&mut doc, &plan).expect("the box is added");
    let mut s = Sheet {
        d: doc.data().clone(),
    };

    // two columns: the bottom, the front and the back, and beside them the ends and the dividers
    let group = s.d.groups.last().expect("the box is a group");
    let Some(Generated::Box(made)) = group.generated.clone() else {
        panic!("the group remembers its box")
    };
    let places: [(&str, Pt); 7] = [
        ("Bottom", [10.0, 10.0]),
        ("Front", [10.0, 175.0]),
        ("Back", [10.0, 265.0]),
        ("Left end", [245.0, 10.0]),
        ("Right end", [245.0, 98.0]),
        ("Divider 1", [245.0, 186.0]),
        ("Divider 2", [245.0, 274.0]),
    ];
    assert_eq!(made.plates.len(), places.len());
    for (plate, (name, to)) in made.plates.iter().zip(places) {
        let outline = s.d.loops.iter().find(|l| l.id == plate.outline);
        let b = shapes::bbox(outline.expect("its outline")).expect("it has a size");
        for l in &mut s.d.loops {
            if l.id == plate.outline || plate.holes.contains(&l.id) {
                shapes::translate(l, to[0] - b[0], to[1] - b[1]);
                l.name = name.into();
            }
        }
    }
    let cut: OperationId = made.cut.expect("the tool made the outside cut");
    s.d.ops[0].name = "Cut out".into();
    s.set(cut, |p| {
        p.tool = cutter;
        // through follows the thickness of the sheet on its own, also when the box is made again
        (p.depth, p.through, p.through_offset) = (PLY, true, None);
        p.tabs = true;
        p.tab_h = Some(1.5);
    });
    // the slots of the dividers are too narrow for a holding tab: they are cleared, before the plates come free
    let slots = s.op("Slots of the dividers", OpKind::Pocket, PLY, FLAT_3);
    for l in &mut s.d.loops {
        if made.plates.iter().any(|p| p.holes.contains(&l.id)) {
            l.ops = LoopData::default().ops;
            l.add_operation(slots);
        }
    }
    s.d.ops.rotate_right(1);
    ids::normalize(&mut s.d);
    s.done(
        "Finger-joint box",
        "FINGER-JOINT BOX\nA storage box of 220 x 145 x 75 mm with three compartments of 65 x 133 mm, from one 400 x 360 mm piece of 6 mm plywood. It needs a machine of about 400 x 400 mm.\n\
\n\
What is on the stock\n\
- The bottom, the front and the back, two ends and two dividers. The dividers have tabs that go through the front, the back and the bottom.\n\
- Pocket clears the slots of the dividers first. Then Profile (outside) cuts all seven plates out and leaves 4 small holding tabs on each. The round reliefs in the inside corners let the square fingers go all the way in.\n\
\n\
Assembly\n\
1. Break the parts off their tabs, sand the tab marks and put the box together dry.\n\
2. Set the dividers in the bottom, add the front and the back, then the ends. Glue the fingers and clamp the box square.\n\
\n\
Make it yours\n\
- This is a live box: select it and choose Edit box to change its size, the number of compartments or the width of the fingers, or to add a lid.\n\
- Measure your plywood and set its thickness in the Stock panel: the box is made again to fit it. The joints have 0.1 mm of play.",
    )
}

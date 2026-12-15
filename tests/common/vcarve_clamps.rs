use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Clamp, Operation, ProjectFile};
use patiocnc_core::role::ToolRole;
use patiocnc_core::{checks, generate, opkind::OpKind, shapes, Units};

pub fn project(flat: bool) -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 110.0;
    d.stock.h = 80.0;
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    let v = d.tools.iter_mut().find(|t| t.shape == "vbit").unwrap();
    v.angle = 90.0;
    v.dia = 12.0;
    let mut p = shapes::default_op_params(&v.id);
    p.kind = OpKind::VCarve;
    p.depth = 2.0;
    if flat {
        p.flat = Some(2.0);
        p.tool2 = Some(
            d.tools
                .iter()
                .find(|t| t.shape == "flat" && t.dia < 3.5)
                .unwrap()
                .id
                .clone(),
        );
    }
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.oid = 1;
    d.act = OperationId::from_wire(1);
    let top = if flat { 60.0 } else { 23.0 };
    d.loops.push(shapes::new_rect(
        [20.0, 20.0],
        [85.0, top],
        0.0,
        OperationId::from_wire(1),
    ));
    f
}

pub fn block_entry(f: &mut ProjectFile) {
    f.data.clamps.push(Clamp {
        x: 15.0,
        y: 15.0,
        w: 75.0,
        h: 13.0,
        height: 20.0,
    });
}

pub fn append_invalid(f: &mut ProjectFile) {
    f.data.clamps.push(Clamp {
        x: 95.0,
        y: 65.0,
        w: -1.0,
        h: 4.0,
        height: 3.0,
    });
}

pub fn block_lateral_cut(f: &mut ProjectFile, flat: bool) {
    let baseline = generate(&f.data, Units::Metric).unwrap();
    let clamp = baseline
        .moves
        .iter()
        .filter(|m| {
            m.cut
                && (m.role == ToolRole::Second) == flat
                && m.from[0..2] != m.to[0..2]
                && m.from[2] < -1.0
        })
        .map(|m| Clamp {
            x: (m.from[0] + m.to[0]) * 0.5 - 0.1,
            y: (m.from[1] + m.to[1]) * 0.5 - 0.1,
            w: 0.2,
            h: 0.2,
            height: 0.2,
        })
        .find(|c| {
            baseline
                .moves
                .iter()
                .filter(|m| !m.cut || m.from[..2] == m.to[..2])
                .all(|m| checks::clamp_contact_seg(c, m.from, m.to, 6.05, None).is_none())
        })
        .expect("fixture has a lateral cut away from entries and retracts");
    f.data.clamps.push(clamp);
}

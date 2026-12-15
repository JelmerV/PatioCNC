//! A bounded floor planner must refuse an incomplete cut instead of exporting it.
use patiocnc_core::ids::OperationId;
use patiocnc_core::role::ToolRole;
use patiocnc_core::{generate, model::Operation, replay::replay, shapes, sim::Sim, Units};

#[test]
fn a_broad_floor_that_exhausts_the_ring_budget_requires_a_clearing_tool() {
    let mut d = shapes::blank_project().data;
    d.stock.w = 220.0;
    d.stock.h = 220.0;
    let v = d.tools.iter_mut().find(|t| t.shape == "vbit").unwrap();
    v.angle = 10.0;
    v.tip = 0.0;
    v.dia = 12.0;
    v.pd = 2.0;
    let mut p = shapes::default_op_params(&v.id);
    p.kind = patiocnc_core::opkind::OpKind::VCarve;
    p.depth = 2.0;
    p.flat = Some(2.0);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.loops.push(shapes::new_rect(
        [10.0, 10.0],
        [210.0, 210.0],
        0.0,
        OperationId::from_wire(1),
    ));

    let error = generate(&d, Units::Metric).unwrap_err();
    assert!(
        error.contains("Operation 1:") && error.contains("clearing rings"),
        "{error}"
    );
    assert!(
        error.contains("flat clearing tool"),
        "the error explains how to finish the floor: {error}"
    );

    // Following the suggested fix must yield a complete floor, including the
    // interior patch that the old truncated ring list left untouched.
    let mill = d
        .tools
        .iter()
        .find(|t| t.shape == "flat" && t.dia < 3.5)
        .unwrap();
    d.ops[0].p.tool2 = Some(mill.id.clone());
    let out = generate(&d, Units::Metric).unwrap();
    let moves = replay(&out.lines, &d).moves;
    assert!(moves.iter().any(|m| m.cut && m.role == ToolRole::Second));
    let mut sim = Sim::new(&d, 200_000);
    sim.advance(&moves, moves.len());
    for (x, y) in [(110.0, 115.0), (105.0, 110.0), (115.0, 105.0)] {
        let z = sim.at(
            (x / sim.cell).round() as usize,
            (y / sim.cell).round() as usize,
        );
        assert!((z + 2.0).abs() < 0.05, "floor at ({x}, {y}): {z}");
    }
}

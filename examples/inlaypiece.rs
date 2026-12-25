//! Builds a sample project with an inlay whose plug is cut from another sheet (for screenshots and tests).
//! Usage: cargo run --release --example inlaypiece -- <out.json>
use patiocnc_core::model::ProjectFile;
use patiocnc_core::{save_project, shapes};

fn main() {
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("Usage: cargo run --release --example inlaypiece -- <out.json>");
        std::process::exit(2)
    };
    let mut f: ProjectFile = shapes::blank_project();
    f.name = "Inlay on two pieces".into();
    let d = &mut f.data;
    d.stock.w = 120.0;
    d.stock.h = 80.0;
    d.stock.t = 15.0;
    d.stock.mat = "wood".into();
    d.loops
        .push(shapes::new_rect([25.0, 20.0], [95.0, 60.0], 8.0, None));
    d.loops.push(shapes::new_circle([60.0, 40.0], 10.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = d.loops.iter().map(|l| l.id).collect();
    shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay);
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    let board = patiocnc_core::model::Stock {
        t: 8.0,
        mat: "darkwood".into(),
        ..patiocnc_core::sheets::plug_stock(&d.stock)
    };
    shapes::put_plug_on_sheet(
        d,
        pocket,
        plug,
        &patiocnc_core::sheets::PlugPlace::New(board),
    )
    .unwrap();
    std::fs::write(&out, save_project(&f).unwrap()).unwrap();
    println!("wrote {out}");
}

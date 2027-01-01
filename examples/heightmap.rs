//! Writes the machined top of a project's first sheet as numbers, for `scripts/gallery-render.py`: the program's text is replayed
//! as in the 3D preview. The file is one line of JSON (`nx`, `ny`, `cell`, `ox`, `oy`, `t`) and then the heights in mm as
//! little-endian f32, row by row from the lower left.
//! Usage: cargo run --release --example heightmap -- project.patio out.hm [millions of cells, 6]
use patiocnc_core::sim::{GridLimits, Sim};
use patiocnc_core::{load_project, replay, sheets, Units};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [project, out, rest @ ..] = args.as_slice() else {
        eprintln!("usage: heightmap project.patio out.hm [millions of cells]");
        std::process::exit(2);
    };
    let cells = rest.first().map_or(6.0, |v| v.parse::<f64>().unwrap());
    let file = load_project(&std::fs::read_to_string(project).unwrap()).unwrap();
    let sheet = sheets::generate(&file.data, Units::Metric)
        .unwrap()
        .swap_remove(0);
    let main = sheet.data.as_ref();
    let played = replay::replay(&sheet.out.lines, main);
    assert!(played.unknown.is_empty(), "lines the replay cannot place");
    let limits = GridLimits {
        cells: (cells * 1e6) as usize,
        side: usize::MAX,
        finest: 0.05,
        work: f64::INFINITY,
    };
    let mut sim = Sim::for_moves(main, &played.moves, &[], limits);
    sim.advance(&played.moves, played.moves.len());
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).unwrap());
    writeln!(
        f,
        r#"{{"nx":{},"ny":{},"cell":{},"ox":{},"oy":{},"t":{}}}"#,
        sim.nx, sim.ny, sim.cell, sim.ox, sim.oy, sim.t
    )
    .unwrap();
    for z in &sim.z {
        f.write_all(&z.to_le_bytes()).unwrap();
    }
    println!("{out}: {} x {} cells of {:.3} mm", sim.nx, sim.ny, sim.cell);
}

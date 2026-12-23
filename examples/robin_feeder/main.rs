//! Writes the robin feeder: a bird feeder in the shape of a robin, one PatioCNC project for each setup.
//! Usage: cargo run --example robin_feeder -- [folder, website/gallery/robin-feeder/example]
pub mod build;
pub mod design;
mod notes;

use design::Wing;
use patiocnc_core::model::ProjectFile;

/// The file name of every sheet, in the order they are cut.
pub fn sheets() -> Vec<(&'static str, ProjectFile)> {
    vec![
        ("0-fit-test", build::fit_test()),
        ("1-panel-inside", build::inside()),
        ("2-front-robin", build::front()),
        ("3-back-wreath", build::back()),
        ("4-wing-right", build::wing(Wing { side: 1.0 })),
        ("5-wing-left", build::wing(Wing { side: -1.0 })),
        ("6-tray", build::tray()),
        ("7-panes", build::panes()),
    ]
}

fn main() {
    let out = std::env::args().nth(1);
    let out = out.unwrap_or_else(|| "website/gallery/robin-feeder/example".into());
    std::fs::create_dir_all(&out).unwrap();
    for (name, f) in sheets() {
        let path = format!("{out}/{name}.patio");
        patiocnc_core::persistence::save_to(path.as_ref(), &f).unwrap();
        println!("{path}");
    }
}

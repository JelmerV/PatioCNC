//! Writes the robin feeder: a bird feeder in the shape of a robin, all its parts on one board in one PatioCNC project, and
//! the inlay for its breast on a blank of its own.
//! Usage: cargo run --example robin_feeder -- [file, website/gallery/robin-feeder.patio]
pub mod build;
pub mod design;
mod notes;

fn main() {
    let out = std::env::args().nth(1);
    let out = out.unwrap_or_else(|| "website/gallery/robin-feeder.patio".into());
    patiocnc_core::persistence::save_to(out.as_ref(), &build::project()).unwrap();
    println!("{out}");
}

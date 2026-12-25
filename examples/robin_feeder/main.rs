//! Writes the robin feeder: a bird feeder in the shape of a robin, all its parts on one board in one PatioCNC project, and
//! the inlay for its breast on a blank of its own.
//! Usage: cargo run --example robin_feeder -- [file, website/gallery/robin-feeder.patio] [your own copy]
//! With your own copy of the project the new one takes over your workshop: the machine, the tools with their speeds and rack slots, the
//! pass depths and a board that is large enough.
pub mod build;
pub mod design;
mod notes;
pub mod workshop;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next();
    let out = out.unwrap_or_else(|| "website/gallery/robin-feeder.patio".into());
    let mut project = build::project();
    if let Some(yours) = args.next() {
        let yours = std::fs::read_to_string(yours).expect("your copy");
        let yours = patiocnc_core::persistence::load_project_with_report(&yours);
        workshop::take_over(&mut project.data, &yours.expect("a project").0.data);
    }
    patiocnc_core::persistence::save_to(out.as_ref(), &project).unwrap();
    println!("{out}");
}

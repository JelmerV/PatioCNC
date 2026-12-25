//! Writes the projects of the gallery on the project page (website/gallery.html): one of the program's sample projects, and the rest
//! drawn here with the same functions the program's own buttons use. Every run writes the same files; `tests/gallery.rs` compares them.
//! The showpieces have generators of their own (docs/engineering/website.md).
//! `--relay-oval-sample` instead re-lays the lettering of the built-in oval sign (`gallery/relay.rs`).
//! Usage: cargo run --example gallery -- [website/gallery] [--only id] | --relay-oval-sample
use patiocnc_core::model::ProjectFile;
use patiocnc_core::sample::{self, Kind};
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{pieces, save_project, shapes, Units};

#[path = "gallery/draw.rs"]
pub mod draw;
#[path = "gallery/first.rs"]
pub mod first;
#[path = "gallery/relay.rs"]
mod relay;
#[path = "gallery/technique.rs"]
pub mod technique;
#[path = "gallery/tool_rack.rs"]
pub mod tool_rack;
#[path = "gallery/useful.rs"]
pub mod useful;

fn rack(name: &str, r: &tool_rack::Rack) -> ProjectFile {
    let mut f = shapes::blank_project();
    f.name = name.into();
    tool_rack::build(&mut f.data, r).expect("the holes fit");
    f
}

fn diamond_sign() -> ProjectFile {
    let mut f = shapes::blank_project();
    sample::fill_kind(&mut f.data, false, Kind::DiamondSign).expect("the starter tools make it");
    f.name = Kind::DiamondSign.title().into();
    f
}

type Make = fn() -> ProjectFile;

/// Every project of the gallery with its file name, in the order of the page.
pub const PROJECTS: [(&str, Make); 13] = [
    ("honeycomb-trivet", first::honeycomb_trivet),
    ("desk-tray", first::desk_tray),
    ("phone-stand", first::phone_stand),
    ("cutting-board", useful::cutting_board),
    ("finger-joint-box", useful::finger_joint_box),
    ("bit-holder", || rack("Router bit holder", &tool_rack::BITS)),
    ("collet-holder", || {
        rack("Collet holder", &tool_rack::COLLETS)
    }),
    ("house-sign", technique::house_sign),
    ("diamond-inlay-sign", diamond_sign),
    ("inlay-coaster", technique::inlay_coaster),
    ("sunburst-panel", technique::sunburst_panel),
    ("landscape-relief", technique::landscape_relief),
    ("photo-portrait", technique::photo_portrait),
];

/// The text of a project's file.
pub fn text(make: Make) -> String {
    save_project(&draw::tidy(make())).expect("a project can be saved")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--relay-oval-sample") {
        return relay::oval_sample();
    }
    let only = args.iter().position(|a| a == "--only");
    let only = only.and_then(|i| args.get(i + 1));
    let out = args.first().filter(|a| !a.starts_with("--"));
    let out = out.map_or("website/gallery", |s| s);
    for (id, make) in PROJECTS {
        if only.is_some_and(|o| o != id) {
            continue;
        }
        let path = format!("{out}/{id}.project.json");
        std::fs::write(&path, text(make)).unwrap();
        println!("{path}");
        let d = make().data;
        let parts =
            pieces::generate_parts(&d, Units::Metric).unwrap_or_else(|e| panic!("{id}: {e}"));
        for (i, part) in parts.iter().enumerate() {
            let warn = part.out.notes.iter().filter(|n| n.level != NoteLevel::Info);
            let warn: Vec<_> = warn.map(|n| &n.text).collect();
            let piece = pieces::file_suffix(&parts, i);
            println!("   {id}{piece}: {:.1} min {warn:?}", part.out.time_min);
        }
    }
}

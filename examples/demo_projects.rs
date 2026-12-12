//! Sets the engraved word of the screenshot projects (`docs/screenshot-projects/sign-mm.project.json` and `sign-in.project.json`, which
//! `.github/ci/capture-sign.sh` photographs for the README, the site and the AppStream data) in Inter SemiBold, the brand's UI face, from
//! the file the program bundles (`assets/fonts/Inter-SemiBold.ttf`, SIL OFL 1.1), so anyone can make the same projects again.
//!
//! Each project is read as it is committed, its text group is set again as "PatioCNC" with its own size, spacing and alignment
//! (`text::relay_group`: centred on the old word, on its lowest point; a word already in Inter SemiBold keeps its exact place), and the
//! file is written back. Nothing else in the project changes: shape ids that were not in the file are not added. A second run writes
//! the same bytes.
//!
//! Usage, from the repository root: `cargo run --example demo_projects` (or with the project files as arguments).
use patiocnc_core::model::ProjectFile;
use patiocnc_core::save_project;
use patiocnc_core::text::{relay_group, RelayFont};

const PROJECTS: [&str; 2] = [
    "docs/screenshot-projects/sign-mm.project.json",
    "docs/screenshot-projects/sign-in.project.json",
];
const SEMIBOLD: RelayFont = RelayFont::Outline {
    data: include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    index: 0,
    label: "Inter SemiBold",
};
const WORD: &str = "PatioCNC";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths: Vec<String> = if args.is_empty() {
        PROJECTS.iter().map(|p| p.to_string()).collect()
    } else {
        args
    };
    for path in paths {
        let json = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        // read as stored, without `load_project`'s id pass, so the file keeps the shape of the original
        let mut f: ProjectFile = serde_json::from_str(&json).map_err(|e| format!("{path}: {e}"))?;
        let d = &mut f.data;
        let had_ids = d
            .loops
            .iter()
            .any(|l| l.id != patiocnc_core::ids::ObjectId::NONE);
        let sid = d.sid;
        let gid = d
            .groups
            .iter()
            .find(|g| g.text.is_some())
            .map(|g| g.id)
            .ok_or_else(|| format!("{path}: no text group"))?;
        relay_group(d, gid, SEMIBOLD, WORD, Some(SEMIBOLD)).map_err(|e| format!("{path}: {e}"))?;
        if !had_ids {
            for l in &mut d.loops {
                l.id = patiocnc_core::ids::ObjectId::NONE;
            }
            d.sid = sid;
        }
        let n = d.loops.iter().filter(|l| l.grp == Some(gid)).count();
        std::fs::write(&path, save_project(&f)?).map_err(|e| format!("{path}: {e}"))?;
        println!("{path}: \"{WORD}\" in Inter SemiBold, {n} shapes");
    }
    Ok(())
}

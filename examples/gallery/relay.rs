//! Re-lays the lettering of the built-in oval sign (`examples/projects/oval-sign.project.json`) from PutiaCNC's words and fonts to
//! PatioCNC's in the bundled Inter. It does nothing once the sample says PatioCNC.
use patiocnc_core::model::ProjectData;
use patiocnc_core::save_project;
use patiocnc_core::text::{relay_group, RelayFont};

const PATH: &str = "examples/projects/oval-sign.project.json";

/// The bundled UI faces (`assets/fonts/`, SIL OFL 1.1), so the lettering is the same on every computer.
const INTER_REGULAR: RelayFont = RelayFont::Outline {
    data: include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    index: 0,
    label: "Inter",
};
const INTER_SEMIBOLD: RelayFont = RelayFont::Outline {
    data: include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    index: 0,
    label: "Inter SemiBold",
};

/// The text group whose words are `content`.
fn text_group(d: &ProjectData, content: &str) -> Option<i64> {
    let says = |t: &patiocnc_core::model::TextSpec| t.content == content;
    let group = d.groups.iter().find(|g| g.text.as_ref().is_some_and(says));
    group.map(|g| g.id)
}

/// Each line is centred where the old one was: the name in Inter SemiBold, the two lines along the oval in Inter, on the same curve.
pub fn oval_sample() {
    let mut f = patiocnc_core::load_project(&std::fs::read_to_string(PATH).unwrap()).unwrap();
    let d = &mut f.data;
    if text_group(d, "PutiaCNC").is_none() {
        println!("{PATH}: already PatioCNC");
        return;
    }
    let foss = "free open source software";
    for (old, font, new) in [
        ("PutiaCNC", INTER_SEMIBOLD, "PatioCNC"),
        ("toolpath studio", INTER_REGULAR, "design and CAM"),
        (foss, INTER_REGULAR, foss),
    ] {
        let gid = text_group(d, old).unwrap_or_else(|| panic!("no text \"{old}\""));
        relay_group(d, gid, font, new, None).unwrap_or_else(|e| panic!("\"{old}\": {e}"));
    }
    std::fs::write(PATH, save_project(&f).unwrap()).unwrap();
    println!("{PATH}: re-laid as PatioCNC");
}

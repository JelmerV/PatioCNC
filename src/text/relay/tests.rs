use super::*;
use crate::model::ProjectData;
use crate::sample::{fill_kind, Kind};
use crate::shapes;
use crate::text::Affine;

const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const SEMIBOLD: RelayFont = RelayFont::Outline {
    data: INTER_SEMIBOLD,
    index: 0,
    label: "Inter SemiBold",
};
const FUTURAL: RelayFont = RelayFont::Line { id: "futural" };

fn sample(kind: Kind) -> ProjectData {
    let mut d = shapes::blank_project().data;
    fill_kind(&mut d, false, kind).expect("the sample fits the default machine");
    d
}

fn letters(d: &ProjectData, gid: i64) -> Vec<&LoopData> {
    d.loops.iter().filter(|l| l.grp == Some(gid)).collect()
}

fn bbox(d: &ProjectData, gid: i64) -> [f64; 4] {
    shapes::bbox_many(letters(d, gid)).expect("the text has letters")
}

fn text_group(d: &ProjectData) -> i64 {
    d.groups
        .iter()
        .find(|g| g.text.is_some())
        .map(|g| g.id)
        .expect("the sample has a text")
}

#[test]
fn straight_text_is_set_again_in_the_middle_of_the_old_one_on_its_baseline() {
    let mut d = sample(Kind::NamePlate);
    let gid = text_group(&d);
    let (before, ops) = (bbox(&d, gid), letters(&d, gid)[0].ops.clone());
    let others: Vec<LoopData> = d
        .loops
        .iter()
        .filter(|l| l.grp != Some(gid))
        .cloned()
        .collect();
    relay_group(&mut d, gid, SEMIBOLD, "PatioCNC", None).unwrap();
    let after = bbox(&d, gid);
    assert!(
        ((before[0] + before[2]) - (after[0] + after[2])).abs() < 0.002,
        "{before:?} {after:?}"
    );
    assert!((after[1] - before[1]).abs() < 0.002, "{before:?} {after:?}");
    let spec = d.groups[0].text.as_ref().unwrap();
    assert_eq!(
        (spec.content.as_str(), spec.font.as_str()),
        ("PatioCNC", "Inter SemiBold")
    );
    assert_eq!(d.groups[0].name, "Text: PatioCNC");
    // the letters of an outline font are closed shapes in the old letters' operation, with fresh, unique ids
    let new = letters(&d, gid);
    assert!(new
        .iter()
        .all(|l| l.closed() && l.ops == ops && l.id != crate::ids::ObjectId::NONE));
    let ids: crate::selection::Selection = d.loops.iter().map(|l| l.id).collect();
    assert_eq!(ids.len(), d.loops.len());
    // nothing else moved
    let kept: Vec<&LoopData> = d.loops.iter().filter(|l| l.grp != Some(gid)).collect();
    assert_eq!(kept.len(), others.len());
    assert!(kept.iter().zip(&others).all(|(a, b)| a.pts == b.pts));
    // and the operation cuts the new letters
    let out = crate::generate(&d, crate::Units::Metric).unwrap();
    assert!(!out.lines.is_empty());
}

#[test]
fn with_the_old_font_the_new_letters_follow_the_moves_and_turns_since() {
    let mut d = sample(Kind::NamePlate);
    let gid = text_group(&d);
    let turn = Affine::compose(90f64.to_radians(), [1.0, 0.0, 0.0, 1.0], [150.0, 20.0]);
    for l in d.loops.iter_mut().filter(|l| l.grp == Some(gid)) {
        apply_affine(std::slice::from_mut(l), &turn);
    }
    let before = bbox(&d, gid);
    relay_group(&mut d, gid, FUTURAL, "PatioCNC", Some(FUTURAL)).unwrap();
    let after = bbox(&d, gid);
    // turned a quarter: the text runs up the drawing, round the same middle (both words are centred and as wide, nearly)
    assert!(
        after[3] - after[1] > 3.0 * (after[2] - after[0]),
        "{after:?}"
    );
    assert!(((before[1] + before[3]) - (after[1] + after[3])).abs() < 2.0);
    assert!((before[2] - after[2]).abs() < 0.5, "{before:?} {after:?}");
    let spec = d.groups[0].text.as_ref().unwrap();
    assert_eq!(spec.font, "Single line · Sans");
    // a single-line font draws open strokes
    assert!(letters(&d, gid).iter().any(|l| !l.closed()));
}

#[test]
fn as_many_letters_keep_their_ids_and_text_along_a_shape_follows_the_shape() {
    let mut d = sample(Kind::Oval);
    let gid = d
        .groups
        .iter()
        .find(|g| g.text.as_ref().is_some_and(|t| t.flow == Flow::Shape))
        .map(|g| g.id)
        .unwrap();
    let before = bbox(&d, gid);
    let regular = RelayFont::Outline {
        data: INTER_REGULAR,
        index: 0,
        label: "Inter",
    };
    relay_group(&mut d, gid, regular, "design and CAM", None).unwrap();
    let after = bbox(&d, gid);
    // the same band of the oval: the top line stays at the top (another font's ascenders reach a little higher or lower), across
    // the middle
    assert!((before[3] - after[3]).abs() < 2.0, "{before:?} {after:?}");
    assert!(
        ((before[0] + before[2]) - (after[0] + after[2])).abs() < 3.0,
        "{before:?} {after:?}"
    );
    // the same words again, in the same font: as many shapes, so every one keeps its id
    let ids: Vec<u64> = letters(&d, gid).iter().map(|l| l.id.get()).collect();
    let pts: Vec<Vec<i64>> = letters(&d, gid).iter().map(|l| l.pts.to_vec()).collect();
    relay_group(&mut d, gid, regular, "design and CAM", None).unwrap();
    assert_eq!(
        letters(&d, gid)
            .iter()
            .map(|l| l.id.get())
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        letters(&d, gid)
            .iter()
            .map(|l| l.pts.clone())
            .collect::<Vec<_>>(),
        pts
    );
}

#[test]
fn a_group_that_is_no_text_or_a_turned_flow_without_its_font_changes_nothing() {
    let mut d = sample(Kind::NamePlate);
    let gid = text_group(&d);
    let was = d.clone();
    assert!(relay_group(&mut d, gid + 7, SEMIBOLD, "PatioCNC", None).is_err());
    if let Some(t) = d.groups[0].text.as_mut() {
        t.flow = Flow::Arc;
    }
    let arc = d.clone();
    assert!(relay_group(&mut d, gid, SEMIBOLD, "PatioCNC", None).is_err());
    assert_eq!(d, arc);
    d.groups[0].text = was.groups[0].text.clone();
    assert_eq!(d, was);
}

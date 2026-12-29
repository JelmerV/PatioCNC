//! What the banner says about a new size of a sheet, and the size while a group is open.
use super::*;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes::{bbox, translate};

const REFUSED: &str = "Another sheet would be cut differently";
const ONE: &str = "1 object that lay beside the sheets is now cut from this sheet.";
const TWO: &str = "2 objects that lay beside the sheets are now cut from this sheet.";

/// Three sheets, with parts whose left edges are at `at` mm. Those of the first two make a group, `linked` or not, and it is returned.
fn with_group(at: &[f64], linked: bool) -> (Rig, ObjectId) {
    let mut rig = rig(3, 1.);
    // the samples' tools and machine stay as they are
    (
        rig.app.libs.keep_project_tools,
        rig.app.libs.keep_project_machine,
    ) = (true, true);
    rig.app.edit(None, |d| {
        d.loops.truncate(at.len());
        for (l, x) in d.loops.iter_mut().zip(at) {
            let left = bbox(l).unwrap()[0];
            translate(l, x - left, 0.);
        }
    });
    let two = rig.app.doc.data().loops[..2].iter().map(|l| l.id).collect();
    rig.app.doc.set_selection(two);
    rig.app.make_part_from_selection();
    let group = rig.app.doc.data().instances[0].id;
    if linked {
        rig.app.edit(None, |d| {
            patiocnc_core::parts::duplicate_instance(d, group, 0., 1000.);
        });
    }
    rig.app.doc.sel_mut().clear();
    rig.app.ui.error = None;
    rig.app.pick_sheet(ObjectId::NONE);
    rig.settle();
    (rig, group)
}

fn enter(rig: &mut Rig, width: &str) {
    rig.type_over("w", width);
    rig.frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]);
    rig.settle();
}

fn said(rig: &Rig) -> &str {
    rig.app.ui.error.as_deref().unwrap_or_default()
}

/// A size that is refused says why, whatever the banner said, and the next size that is accepted takes that away.
#[test]
fn a_refused_size_is_told_until_one_is_accepted() {
    let (mut rig, _) = with_group(&[10., 510., 710.], true);
    rig.app
        .say(crate::app::Level::Warning, "Something else".into());
    rig.settle();
    enter(&mut rig, "340");
    assert_eq!(rig.widths(), [200., 200., 200.]);
    assert!(said(&rig).starts_with(REFUSED), "{}", said(&rig));

    enter(&mut rig, "190");
    assert_eq!(rig.widths(), [190., 200., 200.]);
    assert_eq!(said(&rig), "");

    // one that takes in something says that instead, and undo takes the message along
    enter(&mut rig, "340");
    assert!(said(&rig).starts_with(REFUSED), "{}", said(&rig));
    let third = sheets::all(rig.app.doc.data())[2].id;
    rig.app.pick_sheet(third);
    rig.settle();
    enter(&mut rig, "300");
    assert_eq!((rig.widths(), said(&rig)), (vec![190., 200., 300.], ONE));
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::Undo);
    rig.settle();
    assert_eq!((rig.widths(), said(&rig)), (vec![190., 200., 200.], ""));

    // a message about something else stays when a size has nothing to say
    rig.app
        .say(crate::app::Level::Warning, "Something else".into());
    enter(&mut rig, "180");
    assert_eq!((rig.widths()[2], said(&rig)), (180., "Something else"));
}

/// What a sheet takes in while its size is typed or stepped counts for the whole step that one undo takes back.
#[test]
fn what_a_growing_sheet_takes_in_counts_per_step() {
    let (mut rig, _) = with_group(&[10., 260., 701., 720.], false);
    let third = sheets::all(rig.app.doc.data())[2].id;
    let size = |rig: &mut Rig, w: f64| {
        let stock = sheets::or_first(rig.app.doc.data(), third).stock.clone();
        let intent = patiocnc_core::commands::panel::Intent::Sheet(
            third,
            patiocnc_core::model::Stock { w, ..stock },
        );
        let doc = &rig.app.doc;
        let was = doc.in_continuous().then(|| doc.edit_ver());
        let r = patiocnc_core::commands::panel::apply(&mut rig.app.doc, &intent);
        let note = rig.app.command(r).flatten();
        rig.app.say_of_board(was, &intent, note);
        rig.app.ui.error.clone()
    };
    let steps = rig.app.doc.history().undo_len();
    let told = [200.5, 215., 235., 215., 200.5].map(|w| size(&mut rig, w));
    let want = [None, Some(ONE), Some(TWO), Some(ONE), None];
    assert_eq!(told.each_ref().map(Option::as_deref), want);
    rig.app.doc.end_continuous();
    assert_eq!(rig.app.doc.history().undo_len(), steps + 1);
    assert_eq!(size(&mut rig, 215.).as_deref(), Some(ONE));
    rig.app.doc.end_continuous();
    assert_eq!(size(&mut rig, 235.).as_deref(), Some(ONE), "a new step");
}

/// The drawing of an opened group does not show what a larger sheet would push away: the size waits until the group is closed.
#[test]
fn a_sheet_keeps_its_size_while_a_group_is_open() {
    let (mut rig, group) = with_group(&[10., 465., 520.], true);
    let before = rig.app.doc.data().clone();
    rig.app.enter_part_edit(group);
    rig.settle();
    enter(&mut rig, "340");
    assert_eq!((rig.widths(), said(&rig)), (vec![200., 200., 200.], ""));
    // what a refused size said while the group was open goes with it
    let waits = "Finish editing the group first";
    rig.app.say(crate::app::Level::Warning, waits.into());
    assert!(rig.app.finish_part_edit());
    assert_eq!(said(&rig), "");
    rig.settle();
    assert_eq!(rig.app.doc.data(), &before);
    rig.app.doc.sel_mut().clear();
    rig.settle();
    enter(&mut rig, "190");
    assert_eq!(rig.widths()[0], 190.);
}

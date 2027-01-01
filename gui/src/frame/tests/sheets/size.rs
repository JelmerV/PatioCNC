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

    // so does one of another sheet
    enter(&mut rig, "340");
    assert!(said(&rig).starts_with(REFUSED), "{}", said(&rig));
    let second = sheets::all(rig.app.doc.data())[1].id;
    rig.app.pick_sheet(second);
    rig.settle();
    enter(&mut rig, "190");
    assert_eq!((rig.widths(), said(&rig)), (vec![190., 190., 200.], ""));
    enter(&mut rig, "200");
    rig.app.pick_sheet(ObjectId::NONE);
    rig.settle();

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
        let was = rig.app.board_before(third);
        let r = patiocnc_core::commands::panel::apply(&mut rig.app.doc, &intent);
        let note = rig.app.command(r).flatten();
        rig.app.say_of_board(&was, note);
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

impl Rig {
    /// Clicks the Undo button of the message in the banner.
    fn undo_in_banner(&mut self) {
        let below = |p: &egui::Pos2| p.y > crate::csd::HEADER_H;
        let at = (self.labels.iter()).find(|(t, p)| t == "Undo" && below(p));
        let at = at.expect("the button").1;
        self.click(at);
    }
}

/// The message about what a sheet took in stays while the next sizes leave that on it, and its Undo takes back all of them: entered,
/// typed and not entered, or undone in between.
#[test]
fn what_a_sheet_took_in_stays_said_at_the_next_size() {
    let start = || {
        let (mut rig, _) = with_group(&[10., 260., 701., 720.], false);
        let third = sheets::all(rig.app.doc.data())[2].id;
        rig.app.pick_sheet(third);
        rig.settle();
        enter(&mut rig, "215");
        assert_eq!(said(&rig), ONE);
        rig
    };
    let size = |rig: &Rig| {
        let s = sheets::all(rig.app.doc.data())[2].stock;
        [s.w, s.h]
    };
    // one more size, and one that is typed only
    for (height, typed) in [
        (None, None),
        (Some("120"), None),
        (None, Some("130")),
        (Some("120"), Some("130")),
    ] {
        let mut rig = start();
        let before = rig.app.doc.history().undo_len() - 1;
        if let Some(h) = height {
            rig.type_over("h", h);
            rig.frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]);
            rig.settle();
            assert_eq!((size(&rig), said(&rig)), ([215., 120.], ONE));
        }
        if let Some(h) = typed {
            rig.type_over("h", h);
        }
        rig.undo_in_banner();
        assert_eq!(
            (size(&rig), said(&rig)),
            ([200., 100.], ""),
            "{height:?} {typed:?}"
        );
        assert_eq!(rig.app.doc.history().undo_len(), before);
    }
    // a size that puts it out again takes the message along, and so does an undo
    let mut rig = start();
    enter(&mut rig, "200.5");
    assert_eq!(said(&rig), "");
    let mut rig = start();
    rig.type_over("h", "120");
    rig.frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]);
    rig.settle();
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::Undo);
    rig.settle();
    assert_eq!((size(&rig), said(&rig)), ([215., 100.], ""));
}

/// An Undo that could take back another thing than sizes, or not get back to the size before, is not offered.
#[test]
fn the_undo_of_what_a_sheet_took_in_stops_at_other_steps() {
    let start = || {
        let (mut rig, _) = with_group(&[10., 260., 701., 720.], false);
        let third = sheets::all(rig.app.doc.data())[2].id;
        rig.app.pick_sheet(third);
        rig.settle();
        enter(&mut rig, "215");
        assert_eq!(said(&rig), ONE);
        rig
    };
    for (row, to) in [("t", "18"), ("sheet_name", "Door")] {
        let mut rig = start();
        rig.type_over(row, to);
        rig.frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]);
        rig.settle();
        assert_eq!(said(&rig), "", "{row}");
    }
    let mut rig = start();
    let third = sheets::all(rig.app.doc.data())[2].id;
    let mut lost = None;
    for n in 0..70u32 {
        let was = rig.app.board_before(third);
        let mut stock = sheets::all(rig.app.doc.data())[2].stock.clone();
        stock.h = 101. + f64::from(n);
        let intent = patiocnc_core::commands::panel::Intent::Sheet(third, stock);
        let r = patiocnc_core::commands::panel::apply(&mut rig.app.doc, &intent);
        let note = rig.app.command(r).flatten();
        rig.app.say_of_board(&was, note);
        rig.app.doc.end_continuous();
        // as long as it is offered, it gets back to where the sheet was
        let steps = rig.app.doc.history().undo_len();
        if said(&rig).is_empty() {
            lost = lost.or(Some(n));
        }
        assert!(lost.is_some() || steps > n as usize, "{n} {steps}");
    }
    assert!(lost.is_some_and(|n| n > 50), "{lost:?}");
}

/// A relief that waited beside the sheets is named too, when something carves it.
#[test]
fn a_sheet_that_takes_in_the_relief_says_so() {
    use patiocnc_core::opkind::OpKind;
    for (kind, want) in [
        (
            OpKind::Relief,
            "The relief that lay beside the sheets is now carved from this sheet.",
        ),
        (
            OpKind::Photo,
            "The picture that lay beside the sheets is now carved from this sheet.",
        ),
        (OpKind::Outside, ""),
    ] {
        let (mut rig, _) = with_group(&[10., 260.], false);
        rig.app.edit(None, |d| {
            d.relief = Some(patiocnc_core::model::Relief {
                name: "r".into(),
                nx: 2,
                ny: 2,
                res: 10.,
                zmax: 1.,
                hm: "AAAAAAAAAAA=".into(),
                x: 705.,
                y: 10.,
                scale: 1.,
                edge: false,
            });
            let mut o = d.ops[0].clone();
            o.id = patiocnc_core::ids::OperationId::from_wire(77).unwrap();
            o.p.kind = kind;
            d.ops.push(o);
        });
        let third = sheets::all(rig.app.doc.data())[2].id;
        rig.app.pick_sheet(third);
        rig.settle();
        enter(&mut rig, "260");
        assert_eq!(said(&rig), want);
    }
}

/// A new sheet for a plug comes in view, and what lies beside the sheets from then on is said, with an Undo.
#[test]
fn a_new_sheet_for_a_plug_is_shown_and_says_what_waits() {
    let mut rig = rig(1, 1.);
    // the samples' tools and machine stay as they are
    (
        rig.app.libs.keep_project_tools,
        rig.app.libs.keep_project_machine,
    ) = (true, true);
    rig.app.edit(None, |d| translate(&mut d.loops[5], 300., 0.));
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into());
    let before = rig.app.doc.data().clone();
    rig.app.add_linked_inlay();
    assert!(rig.app.canvas.fit_pending);
    assert_eq!(rig.app.doc.data().sheets.len(), 1);
    let want = "With a second sheet, 1 object beside the sheets is no longer cut.";
    assert_eq!(said(&rig), want);
    rig.settle();
    rig.undo_in_banner();
    assert_eq!(rig.app.doc.data().loops, before.loops);
    assert_eq!(said(&rig), "");

    // from an opened group, which closes: what is beside it counts, and no Undo that would take back all that was done in the group
    let group = (rig.app.doc.data().loops[..2].iter().map(|l| l.id)).collect();
    rig.app.doc.set_selection(group);
    rig.app.make_part_from_selection();
    let group = rig.app.doc.data().instances[0].id;
    rig.settle();
    rig.app.enter_part_edit(group);
    rig.settle();
    let first = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([first].into());
    rig.app.add_linked_inlay();
    rig.settle();
    assert!(!rig.app.part_editing());
    assert_eq!(rig.app.doc.data().sheets.len(), 1);
    assert_eq!((said(&rig), rig.app.ui.undo_offer), (want, None));
    // the message goes once it may no longer be so
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::Undo);
    rig.settle();
    assert!(rig.app.doc.data().sheets.is_empty());
    assert_eq!(said(&rig), "");
}

/// The first size of a project that was just opened counts as a step while it is still open.
#[test]
fn what_a_sheet_took_in_stays_said_in_a_project_just_opened() {
    let (mut rig, _) = with_group(&[10., 260., 701., 720.], false);
    let mut file = patiocnc_core::shapes::blank_project();
    file.data = rig.app.doc.data().clone();
    rig.app.doc = patiocnc_core::document::Document::new(file, String::new());
    let third = sheets::all(rig.app.doc.data())[2].id;
    rig.app.pick_sheet(third);
    rig.settle();
    assert_eq!(rig.app.doc.history().undo_len(), 0);
    enter(&mut rig, "215");
    rig.type_over("h", "120");
    rig.frame(vec![press(egui::Key::Enter, egui::Modifiers::NONE)]);
    rig.settle();
    assert_eq!(said(&rig), ONE);
    rig.undo_in_banner();
    let s = sheets::all(rig.app.doc.data())[2].stock;
    assert_eq!(([s.w, s.h], said(&rig)), ([200., 100.], ""));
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

//! Which sheets the export window leaves out.
use patiocnc_core::{ids::ObjectId, sheets, ProjectData};
use std::collections::BTreeSet;

/// The sheets without their tick. The window can stay open during an edit, and the first sheet always has the same id: when it
/// is removed, or that is undone, the id is another sheet's. The second one shows that, because it is the one that takes the
/// first place. The ticks then no longer count, and with one sheet there are none.
#[derive(Debug, Clone, Default, Hash)]
pub struct Ticks {
    out: BTreeSet<ObjectId>,
    /// The second sheet when they were set.
    second: Option<ObjectId>,
    again: bool,
}

fn second(d: &ProjectData) -> Option<ObjectId> {
    sheets::all(d).get(1).map(|s| s.id)
}

impl Ticks {
    /// Whether sheet `id` is not exported.
    pub fn skips(&self, d: &ProjectData, id: ObjectId) -> bool {
        self.out.contains(&id) && self.second.is_some() && self.second == second(d)
    }

    /// The person set or took away the tick of sheet `id`.
    pub fn set(&mut self, d: &ProjectData, id: ObjectId, on: bool) {
        self.renew(d);
        self.again = false;
        match on {
            true => self.out.remove(&id),
            false => self.out.insert(id),
        };
    }

    /// Lets go of ticks that no longer count. True when that ticked every sheet again, which the window then says.
    pub fn renew(&mut self, d: &ProjectData) -> bool {
        let now = second(d);
        if self.second == now {
            return false;
        }
        self.second = now;
        let had = !self.out.is_empty();
        self.out.clear();
        self.again |= had;
        had && now.is_some()
    }

    /// Whether the window has to say that every sheet is ticked again.
    pub fn again(&self) -> bool {
        self.again
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{drawn, sheets, written};
    use crate::app::actions::ActionId;
    use crate::app::App;
    use patiocnc_core::i18n::tr;
    use patiocnc_core::ids::ObjectId;

    const AGAIN: &str = "The sheets changed, so all of them are ticked again.";

    fn ids(a: &App) -> Vec<ObjectId> {
        (patiocnc_core::sheets::all(a.doc.data()).iter())
            .map(|s| s.id)
            .collect()
    }

    /// The window is open, and sheet `k` has no tick.
    fn without(a: &mut App, k: usize) {
        a.ui.win.export = true;
        let id = ids(a)[k];
        a.ui.export_ticks.set(a.doc.data(), id, false);
        assert!(!drawn(a).iter().any(|t| t == tr(AGAIN)));
    }

    fn worked_out(a: &mut App) {
        a.after_doc_edit();
        a.regenerate();
        a.finish_checks();
    }

    /// The places of the sheets that an export writes.
    fn exported(a: &App) -> Vec<usize> {
        let snap = a.capture_export_snapshot().expect("something to export");
        snap.parts.iter().map(|p| p.index).collect()
    }

    /// The first sheet goes, so another one gets its id: neither its tick nor the tick of the others may go to the wrong sheet
    /// without a word. The window says that all are ticked, and an export that was already asked for waits for that.
    #[test]
    fn removing_the_first_sheet_ticks_all_and_says_so() {
        for k in [0, 1] {
            let mut a = sheets();
            without(&mut a, k);
            a.set_active_sheet(ObjectId::NONE);
            a.remove_sheet();
            worked_out(&mut a);
            a.ui.export_ack = Some(a.checks_key());
            assert_eq!(exported(&a), [0, 1], "sheet {k} was not ticked");
            a.export_from_window();
            assert!(a.ui.dlg.is_none(), "nothing is written before it is said");
            assert!(drawn(&mut a).iter().any(|t| t == tr(AGAIN)));
            // the undo puts the sheets back: all of them ticked
            a.run_action(&Default::default(), ActionId::Undo);
            worked_out(&mut a);
            assert_eq!(exported(&a), [0, 1, 2]);
            assert!(drawn(&mut a).iter().any(|t| t == tr(AGAIN)));
            without(&mut a, 2);
            assert_eq!(exported(&a), [0, 1]);
        }
    }

    /// The question before the export lies over the window: a removal and its undo there show the same second sheet again, and the ticks
    /// still go, with the word for it.
    #[test]
    fn ticks_do_not_go_silently_under_the_question() {
        let mut a = sheets();
        without(&mut a, 0);
        a.ui.win.export_warn = true;
        a.set_active_sheet(ObjectId::NONE);
        a.remove_sheet();
        worked_out(&mut a);
        drawn(&mut a);
        a.run_action(&Default::default(), ActionId::Undo);
        worked_out(&mut a);
        drawn(&mut a);
        a.ui.win.export_warn = false;
        assert_eq!(exported(&a), [0, 1, 2]);
        assert!(drawn(&mut a).iter().any(|t| t == tr(AGAIN)));
    }

    /// A sheet after the second one goes or comes: the first is still the first, so the ticks stay.
    #[test]
    fn ticks_stay_when_a_later_sheet_is_removed() {
        let mut a = sheets();
        without(&mut a, 0);
        let last = ids(&a)[2];
        a.set_active_sheet(last);
        a.remove_sheet();
        worked_out(&mut a);
        assert!(!drawn(&mut a).iter().any(|t| t == tr(AGAIN)));
        assert_eq!(exported(&a), [1]);
    }

    /// With one sheet there are no ticks, whatever was set before the others went, and another project starts with all of them.
    #[test]
    fn one_sheet_or_another_project_has_every_tick() {
        let mut a = sheets();
        without(&mut a, 0);
        while ids(&a).len() > 1 {
            a.set_active_sheet(ids(&a)[1]);
            a.remove_sheet();
        }
        worked_out(&mut a);
        assert!(!a.none_ticked() && exported(&a) == [0]);
        assert!(!drawn(&mut a).iter().any(|t| t == tr(AGAIN)));
        assert_eq!(written(&mut a, "ticks-one").len(), 1);

        let mut a = sheets();
        without(&mut a, 0);
        // as a file is opened: the same sheets, so the same ids
        let file = a.doc.file().clone();
        a.doc.replace(file, String::new());
        a.reset_after_load();
        worked_out(&mut a);
        assert_eq!(exported(&a), [0, 1, 2]);
    }
}

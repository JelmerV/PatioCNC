//! The Z zero of a job's sheets. Each sheet has its own, but the files of one job are easily zeroed all in the same way.
use crate::model::{ProjectData, Stock};
use crate::modes::ZZero;

/// Whether two stocks have their Z0 in the same place: both on the top, or as high above the bottom.
pub(crate) fn same_z_zero(a: &Stock, b: &Stock) -> bool {
    match (ZZero::of(&a.zm), ZZero::of(&b.zm)) {
        (ZZero::Height, ZZero::Height) => (a.zh - b.zh).abs() < 1e-9,
        (x, y) => x == y,
    }
}

/// After the first sheet's stock changed from `old`: the sheets that had their Z0 where the first had it follow it, so the files of a job
/// are zeroed the same way. A sheet that was given another Z zero keeps it, and the checks warn about it (`checks::zeros`).
pub(crate) fn follow_z_zero(d: &mut ProjectData, old: &Stock) {
    let (zm, zh) = (d.stock.zm.clone(), d.stock.zh);
    if (zm.as_str(), zh) == (old.zm.as_str(), old.zh) {
        return;
    }
    for s in (d.sheets.iter_mut()).filter(|s| same_z_zero(&s.stock, old)) {
        s.stock.zm.clone_from(&zm);
        s.stock.zh = zh;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::{run_sheet, Kind};
    use crate::commands::panel::{apply, Intent};
    use crate::document::Document;
    use crate::history::Scope;
    use crate::model::Units;
    use crate::opkind::OpKind;
    use crate::shapes::{self, blank_project, new_rect};
    use crate::sheets::PlugPlace;

    /// A pocket and its plug on a sheet of its own.
    fn inlay_on_two_sheets() -> ProjectData {
        let mut f = blank_project();
        let d = &mut f.data;
        d.stock.zm = "top".into();
        d.loops
            .push(new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
        crate::ids::normalize(d);
        let sel = d.loops.iter().map(|l| l.id).collect();
        assert!(shapes::add_operation(d, &sel, OpKind::Inlay).is_none());
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        shapes::put_plug_on_sheet(d, pocket, plug, &PlugPlace::OwnBoard).unwrap();
        f.data
    }

    fn z_zeros(d: &ProjectData) -> [(String, f64); 2] {
        [&d.stock, &d.sheets[0].stock].map(|s| (s.zm.clone(), s.zh))
    }

    /// The sheets that the checks say are zeroed otherwise than the first one that is cut.
    fn mismatches(d: &ProjectData) -> Vec<usize> {
        let made = crate::sheets::generate(d, Units::Metric).unwrap();
        (made.iter())
            .filter(|s| {
                let found = run_sheet(d, s.index, &s.data, &s.out);
                found.iter().any(|f| f.kind == Kind::ZeroMismatch)
            })
            .map(|s| s.index)
            .collect()
    }

    /// Zeroed on the bed, a file that counts from its sheet's top would cut the whole sheet's thickness into the bed.
    #[test]
    fn a_sheet_follows_the_z_zero_of_the_first_and_one_that_differs_is_warned_about() {
        let mut f = blank_project();
        f.data = inlay_on_two_sheets();
        assert!(mismatches(&f.data).is_empty());
        let mut doc = Document::new(f, String::new());
        let before = doc.data().clone();
        let mut stock = before.stock.clone();
        (stock.zm, stock.zh) = ("h".into(), 0.0);
        apply(&mut doc, &Intent::Stock(stock)).unwrap();
        doc.end_continuous();
        let bed = ("h".to_string(), 0.0);
        assert_eq!(z_zeros(doc.data()), [bed.clone(), bed.clone()]);
        assert!(mismatches(doc.data()).is_empty());
        let plug = &crate::sheets::generate(doc.data(), Units::Metric).unwrap()[1].out;
        assert!(plug.lines.iter().any(|l| l.contains("Z0 = stock bottom")));
        // one step
        assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), before);

        // a sheet that was given another zero keeps it, as does one in a file made that way, and the job says so
        let mut d = before;
        (d.stock.zm, d.stock.zh) = bed.clone();
        assert_eq!(mismatches(&d), [1]);
        let mut f = blank_project();
        f.data = d.clone();
        let opened = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
        assert_eq!(
            z_zeros(&opened.data),
            z_zeros(&d),
            "opening changes nothing"
        );
        let mut doc = Document::new(opened, String::new());
        let mut stock = d.stock.clone();
        stock.zh = 2.0;
        apply(&mut doc, &Intent::Stock(stock)).unwrap();
        assert_eq!(
            z_zeros(doc.data()),
            [("h".into(), 2.0), ("top".into(), 0.0)]
        );
        // a new board starts with the first one's
        let new = crate::sheets::plug_stock(&d.stock);
        assert_eq!((new.zm, new.zh), bed);
        // nothing to mix up when only one of them is cut
        let pocket = d.ops[0].id;
        d.loops.retain(|l| !l.uses_operation(pocket));
        for g in &mut d.groups {
            g.linked = None;
        }
        assert!(mismatches(&d).is_empty());
    }
}

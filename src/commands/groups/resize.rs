//! Resizing groups in place, and Fit to stock.
use super::{afterwards, ask, sound, step, why, Answer, Done, Plan, Refused};
use crate::commands::{run_continuous, Outcome};
use crate::document::Document;
use crate::i18n::{n_, tr, tr_f};
use crate::model::ProjectData;
use crate::parts::regroup::{fit, inside, instances, path, placed, rebase};
use crate::parts::{translate_selection, SEARCH_WORK};
use crate::selection::Selection;
use crate::shapes::linked::{self, Memo};
use crate::why::groups as reasons;

/// Resize: the selected shapes, and those in the selected groups at any depth, from box `old` to box `new` (mm on the stock), as loose
/// shapes are resized. Curves stay curves. Groups with linked copies are refused.
pub fn resize_unlinked(
    doc: &mut Document,
    sel: &Selection,
    old: [f64; 4],
    new: [f64; 4],
) -> Answer {
    step(doc, tr("Resize"), |d, memo| resized(d, sel, old, new, memo))
}

/// One frame of dragging a resize handle: `start`, the project when the drag began, resized from box `old` to box `new`. Joins the
/// open gesture; `Document::end_continuous` or `cancel_continuous` closes it.
pub fn resize_drag(
    doc: &mut Document,
    start: &ProjectData,
    sel: &Selection,
    old: [f64; 4],
    new: [f64; 4],
) -> Answer {
    let Plan { data, done } = resized(start, sel, old, new, doc.linked_memo())?;
    let out = run_continuous(doc, Some(tr("Resize")), |d| *d = data).map_err(Refused::Edit)?;
    Ok(Outcome {
        value: done,
        changed: out.changed,
        revision: out.revision,
    })
}

/// Fit to stock: the selection is made smaller when it is larger than the stock, and centred on it: on the
/// sheet it lies on, or the first. A group with linked copies that is small enough only moves.
pub fn fit_to_stock(doc: &mut Document, sel: &Selection) -> Answer {
    step(doc, tr("Fit to stock"), |d, memo| {
        ask(reasons::fit_to_stock(d, sel))?;
        let scope = reasons::scope(d, sel).map_err(why)?;
        let all = reasons::whole(d, scope, sel);
        let bbox = crate::parts::regroup::bbox(d, &all);
        let b = bbox.ok_or_else(|| why(n_("There is nothing to fit to the stock")))?;
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let sheet = crate::sheets::at(d, b);
        let [x, y] = [sheet.x, sheet.y];
        let (sw, sh) = (sheet.stock.w, sheet.stock.h);
        // a straight line has no height, and fits by its length
        let k = (sw / w).min(sh / h).min(1.0);
        if k >= 1.0 && reasons::resize(d, sel).is_some() {
            let grid = |v: f64| (v * crate::shapes::S).round() / crate::shapes::S;
            let mut data = d.clone();
            let by = [x + (sw - w) / 2.0 - b[0], y + (sh - h) / 2.0 - b[1]].map(grid);
            translate_selection(&mut data, &all, by[0], by[1]);
            let done = Done {
                selection: sel.clone(),
                ..Done::default()
            };
            return Ok(Plan { data, done });
        }
        let (nw, nh) = (w * k, h * k);
        let [l, r] = [x + (sw - nw) / 2.0, x + (sw + nw) / 2.0];
        let [b0, t] = [y + (sh - nh) / 2.0, y + (sh + nh) / 2.0];
        resized(d, sel, b, [l, b0, r, t], memo)
    })
}

fn resized(
    before: &ProjectData,
    sel: &Selection,
    old: [f64; 4],
    new: [f64; 4],
    memo: &Memo,
) -> Result<Plan, Refused> {
    ask(reasons::resize(before, sel))?;
    let finite = old.iter().chain(&new).all(|v| v.is_finite());
    // a side that has no length keeps none
    let shrinks = |a: usize, b: usize| old[b] - old[a] > 1e-9 && new[b] - new[a] <= 0.0;
    if !finite || shrinks(0, 2) || shrinks(1, 3) {
        return Err(why(n_("The new size must be more than zero")));
    }
    let scope = reasons::scope(before, sel).map_err(why)?;
    let all = reasons::whole(before, scope, sel);
    let mut w = before.clone();
    let mut work = SEARCH_WORK;
    let tops: Selection = (instances(before, scope).iter().map(|i| i.id))
        .filter(|id| all.contains(id))
        .collect();
    // everything in the drawing's coordinates, each group before those in it
    let within = inside(before, &tops);
    let mut way = path(before, scope).unwrap_or_default();
    way.extend(&within);
    if let Some((name, _)) = rebase(&mut w, &way, &mut work).into_iter().next() {
        return Err(Refused::Why(tr_f("{name} is made again from its settings, and in a group that is turned or mirrored it would not come out the same after resizing. Turn or mirror the group back first.", &[("name", &name)])));
    }
    let mut shapes = all.clone();
    let mut scopes = vec![scope];
    for id in within {
        if let Some(part) = placed(&w, id).map(|i| i.part) {
            scopes.push(Some(part));
            let own = w.parts.iter().find(|p| p.id == part);
            shapes.extend(own.iter().flat_map(|p| &p.loops).map(|l| l.id));
        }
    }
    for scope in scopes {
        fit(&mut w, scope, &shapes, old, new, &mut work);
    }
    let mut now = afterwards(before, &w);
    linked::refresh_with(&mut now, &mut memo.clone());
    sound(before, &now)?;
    let done = Done {
        selection: sel.clone(),
        ..Done::default()
    };
    Ok(Plan { data: w, done })
}

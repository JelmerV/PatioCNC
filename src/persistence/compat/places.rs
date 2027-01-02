//! Manual tabs and chosen starts of PutiaCNC, which it kept as numbers of the whole outline.
use super::{part, Probe, Unreadable};
use crate::model::{LoopData, Place, ProjectData};
use crate::shapes::{bbox, places};
use serde::Deserialize;

/// A manual tab: a point of the box of its shape (0 to 1), or of the Part it is in (mm).
#[derive(Deserialize)]
struct Tab {
    #[serde(alias = "x")]
    u: f64,
    #[serde(alias = "y")]
    v: f64,
}

/// The place on the outline of the shape nearest to `p`; none for a shape that has no outline, and for one that is not there.
fn on(l: Option<&LoopData>, p: impl Fn(&LoopData) -> Option<[f64; 2]>) -> Option<Place> {
    l.and_then(|l| places::nearest(l, p(l)?))
}

/// compat(L-PROJ-07): see docs/legacy.md. A manual tab was a point of its shape's box, or of its Part, and stood on the place of the
/// outline nearest to it; a chosen start was the part of the way round. Each goes onto the edge it was on, once, here. Runs before
/// anything changes the lists the file has.
pub(crate) fn places_of_tabs_and_starts(
    d: &mut ProjectData,
    probe: &Probe,
) -> Result<(), Unreadable> {
    #[derive(Deserialize)]
    struct Op {
        #[serde(default)]
        p: Params,
    }
    #[derive(Deserialize, Default)]
    struct Params {
        #[serde(default, rename = "tabPts")]
        tab_pts: Option<Vec<Tab>>,
    }
    let ops = probe.ops.map(|o| part::<Vec<Op>>("ops", o)).transpose()?;
    for (o, read) in d.ops.iter_mut().zip(ops.unwrap_or_default()) {
        let (Some(tabs), Some(read)) = (&mut o.p.tab_pts, read.p.tab_pts) else {
            continue;
        };
        let mut read = read.into_iter();
        tabs.retain_mut(|t| {
            let at = read.next().and_then(|Tab { u, v }| {
                let of = d.loops.iter().find(|l| l.id == t.s);
                on(of, |l| {
                    bbox(l).map(|b| [b[0] + u * (b[2] - b[0]), b[1] + v * (b[3] - b[1])])
                })
            });
            at.map(|at| t.place = at).is_some()
        });
    }
    for (p, raw) in d.parts.iter_mut().zip(&probe.part_tabs) {
        let read = raw.map(|r| part::<Vec<Tab>>("parts.tabs", r)).transpose()?;
        let mut read = read.unwrap_or_default().into_iter();
        let loops = &p.loops;
        p.tabs.retain_mut(|t| {
            let at = (read.next())
                .and_then(|Tab { u, v }| on(loops.iter().find(|l| l.id == t.s), |_| Some([u, v])));
            at.map(|at| t.place = at).is_some()
        });
    }
    for l in (d.loops.iter_mut()).chain(d.parts.iter_mut().flat_map(|p| &mut p.loops)) {
        l.start = l.start.and_then(|s| places::round(l, s.at));
    }
    Ok(())
}

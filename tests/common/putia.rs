//! compat(L-PROJ-07): a project as PutiaCNC would have written it: a manual tab as a point of the box of its shape, or of its Part in
//! mm, and a chosen start as the part of the way round.
use patiocnc_core::model::{LoopData, Place, ProjectData, ProjectFile};
use patiocnc_core::shapes::{self, places};
use serde_json::{json, Value};

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far round the outline of `l` its place is (0 to 1).
pub fn way_round(l: &LoopData, place: &Place) -> f64 {
    let (at, _) = places::point_at(l, place).expect("a place");
    let mut pts = shapes::points(l);
    if l.closed() {
        pts.push(pts[0]);
    }
    let node = places::points_of(l, [place.node])[0];
    let long = |pts: &[[f64; 2]]| pts.windows(2).map(|w| far(w[0], w[1])).sum::<f64>();
    (long(&pts[..=node]) + far(pts[node], at)) / long(&pts)
}

/// `d`, whose shapes are all polylines, in a file of PutiaCNC.
pub fn written(d: &ProjectData) -> Value {
    let file = ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut v = serde_json::to_value(file).unwrap();
    (v["app"], v["v"]) = (json!("putia-cnc"), json!(2));
    let starts = |list: &mut Value, loops: &[LoopData]| {
        for (v, l) in list.as_array_mut().unwrap().iter_mut().zip(loops) {
            if let Some(s) = &l.start {
                v["start"] = json!(way_round(l, s));
            }
        }
    };
    let data = &mut v["data"];
    starts(&mut data["loops"], &d.loops);
    for (k, o) in d.ops.iter().enumerate() {
        let Some(tabs) = &o.p.tab_pts else { continue };
        let old = tabs.iter().map(|t| {
            let l = d.loops.iter().find(|l| l.id == t.s).expect("its shape");
            let (p, _) = places::point_at(l, &t.place).expect("a place");
            let b = shapes::bbox(l).expect("a box");
            let part = |k: usize| match b[k + 2] - b[k] {
                0.0 => 0.5,
                long => (p[k] - b[k]) / long,
            };
            json!({"s": t.s, "u": part(0), "v": part(1)})
        });
        data["ops"][k]["p"]["tabPts"] = old.collect();
    }
    for (k, part) in d.parts.iter().enumerate() {
        starts(&mut data["parts"][k]["loops"], &part.loops);
        let old = part.tabs.iter().map(|t| {
            let l = part.loops.iter().find(|l| l.id == t.s).expect("its shape");
            let (p, _) = places::point_at(l, &t.place).expect("a place");
            json!({"op": t.op, "s": t.s, "x": p[0], "y": p[1]})
        });
        if !part.tabs.is_empty() {
            data["parts"][k]["tabs"] = old.collect();
        }
    }
    v
}

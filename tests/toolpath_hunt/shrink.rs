//! Makes a job that goes wrong as small as it can be: takes away, one by one, everything that is not needed to go wrong the same way.
use super::jobs::toolbox;
use patiocnc_core::model::{Machine, OpParams, ProjectData, Units};
use patiocnc_core::post::Dialect;
use std::time::{Duration, Instant};

type Edit = Box<dyn Fn(&mut ProjectData)>;

/// The settings of one operation that can be left out, each as an edit of its parameters.
const SETTINGS: &[fn(&mut OpParams)] = &[
    |p| p.tabs = false,
    |p| p.air = false,
    |p| p.rest = None,
    |p| p.pass_depth = None,
    |p| p.lead = None,
    |p| p.cslow = None,
    |p| p.corners = None,
    |p| p.flat_pass = None,
    |p| p.flat_stock = None,
    |p| p.flat_cusp = None,
    |p| (p.flat, p.tool2) = (None, None),
    |p| {
        if p.kind == patiocnc_core::opkind::OpKind::VCarve {
            p.tool2 = None
        }
    },
    |p| p.fit = None,
    |p| p.r_leave = None,
    |p| p.f_dir = None,
    |p| p.r_off = false,
    |p| p.f_off = false,
    |p| (p.helix, p.helix_d, p.helix_a) = (false, None, None),
    |p| p.helix_d = None,
    |p| p.helix_a = None,
    |p| (p.adaptive, p.adaptive_so) = (false, None),
    |p| p.adaptive_so = None,
    |p| (p.troch, p.troch_so) = (false, None),
    |p| p.troch_so = None,
    |p| (p.w_leave, p.f_pass) = (None, None),
    |p| p.f_pass = None,
    |p| p.pause = None,
    |p| p.custom = None,
    |p| p.join = None,
    |p| p.repeat = None,
    |p| p.hatch = None,
    |p| p.lift = None,
    |p| p.side = None,
    |p| p.overrun = None,
    |p| p.through_offset = None,
    |p| p.ramp = false,
    |p| p.dir = "climb".into(),
    |p| p.tab_n = Some(1.0),
    |p| p.tab_n = Some(2.0),
    |p| p.tab_w = Some(5.0),
    |p| p.tab_h = Some(2.0),
];

fn edits(d: &ProjectData) -> Vec<Edit> {
    let mut v: Vec<Edit> = vec![];
    v.push(Box::new(|d| d.clamps.clear()));
    // most of the time one operation is enough
    for i in (0..d.ops.len()).filter(|_| d.ops.len() > 2) {
        v.push(Box::new(move |d| {
            d.ops = vec![d.ops[i].clone()];
            let id = d.ops[0].id;
            for l in d
                .loops
                .iter_mut()
                .chain(d.parts.iter_mut().flat_map(|p| &mut p.loops))
            {
                l.ops.retain(|o| *o == id);
            }
            d.loops.retain(|l| !l.ops.is_empty() || l.lay.is_some());
        }));
    }
    for i in (0..d.ops.len()).rev().filter(|_| d.ops.len() > 1) {
        v.push(Box::new(move |d| {
            let id = d.ops.remove(i).id;
            for l in d
                .loops
                .iter_mut()
                .chain(d.parts.iter_mut().flat_map(|p| &mut p.loops))
            {
                l.ops.retain(|o| *o != id);
            }
            d.loops.retain(|l| !l.ops.is_empty() || l.lay.is_some());
        }));
    }
    v.push(Box::new(|d| {
        d.arrays.clear();
        d.loops.iter_mut().for_each(|l| l.arr = None);
        d.instances.iter_mut().for_each(|l| l.arr = None);
    }));
    for i in (0..d.instances.len()).rev() {
        v.push(Box::new(move |d| {
            d.instances.remove(i);
        }));
        v.push(Box::new(move |d| {
            (d.instances[i].rot_deg, d.instances[i].mirror) = (0.0, false);
        }));
    }
    for i in (0..d.loops.len()).rev() {
        v.push(Box::new(move |d| {
            d.loops.remove(i);
        }));
    }
    v.push(Box::new(|d| {
        d.machine = Some(Machine {
            post: Some(Dialect::Grbl.post_ref()),
            safe: Some(5.0),
            ..Machine::default()
        });
        d.job.safe = 5.0;
    }));
    v.push(Box::new(|d| {
        if let Some(m) = &mut d.machine {
            (m.feed_max, m.plunge_max, m.rpm_max) = (None, None, None);
        }
    }));
    v.push(Box::new(|d| d.tools = toolbox()));
    v.push(Box::new(|d| {
        (d.stock.zr, d.stock.zm) = ("ll".into(), "top".into())
    }));
    for i in 0..d.ops.len() {
        v.push(Box::new(move |d| {
            let p = &mut d.ops[i].p;
            if p.through {
                (p.through, p.through_offset) = (false, None);
                p.depth = d.stock.t;
            }
        }));
        for s in SETTINGS {
            v.push(Box::new(move |d| s(&mut d.ops[i].p)));
        }
        for q in [0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 9.0] {
            v.push(Box::new(move |d| {
                d.ops[i].p.depth = d.ops[i].p.depth.min(q)
            }));
        }
    }
    v
}

/// The smallest job this finds within `time` that still satisfies `bad`.
pub fn shrink(
    time: Duration,
    d: &ProjectData,
    u: Units,
    bad: &dyn Fn(&ProjectData, Units) -> bool,
) -> (ProjectData, Units) {
    let (mut d, mut u) = (d.clone(), u);
    if bad(&d, Units::Metric) {
        u = Units::Metric;
    }
    let start = Instant::now();
    loop {
        let mut again = false;
        let mut k = 0;
        // the list is made anew after every change, so its indices always fit the job
        while let Some(e) = edits(&d).get(k) {
            if start.elapsed() > time {
                return (d, u);
            }
            let mut t = d.clone();
            e(&mut t);
            if t != d && bad(&t, u) {
                d = t;
                again = true;
            } else {
                k += 1;
            }
        }
        if !again {
            return (d, u);
        }
    }
}

/// The settings of a job that are not the usual ones, on a few lines.
pub fn describe(d: &ProjectData, u: Units) -> String {
    let mut s = format!(
        "stock {} x {} x {} mm, zero {}/{}, {:?}, {}\n",
        d.stock.w,
        d.stock.h,
        d.stock.t,
        d.stock.zr,
        d.stock.zm,
        u,
        d.machine
            .as_ref()
            .and_then(|m| m.post.clone())
            .unwrap_or_default()
    );
    let usual =
        serde_json::to_value(patiocnc_core::shapes::default_op_params("")).unwrap_or_default();
    for (i, o) in d.ops.iter().enumerate() {
        let v = serde_json::to_value(&o.p).unwrap_or_default();
        let odd: Vec<String> = v
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, x)| usual.get(k) != Some(x) || matches!(k.as_str(), "type" | "depth"))
            .map(|(k, x)| format!("{k} {x}"))
            .collect();
        s += &format!("  op {}: {}\n", i + 1, odd.join(", "));
        for l in &d.loops {
            if l.ops.contains(&o.id) {
                let b =
                    l.pts
                        .chunks_exact(2)
                        .fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |b, p| {
                            [
                                b[0].min(p[0]),
                                b[1].min(p[1]),
                                b[2].max(p[0]),
                                b[3].max(p[1]),
                            ]
                        });
                s += &format!(
                    "    shape of {} points{}, {:?} mm\n",
                    l.pts.len() / 2,
                    if l.native().is_some() { " (curve)" } else { "" },
                    b.map(|v| v as f64 / 1000.0)
                );
            }
        }
    }
    for i in &d.instances {
        s += &format!(
            "  part at {} {}, turned {}, mirrored {}\n",
            i.x, i.y, i.rot_deg, i.mirror
        );
    }
    for a in &d.arrays {
        s += &format!("  array {} x {}, gaps {} {}\n", a.cols, a.rows, a.sx, a.sy);
    }
    s
}

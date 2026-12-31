//! One job made in more than one way: the results must agree, and the app's own checks must say what the replay says.
use super::judge::{differ, surface, Verdict, What};
use patiocnc_core::checks::{self, Kind};
use patiocnc_core::model::{ProjectData, Units};
use patiocnc_core::modes::CutDir;
use patiocnc_core::post::PropValue;
use patiocnc_core::toolpath::{Cache, Cancel, Output};
use patiocnc_core::{generate, machines, toolpath};

/// Two texts of one job may differ by this much (mm) in the finished surface.
const ALIKE: f64 = 0.06;
/// Sample points for the comparisons: they look for a wrong move, not for a wall's last hundredth.
const COARSE: usize = 30_000;

fn other(u: Units) -> Units {
    match u {
        Units::Metric => Units::Imperial,
        Units::Imperial => Units::Metric,
    }
}

/// The same job in the other unit, with arcs the other way round, and from a cache that has seen other versions of it: what differs.
pub fn variants(d: &ProjectData, units: Units, out: &Output) -> Vec<String> {
    let mut bad = vec![];
    let base = surface(d, &out.lines, COARSE);
    let mut look = |name: &str, d: &ProjectData, u: Units| match generate(d, u) {
        Err(e) => bad.push(format!("{name}: refused: {e}")),
        Ok(o) => {
            let v = surface(d, &o.lines, COARSE);
            let (e, at) = differ(&base.material, &v.material);
            let (f, bt) = differ(&v.material, &base.material);
            let (e, at) = if e > f { (e, at) } else { (f, bt) };
            if e > ALIKE {
                bad.push(format!(
                    "{name}: {e:.3} mm different at {:.2}, {:.2}",
                    at[0], at[1]
                ));
            }
            if (base.lowest - v.lowest).abs() > 0.003 {
                bad.push(format!(
                    "{name}: lowest tip {:.4} against {:.4}",
                    v.lowest, base.lowest
                ));
            }
        }
    };
    look("other unit", d, other(units));
    let mut e = d.clone();
    if let Some(m) = &mut e.machine {
        let arcs = out
            .lines
            .iter()
            .any(|l| l.contains("G2 ") || l.contains("G3 "));
        machines::set_prop(m, "arcs", PropValue::Bool(!arcs));
    }
    look("arcs switched", &e, units);
    bad.extend(cached(d, units, out));
    bad
}

/// The text and notes from a warm cache, after the project was edited and put back, against a fresh one.
fn cached(d: &ProjectData, units: Units, fresh: &Output) -> Vec<String> {
    let mut bad = vec![];
    let cache = Cache::default();
    let run = |d: &ProjectData, u: Units| toolpath::generate_cached(d, u, &cache, &Cancel::never());
    let mut edits: Vec<ProjectData> = vec![];
    let mut edit = |f: &dyn Fn(&mut ProjectData)| {
        let mut e = d.clone();
        f(&mut e);
        edits.push(e);
    };
    edit(&|e| e.ops[0].p.depth *= 0.5);
    edit(&|e| e.stock.t += 1.0);
    edit(&|e| {
        for t in &mut e.tools {
            t.dia *= 0.9;
            t.plunge *= 0.5;
        }
    });
    edit(&|e| {
        e.ops[0].p.dir = match CutDir::of(&e.ops[0].p.dir) {
            CutDir::Climb => CutDir::Conventional,
            CutDir::Conventional => CutDir::Climb,
        }
        .wire()
        .into();
    });
    edit(&|e| {
        if let Some(l) = e.loops.first_mut().filter(|l| l.native().is_none()) {
            for x in l.pts.moving().chunks_exact_mut(2) {
                x[0] += 1500;
            }
        }
    });
    let mut check = |name: &str, d: &ProjectData, want: &Output| match run(d, units) {
        Err(e) => bad.push(format!("cached {name}: refused: {e:?}")),
        Ok(o) => {
            if o.lines != want.lines {
                let k = o.lines.iter().zip(&want.lines).position(|(a, b)| a != b);
                bad.push(format!(
                    "cached {name}: another text from line {:?}",
                    k.map(|k| k + 1)
                ));
            }
            let words =
                |o: &Output| -> Vec<String> { o.notes.iter().map(|n| n.text.clone()).collect() };
            if words(&o) != words(want) {
                bad.push(format!("cached {name}: other notes"));
            }
        }
    };
    check("first", d, fresh);
    for (k, e) in edits.iter().enumerate() {
        if let Ok(want) = generate(e, units) {
            check(&format!("after edit {k}"), e, &want);
        }
    }
    let _ = run(d, other(units));
    check("again", d, fresh);
    bad
}

/// What the app says against what the replay saw, both ways round.
pub fn app_checks(d: &ProjectData, out: &Output, v: &Verdict) -> Vec<String> {
    let found = checks::run(d, out);
    let says = |k: Kind| found.iter().any(|f| f.kind == k);
    let mut bad = vec![];
    // seen by the replay (past what the checks promise to see), not said by the app
    let mut both = |w: What, k: Kind, least: f64| {
        let seen = v.worst(w).filter(|e| e.amount > least);
        match (seen, says(k)) {
            (Some(e), false) => bad.push(format!(
                "missed: {w:?} ({}) and the app says no {k:?}",
                e.text
            )),
            (None, true) if !v.has(w) => bad.push(format!(
                "false alarm: the app says {k:?} ({})",
                found
                    .iter()
                    .find(|f| f.kind == k)
                    .map_or("", |f| f.msg.as_str())
            )),
            _ => {}
        }
    };
    both(What::RapidCut, Kind::RapidCut, 0.3);
    both(What::Clamp, Kind::Clamp, 0.3);
    both(What::Gouge, Kind::Overcut, 0.3);
    if v.has(What::Loose) && !says(Kind::CutLoose) {
        bad.push(format!(
            "missed: a loose part ({}) and the app says no CutLoose",
            v.worst(What::Loose).map_or("", |e| e.text.as_str())
        ));
    }
    let deep = -v.lowest - d.stock.t;
    if deep > 0.55 && !says(Kind::Spoilboard) {
        bad.push(format!("missed: {deep:.2} mm into the table"));
    }
    if deep < 0.0 && says(Kind::Spoilboard) {
        bad.push("false alarm: Spoilboard".into());
    }
    bad
}

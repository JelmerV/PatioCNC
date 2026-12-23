//! The test that carries the [sheets plan](../../docs/plans/sheets.md#contracts): the program of sheet k is that of a one-sheet project with
//! just that sheet's content. Run over every fixture of the golden matrix, on sheets 1, 2 and 3. A module of `golden::matrix`, whose
//! projects it uses.
use super::*;
use patiocnc_core::model::Sheet;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::tile_fill::Pattern;
use patiocnc_core::sheets;
use patiocnc_core::toolpath::{Cache, Cancel};

/// Moves everything drawn, without the core's own code for that.
fn moved(d: &mut ProjectData, dx: f64, dy: f64) {
    for l in &mut d.loops {
        shapes::translate(l, dx, dy);
    }
    for i in &mut d.instances {
        i.x += dx;
        i.y += dy;
    }
    for p in d.ops.iter_mut().filter_map(|o| o.p.piece.as_mut()) {
        p.x += dx;
        p.y += dy;
    }
    for g in &mut d.groups {
        if let Some(Feature::Tile { fill }) = &mut g.linked {
            if let Pattern::Custom { origin_mm, .. } = &mut fill.pattern {
                *origin_mm = [origin_mm[0] + dx, origin_mm[1] + dy];
            }
        }
    }
    if let Some(r) = &mut d.relief {
        r.x += dx;
        r.y += dy;
    }
}

/// The content of `d` on sheet `k` of three, each sheet with another size, and something else to cut on the other two.
fn on_sheet(d: &ProjectData, k: usize) -> ProjectData {
    let mut p = d.clone();
    let mut other = d.stock.clone();
    (other.w, other.h, other.t) = (d.stock.w + 31.0, d.stock.h + 7.0, d.stock.t + 1.0);
    let at = [
        [0.0, 0.0],
        [d.stock.w.ceil() + 90.0, 3.0],
        [-17.0, d.stock.h.ceil() + 80.0],
    ];
    if k > 0 {
        p.stock = other.clone();
    }
    moved(&mut p, at[k][0], at[k][1]);
    for (i, [x, y]) in at.into_iter().enumerate().skip(1) {
        let stock = if i == k { &d.stock } else { &other };
        p.sheets.push(Sheet {
            id: patiocnc_core::ids::ObjectId::NONE,
            x,
            y,
            stock: stock.clone(),
            clamps: None,
        });
    }
    // a plug's shapes would go to its blank
    let op = (d.ops.iter()).find(|o| !matches!(o.p.kind, OpKind::Inlay | OpKind::Plug));
    for (_, [x, y]) in at.iter().enumerate().filter(|(i, _)| *i != k) {
        p.loops.push(shapes::new_rect(
            [x + 3.0, y + 3.0],
            [x + 12.0, y + 11.0],
            0.0,
            op.map(|o| o.id),
        ));
    }
    patiocnc_core::ids::normalize(&mut p);
    sheets::check(&p.stock, &p.sheets).unwrap();
    p
}

/// The same words in both programs, coordinates and arc centres within 0.001 mm.
fn near(want: &str, got: &str) -> Result<(), String> {
    let (w, g): (Vec<_>, Vec<_>) = (want.lines().collect(), got.lines().collect());
    if w.len() != g.len() {
        return Err(format!("{} lines, expected {}", g.len(), w.len()));
    }
    for (n, (a, b)) in w.iter().zip(&g).enumerate().filter(|(_, (a, b))| a != b) {
        let same = a.split(' ').count() == b.split(' ').count()
            && a.split(' ').zip(b.split(' ')).all(|(x, y)| {
                let axis = |s: &str| {
                    (s.starts_with(['X', 'Y', 'Z', 'I', 'J'])).then(|| s[1..].parse::<f64>().ok())?
                };
                x == y
                    || (x.get(..1) == y.get(..1)
                        && matches!((axis(x), axis(y)), (Some(x), Some(y)) if (x - y).abs() < 0.0010001))
            });
        if !same {
            return Err(format!("line {}: `{b}`, expected `{a}`", n + 1));
        }
    }
    Ok(())
}

/// Says which fixtures are not byte for byte the same; only curve shapes may be.
fn compare(slug: &str, d: &ProjectData, arcs: bool) -> bool {
    let units = Units::Metric;
    let d = on_machine(d, Dialect::Grbl, units, arcs, &PLAIN);
    let want = generate_parts(&d, units).unwrap_or_else(|e| panic!("{slug}: {e}"));
    let mut exact = true;
    for k in 0..3 {
        let p = on_sheet(&d, k);
        let jobs = sheets::prepare(&p).unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1));
        assert_eq!(jobs.len(), 3);
        let got = sheets::generate_job(&jobs, k, units, &Cache::new(), &Cancel::never())
            .unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1))
            .unwrap_or_else(|| panic!("{slug} on {}: nothing cut", k + 1));
        // a plug's own blank stays with sheet 1 until step MS2
        let parts = if k == 0 { want.len() } else { 1 };
        assert_eq!(got.parts.len(), parts, "{slug} on {}", k + 1);
        for (w, g) in want.iter().zip(&got.parts) {
            let (a, b) = (w.out.gcode(), g.out.gcode());
            if a != b {
                exact = false;
                near(&a, &b).unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1));
            }
            let notes = |p: &patiocnc_core::pieces::PartOutput| {
                (p.out.notes.iter().map(|n| n.text.clone())).collect::<Vec<_>>()
            };
            assert_eq!(notes(w), notes(g), "{slug} on {}: notes", k + 1);
        }
    }
    let curves = (d.loops.iter())
        .chain(d.parts.iter().flat_map(|p| &p.loops))
        .any(|l| l.cv.is_some());
    assert!(exact || curves, "{slug}: whole µm, so byte for byte");
    exact
}

#[test]
fn a_sheet_cuts_what_a_project_of_its_own_would_in_the_samples() {
    std::thread::scope(|s| {
        for k in [
            Kind::NamePlate,
            Kind::Box,
            Kind::Relief,
            Kind::ShapedRelief,
            Kind::Oval,
            Kind::DiamondSign,
            Kind::FlutedColumn,
        ] {
            s.spawn(move || compare(sample_slug(k), &sample(k, Units::Metric), false));
        }
    });
}

#[test]
fn a_sheet_cuts_what_a_project_of_its_own_would_in_the_examples() {
    for (slug, path) in example_projects() {
        let d = load_project(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .data;
        compare(&slug, &d, true);
    }
}

#[test]
fn a_sheet_cuts_what_a_project_of_its_own_would_in_the_option_cases() {
    let mut exact = 0;
    let all = cases();
    for c in &all {
        exact += usize::from(compare(
            c.slug,
            &(c.make)(Units::Metric),
            c.arcs.contains(&true),
        ));
    }
    assert!(
        exact * 2 > all.len(),
        "{exact} of {} byte for byte",
        all.len()
    );
}

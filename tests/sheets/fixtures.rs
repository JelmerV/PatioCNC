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

/// A program without the two comments that say which stock and zero it is for.
fn unnamed(out: &patiocnc_core::toolpath::Output) -> String {
    let lines = out.lines.iter().filter(|l| !l.contains("XY0 = "));
    lines.cloned().collect::<Vec<_>>().join("\n")
}

/// Each sheet of the project on its own ([`compare_one`]): whether all of them are byte for byte the same.
fn compare(slug: &str, d: &ProjectData, arcs: bool) -> bool {
    let d = on_machine(d, Dialect::Grbl, Units::Metric, arcs, &PLAIN);
    if !sheets::several(&d) {
        return compare_one(slug, &d);
    }
    // a job holds its groups as loose shapes, so only a project that has several sheets is compared by its jobs
    let jobs = sheets::prepare(&d).unwrap_or_else(|e| panic!("{slug}: {e}"));
    let mut exact = true;
    for job in jobs.iter().filter(|j| j.cuts()) {
        exact &= compare_one(&format!("{slug}, sheet {}", job.index + 1), &job.data);
    }
    exact
}

/// Only curve shapes may give a program that is not byte for byte the same.
fn compare_one(slug: &str, d: &ProjectData) -> bool {
    let units = Units::Metric;
    let want = sheets::generate(d, units).unwrap_or_else(|e| panic!("{slug}: {e}"));
    let [want] = want.as_slice() else {
        panic!("{slug}: one sheet, one program");
    };
    let mut exact = true;
    for k in 0..3 {
        let p = on_sheet(d, k);
        let jobs = sheets::prepare(&p).unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1));
        assert_eq!(jobs.len(), 3);
        let got = sheets::generate_job(&jobs, k, units, &Cache::new(), &Cancel::never())
            .unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1))
            .unwrap_or_else(|| panic!("{slug} on {}: nothing cut", k + 1));
        let (a, b) = (unnamed(&want.out), unnamed(&got.out));
        if a != b {
            exact = false;
            near(&a, &b).unwrap_or_else(|e| panic!("{slug} on {}: {e}", k + 1));
        }
        // that an operation has no shapes is said once for the project, not on every sheet
        let notes = |p: &sheets::SheetOutput| {
            (p.out.notes.iter())
                .filter(|n| n.code != patiocnc_core::toolpath::NoteCode::NoShapes)
                .map(|n| n.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(notes(want), notes(&got), "{slug} on {}: notes", k + 1);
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

//! Cancellation (R4.1b): a generation cancelled at any check it makes returns `Cancelled` and leaves nothing behind. Every
//! attempt below shares one cache; whatever a cancelled attempt computed, the next complete generation is the same as a cold one.
use patiocnc_core::pieces::{generate_parts_cached, PartOutput};
use patiocnc_core::toolpath::{Cache, Cancel, GenError};
use patiocnc_core::{load_project, ProjectData, Units};
use std::path::PathBuf;

fn project(name: &str) -> ProjectData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.project.json"));
    load_project(&std::fs::read_to_string(p).unwrap())
        .unwrap()
        .data
}

/// What a generation publishes: each part's text, notes and times.
fn published(parts: &[PartOutput]) -> Vec<String> {
    parts
        .iter()
        .map(|p| {
            format!(
                "{}\n{:?}\n{:.9} {:.9} {:.9}",
                p.out.lines.join("\n"),
                p.out.notes,
                p.out.time_min,
                p.out.cut_time_min,
                p.out.cut_len_mm
            )
        })
        .collect()
}

fn cold(d: &ProjectData) -> Vec<String> {
    published(&generate_parts_cached(d, Units::Metric, &Cache::new(), &Cancel::never()).unwrap())
}

/// Cancels generations of `d` on `cache` at ever later checks (`step`) until one runs through, which must publish `cold`; `each`
/// sees the cache after every cancelled attempt. Returns the number of cancelled attempts and the check the complete one reached.
fn sweep(
    name: &str,
    d: &ProjectData,
    cache: &Cache,
    cold: &[String],
    step: impl Fn(u64) -> u64,
    each: impl Fn(&Cache),
) -> (usize, u64) {
    let mut n = 1;
    let mut cancelled = 0;
    loop {
        match generate_parts_cached(d, Units::Metric, cache, &Cancel::after_checks(n)) {
            Err(GenError::Cancelled) => {
                cancelled += 1;
                each(cache);
            }
            Err(GenError::Failed(e)) => panic!("{name}: cancelled at check {n}, it failed: {e}"),
            // the first attempt with more checks than the generation makes: it must publish what a cold run does
            Ok(parts) => {
                same(
                    &published(&parts),
                    cold,
                    &format!("{name}: after {cancelled} cancelled attempts"),
                );
                return (cancelled, n);
            }
        }
        assert!(n < 1_000_000, "{name}: never finished");
        n = step(n);
    }
}

/// The checks a generation of `d` makes with a warm `cache` (the cold run makes more): counted by cancelling at ever later checks.
fn cancel_everywhere(name: &str, step: impl Fn(u64) -> u64) {
    let d = project(name);
    let cold = cold(&d);
    let cache = Cache::new();
    let (cancelled, _) = sweep(name, &d, &cache, &cold, step, |_| {});
    assert!(cancelled > 0, "{name}");
    // and once more from the same cache, without cancellation: nothing left to prepare
    let before = cache.stats().prepare_runs;
    let warm = generate_parts_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    same(&published(&warm), &cold, name);
    assert_eq!(
        cache.stats().prepare_runs,
        before,
        "{name}: the warm run prepared again"
    );
}

/// Two publications are the same; on a difference, names the part and the first line that differs instead of printing both.
fn same(got: &[String], want: &[String], what: &str) {
    assert_eq!(
        got.len(),
        want.len(),
        "{what}: {} parts, not {}",
        got.len(),
        want.len()
    );
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        if g != w {
            let (k, (gl, wl)) = g
                .lines()
                .zip(w.lines())
                .enumerate()
                .find(|(_, (a, b))| a != b)
                .map_or(
                    (g.lines().count().min(w.lines().count()), ("<end>", "<end>")),
                    |(k, p)| (k, p),
                );
            panic!(
                "{what}: part {i} differs at line {}: got `{gl}`, want `{wl}`",
                k + 1
            );
        }
    }
}

/// Every check, one after the other.
fn each(n: u64) -> u64 {
    n + 1
}
/// The first checks one by one, then about 4 % further each time (the V-carve and relief graphs check thousands of times).
fn spread(n: u64) -> u64 {
    if n < 64 {
        n + 1
    } else if n < 4096 {
        n + n / 25
    } else {
        // past a few thousand checks the graph loops repeat the same kind of point: coarser
        n + n / 8
    }
}

#[test]
fn a_cancelled_profile_and_pocket_job_leaves_nothing_behind() {
    for name in [
        "two_ops_toolchange",
        "pocket_island",
        "tabs",
        "outside_holes",
    ] {
        cancel_everywhere(name, each);
    }
}

#[test]
fn a_cancelled_job_with_separate_pieces_leaves_nothing_behind() {
    cancel_everywhere("parts", spread);
}

#[test]
fn a_cancelled_vcarve_leaves_nothing_behind() {
    for name in ["vcarve_circle", "oval_sign_phase5"] {
        cancel_everywhere(name, spread);
    }
}

#[test]
fn a_cancelled_relief_and_flute_leave_nothing_behind() {
    for name in ["relief-ledges", "flute_column"] {
        cancel_everywhere(name, spread);
    }
}

#[test]
fn a_flag_set_before_the_start_does_nothing_at_all() {
    let cache = Cache::new();
    let r = generate_parts_cached(
        &project("two_ops_toolchange"),
        Units::Metric,
        &cache,
        &Cancel::after_checks(0),
    );
    assert!(matches!(r, Err(GenError::Cancelled)));
    let s = cache.stats();
    assert_eq!((s.prepare_runs, s.plan_runs), (0, 0), "{s:?}");
}

/// With every operation prepared already and no plan kept (a cache without room for plans), what is left to cancel is planning,
/// emission, rendering, the read-back and retiming. Cancelled at each of their checks a generation publishes nothing and prepares
/// nothing again; and planning has checks of its own: such a generation makes more of them than one whose plans come from the cache.
#[test]
fn a_cancelled_plan_of_prepared_operations_leaves_nothing_behind() {
    // profile and pocket (two_ops_toolchange, pocket_island, tabs), profile, pocket and drill (parts), draw (hardware_pen_test)
    for name in [
        "two_ops_toolchange",
        "pocket_island",
        "tabs",
        "parts",
        "hardware_pen_test",
    ] {
        let d = project(name);
        let cold = cold(&d);
        let prepared = Cache::with_budget(256 << 20, 0);
        generate_parts_cached(&d, Units::Metric, &prepared, &Cancel::never()).unwrap();
        prepared.reset_counts();
        let (cancelled, planning) = sweep(name, &d, &prepared, &cold, each, |c| {
            let s = c.stats();
            assert_eq!((s.prepare_runs, s.plan_entries), (0, 0), "{name}: {s:?}");
        });
        assert!(cancelled > 0, "{name}");
        let s = prepared.stats();
        assert_eq!(s.prepare_runs, 0, "{name}: {s:?}");
        assert!(s.plan_runs > 0, "{name}: {s:?}");
        // the same with the plans memoised: none of the planning's checks
        let warm = Cache::new();
        generate_parts_cached(&d, Units::Metric, &warm, &Cancel::never()).unwrap();
        let (_, memoised) = sweep(name, &d, &warm, &cold, each, |_| {});
        assert!(
            planning > memoised,
            "{name}: planning makes no checks of its own ({planning} with planning, {memoised} without)"
        );
    }
}

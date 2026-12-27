//! The toolpath hunt: many varied jobs from fixed seeds, each judged on its final G-code by a replay that shares nothing with the
//! generator (only the drawing, the settings and the tools are read), and the app's own checks judged against that replay.
//!
//! `prove` shows first that the judge accepts good programs and catches deliberately broken ones. `short_run` is for CI: a few rounds
//! of every kind of operation; what it may still find is listed per seed in `known.txt`, with the finding's number in
//! `docs/engineering/toolpath-hunt.md`. `long_run` is off by default:
//! `COUNT=2000 SEED=0 cargo test --release --test integration toolpath_hunt::long_run -- --ignored --nocapture`, and
//! `SEED=123 … toolpath_hunt::one_job` shrinks what goes wrong in one job to its smallest form.
use patiocnc_core::toolpath::generate;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

mod broken;
mod compare;
pub(crate) mod cutter;
pub(crate) mod drawing;
pub(crate) mod field;
pub(crate) mod gcode;
mod goal;
pub(crate) mod jobs;
mod judge;
mod load_cases;
mod shrink;

use judge::What;

/// Seeds of the short run: this many rounds of the fourteen kinds.
const ROUNDS: u64 = 3;

/// Something wrong with one job: what, in which kind of operation, and the words for it.
struct Wrong {
    what: String,
    kind: String,
    text: String,
}

struct Report {
    wrong: Vec<Wrong>,
    unjudged: Vec<String>,
}

/// Everything wrong with the job of `seed`; `variants` also compares its other unit, arcs and cache. `None`: the app refuses the job.
fn hunt(seed: u64, variants: bool) -> Option<Report> {
    let j = jobs::job(seed);
    let out = generate(&j.data, j.units).ok()?;
    let v = judge::judge(&j.data, &out.lines);
    let mut all: Vec<Wrong> = v
        .events
        .iter()
        // the planner promises nothing about clamps, and an outline without tabs comes loose: there the app has to warn (below)
        .filter(|e| !matches!(e.what, What::Clamp | What::Loose))
        .map(|e| Wrong {
            what: format!("{:?}", e.what),
            // a fault of the program itself is told apart by its words, so a known one does not hide another
            kind: e
                .op
                .map_or(slug(&e.text), |k| format!("{:?}", j.data.ops[k].p.kind)),
            text: format!(
                "op {:?} line {} at {:.2},{:.2} ({}x): {}",
                e.op.map(|k| k + 1),
                e.line,
                e.at[0],
                e.at[1],
                e.count,
                e.text
            ),
        })
        .collect();
    let words = |kind: &str, text: String| Wrong {
        what: kind.into(),
        kind: slug(&text),
        text,
    };
    all.extend(compare::app_checks(&j.data, &out, &v).into_iter().map(|t| {
        words(
            if t.starts_with("missed") {
                "Missed"
            } else {
                "FalseAlarm"
            },
            tail(t),
        )
    }));
    if variants {
        all.extend(
            compare::variants(&j.data, j.units, &out)
                .into_iter()
                .map(|t| words("Differs", t)),
        );
    }
    let unjudged = v
        .unjudged
        .into_iter()
        .map(|(op, tool)| format!("op {} {:?} / {tool}", op + 1, j.data.ops[op].p.kind))
        .collect();
    Some(Report {
        wrong: all,
        unjudged,
    })
}

/// The first words of `text`, without numbers, as one word.
fn slug(text: &str) -> String {
    text.split(['(', ':'])
        .next()
        .unwrap_or("")
        .split_whitespace()
        .filter(|w| !w.contains(|c: char| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join("_")
}

/// `t` without its "missed: " or "false alarm: ".
fn tail(t: String) -> String {
    t.split_once(": ").map_or(t.clone(), |(_, r)| r.to_string())
}

/// `f` for every seed on all cores, the results by seed.
fn each<T: Send>(seeds: std::ops::Range<u64>, f: impl Fn(u64) -> T + Sync) -> BTreeMap<u64, T> {
    let next = AtomicU64::new(seeds.start);
    let done = Mutex::new(BTreeMap::new());
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= seeds.end {
                    return;
                }
                let r = f(k);
                done.lock().unwrap().insert(k, r);
            });
        }
    });
    done.into_inner().unwrap()
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usual)
}

/// The judge accepts good programs and catches broken ones, each for the right reason.
#[test]
fn the_judge_catches_broken_programs() {
    broken::prove();
}

/// The jobs of the short run go wrong in no way that is not listed in `known.txt`.
#[test]
fn short_run() {
    let known: BTreeSet<(u64, &str, &str)> = include_str!("known.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.parse().ok()?, w.next()?, w.next()?))
        })
        .collect();
    let runs = each(0..ROUNDS * jobs::KINDS.len() as u64, |s| hunt(s, true));
    let judged = runs.values().flatten().count();
    assert!(
        judged as u64 >= ROUNDS * 11,
        "only {judged} jobs gave a program"
    );
    println!("{judged} programs from {} seeds", runs.len());
    let mut fresh = String::new();
    let mut seen = BTreeSet::new();
    for (seed, all) in &runs {
        let Some(report) = all else { continue };
        for name in &report.unjudged {
            println!("{seed} not judged for load: {name}");
        }
        for w in &report.wrong {
            let key = (*seed, w.what.as_str(), w.kind.as_str());
            if !known.contains(&key) {
                fresh += &format!("{seed} {} {}  # {}\n", w.what, w.kind, w.text);
            }
            seen.insert(key);
        }
    }
    // a line that stays behind would hide the same fault when it comes back
    let gone: String = known
        .difference(&seen)
        .map(|(s, what, kind)| format!("{s} {what} {kind}\n"))
        .collect();
    assert!(
        fresh.is_empty(),
        "new in the toolpaths (shrink one with SEED=… toolpath_hunt::one_job):\n{fresh}"
    );
    assert!(
        gone.is_empty(),
        "no longer found, take these out of known.txt:\n{gone}"
    );
}

/// Many jobs, counted by what is wrong with them. Fails on the kinds of fault no job has shown so far.
#[test]
#[ignore = "long: COUNT jobs from SEED"]
fn long_run() {
    let (from, count) = (number("SEED", 0), number("COUNT", 1400));
    let deep = std::env::var("VARIANTS").is_ok();
    let runs = each(from..from + count, |s| {
        std::panic::catch_unwind(|| hunt(s, deep)).map_err(|_| s)
    });
    let mut tally: BTreeMap<(String, String), Vec<u64>> = BTreeMap::new();
    let (mut refused, mut broke) = (0, vec![]);
    for (seed, r) in runs {
        match r {
            Err(s) => broke.push(s),
            Ok(None) => refused += 1,
            Ok(Some(all)) => {
                for name in all.unjudged {
                    tally
                        .entry(("Not judged".into(), name))
                        .or_default()
                        .push(seed);
                }
                for w in all.wrong {
                    tally.entry((w.what, w.kind)).or_default().push(seed);
                }
            }
        }
    }
    println!("{count} jobs from seed {from}, {refused} refused by the app");
    for ((what, kind), seeds) in &tally {
        let some: Vec<String> = seeds.iter().take(8).map(u64::to_string).collect();
        println!("{:6} {what} {kind}: {}", seeds.len(), some.join(" "));
    }
    assert!(broke.is_empty(), "these seeds panic: {broke:?}");
    let never = ["RapidCut", "TooDeep", "AirCut", "Spindle", "WrongTool"];
    let bad: Vec<_> = tally
        .keys()
        // an arc fitted in one unit and not in the other shows as a small difference; a cached program is the same to the letter
        .filter(|(w, k)| never.contains(&w.as_str()) || w == "Differs" && k.contains("cache"))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// What is wrong with the job of `SEED`, and the smallest job that goes wrong in each of these ways.
#[test]
#[ignore = "for a person: SEED"]
fn one_job() {
    let seed = number("SEED", 0);
    let j = jobs::job(seed);
    println!("{}", shrink::describe(&j.data, j.units));
    let Some(all) = hunt(seed, true) else {
        println!("refused: {:?}", generate(&j.data, j.units).err());
        return;
    };
    for name in all.unjudged {
        println!("Not judged for load: {name}");
    }
    for w in all.wrong {
        println!("{} {}: {}", w.what, w.kind, w.text);
        let bad = |d: &patiocnc_core::model::ProjectData, u| {
            generate(d, u).is_ok_and(|o| {
                judge::judge_on(d, &o.lines, 25_000).events.iter().any(|e| {
                    format!("{:?}", e.what) == w.what
                        && e.op
                            .is_none_or(|k| format!("{:?}", d.ops[k].p.kind) == w.kind)
                })
            })
        };
        if bad(&j.data, j.units) {
            let time = std::time::Duration::from_secs(number("TIME", 60));
            let (d, u) = shrink::shrink(time, &j.data, j.units, &bad);
            println!("{}", shrink::describe(&d, u));
            println!("{}\n", serde_json::to_string(&d).unwrap());
        }
    }
}

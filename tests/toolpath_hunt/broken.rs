//! Proof that the replay sees what it is there for: good programs it accepts, and the same programs broken in one place each.
use super::jobs::plain;
use super::judge::{judge, What};
use patiocnc_core::model::{Clamp, LoopData, ProjectData, Units};
use patiocnc_core::opkind::OpKind as K;
use patiocnc_core::{generate, shapes};

type Edit = fn(&mut Vec<String>);

fn rect(a: [f64; 2], b: [f64; 2]) -> LoopData {
    shapes::new_rect(a, b, 0.0, None)
}

fn lines(d: &ProjectData) -> Vec<String> {
    match generate(d, Units::Metric) {
        Ok(o) => o.lines,
        Err(e) => panic!("the example does not generate: {e}"),
    }
}

/// The index of the `n`th line (from 0) for which `f` holds.
fn nth(v: &[String], n: usize, f: impl Fn(&str) -> bool) -> usize {
    match v.iter().enumerate().filter(|(_, l)| f(l)).nth(n) {
        Some((i, _)) => i,
        None => panic!("no such line in\n{}", v.join("\n")),
    }
}

/// The number after `c` in a line.
fn word(l: &str, c: char) -> Option<f64> {
    l.split_whitespace()
        .find_map(|w| w.strip_prefix(c)?.parse().ok())
}

/// The value after `c` moved by `by` on every line where `f` holds.
fn shift(v: &mut [String], c: char, by: f64, f: impl Fn(&str) -> bool) {
    for l in v.iter_mut() {
        if !f(l) {
            continue;
        }
        *l = l
            .split_whitespace()
            .map(
                |w| match w.strip_prefix(c).and_then(|n| n.parse::<f64>().ok()) {
                    Some(n) => format!("{c}{:.3}", n + by),
                    None => w.to_string(),
                },
            )
            .collect::<Vec<_>>()
            .join(" ");
    }
}

fn is(l: &str, g: &str) -> bool {
    l.split_whitespace().next() == Some(g)
}

fn pocket() -> ProjectData {
    plain(K::Pocket, "f6", 6.0, vec![rect([20.0, 15.0], [60.0, 45.0])])
}

fn part() -> ProjectData {
    let mut d = plain(
        K::Outside,
        "f6",
        12.0,
        vec![rect([20.0, 15.0], [60.0, 45.0])],
    );
    d.ops[0].p.tabs = true;
    d
}

fn bore() -> ProjectData {
    let mut d = plain(
        K::Bore,
        "f6",
        6.0,
        vec![shapes::new_circle([40.0, 30.0], 5.5, None)],
    );
    if let Some(m) = &mut d.machine {
        patiocnc_core::machines::set_prop(m, "arcs", patiocnc_core::post::PropValue::Bool(true));
    }
    d
}

fn letters() -> ProjectData {
    plain(
        K::VCarve,
        "v60",
        3.0,
        vec![rect([20.0, 20.0], [60.0, 25.0])],
    )
}

fn two_tools() -> ProjectData {
    let mut d = pocket();
    let id = d.new_operation_id();
    let mut p = d.ops[0].p.clone();
    (p.kind, p.tool, p.depth) = (K::Drill, "f3".into(), 3.0);
    d.ops.push(patiocnc_core::model::Operation {
        id,
        name: String::new(),
        p,
    });
    d.loops.push(shapes::new_point([10.0, 10.0], Some(id)));
    patiocnc_core::ids::normalize(&mut d);
    d
}

/// A lift added after the manual tool change, as the program should have it: the good version of [`two_tools`].
fn lifted(v: &mut Vec<String>) {
    let k = nth(v, 0, |l| l.contains("touch off Z0"));
    let g = k + nth(&v[k..], 0, |l| is(l, "G0"));
    if !v[g].contains('Z') {
        v.insert(g, "G0 Z5".into());
    }
}

struct Case {
    name: &'static str,
    job: fn() -> ProjectData,
    /// Done to the good text and the broken one alike.
    base: Edit,
    edit: Edit,
    sees: What,
}

fn nothing(_: &mut Vec<String>) {}

const CASES: &[Case] = &[
    Case {
        name: "a cut run as a rapid",
        job: pocket,
        base: nothing,
        sees: What::RapidCut,
        edit: |v| {
            let k = nth(v, 3, |l| is(l, "G1") && l.contains('X'));
            v[k] = v[k].replace("G1", "G0");
        },
    },
    Case {
        name: "no retract before the way home",
        job: pocket,
        base: nothing,
        sees: What::RapidCut,
        edit: |v| {
            let k = v
                .iter()
                .rposition(|l| is(l, "G0") && l.contains('Z'))
                .unwrap_or(0);
            v.remove(k);
        },
    },
    Case {
        name: "a hop half a millimetre deep",
        job: part,
        base: nothing,
        sees: What::RapidCut,
        edit: |v| {
            let k = nth(v, 1, |l| is(l, "G0") && l.contains('Z'));
            v[k] = "G0 Z-0.5".into();
            let g = k + nth(&v[k..], 0, |l| l.contains('X'));
            v[g] = "G0 X40 Y30".into();
        },
    },
    Case {
        name: "0.1 mm too deep",
        job: pocket,
        base: nothing,
        sees: What::TooDeep,
        edit: |v| {
            shift(v, 'Z', -0.1, |l| word(l, 'Z') == Some(-6.0));
        },
    },
    Case {
        name: "0.1 mm too deep, seen in the wood",
        job: pocket,
        base: nothing,
        sees: What::Gouge,
        edit: |v| {
            shift(v, 'Z', -0.1, |l| word(l, 'Z') == Some(-6.0));
        },
    },
    Case {
        name: "a wall cut 0.15 mm over",
        job: pocket,
        base: nothing,
        sees: What::Gouge,
        edit: |v| {
            shift(v, 'X', 0.15, |l| word(l, 'X') == Some(57.0));
        },
    },
    Case {
        name: "a wall left 0.15 mm proud",
        job: pocket,
        base: nothing,
        sees: What::Uncut,
        edit: |v| {
            shift(v, 'X', -0.15, |l| word(l, 'X') == Some(57.0));
        },
    },
    Case {
        name: "an outline cut on the wrong side",
        job: part,
        base: nothing,
        sees: What::Gouge,
        edit: |v| {
            shift(v, 'Y', 6.0, |l| word(l, 'Y') == Some(12.0));
        },
    },
    Case {
        name: "the first pass left out",
        job: pocket,
        base: nothing,
        sees: What::LoadLong,
        edit: |v| {
            let a = nth(v, 0, |l| word(l, 'Z') == Some(-3.0));
            let b = nth(v, 0, |l| word(l, 'Z') == Some(-6.0));
            let up = a + v[a..b].iter().position(|l| is(l, "G0")).unwrap_or(b - a);
            v.drain(a..up);
        },
    },
    Case {
        name: "down at the cutting feed",
        job: pocket,
        base: nothing,
        sees: What::Plunge,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("F800", "F3000");
            }
        },
    },
    Case {
        name: "a feed ten times over",
        job: pocket,
        base: nothing,
        sees: What::Feed,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("F3000", "F30000");
            }
        },
    },
    Case {
        name: "tabs cut through",
        job: part,
        base: nothing,
        sees: What::Tab,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("Z-10", "Z-12");
            }
        },
    },
    Case {
        name: "tabs cut through, the part flies",
        job: part,
        base: nothing,
        sees: What::Loose,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("Z-10", "Z-12");
            }
        },
    },
    Case {
        name: "one tab of four gone",
        job: part,
        base: nothing,
        sees: What::Tab,
        edit: |v| {
            let a = nth(v, 0, |l| word(l, 'Z') == Some(-10.0));
            v[a] = v[a].replace("Z-10", "Z-12");
        },
    },
    Case {
        name: "an inner ring left out",
        job: pocket,
        base: nothing,
        sees: What::Uncut,
        edit: |v| {
            let b = nth(v, 0, |l| word(l, 'Z') == Some(-6.0));
            let e = v.iter().rposition(|l| is(l, "G1")).unwrap_or(b);
            let k = b + (e - b) / 2;
            v.drain(k..(k + 6).min(e));
        },
    },
    Case {
        name: "an arc the wrong way round",
        job: bore,
        base: nothing,
        sees: What::Gouge,
        edit: |v| {
            for l in v.iter_mut().filter(|l| is(l, "G3")) {
                *l = l.replace("I-", "I");
            }
        },
    },
    Case {
        name: "a V-carve run 0.2 mm lower",
        job: letters,
        base: nothing,
        sees: What::Gouge,
        edit: |v| {
            shift(v, 'Z', -0.2, |l| {
                is(l, "G1") && word(l, 'Z').is_some_and(|z| z < 0.0)
            });
        },
    },
    Case {
        name: "the spindle never started",
        job: pocket,
        base: nothing,
        sees: What::Spindle,
        edit: |v| {
            v.retain(|l| !l.contains("M3"));
        },
    },
    Case {
        name: "inches for millimetres",
        job: pocket,
        base: nothing,
        sees: What::TooDeep,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("G21", "G20");
            }
        },
    },
    Case {
        name: "the wrong tool",
        job: two_tools,
        base: lifted,
        sees: What::WrongTool,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("Tool: f3 flat", "Tool: f6 flat");
            }
        },
    },
    Case {
        name: "no lift after the touch-off",
        job: two_tools,
        base: lifted,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| l.contains("touch off Z0"));
            let g = k + nth(&v[k..], 0, |l| is(l, "G0") && l.contains('Z'));
            v.remove(g);
        },
    },
    Case {
        name: "Y left out after the tool change",
        job: two_tools,
        base: lifted,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| l.contains("touch off Z0"));
            let g = k + nth(&v[k..], 0, |l| is(l, "G0") && l.contains('Y'));
            v[g] = v[g].split(" Y").next().unwrap_or("").to_string();
        },
    },
    Case {
        name: "an arc no controller takes",
        job: bore,
        base: nothing,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| is(l, "G3"));
            shift(&mut v[k..=k], 'I', 0.4, |_| true);
        },
    },
    Case {
        name: "the next tool without a stop",
        job: two_tools,
        base: lifted,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| l.contains("touch off Z0"));
            v.remove(k);
        },
    },
    Case {
        name: "a hand on the tool while the spindle turns",
        job: two_tools,
        base: lifted,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| l.contains("touch off Z0"));
            let g = v[..k].iter().rposition(|l| is(l, "M5")).unwrap_or(k);
            v.remove(g);
        },
    },
    Case {
        name: "another work zero half way",
        job: two_tools,
        base: lifted,
        sees: What::Fault,
        edit: |v| {
            let k = nth(v, 0, |l| l.contains("touch off Z0"));
            v.insert(k + 1, "G55".into());
        },
    },
    Case {
        name: "the spindle the other way round",
        job: pocket,
        base: nothing,
        sees: What::Fault,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("M3 ", "M4 ");
            }
        },
    },
    Case {
        name: "the last pass left out, with tabs",
        job: part,
        base: nothing,
        sees: What::Uncut,
        edit: |v| {
            for l in v.iter_mut() {
                *l = l.replace("Z-12", "Z-10");
            }
        },
    },
];

/// Faults of the text with other words stand side by side: a known one in `known.txt` does not hide a new one.
fn faults_stand_apart() {
    let d = two_tools();
    let mut v = lines(&d);
    lifted(&mut v);
    let k = nth(&v, 0, |l| l.contains("touch off Z0"));
    v.insert(k + 1, "G55".into());
    v.insert(k + 2, "M99".into());
    let n = judge(&d, &v)
        .events
        .iter()
        .filter(|e| e.what == What::Fault)
        .count();
    assert_eq!(n, 2, "{}", v.join("\n"));
}

/// Good examples are accepted, broken ones are not, and each for the right reason.
pub fn prove() {
    faults_stand_apart();
    for c in CASES {
        let d = (c.job)();
        let mut good = lines(&d);
        (c.base)(&mut good);
        let v = judge(&d, &good);
        assert!(
            v.events.is_empty(),
            "{}: the good program is refused: {:#?}\n{}",
            c.name,
            v.events,
            good.join("\n")
        );
        let mut bad = good.clone();
        (c.edit)(&mut bad);
        assert_ne!(good, bad, "{}: the edit does nothing", c.name);
        let v = judge(&d, &bad);
        assert!(
            v.has(c.sees),
            "{}: {:?} is not seen, only {:#?}\n{}",
            c.name,
            c.sees,
            v.events,
            bad.join("\n")
        );
    }
    // a clamp is not in the text at all: the same program with one in the way
    for (at, hit) in [(24.0, true), (-20.0, false)] {
        let mut d = pocket();
        d.clamps.push(Clamp {
            x: at,
            y: 40.0,
            w: 10.0,
            h: 30.0,
            height: 20.0,
        });
        let v = judge(&d, &lines(&d));
        assert_eq!(v.has(What::Clamp), hit, "clamp at {at}: {:#?}", v.events);
    }
}

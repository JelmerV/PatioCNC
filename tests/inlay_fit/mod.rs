//! Does an inlay close? The final G-code of pocket and plug is replayed into the wood each really leaves (`surface`), the plug is
//! turned over and lowered until it touches (`seat`), and what then shows is measured: how proud it sits, where it touches first,
//! the widest gap at the surface and the room under it. Nothing here comes from `toolpath`, `post` or `patio-verify`: the reader
//! and the cutter shapes are the toolpath hunt's own.
//!
//! `by_hand` compares the measurement with a pair worked out on paper, `wrong_pairs_are_caught` shows that it sees pairs that are
//! wrong on purpose, each for its own reason, `the_fixed_set_closes` holds the app's inlays to the targets below (and each tool to
//! its depth per pass and plunge rate, read by `surface::Blank::load` and checked on a program written by hand), and
//! `what_a_rounded_tip_cannot_close_is_said` holds the app's warnings to what is measured.
//! `search` is off by default: `COUNT=300 SEED=0 cargo test --release --test integration inlay_fit::search -- --ignored --nocapture`.
use pairs::{Hand, Job};
use patiocnc_core::model::Units;
use patiocnc_core::pieces;
use seat::Fit;

mod pairs;
mod picture;
mod seat;
mod shapes;
mod surface;

/// What an inlay cut with sharp bits is held to: how far its plug may sit up or down from its seat, and the widest gap at the
/// surface (mm). The generator stays within 0.005 mm of both; the rest is the 0.001 mm of the program's numbers on a 30 degree
/// bit's steep wall and the reading itself.
pub const TIGHT: [f64; 2] = [0.02, 0.02];
/// What any inlay is held to unless the app warns that the chosen tools cannot close it (then: no worse than it says, within
/// [`SAID`]): the app's own targets, `GAP_TARGET` and `PROUD_TARGET` in `src/toolpath/strategy/inlay.rs`.
pub const TARGET: [f64; 2] = [0.1, 0.05];
/// How close a warning's numbers must be to what is measured.
const SAID: f64 = 0.03;
/// How far short of its line a pocket's edge may stay at the surface (the program's thousandths, at a sharp point of the
/// drawing), and how much more than its depth per pass a tool may take over one point (the reading's own grid).
const SHORT: f64 = 0.03;
const BITE: f64 = 0.05;
/// The V-bit may leave ridges this high on the floor (`FLOOR_RIDGE`): the room under the plug is the app's own plus no more.
const RIDGE: f64 = 0.2;

/// What is wrong with a seated pair, in words; empty when it closes or the app said how far it would not.
fn verdict(job: &Job, c: &pairs::Cut, f: &Fit) -> Vec<String> {
    let mut v = vec![];
    let sharp = job.vbit.tip == 0.0;
    let room = job.gap.unwrap_or(pairs::ROOM);
    // a wall may be 0.006 mm off sideways (two programs in thousandths, or ten-thousandths of an inch, and their arcs): on a
    // steep wall that is more height than on a flat one
    let steep = 0.006 / (job.vbit.angle.to_radians() / 2.0).tan();
    let [mut proud, mut gap] = if sharp {
        [TIGHT[0].max(steep), TIGHT[1]]
    } else {
        TARGET
    };
    if let Some([p, g]) = c.warned {
        proud = proud.max(p + SAID);
        // the app gives the gap along a wall; in a corner the same gap is longer, by the corner's sharpness
        gap = gap.max(g / shapes::sharpest(&job.shapes) + SAID);
    }
    if !f.free {
        v.push("the plug is not cut free".into());
    }
    if f.proud > proud {
        v.push(format!("proud {:.3} (may be {proud:.3})", f.proud));
    }
    if f.proud < -proud {
        v.push(format!("sunk {:.3} (may be {proud:.3})", -f.proud));
    }
    if f.gap > gap {
        v.push(format!(
            "gap {:.3} at {:.2},{:.2} (may be {gap:.3})",
            f.gap, f.gap_at[0], f.gap_at[1]
        ));
    }
    if f.over > 0.01 {
        v.push(format!(
            "the pocket is cut {:.3} outside the line at {:.2},{:.2}",
            f.over, f.over_at[0], f.over_at[1]
        ));
    }
    // the drawing shows at the surface: a pocket cut short of its line all round would still fit a plug cut short as well
    // (a rounded tip does not reach into a corner at the surface: the proud height and the gap judge that)
    let short = match (c.warned.is_some(), sharp) {
        (true, _) => 0.25,
        (false, false) => 0.12,
        (false, true) => SHORT,
    };
    if f.short > short {
        v.push(format!(
            "the pocket stays {:.3} short of the line (may be {short:.3})",
            f.short
        ));
    }
    // each tool takes no more at once than its depth per pass, and goes down into wood no faster than its plunge rate
    let blanks = std::iter::once(&c.pocket).chain(&c.plug);
    for (blank, which) in blanks.zip(["pocket", "plug"]) {
        let which = if c.plug.is_some() { which } else { "program" };
        for ((load, tool), pass) in blank
            .load()
            .iter()
            .zip(&c.tools)
            .zip([job.vpass.unwrap_or(job.vbit.pd), c.mill_pass])
        {
            if load.bite > pass + BITE {
                v.push(format!(
                    "{which}, line {}: {} takes {:.3} at once (its pass depth is {pass})",
                    load.bite_line, tool.name, load.bite
                ));
            }
            if load.down > tool.plunge * 1.01 {
                v.push(format!(
                    "{which}, line {}: {} goes down into wood at {:.0} mm/min (its plunge rate is {})",
                    load.down_line, tool.name, load.down, tool.plunge
                ));
            }
        }
    }
    if f.hollow > room + f.proud.max(0.0) + RIDGE + 0.05 {
        v.push(format!(
            "{:.3} of room under the plug at {:.2},{:.2}",
            f.hollow, f.hollow_at[0], f.hollow_at[1]
        ));
    }
    v
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// One line about a seated pair.
fn line(name: &str, f: &Fit) -> String {
    format!(
        "{name}: proud {:.3}, touches at {:.2},{:.2} z {:.2}, gap {:.3} at {:.2},{:.2}, hollow {:.3} ({:.1} mm3), outside the line {:.3}, short of it {:.3}{}",
        f.proud,
        f.touch[0],
        f.touch[1],
        f.touch[2],
        f.gap,
        f.gap_at[0],
        f.gap_at[1],
        f.hollow,
        f.volume,
        f.over,
        f.short,
        if f.free { "" } else { ", NOT FREE" }
    )
}

/// A 40 x 10 rectangle, 2 deep, 90 degree V-bit and 2 mm end mill, both programs written by hand (`pairs::Hand`).
///
/// On paper: the walls slope at 45 degrees, the floor is the rectangle 2 mm in. The end mill leaves the floor's four corners
/// round, and the V-bit, which goes round the foot of the walls, leaves a ridge there that is highest on the end mill's circle,
/// (1 - 1/sqrt 2) x 1 mm from both walls: 0.2929 mm high. With 0.3 mm of room under the plug its top passes over that ridge by
/// 0.007 mm, so the walls meet: it sits on its seat, no gap, 0.3 mm of room over the floor. With 0.2 mm of room the plug's top
/// lands on the four ridges: 0.0929 mm proud. The walls slope at 45 degrees, so the gap at the surface is 0.0929 mm across an edge
/// and sqrt 2 times that, 0.1314 mm, from a corner of the pocket along its diagonal to the corner of the plug.
#[test]
fn by_hand() {
    let good = Hand::GOOD.fit();
    println!("{}", line("room 0.3", &good));
    assert!(good.free);
    assert!(near(good.proud, 0.0, 0.002), "{}", good.proud);
    assert!(good.gap < 0.003, "{}", good.gap);
    assert!(near(good.hollow, 0.3, 0.002), "{}", good.hollow);
    // floor 36 x 6 x 0.3, the wedge between the plug's top edge and the floor's edge (3.82), less the four ridges (0.02 each)
    assert!(near(good.volume, 68.5, 0.6), "{}", good.volume);
    assert!(good.over < 0.003 && good.short < 0.02, "{good:?}");

    let tight = Hand {
        glue: 0.2,
        ..Hand::GOOD
    }
    .fit();
    println!("{}", line("room 0.2", &tight));
    let ridge = 1.0 - 0.5_f64.sqrt();
    assert!(near(tight.proud, ridge - 0.2, 0.002), "{}", tight.proud);
    assert!(
        near(tight.gap, (ridge - 0.2) * 2.0_f64.sqrt(), 0.004),
        "{}",
        tight.gap
    );
    let corner = |p: [f64; 2]| near(p[0], 30.0, 20.001) && near(p[1], 15.0, 5.001) && p[0] != 30.0;
    assert!(corner(tight.gap_at), "{:?}", tight.gap_at);
    assert!(
        near(tight.touch[2], -2.0 + ridge, 0.002),
        "{:?}",
        tight.touch
    );
    // one of the floor's corners, 0.2929 from both of its sides
    let (dx, dy) = (
        (tight.touch[0] - 12.0)
            .abs()
            .min((tight.touch[0] - 48.0).abs()),
        (tight.touch[1] - 12.0)
            .abs()
            .min((tight.touch[1] - 18.0).abs()),
    );
    assert!(
        near(dx, ridge, 0.003) && near(dy, ridge, 0.003),
        "{:?}",
        tight.touch
    );
}

/// Pairs that are wrong on purpose, and what has to show for each.
#[test]
fn wrong_pairs_are_caught() {
    let g = Hand::GOOD;
    // the plug 0.1 mm too wide all round: it jams 0.1 mm high (45 degree walls) and the room under it grows
    let f = Hand { fat: 0.1, ..g }.fit();
    println!("{}", line("fat", &f));
    assert!(
        near(f.proud, 0.1, 0.003) && near(f.hollow, 0.4, 0.003),
        "{f:?}"
    );
    assert!(
        f.gap < 0.004,
        "a wedge that is too wide still closes at the surface: {f:?}"
    );
    // 0.1 mm too narrow: it sinks until its top lies on the four ridges, 0.3 - 0.2929 lower, and the walls stay
    // 0.1 - 0.0071 apart: sqrt 2 times that from corner to corner
    let ridge = 1.0 - 0.5_f64.sqrt();
    let f = Hand { fat: -0.1, ..g }.fit();
    println!("{}", line("thin", &f));
    assert!(near(f.proud, ridge - 0.3, 0.002), "{f:?}");
    assert!(near(f.gap, (ridge - 0.2) * 2.0_f64.sqrt(), 0.004), "{f:?}");
    // with 1 mm of room it has the room to sink 0.1 mm, and closes
    let f = Hand {
        fat: -0.1,
        glue: 1.0,
        ..g
    }
    .fit();
    println!("{}", line("thin, room 1", &f));
    assert!(near(f.proud, -0.1, 0.003) && f.gap < 0.004, "{f:?}");
    // the floor 0.5 mm too shallow: the plug stands on it, 0.2 mm proud, with that gap
    let f = Hand { shallow: 0.5, ..g }.fit();
    println!("{}", line("shallow floor", &f));
    assert!(near(f.proud, 0.2, 0.003), "{f:?}");
    assert!(near(f.gap, 0.2 * 2.0_f64.sqrt(), 0.005), "{f:?}");
    assert!(near(f.touch[2], -1.5, 0.003), "on the floor: {f:?}");
    // no V-bit pass into the corners: the pocket's corners stay round and the plug's sharp edges ride up on them, by
    // 2 - sqrt 2 = 0.586 mm on paper (the V-bit's round corner leaves the pocket's corner uncut down to that depth)
    let f = Hand {
        creases: false,
        ..g
    }
    .fit();
    println!("{}", line("round corners", &f));
    assert!(near(f.proud, 2.0 - 2.0_f64.sqrt(), 0.004), "{f:?}");
    assert!(f.short > 0.5, "the corner is not cut to the line: {f:?}");
    // the pocket's walls 0.15 mm outside the line: the plug sinks, and the cut outside the drawing is reported (0.14: it is
    // looked at 0.01 mm under the surface, where a 45 degree wall is 0.01 mm further in)
    let f = Hand { wide: 0.15, ..g }.fit();
    println!("{}", line("wide pocket", &f));
    assert!(
        near(f.over, 0.14, 0.004) && near(f.proud, -0.15, 0.004),
        "{f:?}"
    );
    // a cut along the plug's foot, 0.3 mm too deep, takes 0.3 mm off its side there: a gap
    let f = Hand { notch: 0.3, ..g }.fit();
    println!("{}", line("notch", &f));
    assert!(
        near(f.gap, 0.3, 0.01) && near(f.gap_at[0], 30.0, 2.1),
        "{f:?}"
    );
    assert!(near(f.gap_at[1], 10.0, 0.01), "{f:?}");
    // the plug 0.2 mm beside its place: one wall meets first, 0.2 mm high; the other side is 0.4 mm off and the long sides
    // 0.2 mm, so from a corner on the far side the plug's corner is sqrt(0.4^2 + 0.2^2) = 0.447 away
    let f = Hand { aside: 0.2, ..g }.fit();
    println!("{}", line("aside", &f));
    assert!(near(f.proud, 0.2, 0.004), "{f:?}");
    assert!(near(f.gap, 0.4_f64.hypot(0.2), 0.02), "{f:?}");
    // not cut free: there is no plug to turn over
    let f = Hand {
        cut_free: false,
        ..g
    }
    .fit();
    println!("{}", line("held", &f));
    assert!(!f.free, "{f:?}");
}

/// The problems the toolpath hunt found (W5, W6), with the numbers of this measurement.
#[test]
#[ignore = "a report: cargo test --test integration inlay_fit::known -- --ignored --nocapture"]
fn known() {
    for job in shapes::known() {
        report(&job);
    }
    report(&shapes::sample_sign());
}

fn report(job: &Job) -> Option<Fit> {
    match pairs::cut(job) {
        Err(e) => {
            println!("{}: refused: {e}", job.name);
            None
        }
        Ok(c) => {
            let f = c.fit(0.05);
            println!("{}  [{:.1} min]", line(&job.name, &f), c.minutes);
            for n in &c.notes {
                println!("    {:?}: {}", n.0, n.1);
            }
            for x in c
                .pocket
                .faults
                .iter()
                .chain(c.plug.iter().flat_map(|p| &p.faults))
            {
                println!("    fault: {x}");
            }
            Some(f)
        }
    }
}

/// Pictures of the known problems, seated: `PICTURES=<folder> cargo test --test integration inlay_fit::pictures -- --ignored`.
#[test]
#[ignore = "writes pictures: set PICTURES to a folder"]
fn pictures() {
    let Ok(dir) = std::env::var("PICTURES") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (k, job) in shapes::known().iter().enumerate() {
        let Ok(c) = pairs::cut(job) else { continue };
        let pair = c.pair(0.05);
        let f = pair.seat();
        let (a, b) = job
            .look
            .unwrap_or_else(|| picture::cut_line(&pair, &f, 6.0));
        let svg = picture::svg(&pair, &f, a, b, &job.name, 90.0);
        std::fs::write(format!("{dir}/{:02}.svg", k + 1), svg).unwrap();
        println!("{}", line(&job.name, &f));
    }
}

/// The app's inlays close: the short set, each pair cut by the app and seated.
#[test]
fn the_fixed_set_closes() {
    close(shapes::fixed());
}

/// An inlay in a group closes as on the drawing: turned, mirrored, with its plug beside it or on a blank of its own, and nothing
/// is said about it.
#[test]
fn an_inlay_in_a_turned_or_mirrored_group_closes() {
    // no mirror image of itself, however it is turned
    let odd = || {
        vec![vec![
            [0.0, 0.0],
            [16.0, 0.0],
            [16.0, 5.0],
            [6.0, 7.0],
            [5.0, 13.0],
            [0.0, 11.0],
        ]]
    };
    let places = [
        (30.0, false, None),
        (90.0, true, None),
        (197.3, true, Some(8.0)),
    ];
    let jobs = places.map(|(turn, mirror, blank)| {
        let mut j = Job::new(
            &format!("group turned {turn}, mirrored {mirror}, blank {blank:?}"),
            odd(),
        );
        (j.grouped, j.blank) = (Some((turn, mirror)), blank);
        // The secondary mill cuts the plug free through the full 12 mm sheet.
        j.mill.flute = 12.7;
        let d = j.project();
        let mut found = patiocnc_core::checks::drawing(&d);
        for part in pieces::generate_parts(&d, Units::Metric).unwrap() {
            let d = part.piece.as_ref().map_or(&d, |p| &p.data);
            found.extend(patiocnc_core::checks::run(d, &part.out));
        }
        let said: Vec<_> = found.iter().map(|f| &f.msg).collect();
        assert!(said.is_empty(), "{}: {said:?}", j.name);
        j
    });
    close(jobs.into());
}

/// The glue gap of a PutiaCNC project (sideways, 0.05 mm) opens as it was saved. It is read as the room under the plug, which is too
/// little, and the program says so.
#[test]
fn the_glue_gap_of_a_putiacnc_project_is_warned_about() {
    let mut job = Job::new("PutiaCNC", vec![shapes::rect(24.0, 12.0)]);
    let room = |job: &Job| {
        let mut file = patiocnc_core::shapes::blank_project();
        file.data = job.project();
        let text = patiocnc_core::save_project(&file).unwrap();
        let old = text.replacen(
            r#""app":"patio-cnc","v":5"#,
            r#""app":"putia-cnc","v":2"#,
            1,
        );
        assert_ne!(text, old);
        let d = patiocnc_core::load_project(&old).unwrap().data;
        assert_eq!(d.ops[1].p.fit, Some(job.gap.unwrap_or(pairs::ROOM)));
        let out = patiocnc_core::generate(&d, Units::Metric).unwrap();
        let said = |n: &&patiocnc_core::toolpath::Note| {
            n.code == patiocnc_core::toolpath::NoteCode::InlayRoom
        };
        out.notes.iter().filter(said).count()
    };
    assert_eq!(room(&job), 0);
    job.gap = Some(0.05);
    assert_eq!(room(&job), 1);
}

fn close(jobs: Vec<Job>) {
    let mut bad = vec![];
    for job in jobs {
        let c = pairs::cut(&job).unwrap_or_else(|e| panic!("{}: refused: {e}", job.name));
        let f = c.fit(0.05);
        println!("{}  [{:.1} min]", line(&job.name, &f), c.minutes);
        assert!(c.warned.is_none(), "{}: {:?}", job.name, c.notes);
        for w in verdict(&job, &c, &f) {
            bad.push(format!("{}: {w}", job.name));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// What the V-bit does in the job's program for the pocket: a line of `[x, y, z]` for every time it goes down and stays down.
fn vbit_lines(job: &Job) -> Vec<Vec<[f64; 3]>> {
    let part = &pieces::generate_parts(&job.project(), Units::Metric).expect("a program")[0];
    let mut section = part.out.lines.iter().map(String::as_str);
    section
        .find(|l| l.contains("inlay pocket, sloped walls"))
        .expect("the V-bit's part");
    let (mut at, mut v, mut down) = ([0.0, 0.0, 9.0], vec![], false);
    for l in section.take_while(|l| !l.contains("Operation")) {
        let to = |axis: char| {
            let word = l.split(' ').find(|w| w.starts_with(axis));
            word.and_then(|w| w[1..].parse::<f64>().ok())
        };
        for (a, axis) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            at[a] = to(axis).unwrap_or(at[a]);
        }
        let cuts = ["G1", "G2", "G3"].iter().any(|g| l.starts_with(g));
        if cuts && !down {
            v.push(vec![]);
        }
        down = cuts || (down && !l.starts_with("G0"));
        if cuts {
            v.last_mut().expect("a line").push(at);
        }
    }
    v
}

/// The V-bit cuts each outline of a shape to its full depth, staying down between the passes, before it goes to the next one.
#[test]
fn an_outline_is_finished_before_the_next_one() {
    let round = |r: f64| shapes::circle([0.0, 0.0], r);
    let mut job = Job::new("ring", vec![round(15.0), round(4.0)]);
    job.vpass = Some(1.0);
    let lines = vbit_lines(&job);
    assert_eq!(lines.len(), 2, "one line for each outline: {lines:?}");
    for line in &lines {
        let mut levels: Vec<f64> = line.iter().map(|p| p[2]).collect();
        levels.dedup();
        assert_eq!(levels, [-1.0, -2.0, -3.0]);
    }
    // the operation's pass depth only goes down from the bit's own, 2 mm here
    job.vpass = Some(9.0);
    let mut levels: Vec<f64> = vbit_lines(&job)[0].iter().map(|p| p[2]).collect();
    levels.dedup();
    assert_eq!(levels, [-2.0, -3.0]);
}

/// Where the V-bit clears a floor the end mill does not fit on, it goes from ring to ring without lifting.
#[test]
fn the_v_bit_stays_down_between_the_rings_of_a_floor() {
    let lines = vbit_lines(&Job::new("stroke", vec![shapes::rect(24.0, 6.6)]));
    let longest = lines.iter().map(Vec::len).max();
    println!("{} lines, the longest of {longest:?} points", lines.len());
    // the wall, the floor and a crease into each of the four corners, which goes down in two passes
    assert!(lines.len() <= 10, "{} times down", lines.len());
}

/// The replay says what a tool is asked to take, from a program written by hand: a groove 3 mm deep in one pass after a
/// plunge at 600 mm/min, and the same groove in two passes. (The wood is read at points up to 0.02 mm beside the groove's
/// middle, where a 90 degree bit takes that much less.)
#[test]
fn the_load_on_a_tool_is_read_from_the_program() {
    let tools = [pairs::tool("v90 d12 tip0", "vbit", 12.0, 90.0, 0.0, 2.0)];
    let load = |depths: &[f64]| {
        let mut p = pairs::Prog::new();
        p.tool("v90 d12 tip0");
        for &z in depths {
            p.line(&[[10.0, 10.0, z], [30.0, 10.0, z]]);
        }
        let blank = surface::Blank::replay(&p.end(), &tools, [40.0, 20.0], 10.0);
        assert!(blank.faults.is_empty(), "{:?}", blank.faults);
        blank.load()[0]
    };
    let at_once = load(&[-3.0]);
    assert!(
        near(at_once.bite, 3.0, 0.03) && near(at_once.down, 600.0, 1.0),
        "{at_once:?}"
    );
    let in_two = load(&[-1.5, -3.0]);
    assert!(
        near(in_two.bite, 1.5, 0.03) && near(in_two.down, 600.0, 1.0),
        "{in_two:?}"
    );
}

/// What the chosen V-bit cannot close, the app says, with the right numbers: within [`SAID`] of what is measured, either way.
#[test]
fn what_a_rounded_tip_cannot_close_is_said() {
    let mut bad = vec![];
    for job in shapes::rounded() {
        let c = pairs::cut(&job).unwrap_or_else(|e| panic!("{}: refused: {e}", job.name));
        let f = c.fit(0.05);
        println!("{}  [{:.1} min]", line(&job.name, &f), c.minutes);
        let Some([proud, _]) = c.warned else {
            bad.push(format!("{}: no warning, proud {:.3}", job.name, f.proud));
            continue;
        };
        println!("    said: proud {proud:.3}");
        if !near(f.proud, proud, SAID) {
            bad.push(format!("{}: said {proud:.3}, is {:.3}", job.name, f.proud));
        }
        for w in verdict(&job, &c, &f) {
            bad.push(format!("{}: {w}", job.name));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Many inlays from fixed seeds (`COUNT`, from `SEED`): each closes, or the app said how far it would not.
#[test]
#[ignore = "long: COUNT=300 SEED=0 cargo test --release --test integration inlay_fit::search -- --ignored --nocapture"]
fn search() {
    let get = |k: &str, d: u64| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (count, first) = (get("COUNT", 40), get("SEED", 0));
    let (mut bad, mut refused, mut warned, mut minutes) = (vec![], 0, 0, 0.0);
    let (mut worst, mut sharp) = ([0.0f64; 2], [0.0f64; 2]);
    for seed in first..first + count {
        let job = shapes::drawn(seed);
        let c = match pairs::cut(&job) {
            Ok(c) => c,
            Err(e) => {
                refused += 1;
                println!("{}: refused: {e}", job.name);
                continue;
            }
        };
        let f = c.fit(0.05);
        minutes += c.minutes;
        if c.warned.is_some() {
            warned += 1;
        } else {
            worst = [worst[0].max(f.proud.abs()), worst[1].max(f.gap)];
            if job.vbit.tip == 0.0 {
                sharp = [sharp[0].max(f.proud.abs()), sharp[1].max(f.gap)];
            }
        }
        let v = verdict(&job, &c, &f);
        if !v.is_empty() || std::env::var("ALL").is_ok() {
            println!("{}  [{:.1} min]", line(&job.name, &f), c.minutes);
            for n in c.notes.iter().filter(|n| n.1.starts_with('\u{26a0}')) {
                println!("    {}", n.1);
            }
        }
        for w in v {
            println!("    WRONG: {w}");
            bad.push(format!("{}: {w}", job.name));
        }
    }
    println!(
        "{count} inlays from seed {first}: {} wrong, {refused} refused, {warned} with a warning; without one the worst sits {:.3} off its seat with a gap of {:.3} (sharp bits: {:.3} and {:.3}); {:.1} minutes of cutting each",
        bad.len(),
        worst[0],
        worst[1],
        sharp[0],
        sharp[1],
        minutes / (count - refused).max(1) as f64
    );
    assert!(bad.is_empty(), "{bad:#?}");
}

//! Does an inlay close? The final G-code of pocket and plug is replayed into the wood each really leaves (`surface`), the plug is
//! turned over and lowered until it touches (`seat`), and what then shows is measured: how proud it sits, where it touches first,
//! the widest gap at the surface and the room under it. Nothing here comes from `toolpath`, `post` or `patio-verify`: the reader
//! and the cutter shapes are the toolpath hunt's own.
//!
//! `by_hand` compares the measurement with a pair worked out on paper, `wrong_pairs_are_caught` shows that it sees pairs that are
//! wrong on purpose, each for its own reason, and `the_fixed_set_closes` holds the app's inlays to the targets below.
//! `search` is off by default: `COUNT=300 SEED=0 cargo test --release --test integration inlay_fit::search -- --ignored --nocapture`.
use pairs::{Hand, Job};
use seat::Fit;

mod pairs;
mod picture;
mod seat;
mod shapes;
mod surface;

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

//! The gallery's projects (`examples/gallery.rs`): the published files are the ones the example writes, each cuts without findings on
//! the machine its notes ask for, the page shows them all, and the parts of the phone stand and the box go together.
use patiocnc_core::commands::project::set_stock;
use patiocnc_core::document::Document;
use patiocnc_core::model::{Generated, LoopData, Machine, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::split::{self, Split};
use patiocnc_core::toolpath::NoteLevel;
use patiocnc_core::{checks, generate, persistence, pieces, shapes, Units};

#[path = "../examples/gallery.rs"]
#[allow(dead_code)]
pub mod projects;
use projects::draw::{tidy, Pt};
use projects::first::stand;
use projects::PROJECTS;

const SITE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/website");

fn read(path: &str) -> String {
    std::fs::read_to_string(format!("{SITE}/{path}")).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn project(id: &str) -> ProjectData {
    let (_, make) = PROJECTS.iter().find(|p| p.0 == id).unwrap();
    tidy(make()).data
}

#[test]
fn the_published_projects_are_up_to_date() {
    for (id, make) in PROJECTS {
        let file = read(&format!("gallery/{id}.project.json"));
        assert!(
            file == projects::text(make),
            "{id}: run cargo run --example gallery"
        );
        let (_, notes) = persistence::load_project_with_report(&file).unwrap();
        assert!(notes.is_empty(), "{id}: import notes: {notes:?}");
        let d = project(id);
        assert!(
            d.stock.top_z() == d.stock.t && d.notes.contains("on the bed"),
            "{id}: Z0 is on the bed, in the notes too"
        );
        assert!(!d.notes.contains("on top of each blank"), "{id}");
    }
}

/// Every project is on the page with its picture and its download, and the page offers no other.
#[test]
fn the_page_shows_every_project() {
    let page = read("gallery.html");
    for (id, _) in PROJECTS {
        let link = format!("href=\"gallery/{id}.project.json\" download");
        assert!(page.contains(&link), "{id}: no download");
        assert!(
            page.contains(&format!("src=\"gallery/{id}")),
            "{id}: no picture"
        );
    }
    assert_eq!(
        page.matches(".project.json\" download").count(),
        PROJECTS.len()
    );
    let files = std::fs::read_dir(format!("{SITE}/gallery")).unwrap();
    for name in files.map(|f| f.unwrap().file_name().into_string().unwrap()) {
        if let Some(id) = name.strip_suffix(".project.json") {
            let known = id == "star-map" || PROJECTS.iter().any(|p| p.0 == id);
            assert!(known, "{name} is not in the gallery any more");
        }
    }
}

/// The coaster's plug is glued in between the pocket and the cut-out: its notes tell the reader to export one file per operation,
/// because the whole program would run on without stopping for it.
#[test]
fn the_coaster_stops_for_its_plug() {
    let d = project("inlay-coaster");
    let kinds = split::plan(&d, Split::PerOperation).into_iter();
    let kinds: Vec<OpKind> = kinds
        .map(|(ops, _, _)| {
            assert_eq!(ops.len(), 1);
            pieces::split(&d).0.ops[ops[0]].p.kind
        })
        .collect();
    assert_eq!(kinds, [OpKind::Inlay, OpKind::Outside, OpKind::Chamfer]);
    assert!(d.notes.contains("One file per operation"));
}

/// The travel a project needs, as the page says it: a small machine for most, 400 x 400 mm for the large pieces.
fn machine(id: &str) -> Machine {
    let (x, y) = match id {
        "cutting-board" | "finger-joint-box" => (400.0, 400.0),
        _ => (300.0, 200.0),
    };
    Machine {
        x,
        y,
        ..Machine::default()
    }
}

#[test]
fn every_project_cuts_without_findings() {
    for (id, _) in PROJECTS {
        let mut d = project(id);
        assert!(d.machine.is_none(), "{id} brings a machine");
        d.machine = Some(machine(id));
        assert!(
            d.stock.w <= machine(id).x && d.stock.h <= machine(id).y,
            "{id}"
        );
        let main = pieces::split(&d).0;
        for part in pieces::generate_parts(&d, Units::Metric).unwrap() {
            let bad: Vec<_> = part
                .out
                .notes
                .iter()
                .filter(|n| n.level != NoteLevel::Info)
                .collect();
            assert!(bad.is_empty(), "{id}: {bad:?}");
            let data = part.piece.as_ref().map_or(&main, |p| &p.data);
            // the racks' notes ask for the cutting length of the 1/8″ end mill, which the starter tool does not say; the diamond
            // sign is the program's own sample as it is, with that end mill and with shapes that only bound its tiles
            let sample = id == "diamond-inlay-sign";
            let known = |kind| match kind {
                checks::Kind::TooDeep => sample || id.ends_with("-holder"),
                checks::Kind::NoOperation => sample,
                _ => false,
            };
            let drawing = if part.piece.is_none() {
                checks::drawing(&d)
            } else {
                vec![]
            };
            let found: Vec<_> = checks::run(data, &part.out)
                .into_iter()
                .chain(drawing)
                .filter(|f| !known(f.kind))
                .map(|f| f.msg)
                .collect();
            assert!(found.is_empty(), "{id}: {found:?}");
        }
    }
}

/// The shapes of a part, moved so that its outline starts at the origin.
fn part(d: &ProjectData, name: &str) -> Vec<LoopData> {
    let of = |l: &&LoopData| l.name == name || l.name.starts_with(&format!("{name}, "));
    let mut shapes: Vec<LoopData> = d.loops.iter().filter(of).cloned().collect();
    let b = shapes::bbox_many(&shapes).unwrap();
    for l in &mut shapes {
        shapes::translate(l, -b[0], -b[1]);
    }
    shapes
}
fn solid(part: &[LoopData], p: Pt) -> bool {
    part.iter().filter(|l| shapes::point_in_loop(l, p)).count() % 2 == 1
}
fn steps(a: f64, b: f64) -> impl Iterator<Item = f64> + Clone {
    let n = ((b - a) / 0.5).ceil() as usize;
    (0..=n).map(move |i| a + (b - a) * i as f64 / n as f64)
}

/// Each side plate comes down over both bars without meeting them, and then stands on the desk with no more play than the slots have.
#[test]
fn the_phone_stand_goes_together() {
    let d = project("phone-stand");
    assert_eq!(d.stock.t, stand::T);
    let t = stand::T;
    for (plate, x) in ["Side plate, left", "Side plate, right"]
        .iter()
        .zip(stand::PLATES)
    {
        let plate = part(&d, plate);
        for (bar, y) in ["Crossbar, rear", "Crossbar, front"]
            .iter()
            .zip(stand::BARS)
        {
            let bar = part(&d, bar);
            // where the two cross, at every height above the seated place, no point is in both
            let meet = |lift: f64| {
                steps(y, y + t).any(|depth| {
                    steps(x, x + t).any(|along| {
                        steps(0.0, stand::BAR[1])
                            .any(|z| solid(&bar, [along, z]) && solid(&plate, [depth, z - lift]))
                    })
                })
            };
            for lift in [0.0, 0.3, 4.0, 10.0, 16.0, 29.0] {
                assert!(!meet(lift), "a plate meets a bar {lift} mm above its place");
            }
            // it cannot come lower, and the slots hold it on both sides
            assert!(meet(-1.0), "nothing stops the plate");
            let play = stand::PLAY;
            for side in [x - play, x + t + play] {
                assert!(
                    solid(&bar, [side, stand::NOTCH + 5.0]),
                    "a loose slot in a bar"
                );
            }
            for side in [y - play, y + t + play] {
                assert!(
                    solid(&plate, [side, stand::NOTCH - 5.0]),
                    "a loose slot in a plate"
                );
            }
        }
    }
}

/// A phone (up to 13 mm thick in its case) fits behind the lip, its weight is well inside the foot, and there is room for a plug.
#[test]
fn the_phone_stand_holds_a_phone() {
    let plate = part(&project("phone-stand"), "Side plate, left");
    let (up, forward) = stand::along();
    let on = |f: f64, u: f64| {
        let [x, y] = stand::SEAT;
        [
            x + forward[0] * f + up[0] * u,
            y + forward[1] * f + up[1] * u,
        ]
    };
    for f in steps(0.2, 13.0) {
        assert!(
            steps(0.2, 160.0).all(|u| !solid(&plate, on(f, u))),
            "the plate is in the way"
        );
        assert!(solid(&plate, on(f, -1.0)), "no shelf under the phone");
    }
    assert!(solid(&plate, on(stand::SHELF + 3.0, 8.0)), "no lip");
    for (thick, long) in [(8.0, 147.0), (13.0, 170.0)] {
        let weight = on(thick / 2.0, long / 2.0)[0];
        assert!(weight > 20.0 && weight < stand::FOOT - 20.0, "{weight}");
    }
    // a plug 11 mm thick under the middle of the phone, down to the desk, passes behind the front bar
    let plug = on(4.0, 0.0);
    let foot = plug[0] + plug[1] * stand::LEAN.to_radians().tan();
    assert!(foot + 5.5 < stand::BARS[1], "{foot}");
}

/// The box is still a live one after its plates were moved into place: for thinner plywood it is made again, all seven plates.
#[test]
fn the_box_follows_the_thickness_of_the_plywood() {
    let mut f = shapes::blank_project();
    f.data = project("finger-joint-box");
    f.data.machine = Some(machine("finger-joint-box"));
    let mut doc = Document::new(f, String::new());
    let mut stock = doc.data().stock.clone();
    stock.t = 5.6;
    let said = set_stock(&mut doc, stock, false).unwrap().value;
    assert!(said.is_none(), "{said:?}");
    let d = doc.data();
    let Some(Generated::Box(b)) = &d.groups[0].generated else {
        panic!("no box any more")
    };
    assert_eq!((b.plates.len(), b.t), (7, 5.6));
    let cut = generate(d, Units::Metric).unwrap();
    let found = checks::drawing(d).into_iter().chain(checks::run(d, &cut));
    let found: Vec<String> = found.map(|f| f.msg).collect();
    assert!(found.is_empty(), "{found:?}");
}

//! A depth-limited V-carve's floor, read from the final G-code (CV4b, floor slivers). The medial axis leaves an edge inside the
//! floor to the floor passes whenever the floor's outline contains it, so the floor passes must hold the whole floor to its
//! cusp. Where the floor is a sliver narrower than two of the rings' stepovers no ring is left inside it, and the floor's
//! perimeter alone left 0.24 mm in its middle (the known item of the review of #260). `vcarve/sliver.rs` adds passes where the
//! perimeter and the rings leave the floor above its cusp; this test holds the letter to the cusp.
//!
//! The fixture is the letter "t" of the built-in Oval sign (operation 2: a 30° engraving bit, 1 mm deep, no flat end mill,
//! so the V-bit clears the floor at the default full cusp, 0.12 mm). Its stroke is a little wider than the cone at 1 mm, so
//! its floor is a sliver a tenth of a millimetre wide. Before the sliver passes the floor kept 0.2430 mm in the middle
//! (0.2496 before CV4b's finer outline).
//!
//! The reader is independent of the generator: it parses the final GRBL text (G0/G1 motion only, G21, absolute) and takes, at
//! every point of a 0.01 mm grid inside the floor, the lowest point of the sharp cone over every move (the exact minimum of the
//! cone swept along a straight move). The floor is where the drawing leaves the cone room for the full depth: 0.01 mm more
//! than its radius at 1 mm plus the generator's 0.006 mm wall margin. What it reports is a reading of the program, not a
//! machine test.
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{generate, shapes, Units};

type Pt = [f64; 2];

const ANGLE: f64 = 30.0;
const DEPTH: f64 = 1.0;
/// The full floor's cusp the V-bit clears to (`DEFAULT_FULL_CUSP_MM`).
const CUSP: f64 = 0.12;
/// The grid's spacing (mm). Between grid points the cone can stand higher by at most half a diagonal over tan(half angle).
const STEP: f64 = 0.01;

/// The letter "t" of the Oval sign (loop 60), moved by (-150, -20) mm: whole micrometres, as the sample stores it.
const LETTER: [Pt; 83] = [
    [17.468, 9.946],
    [17.551, 9.969],
    [17.634, 9.996],
    [17.716, 10.027],
    [17.794, 10.061],
    [17.865, 10.099],
    [17.929, 10.138],
    [17.795, 10.393],
    [17.660, 10.648],
    [17.609, 10.625],
    [17.553, 10.602],
    [17.495, 10.577],
    [17.437, 10.553],
    [17.387, 10.537],
    [17.343, 10.524],
    [17.223, 10.502],
    [17.118, 10.500],
    [17.027, 10.519],
    [16.950, 10.557],
    [16.885, 10.616],
    [16.829, 10.697],
    [16.783, 10.799],
    [16.745, 10.922],
    [16.679, 11.191],
    [16.613, 11.459],
    [16.547, 11.728],
    [16.481, 11.996],
    [16.415, 12.265],
    [16.349, 12.533],
    [16.283, 12.802],
    [16.217, 13.070],
    [16.151, 13.339],
    [16.420, 13.405],
    [16.687, 13.472],
    [16.954, 13.538],
    [16.884, 13.814],
    [16.815, 14.090],
    [16.549, 14.024],
    [16.283, 13.957],
    [16.015, 13.891],
    [15.957, 14.129],
    [15.898, 14.368],
    [15.840, 14.606],
    [15.781, 14.845],
    [15.574, 14.794],
    [15.366, 14.744],
    [15.158, 14.693],
    [15.215, 14.454],
    [15.273, 14.216],
    [15.330, 13.977],
    [15.388, 13.738],
    [15.192, 13.691],
    [14.999, 13.645],
    [14.804, 13.599],
    [14.870, 13.322],
    [14.935, 13.045],
    [15.130, 13.092],
    [15.325, 13.138],
    [15.521, 13.185],
    [15.587, 12.911],
    [15.653, 12.637],
    [15.719, 12.362],
    [15.785, 12.088],
    [15.851, 11.814],
    [15.917, 11.539],
    [15.983, 11.265],
    [16.050, 10.991],
    [16.116, 10.717],
    [16.149, 10.598],
    [16.190, 10.489],
    [16.238, 10.388],
    [16.294, 10.297],
    [16.357, 10.214],
    [16.427, 10.141],
    [16.505, 10.077],
    [16.590, 10.021],
    [16.683, 9.976],
    [16.780, 9.940],
    [16.881, 9.915],
    [16.988, 9.900],
    [17.100, 9.896],
    [17.218, 9.902],
    [17.340, 9.919],
];

fn project() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.stock.zm = "top".into(); // the depths below are read from the program as Z
    d.stock.w = 30.0;
    d.stock.h = 30.0;
    let mut bit = d
        .tools
        .iter()
        .find(|t| t.shape == "vbit")
        .expect("a V-bit")
        .clone();
    bit.id = "engrave-30".into();
    bit.name = "30 engraving bit".into();
    bit.shape = "engrave".into();
    bit.angle = ANGLE;
    bit.dia = 3.175;
    bit.tip = 0.0;
    bit.pd = 0.5;
    d.tools.push(bit);
    let mut p = shapes::default_op_params("engrave-30");
    p.kind = OpKind::VCarve;
    p.depth = DEPTH;
    d.ops.push(patiocnc_core::model::Operation {
        name: String::new(),
        id: OperationId::from_wire(1).expect("an id"),
        p,
    });
    d.oid = 2;
    d.act = OperationId::from_wire(1);
    d.loops
        .push(shapes::new_poly(&LETTER, true, OperationId::from_wire(1)).expect("the letter"));
    d
}

/// Every move below the stock top: its two ends (x, y, z), in mm.
fn moves(gcode: &str) -> Vec<[[f64; 3]; 2]> {
    let mut at = [0.0, 0.0, f64::INFINITY];
    let mut out = Vec::new();
    for line in gcode.lines() {
        let code = line.split('(').next().unwrap_or("");
        let words: Vec<&str> = code.split_whitespace().collect();
        assert!(!words.contains(&"G20"), "the reader takes millimetres");
        assert!(
            !words
                .iter()
                .any(|w| matches!(*w, "G2" | "G3" | "G02" | "G03")),
            "arcs are off"
        );
        // only G0/G1 motion moves the tool here: a machine-coordinate move, a return home or an offset is not a cut
        if words.iter().any(|w| {
            matches!(
                *w,
                "G53" | "G28" | "G30" | "G92" | "G28.1" | "G30.1" | "G92.1"
            )
        }) {
            continue;
        }
        let get = |c: char| {
            words
                .iter()
                .find(|w| w.starts_with(c) && w.len() > 1)
                .and_then(|w| w[1..].parse::<f64>().ok())
        };
        let Some(_) = words
            .iter()
            .find(|w| matches!(**w, "G0" | "G1" | "G00" | "G01"))
            .or_else(|| {
                (get('X').is_some() || get('Y').is_some() || get('Z').is_some()).then_some(&"G1")
            })
        else {
            continue;
        };
        let to = [
            get('X').unwrap_or(at[0]),
            get('Y').unwrap_or(at[1]),
            get('Z').unwrap_or(at[2]),
        ];
        if at[2].min(to[2]) < 0.0 {
            out.push([at, to]);
        }
        at = to;
    }
    out
}

/// The lowest point of a sharp cone of slope `tn` (radius per depth) over the move `a` → `b`, at `p`.
fn cone_floor(p: Pt, [a, b]: [[f64; 3]; 2], tn: f64) -> f64 {
    let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let length = dx.hypot(dy);
    let at = |s: f64| {
        let q = if length > 0.0 {
            [a[0] + dx * s / length, a[1] + dy * s / length]
        } else {
            [a[0], a[1]]
        };
        let z = if length > 0.0 {
            a[2] + dz * s / length
        } else {
            a[2].min(b[2])
        };
        z + (p[0] - q[0]).hypot(p[1] - q[1]) / tn
    };
    if length == 0.0 {
        return at(0.0);
    }
    // the height is convex along the move: its minimum is where its slope is zero, or an end
    let u = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length;
    let h = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / length;
    let k = tn * dz / length;
    let s = if k.abs() < 1.0 {
        u - k * h / (1.0 - k * k).sqrt()
    } else if k > 0.0 {
        0.0
    } else {
        length
    };
    at(s.clamp(0.0, length)).min(at(0.0)).min(at(length))
}

fn distance_to_drawing(p: Pt) -> (bool, f64) {
    let mut inside = false;
    let mut best = f64::INFINITY;
    for i in 0..LETTER.len() {
        let (a, b) = (LETTER[i], LETTER[(i + 1) % LETTER.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1])
        {
            inside = !inside;
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        best = best.min((p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t));
    }
    (inside, best)
}

/// The most stock (mm above the floor) the program leaves at a grid point of the floor, and where; and how many points.
fn highest_on_floor(gcode: &str) -> (f64, Pt, usize) {
    let tn = (ANGLE.to_radians() / 2.0).tan();
    let moves = moves(gcode);
    assert!(!moves.is_empty(), "no cutting moves");
    let room = DEPTH * tn + 0.006 + 0.01;
    let (lo, hi) = LETTER.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    );
    let (mut worst, mut at, mut count) = (f64::NEG_INFINITY, [0.0; 2], 0);
    let mut y = lo[1];
    while y <= hi[1] {
        let mut x = lo[0];
        while x <= hi[0] {
            let p = [x, y];
            if let (true, clearance) = distance_to_drawing(p) {
                if clearance >= room {
                    count += 1;
                    // only moves whose cone can reach the point below the cusp matter
                    let height = moves
                        .iter()
                        .filter(|[a, b]| {
                            let reach = (CUSP + DEPTH) * tn;
                            let (x0, x1) = (a[0].min(b[0]) - reach, a[0].max(b[0]) + reach);
                            let (y0, y1) = (a[1].min(b[1]) - reach, a[1].max(b[1]) + reach);
                            (x0..=x1).contains(&x) && (y0..=y1).contains(&y)
                        })
                        .map(|&m| cone_floor(p, m, tn))
                        .fold(f64::INFINITY, f64::min)
                        + DEPTH;
                    if height > worst {
                        (worst, at) = (height, p);
                    }
                }
            }
            x += STEP;
        }
        y += STEP;
    }
    (worst, at, count)
}

/// The floor of the letter stands within the full cusp, 0.12 mm, plus the grid's slack (half a diagonal over tan 15°, 0.026
/// mm). Before the sliver passes it kept 0.2430 mm in the middle of its sliver.
#[test]
fn a_floor_sliver_without_interior_passes_is_cleared_to_the_cusp() {
    let gcode = generate(&project(), Units::Metric)
        .expect("generate")
        .gcode();
    let (worst, at, count) = highest_on_floor(&gcode);
    println!(
        "floor of the letter: {count} grid points, highest {worst:.4} mm above the floor at X{:.3} Y{:.3}; {} lines",
        at[0],
        at[1],
        gcode.lines().count()
    );
    assert!(count > 1000, "the floor is {count} grid points");
    let slack = STEP * std::f64::consts::SQRT_2 / 2.0 / (ANGLE.to_radians() / 2.0).tan();
    assert!(
        worst <= CUSP + slack,
        "the floor keeps {worst:.4} mm at X{:.3} Y{:.3}, over the cusp {CUSP} + {slack:.4}",
        at[0],
        at[1]
    );
}

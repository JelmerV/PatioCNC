//! Fluting: a tool that follows a path while its depth changes along the way, and optionally weaves from side to side.
//!
//! The settings are a [`Flute`] (`OpParams.flute`), split in two parts the card keeps apart:
//!
//! - the **depth profile** ([`Profile`]): how deep the tool is at each point of the path. Constant, a ramp from a start depth to the
//!   operation's depth, or a taper in and out at the ends (a classic flute). The operation's *Depth* is always the deepest point.
//! - the **pattern** (advanced): a [`Wave`] that lifts the tool up from the profile (`rise`) and a [`Wave`] that moves it sideways
//!   (`side`). Together they make waves, zigzags and stitches; a rise taller than the depth lifts the tool out of the stock.
//!
//! Everything here is a function of the distance `s` along the path, so the result does not depend on the direction the path is cut in.
//! [`sample`] turns one path into the points the tool follows (x, y and the depth); the strategy (`toolpath/strategy/flute.rs`) cuts
//! them in passes, and the card's preview draws [`preview`] of the same numbers.
use crate::i18n::n_;
use crate::ids::OperationId;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

fn d_true() -> bool {
    true
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The settings of a Flute operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flute {
    /// How deep the tool is along the path.
    #[serde(default)]
    pub profile: Profile,
    /// Pattern: lifts the tool up from the profile, by up to `amp` mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rise: Option<Wave>,
    /// Pattern: moves the tool sideways, up to `amp` mm to either side of the path (left of the direction of travel is positive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Wave>,
    /// Stretch or squeeze the waves a little so a whole number of them fits the length of each path (and a closed path joins up).
    #[serde(default = "d_true")]
    pub fit: bool,
    /// When not fitting, center whole repeats of the longest wave without changing either wavelength.
    #[serde(default, skip_serializing_if = "is_false")]
    pub center: bool,
    /// Pattern: the waves grow from nothing over this length (mm) at each end of the path; `None` = at full size from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<f64>,
    /// Open paths: cut every other pass backwards, so the tool goes down at the end where it is instead of travelling back.
    #[serde(default, skip_serializing_if = "is_false")]
    pub alt: bool,
}

impl Default for Flute {
    fn default() -> Self {
        Flute {
            profile: Profile::default(),
            rise: None,
            side: None,
            fit: true,
            center: false,
            fade: None,
            alt: false,
        }
    }
}

/// How deep the tool is along the path.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Profile {
    /// The operation's depth all along.
    Constant,
    /// From `start` (mm) at the start of the path to the operation's depth at its end.
    Ramp {
        #[serde(default)]
        start: f64,
        #[serde(default)]
        curve: Curve,
    },
    /// From the surface down to the depth over `inl` mm at the start, and back up over `out` mm at the end. When the path is too
    /// short for both, they shrink in proportion.
    Taper {
        #[serde(rename = "in")]
        inl: f64,
        out: f64,
        #[serde(default)]
        curve: Curve,
    },
}

impl Default for Profile {
    fn default() -> Self {
        Profile::Taper {
            inl: 20.0,
            out: 20.0,
            curve: Curve::Smooth,
        }
    }
}

impl Profile {
    /// The mode's name as stored (`"constant"`, `"ramp"`, `"taper"`).
    pub const fn mode(&self) -> &'static str {
        match self {
            Profile::Constant => "constant",
            Profile::Ramp { .. } => "ramp",
            Profile::Taper { .. } => "taper",
        }
    }

    /// The profile of `mode` with its own defaults, keeping the curve of `self` where both have one.
    pub fn with_mode(&self, mode: &str) -> Profile {
        let curve = match self {
            Profile::Ramp { curve, .. } | Profile::Taper { curve, .. } => *curve,
            Profile::Constant => Curve::Smooth,
        };
        match mode {
            "constant" => Profile::Constant,
            // a ramp has no round end: it is one slope
            "ramp" => Profile::Ramp {
                start: 0.0,
                curve: if curve == Curve::Round {
                    Curve::Smooth
                } else {
                    curve
                },
            },
            _ => Profile::Taper {
                inl: 20.0,
                out: 20.0,
                curve,
            },
        }
    }
}

/// The shape of a ramp or taper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    /// A straight slope.
    Linear,
    /// Eases in and out (no kink where the slope starts or ends).
    #[default]
    Smooth,
    /// A quarter circle: steep at the surface and flat at the bottom, the rounded end of a carved flute.
    Round,
}

impl Curve {
    pub const ALL: [Curve; 3] = [Curve::Linear, Curve::Smooth, Curve::Round];

    /// The untranslated name (a key for `tr`).
    pub const fn name_key(self) -> &'static str {
        match self {
            Curve::Linear => n_("Straight"),
            Curve::Smooth => n_("Smooth"),
            Curve::Round => n_("Round end"),
        }
    }

    /// `u` (0..1 of the way along the slope) to the fraction of the depth reached there.
    pub fn at(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self {
            Curve::Linear => u,
            Curve::Smooth => u * u * (3.0 - 2.0 * u),
            Curve::Round => (1.0 - (1.0 - u) * (1.0 - u)).max(0.0).sqrt(),
        }
    }
}

/// The shape of a wave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Sine,
    /// Straight lines between the peaks: a zigzag.
    Triangle,
    /// Jumps between the two extremes halfway through each wave.
    Square,
    /// A slow climb and a sudden drop.
    Saw,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Sine, Shape::Triangle, Shape::Square, Shape::Saw];

    /// The untranslated name (a key for `tr`).
    pub const fn name_key(self) -> &'static str {
        match self {
            Shape::Sine => n_("Wave"),
            Shape::Triangle => n_("Zigzag"),
            Shape::Square => n_("Square"),
            Shape::Saw => n_("Saw"),
        }
    }

    /// Side to side, -1..1, at `x` waves along (starting on the centre line, going up).
    pub fn swing(self, x: f64) -> f64 {
        let f = x - x.floor();
        match self {
            Shape::Sine => (TAU * x).sin(),
            Shape::Triangle => {
                if f < 0.25 {
                    4.0 * f
                } else if f < 0.75 {
                    2.0 - 4.0 * f
                } else {
                    4.0 * f - 4.0
                }
            }
            Shape::Square => {
                if f < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Shape::Saw => {
                let g = f + 0.5;
                2.0 * (g - g.floor()) - 1.0
            }
        }
    }

    /// Up from the bottom, 0..1, at `x` waves along (starting at the bottom).
    pub fn lift(self, x: f64) -> f64 {
        let f = x - x.floor();
        match self {
            Shape::Sine => 0.5 - 0.5 * (TAU * x).cos(),
            Shape::Triangle => 1.0 - (1.0 - 2.0 * f).abs(),
            Shape::Square => {
                if (0.25..0.75).contains(&f) {
                    1.0
                } else {
                    0.0
                }
            }
            Shape::Saw => f,
        }
    }

    /// Whether the wave jumps (the sampler puts the jump on a point of its own).
    pub const fn jumps(self) -> bool {
        matches!(self, Shape::Square | Shape::Saw)
    }
}

/// A repeating wave along the path.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Wave {
    #[serde(default)]
    pub shape: Shape,
    /// How far it goes, mm: the height of a rise, the distance to either side of a sideways wave.
    pub amp: f64,
    /// The length of one wave along the path, mm.
    pub len: f64,
    /// Where the first wave starts, degrees (360 = one whole wave).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub phase: f64,
}

impl Wave {
    fn ok(&self) -> bool {
        self.amp.is_finite() && self.amp > 0.0 && self.len.is_finite() && self.len > 0.0
    }
}

/// Ready-made patterns for the card: each sets both waves, which can then be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    /// No pattern: only the depth profile.
    None,
    /// The tool rises and falls as it goes: beads along the groove.
    Beads,
    /// The tool weaves from side to side at the same depth.
    Zigzag,
    /// Short cuts with the tool lifted out in between: a dashed line.
    Dashes,
    /// A zigzag across the line that lifts out of the stock where it crosses it, like a sewing machine's stitch.
    Stitch,
}

impl Pattern {
    pub const ALL: [Pattern; 5] = [
        Pattern::None,
        Pattern::Beads,
        Pattern::Zigzag,
        Pattern::Dashes,
        Pattern::Stitch,
    ];

    /// The untranslated name (a key for `tr`).
    pub const fn name_key(self) -> &'static str {
        match self {
            Pattern::None => n_("None"),
            Pattern::Beads => n_("Beads (up and down)"),
            Pattern::Zigzag => n_("Zigzag (side to side)"),
            Pattern::Dashes => n_("Dashes"),
            Pattern::Stitch => n_("Stitch (over the line)"),
        }
    }

    /// The waves of the pattern for a cut `depth` mm deep with a tool `dia` mm wide.
    pub fn waves(self, depth: f64, dia: f64) -> (Option<Wave>, Option<Wave>) {
        let d = depth.max(0.1);
        let w = dia.max(0.5);
        match self {
            Pattern::None => (None, None),
            Pattern::Beads => (
                Some(Wave {
                    shape: Shape::Sine,
                    amp: d * 0.5,
                    len: (w * 3.0).max(4.0),
                    phase: 0.0,
                }),
                None,
            ),
            Pattern::Zigzag => (
                None,
                Some(Wave {
                    shape: Shape::Triangle,
                    amp: w,
                    len: (w * 4.0).max(4.0),
                    phase: 0.0,
                }),
            ),
            Pattern::Dashes => (
                Some(Wave {
                    shape: Shape::Square,
                    amp: d + 1.0,
                    len: (w * 4.0).max(5.0),
                    phase: 0.0,
                }),
                None,
            ),
            Pattern::Stitch => {
                let len = (w * 4.0).max(5.0);
                // lifted (rise at its top) where the zigzag crosses the line, at full depth at its far points
                (
                    Some(Wave {
                        shape: Shape::Sine,
                        amp: d + 1.0,
                        len: len / 2.0,
                        phase: 180.0,
                    }),
                    Some(Wave {
                        shape: Shape::Triangle,
                        amp: w * 1.5,
                        len,
                        phase: 0.0,
                    }),
                )
            }
        }
    }

    /// The pattern the waves are, if they are one of these as made (`None` = changed by hand: "Custom").
    pub fn of(f: &Flute, depth: f64, dia: f64) -> Option<Pattern> {
        Pattern::ALL
            .into_iter()
            .find(|p| p.waves(depth, dia) == (f.rise, f.side))
    }
}

/// The depth (mm below the top, negative = above it) and the sideways offset (mm, left positive) at `s` mm along a path `len` mm
/// long, for an operation `depth` mm deep. `scale` stretches the waves (see [`fit_scale`]).
pub fn at(f: &Flute, s: f64, len: f64, depth: f64, scale: f64) -> (f64, f64) {
    let base = base_depth(&f.profile, s, len, depth);
    let fade = match f.fade.filter(|v| *v > 0.0) {
        Some(fl) => Curve::Smooth.at(s.min(len - s).max(0.0) / fl),
        None => 1.0,
    };
    let s = s - origin(f, len);
    let rise = f.rise.filter(Wave::ok).map_or(0.0, |w| {
        w.amp * w.shape.lift(s / (w.len * scale) + w.phase / 360.0) * fade
    });
    let side = f.side.filter(Wave::ok).map_or(0.0, |w| {
        w.amp * w.shape.swing(s / (w.len * scale) + w.phase / 360.0) * fade
    });
    (base - rise, side)
}

/// The depth of the profile alone at `s` mm along a path `len` mm long.
pub fn base_depth(p: &Profile, s: f64, len: f64, depth: f64) -> f64 {
    match *p {
        Profile::Constant => depth,
        Profile::Ramp { start, curve } => {
            let u = if len > 0.0 { s / len } else { 1.0 };
            start + (depth - start) * curve.at(u)
        }
        Profile::Taper { inl, out, curve } => {
            let (a, b) = taper_lengths(inl, out, len);
            let mut d = depth;
            if a > 0.0 && s < a {
                d = d.min(depth * curve.at(s / a));
            }
            if b > 0.0 && len - s < b {
                d = d.min(depth * curve.at((len - s) / b));
            }
            d
        }
    }
}

/// The taper lengths as used on a path `len` long: shrunk in proportion when they do not both fit.
fn taper_lengths(inl: f64, out: f64, len: f64) -> (f64, f64) {
    let (a, b) = (inl.max(0.0), out.max(0.0));
    if a + b > len && a + b > 0.0 {
        (a * len / (a + b), b * len / (a + b))
    } else {
        (a, b)
    }
}

fn longest_wave(f: &Flute) -> f64 {
    [f.rise, f.side]
        .into_iter()
        .flatten()
        .filter(Wave::ok)
        .map(|w| w.len)
        .fold(0.0, f64::max)
}

// Translate both waves together so their relative timing stays intact.
fn origin(f: &Flute, len: f64) -> f64 {
    if f.center && !f.fit {
        let period = longest_wave(f);
        if period > 0.0 {
            return (len % period) / 2.0;
        }
    }
    0.0
}

/// How much the waves are stretched on a path `len` long so a whole number of the longest one fits (1 when `fit` is off or there is
/// no wave). The other wave keeps its ratio to it.
pub fn fit_scale(f: &Flute, len: f64) -> f64 {
    if !f.fit || len <= 0.0 {
        return 1.0;
    }
    let longest = longest_wave(f);
    if longest <= 0.0 {
        return 1.0;
    }
    let n = (len / longest).round().max(1.0);
    len / (n * longest)
}

/// The deepest the tool goes on a path `len` long (the profile's deepest point; a rise only lifts).
pub fn max_depth(f: &Flute, depth: f64) -> f64 {
    match f.profile {
        Profile::Ramp { start, .. } => start.max(depth),
        _ => depth,
    }
}

/// Why the points of a path cannot be made.
#[derive(Debug, Clone, PartialEq)]
pub enum SampleError {
    /// More points than [`MAX_POINTS`]: a wave too short for the length of the path.
    TooMany(usize),
}

/// The most points one path may become.
pub const MAX_POINTS: usize = 2_000_000;

/// The points the tool follows along one path (mm, `closed` = the last point joins the first): x, y and the depth there. The corners
/// of the path are kept; between them, points are put in every `step` mm where the depth or the offset bends (a wave, a curved
/// slope), never more than 1/48 of the shortest wave apart, and on the jumps of a square or saw wave. A closed path's first point is
/// repeated at the end.
pub fn sample(
    pts: &[[f64; 2]],
    closed: bool,
    f: &Flute,
    depth: f64,
    step: f64,
) -> Result<Vec<[f64; 3]>, SampleError> {
    let mut v: Vec<[f64; 2]> = pts.to_vec();
    v.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
    if closed && v.len() > 1 && v.first() != v.last() {
        v.push(v[0]);
    }
    if v.len() < 2 {
        return Ok(Vec::new());
    }
    // distance along the path at each corner
    let mut cum = vec![0.0];
    for w in v.windows(2) {
        cum.push(cum[cum.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let len = cum[cum.len() - 1];
    if len <= 0.0 {
        return Ok(Vec::new());
    }
    let scale = fit_scale(f, len);
    let waves: Vec<Wave> = [f.rise, f.side]
        .into_iter()
        .flatten()
        .filter(Wave::ok)
        .collect();
    let curved = matches!(f.profile, Profile::Ramp { curve, .. } | Profile::Taper { curve, .. } if curve != Curve::Linear);
    let dense = curved || !waves.is_empty() || f.fade.is_some_and(|v| v > 0.0);
    let shortest = waves
        .iter()
        .map(|w| w.len * scale)
        .fold(f64::INFINITY, f64::min);
    let step = if dense {
        step.max(0.01).min(shortest / 48.0)
    } else {
        f64::INFINITY
    };
    // the distances where something starts or stops: the ends of a taper, the fades, the jumps of the waves
    let mut breaks: Vec<f64> = Vec::new();
    if let Profile::Taper { inl, out, .. } = f.profile {
        let (a, b) = taper_lengths(inl, out, len);
        breaks.push(a);
        breaks.push(len - b);
    }
    if let Some(fl) = f.fade.filter(|v| *v > 0.0) {
        breaks.push(fl.min(len / 2.0));
        breaks.push(len - fl.min(len / 2.0));
    }
    for w in &waves {
        if !w.shape.jumps() {
            continue;
        }
        let wl = w.len * scale;
        let jumps_per: &[f64] = if w.shape == Shape::Square {
            &[0.0, 0.25, 0.5, 0.75]
        } else {
            &[0.0, 0.5]
        };
        let n = (len / wl).ceil() as usize + 1;
        if n.saturating_mul(jumps_per.len()) > MAX_POINTS {
            return Err(SampleError::TooMany(n * jumps_per.len()));
        }
        let shift = origin(f, len);
        let phase = if shift == 0.0 {
            w.phase / 360.0
        } else {
            (w.phase / 360.0 - shift / wl).rem_euclid(1.0)
        };
        for i in 0..=n {
            for j in jumps_per {
                // the jump falls where the wave's own position `s/wl + phase` crosses a whole number plus `j`
                let s = (i as f64 + j - phase) * wl;
                if s > 1e-9 && s < len - 1e-9 {
                    breaks.push(s);
                }
            }
        }
    }
    breaks.retain(|s| *s > 1e-9 && *s < len - 1e-9);
    breaks.sort_by(f64::total_cmp);
    let estimate = if step.is_finite() {
        (len / step) as usize + v.len() + breaks.len() * 2
    } else {
        v.len() + breaks.len()
    };
    if estimate > MAX_POINTS {
        return Err(SampleError::TooMany(estimate));
    }

    // the distances to put points at, with the segment each lies on, in order along the path
    let mut stations: Vec<(f64, usize)> = Vec::with_capacity(estimate + 2);
    let mut bi = 0;
    for i in 0..v.len() - 1 {
        let (s0, s1) = (cum[i], cum[i + 1]);
        stations.push((s0, i));
        let mut next = s0;
        loop {
            let even = if step.is_finite() {
                next + step
            } else {
                f64::INFINITY
            };
            while bi < breaks.len() && breaks[bi] <= next + 1e-9 {
                bi += 1;
            }
            let br = breaks.get(bi).copied().unwrap_or(f64::INFINITY);
            let t = even.min(br);
            if t >= s1 - 1e-9 {
                break;
            }
            stations.push((t, i));
            next = t;
        }
    }
    stations.push((len, v.len() - 2));

    let mut out = Vec::with_capacity(stations.len() + breaks.len());
    for (k, &(s, seg)) in stations.iter().enumerate() {
        let (a, b) = (v[seg], v[seg + 1]);
        let sl = cum[seg + 1] - cum[seg];
        let u = if sl > 0.0 {
            ((s - cum[seg]) / sl).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
        let jump = breaks.binary_search_by(|x| x.total_cmp(&s)).is_ok()
            && waves.iter().any(|w| w.shape.jumps());
        // at a jump: the point just before it, then the point after it, at the same place
        let values: Vec<(f64, f64)> = if jump {
            vec![
                at(f, s - 1e-7, len, depth, scale),
                at(f, s + 1e-7, len, depth, scale),
            ]
        } else {
            vec![at(f, s, len, depth, scale)]
        };
        let n = side_normal(&v, &cum, seg, s, closed, k == 0 || k == stations.len() - 1);
        for (d, o) in values {
            let q = [p[0] + n[0] * o, p[1] + n[1] * o, d];
            // a jump that is not one for these waves (a break of the other) gives the same point twice
            if out.last().is_some_and(|l: &[f64; 3]| {
                (l[0] - q[0]).abs() < 1e-9
                    && (l[1] - q[1]).abs() < 1e-9
                    && (l[2] - q[2]).abs() < 1e-9
            }) {
                continue;
            }
            out.push(q);
        }
    }
    Ok(out)
}

/// The unit normal (left of the direction of travel) at `s` on segment `seg`: the segment's own, or at a corner the bisector of the
/// two segments that meet there (a closed path's first and last points are a corner too).
fn side_normal(
    v: &[[f64; 2]],
    cum: &[f64],
    seg: usize,
    s: f64,
    closed: bool,
    end: bool,
) -> [f64; 2] {
    let nrm = |i: usize| {
        let (a, b) = (v[i], v[i + 1]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
        [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
    };
    let last = v.len() - 2;
    let here = nrm(seg);
    let other = if (s - cum[seg]).abs() < 1e-9 {
        if seg > 0 {
            Some(nrm(seg - 1))
        } else if closed && end {
            Some(nrm(last))
        } else {
            None
        }
    } else if (cum[seg + 1] - s).abs() < 1e-9 {
        if seg < last {
            Some(nrm(seg + 1))
        } else if closed && end {
            Some(nrm(0))
        } else {
            None
        }
    } else {
        None
    };
    match other {
        Some(o) => {
            let m = [here[0] + o[0], here[1] + o[1]];
            let l = m[0].hypot(m[1]);
            if l < 1e-9 {
                here
            } else {
                [m[0] / l, m[1] / l]
            }
        }
        None => here,
    }
}

/// The card's preview: `n` points along a straight path `len` mm long, each (distance, depth, offset).
pub fn preview(f: &Flute, len: f64, depth: f64, n: usize) -> Vec<[f64; 3]> {
    let n = n.max(2);
    let scale = fit_scale(f, len);
    (0..n)
        .map(|i| {
            let s = len * i as f64 / (n - 1) as f64;
            let (d, o) = at(f, s, len, depth, scale);
            [s, d, o]
        })
        .collect()
}

/// The length of the longest path of operation `op` (mm), for the card's preview; 100 mm when it has none.
pub fn longest_path(d: &crate::model::ProjectData, op: OperationId) -> f64 {
    let len = d
        .loops
        .iter()
        .filter(|l| l.uses_operation(op) && l.pts.len() >= 4)
        .map(|l| {
            let v: Vec<[f64; 2]> = l
                .path()
                .iter()
                .map(|q| [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0])
                .collect();
            let mut n: f64 = v
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            if l.closed() && v.len() > 2 {
                n += (v[0][0] - v[v.len() - 1][0]).hypot(v[0][1] - v[v.len() - 1][1]);
            }
            n
        })
        .fold(0.0, f64::max);
    if len > 0.0 {
        len
    } else {
        100.0
    }
}

/// How wide (radius, mm) the cut of `tool` is at the surface when its tip is `d` mm deep: the tool's own radius for a flat end mill,
/// less for a V-bit or a ball nose that is not in to its full width; 0 above the surface.
pub fn cut_radius(tool: &crate::model::Tool, d: f64) -> f64 {
    if d <= 0.0 {
        0.0
    } else {
        crate::toolpath::ToolGeo::new(tool).r_at(d)
    }
}

/// The values the card's fields may take: lengths along the path (taper, wave length, fade), sizes of a wave, depths, a phase.
pub const ALONG: (f64, f64) = (0.0, 10_000.0);
pub const WAVE_LEN: (f64, f64) = (0.2, 10_000.0);
pub const AMP: (f64, f64) = (0.01, 100.0);
pub const START: (f64, f64) = (0.0, 1000.0);
pub const PHASE: (f64, f64) = (-360.0, 360.0);

#[cfg(test)]
mod tests {
    use super::*;

    fn flute(profile: Profile) -> Flute {
        Flute {
            profile,
            ..Flute::default()
        }
    }

    #[test]
    fn curves_start_at_zero_and_end_at_one() {
        for c in Curve::ALL {
            assert!(c.at(0.0).abs() < 1e-12, "{c:?}");
            assert!((c.at(1.0) - 1.0).abs() < 1e-12, "{c:?}");
            assert!(c.at(0.5) > 0.0 && c.at(0.5) < 1.0);
        }
        // a round end is steep at the surface: halfway along it is already well past halfway down
        assert!(Curve::Round.at(0.5) > 0.8);
        assert!((Curve::Smooth.at(0.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn waves_start_where_they_say() {
        for s in Shape::ALL {
            for i in 0..200 {
                let x = i as f64 / 37.0;
                let (w, l) = (s.swing(x), s.lift(x));
                assert!((-1.0..=1.0).contains(&w), "{s:?} swing {w} at {x}");
                assert!((0.0..=1.0).contains(&l), "{s:?} lift {l} at {x}");
            }
            assert!(s.lift(0.0).abs() < 1e-12, "{s:?} starts at the bottom");
        }
        assert!(
            Shape::Sine.swing(0.0).abs() < 1e-12
                && Shape::Triangle.swing(0.0).abs() < 1e-12
                && Shape::Saw.swing(0.0).abs() < 1e-12
        );
        assert!(
            (Shape::Triangle.swing(0.25) - 1.0).abs() < 1e-12
                && (Shape::Triangle.swing(0.75) + 1.0).abs() < 1e-12
        );
        assert!(
            (Shape::Sine.lift(0.5) - 1.0).abs() < 1e-12
                && (Shape::Triangle.lift(0.5) - 1.0).abs() < 1e-12
        );
    }

    #[test]
    fn a_constant_profile_keeps_the_depth() {
        let f = flute(Profile::Constant);
        for s in [0.0, 10.0, 50.0, 100.0] {
            assert_eq!(at(&f, s, 100.0, 3.0, 1.0), (3.0, 0.0));
        }
    }

    #[test]
    fn a_ramp_goes_from_its_start_to_the_depth() {
        let f = flute(Profile::Ramp {
            start: 1.0,
            curve: Curve::Linear,
        });
        assert!((at(&f, 0.0, 100.0, 5.0, 1.0).0 - 1.0).abs() < 1e-12);
        assert!((at(&f, 50.0, 100.0, 5.0, 1.0).0 - 3.0).abs() < 1e-12);
        assert!((at(&f, 100.0, 100.0, 5.0, 1.0).0 - 5.0).abs() < 1e-12);
        // a ramp upwards: the start is the deepest point
        let up = flute(Profile::Ramp {
            start: 6.0,
            curve: Curve::Linear,
        });
        assert!((at(&up, 100.0, 100.0, 2.0, 1.0).0 - 2.0).abs() < 1e-12);
        assert_eq!(max_depth(&up, 2.0), 6.0);
    }

    #[test]
    fn a_taper_comes_in_and_goes_out() {
        let f = flute(Profile::Taper {
            inl: 20.0,
            out: 10.0,
            curve: Curve::Linear,
        });
        let d = |s| at(&f, s, 100.0, 4.0, 1.0).0;
        assert!(d(0.0).abs() < 1e-12);
        assert!((d(10.0) - 2.0).abs() < 1e-12);
        assert!((d(20.0) - 4.0).abs() < 1e-12);
        assert!((d(60.0) - 4.0).abs() < 1e-12);
        assert!((d(95.0) - 2.0).abs() < 1e-12);
        assert!(d(100.0).abs() < 1e-12);
        // too short for both: they shrink in proportion and meet in the middle (2:1)
        let short = |s| at(&f, s, 15.0, 4.0, 1.0).0;
        assert!((short(10.0) - 4.0).abs() < 1e-9);
        assert!(short(0.0).abs() < 1e-12 && short(15.0).abs() < 1e-12);
    }

    #[test]
    fn a_rise_lifts_from_the_profile_and_a_side_wave_swings_both_ways() {
        let f = Flute {
            profile: Profile::Constant,
            rise: Some(Wave {
                shape: Shape::Sine,
                amp: 1.0,
                len: 10.0,
                phase: 0.0,
            }),
            side: Some(Wave {
                shape: Shape::Triangle,
                amp: 2.0,
                len: 20.0,
                phase: 0.0,
            }),
            fit: false,
            ..Flute::default()
        };
        let (d0, o0) = at(&f, 0.0, 100.0, 3.0, 1.0);
        assert!((d0 - 3.0).abs() < 1e-12 && o0.abs() < 1e-12);
        let (d5, o5) = at(&f, 5.0, 100.0, 3.0, 1.0);
        assert!(
            (d5 - 2.0).abs() < 1e-12,
            "lifted by the full rise halfway through the wave: {d5}"
        );
        assert!(
            (o5 - 2.0).abs() < 1e-12,
            "a quarter of the zigzag: full left: {o5}"
        );
        assert!(
            (at(&f, 15.0, 100.0, 3.0, 1.0).1 + 2.0).abs() < 1e-12,
            "full right three quarters along"
        );
    }

    #[test]
    fn fading_grows_the_waves_from_the_ends() {
        let f = Flute {
            profile: Profile::Constant,
            side: Some(Wave {
                shape: Shape::Square,
                amp: 2.0,
                len: 10.0,
                phase: 0.0,
            }),
            fade: Some(20.0),
            fit: false,
            ..Flute::default()
        };
        assert!(at(&f, 1.0, 100.0, 3.0, 1.0).1.abs() < 0.1);
        assert!((at(&f, 50.0 + 1.0, 100.0, 3.0, 1.0).1 - 2.0).abs() < 1e-12);
        assert!(at(&f, 99.0, 100.0, 3.0, 1.0).1.abs() < 0.1);
    }

    #[test]
    fn fitting_makes_a_whole_number_of_the_longest_wave() {
        let f = Flute {
            side: Some(Wave {
                shape: Shape::Sine,
                amp: 1.0,
                len: 30.0,
                phase: 0.0,
            }),
            rise: Some(Wave {
                shape: Shape::Sine,
                amp: 1.0,
                len: 15.0,
                phase: 0.0,
            }),
            ..Flute::default()
        };
        let k = fit_scale(&f, 100.0);
        assert!(
            (100.0 / (30.0 * k) - 3.0).abs() < 1e-12,
            "three waves of 33.3 mm"
        );
        assert!(
            (100.0 / (15.0 * k) - 6.0).abs() < 1e-12,
            "the rise keeps its ratio"
        );
        assert_eq!(
            fit_scale(
                &Flute {
                    fit: false,
                    ..f.clone()
                },
                100.0
            ),
            1.0
        );
        assert_eq!(
            fit_scale(&Flute::default(), 100.0),
            1.0,
            "no wave: nothing to fit"
        );
        // shorter than one wave: one whole wave, squeezed
        assert!((fit_scale(&f, 10.0) * 30.0 - 10.0).abs() < 1e-12);
    }

    #[test]
    fn a_straight_constant_line_stays_two_points() {
        let pts = sample(
            &[[0.0, 0.0], [100.0, 0.0]],
            false,
            &flute(Profile::Constant),
            2.0,
            0.5,
        )
        .unwrap();
        assert_eq!(pts, vec![[0.0, 0.0, 2.0], [100.0, 0.0, 2.0]]);
        // a linear taper only needs its corners
        let t = sample(
            &[[0.0, 0.0], [100.0, 0.0]],
            false,
            &flute(Profile::Taper {
                inl: 20.0,
                out: 30.0,
                curve: Curve::Linear,
            }),
            2.0,
            0.5,
        )
        .unwrap();
        assert_eq!(
            t,
            vec![
                [0.0, 0.0, 0.0],
                [20.0, 0.0, 2.0],
                [70.0, 0.0, 2.0],
                [100.0, 0.0, 0.0]
            ]
        );
    }

    #[test]
    fn a_smooth_taper_is_sampled_at_the_step_and_keeps_the_corners() {
        let f = flute(Profile::Taper {
            inl: 10.0,
            out: 10.0,
            curve: Curve::Smooth,
        });
        let pts = sample(
            &[[0.0, 0.0], [50.0, 0.0], [50.0, 50.0]],
            false,
            &f,
            3.0,
            0.5,
        )
        .unwrap();
        assert!(
            pts.iter().any(|p| p[0] == 50.0 && p[1] == 0.0),
            "the corner is a point"
        );
        for w in pts.windows(2) {
            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            assert!(l <= 0.5 + 1e-9, "{l}");
        }
        assert!((pts.last().unwrap()[2]).abs() < 1e-12 && pts[0][2].abs() < 1e-12);
    }

    #[test]
    fn a_zigzag_moves_left_of_the_direction_of_travel_first() {
        let f = Flute {
            profile: Profile::Constant,
            side: Some(Wave {
                shape: Shape::Triangle,
                amp: 1.0,
                len: 10.0,
                phase: 0.0,
            }),
            fit: true,
            ..Flute::default()
        };
        let pts = sample(&[[0.0, 0.0], [40.0, 0.0]], false, &f, 1.0, 0.5).unwrap();
        let at_x = |x: f64| pts.iter().find(|p| (p[0] - x).abs() < 1e-6).unwrap()[1];
        assert!((at_x(2.5) - 1.0).abs() < 1e-9, "left of +X is +Y");
        assert!((at_x(7.5) + 1.0).abs() < 1e-9);
        assert!(at_x(40.0).abs() < 1e-9, "fitted: ends back on the line");
    }

    #[test]
    fn a_square_wave_jumps_on_a_point_of_its_own() {
        let f = Flute {
            profile: Profile::Constant,
            rise: Some(Wave {
                shape: Shape::Square,
                amp: 3.0,
                len: 10.0,
                phase: 0.0,
            }),
            ..Flute::default()
        };
        let pts = sample(&[[0.0, 0.0], [20.0, 0.0]], false, &f, 2.0, 0.5).unwrap();
        // up at 2.5 mm: two points there, at depth then lifted out of the stock
        let at25: Vec<f64> = pts
            .iter()
            .filter(|p| (p[0] - 2.5).abs() < 1e-6)
            .map(|p| p[2])
            .collect();
        assert_eq!(at25.len(), 2, "{at25:?}");
        assert!(
            (at25[0] - 2.0).abs() < 1e-9 && (at25[1] + 1.0).abs() < 1e-9,
            "{at25:?}"
        );
    }

    #[test]
    fn a_closed_path_ends_where_it_starts() {
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let f = Flute {
            profile: Profile::Constant,
            side: Some(Wave {
                shape: Shape::Sine,
                amp: 1.0,
                len: 7.0,
                phase: 0.0,
            }),
            ..Flute::default()
        };
        let pts = sample(&sq, true, &f, 1.0, 0.5).unwrap();
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        assert!(
            (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9 && (a[2] - b[2]).abs() < 1e-9
        );
    }

    #[test]
    fn too_many_points_is_refused() {
        let f = Flute {
            profile: Profile::Constant,
            side: Some(Wave {
                shape: Shape::Sine,
                amp: 1.0,
                len: 0.001,
                phase: 0.0,
            }),
            fit: false,
            ..Flute::default()
        };
        assert!(matches!(
            sample(&[[0.0, 0.0], [1000.0, 0.0]], false, &f, 1.0, 0.5),
            Err(SampleError::TooMany(_))
        ));
    }

    #[test]
    fn patterns_are_recognised_until_changed() {
        for p in Pattern::ALL {
            let (rise, side) = p.waves(3.0, 6.0);
            let mut f = Flute {
                rise,
                side,
                ..Flute::default()
            };
            assert_eq!(Pattern::of(&f, 3.0, 6.0), Some(p));
            if let Some(w) = f.side.as_mut().or(f.rise.as_mut()) {
                w.amp += 0.5;
                assert_eq!(
                    Pattern::of(&f, 3.0, 6.0),
                    None,
                    "{p:?} changed by hand is custom"
                );
            }
        }
        // the stitch is lifted out of the stock where it crosses the line and at full depth at its far points
        let (rise, side) = Pattern::Stitch.waves(3.0, 6.0);
        let f = Flute {
            profile: Profile::Constant,
            rise,
            side,
            fit: false,
            ..Flute::default()
        };
        let (d0, o0) = at(&f, 0.0, 1000.0, 3.0, 1.0);
        assert!(d0 < 0.0 && o0.abs() < 1e-9, "{d0} {o0}");
        let q = side.unwrap().len / 4.0;
        let (dq, oq) = at(&f, q, 1000.0, 3.0, 1.0);
        assert!(
            (dq - 3.0).abs() < 1e-9 && (oq - side.unwrap().amp).abs() < 1e-9,
            "{dq} {oq}"
        );
    }

    #[test]
    fn the_preview_length_is_the_longest_path_of_the_operation() {
        let mut d = crate::shapes::blank_project().data;
        assert_eq!(
            longest_path(&d, OperationId::from_wire(1).unwrap()),
            100.0,
            "no shapes: 100 mm"
        );
        let line = |x1: i64, ops: Vec<OperationId>, c: u8| crate::model::LoopData {
            pts: vec![0, 0, x1, 0],
            ops,
            c,
            ..serde_json::from_str("{\"pts\":[]}").unwrap()
        };
        d.loops
            .push(line(30_000, vec![OperationId::from_wire(1).unwrap()], 0));
        d.loops
            .push(line(80_000, vec![OperationId::from_wire(2).unwrap()], 0));
        assert!((longest_path(&d, OperationId::from_wire(1).unwrap()) - 30.0).abs() < 1e-9);
        let mut sq = line(10_000, vec![OperationId::from_wire(1).unwrap()], 1);
        sq.pts = vec![0, 0, 40_000, 0, 40_000, 40_000, 0, 40_000];
        d.loops.push(sq);
        assert!(
            (longest_path(&d, OperationId::from_wire(1).unwrap()) - 160.0).abs() < 1e-9,
            "a closed path counts its closing edge"
        );
    }

    #[test]
    fn settings_round_trip_with_short_keys() {
        let f = Flute {
            profile: Profile::Taper {
                inl: 15.0,
                out: 25.0,
                curve: Curve::Round,
            },
            rise: Some(Wave {
                shape: Shape::Square,
                amp: 2.0,
                len: 8.0,
                phase: 90.0,
            }),
            side: None,
            fit: false,
            center: false,
            fade: Some(5.0),
            alt: true,
        };
        let json = serde_json::to_string(&f).unwrap();
        assert!(
            json.contains("\"mode\":\"taper\"")
                && json.contains("\"in\":15.0")
                && json.contains("\"curve\":\"round\""),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Flute>(&json).unwrap(), f);
        // everything left out is the default
        assert_eq!(
            serde_json::from_str::<Flute>("{}").unwrap(),
            Flute::default()
        );
        assert!(
            serde_json::from_str::<Flute>(r#"{"profile":{"mode":"spiral"}}"#).is_err(),
            "an unknown mode is refused"
        );
    }
}

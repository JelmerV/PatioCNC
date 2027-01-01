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
//!
//! A path's *start* is where its points start. [`Flute::flip`] names the paths whose profile is read from the other end ([`flip`]).
use crate::i18n::n_;
use crate::ids::{ObjectId, OperationId};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

mod flip;
pub(crate) use flip::{
    any as any_flips, copied, copied_by, dropped, forget_removed, keep_named, normalize_ids,
    project, unflipped,
};
pub use flip::{flips, Flips};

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
    /// The paths whose depth profile is read from their other end, by shape id: a taper's *in* is then at the end of the path, a
    /// ramp starts there. The pattern, its side and the direction of the cut stay as they are. An id of a Part's shape flips the path
    /// on every instance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flip: Vec<ObjectId>,
    /// In the cutting projection only ([`crate::expand::cutting`]): where the flipped paths stand among the shapes the operation cuts.
    #[serde(skip)]
    pub turned: Vec<usize>,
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
            flip: vec![],
            turned: vec![],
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
            Shape::Square => n_("Square wave"),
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
    pub(crate) fn ok(&self) -> bool {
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
            Pattern::None => n_("No pattern"),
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
/// long, for an operation `depth` mm deep. `scale` stretches the waves (see [`fit_scale`]); on a `flipped` path the profile is read
/// from the end of the path, the waves as always from its start.
pub fn at(f: &Flute, s: f64, len: f64, depth: f64, scale: f64, flipped: bool) -> (f64, f64) {
    let from = if flipped { len - s } else { s };
    let base = base_depth(&f.profile, from, len, depth);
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

/// The corners of a path (repeated ones once, a closed one ending where it starts) and the distance along it at each.
fn measured(pts: &[[f64; 2]], closed: bool) -> (Vec<[f64; 2]>, Vec<f64>) {
    let mut v: Vec<[f64; 2]> = pts.to_vec();
    v.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9);
    if closed && v.len() > 1 && v.first() != v.last() {
        v.push(v[0]);
    }
    let mut cum = vec![0.0];
    for w in v.windows(2) {
        cum.push(cum[cum.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    (v, cum)
}

/// About how many points [`sample`] makes of a path with waves, without making them.
pub fn points_for(f: &Flute, pts: &[[f64; 2]], closed: bool, step: f64) -> usize {
    let (v, cum) = measured(pts, closed);
    let len = cum.last().copied().unwrap_or(0.0);
    let scale = fit_scale(f, len);
    let shortest = [f.rise, f.side]
        .into_iter()
        .flatten()
        .filter(Wave::ok)
        .map(|w| w.len * scale)
        .fold(f64::INFINITY, f64::min);
    ((len / step.min(shortest / WAVE_POINTS)).ceil() as usize).saturating_add(v.len())
}

/// The points of the shortest wave: enough to follow it smoothly.
const WAVE_POINTS: f64 = 48.0;

/// The points the tool follows along one path (mm, `closed` = the last point joins the first): x, y and the depth there. The corners
/// of the path are kept; between them, points are put in every `step` mm where the depth or the offset bends (a wave, a curved
/// slope), never more than 1/48 of the shortest wave apart, and on the jumps of a square or saw wave. A closed path's first point is
/// repeated at the end. On a `flipped` path the depth profile is read from the end of the path ([`Flute::flip`]).
pub fn sample(
    pts: &[[f64; 2]],
    closed: bool,
    f: &Flute,
    flipped: bool,
    depth: f64,
    step: f64,
) -> Result<Vec<[f64; 3]>, SampleError> {
    let (v, cum) = measured(pts, closed);
    let len = cum.last().copied().unwrap_or(0.0);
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
        step.max(0.01).min(shortest / WAVE_POINTS)
    } else {
        f64::INFINITY
    };
    // the distances where something starts or stops: the ends of a taper, the fades, the jumps of the waves
    let mut breaks: Vec<f64> = Vec::new();
    if let Profile::Taper { inl, out, .. } = f.profile {
        let (a, b) = taper_lengths(inl, out, len);
        let (a, b) = if flipped { (b, a) } else { (a, b) };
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
        let n = ((len / wl).ceil() as usize).saturating_add(1);
        if n.saturating_mul(jumps_per.len()) > MAX_POINTS {
            return Err(SampleError::TooMany(n.saturating_mul(jumps_per.len())));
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
        ((len / step) as usize).saturating_add(v.len() + breaks.len() * 2)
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
                at(f, s - 1e-7, len, depth, scale, flipped),
                at(f, s + 1e-7, len, depth, scale, flipped),
            ]
        } else {
            vec![at(f, s, len, depth, scale, flipped)]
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
            let (d, o) = at(f, s, len, depth, scale, false);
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
mod tests;

//! Arc output: runs of short straight cutting moves that lie on a circle are written as one G2/G3 line.
//!
//! The fitter works on the program line by line, in the output units, with the numbers as they are written (rounded). Its core,
//! [`fit_items`], takes each line as an [`Item`]: a `G1` that changes X and/or Y alone (a cut), or anything else with the X and Y it
//! gives. The post engine builds the items from the program's events (`crate::post`), so any post format gets arcs. Only runs of cuts are
//! looked at; everything else
//! (rapids, plunges, ramps, spindle and comment lines) passes through unchanged. A run becomes an arc only when its points sit on
//! one circle within a very small tolerance AND each straight piece is already a fine approximation of that circle (0.03 mm), so a
//! polygon is never turned into a circle and a straight edge never gets a bow.

/// Points must lie this close to the fitted circle (mm). Shared with the independent motion cross-check (`crosscheck::ON_CIRCLE`).
pub const ON_CIRCLE: f64 = crate::crosscheck::ON_CIRCLE;
/// Largest gap between a straight piece and the circle it stands for (mm). A curve offset for the tool has chords this fine (joins to
/// 0.01 mm, thinned to 0.02 mm), so it becomes arcs; a longer straight piece is a straight edge and stays one, also between gentle bends.
const MAX_SAGITTA: f64 = 0.03;
/// The largest turn round the circle in one straight piece: a polygon of up to 14 sides stays one however small it is.
const MAX_TURN: f64 = 25.0 * std::f64::consts::PI / 180.0;
/// What a Grbl-type controller accepts for the difference between the start and end radius (mm); we stay well inside it.
const MAX_RADIUS_GAP: f64 = 0.004;
const MIN_RADIUS: f64 = 0.05;
const MAX_RADIUS: f64 = 1000.0;

/// One line of the program as the fitter sees it, with the numbers as written (output units, rounded).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Item {
    /// A `G1` that changes only X and/or Y: the axes it gives (the others stay where they are), and whether it writes a feed. A feed in
    /// the middle of a run starts a new run.
    Cut {
        x: Option<f64>,
        y: Option<f64>,
        f: bool,
    },
    /// Any other line: the X and Y it gives (none for a comment, a spindle or a tool line).
    Other { x: Option<f64>, y: Option<f64> },
}

impl Item {
    fn xy(&self) -> (Option<f64>, Option<f64>) {
        match *self {
            Item::Cut { x, y, .. } | Item::Other { x, y } => (x, y),
        }
    }
}

/// An arc that replaces the items `first..=last` (all cuts): it ends at `end`, its centre is `ij` from its start (rounded to the
/// decimals the fitter was given), clockwise or not. It writes the feed when the item `first` does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fitted {
    pub first: usize,
    pub last: usize,
    pub end: [f64; 2],
    pub ij: [f64; 2],
    pub cw: bool,
}

fn circle3(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<([f64; 2], f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (
        a[0] * a[0] + a[1] * a[1],
        b[0] * b[0] + b[1] * b[1],
        c[0] * c[0] + c[1] * c[1],
    );
    let ux = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let uy = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let r = ((a[0] - ux).powi(2) + (a[1] - uy).powi(2)).sqrt();
    Some(([ux, uy], r))
}

/// Does `p[0..=n]` form one arc of at most `max_sweep` radians (half a circle at most)? Returns (centre, clockwise).
fn fit(p: &[[f64; 2]], k: f64, max_sweep: f64) -> Option<([f64; 2], bool)> {
    let n = p.len();
    if n < 4 {
        return None;
    }
    let (c, r) = circle3(p[0], p[n / 2], p[n - 1])?;
    if r < MIN_RADIUS / k || r > MAX_RADIUS / k {
        return None;
    }
    let mut sign = 0.0_f64;
    let mut sweep = 0.0_f64;
    for i in 0..n {
        let d = ((p[i][0] - c[0]).powi(2) + (p[i][1] - c[1]).powi(2)).sqrt();
        if (d - r).abs() > ON_CIRCLE / k {
            return None;
        }
        if i + 1 < n {
            let l = ((p[i + 1][0] - p[i][0]).powi(2) + (p[i + 1][1] - p[i][1]).powi(2)).sqrt();
            if l < 1e-9 {
                return None;
            }
            let sag = r - (r * r - l * l / 4.0).max(0.0).sqrt();
            if sag > MAX_SAGITTA / k {
                return None;
            }
            let a0 = (p[i][1] - c[1]).atan2(p[i][0] - c[0]);
            let a1 = (p[i + 1][1] - c[1]).atan2(p[i + 1][0] - c[0]);
            let mut da = a1 - a0;
            while da > std::f64::consts::PI {
                da -= 2.0 * std::f64::consts::PI;
            }
            while da < -std::f64::consts::PI {
                da += 2.0 * std::f64::consts::PI;
            }
            if da == 0.0 || da.abs() > MAX_TURN {
                return None;
            }
            if sign == 0.0 {
                sign = da.signum();
            } else if da.signum() != sign {
                return None;
            }
            sweep += da;
        }
    }
    if sweep.abs() > max_sweep + 1e-9 {
        return None;
    }
    Some((c, sign < 0.0))
}

fn fixed(v: f64, dec: usize) -> f64 {
    let f = 10f64.powi(dec as i32);
    (v * f).round() / f
}

/// The largest sweep of one arc for a post's `caps.max_arc_sweep` (degrees): half a circle at most, which is also what the fitter
/// can check (it finds the circle through the first, middle and last point).
pub fn max_sweep(degrees: f64) -> f64 {
    if degrees >= 180.0 || !degrees.is_finite() {
        std::f64::consts::PI
    } else {
        degrees.max(1.0).to_radians()
    }
}

/// The arcs in `items`. `dec` is the number of decimals of the output (the centre offsets are rounded to it), `k` the length of one
/// output unit in mm (1 for mm, 25.4 for inches; the limits above are in mm, so in output units they are divided by `k`),
/// `max_sweep` the largest sweep of one arc in radians ([`max_sweep`]). The position is unknown until the items have given both X and
/// Y; a run is only looked at from a known position. The arcs come in order and do not overlap.
pub fn fit_items(items: &[Item], dec: usize, k: f64, max_sweep: f64) -> Vec<Fitted> {
    fit_items_from(items, None, dec, k, max_sweep)
}

/// [`fit_items`] from a known position: `start` is where the tool is before the first item (`None`: unknown until the items have given
/// X and Y). The post engine passes the program's own position at the start of a range, so a run of cuts right at the start of a
/// trochoidal range is fitted from where the tool really is.
pub fn fit_items_from(
    items: &[Item],
    start: Option<[f64; 2]>,
    dec: usize,
    k: f64,
    max_sweep: f64,
) -> Vec<Fitted> {
    fit_items_until(items, start, dec, k, max_sweep, &|| false).unwrap_or_default()
}

/// Steps of the fitter (an item passed over, or a point an arc is tried from) between two looks at the caller's `stop`.
const STOP_EVERY: usize = 1024;

/// [`fit_items_from`] that gives up when `stop` says so (the generator's cancellation, asked every [`STOP_EVERY`] steps, also
/// inside one long run of cuts): `None` then.
pub fn fit_items_until(
    items: &[Item],
    start: Option<[f64; 2]>,
    dec: usize,
    k: f64,
    max_sweep: f64,
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Fitted>> {
    let mut out = Vec::new();
    let mut pos: Option<[f64; 2]> = start;
    let mut run: Vec<[f64; 2]> = Vec::new();
    let mut i = 0;
    let mut steps = 0usize;
    let look = |steps: &mut usize| {
        *steps += 1;
        steps.is_multiple_of(STOP_EVERY) && stop()
    };
    while i < items.len() {
        if look(&mut steps) {
            return None;
        }
        // collect a run of plain cutting moves starting here
        run.clear();
        let mut run_from: Option<[f64; 2]> = None;
        if let Some(start) = pos {
            let mut cur = start;
            let mut j = i;
            while j < items.len() {
                match items[j] {
                    // a feed change in the middle of a run starts a new run
                    Item::Cut { x, y, f } if !(j > i && f) => {
                        if run.is_empty() {
                            run_from = Some(start);
                        }
                        let pt = [x.unwrap_or(cur[0]), y.unwrap_or(cur[1])];
                        run.push(pt);
                        cur = pt;
                        j += 1;
                    }
                    _ => break,
                }
            }
        }
        // `run_from` is `Some` exactly when the run is non-empty, so a run long enough to fit an arc always has its start
        let Some(start) = run_from.filter(|_| run.len() >= 3) else {
            let (x, y) = items[i].xy();
            let mut p = pos.unwrap_or([f64::NAN, f64::NAN]);
            if x.is_some() || y.is_some() {
                if let Some(x) = x {
                    p[0] = x;
                }
                if let Some(y) = y {
                    p[1] = y;
                }
                if p[0].is_finite() && p[1].is_finite() {
                    pos = Some(p);
                }
            }
            i += 1;
            continue;
        };
        let mut pts: Vec<[f64; 2]> = Vec::with_capacity(run.len() + 1);
        pts.push(start);
        pts.extend_from_slice(&run);
        // greedy: the longest arc from point `a`
        let mut a = 0;
        while a + 1 < pts.len() {
            if look(&mut steps) {
                return None;
            }
            let mut best: Option<(usize, [f64; 2], bool)> = None;
            let mut b = a + 3;
            while b < pts.len() {
                match fit(&pts[a..=b], k, max_sweep) {
                    Some((c, cw)) => {
                        best = Some((b, c, cw));
                        b += 1;
                    }
                    None => break,
                }
            }
            let mut written = false;
            if let Some((b, c, cw)) = best {
                let (s, e) = (pts[a], pts[b]);
                let (ci, cj) = (fixed(c[0] - s[0], dec), fixed(c[1] - s[1], dec));
                let r0 = (ci * ci + cj * cj).sqrt();
                let r1 = ((e[0] - (s[0] + ci)).powi(2) + (e[1] - (s[1] + cj)).powi(2)).sqrt();
                if (r0 - r1).abs() <= MAX_RADIUS_GAP / k {
                    // the run's item j goes from pts[j] to pts[j + 1], so the arc from pts[a] to pts[b] replaces items a..b
                    out.push(Fitted {
                        first: i + a,
                        last: i + b - 1,
                        end: e,
                        ij: [ci, cj],
                        cw,
                    });
                    a = b;
                    written = true;
                }
            }
            if !written {
                a += 1;
            }
        }
        i += run.len();
        pos = pts.last().copied();
    }
    Some(out)
}

/// G-code text read into [`Item`]s and fitted, for the tests: a second way to the arcs of [`fit_items`], from the text instead of the
/// program's events (the post engine's tests compare the two on programs where they must agree).
#[cfg(test)]
pub(crate) mod text {
    use super::*;

    pub fn words(line: &str) -> Vec<(char, &str)> {
        line.split_whitespace()
            .filter_map(|w| {
                let mut c = w.chars();
                c.next().map(|k| (k, c.as_str()))
            })
            .collect()
    }

    /// The X and Y words of a line that is not a cut: every whitespace-separated word that starts with X or Y and parses as a number,
    /// whatever the line is (a stop message "M0 ; move X10 away" gives X10), except a line that starts with `(`.
    pub fn xy(line: &str) -> (Option<f64>, Option<f64>) {
        if line.starts_with('(') {
            return (None, None);
        }
        let mut x = None;
        let mut y = None;
        for (k, v) in words(line) {
            match k {
                'X' => x = v.parse().ok(),
                'Y' => y = v.parse().ok(),
                _ => {}
            }
        }
        (x, y)
    }

    /// A `G1` line that changes only X and/or Y (an F word is allowed): the axes it gives, and its F text.
    fn plain_cut(line: &str) -> Option<(Option<f64>, Option<f64>, Option<&str>)> {
        let mut it = line.split_whitespace();
        if it.next()? != "G1" {
            return None;
        }
        let (mut x, mut y, mut f) = (None, None, None);
        for w in it {
            let (k, v) = w.split_at(1);
            match k {
                "X" => x = Some(v.parse().ok()?),
                "Y" => y = Some(v.parse().ok()?),
                "F" => f = Some(v),
                _ => return None,
            }
        }
        if x.is_some() || y.is_some() {
            Some((x, y, f))
        } else {
            None
        }
    }

    pub fn txt(v: f64) -> String {
        let v = if v == 0.0 { 0.0 } else { v };
        format!("{}", v)
    }

    /// Rewrite `lines` with arcs. `dec` is the number of decimals of the output, `k` the length of one output unit in mm (1 for mm, 25.4 for
    /// inches); the limits above are in mm, so in output units they are divided by `k`. Returns the new lines and how many arcs were written.
    /// The lines are read into [`Item`]s and fitted by [`fit_items`]; an arc is written `G2`/`G3` with X, Y, I and J, and the F word of the
    /// first line it replaces.
    pub fn fit_arcs(lines: &[String], dec: usize, k: f64) -> (Vec<String>, usize) {
        let mut items: Vec<Item> = Vec::with_capacity(lines.len());
        let mut feeds: Vec<Option<&str>> = Vec::with_capacity(lines.len());
        for l in lines {
            match plain_cut(l) {
                Some((x, y, f)) => {
                    items.push(Item::Cut {
                        x,
                        y,
                        f: f.is_some(),
                    });
                    feeds.push(f);
                }
                None => {
                    let (x, y) = xy(l);
                    items.push(Item::Other { x, y });
                    feeds.push(None);
                }
            }
        }
        let arcs = fit_items(&items, dec, k, std::f64::consts::PI);
        let mut out: Vec<String> = Vec::with_capacity(lines.len());
        let mut i = 0;
        for a in &arcs {
            while i < a.first {
                out.push(lines[i].clone());
                i += 1;
            }
            let mut l = format!(
                "{} X{} Y{} I{} J{}",
                if a.cw { "G2" } else { "G3" },
                txt(a.end[0]),
                txt(a.end[1]),
                txt(a.ij[0]),
                txt(a.ij[1])
            );
            if let Some(f) = feeds[a.first] {
                l += &format!(" F{f}");
            }
            out.push(l);
            i = a.last + 1;
        }
        while i < lines.len() {
            out.push(lines[i].clone());
            i += 1;
        }
        (out, arcs.len())
    }
}

#[cfg(test)]
mod tests {
    use super::text::*;
    use super::*;

    /// Fitting asked to stop gives up at its next look, also inside one long run of cuts; never asked, it fits what
    /// `fit_items_from` does.
    #[test]
    fn fitting_gives_up_when_asked() {
        // one run of 100 000 cuts round and round a circle of radius 10 (48 to a turn): thousands of arcs
        let items: Vec<Item> = (1..=100_000)
            .map(|i| {
                let a = i as f64 / 48.0 * std::f64::consts::TAU;
                Item::Cut {
                    x: Some(fixed(10.0 * a.cos(), 3)),
                    y: Some(fixed(10.0 * a.sin(), 3)),
                    f: i == 1,
                }
            })
            .collect();
        let start = Some([10.0, 0.0]);
        let whole = fit_items_from(&items, start, 3, 1.0, max_sweep(180.0));
        assert!(whole.len() > 100);
        let looks = std::cell::Cell::new(0);
        let never = fit_items_until(&items, start, 3, 1.0, max_sweep(180.0), &|| {
            looks.set(looks.get() + 1);
            false
        })
        .unwrap();
        assert_eq!(never.len(), whole.len());
        assert!(never
            .iter()
            .zip(&whole)
            .all(|(a, b)| (a.first, a.last, a.cw) == (b.first, b.last, b.cw)));
        assert!(looks.get() > 2, "{} looks", looks.get());
        assert!(fit_items_until(&items, start, 3, 1.0, max_sweep(180.0), &|| true).is_none());
    }

    fn circle_lines(cx: f64, cy: f64, r: f64, n: usize) -> Vec<String> {
        let mut v = vec![
            format!("G0 X{} Y{}", txt(fixed(cx + r, 3)), txt(fixed(cy, 3))),
            "G1 Z-1 F200".to_string(),
        ];
        for i in 1..=n {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            v.push(format!(
                "G1 X{} Y{}{}",
                txt(fixed(cx + r * a.cos(), 3)),
                txt(fixed(cy + r * a.sin(), 3)),
                if i == 1 { " F800" } else { "" }
            ));
        }
        v.push("G0 Z5".into());
        v
    }

    /// A feed change splits a run and both halves are fitted.
    ///
    /// `pos` used to be read back through `*pts.last().expect("pts always includes start")` and is `pts.last().copied()`
    /// now. That change cannot be distinguished by a test, and deliberately so: the `expect` was unreachable (the run is
    /// only collected inside `if let Some(start) = pos`, and `pts` is built from that start plus a non-empty run), so
    /// replacing it alters no behaviour. What a test *can* pin is the surrounding behaviour the rewrite had to keep —
    /// two runs across a feed change, an arc in each — which is what this does.
    #[test]
    fn a_feed_change_splits_the_run_and_both_halves_are_fitted() {
        let n = 120;
        let (r, cx, cy) = (12.0, 50.0, 40.0);
        let pt = |i: usize| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        };
        let split = n / 2;
        let mut items = vec![Item::Other {
            x: Some(pt(0)[0]),
            y: Some(pt(0)[1]),
        }];
        for i in 1..=n {
            let p = pt(i);
            items.push(Item::Cut {
                x: Some(p[0]),
                y: Some(p[1]),
                f: i == split,
            });
        }
        let arcs = fit_items_from(&items, Some(pt(0)), 3, 1.0, std::f64::consts::PI);
        let firsts: Vec<usize> = arcs.iter().map(|a| a.first).collect();
        assert!(
            arcs.iter().any(|a| a.first < split),
            "the run before the feed change is fitted: {firsts:?}"
        );
        assert!(
            arcs.iter().any(|a| a.first >= split),
            "and so is the run after it: {firsts:?}"
        );
    }

    /// The run of cuts a fit needs used to take its start from `pos` with an `expect("arc run only starts after a
    /// finite position")`. The invariant was real (a run is only collected inside `if let Some(start) = pos`), so this
    /// is not a fixed bug: it is the same guarantee moved into the control flow, so the panic cannot be reintroduced by
    /// a later edit that moves the collection. What *is* worth pinning is that the rewrite kept the loop's behaviour:
    /// items before the position is known are stepped over one at a time, and a run after them is still fitted.
    #[test]
    fn items_before_a_known_position_are_stepped_over_and_the_next_run_is_fitted() {
        // a circle whose first two items give no position at all, so `pos` stays `None` through them
        let mut lines = vec!["; header".to_string(), "M3 S100".to_string()];
        lines.extend(circle_lines(50.0, 40.0, 12.0, 120));
        let (out, n) = fit_arcs(&lines, 3, 1.0);
        // the two position-less lines are passed through untouched
        assert_eq!(out[0], "; header");
        assert_eq!(out[1], "M3 S100");
        // and the circle after them is still fitted, which is what a broken `i`/`continue` would lose
        assert!((2..=6).contains(&n), "{n} arcs after the skipped items");
        assert!(
            out.iter().any(|l| l.starts_with("G3 ")),
            "counter-clockwise"
        );
    }

    #[test]
    fn a_drawn_circle_becomes_arcs() {
        let l = circle_lines(50.0, 40.0, 12.0, 120);
        let (o, n) = fit_arcs(&l, 3, 1.0);
        assert!((2..=6).contains(&n), "{n} arcs");
        assert!(o.len() < 20, "{} lines", o.len());
        assert!(o.iter().any(|l| l.starts_with("G3 ")), "counter-clockwise");
        assert!(
            o.first().unwrap().starts_with("G0 ")
                && o.last().unwrap() == "G0 Z5"
                && o[1] == "G1 Z-1 F200"
        );
        // the first arc keeps the feed that was on the first line of the run
        assert!(o
            .iter()
            .find(|l| l.starts_with("G3 "))
            .unwrap()
            .contains("F800"));
        // every arc is consistent: start and end sit on the same circle
        let mut p = [62.0, 40.0];
        for l in &o {
            if l.starts_with("G3 ") || l.starts_with("G2 ") {
                let w = words(l);
                let g = |c: char| {
                    w.iter()
                        .find(|x| x.0 == c)
                        .unwrap()
                        .1
                        .parse::<f64>()
                        .unwrap()
                };
                let (c, e) = ([p[0] + g('I'), p[1] + g('J')], [g('X'), g('Y')]);
                let (r0, r1) = (
                    (p[0] - c[0]).hypot(p[1] - c[1]),
                    (e[0] - c[0]).hypot(e[1] - c[1]),
                );
                assert!((r0 - 12.0).abs() < 0.01 && (r1 - r0).abs() < 0.004);
                p = e;
            }
        }
        assert!(
            (p[0] - 62.0).abs() < 1e-3 && (p[1] - 40.0).abs() < 1e-3,
            "ends where it started"
        );
    }

    #[test]
    fn clockwise_is_g2() {
        let mut l = circle_lines(0.0, 0.0, 10.0, 100);
        let first = l[0].clone();
        let mut pts: Vec<String> = l.drain(2..l.len() - 1).collect();
        pts.reverse();
        // walk the circle the other way: start at the same point
        let mut rev = vec![first, "G1 Z-1 F200".to_string()];
        rev.extend(pts.into_iter().skip(1));
        rev.push("G1 X10 Y0".into());
        let (o, _) = fit_arcs(&rev, 3, 1.0);
        assert!(o.iter().any(|l| l.starts_with("G2 ")) && !o.iter().any(|l| l.starts_with("G3 ")));
    }

    #[test]
    fn a_small_polygon_and_an_edge_between_gentle_bends_stay_straight() {
        // a hexagon whose sides lie 0.08 mm inside its circle, down to one too small to see
        for (sides, r) in [
            (6, 0.58),
            (6, 0.08),
            (8, 1.5),
            (10, 0.2),
            (12, 3.0),
            (24, 5.0),
        ] {
            let (_, n) = fit_arcs(&circle_lines(0.0, 0.0, r, sides), 4, 1.0);
            assert_eq!(n, 0, "{sides} sides, radius {r}");
        }
        // points on one large circle, one of the pieces 13 mm long: it would get a bow of 0.1 mm
        let r = 200.0;
        let at = |s: f64| (r * (s / r).sin(), r * (1.0 - (s / r).cos()));
        let mut l = vec!["G0 X0 Y0".to_string(), "G1 Z-1 F200".into()];
        for s in [1.0, 2.0, 3.0, 4.0, 17.0, 18.0, 19.0, 20.0, 21.0] {
            let (x, y) = at(s);
            l.push(format!("G1 X{} Y{}", txt(fixed(x, 3)), txt(fixed(y, 3))));
        }
        let (o, _) = fit_arcs(&l, 3, 1.0);
        let (x, y) = at(17.0);
        let long = format!("G1 X{} Y{}", txt(fixed(x, 3)), txt(fixed(y, 3)));
        assert!(o.contains(&long), "{o:?}");
    }

    #[test]
    fn polygons_and_lines_stay_straight() {
        for sides in [6usize, 8, 12] {
            let (o, n) = fit_arcs(&circle_lines(0.0, 0.0, 10.0, sides), 3, 1.0);
            assert_eq!(n, 0, "{sides}-gon");
            assert_eq!(o.len(), sides + 3);
        }
        let l: Vec<String> = [
            "G0 X0 Y0",
            "G1 X1 Y0 F500",
            "G1 X2 Y0",
            "G1 X3 Y0",
            "G1 X4 Y0",
            "G1 X5 Y0",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (o, n) = fit_arcs(&l, 3, 1.0);
        assert_eq!((n, o.len()), (0, 6));
    }

    #[test]
    fn plunges_and_comments_pass_through() {
        let l: Vec<String> = [
            "(Operation 1: X5 Y5)",
            "G21 G90 G17",
            "M3 S12000",
            "G0 X10 Y10",
            "G1 Z-1 F200",
            "G1 X20 Y10 Z-1.1",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (o, n) = fit_arcs(&l, 3, 1.0);
        assert_eq!((n, &o), (0, &l));
    }
}

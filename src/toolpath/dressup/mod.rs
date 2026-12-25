//! Cut and path dressups: fixed slots (lead, entry, body, path) and one precedence table.
//!
//! Dressups read a cut's [`Role`] and their own [`DressupSettings`]; they never read operation kinds,
//! `crate::post`, `crate::program::Event`, or `emit::Em`.
use super::oppath::{MoveKind, PathBuilder};

pub(in crate::toolpath) mod corner_relief;
pub(in crate::toolpath) mod corner_slow;
pub(in crate::toolpath) mod entry;
pub(in crate::toolpath) mod lead;
pub(in crate::toolpath) mod tabs;

use corner_relief::emit_relief;
pub(in crate::toolpath) use corner_relief::{CornerRelief, Way};

/// What kind of cut a path represents — the only role information dressups inspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::toolpath) enum Role {
    /// A profile around (`inside: false`) or inside (`inside: true`) shapes.
    Profile { inside: bool },
    /// An on-line cut (open or closed).
    Line,
    /// A pocket clearing ring; `loops` = cut as trochoidal loops, `skin` = plain wall pass after loops.
    PocketRing {
        gen: usize,
        entry: bool,
        skin: bool,
        loops: bool,
    },
    /// The wall-finishing pass of a pocket (follows walls; no lead, helix, or ring linking).
    Finish,
    /// V-carve and inlay rings, relief lines, drawing strokes: no dressup applies.
    #[allow(dead_code)]
    Other,
}

/// The loops of trochoidal clearing (lengths mm).
#[derive(Debug, Clone, Copy)]
pub(in crate::toolpath) struct Loops {
    /// The radius of a loop.
    pub(in crate::toolpath) r: f64,
    /// How far each loop moves on along the path.
    pub(in crate::toolpath) adv: f64,
    /// Counter-clockwise: the material lies ahead, outside the loop, so this is the way that climbs.
    pub(in crate::toolpath) ccw: bool,
}

impl Loops {
    /// +1 for counter-clockwise loops, -1 for clockwise ones.
    pub(in crate::toolpath) fn sign(&self) -> f64 {
        if self.ccw {
            1.0
        } else {
            -1.0
        }
    }
}

/// Settings consumed by the cut dressup slots (all lengths mm, feeds mm/min, angles deg).
#[derive(Debug, Clone, Copy)]
pub(in crate::toolpath) struct DressupSettings {
    pub(in crate::toolpath) dia: f64,
    pub(in crate::toolpath) so: f64,
    pub(in crate::toolpath) plunge: f64,
    pub(in crate::toolpath) feed: f64,
    pub(in crate::toolpath) ramp: bool,
    /// Helical entry: circle diameter (% of tool) and steepest angle (degrees).
    pub(in crate::toolpath) helix: Option<(f64, f64)>,
    pub(in crate::toolpath) z0: f64,
    pub(in crate::toolpath) sz: f64,
    pub(in crate::toolpath) tabs_on: bool,
    pub(in crate::toolpath) ztab: f64,
    pub(in crate::toolpath) tab_w: f64,
    pub(in crate::toolpath) tab_n: f64,
    /// Lead-in / lead-out arc radius in mm (0 = none).
    pub(in crate::toolpath) lead: f64,
    /// Trochoidal clearing: how the loops go.
    pub(in crate::toolpath) troch: Option<Loops>,
    /// Corner relief style (dogbone or T-bone) on wall cuts; `None` = round.
    pub(in crate::toolpath) corners: Option<CornerRelief>,
}

/// Per-cut slot eligibility (rows 1–3 of the precedence table), independent of depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::toolpath) struct CutSlots {
    /// Row 1: attempt tangent lead-in/out arcs, with `waste_inside`.
    pub(in crate::toolpath) try_lead: Option<bool>,
    /// Row 2 (when lead was not placed): attempt helical entry, with `waste_inside`.
    pub(in crate::toolpath) try_helix: Option<bool>,
    /// Row 3 (when neither lead nor helix was placed): attempt linking at depth from the previous ring.
    pub(in crate::toolpath) try_link: bool,
}

/// Per-depth entry decision (rows 4–7 of the precedence table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::toolpath) enum DepthEntry {
    /// Row 4: plunge straight and ramp over each holding tab (inside lead arcs if present).
    Tabs,
    /// Row 5: spiral down from the previous depth, one flat turn, then the cut body.
    Helix,
    /// Row 6: ramp down around the path from the previous depth; `level_lap` adds a flat pass after.
    Ramp { level_lap: bool },
    /// Row 7: plunge (or stay down if linked) and cut flat (open paths alternate direction).
    Plunge,
}

/// Rows 1–3 of the precedence table: which per-cut slots may be attempted for this cut.
pub(in crate::toolpath) fn choose_cut(
    role: Role,
    closed: bool,
    n_pts: usize,
    n_depths: usize,
    link_ok: bool,
    s: &DressupSettings,
) -> CutSlots {
    // 1. Lead: closed Profile with a positive lead radius.
    let try_lead = match role {
        Role::Profile { inside } if closed && s.lead > 0.0 => Some(inside),
        _ => None,
    };
    // 2. Helix: helix on, closed, > 3 points, Profile or pocket's first ring. A ring of loops has its own spiral, round the first loop.
    // Caller only uses this when lead did not fit (or try_lead was None).
    let try_helix = if s.helix.is_some() && closed && n_pts > 3 {
        match role {
            Role::Profile { inside } => Some(inside),
            Role::PocketRing { loops: true, .. } => None,
            Role::PocketRing { gen, entry, .. } if gen == 0 || entry => Some(true),
            _ => None,
        }
    } else {
        None
    };
    // 3. Link at depth: inner pocket ring (gen > 0, not entry), tabs off, single depth, > 3 points, ramp off or stepover <= 45 %.
    // Caller only uses this when neither lead nor helix was placed.
    let try_link = link_ok
        && matches!(role, Role::PocketRing { gen, entry, .. } if gen > 0 && !entry)
        && !s.tabs_on
        && n_depths == 1
        && n_pts > 3
        && (!s.ramp || s.so <= 45.0);
    CutSlots {
        try_lead,
        try_helix,
        try_link,
    }
}

/// Whether this depth pass is below the tab top and eligible for holding tabs.
pub(in crate::toolpath) fn tabs_due(role: Role, closed: bool, z: f64, s: &DressupSettings) -> bool {
    s.tabs_on && closed && matches!(role, Role::Profile { .. } | Role::Line) && z < s.ztab - 1e-9
}

/// Whether a pocket's inner rings plunge into their parent's slot instead of ramping (stepover <= 45 %).
pub(in crate::toolpath) fn inner_plunge(role: Role, s: &DressupSettings) -> bool {
    matches!(role, Role::PocketRing { .. }) && s.ramp && s.so <= 45.0
}

/// Whether the helical entry of a ring of loops is the spiral round its first loop.
pub(in crate::toolpath) fn spirals(role: Role, s: &DressupSettings) -> bool {
    matches!(role, Role::PocketRing { loops: true, .. }) && s.helix.is_some()
}

/// Rows 4–7 of the precedence table: which entry runs on one depth pass.
#[allow(clippy::too_many_arguments)]
pub(in crate::toolpath) fn choose_depth(
    role: Role,
    closed: bool,
    n_pts: usize,
    has_lead: bool,
    has_helix: bool,
    has_tabs: bool,
    is_last_op_depth: bool,
    is_last_cut_depth: bool,
    s: &DressupSettings,
) -> DepthEntry {
    // 4. Tabs win over helix and ramp on depths below the tab top.
    if has_tabs {
        return DepthEntry::Tabs;
    }
    // 5. Helix when chosen for the cut.
    if has_helix {
        return DepthEntry::Helix;
    }
    // 6. Ramp when on, no lead, closed, > 2 points, and not a plunging inner pocket ring.
    let ip = inner_plunge(role, s);
    let can_ramp = (s.ramp || spirals(role, s))
        && !has_lead
        && closed
        && n_pts > 2
        && match role {
            Role::PocketRing { gen, entry, .. } => !ip || gen == 0 || entry,
            Role::Profile { .. } | Role::Line | Role::Finish => true,
            Role::Other => false,
        };
    if can_ramp {
        let level_lap = if matches!(role, Role::PocketRing { .. }) {
            ip || is_last_op_depth
        } else {
            is_last_cut_depth
        };
        return DepthEntry::Ramp { level_lap };
    }
    // 7. Plunge: fallback for everything else.
    DepthEntry::Plunge
}

/// Body cut: emits a flat cutting run along `pts` at depth `z` (with optional corner-relief out-and-back
/// moves labelled `MoveKind::Relief`), or trochoidal loops when `role` asks for them.
/// Corner slowdown is applied afterwards as an `OpPath -> OpPath` path dressup (`corner_slow::apply`).
pub(in crate::toolpath) fn emit_body(
    b: &mut PathBuilder,
    s: &DressupSettings,
    role: Role,
    pts: &[[f64; 2]],
    z: f64,
    reliefs: &[Vec<Way>],
) {
    let loops = matches!(role, Role::PocketRing { loops: true, .. });
    if let (true, Some(l)) = (loops, s.troch) {
        let t = trochoid(pts, l);
        // the emitter computes the trochoidal arc-fitting ranges from contiguous MoveKind::Loop runs
        for q in &t {
            b.feed(
                Some(q[0]),
                Some(q[1]),
                Some(s.z0 + z),
                s.feed,
                MoveKind::Loop,
            );
        }
        return;
    }
    let Some(&first) = pts.first() else { return };
    b.feed(
        Some(first[0]),
        Some(first[1]),
        Some(s.z0 + z),
        s.feed,
        MoveKind::Cut,
    );
    for (i, q) in pts.iter().enumerate().skip(1) {
        b.feed(
            Some(q[0]),
            Some(q[1]),
            Some(s.z0 + z),
            s.feed,
            MoveKind::Cut,
        );
        for &way in reliefs.get(i).into_iter().flatten() {
            emit_relief(b, s, *q, way, s.z0 + z);
        }
    }
}

/// A closed path (last point = first) walked as a string of circles: the tool goes once round a circle of radius `r` centred on the path, steps
/// on along the path by `adv`, and goes round again, so it stays within `r` of the path and meets only a thin sliver of material at a time.
/// Each circle begins on the side away from the wall (`plan::Job::rev` sees to that): on the wall's side the straight step to the
/// next one would cut across a corner that juts into the pocket.
/// The circles are written with plenty of points, so that the arc fitting turns each into G2/G3 arcs.
fn trochoid(pts: &[[f64; 2]], loops: Loops) -> Vec<[f64; 2]> {
    let (rl, adv, side) = (loops.r, loops.adv, loops.sign());
    let mut cum = vec![0.0];
    for w in pts.windows(2) {
        cum.push(cum.last().unwrap() + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = *cum.last().unwrap();
    if pts.len() < 3 || total < 1e-6 || adv < 1e-6 {
        return pts.to_vec();
    }
    // the point at an arc length along the path, and the direction of travel there
    let at = |s: f64| -> ([f64; 2], [f64; 2]) {
        let s = s.rem_euclid(total);
        let i = cum
            .partition_point(|&c| c <= s)
            .saturating_sub(1)
            .min(pts.len() - 2);
        let (a, b) = (pts[i], pts[i + 1]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
        let t = (s - cum[i]) / l;
        (
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l],
        )
    };
    let n = (total / adv).ceil().max(1.0) as usize;
    let a = total / n as f64;
    // chords within 0.025 mm of the circle, which the arc fitting takes (`crate::arcs`)
    let m = (std::f64::consts::PI / (1.0 - 0.025 / rl.max(0.025)).acos()).ceil() as usize;
    let m = m.max(24);
    let mut out = vec![pts[0]];
    for k in 0..n {
        let (c, t) = at(k as f64 * a);
        // start on the right of the path and go round counter-clockwise, or on its left and clockwise: forward first either way
        let e1 = [side * t[1], -side * t[0]];
        for j in 0..=m {
            let th = std::f64::consts::TAU * j as f64 / m as f64;
            out.push([
                c[0] + rl * (th.cos() * e1[0] + th.sin() * t[0]),
                c[1] + rl * (th.cos() * e1[1] + th.sin() * t[1]),
            ]);
        }
    }
    // back to where the first circle began, so that the ring ends where it started
    let (c, t) = at(0.0);
    out.push([c[0] + side * rl * t[1], c[1] - side * rl * t[0]]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_settings() -> DressupSettings {
        DressupSettings {
            dia: 6.0,
            so: 40.0,
            plunge: 300.0,
            feed: 1000.0,
            ramp: false,
            helix: None,
            z0: 0.0,
            sz: 5.0,
            tabs_on: false,
            ztab: -4.0,
            tab_w: 5.0,
            tab_n: 4.0,
            lead: 0.0,
            troch: None,
            corners: None,
        }
    }

    #[test]
    fn precedence_table_covers_every_role_and_option_combination() {
        let roles = [
            Role::Profile { inside: false },
            Role::Profile { inside: true },
            Role::Line,
            Role::PocketRing {
                gen: 0,
                entry: false,
                skin: false,
                loops: false,
            },
            Role::PocketRing {
                gen: 1,
                entry: false,
                skin: false,
                loops: false,
            },
            Role::PocketRing {
                gen: 1,
                entry: true,
                skin: false,
                loops: true,
            },
            Role::PocketRing {
                gen: 0,
                entry: false,
                skin: true,
                loops: false,
            },
            Role::Finish,
            Role::Other,
        ];
        for role in roles {
            for &lead_on in &[false, true] {
                for &helix_on in &[false, true] {
                    for &ramp_on in &[false, true] {
                        for &tabs_on in &[false, true] {
                            for &so in &[45.0, 50.0] {
                                let mut s = base_settings();
                                s.lead = if lead_on { 2.0 } else { 0.0 };
                                s.helix = helix_on.then_some((100.0, 3.0));
                                s.ramp = ramp_on;
                                s.tabs_on = tabs_on;
                                s.so = so;

                                let cut = choose_cut(role, true, 5, 1, true, &s);
                                // Row 1: lead only on closed Profile
                                let expect_lead = match role {
                                    Role::Profile { inside } if lead_on => Some(inside),
                                    _ => None,
                                };
                                assert_eq!(
                                    cut.try_lead, expect_lead,
                                    "lead mismatch for {role:?} lead={lead_on}"
                                );

                                // Row 2: helix on closed Profile or gen==0 / entry PocketRing, not on one of loops
                                let loops = matches!(role, Role::PocketRing { loops: true, .. });
                                let expect_helix = if helix_on {
                                    match role {
                                        Role::Profile { inside } => Some(inside),
                                        Role::PocketRing { gen, entry, .. }
                                            if !loops && (gen == 0 || entry) =>
                                        {
                                            Some(true)
                                        }
                                        _ => None,
                                    }
                                } else {
                                    None
                                };
                                assert_eq!(
                                    cut.try_helix, expect_helix,
                                    "helix mismatch for {role:?} helix={helix_on}"
                                );

                                // Row 3: link only on inner non-entry PocketRing when tabs off and (!ramp || so <= 45)
                                let expect_link = matches!(role, Role::PocketRing { gen, entry, .. } if gen > 0 && !entry)
                                    && !tabs_on
                                    && (!ramp_on || so <= 45.0);
                                assert_eq!(cut.try_link, expect_link, "link mismatch for {role:?} ramp={ramp_on} so={so} tabs={tabs_on}");

                                // Simulate whether lead/helix actually fitted (lead suppresses helix)
                                let has_lead = cut.try_lead.is_some();
                                let has_helix = !has_lead && cut.try_helix.is_some();

                                // Depth above tab top (-2.0) vs below tab top (-6.0)
                                for &(z, last_op, last_cut) in &[
                                    (-2.0, false, false),
                                    (-6.0, true, true),
                                    (-2.0, false, true),
                                ] {
                                    let has_tabs = tabs_due(role, true, z, &s);
                                    let entry = choose_depth(
                                        role, true, 5, has_lead, has_helix, has_tabs, last_op,
                                        last_cut, &s,
                                    );

                                    // Row 4: tabs always beat helix and ramp on depths below ztab
                                    if has_tabs {
                                        assert_eq!(entry, DepthEntry::Tabs);
                                        continue;
                                    }
                                    // Row 5: helix beats ramp when no lead and no tabs
                                    if has_helix {
                                        assert_eq!(entry, DepthEntry::Helix);
                                        continue;
                                    }
                                    // Row 6: ramp when on, no lead, not Other, and not inner_plunge pocket ring
                                    let is_pocket = matches!(role, Role::PocketRing { .. });
                                    let ip = is_pocket && ramp_on && so <= 45.0;
                                    let expect_ramp = (ramp_on || loops && helix_on)
                                        && !has_lead
                                        && !matches!(role, Role::Other)
                                        && match role {
                                            Role::PocketRing { gen, entry, .. } => {
                                                !ip || gen == 0 || entry
                                            }
                                            _ => true,
                                        };
                                    if expect_ramp {
                                        let level_lap =
                                            if is_pocket { ip || last_op } else { last_cut };
                                        assert_eq!(entry, DepthEntry::Ramp { level_lap });
                                    } else {
                                        assert_eq!(entry, DepthEntry::Plunge);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // Open paths never get lead, helix, link, tabs or ramp
        let mut all_on = base_settings();
        all_on.lead = 2.0;
        all_on.helix = Some((100.0, 3.0));
        all_on.ramp = true;
        all_on.tabs_on = true;
        let open = choose_cut(Role::Line, false, 4, 3, true, &all_on);
        assert_eq!(
            open,
            CutSlots {
                try_lead: None,
                try_helix: None,
                try_link: false
            }
        );
        assert!(!tabs_due(Role::Line, false, -6.0, &all_on));
        assert_eq!(
            choose_depth(
                Role::Line,
                false,
                4,
                false,
                false,
                false,
                true,
                true,
                &all_on
            ),
            DepthEntry::Plunge
        );
    }
}

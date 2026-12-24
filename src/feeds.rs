//! Feeds and speeds by material: from what is being cut, the tool and how stiff the machine is, suggest spindle speed,
//! feed, plunge, stepover and depth per pass. A starting point for a test cut, not a promise: the numbers are typical
//! hobby-router values (chip load per tooth by material and diameter), and a stiffer machine may go further.
use crate::i18n::{n_, tr, tr_f};
use crate::model::{CustomFeeds, Machine, OpParams, Tool};

/// What is being cut.
pub struct Material {
    pub id: &'static str,
    pub label: &'static str,
    /// The stock appearance that matches it (an id of the GUI's appearance list).
    pub look: &'static str,
    /// Chip-load factor against the generic range in `toollib::chip_load_range` (1 = soft wood).
    chip: f64,
    /// Usual spindle speed window, rpm.
    rpm: (f64, f64),
    /// Plunge rate as a fraction of the feed.
    plunge: f64,
    /// Stepover, percent of the diameter.
    so: f64,
    /// Depth per pass as a fraction of the diameter.
    pass: f64,
    /// Things worth knowing when cutting it.
    notes: &'static [&'static str],
}

pub const MATERIALS: [Material; 7] = [
    Material { id: "softwood", label: n_("Softwood (pine, spruce)"), look: "wood", chip: 1.0, rpm: (10000.0, 24000.0), plunge: 0.4, so: 45.0, pass: 0.5, notes: &[] },
    Material { id: "hardwood", label: n_("Hardwood (oak, beech, walnut)"), look: "darkwood", chip: 0.75, rpm: (10000.0, 20000.0), plunge: 0.3, so: 35.0, pass: 0.35, notes: &[n_("Hard wood burns when the feed is too slow: do not go below the suggested feed.")] },
    Material { id: "plywood", label: n_("Plywood"), look: "plywood", chip: 0.85, rpm: (12000.0, 24000.0), plunge: 0.35, so: 40.0, pass: 0.45, notes: &[n_("Glue layers dull a cutter quickly; a downcut or compression bit keeps the top edge clean.")] },
    Material { id: "mdf", label: n_("MDF / chipboard"), look: "mdf", chip: 1.0, rpm: (12000.0, 24000.0), plunge: 0.4, so: 45.0, pass: 0.5, notes: &[n_("MDF dust is fine and unhealthy: use dust extraction and a mask.")] },
    Material { id: "acrylic", label: n_("Acrylic / plastic"), look: "acrylic", chip: 0.6, rpm: (8000.0, 16000.0), plunge: 0.3, so: 35.0, pass: 0.35, notes: &[n_("Use a single-flute or O-flute cutter and keep it moving: a pause melts the plastic. Blow the chips away.")] },
    Material { id: "aluminium", label: n_("Aluminium"), look: "metal", chip: 0.3, rpm: (6000.0, 14000.0), plunge: 0.2, so: 25.0, pass: 0.15, notes: &[n_("Use a cutter made for aluminium (1 to 3 flutes, upcut) with lubricant or an air blast. Light cuts only; try it on scrap first.")] },
    Material { id: "foam", label: n_("Foam / wax"), look: "foam", chip: 1.4, rpm: (12000.0, 24000.0), plunge: 0.5, so: 50.0, pass: 1.0, notes: &[n_("Only sharp cutters; keep the chips clear or they clog the flutes.")] },
];

pub fn material(id: &str) -> Option<&'static Material> {
    MATERIALS.iter().find(|m| m.id == id)
}

/// How stiff the machine is: a stiffer one takes heavier chips and deeper cuts.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rigidity {
    #[default]
    Light,
    Medium,
    Heavy,
}

pub const RIGIDITY: [(&str, &str); 3] = [
    ("light", n_("Light (hobby router, desktop machine)")),
    ("medium", n_("Medium (strong frame, good spindle)")),
    ("heavy", n_("Heavy (industrial machine)")),
];

impl Rigidity {
    /// From a machine's setting; anything unknown is light.
    pub fn parse(s: &str) -> Rigidity {
        match s {
            "medium" => Rigidity::Medium,
            "heavy" => Rigidity::Heavy,
            _ => Rigidity::Light,
        }
    }
    fn factor(self) -> f64 {
        match self {
            Rigidity::Light => 1.0,
            Rigidity::Medium => 1.3,
            Rigidity::Heavy => 1.7,
        }
    }
}

/// The values to put into an operation, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
    /// Stepover, percent of the diameter.
    pub so: f64,
    /// Depth per pass in mm ([`pass_for`]).
    pub pass: f64,
    /// What to know about that depth; only for an operation that takes it ([`crate::opkind::OpKind::suggestion_sets_pass`]).
    pub pass_notes: Vec<String>,
    /// Chip load these values give, mm per tooth, and the usual range for the material.
    pub chip: f64,
    pub range: (f64, f64),
    pub notes: Vec<String>,
}

/// The usual chip-load range (mm per tooth) of the tool in this material on a machine this stiff.
pub fn chip_range(mat: &str, t: &Tool, rigid: Rigidity) -> Option<(f64, f64)> {
    let m = material(mat)?;
    let (lo, hi) = crate::toollib::chip_load_range(t);
    let f = m.chip * rigid.factor();
    Some((lo * f, hi * f))
}

fn round_to(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

/// Up to this diameter (1/2″, mm) the depth per pass grows with the cutter; a wider one goes shallower again ([`pass_for`]).
const WIDE: f64 = 12.7;
/// A cutter that reaches further than this many times its diameter bends noticeably, and takes less depth per pass.
const LONG: f64 = 6.0;

/// How far the thin part of the cutter hangs out, mm (0 = not known): its cutting length, or its whole stick-out when that is known and
/// the shank is no stiffer than the cutter.
fn reach(t: &Tool) -> f64 {
    if t.shank > t.dia {
        t.flute
    } else {
        t.flute.max(t.stick)
    }
}

/// The depth per pass (mm) in material `m`, and what to say about it. The share of the diameter that suits the material and the machine,
/// with rules of thumb that only ever make it shallower:
/// - a cutter wider than [`WIDE`] keeps the cross-section (depth x width) of a `WIDE` one, and stays within the tool's own
///   *Max pass*: a surfacing bit skims, it does not dig;
/// - a cutter longer than [`LONG`] diameters loses depth in proportion;
/// - a V-bit, an engraving bit or a tapered ball nose has no depth that follows from its width (a tapered carving bit is 6 mm wide at
///   the top and less than 1 mm at its tip), and neither has a profile bit (a round-over is as deep as its arc is high): its own *Max pass* is taken as the value for soft wood and lowered for a harder material.
fn pass_for(m: &Material, t: &Tool, rigid: Rigidity) -> (f64, Vec<String>) {
    let mut notes = Vec::new();
    let mut p;
    // the cutting length, and the tool's own Max pass where it is the limit (also after the rounding)
    let mut most = if t.flute > 0.0 { t.flute } else { f64::MAX };
    if matches!(t.shape.as_str(), "vbit" | "engrave" | "taper" | "arc") {
        // (0.5 is the share of soft wood)
        let own = if t.pd > 0.0 { t.pd } else { 1.0 };
        p = own * (m.pass / 0.5).min(1.0);
        most = most.min(own);
    } else {
        let share = (m.pass * rigid.factor()).min(1.0);
        p = share * t.dia;
        // small cutters are thin and break: they take less than their share
        if t.dia <= 4.0 {
            p *= 0.75;
        }
        if t.dia > WIDE {
            p = share * WIDE * WIDE / t.dia;
            if t.pd > 0.0 {
                most = most.min(t.pd);
            }
            notes.push(tr("A wide cutter takes shallow passes: the depth is held down, and is never more than the tool's own Max pass.").into());
        }
        let long = reach(t) / t.dia;
        if long > LONG {
            p *= LONG / long;
            notes.push(tr_f(
                "This cutter reaches {n} times its diameter and bends easily: the depth per pass is lowered for that.",
                &[("n", &format!("{long:.1}"))],
            ));
        }
    }
    let p = ((p.min(most) * 20.0).round() / 20.0).max(0.1).min(most);
    if t.name.to_lowercase().contains("compression")
        && matches!(m.id, "softwood" | "hardwood" | "plywood" | "mdf")
        && p < t.dia
    {
        notes.push(tr("A compression bit keeps the top edge clean only when the pass is deeper than its upcut tip, often about as deep as the cutter is wide. This pass is shallower: measure the tip, and go deeper only if the machine can take it.").into());
    }
    (p, notes)
}

/// Suggested feeds and speeds for cutting `mat` with `t` (None: no such material, or a tool that does not cut, such as a pen).
/// The machine's spindle and feed limits are respected and mentioned.
pub fn suggest(
    mat: &str,
    t: &Tool,
    rigid: Rigidity,
    machine: Option<&Machine>,
) -> Option<Suggestion> {
    let m = material(mat)?;
    if t.shape == "pen" || !(t.dia > 0.0) || t.flutes == 0 {
        return None;
    }
    let mut notes: Vec<String> = m.notes.iter().map(|s| crate::i18n::tr_dyn(s)).collect();
    // the spindle speed the tool is set for, kept when it suits the material; big cutters turn slower
    let (mut lo, mut hi) = m.rpm;
    if t.dia > 12.0 {
        hi *= 0.7;
    }
    if t.dia > 20.0 {
        hi *= 0.7;
    }
    lo = lo.min(hi);
    // a big cutter is never turned faster than it is set for: its edge runs fast already, and the maker's limit is not known here
    if t.dia > 12.0 && t.rpm > 0.0 {
        lo = lo.min(t.rpm);
    }
    let mut rpm = if t.rpm > 0.0 { t.rpm } else { hi }.clamp(lo, hi);
    if let Some(mc) = machine {
        let (a, b) = (mc.rpm_min.unwrap_or(0.0), mc.rpm_max.unwrap_or(f64::MAX));
        let held = rpm.clamp(a, b.max(a));
        if (held - rpm).abs() > 0.5 {
            notes.push(tr_f(
                "The machine's spindle limits hold the speed to {round} rpm.",
                &[("round", &held.round())],
            ));
        }
        rpm = held;
    }
    let (clo, chi) = chip_range(mat, t, rigid)?;
    // the middle of the range is the suggestion
    let chip = (clo + chi) / 2.0;
    let mut feed = rpm * t.flutes as f64 * chip;
    let mut plunge = feed * m.plunge;
    if let Some(mc) = machine {
        if let Some(fm) = mc.feed_max.filter(|v| *v > 0.0) {
            if feed > fm {
                notes.push(tr_f(
                    "The machine's top feed of {round} mm/min holds the feed down.",
                    &[("round", &fm.round())],
                ));
                feed = fm;
            }
        }
        if let Some(pm) = mc.plunge_max.filter(|v| *v > 0.0) {
            if plunge > pm {
                plunge = pm;
            }
        }
    }
    // a big cutter above its own speed: the machine cannot turn slower
    if t.dia > 12.0 && t.rpm > 0.0 && rpm > t.rpm + 0.5 {
        notes.push(tr_f("The machine cannot turn slower than {rpm} rpm, and this cutter is set for {own}: use it only if its maker allows that speed.", &[("rpm", &rpm.round()), ("own", &t.rpm.round())]));
    }
    // to the ten, but not past the machine's own limit
    let most = |v: Option<f64>| v.filter(|v| *v > 0.0).unwrap_or(f64::MAX);
    let (feed_max, plunge_max) = machine.map_or((f64::MAX, f64::MAX), |mc| {
        (most(mc.feed_max), most(mc.plunge_max))
    });
    let feed = round_to(feed, 10.0).max(10.0).min(feed_max);
    let plunge = round_to(plunge, 10.0).max(10.0).min(plunge_max).min(feed);
    if feed < 150.0 {
        notes.push(tr("This feed is very slow: the cutter may rub instead of cutting. A smaller cutter, or a faster spindle if it allows it, helps.").into());
    }
    if t.name.to_lowercase().contains("downcut") && matches!(m.id, "aluminium" | "acrylic") {
        notes.push(tr("A downcut bit packs the chips into the slot in this material: an upcut or O-flute cutter clears them better.").into());
    }
    // a ball or a tapered tip leaves ridges: its own stepover is the finer one, and the material's share of the full width is far too coarse
    let so = match t.shape.as_str() {
        "ball" | "taper" if t.so > 0.0 => m.so.min(t.so),
        _ => m.so,
    };
    // to the hundred, but not past the cutter's or the machine's own limit
    let mut rounded_rpm = round_to(rpm, 100.0).max(100.0);
    let held = |v: f64| {
        machine
            .is_none_or(|mc| v >= mc.rpm_min.unwrap_or(0.0) && v <= mc.rpm_max.unwrap_or(f64::MAX))
    };
    if !held(rounded_rpm) || (t.dia > 12.0 && t.rpm > 0.0 && rounded_rpm > t.rpm) {
        rounded_rpm = rpm;
    }
    let (pass, pass_notes) = pass_for(m, t, rigid);
    notes.push(starting_point_note().into());
    Some(Suggestion {
        rpm: rounded_rpm,
        feed,
        plunge,
        so,
        pass,
        pass_notes,
        chip: feed / (rpm * t.flutes as f64),
        range: (clo, chi),
        notes,
    })
}

/// What the Suggest button does to an operation: the custom feeds of its tool `main` and of its second tool, and the depth per pass of the
/// tool that cuts with it ([`crate::opkind::OpKind::suggestion_sets_pass`]). The end mill that clears a V-carve's floor gets a pass of its
/// own, or it would take the V-bit's. Returns whether anything was filled in.
pub fn apply(
    p: &mut OpParams,
    mat: &str,
    (main, second): (Option<&Tool>, Option<&Tool>),
    rigid: Rigidity,
    machine: Option<&Machine>,
) -> bool {
    let of = |t: Option<&Tool>| suggest(mat, t?, rigid, machine);
    let feeds = |s: &Suggestion| CustomFeeds {
        rpm: Some(s.rpm),
        feed: Some(s.feed),
        plunge: Some(s.plunge),
        so: Some(s.so),
    };
    // a second tool that is not in use has no values, or it would come back with those of another material
    let second = second.filter(|_| crate::opkind::two_tools(p));
    if second.is_none() {
        (p.custom2, p.flat_pass) = (None, None);
    }
    let (a, b) = (of(main), of(second));
    if let Some(s) = &a {
        p.custom = Some(feeds(s));
        if p.kind.suggestion_sets_pass() {
            p.pass_depth = Some(s.pass);
        }
    }
    if let (Some(s), Some(t)) = (&b, second) {
        p.custom2 = Some(feeds(s));
        if p.roles().flat_mill().is_some() {
            p.flat_pass = Some(if t.pd > 0.0 { s.pass.min(t.pd) } else { s.pass });
        }
    }
    a.is_some() || b.is_some()
}

/// The note every suggestion ends with (the operation card leaves it out: its Suggest button's tip says the same).
pub fn starting_point_note() -> &'static str {
    tr("A starting point: make a test cut on scrap and raise the feed or the depth if the cut is clean and the machine is not struggling.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(shape: &str, dia: f64, flutes: u32, rpm: f64) -> Tool {
        Tool {
            id: "t".into(),
            name: "t".into(),
            sys: "mm".into(),
            shape: shape.into(),
            angle: 60.0,
            flutes,
            dia,
            rpm,
            feed: 800.0,
            plunge: 250.0,
            so: 40.0,
            pd: 1.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 0.0,
            shank: 0.0,
            stick: 0.0,
            color: None,
            number: None,
            length_offset: None,
        }
    }

    #[test]
    fn every_material_gives_sane_numbers_for_every_cutter() {
        for m in MATERIALS.iter() {
            for (shape, dia) in [
                ("flat", 3.175),
                ("flat", 6.0),
                ("flat", 12.7),
                ("ball", 6.0),
                ("vbit", 12.0),
            ] {
                for r in [Rigidity::Light, Rigidity::Medium, Rigidity::Heavy] {
                    let t = tool(shape, dia, 2, 12000.0);
                    let s = suggest(m.id, &t, r, None)
                        .unwrap_or_else(|| panic!("{} {shape} {dia}", m.id));
                    assert!(s.rpm >= 1000.0 && s.rpm <= 24000.0, "{} {s:?}", m.id);
                    assert!(
                        s.feed >= 10.0 && s.feed <= 8000.0,
                        "{} {shape} {dia}: {s:?}",
                        m.id
                    );
                    assert!(s.plunge >= 10.0 && s.plunge <= s.feed, "{s:?}");
                    assert!((10.0..=60.0).contains(&s.so));
                    assert!(
                        s.chip >= s.range.0 * 0.85 && s.chip <= s.range.1 * 1.15,
                        "{} {s:?}",
                        m.id
                    );
                    assert!(s.pass >= 0.1 && s.pass <= dia + 1e-6, "{s:?} for {dia}");
                    assert!(!s.notes.is_empty());
                }
            }
        }
    }

    #[test]
    fn harder_material_means_lighter_cuts_and_a_stiffer_machine_means_heavier_ones() {
        let t = tool("flat", 6.0, 2, 12000.0);
        let get = |m: &str, r| suggest(m, &t, r, None).unwrap();
        let (soft, hard, alu) = (
            get("softwood", Rigidity::Light),
            get("hardwood", Rigidity::Light),
            get("aluminium", Rigidity::Light),
        );
        assert!(
            soft.feed > hard.feed && hard.feed > alu.feed,
            "{} {} {}",
            soft.feed,
            hard.feed,
            alu.feed
        );
        assert!(soft.so > hard.so && hard.so > alu.so);
        assert!(soft.pass > hard.pass && hard.pass > alu.pass);
        assert!(
            alu.plunge / alu.feed < soft.plunge / soft.feed,
            "aluminium plunges relatively slower"
        );
        let heavy = get("softwood", Rigidity::Heavy);
        assert!(heavy.feed > soft.feed * 1.5 && heavy.pass > soft.pass);
        // a bigger cutter takes a bigger chip, and a ball nose and V-bit a lighter one
        let big = suggest(
            "softwood",
            &tool("flat", 12.0, 2, 12000.0),
            Rigidity::Light,
            None,
        )
        .unwrap();
        assert!(big.chip > soft.chip * 1.5, "{} {}", big.chip, soft.chip);
        let ball = suggest(
            "softwood",
            &tool("ball", 6.0, 2, 12000.0),
            Rigidity::Light,
            None,
        )
        .unwrap();
        assert!(ball.chip < soft.chip);
    }

    #[test]
    fn the_feed_follows_the_spindle_speed_and_the_number_of_flutes() {
        let two = suggest(
            "softwood",
            &tool("flat", 6.0, 2, 12000.0),
            Rigidity::Light,
            None,
        )
        .unwrap();
        let one = suggest(
            "softwood",
            &tool("flat", 6.0, 1, 12000.0),
            Rigidity::Light,
            None,
        )
        .unwrap();
        assert!(
            (two.feed / one.feed - 2.0).abs() < 0.05,
            "{} {}",
            two.feed,
            one.feed
        );
        // a speed the material does not like is brought into its window: aluminium is not cut at 24000 rpm
        let alu = suggest(
            "aluminium",
            &tool("flat", 6.0, 2, 24000.0),
            Rigidity::Light,
            None,
        )
        .unwrap();
        assert_eq!(alu.rpm, 14000.0);
        // a tool with no speed gets the top of the window
        assert_eq!(
            suggest(
                "softwood",
                &tool("flat", 6.0, 2, 0.0),
                Rigidity::Light,
                None
            )
            .unwrap()
            .rpm,
            24000.0
        );
    }

    #[test]
    fn wide_long_and_v_shaped_cutters_get_a_shallower_pass() {
        let light = |mat: &str, t: &Tool| suggest(mat, t, Rigidity::Light, None).unwrap();
        // an ordinary cutter: the share of its diameter, and nothing to say about it
        let six = tool("flat", 6.0, 2, 18000.0);
        let s = light("softwood", &six);
        assert_eq!((s.pass, s.pass_notes.len()), (3.0, 0));
        // wide: no step at the limit, then shallower as it gets wider, and never past the tool's own Max pass
        let wide = |dia: f64, pd: f64| {
            let mut t = tool("flat", dia, 4, 12000.0);
            t.pd = pd;
            t
        };
        let at = |dia| light("hardwood", &wide(dia, 20.0)).pass;
        assert!((at(12.7) - at(12.8)).abs() <= 0.06);
        assert!(at(12.7) > at(20.0) && at(20.0) > at(45.0));
        assert_eq!(at(45.0), 1.25);
        let s = suggest("softwood", &wide(45.0, 0.5), Rigidity::Heavy, None).unwrap();
        assert_eq!((s.pass, s.pass_notes.len()), (0.5, 1), "{s:?}");
        // long: in proportion past six diameters, from the cutting length or a thin shank's stick-out
        let long = |flute: f64, shank: f64, stick: f64| {
            let mut t = six.clone();
            (t.flute, t.shank, t.stick) = (flute, shank, stick);
            light("softwood", &t)
        };
        assert_eq!(long(36.0, 0.0, 0.0).pass, 3.0);
        let s = long(72.0, 0.0, 0.0);
        assert_eq!((s.pass, s.pass_notes.len()), (1.5, 1), "{s:?}");
        assert_eq!(long(20.0, 6.0, 72.0).pass, 1.5);
        assert_eq!(long(20.0, 12.7, 72.0).pass, 3.0, "a thick shank is stiff");
        // a V-bit and an engraving bit: the tool's own Max pass, less in a harder material, whatever the machine
        for shape in ["vbit", "engrave"] {
            let mut t = tool(shape, 12.0, 2, 18000.0);
            t.pd = 2.0;
            assert_eq!(light("softwood", &t).pass, 2.0);
            assert_eq!(light("foam", &t).pass, 2.0);
            assert_eq!(light("hardwood", &t).pass, 1.4);
            assert_eq!(light("aluminium", &t).pass, 0.6);
            let heavy = suggest("hardwood", &t, Rigidity::Heavy, None).unwrap();
            assert_eq!(heavy.pass, 1.4);
        }
    }

    #[test]
    fn a_tapered_bit_is_as_fine_as_its_tip_and_a_big_cutter_keeps_its_own_speed() {
        // a carving bit of 6 mm with a 1 mm ball at its tip: its own Max pass, and the feed of a 1 mm ball
        let mut t = tool("taper", 6.0, 2, 12000.0);
        (t.tip, t.pd) = (0.5, 0.3);
        let s = suggest("softwood", &t, Rigidity::Heavy, None).unwrap();
        assert_eq!(s.pass, 0.3);
        assert_eq!(
            suggest("hardwood", &t, Rigidity::Light, None).unwrap().pass,
            0.2
        );
        let light = suggest("softwood", &t, Rigidity::Light, None).unwrap();
        let ball = tool("ball", 1.0, 2, 12000.0);
        let ball = suggest("softwood", &ball, Rigidity::Light, None).unwrap();
        assert_eq!((light.feed, light.plunge), (ball.feed, ball.plunge));
        // a sharp tip is no reason for the feed of the whole width, and the stepover is the bit's own fine one
        t.tip = 0.0;
        t.so = 10.0;
        let sharp = suggest("softwood", &t, Rigidity::Light, None).unwrap();
        assert!(sharp.feed <= light.feed && sharp.so == 10.0, "{sharp:?}");
        // a round-over bit goes no deeper than its arc is high
        let mut arc = tool("arc", 6.35, 2, 12000.0);
        arc.pd = 1.6;
        let s = suggest("softwood", &arc, Rigidity::Heavy, None).unwrap();
        assert_eq!(s.pass, 1.6);
        // a V-groove bit of 96 mm set for 6000 rpm is not sped up to the material's window; a small cutter still is
        for mat in ["softwood", "plywood", "mdf"] {
            let big = suggest(mat, &tool("vbit", 96.0, 2, 6000.0), Rigidity::Light, None);
            assert_eq!(big.unwrap().rpm, 6000.0, "{mat}");
        }
        let small = suggest(
            "softwood",
            &tool("flat", 6.0, 2, 6000.0),
            Rigidity::Light,
            None,
        );
        assert_eq!(small.unwrap().rpm, 10000.0);
        // never past the cutting length, also not by the rounding to 0.05
        let mut short = tool("flat", 6.0, 2, 12000.0);
        short.flute = 2.03;
        assert_eq!(
            suggest("foam", &short, Rigidity::Light, None).unwrap().pass,
            2.03
        );
    }

    #[test]
    fn a_compression_bit_is_told_when_its_pass_is_shallower_than_its_tip() {
        let mut t = tool("flat", 8.0, 2, 18000.0);
        t.name = "8 mm Compression".into();
        let said = |mat: &str, r| {
            let s = suggest(mat, &t, r, None).unwrap();
            s.pass_notes.iter().any(|n| n.contains("upcut tip"))
        };
        assert!(said("plywood", Rigidity::Light) && said("hardwood", Rigidity::Medium));
        assert!(!said("acrylic", Rigidity::Light), "no veneer to splinter");
        // deep enough: soft wood on a heavy machine is cut 0.85 of the diameter deep, foam the whole
        assert!(said("softwood", Rigidity::Heavy) && !said("foam", Rigidity::Light));
    }

    #[test]
    fn machine_limits_are_respected_and_said() {
        let mut m = Machine::default();
        m.rpm_max = Some(10000.0);
        m.feed_max = Some(500.0);
        m.plunge_max = Some(100.0);
        let s = suggest(
            "softwood",
            &tool("flat", 6.0, 2, 18000.0),
            Rigidity::Heavy,
            Some(&m),
        )
        .unwrap();
        assert_eq!(s.rpm, 10000.0);
        assert_eq!(s.feed, 500.0);
        assert!(s.plunge <= 100.0);
        assert!(
            s.notes.iter().any(|n| n.contains("spindle limits"))
                && s.notes.iter().any(|n| n.contains("top feed")),
            "{:?}",
            s.notes
        );
        // the rounding stays inside them too
        (m.rpm_max, m.feed_max, m.plunge_max) = (Some(8050.0), Some(505.0), Some(3.0));
        let t = tool("flat", 6.0, 2, 18000.0);
        let s = suggest("softwood", &t, Rigidity::Heavy, Some(&m)).unwrap();
        assert_eq!((s.rpm, s.feed, s.plunge), (8050.0, 505.0, 3.0));
        let mut from = Machine::default();
        from.rpm_min = Some(12040.0);
        let t = tool("flat", 6.0, 2, 12000.0);
        let s = suggest("softwood", &t, Rigidity::Light, Some(&from)).unwrap();
        assert_eq!(s.rpm, 12040.0);
        // a big cutter the machine cannot turn slowly enough for: said
        let mut quick = Machine::default();
        quick.rpm_min = Some(8000.0);
        let t = tool("vbit", 96.0, 2, 6000.0);
        let s = suggest("softwood", &t, Rigidity::Light, Some(&quick)).unwrap();
        let said = s.notes.iter().any(|n| n.contains("set for 6000"));
        assert!(s.rpm == 8000.0 && said, "{s:?}");
        // a spindle that cannot go slowly enough for its own limit
        let mut slow = Machine::default();
        slow.rpm_min = Some(8000.0);
        assert_eq!(
            suggest(
                "aluminium",
                &tool("flat", 6.0, 2, 6000.0),
                Rigidity::Light,
                Some(&slow)
            )
            .unwrap()
            .rpm,
            8000.0
        );
    }

    #[test]
    fn pens_unknown_materials_and_notes() {
        assert!(suggest("softwood", &tool("pen", 0.5, 1, 0.0), Rigidity::Light, None).is_none());
        assert!(suggest(
            "cheese",
            &tool("flat", 6.0, 2, 12000.0),
            Rigidity::Light,
            None
        )
        .is_none());
        assert!(suggest("", &tool("flat", 6.0, 2, 12000.0), Rigidity::Light, None).is_none());
        let mut d = tool("flat", 6.0, 2, 12000.0);
        d.name = "6 mm downcut".into();
        assert!(suggest("aluminium", &d, Rigidity::Light, None)
            .unwrap()
            .notes
            .iter()
            .any(|n| n.contains("downcut")));
        assert!(!suggest("softwood", &d, Rigidity::Light, None)
            .unwrap()
            .notes
            .iter()
            .any(|n| n.contains("downcut")));
        // the cutting length limits the depth per pass
        let mut short = tool("flat", 6.0, 2, 12000.0);
        short.flute = 2.0;
        assert_eq!(
            suggest("foam", &short, Rigidity::Light, None).unwrap().pass,
            2.0
        );
        assert_eq!(Rigidity::parse("heavy"), Rigidity::Heavy);
        assert_eq!(Rigidity::parse("anything"), Rigidity::Light);
        assert!(
            chip_range("mdf", &d, Rigidity::Light).is_some()
                && chip_range("", &d, Rigidity::Light).is_none()
        );
    }
}

//! Fit joints (fit-joints plan J5): the joints of a flat-pack design drawn for one sheet thickness (finger edges, slots,
//! tabs, notches, mortises) found in the selected closed shapes and fitted to the stock, or to a thickness typed in, with a
//! clearance and anchors. OK makes the shapes a fitted set (`commands::fit_joints`): one shape group that keeps the design
//! as drawn and these settings, so the set follows the stock's thickness from then on (`generators::fit_joints`).
//!
//! The form is flat: a design with more than one thickness group gets the same settings for every group. Single features
//! can be switched off or given their own fit, by key, so the choice reaches every copy of the feature ([`FEATURES`], set
//! by the window's own list under the form, never drawn by the form renderer). Opened on a fitted set, the window shows the
//! settings the set keeps ([`values_of`], `commands::fit_joints::selected_fit_values`) and OK fits the set again with them
//! (`commands::fit_joints::edit_fit_set`). What the window and the joints overlay show of the features is [`found`].
mod found;

use std::collections::BTreeMap;

use super::{
    reshape_refusal, Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId,
    ToolNote, Typed, TypedTool, Unavailable,
};
use crate::fit_joints::{self as joints, DepthAnchor, Fit, Override, Settings, WidthAnchor};
use crate::generators::fit_joints::{self as fitted, FitParams, SetGroup, Target};
use crate::i18n::{n_, tr, tr_f, tr_n, tr_nf};
use crate::ids::ObjectId;
use crate::model::{Generated, LoopData, ProjectData};
use crate::selection::Selection;
use crate::settings::{
    Choice, DefaultValue, FieldContext, FieldError, FieldKind, FieldSpec, FieldValue, Values, When,
};
use crate::workflow::StepOf;

pub use crate::generators::fit_joints::Lost;
pub use found::{found, found_at, found_on, kind_name, Found, Len, Mark, Row, State};

pub const ID: ToolId = ToolId("fit_joints");

/// Note ids: no joints in the shapes, what was fitted, features whose fit was refused.
pub const NONE: &str = "fit_joints.none";
pub const FITTED: &str = "fit_joints.fitted";
/// The shapes lie on sheets of different thickness.
pub const MIXED: &str = "fit_joints.mixed";
pub const REFUSED: &str = "fit_joints.refused";
/// Shapes of a fitted set changed since it was fitted, taken as they are.
pub const CHANGED: &str = "fit_joints.changed";

/// Field keys of the form.
pub const DESIGN: &str = "design";
pub const DESIGN_MM: &str = "design_mm";
pub const TARGET: &str = "target";
pub const TARGET_MM: &str = "target_mm";
pub const FIT: &str = "fit";
pub const CLEARANCE: &str = "clearance";
pub const WIDTH: &str = "width";
pub const DEPTH: &str = "depth";
pub const DEPTH_OFFSET: &str = "depth_offset";
/// The per-feature overrides, as text ([`encode`]); set by the window's list, not drawn by the form.
pub const FEATURES: &str = "features";

/// [`DESIGN`] choices.
pub const DETECTED: &str = "detected";
pub const TYPED: &str = "typed";
/// [`TARGET`] choices.
pub const STOCK: &str = "stock";
pub const FIXED: &str = "fixed";
/// [`FIT`] choices.
pub const PRESS: &str = "press";
pub const SNUG: &str = "snug";
pub const SLIP: &str = "slip";
pub const LOOSE: &str = "loose";
pub const CUSTOM: &str = "custom";
/// [`WIDTH`] choices.
pub const CENTRE: &str = "centre";
pub const LEFT: &str = "left";
pub const RIGHT: &str = "right";
/// [`DEPTH`] choices.
pub const OUTSIDE: &str = "outside";
pub const INSIDE: &str = "inside";

const DESIGNS: &[Choice] = &[
    Choice {
        key: DETECTED,
        label: n_("Detected"),
        tip: Some(n_(
            "The thickness the design's slots and fingers were drawn for, as found in the shapes",
        )),
    },
    Choice {
        key: TYPED,
        label: n_("Typed"),
        tip: Some(n_("A thickness you type, when the one found is wrong")),
    },
];

const TARGETS: &[Choice] = &[
    Choice {
        key: STOCK,
        label: n_("Stock"),
        tip: Some(n_("The stock's thickness, followed when it changes")),
    },
    Choice {
        key: FIXED,
        label: n_("Thickness"),
        tip: Some(n_("A thickness you type, whatever the stock")),
    },
];

/// The fits (slotfit's router values) and their clearances.
pub const FITS: &[Choice] = &[
    Choice {
        key: PRESS,
        label: n_("Press (+0.00 mm)"),
        tip: None,
    },
    Choice {
        key: SNUG,
        label: n_("Snug (+0.10 mm)"),
        tip: None,
    },
    Choice {
        key: SLIP,
        label: n_("Slip (+0.20 mm)"),
        tip: None,
    },
    Choice {
        key: LOOSE,
        label: n_("Loose (+0.40 mm)"),
        tip: None,
    },
    Choice {
        key: CUSTOM,
        label: n_("Custom"),
        tip: Some(n_("A clearance you type")),
    },
];

const WIDTHS: &[Choice] = &[
    Choice {
        key: CENTRE,
        label: n_("Centre"),
        tip: Some(n_(
            "Both walls of a slot or mortise move: its centre line stays",
        )),
    },
    Choice {
        key: LEFT,
        label: n_("Left"),
        tip: Some(n_("The left wall stays, looking into the slot")),
    },
    Choice {
        key: RIGHT,
        label: n_("Right"),
        tip: Some(n_("The right wall stays, looking into the slot")),
    },
];

const DEPTHS: &[Choice] = &[
    Choice {
        key: OUTSIDE,
        label: n_("Outside"),
        tip: Some(n_(
            "The finger and tab tips stay: the part keeps its outer size",
        )),
    },
    Choice {
        key: INSIDE,
        label: n_("Inside"),
        tip: Some(n_("The notch bottoms stay: the part keeps its inner size")),
    },
];

const fn thickness(
    key: &'static str,
    label: &'static str,
    tip: &'static str,
    when: When,
) -> FieldSpec {
    FieldSpec {
        key,
        label,
        tip: Some(tip),
        kind: FieldKind::Length {
            min: 0.5,
            max: 60.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(3.0),
        when,
    }
}

pub(crate) const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: DESIGN,
        label: n_("Drawn for"),
        tip: Some(n_(
            "The sheet thickness the design was drawn for: its slots, fingers and tabs measure about that",
        )),
        kind: FieldKind::Choice(DESIGNS),
        default: DefaultValue::Choice(DETECTED),
        when: When::Always,
    },
    thickness(
        DESIGN_MM,
        n_("Design thickness"),
        n_("The sheet thickness the design was drawn for"),
        When::Choice {
            key: DESIGN,
            any: &[TYPED],
        },
    ),
    FieldSpec {
        key: TARGET,
        label: n_("Fit to"),
        tip: Some(n_("The thickness of the sheet the joints must take")),
        kind: FieldKind::Choice(TARGETS),
        default: DefaultValue::Choice(STOCK),
        when: When::Always,
    },
    thickness(
        TARGET_MM,
        n_("Sheet thickness"),
        n_("The joints take a sheet this thick, whatever the stock"),
        When::Choice {
            key: TARGET,
            any: &[FIXED],
        },
    ),
    FieldSpec {
        key: FIT,
        label: n_("Fit"),
        tip: Some(n_(
            "Room added to the width of each slot and mortise over the sheet",
        )),
        kind: FieldKind::Choice(FITS),
        default: DefaultValue::Choice(SNUG),
        when: When::Always,
    },
    FieldSpec {
        key: CLEARANCE,
        label: n_("Clearance"),
        tip: Some(n_(
            "Added to the width of each slot and mortise; below 0 makes them tighter than the sheet",
        )),
        kind: FieldKind::Length {
            min: -1.0,
            max: 3.0,
            speed: 0.01,
            decimals: 2,
        },
        default: DefaultValue::Length(0.1),
        when: When::Choice {
            key: FIT,
            any: &[CUSTOM],
        },
    },
    FieldSpec {
        key: WIDTH,
        label: n_("Slot walls"),
        tip: Some(n_(
            "Which wall of a slot or mortise stays where it is drawn when its width changes",
        )),
        kind: FieldKind::Choice(WIDTHS),
        default: DefaultValue::Choice(CENTRE),
        when: When::Always,
    },
    FieldSpec {
        key: DEPTH,
        label: n_("Keep size"),
        tip: Some(n_(
            "Which line of a finger, tab or notch stays where it is drawn when its depth changes",
        )),
        kind: FieldKind::Choice(DEPTHS),
        default: DefaultValue::Choice(OUTSIDE),
        when: When::Always,
    },
    FieldSpec {
        key: DEPTH_OFFSET,
        label: n_("Depth offset"),
        tip: Some(n_(
            "Added to finger, tab and notch depths: above 0 leaves them proud of the sheet, to sand flush",
        )),
        kind: FieldKind::Length {
            min: -5.0,
            max: 5.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(0.0),
        when: When::Always,
    },
    FieldSpec {
        key: FEATURES,
        label: n_("Joints one by one"),
        tip: None,
        kind: FieldKind::Text { max_chars: 20_000 },
        default: DefaultValue::Text(""),
        when: When::Own,
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Fit joints…"),
    title: n_("Fit joints"),
    help: n_(
        "Finds the joints of a flat-pack design drawn for one sheet thickness (finger edges, slots, tabs, notches and mortises) and fits them to the sheet you cut it from, with the clearance you choose. The shapes keep their design as drawn, so they follow the stock's thickness from then on. Opened on shapes fitted before, it shows their settings and OK fits them again. View > Joints of fitted shapes shows what was found.",
    ),
    needs: n_("Select the closed shapes of a design to fit its joints."),
    palette: "joinery slots tabs fingers mortise thickness clearance flat-pack slotfit",
    order: 75,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Once,
    apply: n_("OK"),
    scope: Scope::Selection,
    points: false,
    button: None,
};

/// Typed parameters: the detection's design thickness, the settings every thickness group gets, and the overrides by
/// feature key.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Typed; none: detected.
    pub design_mm: Option<f64>,
    pub each: SetGroup,
    pub overrides: BTreeMap<u64, Override>,
}

impl Params {
    /// The detection settings.
    pub fn settings(&self) -> Settings {
        Settings {
            design_mm: self.design_mm,
            ..Settings::default()
        }
    }

    /// How many thickness groups detection finds in `design` with these settings.
    pub fn groups_in(&self, design: &[LoopData]) -> usize {
        joints::analyse(design, &self.settings())
            .thickness
            .groups
            .len()
    }

    /// The settings of a fitted set made of `design`: the same for each thickness group detection finds in it, and the
    /// per-feature choices of the features it finds only. The form's choices outlive the selection and the project they
    /// were made in, so a key that no feature of this design has is left out of the set's record.
    pub fn for_design(&self, design: &[LoopData]) -> FitParams {
        let det = fitted::memo::detected(design, &self.settings());
        let mut p = self.fit_params(det.analysis.thickness.groups.len());
        p.overrides
            .retain(|k, _| det.features.iter().any(|f| f.key == *k));
        p
    }

    /// The settings of a fitted set whose design has `groups` thickness groups: the same for each.
    pub fn fit_params(&self, groups: usize) -> FitParams {
        FitParams {
            design_mm: self.design_mm,
            groups: vec![self.each.clone(); groups],
            overrides: self.overrides.clone(),
        }
    }
}

/// The typed parameters of the form's values.
pub fn params(v: &Values) -> Result<Params, FieldError> {
    let missing = |k: &str| FieldError::UnknownField(k.to_string());
    let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
    let choice = |k: &str| v.choice(k).ok_or_else(|| missing(k));
    let fit = match choice(FIT)? {
        PRESS => Fit::Press,
        SLIP => Fit::Slip,
        LOOSE => Fit::Loose,
        CUSTOM => Fit::Custom(len(CLEARANCE)?),
        _ => Fit::Snug,
    };
    let overrides = match v.get(FEATURES) {
        Some(FieldValue::Text(s)) => decode(s),
        _ => return Err(missing(FEATURES)),
    };
    Ok(Params {
        design_mm: match choice(DESIGN)? {
            TYPED => Some(len(DESIGN_MM)?),
            _ => None,
        },
        each: SetGroup {
            target: match choice(TARGET)? {
                FIXED => Target::Fixed(len(TARGET_MM)?),
                _ => Target::Stock,
            },
            fit,
            width_anchor: match choice(WIDTH)? {
                LEFT => WidthAnchor::Left,
                RIGHT => WidthAnchor::Right,
                _ => WidthAnchor::Centre,
            },
            depth_anchor: match choice(DEPTH)? {
                INSIDE => DepthAnchor::KeepInside,
                _ => DepthAnchor::KeepOutside,
            },
            depth_offset_mm: len(DEPTH_OFFSET)?,
        },
        overrides,
    })
}

/// The key of a fit among [`FITS`], and its clearance when it is a custom one.
pub fn fit_key(f: Fit) -> (&'static str, Option<f64>) {
    match f {
        Fit::Press => (PRESS, None),
        Fit::Snug => (SNUG, None),
        Fit::Slip => (SLIP, None),
        Fit::Loose => (LOOSE, None),
        Fit::Custom(v) => (CUSTOM, Some(v)),
    }
}

/// The form's values for the settings of a fitted set: its first thickness group's (the tool gives every group the same).
/// A value the form refuses keeps the field's default.
pub fn values_of(p: &FitParams) -> Values {
    let mut v = Values::defaults(FIELDS);
    let g = p.groups.first().cloned().unwrap_or_default();
    let (fit, clearance) = fit_key(g.fit);
    let mut set: Vec<(&str, FieldValue)> = vec![
        (
            DESIGN,
            FieldValue::Choice(if p.design_mm.is_some() {
                TYPED
            } else {
                DETECTED
            }),
        ),
        (
            TARGET,
            FieldValue::Choice(match g.target {
                Target::Stock => STOCK,
                Target::Fixed(_) => FIXED,
            }),
        ),
        (FIT, FieldValue::Choice(fit)),
        (
            WIDTH,
            FieldValue::Choice(match g.width_anchor {
                WidthAnchor::Centre => CENTRE,
                WidthAnchor::Left => LEFT,
                WidthAnchor::Right => RIGHT,
            }),
        ),
        (
            DEPTH,
            FieldValue::Choice(match g.depth_anchor {
                DepthAnchor::KeepOutside => OUTSIDE,
                DepthAnchor::KeepInside => INSIDE,
            }),
        ),
        (DEPTH_OFFSET, FieldValue::Length(g.depth_offset_mm)),
        (FEATURES, FieldValue::Text(encode(&p.overrides))),
    ];
    if let Some(t) = p.design_mm {
        set.push((DESIGN_MM, FieldValue::Length(t)));
    }
    if let Target::Fixed(t) = g.target {
        set.push((TARGET_MM, FieldValue::Length(t)));
    }
    if let Some(c) = clearance {
        set.push((CLEARANCE, FieldValue::Length(c)));
    }
    let ctx = FieldContext::default();
    for (k, x) in set {
        // refused: the field keeps its default
        let _ = v.set(k, x, &ctx);
    }
    v
}

/// The overrides as the [`FEATURES`] field keeps them: `key:token,token` entries (the key in hex) separated by spaces, in key
/// order; tokens `off`, `on` (a feature that starts off, fitted all the same), `fit=press|snug|slip|loose|<clearance mm>`, `w=c|l|r`, `d=o|i`. An override that changes nothing
/// is left out.
pub fn encode(overrides: &BTreeMap<u64, Override>) -> String {
    let mut out: Vec<String> = Vec::new();
    for (key, o) in overrides {
        let mut t: Vec<String> = Vec::new();
        if o.off {
            t.push("off".into());
        }
        if o.on {
            t.push("on".into());
        }
        if let Some(f) = o.fit {
            t.push(match fit_key(f) {
                (_, Some(c)) => format!("fit={c}"),
                (k, None) => format!("fit={k}"),
            });
        }
        if let Some(w) = o.width_anchor {
            t.push(
                match w {
                    WidthAnchor::Centre => "w=c",
                    WidthAnchor::Left => "w=l",
                    WidthAnchor::Right => "w=r",
                }
                .into(),
            );
        }
        if let Some(d) = o.depth_anchor {
            t.push(
                match d {
                    DepthAnchor::KeepOutside => "d=o",
                    DepthAnchor::KeepInside => "d=i",
                }
                .into(),
            );
        }
        if !t.is_empty() {
            out.push(format!("{key:x}:{}", t.join(",")));
        }
    }
    out.join(" ")
}

/// The overrides of the [`FEATURES`] text ([`encode`]); what it cannot read is left out.
pub fn decode(s: &str) -> BTreeMap<u64, Override> {
    let mut out = BTreeMap::new();
    for entry in s.split_whitespace() {
        let Some((key, tokens)) = entry.split_once(':') else {
            continue;
        };
        let Ok(key) = u64::from_str_radix(key, 16) else {
            continue;
        };
        let mut o = Override::default();
        for t in tokens.split(',') {
            match t.split_once('=') {
                None if t == "off" => o.off = true,
                None if t == "on" => o.on = true,
                Some(("fit", f)) => {
                    o.fit = match f {
                        PRESS => Some(Fit::Press),
                        SNUG => Some(Fit::Snug),
                        SLIP => Some(Fit::Slip),
                        LOOSE => Some(Fit::Loose),
                        c => c
                            .parse::<f64>()
                            .ok()
                            .filter(|c| c.is_finite())
                            .map(Fit::Custom),
                    }
                }
                Some(("w", "c")) => o.width_anchor = Some(WidthAnchor::Centre),
                Some(("w", "l")) => o.width_anchor = Some(WidthAnchor::Left),
                Some(("w", "r")) => o.width_anchor = Some(WidthAnchor::Right),
                Some(("d", "o")) => o.depth_anchor = Some(DepthAnchor::KeepOutside),
                Some(("d", "i")) => o.depth_anchor = Some(DepthAnchor::KeepInside),
                _ => {}
            }
        }
        if o != Override::default() {
            out.insert(key, o);
        }
    }
    out
}

/// The [`FEATURES`] text with feature `key` switched on or off and given its own fit (`None`: the set's). `starts_off`:
/// the feature is left as drawn unless the person switches it on ([`Row::starts_off`]), so "on" is the choice to keep.
pub fn with_feature(v: &Values, key: u64, on: bool, fit: Option<Fit>, starts_off: bool) -> String {
    let mut m = match v.get(FEATURES) {
        Some(FieldValue::Text(s)) => decode(s),
        _ => BTreeMap::new(),
    };
    let o = m.entry(key).or_default();
    o.off = !on && !starts_off;
    o.on = on && starts_off;
    o.fit = fit;
    if *o == Override::default() {
        m.remove(&key);
    }
    encode(&m)
}

pub struct FitJoints;

pub static FIT_JOINTS: Typed<FitJoints> = Typed::new();

/// The selected closed shapes (drill points left out), in list order.
pub(crate) fn closed<'a>(ctx: &ToolContext<'a>) -> Vec<&'a LoopData> {
    let d = ctx.data;
    ctx.positions(Scope::Selection)
        .into_iter()
        .filter_map(|i| d.loops.get(i))
        .filter(|l| l.closed() && l.pt.is_none())
        .collect()
}

/// Why the closed shapes `shapes` of the selection `sel` of `d` cannot become a fitted set (a translation key): a linked
/// result, a locked layer or drawing, or a placed text. One rule for the tool and for `commands::fit_joints::fit_selection`.
pub(crate) fn refusal(
    d: &ProjectData,
    sel: &Selection,
    shapes: &[&LoopData],
) -> Option<&'static str> {
    if let Some(why) = reshape_refusal(d, sel) {
        return Some(why);
    }
    let text = |l: &&LoopData| {
        l.grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()))
    };
    shapes.iter().any(text).then_some(n_(
        "A placed text cannot be fitted: its letters follow its words.",
    ))
}

/// Why shapes on sheets of the thicknesses `ts` do not become one fitted set.
pub(crate) fn mixed_text(ts: &[f64]) -> String {
    tr_f(
        "These shapes lie on sheets of different thickness ({list} mm). Fit the joints of each sheet by itself.",
        &[("list", &crate::sheets::thickness_list(ts))],
    )
}

impl TypedTool for FitJoints {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        params(v)
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.selection.is_empty() {
            return Err(Unavailable::NoSelection);
        }
        let shapes = closed(ctx);
        if shapes.is_empty() {
            return Err(Unavailable::Needs(DESCRIPTOR.needs));
        }
        if let Some(why) = refusal(ctx.data, ctx.selection, &shapes) {
            return Err(Unavailable::Refused(why));
        }
        Ok(())
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        let d = ctx.data;
        let shapes = closed(ctx);
        let ids: Vec<ObjectId> = shapes.iter().map(|l| l.id).collect();
        let stock_t = match ctx.thickness(&ids) {
            Ok(t) => t,
            Err(ts) => return Planned::nothing(ToolNote::warning(MIXED, mixed_text(&ts))),
        };
        let seed = fitted::seed(&d.loops, &d.groups, &shapes);
        let fp = p.for_design(&seed.design);
        let (rec, made, done) = fitted::make(&seed.design, &fp, stock_t);
        let (det, out) = (&done.detection, &done.fitted);
        if det.features.is_empty() {
            return Planned::nothing(ToolNote::warning(
                NONE,
                tr("No joints were found in these shapes."),
            ));
        }
        let n = det.features.len();
        let adjusted = out
            .outcomes
            .iter()
            .filter(|o| matches!(o, joints::Outcome::Adjusted { .. }))
            .count();
        let refused = out
            .outcomes
            .iter()
            .filter(|o| matches!(o, joints::Outcome::Refused { .. }))
            .count();
        let mut notes = vec![ToolNote::info(
            FITTED,
            tr_nf(
                n as u64,
                "Fitted {a} of {n} joint feature.",
                "Fitted {a} of {n} joint features.",
                &[("a", &adjusted)],
            ),
        )];
        if seed.changed > 0 {
            notes.push(ToolNote::warning(
                CHANGED,
                tr_n(
                    seed.changed as u64,
                    "{n} shape was fitted before and changed since: it is taken as it is now, not as it was drawn.",
                    "{n} shapes were fitted before and changed since: they are taken as they are now, not as they were drawn.",
                ),
            ));
        }
        if refused > 0 {
            notes.push(ToolNote::warning(
                REFUSED,
                tr_n(
                    refused as u64,
                    "{n} joint feature could not be fitted and keeps its drawn shape.",
                    "{n} joint features could not be fitted and keep their drawn shape.",
                ),
            ));
        }
        let members = made.iter().map(|l| l.id).collect();
        let mut edits: Vec<PlanEdit> = made
            .into_iter()
            .map(|shape| PlanEdit::Replace {
                id: shape.id,
                shape,
            })
            .collect();
        edits.push(PlanEdit::Group {
            members,
            name: tr("Fit joints").to_string(),
            record: Generated::FitJoints(rec),
        });
        Planned::results(edits, notes)
    }
}

#[cfg(test)]
mod tests;

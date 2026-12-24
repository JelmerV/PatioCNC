//! Relief from shapes as a generator (Ext 5j, explicit): the relief the "Relief from shapes" window built keeps its recipe
//! (`model::ReliefRecord`: each source shape with its height, profile and edge, the margin, and a fingerprint of the inputs it
//! was built from) on a shape group of its own, with no shapes.
//!
//! Nothing rebuilds it on its own (rebuilding a relief is heavy, O3): [`DynGenerator::stale`] says when its sources no
//! longer match the fingerprint, the app shows it as out of date, and export refuses while an operation carves it
//! (`why::relief_out_of_date`). Rebuild is an explicit run, with the saved settings or new ones ([`FIELDS`]), which the
//! record then keeps; "keep as built" rewrites the fingerprint instead (`commands::regen::keep_relief_as_built`).
use super::{
    DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Mode, RegenError,
    RegenPlan, SetScope,
};
use crate::i18n::{n_, tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{
    Generated, LoopData, ProjectData, ReliefProfile, ReliefRecord, ReliefSource, ShapeGroup,
};
use crate::reliefshapes::{self, Params, Profile};
use crate::settings::{Choice, DefaultValue, FieldKind, FieldSpec, FieldValue, Values, When};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The relief generator.
pub struct Reliefs;

/// Its registry entry.
pub static RELIEFS: Reliefs = Reliefs;

const DESCRIPTOR: GeneratorDescriptor = GeneratorDescriptor {
    id: GeneratorId("relief_shapes"),
    name: "Relief from shapes",
    order: 40,
    mode: Mode::Explicit,
};

/// Field keys of the settings a rebuild may take (the "Relief from shapes" window's).
pub const PROFILE: &str = "profile";
pub const HEIGHT: &str = "height";
pub const EDGE: &str = "edge";
pub const MARGIN: &str = "margin";

const PROFILES: &[Choice] = &[
    Choice {
        key: "flat",
        label: n_("Flat"),
        tip: None,
    },
    Choice {
        key: "rounded",
        label: n_("Rounded"),
        tip: None,
    },
    Choice {
        key: "dome",
        label: n_("Dome"),
        tip: None,
    },
    Choice {
        key: "cone",
        label: n_("Slope"),
        tip: None,
    },
];

const LENGTH: FieldKind = FieldKind::Length {
    min: 0.0,
    max: 200.0,
    speed: 0.1,
    decimals: 2,
};

/// The settings of a rebuild: every source takes this profile, height and edge; the margin is the relief's.
pub const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: PROFILE,
        label: n_("Profile"),
        tip: None,
        kind: FieldKind::Choice(PROFILES),
        default: DefaultValue::Choice("dome"),
        when: When::Always,
    },
    FieldSpec {
        key: HEIGHT,
        label: n_("Height"),
        tip: None,
        kind: LENGTH,
        default: DefaultValue::Length(5.0),
        when: When::Always,
    },
    FieldSpec {
        key: EDGE,
        label: n_("Edge width"),
        tip: None,
        kind: LENGTH,
        default: DefaultValue::Length(2.0),
        when: When::Choice {
            key: PROFILE,
            any: &["rounded"],
        },
    },
    FieldSpec {
        key: MARGIN,
        label: n_("Background"),
        tip: None,
        kind: LENGTH,
        default: DefaultValue::Length(0.0),
        when: When::Always,
    },
];

/// The record's profile as the relief builder takes it, and back.
pub fn profile_of(p: ReliefProfile) -> Profile {
    match p {
        ReliefProfile::Flat => Profile::Flat,
        ReliefProfile::Rounded => Profile::Rounded,
        ReliefProfile::Dome => Profile::Dome,
        ReliefProfile::Cone => Profile::Cone,
    }
}

pub fn saved_profile(p: Profile) -> ReliefProfile {
    match p {
        Profile::Flat => ReliefProfile::Flat,
        Profile::Rounded => ReliefProfile::Rounded,
        Profile::Dome => ReliefProfile::Dome,
        Profile::Cone => ReliefProfile::Cone,
    }
}

fn profile_key(p: Profile) -> &'static str {
    match p {
        Profile::Flat => "flat",
        Profile::Rounded => "rounded",
        Profile::Dome => "dome",
        Profile::Cone => "cone",
    }
}

/// The window's settings as a rebuild takes them.
pub fn values_of(p: &Params) -> Values {
    let mut v = Values::defaults(FIELDS);
    let ctx = crate::settings::FieldContext::default();
    for (k, x) in [
        (PROFILE, FieldValue::Choice(profile_key(p.profile))),
        (HEIGHT, FieldValue::Length(p.height)),
        (EDGE, FieldValue::Length(p.edge)),
        (MARGIN, FieldValue::Length(p.margin)),
    ] {
        // a value out of the form's range keeps the default; the builder refuses what it cannot make
        let _ = v.set(k, x, &ctx);
    }
    v
}

/// A rebuild's settings as the window's.
pub fn params_of(v: &Values) -> Params {
    let d = Params::default();
    Params {
        profile: match v.choice(PROFILE) {
            Some("flat") => Profile::Flat,
            Some("rounded") => Profile::Rounded,
            Some("cone") => Profile::Cone,
            Some(_) => Profile::Dome,
            None => d.profile,
        },
        height: v.length(HEIGHT).unwrap_or(d.height),
        edge: v.length(EDGE).unwrap_or(d.edge),
        margin: v.length(MARGIN).unwrap_or(d.margin),
    }
}

/// The settings a record was built with (its first source's; the window gives every source the same).
pub fn record_params(r: &ReliefRecord) -> Params {
    let d = Params::default();
    let first = r.sources.first();
    Params {
        profile: first.map_or(d.profile, |s| profile_of(s.profile)),
        height: first.map_or(d.height, |s| s.height),
        edge: first.map_or(d.edge, |s| s.edge),
        margin: r.margin,
    }
}

/// The fingerprint of what a relief is built from: each source shape as it is now, with its height, profile and edge, and
/// the margin. A source that is not there counts as an empty shape.
///
/// It is saved in the project (`ReliefRecord::inputs`) and compared after a reload, so it must come out the same for the
/// same project on every build: lengths go in as whole thousandths of a micrometre (a length read back from the file may
/// differ from the one written in its last bit), the profile by a number of its own, and `inputs_are_pinned` holds the value.
pub fn inputs(loops: &[LoopData], r: &ReliefRecord) -> u64 {
    let len = |mm: f64| (mm * 1e6).round() as i64 as u64;
    let by_id = by_id(loops);
    let mut fp = crate::fingerprint::Fp::default();
    for s in &r.sources {
        match by_id.get(&s.shape) {
            Some(l) => {
                fp.u64(l.pts.len() as u64);
                for p in &l.pts {
                    fp.u64(*p as u64);
                }
                fp.u64(u64::from(l.closed()));
            }
            None => fp.u64(u64::MAX),
        }
        fp.u64(len(s.height));
        fp.u64(match s.profile {
            ReliefProfile::Flat => 0,
            ReliefProfile::Rounded => 1,
            ReliefProfile::Dome => 2,
            ReliefProfile::Cone => 3,
        });
        fp.u64(len(s.edge));
    }
    fp.u64(len(r.margin));
    fp.finish()
}

/// The shapes by id (the first of an id, as a search from the front finds it): each source is looked up once, however
/// many shapes and sources there are.
fn by_id(loops: &[LoopData]) -> HashMap<ObjectId, &LoopData> {
    let mut m = HashMap::with_capacity(loops.len());
    for l in loops {
        m.entry(l.id).or_insert(l);
    }
    m
}

/// The shapes to look the sources of `r` up in: the drawing's, or when some are in groups the sources where they are on the stock (a
/// group with linked copies counts where its first copy is).
pub fn sources<'a>(d: &'a ProjectData, r: &ReliefRecord) -> Cow<'a, [LoopData]> {
    let ids: HashSet<ObjectId> = r.sources.iter().map(|s| s.shape).collect();
    let grouped = |p: &crate::model::PartDef| p.loops.iter().any(|l| ids.contains(&l.id));
    match d.parts.iter().any(grouped) {
        true => Cow::Owned(crate::parts::lift::placed_shapes(d, &ids)),
        false => Cow::Borrowed(&d.loops),
    }
}

/// The relief of the sources of `r` as they are now, and its record with the new fingerprint.
pub fn build(
    loops: &[LoopData],
    r: &ReliefRecord,
) -> Result<(crate::model::Relief, ReliefRecord), String> {
    let by_id = by_id(loops);
    let shapes: Vec<&LoopData> = r
        .sources
        .iter()
        .filter_map(|s| by_id.get(&s.shape).copied())
        .collect();
    let relief = reliefshapes::from_shapes(&shapes, &record_params(r), tr("Shapes"))?;
    let rec = ReliefRecord {
        inputs: inputs(loops, r),
        ..r.clone()
    };
    Ok((relief, rec))
}

/// The record of a relief built from `shapes` with `p`.
pub fn record(shapes: &[&LoopData], p: &Params, loops: &[LoopData]) -> ReliefRecord {
    let mut r = ReliefRecord {
        v: crate::model::generated::V1,
        sources: shapes
            .iter()
            .filter(|l| l.closed() && l.pts.len() >= 6)
            .map(|l| ReliefSource {
                shape: l.id,
                height: p.height,
                profile: saved_profile(p.profile),
                edge: p.edge,
            })
            .collect(),
        margin: p.margin,
        inputs: 0,
    };
    r.inputs = inputs(loops, &r);
    r
}

fn record_of(g: &ShapeGroup) -> Option<&ReliefRecord> {
    match &g.generated {
        Some(Generated::ReliefShapes(r)) => Some(r),
        _ => None,
    }
}

impl DynGenerator for Reliefs {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &DESCRIPTOR
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        // the relief is the project's: only a record in the drawing builds it
        if scope != SetScope::Drawing {
            return Vec::new();
        }
        d.groups
            .iter()
            .filter(|g| record_of(g).is_some())
            .map(|g| Instance {
                key: g.id,
                group: Some(g.id),
                owns_relief: true,
                ..Instance::default()
            })
            .collect()
    }

    fn form(&self) -> Option<&'static [FieldSpec]> {
        Some(FIELDS)
    }

    fn stale(&self, d: &ProjectData, scope: SetScope, key: i64) -> Option<String> {
        if scope != SetScope::Drawing {
            return None;
        }
        let r = d.groups.iter().find(|g| g.id == key).and_then(record_of)?;
        (inputs(&sources(d, r), r) != r.inputs).then(|| {
            tr("The shapes it was built from have changed since: rebuild it, or keep it as it is.")
                .to_string()
        })
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        let Some((g, r)) = ctx
            .groups()
            .iter()
            .find(|g| g.id == key)
            .and_then(|g| Some((g, record_of(g)?)))
        else {
            return Ok(RegenPlan::default());
        };
        let mut r = r.clone();
        if let Some(v) = params {
            let p = params_of(v);
            for s in &mut r.sources {
                (s.height, s.profile, s.edge) = (p.height, saved_profile(p.profile), p.edge);
            }
            r.margin = p.margin;
        }
        // the raster is the heavy part and cannot be stopped halfway: a rebuild cancelled before it never starts it, and
        // one cancelled during it stops here
        if ctx.cancelled() {
            return Err(RegenError::Cancelled);
        }
        let (relief, rec) = build(&sources(ctx.data, &r), &r).map_err(|e| {
            RegenError::Unfit(tr_f(
                "The relief cannot be rebuilt: {why} It stays as it was.",
                &[("why", &e)],
            ))
        })?;
        if ctx.cancelled() {
            return Err(RegenError::Cancelled);
        }
        Ok(RegenPlan {
            relief: Some(relief),
            group: Some(ShapeGroup {
                generated: Some(Generated::ReliefShapes(rec)),
                ..g.clone()
            }),
            ..RegenPlan::default()
        })
    }
}

#[cfg(test)]
mod tests;

//! Texts as a generator (Ext 5i): a placed text (a shape group with `TextSpec`) set again from its settings.
//!
//! - **Along a shape (D3):** a `Flow::Shape` text that names its source (`TextSpec::path_src`) reads that shape, and follows
//!   it whenever it changes: the letters are laid again along the shape as it is now, and `path` becomes that outline. A
//!   source that is gone detaches the text (`model::generated::repair` drops the link; the letters and their copied path
//!   stay). In a Part, the text and its source are both the Part's.
//! - **Edit text (D2):** an explicit run with new words and font ([`FIELDS`]); the letters keep the move, turn and size they
//!   have had since they were set, as the Text tool's Edit text does (`text::relay_group`).
//!
//! The font comes from `Assets` by the name the text records; a font that is not there leaves the letters as they are,
//! with a note. Letters keep their ids, tabs and operations while their number stays; else they are set anew.
use super::{
    Dependency, DynGenerator, GeneratorContext, GeneratorDescriptor, GeneratorId, Instance, Member,
    Mode, RegenError, RegenPlan, SetScope,
};
use crate::generators::FontData;
use crate::i18n::{n_, tr_f};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::settings::{DefaultValue, FieldKind, FieldSpec, Values, When};
use crate::text::{relay_group, shape_path, Flow, RelayFont};
use std::collections::HashMap;

/// The text generator.
pub struct Texts;

/// Its registry entry.
pub static TEXTS: Texts = Texts;

const DESCRIPTOR: GeneratorDescriptor = GeneratorDescriptor {
    id: GeneratorId("text"),
    name: "Text",
    order: 30,
    mode: Mode::Automatic,
};

/// Field keys of Edit text's settings.
pub const CONTENT: &str = "content";
pub const FONT: &str = "font";

/// Edit text's settings: the words and the font (as the Text tool names it). Size, spacing, flow and place stay the text's.
pub const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: CONTENT,
        label: n_("Text"),
        tip: None,
        kind: FieldKind::Text { max_chars: 10_000 },
        default: DefaultValue::Text(""),
        when: When::Always,
    },
    FieldSpec {
        key: FONT,
        label: n_("Font"),
        tip: None,
        kind: FieldKind::Text { max_chars: 200 },
        default: DefaultValue::Text(""),
        when: When::Always,
    },
];

/// Two outlines are the same path (mm, to a micrometre).
fn same_path(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| (p[0] - q[0]).abs() <= 1e-6 && (p[1] - q[1]).abs() <= 1e-6)
}

/// The font a text names, as `relay_group` takes it.
fn relay_font<'a>(data: &'a FontData, label: &'a str) -> RelayFont<'a> {
    match data {
        FontData::Outline { bytes, index } => RelayFont::Outline {
            data: bytes,
            index: *index,
            label,
        },
        FontData::Line(id) => RelayFont::Line { id },
    }
}

/// The shapes of each group of `loops`, in order: one pass, however many groups there are.
pub(super) fn group_members(loops: &[LoopData]) -> HashMap<i64, Vec<ObjectId>> {
    let mut members: HashMap<i64, Vec<ObjectId>> = HashMap::new();
    for l in loops {
        if let Some(g) = l.grp {
            members.entry(g).or_default().push(l.id);
        }
    }
    members
}

fn unfit(why: impl std::fmt::Display) -> RegenError {
    RegenError::Unfit(tr_f(
        "The text cannot be set again: {why} Its letters stay as they were.",
        &[("why", &why)],
    ))
}

fn missing(font: &str) -> RegenError {
    unfit(tr_f(
        "the font \"{font}\" is not available here.",
        &[("font", &font)],
    ))
}

impl DynGenerator for Texts {
    fn descriptor(&self) -> &GeneratorDescriptor {
        &DESCRIPTOR
    }

    fn instances(&self, d: &ProjectData, scope: SetScope) -> Vec<Instance> {
        let (Some(groups), Some(loops)) = (scope.groups(d), scope.loops(d)) else {
            return Vec::new();
        };
        if groups.iter().all(|g| g.text.is_none()) {
            return Vec::new();
        }
        let mut members = group_members(loops);
        groups
            .iter()
            .filter_map(|g| Some((g, g.text.as_ref()?)))
            .map(|(g, spec)| Instance {
                key: g.id,
                dependencies: match (spec.flow, spec.path_src) {
                    (Flow::Shape, Some(src)) => vec![Dependency::Shape(src)],
                    _ => Vec::new(),
                },
                members: members.remove(&g.id).unwrap_or_default(),
                group: Some(g.id),
                ..Instance::default()
            })
            .collect()
    }

    fn form(&self) -> Option<&'static [FieldSpec]> {
        Some(FIELDS)
    }

    fn regenerate(
        &self,
        ctx: &GeneratorContext,
        key: i64,
        params: Option<&Values>,
    ) -> Result<RegenPlan, RegenError> {
        let Some((g, spec)) = ctx
            .groups()
            .iter()
            .find(|g| g.id == key)
            .and_then(|g| Some((g, g.text.as_ref()?)))
        else {
            return Ok(RegenPlan::default());
        };
        let loops = ctx.loops();
        // the shape it follows, as it is now; none when it is not along a shape or the source is not one to follow
        let along = match (spec.flow, spec.path_src) {
            (Flow::Shape, Some(src)) => shape_path(loops, ctx.groups(), src),
            _ => None,
        };
        let moved = along.as_ref().is_some_and(|p| !same_path(p, &spec.path));
        let text = |k: &str| match params.and_then(|v| v.get(k)) {
            Some(crate::settings::FieldValue::Text(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let content = text(CONTENT).unwrap_or_else(|| spec.content.clone());
        let label = text(FONT).unwrap_or_else(|| spec.font.clone());
        if params.is_none() && !moved {
            return Ok(RegenPlan::default());
        }
        let assets = ctx.assets();
        let font = assets.font(&label).ok_or_else(|| missing(&label))?;
        let old_font = assets.font(&spec.font);
        let own: Vec<&LoopData> = loops.iter().filter(|l| l.grp == Some(key)).collect();
        if let (None, Some(was)) = (params, &old_font) {
            // following on its own: only while the letters still are where the text was set along the shape. Moved, turned
            // or edited by hand since, they stay as they are and the text follows no longer
            let here = |path: &[[f64; 2]]| as_set(g, spec, path, &own, relay_font(was, &spec.font));
            // (moved together with the shape, they already are where the shape now puts them)
            if !here(&spec.path) && !along.as_deref().is_some_and(here) {
                let mut plan = RegenPlan::default();
                plan.group = Some(ShapeGroup {
                    text: Some(crate::model::TextSpec {
                        path_src: None,
                        ..spec.clone()
                    }),
                    ..g.clone()
                });
                plan.notes.push(
                    crate::i18n::tr("A text was moved or edited since it was set along its shape: it stays as it is and no longer follows the shape.")
                        .to_string(),
                );
                return Ok(plan);
            }
        }
        // the text alone, with the path it follows now, set again by the Text tool's own rules
        let mut w = ProjectData {
            loops: loops
                .iter()
                .filter(|l| l.grp == Some(key))
                .cloned()
                .collect(),
            groups: vec![ShapeGroup {
                text: Some(crate::model::TextSpec {
                    path: along.unwrap_or_else(|| spec.path.clone()),
                    ..spec.clone()
                }),
                ..g.clone()
            }],
            ..crate::shapes::blank_project().data
        };
        w.sid = ctx.data.sid;
        let old: Vec<LoopData> = w.loops.clone();
        relay_group(
            &mut w,
            key,
            relay_font(&font, &label),
            &content,
            old_font.as_ref().map(|f| relay_font(f, &spec.font)),
        )
        .map_err(unfit)?;
        let mut plan = RegenPlan::default();
        if w.loops.len() == old.len() {
            // as many letters, each in the place of the old one: its outline is new, the shape and what was set on it (its
            // name, start, array, and its own hidden and locked state) stay
            plan.members
                .extend(w.loops.into_iter().zip(&old).map(|(l, was)| {
                    Member::Replace(LoopData {
                        pts: l.pts,
                        c: l.c,
                        rc: l.rc,
                        cr: l.cr,
                        el: l.el,
                        pt: l.pt,
                        cv: None,
                        ..was.clone()
                    })
                }));
        } else {
            plan.members
                .extend(old.iter().map(|l| Member::Remove(l.id)));
            plan.members.extend(w.loops.into_iter().map(|mut l| {
                l.id = crate::ids::ObjectId::NONE;
                Member::Add(l)
            }));
        }
        plan.group = w.groups.into_iter().next();
        Ok(plan)
    }
}

/// How far a letter's point may be from where the text's settings put it and still be as it was set (thousandths of a mm).
const AS_SET: i64 = 20;

/// True when the letters `own` of group `g` still are what its settings `spec` lay along `path`: not moved, turned or edited
/// since. Also true when that cannot be told (the settings no longer set a text).
fn as_set(
    g: &ShapeGroup,
    spec: &crate::model::TextSpec,
    path: &[[f64; 2]],
    own: &[&LoopData],
    font: RelayFont,
) -> bool {
    let mut w = ProjectData {
        loops: own.iter().map(|l| (*l).clone()).collect(),
        groups: vec![ShapeGroup {
            text: Some(crate::model::TextSpec {
                path: path.to_vec(),
                ..spec.clone()
            }),
            ..g.clone()
        }],
        ..crate::shapes::blank_project().data
    };
    // a text sets polylines: a curve shape among its letters was edited by hand
    if own.iter().any(|l| l.is_native()) {
        return false;
    }
    if relay_group(&mut w, g.id, font, &spec.content, None).is_err() {
        return true;
    }
    w.loops.len() == own.len()
        && w.loops.iter().zip(own).all(|(a, b)| {
            a.pts.len() == b.pts.len()
                && a.pts
                    .iter()
                    .zip(&b.pts)
                    .all(|(p, q)| (p - q).abs() <= AS_SET)
        })
}

#[cfg(test)]
mod tests;

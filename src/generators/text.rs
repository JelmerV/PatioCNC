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
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::settings::{DefaultValue, FieldKind, FieldSpec, Values, When};
use crate::text::{relay_group, shape_path, Flow, RelayFont};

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
        groups
            .iter()
            .filter_map(|g| Some((g, g.text.as_ref()?)))
            .map(|(g, spec)| Instance {
                key: g.id,
                dependencies: match (spec.flow, spec.path_src) {
                    (Flow::Shape, Some(src)) => vec![Dependency::Shape(src)],
                    _ => Vec::new(),
                },
                members: loops
                    .iter()
                    .filter(|l| l.grp == Some(g.id))
                    .map(|l| l.id)
                    .collect(),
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
            plan.members
                .extend(w.loops.into_iter().map(Member::Replace));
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

#[cfg(test)]
mod tests;

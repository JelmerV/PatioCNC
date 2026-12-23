//! Setting the text of a group again, with other words or in another font, in its old place.
use super::{
    along_shape, apply_affine, fit_affine, text_loops, with_shadow, Align, Flow, TextStyle,
};
use crate::i18n::tr;
use crate::model::LoopData;
use crate::shapes::S;

/// The font [`relay_group`] sets a text in: an outline font (its file's bytes, the face in it, and the name the text records, as the Text
/// tool lists it), or one of the built-in single-line fonts by its id (see [`crate::linetext::fonts`]).
#[derive(Clone, Copy, Debug)]
pub enum RelayFont<'a> {
    Outline {
        data: &'a [u8],
        index: u32,
        label: &'a str,
    },
    Line {
        id: &'a str,
    },
}

impl RelayFont<'_> {
    /// The name the text's settings record for this font.
    fn label(&self) -> Result<String, String> {
        match self {
            RelayFont::Outline { label, .. } => Ok((*label).to_string()),
            RelayFont::Line { id } => crate::linetext::fonts()
                .into_iter()
                .find(|f| f.0 == *id)
                .map(|f| f.1.to_string())
                .ok_or_else(|| tr("This single-line font is not available.").to_string()),
        }
    }

    /// `text` set with `style` at the origin; along a shape, set straight and bent along `path` as the Text tool does.
    fn lay(
        &self,
        text: &str,
        style: TextStyle,
        path: &[[f64; 2]],
        outside: bool,
    ) -> Result<Vec<LoopData>, String> {
        let set = |style: TextStyle| match self {
            RelayFont::Outline { data, index, .. } => {
                text_loops(data, *index, text, style, [0.0, 0.0], None)
            }
            RelayFont::Line { id } => {
                crate::linetext::line_text_loops(id, text, style, [0.0, 0.0], None)
            }
        };
        if style.flow != Flow::Shape {
            return set(style);
        }
        let flat = set(TextStyle {
            flow: Flow::Straight,
            shadow: [0.0, 0.0],
            ..style
        })?;
        let out = along_shape(
            &flat,
            path,
            style.size_mm,
            style.radius_mm,
            style.arc_deg,
            style.arc_in,
            outside,
        )?;
        Ok(with_shadow(out, style.shadow))
    }
}

/// The outline (mm) of shape `id` as a path to set text along: one closed outline that is not a point or a letter of a text.
/// `loops` and `groups` are one scope's (the drawing's, or a Part's).
pub fn shape_path(
    loops: &[LoopData],
    groups: &[crate::model::ShapeGroup],
    id: crate::ids::ObjectId,
) -> Option<Vec<[f64; 2]>> {
    let l = loops.iter().find(|l| l.id == id)?;
    if !l.closed()
        || crate::shapes::is_point(l)
        || l.grp
            .is_some_and(|g| groups.iter().any(|x| x.id == g && x.text.is_some()))
    {
        return None;
    }
    Some(
        l.pts
            .chunks_exact(2)
            .map(|p| [p[0] as f64 / S, p[1] as f64 / S])
            .collect(),
    )
}

/// The text settings of a group as the style they lay out with.
fn spec_style(spec: &crate::model::TextSpec) -> TextStyle {
    TextStyle {
        size_mm: spec.size,
        spacing_mm: spec.spacing,
        word_spacing_mm: spec.word_spacing,
        kerning: spec.kerning,
        align: spec.align,
        flow: spec.flow,
        radius_mm: spec.radius,
        arc_deg: spec.arc_deg,
        arc_in: spec.arc_in,
        shadow: spec.shadow,
    }
}

/// Sets the text of group `gid` again, with new words in another font, keeping its size, spacing, alignment and flow: the core of the
/// Text tool's "Edit text" for a project without the program open (a generator that rewrites a demonstration project, say).
///
/// Where the new letters go:
/// - along a shape (`Flow::Shape`), along the shape the settings recorded, as the Text tool sets them;
/// - when `old_font` is given and it still draws the group's letters (they were not edited point by point since), the move, turn and
///   size they have had since they were set apply to the new letters too, as "Edit text" does;
/// - otherwise, for straight text only, the new letters' lowest point goes on the old letters' lowest point (the baseline, give or take
///   the overshoot of round letters, for words without descenders), and they keep the old left edge, middle or right edge as the
///   alignment says. Other flows need `old_font`.
///
/// The letters keep the group, the layer, the Edit > Group, the operations and the visibility of the old first letter. When there are as
/// many shapes as before they also keep their ids (and with them any tabs, as "Edit text" does); else the old ones and their tabs go and
/// the new ones get fresh ids, in the old letters' place in the drawing order. The group's name and its settings (`content`, `font`)
/// follow. Nothing changes when an error is returned.
pub fn relay_group(
    d: &mut crate::model::ProjectData,
    gid: i64,
    font: RelayFont,
    content: &str,
    old_font: Option<RelayFont>,
) -> Result<(), String> {
    let spec = d
        .groups
        .iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.text.clone())
        .ok_or_else(|| format!("Group {gid} is not a text."))?;
    let old: Vec<usize> = d
        .loops
        .iter()
        .enumerate()
        .filter(|(_, l)| l.grp == Some(gid))
        .map(|(i, _)| i)
        .collect();
    let first = *old
        .first()
        .ok_or_else(|| format!("Text group {gid} has no letters."))?;
    let style = spec_style(&spec);
    let mut loops = font.lay(content, style, &spec.path, spec.outside)?;
    if loops.is_empty() {
        return Err(tr("This font has none of those letters.").to_string());
    }
    if spec.flow != Flow::Shape {
        let now: Vec<&LoopData> = old.iter().map(|&i| &d.loops[i]).collect();
        let fit = match old_font {
            Some(f) => {
                let was = f.lay(&spec.content, style, &spec.path, spec.outside)?;
                fit_affine(&was, &now).filter(|(_, res)| *res < 0.02)
            }
            None => None,
        };
        match fit {
            Some((a, _)) => apply_affine(&mut loops, &a),
            None if spec.flow == Flow::Straight => {
                let (Some(b_old), Some(b_new)) = (
                    crate::shapes::bbox_many(now.iter().copied()),
                    crate::shapes::bbox_many(loops.iter()),
                ) else {
                    return Err(format!("Text group {gid} has no letters."));
                };
                let dx = match spec.align {
                    Align::Left => b_old[0] - b_new[0],
                    Align::Center => (b_old[0] + b_old[2] - b_new[0] - b_new[2]) / 2.0,
                    Align::Right => b_old[2] - b_new[2],
                };
                // the lowest points meet: for the same words in the same font that is where they were, so doing it twice moves nothing
                let dy = b_old[1] - b_new[1];
                for l in &mut loops {
                    crate::shapes::translate(l, dx, dy);
                }
            }
            None => {
                return Err(format!(
                    "Text group {gid} is not straight: give the font it was set in, so its place can be found."
                ))
            }
        }
    }
    let label = font.label()?;
    let src = &d.loops[first];
    let (ops, lay, ug, hide, lock) = (src.ops.clone(), src.lay, src.ug, src.hide, src.lock);
    for l in &mut loops {
        l.grp = Some(gid);
        l.ops = ops.clone();
        l.lay = lay;
        l.ug = ug;
        l.hide = hide;
        l.lock = lock;
    }
    if loops.len() == old.len() {
        // as many letters: each takes the place and the id of the old one, so tabs and order stay
        for (&i, mut l) in old.iter().zip(loops) {
            l.id = d.loops[i].id;
            l.ops = d.loops[i].ops.clone();
            d.loops[i] = l;
        }
    } else {
        let gone: Vec<crate::ids::ObjectId> = old.iter().map(|&i| d.loops[i].id).collect();
        crate::shapes::tabs_drop(&mut d.ops, &gone);
        for &i in old.iter().rev() {
            d.loops.remove(i);
        }
        for l in &mut loops {
            l.id = crate::ids::ObjectId::NONE;
        }
        d.loops.splice(first..first, loops);
    }
    crate::ids::normalize(d);
    let name: String = content
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(24)
        .collect();
    if let Some(g) = d.groups.iter_mut().find(|g| g.id == gid) {
        g.name = format!("Text: {name}");
        if let Some(t) = g.text.as_mut() {
            t.content = content.to_string();
            t.font = label;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

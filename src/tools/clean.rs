//! Clean up drawing: joins the pieces of broken outlines (curve shapes as curves, native curves CV4b), removes duplicate and
//! empty shapes and, when asked, simplifies outlines (`crate::cleanup`). It works on the selection, or on the whole drawing when nothing is selected, and leaves alone
//! the shapes it may not change: locked, on a hidden layer, or the result of a linked feature. Placed text is never simplified.
use std::collections::{BTreeMap, BTreeSet};

use super::{
    Finish, PlanEdit, Planned, Removed, Scope, ToolContext, ToolDescriptor, ToolId, ToolNote,
    Typed, TypedTool, Unavailable,
};
use crate::cleanup::{self, Options};
use crate::i18n::{n_, tr, tr_n};
use crate::model::ProjectData;
use crate::settings::{DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("clean");

/// Note ids: every shape in reach is locked or hidden; nothing would change; what it does.
pub const NOTHING_IN_REACH: &str = "clean.nothing_in_reach";
pub const NOTHING_TO_CLEAN: &str = "clean.nothing_to_clean";
pub const CLEANED: &str = "clean.cleaned";

/// Field keys of the form.
pub const TOLERANCE: &str = "tolerance";
pub const SIMPLIFY_TOLERANCE: &str = "simplify_tolerance";
pub const JOIN: &str = "join";
pub const DUPLICATES: &str = "duplicates";
pub const TINY: &str = "tiny";
pub const SIMPLIFY: &str = "simplify";

const FIELDS: &[FieldSpec] = &[
    FieldSpec {
        key: TOLERANCE,
        label: n_("Gap tolerance"),
        tip: Some(n_("Ends closer than this are joined")),
        kind: FieldKind::Length {
            min: 0.001,
            max: 5.0,
            speed: 0.005,
            decimals: 3,
        },
        default: DefaultValue::Length(0.05),
        when: When::Always,
    },
    FieldSpec {
        key: JOIN,
        label: n_("Join pieces whose ends meet"),
        tip: Some(n_(
            "Lines and curves drawn as separate pieces become one outline; a ring of pieces closes into a shape",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: DUPLICATES,
        label: n_("Remove duplicate shapes"),
        tip: Some(n_("The same outline drawn twice would be cut twice")),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: TINY,
        label: n_("Remove empty and tiny shapes"),
        tip: Some(n_("Shapes with no length, repeated points")),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: SIMPLIFY,
        label: n_("Simplify outlines"),
        tip: Some(n_(
            "Drops the points that do not change the outline by more than the tolerance: fewer points in imported or traced drawings, a shorter G-code. Corners stay; rectangles, circles and placed text are left alone",
        )),
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(false),
        when: When::Always,
    },
    FieldSpec {
        key: SIMPLIFY_TOLERANCE,
        label: n_("Simplify tolerance"),
        tip: Some(n_("The most an outline may move when Simplify drops points")),
        kind: FieldKind::Length {
            min: 0.001,
            max: 2.0,
            speed: 0.002,
            decimals: 3,
        },
        default: DefaultValue::Length(0.02),
        when: When::Flag {
            key: SIMPLIFY,
            is: true,
        },
    },
];

pub const DESCRIPTOR: ToolDescriptor = ToolDescriptor {
    id: ID,
    name: n_("Clean up drawing…"),
    title: n_("Clean up drawing"),
    help: n_("Rectangles, circles and ellipses are left as they are, and Simplify leaves curved shapes alone. Curves joined to curves stay curves; a curve joined to a polyline becomes part of it. Undo restores everything."),
    needs: n_("The drawing is empty"),
    palette: "duplicates join tidy simplify",
    order: 50,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    scope: Scope::SelectionOrAll,
    points: false,
    button: None,
};

/// Typed parameters: what to clean, and the simplify tolerance when simplifying (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub options: Options,
    pub simplify: Option<f64>,
}

pub struct Clean;

pub static CLEAN: Typed<Clean> = Typed::new();

impl TypedTool for Clean {
    type Params = Params;
    const THROUGH_GROUPS: bool = true;

    fn descriptor() -> &'static ToolDescriptor {
        &DESCRIPTOR
    }

    fn params(v: &Values) -> Result<Params, FieldError> {
        let missing = |k: &str| FieldError::UnknownField(k.to_string());
        let flag = |k: &str| v.flag(k).ok_or_else(|| missing(k));
        let len = |k: &str| v.length(k).ok_or_else(|| missing(k));
        Ok(Params {
            options: Options {
                join: flag(JOIN)?,
                duplicates: flag(DUPLICATES)?,
                tiny: flag(TINY)?,
                tol: len(TOLERANCE)?,
            },
            simplify: if flag(SIMPLIFY)? {
                Some(len(SIMPLIFY_TOLERANCE)?)
            } else {
                None
            },
        })
    }

    fn available(ctx: &ToolContext) -> Result<(), Unavailable> {
        if ctx.data.loops.is_empty() && ctx.data.instances.is_empty() {
            return Err(Unavailable::Needs(DESCRIPTOR.needs));
        }
        match crate::why::in_part(ctx.data, ctx.selection) {
            Some(why) => Err(Unavailable::Refused(why)),
            None => Ok(()),
        }
    }

    fn edits(ctx: &ToolContext, p: &Params) -> Planned {
        edits(ctx, p.options, p.simplify)
    }
}

/// The shapes cleaning works on (list positions): the selection, or every shape when nothing is selected, less those of a
/// locked layer or drawing, those on a hidden layer (what cannot be seen is not tidied) and linked results.
pub fn scope(ctx: &ToolContext) -> BTreeSet<usize> {
    let d = ctx.data;
    ctx.positions(Scope::SelectionOrAll)
        .into_iter()
        .filter(|&i| {
            let l = &d.loops[i];
            !crate::document::loop_locked_ref_in(d, l)
                && !d.shape_hidden(l)
                && crate::why::reshape(d, l).is_none()
        })
        .collect()
}

/// The shapes Simplify may change: `scope` without the letters of placed text (they stay as the font draws them).
pub fn simplify_scope(d: &ProjectData, scope: &BTreeSet<usize>) -> BTreeSet<usize> {
    scope
        .iter()
        .copied()
        .filter(|&i| {
            !d.loops[i]
                .grp
                .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()))
        })
        .collect()
}

/// The edits for cleaning with `o`, simplifying first by `simplify` mm when it is set.
pub fn edits(ctx: &ToolContext, o: Options, simplify: Option<f64>) -> Planned {
    let d = ctx.data;
    let scope = scope(ctx);
    if d.loops.is_empty() {
        // only groups that are left out
        return Planned::nothing(ToolNote::warning(
            NOTHING_TO_CLEAN,
            tr("Nothing to clean up."),
        ));
    }
    if scope.is_empty() {
        return Planned::nothing(ToolNote::warning(
            NOTHING_IN_REACH,
            tr("Nothing to clean up: the shapes are locked or hidden."),
        ));
    }
    let o = Options {
        tol: o.tol.max(1e-4),
        ..o
    };
    // simplify first, while the shapes still have their numbers; joining then works on the simplified outlines
    let mut base = d.loops.clone();
    let simplified = match simplify {
        Some(tol) => cleanup::simplify(&mut base, &simplify_scope(d, &scope), tol.max(1e-4)),
        None => 0,
    };
    // a shape in a group that is not cut is not cut alike either
    let mut alike = d.cut_alike(&base);
    for (n, l) in alike.iter_mut().zip(&base) {
        let not_cut = ctx.groups.is_some_and(|g| g.not_cut(l.id));
        *n = 2 * *n + usize::from(not_cut);
    }
    let (res, removed, rep) = cleanup::clean_alike(&base, &alike, Some(&scope), o);
    let gone: BTreeSet<usize> = removed.iter().copied().collect();
    // the shapes that stay keep their order, so the k-th survivor is the k-th old shape not removed
    let survivors = (0..d.loops.len()).filter(|i| !gone.contains(i));
    let mut edits: Vec<PlanEdit> = survivors
        .zip(&res)
        .filter(|(i, new)| **new != d.loops[*i])
        .map(|(i, new)| PlanEdit::Replace {
            id: d.loops[i].id,
            shape: new.clone(),
        })
        .collect();
    let mut to: BTreeMap<usize, Removed> = BTreeMap::new();
    to.extend((rep.into.iter()).map(|(i, j)| (*i, Removed::Into(d.loops[*j].id))));
    to.extend((rep.copies.iter()).map(|(i, j)| {
        let id = d.loops[*j].id;
        // one that Clean up may not change is left as it is
        let to = match scope.contains(j) {
            true => Removed::Into(id),
            false => Removed::CopyOf(id),
        };
        (*i, to)
    }));
    edits.extend(removed.iter().map(|i| PlanEdit::Remove {
        id: d.loops[*i].id,
        to: to.get(i).copied().unwrap_or(Removed::Gone),
    }));
    if edits.is_empty() && simplified == 0 && rep.closed == 0 && rep.joined == 0 {
        return Planned::nothing(ToolNote::warning(
            NOTHING_TO_CLEAN,
            tr("Nothing to clean up."),
        ));
    }
    let note = ToolNote::info(
        CLEANED,
        cleaned_message(
            rep.joined,
            rep.closed,
            rep.duplicates,
            rep.tiny,
            simplified,
            rep.open_left,
        ),
    );
    Planned {
        // curves joined to a polyline: named afterwards, with Undo (CVD4); a curve in the joined path's place is named as replaced
        to_polyline: rep.to_polyline.iter().map(|&i| d.loops[i].id).collect(),
        ..Planned::keep(edits, vec![note])
    }
}

/// What Clean up reports: "Joined 2 pieces, removed 1 duplicate." and the open contours left.
pub(crate) fn cleaned_message(
    joined: usize,
    closed: usize,
    duplicates: usize,
    tiny: usize,
    simplified: usize,
    open_left: usize,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if joined > 0 {
        parts.push(tr_n(joined as u64, "joined {n} piece", "joined {n} pieces"));
    }
    if closed > 0 {
        parts.push(tr_n(
            closed as u64,
            "closed {n} outline",
            "closed {n} outlines",
        ));
    }
    if duplicates > 0 {
        parts.push(tr_n(
            duplicates as u64,
            "removed {n} duplicate",
            "removed {n} duplicates",
        ));
    }
    if tiny > 0 {
        parts.push(tr_n(
            tiny as u64,
            "removed {n} empty shape",
            "removed {n} empty shapes",
        ));
    }
    if simplified > 0 {
        parts.push(tr_n(
            simplified as u64,
            "simplified outlines ({n} point removed)",
            "simplified outlines ({n} points removed)",
        ));
    }
    let mut m = parts.join(", ");
    if let Some(c) = m.chars().next() {
        m = c.to_uppercase().collect::<String>() + &m[c.len_utf8()..];
    }
    m.push('.');
    if open_left > 0 {
        m.push(' ');
        m.push_str(&tr_n(
            open_left as u64,
            "{n} open contour left.",
            "{n} open contours left.",
        ));
    }
    m
}

//! Clean up drawing: joins the pieces of broken outlines, removes duplicate and empty shapes and, when asked, simplifies
//! outlines (`crate::cleanup`). It works on the selection, or on the whole drawing when nothing is selected, and leaves alone
//! the shapes it may not change: locked, on a hidden layer, or the result of a linked feature. Placed text is never simplified.
use std::collections::BTreeSet;

use super::{
    Finish, PlanEdit, Planned, Scope, ToolContext, ToolDescriptor, ToolId, ToolNote, Typed,
    TypedTool, Unavailable,
};
use crate::cleanup::{self, Options};
use crate::i18n::n_;
use crate::model::ProjectData;
use crate::settings::{DefaultValue, FieldError, FieldKind, FieldSpec, Values, When};
use crate::workflow::StepOf;

pub const ID: ToolId = ToolId("clean");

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
    help: n_("Rectangles, circles and ellipses are left as they are. Undo restores everything."),
    needs: n_("The drawing is empty"),
    palette: "duplicates join tidy simplify",
    order: 50,
    step: StepOf::Design,
    shortcut: None,
    fields: FIELDS,
    finish: Finish::Repeat,
    apply: n_("Clean up"),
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
        if ctx.data.loops.is_empty() {
            return Err(Unavailable::Needs(DESCRIPTOR.needs));
        }
        Ok(())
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
    if scope.is_empty() {
        return Planned::nothing(ToolNote::NothingInReach);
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
    let (res, removed, rep) = cleanup::clean(&base, Some(&scope), o);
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
    edits.extend(
        removed
            .iter()
            .map(|&i| PlanEdit::Remove { id: d.loops[i].id }),
    );
    if edits.is_empty() && simplified == 0 && rep.closed == 0 && rep.joined == 0 {
        return Planned::nothing(ToolNote::NothingToClean);
    }
    Planned::keep(
        edits,
        vec![ToolNote::Cleaned {
            joined: rep.joined,
            closed: rep.closed,
            duplicates: rep.duplicates,
            tiny: rep.tiny,
            simplified,
            open_left: rep.open_left,
        }],
    )
}

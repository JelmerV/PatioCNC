//! Editing several operations at once: which settings the selected operations share, the value they share or "Mixed" when their values
//! differ, and setting one value on all of them. The Operations panel shows the card; what applies to which kind and how a value is read
//! and written are decided here.
use crate::ids::OperationId;
use crate::model::{OpParams, ProjectData, Tool};
use crate::modes::CutDir;
use crate::opkind::{edit, OpKind, Setting};
use crate::settings::{FieldContext, FieldError, FieldKind, FieldValue};

/// The value of a setting across the selected operations.
#[derive(Clone, Debug, PartialEq)]
pub enum Shared<T> {
    /// Every selected operation has this value.
    Same(T),
    /// They differ; each operation's own value, by operation id, in list order.
    Mixed(Vec<(OperationId, T)>),
}

impl<T> Shared<T> {
    pub fn is_mixed(&self) -> bool {
        matches!(self, Shared::Mixed(_))
    }
    /// The common value, or the first operation's when they differ.
    pub fn first(&self) -> &T {
        match self {
            Shared::Same(v) => v,
            Shared::Mixed(v) => &v[0].1,
        }
    }
}

/// A setting the multi-operation card can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Tool,
    Depth,
    PassDepth,
    Direction,
    Ramp,
    Tabs,
    Helix,
    Air,
}

impl Field {
    pub const ALL: [Field; 8] = [
        Field::Tool,
        Field::Depth,
        Field::PassDepth,
        Field::Direction,
        Field::Ramp,
        Field::Tabs,
        Field::Helix,
        Field::Air,
    ];
    /// The operation card's setting this field edits: its limits, checks and follow-ups are that setting's
    /// ([`Setting::field_kind`], [`edit::set`]).
    pub fn setting(self) -> Setting {
        match self {
            Field::Tool => Setting::Tool,
            Field::Depth => Setting::Depth,
            Field::PassDepth => Setting::PassDepth,
            Field::Direction => Setting::Dir,
            Field::Ramp => Setting::Ramp,
            Field::Tabs => Setting::Tabs,
            Field::Helix => Setting::Helix,
            Field::Air => Setting::Air,
        }
    }
    /// The card can offer this field for an operation of this kind: the operation card's table has its setting for the kind and
    /// does not grey it out for every operation of it (`opkind::settings`, `opkind::why_off`; model plan M19), except the depth of a relief (it follows the model until typed), a photo (how deep
    /// the darkest point goes) and a drawing (how far the pen presses), which mean something else than a cut's depth.
    pub fn applies(self, kind: OpKind) -> bool {
        table().contains(&(kind, self))
    }
}

/// Every kind with each field its card can offer ([`Field::applies`]). Worked out once: neither the card table nor what greys a
/// row for a whole kind changes while the program runs.
fn table() -> &'static [(OpKind, Field)] {
    static TABLE: std::sync::OnceLock<Vec<(OpKind, Field)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        // greyed out for the kind itself (a drill has no cut direction), judged on a new operation's settings: what greys a row
        // only for one operation (a lead-in turns off the ramp) does not take the field away from the others
        let fresh = crate::shapes::default_op_params("");
        let mut out = Vec::new();
        for kind in OpKind::ALL {
            let rows = crate::opkind::settings(kind);
            for f in Field::ALL {
                let unlike = f == Field::Depth
                    && matches!(
                        kind,
                        OpKind::Relief | OpKind::Photo | OpKind::Draw | OpKind::Chamfer
                    );
                if !unlike
                    && rows.contains(&f.setting())
                    && crate::opkind::why_off(kind, f.setting(), &fresh).is_none()
                {
                    out.push((kind, f));
                }
            }
        }
        out
    })
}

/// The settings every one of these operations has: those its kind can be offered ([`Field::applies`]) and its own card shows
/// with the operation's settings ([`crate::opkind::shows`]: a relief with roughing off has no pass depth, one with finishing off
/// no tool).
pub fn fields(d: &ProjectData, ids: &[OperationId]) -> Vec<Field> {
    let ops: Vec<&OpParams> = d
        .ops
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| &o.p)
        .collect();
    if ops.is_empty() {
        return vec![];
    }
    Field::ALL
        .into_iter()
        .filter(|f| {
            ops.iter()
                .all(|p| f.applies(p.kind) && crate::opkind::shows(p.kind, f.setting(), p))
        })
        .collect()
}

/// A setting's value on each selected operation, as one value or Mixed. `None` when no selected operation exists.
pub fn shared<T: PartialEq + Clone>(
    d: &ProjectData,
    ids: &[OperationId],
    get: impl Fn(&ProjectData, &OpParams) -> T,
) -> Option<Shared<T>> {
    let vals: Vec<(OperationId, T)> = d
        .ops
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| (o.id, get(d, &o.p)))
        .collect();
    let first = vals.first()?.1.clone();
    Some(if vals.iter().all(|(_, v)| *v == first) {
        Shared::Same(first)
    } else {
        Shared::Mixed(vals)
    })
}

/// The pass depth an operation really uses: its own, else its cutter's.
pub fn pass_depth(d: &ProjectData, p: &OpParams) -> f64 {
    match edit::get(p, Setting::PassDepth, &FieldContext { tools: &d.tools }) {
        Some(FieldValue::Length(v)) => v,
        _ => 1.0,
    }
}

/// The field `f` is for every one of these operations: its kind with the limits all of their kinds allow (the highest lower
/// limit and the lowest upper one). `None` when no selected operation exists or the field has no kind of its own.
pub fn limits(d: &ProjectData, ids: &[OperationId], f: Field) -> Option<FieldKind> {
    let mut out: Option<FieldKind> = None;
    for o in d.ops.iter().filter(|o| ids.contains(&o.id)) {
        let k = f.setting().field_kind(o.p.kind).ok()?;
        out = Some(match (out, k) {
            (None, k) => k,
            (
                Some(FieldKind::Length {
                    min,
                    max,
                    speed,
                    decimals,
                }),
                FieldKind::Length {
                    min: lo, max: hi, ..
                },
            ) => FieldKind::Length {
                min: min.max(lo),
                max: max.min(hi),
                speed,
                decimals,
            },
            (Some(k), _) => k,
        });
    }
    out
}

/// Sets `e` on every selected operation ([`Edit::apply`]); an operation that refuses the value keeps its own. True when any of
/// them changed.
pub fn apply(d: &mut ProjectData, ids: &[OperationId], e: &Edit) -> bool {
    let tools = d.tools.clone();
    let ctx = FieldContext { tools: &tools };
    set(d, ids, |p| {
        let _ = e.apply(p, &ctx);
    })
}

/// Changes every selected operation with `f`. True when any of them changed.
pub fn set(d: &mut ProjectData, ids: &[OperationId], f: impl Fn(&mut OpParams)) -> bool {
    let mut changed = false;
    for o in d.ops.iter_mut().filter(|o| ids.contains(&o.id)) {
        let before = o.p.clone();
        f(&mut o.p);
        changed |= o.p != before;
    }
    changed
}

/// One value the multi-operation card sets on every selected operation.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The cutter, by tool id.
    Tool(String),
    /// The depth, typed: it stops following anything else.
    Depth(f64),
    PassDepth(f64),
    /// Conventional (true) or climb cutting.
    Conventional(bool),
    /// One of the on/off settings: [`Field::Ramp`], [`Field::Tabs`], [`Field::Helix`] or [`Field::Air`].
    Flag(Field, bool),
}

impl Edit {
    /// The field and value this edit sets; `None` for a flag on a field that is not on/off.
    pub fn value(&self) -> Option<(Field, FieldValue)> {
        Some(match self {
            Edit::Tool(id) => (Field::Tool, FieldValue::Tool(Some(id.clone()))),
            Edit::Depth(v) => (Field::Depth, FieldValue::Length(*v)),
            Edit::PassDepth(v) => (Field::PassDepth, FieldValue::Length(*v)),
            Edit::Conventional(conv) => {
                let dir = if *conv {
                    CutDir::Conventional
                } else {
                    CutDir::Climb
                };
                (Field::Direction, FieldValue::Choice(dir.wire()))
            }
            Edit::Flag(f @ (Field::Ramp | Field::Tabs | Field::Helix | Field::Air), v) => {
                (*f, FieldValue::Bool(*v))
            }
            Edit::Flag(Field::Tool | Field::Depth | Field::PassDepth | Field::Direction, _) => {
                return None
            }
        })
    }

    /// Writes the value into one operation's settings through the operation card's setter ([`edit::set`]): checked against
    /// the setting's limits for the operation's kind and `ctx.tools`, with the card's follow-up changes and no others (a typed
    /// depth marks `dMan` only on a relief, as on the card; model plan M20). A refused value leaves the operation unchanged.
    pub fn apply(&self, p: &mut OpParams, ctx: &FieldContext) -> Result<edit::Change, FieldError> {
        let Some((f, v)) = self.value() else {
            return Ok(edit::Change::default());
        };
        edit::set(p, f.setting(), v, ctx)
    }
}

/// The cutters that can do every one of these operations: a pen for drawing operations only, a cutter for the others.
pub fn tools_for<'a>(d: &'a ProjectData, ids: &[OperationId]) -> Vec<&'a Tool> {
    let kinds: Vec<OpKind> = d
        .ops
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| o.p.kind)
        .collect();
    let draw = kinds.iter().filter(|k| **k == OpKind::Draw).count();
    if draw > 0 && draw < kinds.len() {
        return vec![];
    }
    d.tools
        .iter()
        .filter(|t| (t.shape == "pen") == (draw > 0))
        .collect()
}

/// Why the selected operations cannot share a cutter, if they cannot.
pub fn tools_note(d: &ProjectData, ids: &[OperationId]) -> Option<&'static str> {
    let kinds: Vec<OpKind> = d
        .ops
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| o.p.kind)
        .collect();
    let draw = kinds.iter().filter(|k| **k == OpKind::Draw).count();
    (draw > 0 && draw < kinds.len()).then_some(crate::i18n::n_(
        "A pen and a cutting tool cannot be shared: select only drawing operations, or none",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    fn project() -> (ProjectData, OperationId, OperationId, OperationId) {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        let (a, b) = (d.ops[0].id, d.ops[1].id);
        d.loops.push(shapes::new_point([10., 10.], None));
        crate::ids::normalize(&mut d);
        let point = d.loops.last().unwrap().id;
        shapes::add_operation(&mut d, &[point].into_iter().collect(), OpKind::Drill);
        (d.clone(), a, b, d.act.unwrap())
    }

    #[test]
    fn equal_values_are_shared_and_different_ones_mixed() {
        let (mut d, a, b, _) = project();
        for o in &mut d.ops {
            o.p.depth = 4.0;
        }
        assert_eq!(shared(&d, &[a, b], |_, p| p.depth), Some(Shared::Same(4.0)));
        d.ops[1].p.depth = 6.0;
        let s = shared(&d, &[a, b], |_, p| p.depth).unwrap();
        assert!(s.is_mixed());
        assert_eq!(s, Shared::Mixed(vec![(a, 4.0), (b, 6.0)]));
        assert_eq!(*s.first(), 4.0);
        assert!(shared(&d, &[], |_, p| p.depth).is_none());
    }

    #[test]
    fn setting_a_value_changes_only_the_selected_operations() {
        let (mut d, a, b, c) = project();
        let before = d.ops.iter().find(|o| o.id == c).unwrap().p.clone();
        assert!(set(&mut d, &[a, b], |p| p.depth = 7.5));
        assert!(d
            .ops
            .iter()
            .filter(|o| o.id == a || o.id == b)
            .all(|o| o.p.depth == 7.5));
        assert_eq!(
            d.ops.iter().find(|o| o.id == c).unwrap().p,
            before,
            "the drill is not selected"
        );
        assert!(
            !set(&mut d, &[a, b], |p| p.depth = 7.5),
            "the same value again changes nothing"
        );
    }

    #[test]
    fn only_the_settings_every_kind_has_are_offered() {
        let (d, a, b, c) = project();
        let kinds: Vec<OpKind> = [a, b]
            .iter()
            .map(|id| d.ops.iter().find(|o| o.id == *id).unwrap().p.kind)
            .collect();
        assert_eq!(kinds, [OpKind::Pocket, OpKind::Outside]);
        let f = fields(&d, &[a, b]);
        assert!(
            f.contains(&Field::Depth)
                && f.contains(&Field::Direction)
                && f.contains(&Field::PassDepth)
        );
        assert!(!f.contains(&Field::Tabs), "a pocket has no holding tabs");
        let f = fields(&d, &[a, b, c]);
        assert_eq!(
            f,
            vec![Field::Tool, Field::Depth, Field::PassDepth, Field::Air],
            "a drill has no direction or ramp; its pass depth is its peck"
        );
        // a bore spirals down in passes, in a direction, but takes no ramp or tabs of its own
        let bore = |f: Field| f.applies(OpKind::Bore);
        assert!(bore(Field::Depth) && bore(Field::PassDepth) && bore(Field::Direction));
        assert!(!bore(Field::Ramp) && !bore(Field::Tabs));
        // a relief's, a photo's and a pen's depth mean something else than a cut's (M19)
        for k in [OpKind::Relief, OpKind::Photo, OpKind::Draw] {
            assert!(!Field::Depth.applies(k), "{k:?}");
        }
        assert!(Field::Depth.applies(OpKind::VCarve) && Field::PassDepth.applies(OpKind::Relief));
    }

    #[test]
    fn the_limits_are_what_every_selected_kind_allows_and_a_refused_value_changes_nothing() {
        let (mut d, a, b, c) = project();
        // a pocket, a profile and a drill all take 0.01 to 1000 mm
        let want = crate::opkind::range(OpKind::Pocket, Setting::Depth);
        match limits(&d, &[a, b, c], Field::Depth) {
            Some(FieldKind::Length { min, max, .. }) => assert_eq!((min, max), want),
            other => panic!("{other:?}"),
        }
        // a pen goes down at most 20 mm: a drawing narrows the depth of every operation edited with it
        d.ops.iter_mut().find(|o| o.id == c).unwrap().p.kind = OpKind::Draw;
        match limits(&d, &[a, c], Field::Depth) {
            Some(FieldKind::Length { min, max, .. }) => assert_eq!((min, max), (0.01, 20.0)),
            other => panic!("{other:?}"),
        }
        assert_eq!(limits(&d, &[], Field::Depth), None);
        let before = d.clone();
        assert!(
            !apply(&mut d, &[a, b], &Edit::PassDepth(0.0)),
            "below the limit"
        );
        assert!(!apply(&mut d, &[a, b], &Edit::Tool("no such tool".into())));
        assert_eq!(d, before);
        assert!(apply(&mut d, &[a, b], &Edit::PassDepth(0.6)));
        assert_eq!(shared(&d, &[a, b], pass_depth), Some(Shared::Same(0.6)));
    }

    #[test]
    fn pass_depth_falls_back_to_the_cutter_and_pens_stay_with_drawing() {
        let (mut d, a, b, _) = project();
        for o in &mut d.ops {
            o.p.pass_depth = None;
        }
        let pd = |d: &ProjectData, id: OperationId| {
            let o = d.ops.iter().find(|o| o.id == id).unwrap();
            pass_depth(d, &o.p)
        };
        assert_eq!(
            pd(&d, a),
            d.tools.iter().find(|t| t.id == d.ops[0].p.tool).unwrap().pd
        );
        assert!(set(&mut d, &[a, b], |p| p.pass_depth = Some(0.8)));
        assert_eq!(shared(&d, &[a, b], pass_depth), Some(Shared::Same(0.8)));
        assert!(tools_for(&d, &[a, b]).iter().all(|t| t.shape != "pen"));
        assert!(tools_note(&d, &[a, b]).is_none());
    }

    #[test]
    fn a_setting_one_selected_operations_card_hides_is_not_offered() {
        let (mut d, a, b, _) = project();
        let relief = |d: &mut ProjectData, r_off: bool, f_off: bool| {
            let p = &mut d.ops.iter_mut().find(|o| o.id == b).unwrap().p;
            (p.kind, p.r_off, p.f_off) = (OpKind::Relief, r_off, f_off);
        };
        relief(&mut d, false, false);
        let f = fields(&d, &[a, b]);
        assert!(f.contains(&Field::PassDepth) && f.contains(&Field::Tool));
        // roughing off: the relief's card has no pass depth row, so the shared card has none either
        relief(&mut d, true, false);
        let f = fields(&d, &[a, b]);
        assert!(!f.contains(&Field::PassDepth) && f.contains(&Field::Tool));
        // finishing off: no finishing tool
        relief(&mut d, false, true);
        let f = fields(&d, &[a, b]);
        assert!(f.contains(&Field::PassDepth) && !f.contains(&Field::Tool));
    }

    #[test]
    fn a_new_operation_of_any_kind_is_offered_every_field_of_its_kind() {
        // the card's own rows take nothing away from what the table offers a kind (model plan M19)
        let (mut d, a, _, _) = project();
        for kind in OpKind::ALL {
            let mut p = shapes::default_op_params(&d.tools[0].id);
            p.kind = kind;
            d.ops.iter_mut().find(|o| o.id == a).unwrap().p = p;
            let want: Vec<Field> = Field::ALL.into_iter().filter(|f| f.applies(kind)).collect();
            assert_eq!(fields(&d, &[a]), want, "{kind:?}");
        }
    }
}

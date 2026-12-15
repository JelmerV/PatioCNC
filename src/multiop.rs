//! Editing several operations at once: which settings the selected operations share, the value they share or "Mixed" when their values
//! differ, and setting one value on all of them. The Operations panel shows the card; what applies to which kind and how a value is read
//! and written are decided here.
use crate::ids::OperationId;
use crate::model::{OpParams, ProjectData, Tool};
use crate::modes::CutDir;
use crate::opkind::OpKind;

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
    /// The setting means the same thing for an operation of this kind.
    pub fn applies(self, kind: OpKind) -> bool {
        let cut = matches!(
            kind,
            OpKind::Outside | OpKind::Inside | OpKind::Online | OpKind::Pocket
        );
        match self {
            Field::Tool => true,
            Field::Depth => {
                cut || matches!(
                    kind,
                    OpKind::Drill | OpKind::Bore | OpKind::Inlay | OpKind::Plug
                )
            }
            Field::PassDepth | Field::Direction => cut || kind == OpKind::Bore,
            Field::Ramp => cut,
            Field::Tabs => matches!(kind, OpKind::Outside | OpKind::Inside),
            Field::Helix => matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Pocket),
            Field::Air => kind != OpKind::Draw,
        }
    }
}

/// The settings every one of these operations has.
pub fn fields(d: &ProjectData, ids: &[OperationId]) -> Vec<Field> {
    let kinds: Vec<OpKind> = d
        .ops
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| o.p.kind)
        .collect();
    if kinds.is_empty() {
        return vec![];
    }
    Field::ALL
        .into_iter()
        .filter(|f| kinds.iter().all(|k| f.applies(*k)))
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
    p.pass_depth
        .or_else(|| d.tools.iter().find(|t| t.id == p.tool).map(|t| t.pd))
        .unwrap_or(1.0)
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
    /// Writes the value into one operation's settings.
    pub fn apply(&self, p: &mut OpParams) {
        match self {
            Edit::Tool(id) => p.tool = id.clone(),
            Edit::Depth(v) => {
                p.depth = *v;
                p.d_man = true;
            }
            Edit::PassDepth(v) => p.pass_depth = Some(*v),
            Edit::Conventional(conv) => {
                let dir = if *conv {
                    CutDir::Conventional
                } else {
                    CutDir::Climb
                };
                p.dir = dir.wire().into()
            }
            Edit::Flag(Field::Ramp, v) => p.ramp = *v,
            Edit::Flag(Field::Tabs, v) => p.tabs = *v,
            Edit::Flag(Field::Helix, v) => p.helix = *v,
            Edit::Flag(Field::Air, v) => p.air = *v,
            Edit::Flag(Field::Tool | Field::Depth | Field::PassDepth | Field::Direction, _) => {}
        }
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
        "A pen and a cutter cannot be shared: select only drawing operations, or none",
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
        let first_id = d.loops[0].id;
        shapes::add_operation(&mut d, &[first_id].into_iter().collect(), OpKind::Drill);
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
            vec![Field::Tool, Field::Depth, Field::Air],
            "a drill has no direction, passes or ramp"
        );
        // a bore spirals down in passes, in a direction, but takes no ramp or tabs of its own
        let bore = |f: Field| f.applies(OpKind::Bore);
        assert!(bore(Field::Depth) && bore(Field::PassDepth) && bore(Field::Direction));
        assert!(!bore(Field::Ramp) && !bore(Field::Tabs));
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
}

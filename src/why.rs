//! Why an action is unavailable, in words the greyed-out control shows on hover: "Select a closed outline", "Choose a compatible
//! cutter", "Nothing to undo yet". Each function returns `None` when the action can be done, else the reason (an untranslated key for
//! `tr`). The window greys a control out exactly when its function here gives a reason, so the two cannot disagree.
use crate::i18n::n_;
use crate::model::ProjectData;
use crate::opkind::OpKind;
use crate::selection::Selection;

pub mod groups;

pub type Reason = Option<&'static str>;

/// The selected shapes: top-level shapes and shapes of Parts (which share the id space).
fn picked<'a>(
    d: &'a ProjectData,
    sel: &'a Selection,
) -> impl Iterator<Item = &'a crate::model::LoopData> + 'a {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .filter(|l| sel.contains(&l.id))
}

/// The shapes an operation added to the selection cuts: the loose ones, those of Parts, and every shape of a placed Part, those of
/// the groups in it included.
fn cuttable<'a>(
    d: &'a ProjectData,
    sel: &'a Selection,
) -> impl Iterator<Item = &'a crate::model::LoopData> + 'a {
    let features = crate::parts::feature_ids(d, sel);
    let of_parts = d.parts.iter().flat_map(|p| p.loops.iter());
    d.loops
        .iter()
        .filter(|l| sel.contains(&l.id))
        .chain(of_parts.filter(move |l| features.contains(&l.id)))
}

fn has_instance(d: &ProjectData, sel: &Selection) -> bool {
    d.instances.iter().any(|i| sel.contains(&i.id))
}

/// The selection holds a placed Part instance (`make_unique`, `break_into_shapes`, Skip cutting).
pub fn instances(d: &ProjectData, sel: &Selection) -> Reason {
    (!has_instance(d, sel)).then_some(n_("Select a group first"))
}

/// Placed Parts, none with a linked inlay whose plug would not go on fitting its pocket.
pub fn break_shapes(d: &ProjectData, sel: &Selection) -> Reason {
    instances(d, sel).or_else(|| {
        let chosen = d.instances.iter().filter(|i| sel.contains(&i.id));
        crate::parts::break_all_refused(d, &chosen.collect::<Vec<_>>())
    })
}

/// Edit part: exactly one instance, and not one locked in the object list (on a locked layer only the shapes there are fixed).
pub fn edit_part(d: &ProjectData, sel: &Selection) -> Reason {
    instances(d, sel)
        .or_else(|| (sel.len() != 1).then_some(n_("Select one group first")))
        .or_else(|| {
            let locked = d.instances.iter().any(|i| i.lock && sel.contains(&i.id));
            locked.then_some(LOCKED)
        })
}

/// Shapes, and no instance among them (a Part holds shapes, not other Parts), and nothing that belongs together only in
/// part (G13).
pub fn make_part(d: &ProjectData, sel: &Selection) -> Reason {
    if has_instance(d, sel) {
        return Some(n_("A part cannot hold another part: select shapes only"));
    }
    crate::parts::split(d, sel)
        .or_else(|| crate::parts::arrayed_inlay(d, sel))
        .or_else(|| editable(d, sel))
}

/// Something is selected.
pub fn selection(d: &ProjectData, sel: &Selection) -> Reason {
    picked(d, sel).next().is_none().then_some(NO_SHAPES)
}

const NO_SHAPES: &str = n_("Select one or more shapes first");

/// The selection can be changed (moved, resized, mirrored, aligned).
pub fn editable(d: &ProjectData, sel: &Selection) -> Reason {
    selection(d, sel)
        .filter(|_| !has_instance(d, sel))
        .or_else(|| crate::locks::selection(d, sel).then_some(LOCKED))
        .or_else(|| linked(d, sel))
        .or_else(|| group_shape(d, sel))
}

/// The selection can be moved, turned, mirrored in place, aligned and nested, all of it together.
pub fn movable(d: &ProjectData, sel: &Selection) -> Reason {
    linked(d, sel).or_else(|| stays(d, sel))
}

/// Something in the selection stays where it is, so no command moves, turns, mirrors or resizes the rest without it.
pub(crate) fn stays(d: &ProjectData, sel: &Selection) -> Reason {
    (crate::locks::selection(d, sel).then_some(LOCKED)).or_else(|| group_shape(d, sel))
}

/// The same for resizing, which a placed Part does not do.
pub(crate) fn keeps_size(d: &ProjectData, sel: &Selection) -> bool {
    has_instance(d, sel) || stays(d, sel).is_some()
}

/// The selection holds a shape of a placed Part (picked in Operations) and no Part it is in: what moves, copies or deletes the
/// selection would leave that shape behind.
pub fn group_shape(d: &ProjectData, sel: &Selection) -> Reason {
    let mut of = (d.parts.iter())
        .filter(|p| p.loops.iter().any(|l| sel.contains(&l.id)))
        .peekable();
    of.peek()?;
    let whole = d.instances.iter().filter(|i| sel.contains(&i.id));
    let whole = crate::nesting::reachable_from(d, whole.map(|i| i.part));
    of.any(|p| !whole.contains(&p.id)).then_some(GROUP_SHAPE)
}

/// How Array and copy repeats the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copies {
    /// A live array of more than one copy.
    Live,
    /// Copies of their own in a grid.
    Grid,
    /// Copies of their own round a circle or along a path.
    Steps,
}

/// Array and copy: with every Part whole, without an inlay in a live array, and without a second plug for the pocket of a linked inlay.
pub fn array(d: &ProjectData, sel: &Selection, how: Copies) -> Reason {
    group_shape(d, sel).or_else(|| match how {
        Copies::Live => groups::repeated_inlay(d, sel),
        Copies::Grid => groups::copies(d, sel),
        Copies::Steps => groups::steps(d, sel),
    })
}

/// Mirror-copy: what can be edited, without a second plug for the pocket of a linked inlay.
pub fn mirror_copy(d: &ProjectData, sel: &Selection) -> Reason {
    second_plug(d, sel).or_else(|| editable(d, sel))
}

/// Copies of the selection would hold a second plug for the pocket of a linked inlay.
pub(crate) fn second_plug(d: &ProjectData, sel: &Selection) -> Reason {
    groups::copies(d, sel)
}

/// The selection holds a placed Part or a shape of one: what changes the outlines of the selected shapes changes only loose ones, and
/// would leave those behind.
pub fn in_part(d: &ProjectData, sel: &Selection) -> Reason {
    (has_instance(d, sel) || group_shape(d, sel).is_some()).then_some(n_(
        "The selection holds a group, and shapes in a group are changed in the group itself: select only loose shapes, or double-click the group in Design",
    ))
}

/// What a locked selection says.
pub const LOCKED: &str =
    n_("The selection is locked: unlock it in the object list, its layer or its imported drawing");

/// What moving or copying a shape of a Part without the Part says.
pub const GROUP_SHAPE: &str = n_(
    "A selected shape is in a group: select the whole group in Design to move, copy or export it, or double-click the group there to change the shape",
);

/// What Edit points says to a click on a shape of a group.
pub const GROUP_POINTS: &str = n_(
    "This shape is in a group, and its points are edited inside it: choose Select, double-click the group to open it, then edit the points there.",
);

/// The selection holds the result of a linked feature without its sources: the result follows them, so it is changed
/// through them or with Edit Feature, not on its own.
pub fn linked(d: &ProjectData, sel: &Selection) -> Reason {
    crate::shapes::linked::held(d, sel).then_some(n_(
        "A linked result follows its sources: select them too, or use Edit Feature.",
    ))
}

/// Nest with turning on: not with a tile fill or a linked inlay plug in the selection. Their results are made again from
/// the turned sources without turning themselves, so they would not land where Nest planned them.
pub fn nest_turning(d: &ProjectData, sel: &Selection) -> Reason {
    crate::shapes::linked::keeps_bearings(d, sel).then_some(n_(
        "A tile fill or a linked inlay does not turn with its sources: nest it with turning off.",
    ))
}

/// Fillet, Combine, Offset and Finger joint reshape every selected shape: not when one is the result of a linked feature,
/// whose outlines come back from its sources at the next refresh (with its sources selected too, as for a move), and not when a
/// placed Part is selected too.
pub fn reshape_selection(d: &ProjectData, sel: &Selection) -> Reason {
    (picked(d, sel).find_map(|l| reshape(d, l))).or_else(|| in_part(d, sel))
}

/// Edit points, Trim and Clean up on one shape: not on the result of a linked feature.
pub fn reshape(d: &ProjectData, l: &crate::model::LoopData) -> Reason {
    crate::shapes::linked::is_result(d, l).then_some(n_(
        "A linked result follows its sources: use Edit Feature to change it.",
    ))
}

/// Edit points on the loose shape `l`, and every command on its nodes and segments: not on the result of a linked feature or a locked
/// shape. A letter, a plate of a box and a part of a fitted set can be edited: its generator sees that it was changed by hand.
pub fn edit_points(d: &ProjectData, l: &crate::model::LoopData) -> Reason {
    reshape(d, l).or_else(|| crate::locks::shape(d, l).then_some(LOCKED))
}

/// The shape `id` has nodes to edit: a loose curve, or a polyline that becomes one with the first edit, which may be changed.
fn editing(d: &ProjectData, id: crate::ids::ObjectId) -> Reason {
    let sel = Selection::from([id]);
    let l = picked(d, &sel).next();
    editable(d, &sel)
        .or_else(|| in_part(d, &sel))
        .or_else(|| edit_points(d, l?))
        .or_else(|| l?.keeps_polyline().map(|e| e.why()))
}

/// Reverse and Convert to polyline (native curves CV2d): a curved shape in the selection, which can be edited.
pub fn curves(d: &ProjectData, sel: &Selection) -> Reason {
    editable(d, sel).or_else(|| in_part(d, sel)).or_else(|| {
        (!picked(d, sel).any(|l| l.is_native())).then_some(n_(
            "Select a curve: this works on curved shapes, not on polylines",
        ))
    })
}

/// [`curves`] with the shapes of groups included.
pub fn curves_in(ctx: &crate::tools::ToolContext) -> Reason {
    in_groups(ctx, curves)
}

/// The shape `l` is one of a text, a box or a fitted set, which is made from its settings: converting it, or typing a value it was drawn
/// with, would be undone or end the set the next time it is made. Says what to do in place of it, for a set in a group too: a text
/// becomes outlines, and a copy of a plate or a part belongs to no set (`commands::modify::duplicate`).
pub fn made_from_settings(d: &ProjectData, l: &crate::model::LoopData) -> Reason {
    use crate::model::generated::Generated;
    let g = l.grp?;
    let set = d.groups.iter().find(|x| x.id == g)?;
    if set.text.is_some() {
        return Some(n_(
            "It is a letter of a text: use To outlines on the text first (in a group, open the group first)",
        ));
    }
    Some(match set.generated.as_ref()? {
        Generated::Box(_) => n_(
            "It is a plate of a box: duplicate it and change the copy (in a group, open the group first)",
        ),
        Generated::FitJoints(_) => n_(
            "It is a part of a fitted set: duplicate it and change the copy (in a group, open the group first)",
        ),
        Generated::ReliefShapes(_) => return None,
    })
}

/// [`made_from_settings`] of every shape of the selection.
fn all_made_from_settings(d: &ProjectData, sel: &Selection) -> Reason {
    let mut why = None;
    for l in picked(d, sel) {
        why = Some(made_from_settings(d, l)?);
    }
    why
}

/// Convert to curve: a shape in the selection, those of groups included, that is no curve yet or is one of straight lines alone.
pub fn to_curve(ctx: &crate::tools::ToolContext) -> Reason {
    in_groups(ctx, |d, sel| {
        editable(d, sel).or_else(|| in_part(d, sel)).or_else(|| {
            if picked(d, sel).any(|l| crate::commands::curves::can_become_curve(d, l)) {
                return None;
            }
            all_made_from_settings(d, sel).or(Some(n_(
                "Select a polyline: the selected shapes are curves already, or cannot become one",
            )))
        })
    })
}

/// Convert to path: a shape in the selection, those of groups included, that keeps the values it was drawn, filleted or fingered with.
pub fn to_path(ctx: &crate::tools::ToolContext) -> Reason {
    in_groups(ctx, |d, sel| {
        editable(d, sel).or_else(|| in_part(d, sel)).or_else(|| {
            let keeps = |l: &crate::model::LoopData| {
                let had = l.primitive().is_some()
                    || !l.is_native()
                        && (crate::shapes::drawn_as(l).is_some()
                            || l.fillet.is_some()
                            || l.fj.is_some());
                had && made_from_settings(d, l).is_none()
            };
            if picked(d, sel).any(keeps) {
                return None;
            }
            all_made_from_settings(d, sel).or(Some(n_(
                "Select a rectangle, ellipse, polygon or star: the selected shapes are plain paths already",
            )))
        })
    })
}

/// `ask` for the selection with the shapes of groups included.
fn in_groups(
    ctx: &crate::tools::ToolContext,
    ask: impl Fn(&ProjectData, &Selection) -> Reason,
) -> Reason {
    match ctx.lifted() {
        None => ask(ctx.data, ctx.selection),
        Some(Err(why)) => Some(why),
        Some(Ok(l)) => ask(&l.data, &l.selection),
    }
}

/// Open or close a curve: one shape selected, a curve or a polyline that can become one.
pub fn curve_close(d: &ProjectData, sel: &Selection) -> Reason {
    if sel.len() > 1 {
        return Some(n_("Select one curve to open or close it"));
    }
    match picked(d, sel).next() {
        Some(l) => editing(d, l.id),
        None => editable(d, sel).or_else(|| in_part(d, sel)),
    }
}

/// Segment kinds (line, arc, curve): the points of a curve being edited (`edited`), with `nodes` of its nodes picked.
pub fn curve_segments(
    d: &ProjectData,
    edited: Option<crate::ids::ObjectId>,
    nodes: usize,
) -> Reason {
    let Some(id) = edited else {
        return Some(n_("Edit the points of a curve (N) and select a node first"));
    };
    editing(d, id).or_else(|| {
        (nodes == 0).then_some(n_(
            "Select a node: the segments on either side of it change",
        ))
    })
}

/// Make corner and Make smooth: the points of a curve being edited, with a node selected.
fn curve_nodes(d: &ProjectData, edited: Option<crate::ids::ObjectId>, nodes: usize) -> Reason {
    let Some(id) = edited else {
        return Some(n_("Edit the points of a curve (N) and select a node first"));
    };
    editing(d, id).or_else(|| (nodes == 0).then_some(n_("Select a node of the curve")))
}

/// Make smooth (native curves CV2d increment 4): a selected node of the edited curve `c` that can be made smooth, or one
/// released by Make corner (`released`), whose handles then turn together again.
pub fn curve_make_smooth(
    d: &ProjectData,
    edited: Option<crate::ids::ObjectId>,
    c: Option<&crate::curve::Contour>,
    nodes: &std::collections::BTreeSet<usize>,
    released: &std::collections::BTreeSet<usize>,
) -> Reason {
    curve_nodes(d, edited, nodes.len()).or_else(|| {
        let Some(c) = c else {
            return Some(n_("Edit the points of a curve (N) and select a node first"));
        };
        let mut first = None;
        for &n in nodes {
            if released.contains(&n) {
                return None;
            }
            match c.with_node_smooth(n) {
                Ok(_) if !c.is_tangent_smooth(n) => return None,
                Ok(_) => {}
                Err(e) => first = first.or(Some(e)),
            }
        }
        Some(
            first.map_or(n_("The selected nodes are smooth already"), |e| {
                curve_edit(&e)
            }),
        )
    })
}

/// Make corner (native curves CV2d increment 4): a selected smooth node of the edited curve `c` that is not released yet;
/// its next handle drag moves that handle alone.
pub fn curve_make_corner(
    d: &ProjectData,
    edited: Option<crate::ids::ObjectId>,
    c: Option<&crate::curve::Contour>,
    nodes: &std::collections::BTreeSet<usize>,
    released: &std::collections::BTreeSet<usize>,
) -> Reason {
    curve_nodes(d, edited, nodes.len()).or_else(|| {
        let Some(c) = c else {
            return Some(n_("Edit the points of a curve (N) and select a node first"));
        };
        let smooth = |n: &&usize| c.is_smooth(**n);
        match nodes.iter().filter(smooth).all(|n| released.contains(n)) {
            true if nodes.iter().any(|n| c.is_smooth(*n)) => Some(n_(
                "The selected nodes are corners already: drag a handle to move it alone",
            )),
            true => Some(n_(
                "Select a smooth node: a corner's handles already move alone",
            )),
            false => None,
        }
    })
}

/// What a refused node or segment edit on a curve says.
pub fn curve_edit(e: &crate::curve::CurveError) -> &'static str {
    use crate::curve::CurveError as E;
    match e {
        E::TooFewNodes => n_("A curve keeps at least two nodes"),
        E::NoArea => n_("A closed curve keeps an area: it needs more nodes than that"),
        E::RadiusTooSmall => {
            n_("The radius must be at least half the distance between the arc's ends")
        }
        E::NeedsSplit { .. } | E::TooMuchWork => {
            n_("The arc is too long to become a curve here: add a node on it first")
        }
        E::BadParam => n_("Too near a node: add the node further along the segment"),
        E::EndNode => n_("An end of an open curve has one side: there is nothing to make smooth"),
        E::NoHandle => n_(
            "Lines and arcs meet at this node: make a segment beside it a curve to give it handles",
        ),
        E::NoDirection => {
            n_("The direction through this node is not defined: drag a handle out first")
        }
        E::OneHandle => n_(
            "A symmetric node needs a curve on both sides: make the line or arc beside it a curve first",
        ),
        E::AlreadyEnd => n_("This node is an end of the curve already: there is nothing to break"),
        E::NotAnEnd => n_("Only the ends of open curves can be joined: select two of them"),
        _ => n_("The curve would not be valid: the edit was not made"),
    }
}

/// Offset: a closed outline or an open path to grow or shrink.
pub fn offset(d: &ProjectData, sel: &Selection) -> Reason {
    selection(d, sel).or_else(|| {
        picked(d, sel)
            .all(|l| l.pt.is_some())
            .then_some(n_("Select an outline: a drill point has nothing to offset"))
    })
}

/// Combine: two or more closed outlines.
pub fn combine(d: &ProjectData, sel: &Selection) -> Reason {
    let closed = picked(d, sel)
        .filter(|l| l.closed() && l.pt.is_none())
        .take(2)
        .count();
    if closed >= 2 {
        None
    } else if closed == 1 {
        Some(n_("Select one more closed outline to combine with"))
    } else {
        Some(n_("Select two or more closed outlines"))
    }
}

/// What joining says of two paths that are not copied by the same live array.
pub(crate) const ONE_ARRAY: &str = n_(
    "One of these paths has copies in a live array and the other has not: flatten the array to join them",
);

/// Join paths: open paths whose ends meet within `tol` mm, in the same operations. Hidden shapes do not count, as Clean up's
/// Join leaves them alone.
pub fn join(d: &ProjectData, sel: &Selection, tol: f64) -> Reason {
    use crate::cleanup::Meeting;
    editable(d, sel)
        .or_else(|| reshape_selection(d, sel))
        .or_else(|| {
            let seen: Vec<_> = picked(d, sel).filter(|l| !d.shape_hidden(l)).collect();
            match crate::cleanup::meeting(d, &seen, tol) {
                Meeting::Joins => None,
                Meeting::OtherOperations => Some(n_(
                    "These paths are in different operations: put them in the same ones to join them",
                )),
                Meeting::LiveArray => Some(ONE_ARRAY),
                Meeting::Apart => Some(n_(
                    "The ends do not meet: move them onto each other, or join across a gap with Clean up drawing",
                )),
                Meeting::NoOpenPath => Some(n_("Select open paths whose ends meet")),
            }
        })
}

/// [`join`] with the shapes of groups included.
pub fn join_in(ctx: &crate::tools::ToolContext, tol: f64) -> Reason {
    match ctx.lifted() {
        None => join(ctx.data, ctx.selection, tol),
        Some(Err(why)) => Some(why),
        Some(Ok(l)) => join(&l.data, &l.selection, tol),
    }
}

/// Fillet and chamfer: an outline with corners.
pub fn corners(d: &ProjectData, sel: &Selection, has_corners: bool) -> Reason {
    selection(d, sel).or_else(|| {
        (!has_corners).then_some(n_(
            "Select an outline with sharp corners (a circle or an ellipse has none)",
        ))
    })
}

/// Finger joints and other tools that need one closed outline.
pub fn closed_outline(d: &ProjectData, sel: &Selection) -> Reason {
    if picked(d, sel).any(|l| l.closed() && l.pt.is_none()) {
        None
    } else {
        Some(n_("Select a closed outline"))
    }
}

/// Placing the tabs of an operation by hand: a tab is held by a shape linked to it. What it cuts because of its layer would have none.
pub fn manual_tabs(p: &crate::model::OpParams) -> Reason {
    let by_layer = !p.layers.is_empty() && p.tab_pts.is_none();
    by_layer.then_some(n_("Not for an operation that cuts whole layers: add its shapes to it, and take the layers off"))
}

/// Undo and redo.
pub fn undo(can: bool) -> Reason {
    (!can).then_some(n_("Nothing to undo yet"))
}
pub fn redo(can: bool) -> Reason {
    (!can).then_some(n_("Nothing to redo: undo something first"))
}
/// The toolbar's drawing undo (`undo`) or redo: like [`undo`] and [`redo`], and when the next drawing step is refused because it
/// changed the rest too while a later change to the rest is still there ([`crate::history::History::blocked`]), says so.
pub fn drawing_step(h: &crate::history::History, undo: bool) -> Reason {
    let s = crate::history::Scope::Drawing;
    if h.blocked(s, undo) {
        return Some(n_("The next drawing step changed the operations too, and later changes depend on it: use the Edit menu"));
    }
    if undo {
        self::undo(h.can_undo(s))
    } else {
        self::redo(h.can_redo(s))
    }
}

/// Export (Ext 5j): no 3D relief operation may carve a relief built from shapes that changed since it was built.
pub fn relief_out_of_date(d: &ProjectData) -> Reason {
    let carved = d.ops.iter().any(|o| o.p.kind == OpKind::Relief);
    let stale =
        carved && crate::commands::regen::shapes_relief(d).is_some_and(|(_, _, why)| why.is_some());
    stale.then_some(n_(
        "The relief was built from shapes that have changed since: rebuild it, or keep it as it is, in its card",
    ))
}

/// Export and the setup sheet: a toolpath that is up to date.
pub fn toolpath(have: bool, stale: bool, error: Option<&str>) -> Reason {
    if error.is_some() {
        Some(n_(
            "The toolpath could not be made: see the message in the status bar",
        ))
    } else if stale {
        Some(n_("The toolpath is still being worked out"))
    } else if !have {
        Some(n_("Nothing to cut yet: select shapes and add an operation"))
    } else {
        None
    }
}

/// Moving an operation up or down the list.
pub fn move_op(index: usize, count: usize, up: bool) -> Reason {
    if up && index == 0 {
        Some(n_("Already the first operation"))
    } else if !up && index + 1 >= count {
        Some(n_("Already the last operation"))
    } else {
        None
    }
}

/// A preset on the selection: shapes, drill points for a drilling preset.
pub fn apply_preset(d: &ProjectData, sel: &Selection, kind: OpKind) -> Reason {
    drill_selection(d, sel, kind).or_else(|| {
        cuttable(d, sel)
            .next()
            .is_none()
            .then_some(n_("Select the shapes first"))
    })
}

/// A new drill assignment must consist entirely of point geometry, including Part features.
pub fn drill_selection(d: &ProjectData, sel: &Selection, kind: OpKind) -> Reason {
    if kind != OpKind::Drill {
        return None;
    }
    drill_members(kind, cuttable(d, sel))
}

pub fn drill_members<'a>(
    kind: OpKind,
    shapes: impl Iterator<Item = &'a crate::model::LoopData>,
) -> Reason {
    let mut selected = shapes.peekable();
    (kind == OpKind::Drill && (selected.peek().is_none() || selected.any(|l| l.pt.is_none())))
        .then_some(DRILL_POINTS)
}

pub const DRILL_POINTS: &str = n_("Select only drill points for a Drill operation.");

/// Adding an operation of `kind` to the selection: the shapes, a model or picture, and a cutter that can do it.
pub fn add_operation(d: &ProjectData, sel: &Selection, kind: OpKind) -> Reason {
    if let Some(reason) = drill_selection(d, sel, kind) {
        return Some(reason);
    }
    match kind {
        OpKind::Relief => {
            if d.relief.is_none() {
                return Some(n_("Import a 3D model first (File > Import 3D model)"));
            }
        }
        OpKind::Photo => {
            if d.relief.is_none() {
                return Some(n_("Import a picture first (File > Import picture)"));
            }
        }
        _ => {
            if cuttable(d, sel).next().is_none() {
                return Some(NO_SHAPES);
            }
            if matches!(kind, OpKind::Pocket | OpKind::Inlay | OpKind::VCarve)
                && !cuttable(d, sel).any(|l| l.closed() && l.pt.is_none())
            {
                return Some(n_(
                    "Select a closed outline: this operation cuts inside one",
                ));
            }
            if kind == OpKind::Inlay {
                if let Some(r) = crate::parts::inlay_refused(d, sel) {
                    return Some(r);
                }
            }
        }
    }
    compatible_cutter(d, kind)
}

/// A cutter in the project that can do an operation of `kind`: a pen for drawing, a flat end mill for boring, anything but a pen
/// for other cutting (the rule `shapes::tool_missing` refuses by; a V-carve with an end mill is allowed and explained by the
/// generator's notes).
pub fn compatible_cutter(d: &ProjectData, kind: OpKind) -> Reason {
    let pen = |t: &crate::model::Tool| t.shape == "pen";
    if kind == OpKind::Draw {
        (!d.tools.iter().any(pen)).then_some(n_(
            "Choose a compatible cutter: add a pen to the tool library",
        ))
    } else if kind == OpKind::Bore {
        (!d.tools.iter().any(|t| kind.tool_fits(t))).then_some(n_(
            "Choose a compatible cutter: Bore needs a flat end mill, add one to the tool library",
        ))
    } else if kind == OpKind::Chamfer {
        (!d.tools.iter().any(|t| kind.tool_fits(t))).then_some(n_(
            "Choose a compatible cutter: Chamfer needs a V-bit, add one to the tool library",
        ))
    } else {
        d.tools.iter().all(pen).then_some(n_(
            "Choose a compatible cutter: the tool list has only pens, add an end mill or a V-bit",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    fn d() -> ProjectData {
        let mut d = crate::load_project(include_str!(
            "../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        d.loops.push(shapes::new_point([5.0, 5.0], None));
        d.loops
            .push(shapes::new_poly(&[[0.0, 0.0], [10.0, 0.0]], false, None).unwrap());
        crate::ids::normalize(&mut d);
        d
    }

    #[test]
    fn the_curve_actions_say_what_to_select() {
        let mut d = d();
        let c = crate::curve::Contour::new([0.0, 0.0])
            .line([10.0, 0.0])
            .line([10.0, 10.0]);
        let mut l = crate::model::LoopData::default();
        l.set_native(c, None).unwrap();
        d.loops.push(l);
        crate::ids::normalize(&mut d);
        let at = |v: &[usize]| -> Selection { v.iter().map(|&i| d.loops[i].id).collect() };
        let (poly, curve) = (d.loops.len() - 2, d.loops.len() - 1);
        assert!(curves(&d, &at(&[poly])).is_some_and(|w| w.starts_with("Select a curve")));
        assert_eq!(curves(&d, &at(&[poly, curve])), None);
        assert_eq!(curve_close(&d, &at(&[curve])), None);
        assert_eq!(
            curve_close(&d, &at(&[poly, curve])),
            Some("Select one curve to open or close it")
        );
        assert!(curve_segments(&d, None, 1).is_some());
        // a polyline becomes a curve with the first edit, unless it would lose something
        assert_eq!(curve_segments(&d, Some(d.loops[poly].id), 1), None);
        assert_eq!(curve_close(&d, &at(&[poly])), None);
        let mut round = d.clone();
        let l = &mut round.loops[poly];
        let square = shapes::new_rect([0.0, 0.0], [30.0, 20.0], 0.0, None);
        let id = l.id;
        *l = shapes::round_corners(&square, shapes::CornerKind::Fillet, 3.0)
            .unwrap()
            .0;
        l.id = id;
        assert!(curve_segments(&round, Some(id), 1).is_some_and(|w| w.starts_with("Its fillet")));
        assert!(curve_segments(&d, Some(d.loops[curve].id), 0)
            .is_some_and(|w| w.starts_with("Select a node")));
        assert_eq!(curve_segments(&d, Some(d.loops[curve].id), 1), None);
        let one = at(&[curve]);
        d.loops[curve].lock = true;
        assert_eq!(curves(&d, &one), Some(LOCKED));
    }

    /// Make smooth and Make corner (CV2d increment 4) say what to select, and why a node cannot be made smooth.
    #[test]
    fn make_smooth_and_make_corner_say_why_not() {
        let mut d = d();
        // node 1 a corner between two cubics, node 2 smooth, node 3 between a cubic and a line, node 4 the open end
        let c = crate::curve::Contour::new([0.0, 0.0])
            .cubic([0.0, 10.0], [7.0, 7.0], [10.0, 0.0])
            .cubic([13.0, 4.0], [17.0, -4.0], [20.0, 0.0])
            .cubic([23.0, 4.0], [27.0, 4.0], [30.0, 0.0])
            .line([40.0, 0.0]);
        let mut l = crate::model::LoopData::default();
        l.set_native(c.clone(), None).unwrap();
        d.loops.push(l);
        crate::ids::normalize(&mut d);
        let id = d.loops.last().map(|l| l.id);
        let s = |v: &[usize]| -> std::collections::BTreeSet<usize> { v.iter().copied().collect() };
        let none = s(&[]);
        let smooth = |v: &[usize], r: &[usize]| curve_make_smooth(&d, id, Some(&c), &s(v), &s(r));
        let corner = |v: &[usize], r: &[usize]| curve_make_corner(&d, id, Some(&c), &s(v), &s(r));
        assert!(curve_make_smooth(&d, None, None, &s(&[1]), &none)
            .is_some_and(|w| w.starts_with("Edit the points")));
        assert_eq!(smooth(&[], &[]), Some("Select a node of the curve"));
        assert_eq!(smooth(&[1], &[]), None);
        assert_eq!(
            smooth(&[2], &[]),
            Some("The selected nodes are smooth already")
        );
        assert_eq!(
            smooth(&[2], &[2]),
            None,
            "a released node turns its handles together again"
        );
        assert_eq!(smooth(&[3], &[]), None);
        assert!(smooth(&[4], &[]).is_some_and(|w| w.starts_with("An end of an open curve")));
        assert_eq!(corner(&[2], &[]), None);
        assert!(corner(&[2], &[2])
            .is_some_and(|w| w.starts_with("The selected nodes are corners already")));
        assert!(corner(&[1, 3], &[]).is_some_and(|w| w.starts_with("Select a smooth node")));
    }

    #[test]
    fn every_reason_names_what_to_select_or_add() {
        let d = d();
        let at = |v: &[usize]| -> Selection { v.iter().map(|&i| d.loops[i].id).collect() };
        assert_eq!(
            selection(&d, &at(&[])),
            Some("Select one or more shapes first")
        );
        assert_eq!(selection(&d, &at(&[0])), None);
        assert_eq!(
            combine(&d, &at(&[0])),
            Some("Select one more closed outline to combine with")
        );
        assert_eq!(
            combine(&d, &at(&[2, 3])),
            Some("Select two or more closed outlines")
        );
        assert_eq!(combine(&d, &at(&[0, 1])), None);
        assert_eq!(
            offset(&d, &at(&[2])),
            Some("Select an outline: a drill point has nothing to offset")
        );
        assert_eq!(
            closed_outline(&d, &at(&[3])),
            Some("Select a closed outline")
        );
        assert_eq!(
            corners(&d, &at(&[0]), false),
            Some("Select an outline with sharp corners (a circle or an ellipse has none)")
        );
        assert_eq!(undo(false), Some("Nothing to undo yet"));
        assert_eq!(move_op(0, 2, true), Some("Already the first operation"));
        assert_eq!(move_op(1, 2, false), Some("Already the last operation"));
        assert_eq!(move_op(0, 2, false), None);
        assert_eq!(
            toolpath(true, true, None),
            Some("The toolpath is still being worked out")
        );
        assert_eq!(
            groups::group(&d, &at(&[0])),
            Some("Select two or more objects to group")
        );
        assert_eq!(
            groups::ungroup(&d, &at(&[0])),
            Some("The selection holds no group")
        );
    }

    #[test]
    fn locked_shapes_and_missing_cutters_are_named() {
        let mut d = d();
        d.loops[0].lock = true;
        let at = |v: &[usize]| -> Selection { v.iter().map(|&i| d.loops[i].id).collect() };
        assert!(editable(&d, &at(&[0, 1]))
            .unwrap()
            .starts_with("The selection is locked"));
        assert_eq!(editable(&d, &at(&[1])), None);
        assert_eq!(add_operation(&d, &at(&[0]), OpKind::Pocket), None);
        assert_eq!(
            add_operation(&d, &at(&[3]), OpKind::Pocket),
            Some("Select a closed outline: this operation cuts inside one")
        );
        assert_eq!(
            add_operation(&d, &at(&[0]), OpKind::Relief),
            Some("Import a 3D model first (File > Import 3D model)")
        );
        d.tools.retain(|t| t.shape == "flat");
        assert_eq!(
            add_operation(&d, &at(&[0]), OpKind::Draw),
            Some("Choose a compatible cutter: add a pen to the tool library")
        );
        assert_eq!(compatible_cutter(&d, OpKind::Outside), None);
        assert_eq!(compatible_cutter(&d, OpKind::Bore), None);
        for t in &mut d.tools {
            t.shape = "vbit".into();
        }
        assert_eq!(
            compatible_cutter(&d, OpKind::Bore),
            Some("Choose a compatible cutter: Bore needs a flat end mill, add one to the tool library")
        );
        assert_eq!(compatible_cutter(&d, OpKind::Pocket), None);
        for t in &mut d.tools {
            t.shape = "pen".into();
        }
        assert_eq!(compatible_cutter(&d, OpKind::Pocket), Some("Choose a compatible cutter: the tool list has only pens, add an end mill or a V-bit"));
        assert_eq!(compatible_cutter(&d, OpKind::Draw), None);
    }
}

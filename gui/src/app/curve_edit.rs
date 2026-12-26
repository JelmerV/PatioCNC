//! Edits of native curve shapes (native curves CV2d, increment 2): the commits of the Edit points session on a curve and the
//! curve actions (segment kinds at the selected nodes, reverse, open or close, convert to polyline). Each goes through a
//! named core command (`commands::curves`); what can run, and why not, is `patiocnc_core::why`.
use super::{App, Level};
use patiocnc_core::commands::curves::{self, CurveCommandError};
use patiocnc_core::commands::join::{self, JoinError};
use patiocnc_core::commands::tools::CommitError;
use patiocnc_core::commands::Outcome;
use patiocnc_core::curve::{Contour, CurveError, Handle, NodeType, SegType};
use patiocnc_core::i18n::{tr, tr_f, tr_nf};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;
use patiocnc_core::why;
use std::rc::Rc;

impl App {
    /// The shape whose nodes are being edited, and its contour: the one a polyline becomes with the first edit, while it still is one
    /// (`curves::shape_to_edit`, decision AD2). `None` for a shape that must stay a polyline: its points are edited.
    pub fn edited_curve(&self) -> Option<(ObjectId, Rc<Contour>)> {
        let id = self.canvas.node_edit?;
        let l = self.doc.data().loops.iter().find(|l| l.id == id)?;
        let mut memo = self.canvas.edited_contour.borrow_mut();
        if let Some((_, c)) = memo.as_ref().filter(|(of, _)| of == l) {
            return c.clone().map(|c| (id, c));
        }
        let c = l.lifted().ok();
        let c = c.and_then(|l| Some(Rc::new(l.native()?.contour().clone())));
        *memo = Some((l.clone(), c.clone()));
        c.map(|c| (id, c))
    }

    /// What a curve command did: its value, or `None` with the reason said in the message bar (a refusal of the document,
    /// such as the point budget, is said by `report_refusal`).
    pub(crate) fn curve_command<T>(
        &mut self,
        r: Result<Outcome<T>, CurveCommandError>,
    ) -> Option<T> {
        match r {
            Ok(o) => self.command(Ok(o)),
            Err(CurveCommandError::Edit(e)) => self.command::<T>(Err(e)),
            Err(CurveCommandError::Curve(e)) => {
                self.say_curve_refusal(&e);
                None
            }
            Err(e) => {
                self.say(
                    Level::Error,
                    tr_f("The curve was not changed: {e}", &[("e", &e)]),
                );
                None
            }
        }
    }

    /// Sets the curve `id` to `c`; `continuous` for a frame of a drag or a typed value (the frames become one undo step).
    /// True when it was set.
    pub fn set_curve(&mut self, id: ObjectId, c: Contour, continuous: bool) -> bool {
        let r = curves::set_contour(&mut self.doc, id, c, continuous);
        self.curve_command(r).is_some()
    }

    /// A node edit of the curve being edited: `edit` makes the new contour from the current one. A refused edit says why.
    /// True when the curve changed.
    pub fn edit_curve(
        &mut self,
        edit: impl FnOnce(&Contour) -> Result<Contour, CurveError>,
    ) -> bool {
        let Some((id, c)) = self.edited_curve() else {
            return false;
        };
        match edit(&c) {
            Ok(n) => self.set_curve(id, n, false),
            Err(e) => {
                self.say_curve_refusal(&e);
                false
            }
        }
    }

    /// Node `n` of the curve being edited goes to the typed position `to` (a frame of one step, as a drag); a position the
    /// curve cannot take is refused and the reason said.
    pub fn type_node(&mut self, n: usize, to: patiocnc_core::curve::Pt) {
        let Some((id, c)) = self.edited_curve() else {
            return;
        };
        match c.with_node(n, to) {
            Ok(m) => {
                self.set_curve(id, m, true);
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// The arc segment `seg` of the curve being edited takes the typed radius `r` (a frame of one step, as a drag); a radius
    /// under half its chord is refused and the reason said.
    pub fn type_arc_radius(&mut self, seg: usize, r: f64) {
        let Some((id, c)) = self.edited_curve() else {
            return;
        };
        match c.with_arc_radius(seg, r) {
            Ok(m) => {
                self.set_curve(id, m, true);
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// Says why a node or segment edit was refused (`why::curve_edit`), once while it is the message shown: a value dragged
    /// past what is allowed is refused every frame.
    pub fn say_curve_refusal(&mut self, e: &CurveError) {
        let m = tr(why::curve_edit(e));
        if self.ui.error.as_deref() != Some(m) {
            self.say(Level::Info, m.into());
        }
    }

    /// Why the segment kinds of the edited curve cannot change now.
    pub fn curve_segments_why(&self) -> Option<String> {
        why::curve_segments(
            self.doc.data(),
            self.canvas.node_edit,
            self.canvas.node_sel.len(),
        )
        .map(|k| tr(k).into())
    }

    /// The segments at the selected nodes of the edited curve become `kind`; the selected nodes stay selected. An arc that
    /// became cubics is said in the message bar, with how far they may lie from it (the deliberate conversion is visible).
    pub fn curve_segments_to(&mut self, kind: SegType) {
        let Some((id, _)) = self.edited_curve() else {
            return;
        };
        let sel = self.canvas.node_sel.clone();
        let r = curves::set_seg_kinds(&mut self.doc, id, &sel, kind);
        if let Some(k) = self.curve_command(r) {
            self.canvas.node_sel = sel.iter().filter_map(|&n| k.remap.node(n)).collect();
            if k.arc_err.is_some() {
                let tol = curves::arc_to_cubic_tolerance(self.doc.data());
                self.say(
                    Level::Info,
                    tr_nf(
                        k.arcs.max(1) as u64,
                        "The arc became curves within {tol} of it. Undo brings the arc back.",
                        "{n} arcs became curves within {tol} of them. Undo brings the arcs back.",
                        &[("tol", &self.fine_len(tol))],
                    ),
                );
            }
        }
    }

    /// The tip of "Segments to curves": what it does, and how far an arc may move (the source share of the job accuracy).
    pub fn curve_cubics_tip(&self) -> String {
        let tol = curves::arc_to_cubic_tolerance(self.doc.data());
        tr_f(
            "The segments at the selected nodes of the curve become curves with handles. An arc becomes curves within {tol} of it (a quarter of the job accuracy).",
            &[("tol", &self.fine_len(tol))],
        )
    }

    /// A small length (a tolerance) in the unit shown, with enough decimals to show it: "0.005 mm", "0.0002 in".
    fn fine_len(&self, mm: f64) -> String {
        fmt_fine_len(self.ui.disp_in, mm)
    }

    /// The selected nodes of the curve being edited stay on the points they were on after a step that is no edit of its nodes. `was` is
    /// the curve before it, and `place` where a place of it is now.
    pub(crate) fn follow_nodes(
        &mut self,
        was: Option<(ObjectId, Rc<Contour>)>,
        place: impl Fn([f64; 2]) -> [f64; 2],
    ) {
        let (Some((id, was)), Some((now_id, now))) = (was, self.edited_curve()) else {
            return;
        };
        if id == now_id && was != now {
            let sel = &self.canvas.node_sel;
            self.canvas.node_sel = patiocnc_core::shapes::nodes_after(&was, &now, sel, &place);
        }
    }

    /// Reverses the curves in the selection; the selected nodes of the edited curve stay on the same points (only when that
    /// curve is in the selection: otherwise it is not reversed and its nodes keep their numbers).
    pub fn reverse_selected_curves(&mut self) {
        let sel = self.doc.selection().clone();
        let remap = self
            .edited_curve()
            .filter(|(id, _)| sel.contains(id) && curves::contour_of(&self.doc, *id).is_some())
            .map(|(_, c)| c.reversed().1);
        let r = curves::reverse_curves(&mut self.doc, &sel);
        if self.curve_command(r).is_some() {
            if let Some(m) = remap {
                self.canvas.node_sel = self
                    .canvas
                    .node_sel
                    .iter()
                    .filter_map(|&k| m.node(k))
                    .collect();
            }
        }
    }

    /// Why the selected nodes cannot be given the type `t` now (`why::curve_node_type`).
    pub fn curve_type_why(&self, t: NodeType) -> Option<String> {
        let c = self.edited_curve().map(|(_, c)| c);
        let sel = &self.canvas.node_sel;
        why::curve_node_type(self.doc.data(), self.canvas.node_edit, c.as_deref(), sel, t)
            .map(|k| tr(k).into())
    }

    /// Gives the selected nodes the type `t`, as one step. The ones that cannot take it stay as they were: the message bar says which
    /// and why, and the drawing marks them.
    pub fn set_curve_type(&mut self, t: NodeType) {
        let Some((id, _)) = self.edited_curve() else {
            return;
        };
        let sel = self.canvas.node_sel.clone();
        let r = curves::set_node_types(&mut self.doc, id, &sel, t);
        let Some(r) = self.curve_command(r).filter(|r| !r.refused.is_empty()) else {
            return;
        };
        let n = r.set as u64;
        let mut said = vec![match t {
            NodeType::Corner => tr_nf(
                n,
                "{n} node is a corner now.",
                "{n} nodes are corners now.",
                &[],
            ),
            NodeType::Smooth => tr_nf(
                n,
                "{n} node is smooth now.",
                "{n} nodes are smooth now.",
                &[],
            ),
            NodeType::Symmetric => tr_nf(
                n,
                "{n} node is symmetric now.",
                "{n} nodes are symmetric now.",
                &[],
            ),
        }];
        // the nodes with the same reason together, each reason once
        let mut by_why: Vec<(&str, Vec<usize>)> = vec![];
        for (n, e) in &r.refused {
            let why = tr(why::curve_edit(e));
            match by_why.iter_mut().find(|(w, _)| *w == why) {
                Some((_, nodes)) => nodes.push(n + 1),
                None => by_why.push((why, vec![n + 1])),
            }
        }
        for (why, nodes) in by_why {
            const NAMED: usize = 5;
            let mut names: Vec<String> = nodes.iter().take(NAMED).map(usize::to_string).collect();
            if nodes.len() > NAMED {
                names.push("\u{2026}".into());
            }
            said.push(tr_nf(
                nodes.len() as u64,
                "Node {nodes} stayed as it was: {why}.",
                "Nodes {nodes} stayed as they were: {why}.",
                &[("nodes", &names.join(", ")), ("why", &why)],
            ));
        }
        self.say(Level::Info, said.join(" "));
        let refused = r.refused.iter().map(|(n, _)| *n).collect();
        self.canvas.refused_nodes = self.edited_curve().map(|(_, c)| (c, sel, refused));
    }

    /// Handle `h` of the segment `seg` of the curve being edited takes the typed length (mm) or angle (degrees), a frame of
    /// one step, as a drag; the node does with it what its type says. A value the curve cannot take is refused and the
    /// reason said.
    pub fn type_handle(&mut self, seg: usize, h: Handle, length: Option<f64>, angle: Option<f64>) {
        let Some((id, c)) = self.edited_curve() else {
            return;
        };
        match c.with_handle_polar(seg, h, length, angle) {
            Ok(m) => {
                self.set_curve(id, m, true);
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// The shape Open or close curve works on, as a selection for `why`: the curve whose nodes are being edited (the
    /// selection can have moved on from it, in the Objects panel say), else the selected shapes.
    fn open_close_target(&self) -> Selection {
        match self.edited_curve() {
            Some((id, _)) => [id].into_iter().collect(),
            None => self.doc.selection().clone(),
        }
    }

    /// Why Open or close curve cannot run now (`why::curve_close`).
    pub fn curve_close_why(&self) -> Option<String> {
        why::curve_close(self.doc.data(), &self.open_close_target()).map(|k| tr(k).into())
    }

    /// Opens the curve being edited, else the selected one, when it is closed (it then ends where it starts), closes it with
    /// a line back to its start when it is open.
    pub fn toggle_curve_closed(&mut self) {
        let Some(id) = self.open_close_target().iter().next().copied() else {
            return;
        };
        let l = curves::shape_to_edit(&self.doc, id).ok();
        let Some(c) = l.as_ref().and_then(|l| Some(l.native()?.contour())) else {
            return;
        };
        match c.with_closed(!c.closed) {
            Ok(n) => {
                self.set_curve(id, n, false);
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// Convert to path: the selected shapes keep their outline and lose the values they were drawn with.
    pub fn selected_shapes_to_paths(&mut self) {
        let sel = self.doc.selection().clone();
        let r = curves::convert_to_paths(&mut self.doc, &sel);
        if let Some(n) = self.curve_command(r) {
            let m = tr_nf(
                n as u64,
                "{n} shape is a plain path now: its outline is the same.",
                "{n} shapes are plain paths now: their outlines are the same.",
                &[],
            );
            self.say(Level::Info, m);
        }
    }

    /// Makes the curves in the selection polylines, on purpose (Undo brings the curves back). Points being edited are let go.
    pub fn selected_curves_to_polylines(&mut self) {
        let sel = self.doc.selection().clone();
        let r = curves::convert_to_polylines(&mut self.doc, &sel);
        if self.curve_command(r).is_some()
            && self.canvas.node_edit.is_some_and(|id| sel.contains(&id))
        {
            self.canvas.leave_node_edit();
        }
    }

    /// Modify > Join paths: the selected open paths whose ends meet become one (`commands::join`). The points being edited
    /// are let go: the path they were on may be longer now, or gone.
    pub fn join_selected_paths(&mut self) {
        match join::join_paths(&mut self.doc) {
            Ok(o) => {
                let changed = o.changed.any();
                let said = self.command(Ok(o)).flatten();
                if changed {
                    self.canvas.node_sel.clear();
                }
                if let Some(m) = said {
                    let level = if changed { Level::Info } else { Level::Warning };
                    self.say(level, m);
                }
            }
            Err(JoinError::Refused(why)) => self.say(Level::Warning, tr(why).into()),
            Err(JoinError::Commit(CommitError::Edit(e))) => {
                self.command::<()>(Err(e));
            }
            // planned from the current document just before, so never stale
            Err(JoinError::Commit(CommitError::Stale)) => {}
        }
    }
}

/// A small length such as a tolerance, in inches when `inches`, with as many decimals as it needs (up to 4 in mm, 5 in
/// inches) and never as a fraction: "0.005 mm", "0.0002 in". `widgets::fmt_len` would round it away.
/// Rounded up at the last decimal shown, so that a tolerance it states is always a true bound (review of #257).
fn fmt_fine_len(inches: bool, mm: f64) -> String {
    let up = |v: f64, d: i32| {
        let k = 10f64.powi(d);
        // a value already on a step (0.005 is 49.999… or 50.000…1 steps) stays on it
        (v * k - 1e-6).ceil() / k
    };
    if inches {
        format!("{} in", crate::widgets::fmt_val(up(mm / 25.4, 5), 5))
    } else {
        format!("{} mm", crate::widgets::fmt_val(up(mm, 4), 4))
    }
}

#[cfg(test)]
mod fine_len_tests {
    #[test]
    fn a_fine_length_is_rounded_up_so_it_stays_a_bound() {
        use super::fmt_fine_len as f;
        assert_eq!(f(false, 0.005), "0.005 mm");
        assert_eq!(f(false, 0.00125), "0.0013 mm");
        assert_eq!(f(false, 0.001325), "0.0014 mm");
        assert_eq!(f(true, 0.005), "0.0002 in");
    }
}

//! Edits of native curve shapes (native curves CV2d, increment 2): the commits of the Edit points session on a curve and the
//! curve actions (segment kinds at the selected nodes, reverse, open or close, convert to polyline). Each goes through a
//! named core command (`commands::curves`); what can run, and why not, is `patiocnc_core::why`.
use super::{App, Level};
use patiocnc_core::commands::curves::{self, CurveCommandError};
use patiocnc_core::commands::Outcome;
use patiocnc_core::curve::{Contour, CurveError, SegType};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::why;

/// How far (mm) the cubics an arc becomes may lie from it: the source share of the default job accuracy.
pub const ARC_TO_CUBIC_MM: f64 = 0.005;

impl App {
    /// The curve whose nodes are being edited, and its contour: the Edit points session on a native shape.
    pub fn edited_curve(&self) -> Option<(ObjectId, &Contour)> {
        let id = self.canvas.node_edit?;
        curves::contour_of(&self.doc, id).map(|c| (id, c))
    }

    /// What a curve command did: its value, or `None` with the reason said in the message bar (a refusal of the document,
    /// such as the point budget, is said by `report_refusal`).
    fn curve_command<T>(&mut self, r: Result<Outcome<T>, CurveCommandError>) -> Option<T> {
        match r {
            Ok(o) => self.command(Ok(o)),
            Err(CurveCommandError::Edit(e)) => self.command::<T>(Err(e)),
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
        match edit(c) {
            Ok(n) => self.set_curve(id, n, false),
            Err(e) => {
                self.say_curve_refusal(&e);
                false
            }
        }
    }

    fn say_curve_refusal(&mut self, e: &CurveError) {
        self.say(Level::Info, tr(why::curve_edit(e)).into());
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

    /// The segments at the selected nodes of the edited curve become `kind`; the selected nodes stay selected.
    pub fn curve_segments_to(&mut self, kind: SegType) {
        let Some((id, c)) = self.edited_curve() else {
            return;
        };
        let sel = self.canvas.node_sel.clone();
        match c.with_seg_kinds(&sel, kind, ARC_TO_CUBIC_MM) {
            Ok((n, remap)) => {
                if self.set_curve(id, n, false) {
                    self.canvas.node_sel = sel.iter().filter_map(|&k| remap.node(k)).collect();
                }
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// Reverses the curves in the selection; the selected nodes of the edited curve stay on the same points.
    pub fn reverse_selected_curves(&mut self) {
        let remap = self.edited_curve().map(|(_, c)| c.reversed().1);
        let sel = self.doc.selection().clone();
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

    /// Opens the selected curve when it is closed (it then ends where it starts), closes it with a line back to its start
    /// when it is open.
    pub fn toggle_curve_closed(&mut self) {
        let Some(&id) = self.doc.selection().iter().next() else {
            return;
        };
        let Some(c) = curves::contour_of(&self.doc, id) else {
            return;
        };
        match c.with_closed(!c.closed) {
            Ok(n) => {
                self.set_curve(id, n, false);
            }
            Err(e) => self.say_curve_refusal(&e),
        }
    }

    /// Makes the curves in the selection polylines, on purpose (Undo brings the curves back). Points being edited are let go.
    pub fn selected_curves_to_polylines(&mut self) {
        let sel = self.doc.selection().clone();
        let r = curves::convert_to_polylines(&mut self.doc, &sel);
        if self.curve_command(r).is_some() {
            self.canvas.node_sel.clear();
        }
    }
}

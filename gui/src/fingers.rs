//! Finger joint dialog: cut tabs or slots into the edges of a selected rectangle, for plates that slot together.
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{n_, tr, tr_f, tr_n};
use patiocnc_core::joints::{self, Edge};
use patiocnc_core::shapes;

pub struct FingerTool {
    pub open: bool,
    /// Bottom, right, top, left.
    pub edges: [Edge; 4],
    pub width: f64,
    pub clearance: f64,
    pub dogbone: bool,
    pub dia: f64,
    pub auto: bool,
    /// How far the dogbones stop short of the slot corners (mm), for a press fit; 0 = full reliefs.
    pub undercut: f64,
}

impl Default for FingerTool {
    fn default() -> Self {
        FingerTool {
            open: false,
            edges: [Edge::Tabs, Edge::Flat, Edge::Flat, Edge::Flat],
            width: 10.0,
            clearance: 0.05,
            dogbone: false,
            dia: 3.175,
            auto: true,
            undercut: 0.0,
        }
    }
}

const NAMES: [&str; 4] = [n_("Bottom"), n_("Right"), n_("Top"), n_("Left")];

impl App {
    /// True when the selection holds a rectangle the fingers can be cut into.
    pub fn selection_has_rect(&self) -> bool {
        self.doc
            .data()
            .loops
            .iter()
            .any(|l| self.doc.selection().contains(&l.id.get()) && l.rc.is_some() && l.closed())
    }

    /// Cuts fingers into the edges of every selected rectangle. The thickness of the material is the stock's.
    #[cfg(test)]
    pub fn finger_selection(
        &mut self,
        edges: [Edge; 4],
        width: f64,
        clearance: f64,
        dogbone: Option<f64>,
    ) -> Option<String> {
        self.finger_selection_with(edges, width, clearance, dogbone, 0.0)
    }

    /// [`Self::finger_selection`] with the dogbones stopping `undercut` mm short of the slot corners, for a press fit.
    pub fn finger_selection_with(
        &mut self,
        edges: [Edge; 4],
        width: f64,
        clearance: f64,
        dogbone: Option<f64>,
        undercut: f64,
    ) -> Option<String> {
        let depth = self.doc.data().stock.t;
        let idx: Vec<usize> = patiocnc_core::ids::positions(self.doc.data(), self.doc.selection())
            .into_iter()
            .filter(|&i| {
                let l = &self.doc.data().loops[i];
                l.rc.is_some() && l.closed()
            })
            .collect();
        if idx.is_empty() {
            return Some(tr("Select a rectangle first.").into());
        }
        if edges.iter().all(|e| *e == Edge::Flat) {
            return Some(tr("Choose Tabs or Slots for at least one edge.").into());
        }
        let mut next_id = self
            .doc
            .data()
            .loops
            .iter()
            .filter_map(|l| l.fj.as_ref().map(|s| s.id))
            .max()
            .unwrap_or(0);
        let mut made: Vec<(usize, Vec<patiocnc_core::model::LoopData>)> = Vec::new();
        let mut dogs = 0;
        for &i in &idx {
            let l = &self.doc.data().loops[i];
            let Some(bx) = shapes::bbox(l) else { continue };
            next_id += 1;
            let spec = patiocnc_core::model::FingerSpec {
                id: next_id,
                edges: edges.map(Edge::code),
                width,
                clearance,
                depth,
                dog: dogbone,
                undercut: (dogbone.is_some() && undercut > 0.0).then_some(undercut),
            };
            let Some((mut ls, n)) = joints::make_fingers(bx, &spec, l.first_operation()) else {
                return Some(tr_f("The fingers do not fit: the rectangle must be more than twice the material thickness ({depth} mm) in both directions.", &[("depth", &depth)]));
            };
            for shape in &mut ls {
                shape.ops = l.ops.clone();
            }
            dogs += n;
            made.push((i, ls));
        }
        if made.is_empty() {
            return None;
        }
        let new_sel = self.edit(Some(patiocnc_core::i18n::tr("Finger joints")), |d| {
            let removed: Vec<usize> = made.iter().map(|(i, _)| *i).collect();
            let new: Vec<_> = made.into_iter().flat_map(|(_, ls)| ls).collect();
            let gone: Vec<u64> = removed
                .iter()
                .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                .map(|id| id.get())
                .collect();
            for &i in removed.iter().rev() {
                d.loops.remove(i);
            }
            shapes::tabs_drop(&mut d.ops, &gone);
            let start = d.loops.len();
            d.loops.extend(new);
            patiocnc_core::ids::normalize(d);
            d.loops[start..].iter().map(|l| l.id.get()).collect()
        });
        self.doc.set_selection(new_sel);
        Some(if dogs > 0 {
            tr_n(
                dogs as u64,
                "Fingers cut, with {n} dogbone.",
                "Fingers cut, with {n} dogbones.",
            )
        } else {
            tr("Fingers cut.").into()
        })
    }
}

impl App {
    /// Cuts the fingers again for the stock's thickness, in every set of shapes made by the Fingers tool that was cut for another one.
    /// Shapes that were changed since (resized, turned, edited) stay as they are and forget their fingers.
    pub fn refit_fingers(&mut self) {
        let t = self.doc.data().stock.t;
        let d = self.doc.data();
        let mut ids: Vec<i64> = d
            .loops
            .iter()
            .filter_map(|l| {
                l.fj.as_ref()
                    .filter(|s| (s.depth - t).abs() > 1e-9)
                    .map(|s| s.id)
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        // an automatic follow-up of a thickness change: it joins the step of that change when it is still open (typing the
        // thickness), otherwise it is a step of its own
        let refit = |d: &mut patiocnc_core::model::ProjectData| {
            let mut msg = None;
            for id in ids {
                let idx: Vec<usize> = (0..d.loops.len())
                    .filter(|&i| d.loops[i].fj.as_ref().is_some_and(|s| s.id == id))
                    .collect();
                let group: Vec<&patiocnc_core::model::LoopData> =
                    idx.iter().map(|&i| &d.loops[i]).collect();
                match joints::refit(&group, t) {
                    joints::Refit::Done(ls) if ls.len() == idx.len() => {
                        for (&i, l) in idx.iter().zip(ls) {
                            let (sid, ops) = (d.loops[i].id, d.loops[i].ops.clone());
                            d.loops[i] = patiocnc_core::model::LoopData { id: sid, ops, ..l };
                        }
                    }
                    joints::Refit::Done(_) | joints::Refit::Stale => {
                        for &i in &idx {
                            d.loops[i].fj = None;
                        }
                    }
                    joints::Refit::Unfit => {
                        msg = Some(tr_f("The fingers do not fit a material {t} mm thick: they stay as they were.", &[("t", &t)]));
                    }
                }
            }
            msg
        };
        let msg = if self.doc.in_continuous() {
            self.edit_continuous(None, refit)
        } else {
            self.edit(None, refit)
        };
        if let Some(m) = msg {
            if self.ui.error.is_none() {
                self.say(crate::app::Level::Warning, m);
            }
        }
    }
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if !app.tools.fingers.open {
        app.canvas.ghost.clear_if("fingers");
        if app
            .tools
            .note
            .as_ref()
            .is_some_and(|(k, _)| *k == "fingers")
        {
            app.tools.note = None;
        }
        return;
    }
    let ft = &app.tools.fingers;
    let dia = crate::corners::cutter_dia(ft.auto, app.sel_cutter_dia(), ft.dia);
    let (edges, width, clearance, dog, under) = (
        ft.edges,
        ft.width,
        ft.clearance,
        ft.dogbone.then_some(dia),
        ft.undercut,
    );
    let key: Vec<u64> = edges
        .iter()
        .map(|e| *e as u64)
        .chain([
            crate::preview::bits(width),
            crate::preview::bits(clearance),
            crate::preview::bits(dog.unwrap_or(0.0)),
            crate::preview::bits(under),
        ])
        .collect();
    app.preview("fingers", &key, move |a| {
        a.finger_selection_with(edges, width, clearance, dog, under)
    });
    let pnote = app
        .canvas
        .ghost
        .note_of("fingers")
        .filter(|_| !app.doc.selection().is_empty())
        .map(String::from);
    let has = app.selection_has_rect();
    let thick = app.doc.data().stock.t;
    let (mut apply, mut close) = (false, false);
    egui::Window::new("Finger joint").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Finger joint", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        if crate::csd::dialog_header_help(ui, tr("Finger joint"), true, |ui| {
            ui.label(tr("Cuts tabs or slots into the edges of the selected rectangle. Give one plate Tabs and the plate it meets Slots on edges of the same length, and they slot together."));
            ui.add_space(4.0);
            ui.label(tr("The fingers are as deep as the stock is thick. The number of fingers is odd, so both ends of an edge match."));
            ui.add_space(4.0);
            ui.label(tr("Dogbones make room in the slot corners for a round cutter."));
        }) { close = true; }
        crate::csd::scroll(ui, 90.0, |ui| {
        ui.label(if app.doc.selection().is_empty() { tr("Select a rectangle first.").to_string() } else if has { tr_f("Depth {t}: the thickness of the stock.", &[("t", &crate::widgets::fmt_len(ui, thick))]) } else { tr("The selection has no rectangle.").to_string() });
        ui.add_space(6.0);
        let lw = [tr("Bottom"), tr("Finger width"), tr("Clearance"), tr("Cutter"), tr("Undercut")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        egui::Grid::new("finger_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            for (k, name) in NAMES.iter().enumerate() {
                crate::toolmgr::rlabel(ui, lw, tr(name));
                let (c, _) = crate::zoomcard::seg3(ui, [tr("Flat"), tr("Tabs"), tr("Slots")], [tr("Leave the edge straight"), tr("Fingers stand out of the edge"), tr("Notches go into the edge")], app.tools.fingers.edges[k] as usize);
                if let Some(i) = c { app.tools.fingers.edges[k] = [Edge::Flat, Edge::Tabs, Edge::Slots][i]; }
                ui.end_row();
            }
            crate::toolmgr::rlabel(ui, lw, tr("Finger width"));
            ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut app.tools.fingers.width, 0.5, 500.0, 0.5, 2, ""); ui.weak(crate::widgets::len_unit(ui)); });
            ui.end_row();
            crate::toolmgr::rlabel(ui, lw, tr("Clearance"));
            ui.horizontal(|ui| { crate::widgets::len(ui, [70.0, 24.0], &mut app.tools.fingers.clearance, 0.0, 2.0, 0.01, 2, "").tip(tr("How much wider a slot is than its tab, for the cutting kerf and a sliding fit")); ui.weak(crate::widgets::len_unit(ui)); });
            ui.end_row();
            if app.tools.fingers.dogbone {
                let (od, tools) = (app.sel_cutter_dia(), app.cutter_choices());
                let c = &mut app.tools.fingers;
                crate::corners::cutter_row(ui, lw, &mut c.dia, &mut c.auto, od, &tools);
                let dia = crate::corners::cutter_dia(c.auto, od, c.dia);
                crate::corners::undercut_row(ui, lw, &mut c.undercut, dia);
            }
        });
        crate::widgets::check(ui, &mut app.tools.fingers.dogbone, tr("Dogbones in the slots")).tip(tr("A small round relief in each slot corner so a round cutter leaves room for the square tab"));
        let mine = app.tools.note.as_ref().filter(|(k, _)| *k == "fingers").map(|(_, m)| m);
        if let Some(n) = pnote.as_ref().or(mine) { crate::msg::line(ui, crate::app::Level::Warning, n); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(has, egui::Button::new(tr("OK"))).on_disabled_hover_text(tr("Select a rectangle")).on_hover_text(tr("Do it and close the window")).clicked() { apply = true; }
            if ui.button(tr("Cancel")).clicked() { close = true; }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::widgets::check(ui, &mut app.canvas.preview_on, tr("Preview")).tip(tr("Show the result in the drawing while you change the values"));
            });
        });
        });
    }));
    if apply {
        let ft = &app.tools.fingers;
        let dia = crate::corners::cutter_dia(ft.auto, app.sel_cutter_dia(), ft.dia);
        let (edges, width, clearance, dog, under) = (
            ft.edges,
            ft.width,
            ft.clearance,
            ft.dogbone.then_some(dia),
            ft.undercut,
        );
        app.canvas.ghost.clear();
        if app.run_tool("fingers", |a| {
            a.finger_selection_with(edges, width, clearance, dog, under)
        }) {
            app.tools.fingers.open = false;
        }
    }
    if close {
        app.tools.fingers.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingers_replace_a_rectangle_and_undo_restores_it() {
        let mut a = App::new(None);
        a.set_up(|d| {
            d.stock.t = 3.0;
            d.loops = vec![shapes::new_rect(
                [0.0, 0.0],
                [60.0, 40.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            )];
            d.ops = vec![patiocnc_core::model::Operation {
                name: String::new(),
                id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
                p: shapes::default_op_params(""),
            }];
            d.oid = 1;
        });
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id.get()].into_iter().collect());
        assert!(a.selection_has_rect());
        let n0 = a.doc.data().loops[0].pts.len();
        let msg = a
            .finger_selection(
                [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
                10.0,
                0.05,
                None,
            )
            .unwrap();
        assert!(msg.contains("Fingers cut"), "{msg}");
        assert!(a.doc.data().loops[0].pts.len() > n0);
        assert_eq!(
            a.doc.data().loops[0].first_operation(),
            patiocnc_core::ids::OperationId::from_wire(1)
        );
        a.do_undo();
        assert_eq!(a.doc.data().loops[0].pts.len(), n0);
        assert_eq!(a.doc.data().loops[0].id, id);
        // slots with dogbones add reliefs
        a.doc.set_selection([id.get()].into_iter().collect());
        let msg = a
            .finger_selection(
                [Edge::Slots, Edge::Flat, Edge::Flat, Edge::Flat],
                10.0,
                0.05,
                Some(3.0),
            )
            .unwrap();
        assert!(msg.contains("dogbone"), "{msg}");
    }

    #[test]
    fn nothing_to_cut_or_no_room_says_so() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.stock.t = 3.0;
        });
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([0.0, 0.0], [60.0, 5.0], 0.0, None),
                shapes::new_circle([5.0, 5.0], 3.0, None),
            ];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        let (r_id, c_id) = (a.doc.data().loops[0].id, a.doc.data().loops[1].id);
        a.doc.set_selection([c_id.get()].into_iter().collect());
        assert!(!a.selection_has_rect());
        assert!(a
            .finger_selection([Edge::Tabs; 4], 10.0, 0.0, None)
            .unwrap()
            .contains("Select a rectangle"));
        a.doc.set_selection([r_id.get()].into_iter().collect());
        assert!(a
            .finger_selection([Edge::Flat; 4], 10.0, 0.0, None)
            .unwrap()
            .contains("at least one edge"));
        assert!(a
            .finger_selection(
                [Edge::Tabs, Edge::Flat, Edge::Flat, Edge::Flat],
                10.0,
                0.0,
                None
            )
            .unwrap()
            .contains("do not fit"));
    }

    fn depth_of(a: &App) -> f64 {
        // how far the tabs of the bottom edge stand out below the rectangle's lower edge
        let b = shapes::bbox_many(a.doc.data().loops.iter()).unwrap();
        20.0 - b[1]
    }

    #[test]
    fn changing_the_stock_thickness_cuts_the_fingers_again() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.stock.t = 3.0;
        });
        a.edit(None, |d| {
            d.loops = vec![shapes::new_rect(
                [10.0, 20.0],
                [70.0, 60.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            )];
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a.doc
            .set_selection([a.doc.data().loops[0].id.get()].into_iter().collect());
        a.finger_selection(
            [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
            10.0,
            0.0,
            Some(3.0),
        );
        let finger_id = a.doc.data().loops[0].id;
        assert!((depth_of(&a) - 3.0).abs() < 1e-6);
        a.edit(None, |d| {
            d.stock.t = 6.0;
        });
        a.refit_fingers();
        assert_eq!(a.doc.data().loops[0].id, finger_id, "refit keeps shape id");
        assert!((depth_of(&a) - 6.0).abs() < 1e-6, "{}", depth_of(&a));
        // the same as cutting them for 6 mm in the first place
        let mut b = App::new(None);
        b.edit(None, |d| {
            d.stock.t = 6.0;
        });
        b.edit(None, |d| {
            d.loops = vec![shapes::new_rect(
                [10.0, 20.0],
                [70.0, 60.0],
                0.0,
                patiocnc_core::ids::OperationId::from_wire(1),
            )];
        });
        b.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        b.doc
            .set_selection([b.doc.data().loops[0].id.get()].into_iter().collect());
        b.finger_selection(
            [Edge::Tabs, Edge::Flat, Edge::Slots, Edge::Flat],
            10.0,
            0.0,
            Some(3.0),
        );
        let pts = |a: &App| {
            a.doc
                .data()
                .loops
                .iter()
                .map(|l| l.pts.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(pts(&a), pts(&b));
        // a shape that was moved follows too; one that was resized is left alone
        a.edit(None, |d| {
            for l in d.loops.iter_mut() {
                for c in l.pts.chunks_exact_mut(2) {
                    c[0] += 5000;
                }
            }
            d.stock.t = 4.0;
        });
        a.refit_fingers();
        assert!((depth_of(&a) - 4.0).abs() < 1e-6);
        a.edit(None, |d| {
            for l in d.loops.iter_mut() {
                for c in l.pts.chunks_exact_mut(2) {
                    c[0] = c[0] * 11 / 10;
                }
            }
        });
        let before = a.doc.data().loops.clone();
        a.edit(None, |d| {
            d.stock.t = 5.0;
        });
        a.refit_fingers();
        assert_eq!(
            a.doc
                .data()
                .loops
                .iter()
                .map(|l| &l.pts)
                .collect::<Vec<_>>(),
            before.iter().map(|l| &l.pts).collect::<Vec<_>>()
        );
        assert!(a.doc.data().loops.iter().all(|l| l.fj.is_none()));
    }
}

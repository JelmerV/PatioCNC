//! Placing holding tabs by hand (started from an operation's card in Operations): a click on the operation's outline adds a tab
//! there, a tab can be dragged along the outline, and a right-click on a tab removes it (anywhere else it is Esc). A Part's tab
//! slides along the Part's shapes, on whichever instance the pointer is, and the Part holds it for every instance. Esc ends the
//! session. A tab always stays on an outline: no grid or object snap applies to it, and the keys cannot turn that off.
use super::{CanvasEvent, Hooks, Session, ToolFrame};
use crate::app::{App, TabRef};
use crate::canvas::tabs::{hovered_tab, nearest_outline, Near, TAB_REACH_PX};
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::OperationId;
use patiocnc_core::{parts, shapes};

pub(super) const SESSION: Session = Session {
    active: |app| app.canvas.tab_edit.is_some(),
    begin,
    end: |app| app.canvas.tab_edit = None,
    allowed: |p| p.tabs,
    // a right-click removes the tab under it, and is Esc only elsewhere (`event`)
    right_click_is_esc: false,
    hooks: Hooks {
        event,
        key: |_, _| {},
        hover: |_, _, _, _| None,
        cursor,
        cancel: |app| app.canvas.tab_edit.take().is_some(),
        preview: |_, _, _, _, _| None,
        // the outline's mark where a click would add a tab is drawn with the operations' tabs (`render`)
        paint: |_, _, _, _| {},
        hint: |_| tr("Click an outline to add a tab \u{b7} right-click removes one"),
    },
};

/// The operation whose tabs are placed, while it still exists and places its tabs by hand.
fn placing(app: &App) -> Option<OperationId> {
    app.canvas.tab_edit.filter(|id| {
        app.doc
            .data()
            .ops
            .iter()
            .any(|o| o.id == *id && o.p.tabs && o.p.tab_pts.is_some())
    })
}

/// An operation that is gone, or no longer places its tabs by hand, ends the session.
fn begin(app: &mut App) {
    if placing(app).is_none() {
        app.canvas.tab_edit = None;
    }
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    let Some(op_id) = placing(app) else { return };
    match e {
        // the tab under the press (egui's press origin, in the view of this frame) is the one dragged
        CanvasEvent::DragStart => {
            if let Some(w) = f.press_at.map(|p| f.view.s2w(p)) {
                app.canvas.tab_drag = hovered_tab(app, op_id, w);
            }
        }
        CanvasEvent::Drag => {
            let (Some(tab), Some(cur)) = (app.canvas.tab_drag, f.pointer) else {
                return;
            };
            match (tab, nearest_outline(app, op_id, cur)) {
                (TabRef::Own(i), Some((Near::Top(id), q, _, _))) => {
                    if let Some(anchor) = shapes::tab_anchor(&app.doc.data().loops, id, q) {
                        let r = patiocnc_core::commands::tabs::drag(&mut app.doc, op_id, i, anchor);
                        app.command(r);
                    }
                }
                // a Part's tab slides along the Part's shapes, on whichever instance the pointer is
                (TabRef::Part { part, index }, Some((Near::Feature { shape, inst }, q, _, _)))
                    if parts::part_of_shape(app.doc.data(), shape)
                        .is_some_and(|p| p.id == part) =>
                {
                    let r = patiocnc_core::commands::tabs::drag_part_tab(
                        &mut app.doc,
                        part,
                        index,
                        shape,
                        inst,
                        q,
                    );
                    app.command(r);
                }
                _ => {}
            }
        }
        CanvasEvent::DragEnd => app.canvas.tab_drag = None,
        CanvasEvent::Click { .. } => {
            let Some(w) = f.hover else { return };
            if hovered_tab(app, op_id, w).is_some() {
                return;
            }
            let Some((near, q, dist, _)) = nearest_outline(app, op_id, w) else {
                return;
            };
            if dist * app.canvas.scale as f64 > TAB_REACH_PX {
                return;
            }
            match near {
                Near::Top(id) => {
                    if let Some(anchor) = shapes::tab_anchor(&app.doc.data().loops, id, q) {
                        let r = patiocnc_core::commands::tabs::add(&mut app.doc, op_id, anchor);
                        app.command(r);
                    }
                }
                Near::Feature { shape, inst } => {
                    let r = patiocnc_core::commands::tabs::add_part_tab(
                        &mut app.doc,
                        op_id,
                        shape,
                        inst,
                        q,
                    );
                    app.command(r);
                }
            }
        }
        CanvasEvent::SecondaryClick => match f.hover.and_then(|w| hovered_tab(app, op_id, w)) {
            Some(TabRef::Own(i)) => {
                let r = patiocnc_core::commands::tabs::remove(&mut app.doc, op_id, i);
                app.command(r);
            }
            Some(TabRef::Part { part, index }) => {
                let r = patiocnc_core::commands::tabs::remove_part_tab(&mut app.doc, part, index);
                app.command(r);
            }
            None => app.ui.esc_request = true, // not on a tab: leave the mode, as Esc does
        },
    }
}

/// A tab dragged: the closed hand. Otherwise over a tab: the open hand; near the outline, where a click adds one: the cross.
fn cursor(app: &App, f: &ToolFrame) -> Option<egui::CursorIcon> {
    let op_id = placing(app)?;
    if app.canvas.tab_drag.is_some() {
        return f.pointer.map(|_| egui::CursorIcon::Grabbing);
    }
    let w = f.hover?;
    if hovered_tab(app, op_id, w).is_some() {
        Some(egui::CursorIcon::Grab)
    } else {
        nearest_outline(app, op_id, w)
            .is_some_and(|n| n.2 * app.canvas.scale as f64 <= TAB_REACH_PX)
            .then_some(egui::CursorIcon::Crosshair)
    }
}

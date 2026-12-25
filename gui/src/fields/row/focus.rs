//! Taking the keyboard focus to a row by its key, from outside the form: the row may be on a form that is only drawn in the next
//! frames (another step, a panel that opens, a section that unfolds).
use eframe::egui::{self, Id, Rect, Response, Ui};
use patiocnc_core::ids::OperationId;

/// How many frames the wish waits for its row before it is dropped: a panel, a section and egui's sizing passes take a few.
const PATIENCE: u64 = 12;

#[derive(Clone)]
struct Want {
    owner: OperationId,
    /// The rows that will do, the best first.
    rows: Vec<Id>,
    until: u64,
    /// Whether the owner's form is the one being drawn.
    here: bool,
    /// The best row drawn so far: its place in `rows`, its control and where that is.
    found: Option<(usize, Id, Rect)>,
    /// That control was on screen when it was last drawn. Focus on one that is scrolled out of sight would move on to the next.
    seen: bool,
}

fn key() -> Id {
    Id::unique("focus_a_row")
}

/// Asks for the focus on the first of the rows made with these keys that the form of `owner` draws.
pub fn want(ctx: &egui::Context, owner: OperationId, rows: &[String]) {
    let want = Want {
        owner,
        rows: rows.iter().map(Id::unique).collect(),
        until: ctx.cumulative_frame_nr() + PATIENCE,
        here: false,
        found: None,
        seen: false,
    };
    ctx.data_mut(|d| d.insert_temp(key(), want));
    ctx.request_repaint();
}

/// Call before the form of `owner` is drawn: moves the focus to the row that was found when it was last drawn.
pub fn begin(ctx: &egui::Context, owner: OperationId) {
    let Some(mut w) = ctx.data(|d| d.get_temp::<Want>(key())) else {
        return;
    };
    let mine = w.owner == owner;
    let late = ctx.cumulative_frame_nr() > w.until;
    if let Some((_, id, _)) = w.found.filter(|_| mine && (w.seen || late)) {
        // before the control is drawn, as Tab does it: a number field opens for typing when it gains the focus
        ctx.memory_mut(|m| m.request_focus(id));
        crate::csd::show_focus(ctx);
    } else if !late {
        w.here = mine;
        ctx.data_mut(|d| d.insert_temp(key(), w));
        return;
    }
    ctx.data_mut(|d| d.remove::<Want>(key()));
}

/// Notes that the row made with `row` drew its control.
pub fn drawn(row: Id, control: &Response) {
    #[cfg(test)]
    (control.ctx).data_mut(|d| d.insert_temp(row.with("focus"), control.rect));
    control.ctx.data_mut(|d| {
        let Some(mut w) = d.get_temp::<Want>(key()).filter(|w| w.here) else {
            return;
        };
        let Some(rank) = w.rows.iter().position(|r| *r == row) else {
            return;
        };
        if w.found.is_none_or(|(best, ..)| rank <= best) {
            w.found = Some((rank, control.id, control.rect));
            d.insert_temp(key(), w);
        }
    });
}

/// Call after the form is drawn, inside its scroll area: scrolls to the row that was found.
pub fn finish(ui: &Ui) {
    let ctx = ui.ctx();
    let Some(mut w) = ctx.data(|d| d.get_temp::<Want>(key())) else {
        return;
    };
    if let Some((_, _, rect)) = w.found.filter(|_| w.here) {
        w.seen = ui.clip_rect().contains_rect(rect);
        if !w.seen {
            let at_once = egui::style::ScrollAnimation::none();
            ui.scroll_to_rect_animation(rect, Some(egui::Align::Center), at_once);
        }
        ctx.data_mut(|d| d.insert_temp(key(), w));
    }
    ctx.request_repaint();
}

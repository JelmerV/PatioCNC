//! `PATIOCNC_POINTER_MM=x,y`: the pointer rests on the drawing at (x, y) mm, for screenshots of what hovering shows (the
//! snap marker of a drawing tool, say). Read once, from `main.rs`'s `raw_input_hook` only (never by `App::new` or a
//! test), and put in every frame as a pointer move to where (x, y) is in the canvas drawn the frame before.
use crate::app::{App, View};
use eframe::egui;
use std::sync::OnceLock;

/// The point `v` names: two finite numbers.
fn point(v: &str) -> Option<[f64; 2]> {
    let n: Vec<f64> = v
        .split(',')
        .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    match n.as_slice() {
        [x, y] => Some([*x, *y]),
        _ => None,
    }
}

/// Moves the pointer to the scene's point, when `PATIOCNC_POINTER_MM` names one. While the view is still settling (the
/// first frames fit the stock) the place moves, so another frame is asked for until it stays put.
pub(crate) fn hook(ctx: &egui::Context, app: &App, raw: &mut egui::RawInput) {
    static AT: OnceLock<Option<[f64; 2]>> = OnceLock::new();
    static LAST: std::sync::Mutex<Option<egui::Pos2>> = std::sync::Mutex::new(None);
    let at = AT.get_or_init(|| {
        std::env::var("PATIOCNC_POINTER_MM")
            .ok()
            .and_then(|v| point(&v))
    });
    let Some(p) = *at else { return };
    let view = View {
        scale: app.canvas.scale,
        offset: app.canvas.offset,
        origin: app.canvas.view_origin,
    };
    let s = view.w2s(p);
    raw.events.push(egui::Event::PointerMoved(s));
    if let Ok(mut last) = LAST.lock() {
        if *last != Some(s) {
            *last = Some(s);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_scene_reads_two_finite_numbers() {
        assert_eq!(point("12.5, -3"), Some([12.5, -3.0]));
        for bad in ["", "1", "1,2,3", "1,x", "1,inf"] {
            assert_eq!(point(bad), None, "{bad}");
        }
    }
}

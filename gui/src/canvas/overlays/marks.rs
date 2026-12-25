//! Markers kept in modules of their own: the cut direction cues (`cutcues`), the start point (`startpt`), the alignment
//! guides of a move (`canvas::draw`), and the frame of the view (`canvas::rulers`).
use super::OverlayFrame;

pub(super) fn cut_cues(f: &OverlayFrame) {
    crate::cutcues::draw(f.painter, &f.frame.view, f.app);
}

/// The start marker goes over the handles and the cutting cues: it is what the pointer grabs first there.
pub(super) fn start_point(f: &OverlayFrame) {
    crate::startpt::draw(
        f.painter,
        &f.frame.view,
        f.app,
        f.app.ui.theme.accent(),
        f.resp.hover_pos(),
    );
}

pub(super) fn alignment(f: &OverlayFrame) {
    crate::canvas::draw::paint_alignment(
        f.ui,
        f.app,
        f.painter,
        &f.frame.view,
        f.frame.input.keys.free(),
    );
}

pub(super) fn axes(f: &OverlayFrame) {
    let fr = f.frame;
    crate::canvas::rulers::draw_axes(
        f.painter,
        &fr.view,
        f.app.canvas.scale,
        (fr.sw, fr.sh),
        fr.zero,
        f.app.ui.theme.dark,
        f.ui,
    );
}

pub(super) fn rulers(f: &OverlayFrame) {
    let fr = f.frame;
    crate::canvas::rulers::draw_rulers(
        f.painter,
        fr.rect,
        &fr.view,
        f.app.canvas.scale,
        fr.zero,
        fr.hover_w,
        f.prep.sel_info.shown_bbox,
        f.app.ui.theme.accent(),
        f.ui,
    );
}

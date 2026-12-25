//! The pen's rows of a Draw operation.
use super::*;
/// A pen's heights (Depth): down at the paper (or a little into it, for a spring-loaded holder) and up a few millimetres between
/// strokes. Returns whether either changed.
pub(in super::super) fn pen_depth_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    lmin: f32,
) -> bool {
    let k = p.kind;
    let unit = len_unit(ui);
    let mut lift = p.lift.unwrap_or(dflt(k, Setting::Lift));
    let lift_set = p.lift.is_some();
    rec(Setting::Depth);
    rec(Setting::Lift);
    let out = card_section("op_pen_z", id, lmin)
        .setting(k, Setting::Depth, tr("Pen down"), &mut p.depth)
        .tip(tr("How far below the stock top the pen goes. 0 puts the tip on the paper; a spring-loaded pen holder can go a little lower to press"))
        .unit(tr_f("{unit} below the paper", &[("unit", &unit)]))
        .setting(k, Setting::Lift, tr("Pen up"), &mut lift)
        .tip(tr("How high the pen lifts between strokes. A small lift saves time; it must clear the paper and anything on it"))
        .unit(tr_f("{unit} above the paper", &[("unit", &unit)]))
        .reset(dflt(k, Setting::Lift))
        .overridden(lift_set)
        .reset_tip(tr("Back to 2 mm"))
        .show(ui);
    let lift_key = Setting::Lift.name();
    if out.reset(&lift_key) {
        p.lift = None;
    } else if out.changed(&lift_key) {
        p.lift = Some(lift);
    }
    out.changed
}

/// How the pen moves (Path): how often, how long it rests, joined gaps and the fill.
pub(in super::super) fn pen_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    let unit = len_unit(ui);
    let mut repeat = p.repeat.map_or(dflt(k, Setting::Repeat), f64::from);
    let mut dwell = p.dwell.unwrap_or(dflt(k, Setting::Dwell));
    let mut join_on = p.join.is_some();
    let mut join = p.join.unwrap_or(dflt(k, Setting::Join));
    let mut fill = p.hatch.is_some();
    let join_kind = Setting::Join.field_kind(k).unwrap_or(FieldKind::Bool);
    let join_w = {
        // the check box lays its words out in the button style (`widgets::check`)
        let text = egui::TextStyle::Button.resolve(ui.style());
        let words = ui
            .painter()
            .layout_no_wrap(tr("under").to_string(), text, egui::Color32::WHITE)
            .size()
            .x;
        ui.spacing().icon_width
            + ui.spacing().icon_spacing
            + words.ceil()
            + GAP * scale(ui)
            + number::need_width(ui, join_kind, join)
    };
    let join_tip = tr("When the next stroke starts this close to where the last one ended, the pen stays down and draws a short line across instead of lifting. Saves time with single-line text and dashed lines; the marks it leaves are as long as the gap");
    let times = tr_n(p.repeat.unwrap_or(1) as u64, "time", "times");
    let has_lines = opkind::shows(k, Setting::HatchLines, p);
    for s in [
        Setting::Repeat,
        Setting::Dwell,
        Setting::Join,
        Setting::Hatch,
    ] {
        rec(s);
    }
    let out = card_section("op_pen", id, lmin)
        .setting(k, Setting::Repeat, tr("Repeat"), &mut repeat)
        .tip(tr("How many times the whole drawing is gone over: a darker, more even line from a thin or dry pen. Passes that do not line up exactly make the line a little wider"))
        .unit(times)
        .setting(k, Setting::Dwell, tr("Pause"), &mut dwell)
        .tip(tr("How long the pen rests on the paper after it goes down, before the line starts: for gel pens and markers whose ink needs a moment to flow, and for a spring-loaded holder to settle. It is added to every stroke, so many strokes take longer"))
        .unit(tr("s after pen down"))
        .custom("join", tr("Join gaps"), join_w, |ui, _| {
            let mut r = widgets::check(ui, &mut join_on, tr("under"));
            ui.add_space(GAP * scale(ui) - ui.spacing().item_spacing.x);
            let w = number::need_width(ui, join_kind, join);
            // the gap's field shows while joining is on (its room is kept); it has the row's help too, the check box is
            // the row's control
            if join_on {
                if number::number(ui, w, join_kind, &mut join).tip(join_tip).changed() {
                    r.mark_changed();
                }
            } else {
                ui.add_space(w);
            }
            r
        })
        .tip(join_tip)
        .unit(unit)
        .check("hatch", tr("Fill closed shapes with lines"), &mut fill)
        .tip(tr("Draws parallel lines across every closed shape, as close together as the pen's line width unless you set it. A shape inside another is left empty"))
        .show(ui);
    if out.changed(Setting::Repeat.name()) {
        let (lo, hi) = opkind::range(k, Setting::Repeat);
        p.repeat = Some(repeat.round().clamp(lo, hi) as u32);
        opkind::on_change(k, Setting::Repeat, p);
    }
    if out.changed(Setting::Dwell.name()) {
        p.dwell = Some(dwell);
        opkind::on_change(k, Setting::Dwell, p);
    }
    if out.changed("join") {
        p.join = match (join_on, p.join.is_some()) {
            (true, true) => Some(join),
            (true, false) => opkind::default(k, Setting::Join),
            (false, _) => None,
        };
    }
    if out.changed("hatch") {
        p.hatch = fill.then(patiocnc_core::model::Hatch::default);
    }
    let mut changed = out.changed;
    let pen_w = tools
        .iter()
        .find(|t| t.id == p.tool)
        .map(|t| t.dia)
        .unwrap_or(0.4);
    if let (true, Some(h)) = (has_lines, p.hatch.as_mut()) {
        rec(Setting::HatchLines);
        let mut gap = h.gap.unwrap_or(pen_w);
        let gap_set = h.gap.is_some();
        let out = card_section("op_hatch", id, lmin)
            .setting(k, Setting::HatchAngle, tr("Angle"), &mut h.angle)
            .tip(tr("Direction of the lines: 0 runs along X, 90 along Y"))
            .setting(k, Setting::HatchGap, tr("Spacing"), &mut gap)
            .tip(tr("Distance between the lines. The pen's own line width makes them just touch; more leaves paper showing (a lighter shade)"))
            .reset(pen_w)
            .overridden(gap_set)
            .reset_tip(tr("Back to the pen's line width"))
            .check("cross", tr("Cross-hatch"), &mut h.cross)
            .tip(tr("A second set of lines at right angles: darker and more even"))
            .check("outline", tr("Outline"), &mut h.outline)
            .tip(tr("Also draw the edge of each shape"))
            .show(ui);
        let gap_key = Setting::HatchGap.name();
        if out.reset(&gap_key) {
            h.gap = None;
        } else if out.changed(&gap_key) {
            h.gap = Some(gap);
        }
        changed |= out.changed;
    }
    if widgets::card_notes(ui) {
        ui.weak(if p.hatch.is_some() {
            tr("Open lines are drawn as they are. The lines of the fill are joined into a zigzag.")
        } else {
            tr("Draws every outline once (an edge two shapes share too). The paper's surface is the stock top: with Z0 at the stock bottom, set the thickness to that of the paper and what lies under it.")
        });
    }
    changed
}

//! The second tool, the plug's gap and the plug's own piece.
use super::*;
/// What the second-tool and piece rows asked for besides their own values.
#[derive(Default)]
pub(in super::super) struct SecondOut {
    pub changed: bool,
    pub open_tools: bool,
    pub piece_act: Option<(OperationId, OperationId, Option<PlugPiece>)>,
}

/// The second tool (Tool): a V-carve's floor, an inlay's flat end mill.
pub(in super::super) fn second_tool_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
) -> SecondOut {
    let (k, tools) = (p.kind, ctx.tools);
    let mut res = SecondOut::default();
    let pw = picker_width(ui, tools);
    rec(Setting::Tool2);
    let shown = tool_name(tools, p.tool2.as_deref(), tr("none"));
    let tool2 = p.tool2.clone();
    let can_clear = opkind::can_clear(k, Setting::Tool2) && tool2.is_some();
    let mut pk = None;
    let mut s = card_section("op_tool2", id, lmin)
        .custom(
            "tool2",
            label_for(k, Setting::Tool2, "Flat"),
            pw,
            |ui, w| {
                picker(
                    ui,
                    ("optool2", id),
                    w,
                    &shown,
                    tool2.as_deref(),
                    ctx,
                    |t| t.shape == "flat",
                    &mut pk,
                )
            },
        )
        .tip(tip_of(k, Setting::Tool2));
    if opkind::can_clear(k, Setting::Tool2) {
        s = s
            .reset(Reset::Clear)
            .overridden(can_clear)
            .reset_tip(tr("No clearing tool: the V-bit cuts the floor too"));
    }
    let out = s.show(ui);
    res.changed = out.changed;
    // (the follow-up, such as a V-carve's flat floor, comes from the core)
    match pk {
        Some(Picked::Tool(t)) => {
            opkind::edit::pick_tool(p, Setting::Tool2, Some(t), tools);
            opkind::on_change(k, Setting::Tool2, p);
            res.changed = true;
        }
        Some(Picked::Manage) => res.open_tools = true,
        None => {}
    }
    if out.reset("tool2") {
        p.tool2 = None;
        opkind::on_change(k, Setting::Tool2, p);
    }
    res
}

/// The V-bit's depth per pass (Depth) of an inlay pocket or a plug. Returns whether it changed.
pub(in super::super) fn vbit_pass_row(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    if !opkind::visible(k, Setting::VbitPass, p, tools) {
        return false;
    }
    let Some(bit) = tools.iter().find(|t| t.id == p.tool) else {
        return false;
    };
    rec(Setting::VbitPass);
    let mut pass = p.inlay_vbit_pass(bit);
    let (lo, hi) = opkind::range(k, Setting::VbitPass);
    let kind = FieldKind::Length {
        min: bit.pd.min(lo),
        max: hi.min(bit.pd),
        speed: 0.25,
        decimals: 2,
    };
    let out = card_section("op_vbit_pass", id, lmin)
        .number("vbit_pass", tr("V-bit pass"), kind, &mut pass)
        .tip(tip_of(k, Setting::VbitPass))
        .reset(bit.pd)
        .overridden(p.v_pass.is_some())
        .reset_tip(tr("Use the tool's pass depth"))
        .show(ui);
    if out.reset("vbit_pass") {
        p.v_pass = None;
    } else if out.changed("vbit_pass") {
        p.v_pass = ((pass - bit.pd).abs() > 1e-9).then_some(pass);
    }
    out.changed
}

/// The room under the plug (Path): how far its top stays above the pocket's floor. Returns whether it changed.
pub(in super::super) fn fit_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    if !opkind::shows(k, Setting::Fit, p) {
        return false;
    }
    rec(Setting::Fit);
    let mut fit = p.fit.unwrap_or(dflt(k, Setting::Fit));
    let out = card_section("op_fit", id, lmin)
        .setting(k, Setting::Fit, tr("Room under plug"), &mut fit)
        .tip(tr("How far the plug's top stays above the pocket's floor. The plug wedges on its sloped walls; the room holds the glue and the ridges the V-bit leaves on the floor. Keep it at 0.2 mm or more."))
        .show(ui);
    if out.changed(Setting::Fit.name()) {
        p.fit = Some(fit);
    }
    if widgets::card_notes(ui) {
        ui.weak(tr("above the pocket's floor, for glue"));
    }
    out.changed
}

/// The plug's own piece (Shapes): cut from a separate piece of stock, and that piece.
pub(in super::super) fn piece_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
) -> SecondOut {
    let k = p.kind;
    let mut res = SecondOut::default();
    if opkind::shows(k, Setting::Piece, p) {
        // the plug can be cut from a piece of its own (a second G-code file, its own work zero)
        rec(Setting::Piece);
        let mut on = p.piece.is_some();
        let out = card_section("op_piece", id, lmin)
            .check("piece", tr("Cut from a separate piece"), &mut on)
            .tip(tr("The plug is cut from its own piece of stock, with its own G-code file and work zero. Use it when the plug is another wood than the pocket's."))
            .show(ui);
        if out.changed {
            res.piece_act = ctx.prev_id.map(|prev| {
                let piece = on.then(|| PlugPiece {
                    same: true,
                    ..patiocnc_core::pieces::default_piece(ctx.main_stock)
                });
                (prev, id, piece)
            });
        }
        if let (true, Some(pc)) = (opkind::shows(k, Setting::PieceStock, p), p.piece.as_mut()) {
            rec(Setting::PieceStock);
            let (ch, moved) = piece_frame(ui, id, pc, lmin);
            res.changed |= ch;
            if moved {
                res.piece_act = ctx.prev_id.map(|prev| (prev, id, Some(pc.clone())));
            }
        }
    }
    res
}

/// The plug's own piece: its size, position, zero and material. Returns (changed, moved).
fn piece_frame(ui: &mut Ui, id: OperationId, pc: &mut PlugPiece, lmin: f32) -> (bool, bool) {
    let len = |min: f64, max: f64| FieldKind::Length {
        min,
        max,
        speed: 0.25,
        decimals: 2,
    };
    let mut out = (false, false);
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        let same = pc.same;
        let mut s = Section::new(("plug_piece", id))
            .label_min(lmin)
            .check("same", tr("Replaces the main stock"), &mut pc.same)
            .tip(tr("The main stock is taken off the machine and this piece put in its place: same size and same work zero, so only Z may need setting again. Switch it off to give the piece its own size and zero."));
        if !same {
            s = s
                .number("w", tr("Width"), len(1.0, 10000.0), &mut pc.w)
                .number("h", tr("Height"), len(1.0, 10000.0), &mut pc.h)
                .beside();
        }
        s = s
            .number("t", tr("Thickness"), len(0.1, 1000.0), &mut pc.t)
            .number("x", tr("Position X"), len(-100000.0, 100000.0), &mut pc.x)
            .number("y", tr("Position Y"), len(-100000.0, 100000.0), &mut pc.y)
            .beside();
        let zm_w = combo_width(ui, PIECE_ZMODES);
        let mat_w = combo_width(ui, MATERIALS);
        if !MATERIALS.iter().any(|(k, _)| *k == pc.mat) {
            pc.mat = "wood".into();
        }
        let zh_on = pc.zm != "top";
        if !same {
            s = s
                .custom("zr", tr("XY zero"), 76.0, |ui, _| {
                    let r = ui.scope(|ui| xy_picker(ui, &mut pc.zr));
                    changed_if(r.response, r.inner)
                })
                .custom("zm", tr("Z zero"), zm_w, |ui, w| combo(ui, ("plug_zm", id), w, &mut pc.zm, PIECE_ZMODES))
                .tip(tr("Where Z0 is measured from on this piece: its top surface, or a height above its bottom"));
            if zh_on {
                s = s.number("zh", "Z0", len(0.0, 1000.0), &mut pc.zh);
            }
        }
        let o = s
            .custom("mat", tr("Material"), mat_w, |ui, w| combo(ui, ("plug_mat", id), w, &mut pc.mat, MATERIALS))
            .tip(tr("How the piece looks in the drawing and the 3D preview"))
            .show(ui);
        // a new position moves the piece (the caller passes it on); anything else is an edit of the piece
        let xy = |r: &&crate::fields::row::RowOutput| r.key == egui::Id::unique("x") || r.key == egui::Id::unique("y");
        let changed = |r: &&crate::fields::row::RowOutput| r.changed;
        out = (
            o.rows.iter().filter(changed).any(|r| !xy(&r)),
            o.rows.iter().filter(changed).any(|r| xy(&r)),
        );
    });
    out
}

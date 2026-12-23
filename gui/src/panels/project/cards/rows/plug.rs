//! The second tool, the plug's gap and the sheet the plug is cut from.
use super::*;
/// What the second-tool rows asked for besides their own values.
#[derive(Default)]
pub(in super::super) struct SecondOut {
    pub changed: bool,
    pub open_tools: bool,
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
            p.tool2 = Some(t);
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

/// The plug's gap (Path): how much smaller it is than the pocket. Returns whether it changed.
pub(in super::super) fn fit_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    if !opkind::shows(k, Setting::Fit, p) {
        return false;
    }
    rec(Setting::Fit);
    let mut fit = p.fit.unwrap_or(dflt(k, Setting::Fit));
    let out = card_section("op_fit", id, lmin)
        .setting(k, Setting::Fit, tr("Gap"), &mut fit)
        .tip(tr("How much smaller the plug is than the pocket, sideways. 0 is a press fit; add a little for glue."))
        .show(ui);
    if out.changed(Setting::Fit.name()) {
        p.fit = Some(fit);
    }
    if widgets::card_notes(ui) {
        ui.weak(tr("smaller than the pocket, for glue"));
    }
    out.changed
}

/// The sheet the plug is cut from (Shapes), and that sheet's board.
pub(in super::super) fn sheet_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
) -> SheetOut {
    let k = p.kind;
    let mut res = SheetOut::default();
    if !opkind::shows(k, Setting::Sheet, p) {
        return res;
    }
    rec(Setting::Sheet);
    let on = p
        .sheet
        .and_then(|id| ctx.sheets.iter().find(|s| s.id == id));
    let beside = tr("Beside the pocket");
    let new = tr("New sheet");
    // with one sheet there is nothing to choose between: the pocket's sheet is where "beside the pocket" is
    let listed = if ctx.sheets.len() > 1 || on.is_some() {
        ctx.sheets
    } else {
        &[]
    };
    let names: Vec<&str> = (listed.iter().map(|s| s.name.as_str()))
        .chain([beside, new])
        .collect();
    let w = widgets::combo_fit(ui, &names)
        .clamp(110.0 * scale(ui), 200.0 * scale(ui))
        .min(ui.available_width());
    let mut to = None;
    card_section("op_sheet", id, lmin)
        .custom("sheet", tr("Cut from"), w, |ui, w| {
            let shown = on.map_or(beside, |s| s.name.as_str());
            egui::ComboBox::from_id_salt(("plug_sheet", id))
                .width(w)
                .selected_text(widgets::combo_elide(ui, shown, w))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(on.is_none(), beside).clicked() && on.is_some() {
                        to = Some(PlugPlace::BesidePocket);
                    }
                    for s in listed {
                        let now = on.is_some_and(|o| o.id == s.id);
                        if ui.selectable_label(now, &s.name).clicked() && !now {
                            to = Some(PlugPlace::Sheet(s.id));
                        }
                    }
                    if ui.selectable_label(false, new).clicked() {
                        to = Some(PlugPlace::New(sheets::plug_stock(ctx.main_stock)));
                    }
                })
                .response
        })
        .tip(tr("The sheet the plug is cut from. A sheet of its own can be another wood or thickness than the pocket's, and has its own G-code file and work zero."))
        .show(ui);
    res.act = to.and_then(|to| Some((ctx.prev_id?, id, to)));
    if opkind::shows(k, Setting::SheetStock, p) {
        rec(Setting::SheetStock);
        if let Some(s) = on {
            res.stock = sheet_frame(ui, id, s.stock, lmin).map(|stock| (s.id, stock));
        }
    }
    res
}

/// What the sheet rows asked for.
#[derive(Default)]
pub(in crate::panels::project) struct SheetOut {
    /// The pocket, the plug, and where the plug goes.
    pub act: Option<(OperationId, OperationId, PlugPlace)>,
    pub stock: Option<(patiocnc_core::ids::ObjectId, Stock)>,
}

/// The board of the plug's sheet: its size, zero and material. Returns it when it changed.
fn sheet_frame(ui: &mut Ui, id: OperationId, was: &Stock, lmin: f32) -> Option<Stock> {
    let len = |min: f64, max: f64| FieldKind::Length {
        min,
        max,
        speed: 0.25,
        decimals: 2,
    };
    // a material the list does not know shows as the default, and is written only with a change the person makes
    let mut shown = was.clone();
    if !MATERIALS.iter().any(|(k, _)| *k == shown.mat) {
        shown.mat = "wood".into();
    }
    let mut stock = shown.clone();
    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        let zm_w = combo_width(ui, SHEET_ZMODES);
        let mat_w = combo_width(ui, MATERIALS);
        let zh_on = stock.zm != "top";
        let mut s = Section::new(("plug_sheet", id))
            .label_min(lmin)
            .number("w", tr("Width"), len(1.0, 10000.0), &mut stock.w)
            .number("h", tr("Height"), len(1.0, 10000.0), &mut stock.h)
            .beside()
            .number("t", tr("Thickness"), len(0.1, 1000.0), &mut stock.t)
            .custom("zr", tr("XY zero"), 76.0, |ui, _| {
                let r = ui.scope(|ui| xy_picker(ui, &mut stock.zr));
                changed_if(r.response, r.inner)
            })
            .custom("zm", tr("Z zero"), zm_w, |ui, w| combo(ui, ("plug_zm", id), w, &mut stock.zm, SHEET_ZMODES))
            .tip(tr("Where Z0 is measured from on this sheet: its top surface, or a height above its bottom"));
        if zh_on {
            s = s.number("zh", "Z0", len(0.0, 1000.0), &mut stock.zh);
        }
        s.custom("mat", tr("Material"), mat_w, |ui, w| combo(ui, ("plug_mat", id), w, &mut stock.mat, MATERIALS))
            .tip(tr("How the sheet looks in the drawing and the 3D preview"))
            .show(ui);
    });
    (stock != shown).then_some(stock)
}

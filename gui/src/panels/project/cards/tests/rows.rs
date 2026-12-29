//! The card draws the rows the core's table gives (`opkind::visible`, `opkind::folded`, `opkind::why_off`,
//! `opkind::advanced_on`), for every kind and every case recorded in `tests/data/op_card_rows.json` (`tests/opkind_cards.rs`
//! checks the table against the same file), and it draws them in the order of the core's sections (`opkind::section`).
use super::super::{show_card_body, CardCtx};
use crate::panels::project::CARD_ROWS;
use eframe::egui;
use patiocnc_core::model::{OpParams, Operation, Tool};
use patiocnc_core::opkind::{self, OpKind, Setting};
use serde_json::Value;
use std::collections::BTreeSet;

fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/data/op_card_rows.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The main tool of the fixture's cases by kind name (as `tests/opkind_cards.rs` has it): v60 for vcarve, photo, inlay and
/// plug, b6 for relief, pen for draw, else f6.
fn main_tool(kind: &str) -> &'static str {
    [
        ("vcarve", "v60"),
        ("photo", "v60"),
        ("inlay", "v60"),
        ("plug", "v60"),
        ("relief", "b6"),
        ("draw", "pen"),
    ]
    .iter()
    .find(|(n, _)| *n == kind)
    .map_or("f6", |(_, t)| t)
}

/// The operation of a fixture entry.
pub(super) fn params(e: &Value) -> OpParams {
    let name = e["kind"].as_str().unwrap();
    let k = OpKind::parse(name).expect("a known kind");
    let mut p = patiocnc_core::shapes::default_op_params(main_tool(name));
    p.kind = k;
    let mut v = serde_json::to_value(&p).unwrap();
    for (key, val) in e["set"].as_object().unwrap() {
        v[key] = val.clone();
    }
    serde_json::from_value(v).unwrap()
}

/// What one frame of the card of `p` recorded: the rows in the order drawn, the greyed-out ones, the *Advanced options*
/// count, the section headings drawn, and the operation as the card left it.
pub(super) struct Drawn {
    pub rows: Vec<Setting>,
    pub off: Vec<Setting>,
    pub n_on: usize,
    pub headings: Vec<opkind::Section>,
    /// Each heading with the number of rows drawn before it.
    pub heading_at: Vec<(opkind::Section, usize)>,
    /// The texts drawn.
    pub text: Vec<String>,
}

fn texts_of(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => v.iter().for_each(|x| texts_of(x, out)),
        _ => {}
    }
}

/// Draws the card body of `p` for one frame with *Advanced options* `adv`.
pub(super) fn draw(ctx: &egui::Context, p: &OpParams, tools: &[Tool], adv: bool) -> Drawn {
    draw_with_count(ctx, p, tools, adv, 1)
}

/// The board the cards are drawn for: the stock, and the sheet a plug was put on.
fn board() -> patiocnc_core::model::Stock {
    patiocnc_core::shapes::blank_project().data.stock
}

fn draw_with_count(
    ctx: &egui::Context,
    p: &OpParams,
    tools: &[Tool],
    adv: bool,
    count: usize,
) -> Drawn {
    draw_on(ctx, p, tools, adv, count, &board())
}

fn draw_on(
    ctx: &egui::Context,
    p: &OpParams,
    tools: &[Tool],
    adv: bool,
    count: usize,
    stock: &patiocnc_core::model::Stock,
) -> Drawn {
    let sheets: Vec<super::super::CardSheet> = (p.sheet.iter())
        .map(|&id| super::super::CardSheet {
            id,
            name: "Plug".into(),
            stock,
        })
        .collect();
    let mut o = Operation {
        id: patiocnc_core::ids::OperationId::from_wire(7).unwrap(),
        name: String::new(),
        p: p.clone(),
    };
    // a card made from a preset says so (`Setting::Preset`)
    let pstatus = match &p.preset {
        Some(name) => patiocnc_core::op_presets::Status::Matches(name.clone()),
        None => patiocnc_core::op_presets::Status::None,
    };
    let card = CardCtx {
        op_index: 0,
        op_count_total: count,
        prev_id: None,
        loops: &[],
        features: &[],
        picked: &Default::default(),
        by_layer: &[],
        layer_names: &[],
        tools,
        rack_tools: &[],
        job_tools: &[],
        machine_now: None,
        cut_mats: &[""],
        sheets: &sheets,
        size_why: None,
        boards: &[stock.t],
        model_h: None,
        held_tabs: 0,
        flute_len: 100.0,
        flips: &Default::default(),
        pstatus: &pstatus,
        spd: ("mm/min", 1.0),
        op_notes: &[],
    };
    CARD_ROWS.with(|r| *r.borrow_mut() = Default::default());
    super::super::HEADINGS.with(|h| h.borrow_mut().clear());
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(360.0, 4000.0),
        )),
        ..Default::default()
    };
    let frame = crate::headless::run_ui(ctx, input, |ui| {
        crate::widgets::set_op_advanced(ui.ctx(), adv);
        egui::CentralPanel::default().show(ui, |ui| {
            let mut sel = patiocnc_core::selection::Selection::default();
            let mut tab_edit = None;
            let _ = show_card_body(ui, &mut o, &mut sel, &mut tab_edit, &card);
        });
    });
    let (rows, off, n_on) = CARD_ROWS.with(|r| r.borrow().clone());
    Drawn {
        rows,
        off,
        n_on,
        headings: super::super::HEADINGS.with(|h| h.borrow().iter().map(|&(x, _)| x).collect()),
        heading_at: super::super::HEADINGS.with(|h| h.borrow().clone()),
        text: {
            let mut t = vec![];
            frame.shapes.iter().for_each(|c| texts_of(&c.shape, &mut t));
            t
        },
    }
}

fn names(v: &Value) -> BTreeSet<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn set(rows: &[Setting]) -> BTreeSet<String> {
    rows.iter().map(|s| s.name()).collect()
}

#[test]
fn card_rows_follow_the_core_table() {
    let fx = fixture();
    let tools: Vec<Tool> = serde_json::from_value(fx["tools"].clone()).unwrap();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    let mut bad = vec![];
    let mut kinds = BTreeSet::new();
    for e in fx["entries"].as_array().unwrap() {
        let p = params(e);
        let k = p.kind;
        kinds.insert(k.as_str());
        let case = format!("{} / {}", k.as_str(), e["case"].as_str().unwrap());
        for (adv, key) in [(false, "basic"), (true, "advanced")] {
            let d = draw(&ctx, &p, &tools, adv);
            // the core's table, as `tests/opkind_cards.rs` reads it
            let table: Vec<Setting> = Setting::ROWS
                .into_iter()
                .filter(|&s| opkind::visible(k, s, &p, &tools) && (adv || opkind::folded(k, s, &p)))
                .collect();
            let table_off: Vec<Setting> = table
                .iter()
                .copied()
                .filter(|&s| opkind::why_off(k, s, &p).is_some())
                .collect();
            let (got, got_off) = (set(&d.rows), set(&d.off));
            if got != set(&table) || got != names(&e[key]["rows"]) {
                bad.push(format!(
                    "{case} {key}: drew {got:?}, table {:?}",
                    set(&table)
                ));
            }
            if got_off != set(&table_off) || got_off != names(&e[key]["off"]) {
                bad.push(format!(
                    "{case} {key} off: drew {got_off:?}, table {:?}",
                    set(&table_off)
                ));
            }
            if d.n_on != opkind::advanced_on(&p, &tools) {
                bad.push(format!("{case}: advanced count {}", d.n_on));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "the card and the core's table differ:\n{}",
        bad.join("\n")
    );
    assert_eq!(kinds.len(), OpKind::ALL.len(), "every kind is drawn");
}

#[test]
fn the_card_draws_its_rows_in_section_order_under_their_headings() {
    use opkind::Section;
    let fx = fixture();
    let tools: Vec<Tool> = serde_json::from_value(fx["tools"].clone()).unwrap();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    let mut bad = vec![];
    for e in fx["entries"].as_array().unwrap() {
        let p = params(e);
        let case = format!("{} / {}", p.kind.as_str(), e["case"].as_str().unwrap());
        for adv in [false, true] {
            let d = draw(&ctx, &p, &tools, adv);
            let at: Vec<Section> = d
                .rows
                .iter()
                .map(|&s| super::super::sections::drawn_in(&p, s))
                .collect();
            // each row is drawn under its own section's heading (the header's preset before any)
            for (i, (&s, &x)) in d.rows.iter().zip(&at).enumerate() {
                let under = d
                    .heading_at
                    .iter()
                    .rev()
                    .find(|&&(_, n)| n <= i)
                    .map(|&(h, _)| h);
                if under != (x != Section::Header).then_some(x) {
                    bad.push(format!(
                        "{case} adv {adv}: {s:?} of {x:?} is drawn under {under:?}"
                    ));
                }
            }
            if at.windows(2).any(|w| w[0] > w[1]) {
                bad.push(format!(
                    "{case} adv {adv}: rows out of section order {:?}",
                    d.rows
                ));
            }
            // a heading for each section with a row, in order; Shapes always (it has the type)
            let mut want: Vec<Section> = at.into_iter().filter(|&x| x != Section::Header).collect();
            want.push(Section::Shapes);
            want.sort();
            want.dedup();
            if d.headings != want {
                bad.push(format!(
                    "{case} adv {adv}: headings {:?}, rows in {want:?}",
                    d.headings
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_advanced_switch_counts_the_options_on_and_shows_them_in_their_section() {
    use opkind::Section;
    let tools: Vec<Tool> = serde_json::from_value(fixture()["tools"].clone()).unwrap();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    let mut p = patiocnc_core::shapes::default_op_params("f6");
    p.kind = OpKind::Pocket;
    let d = draw(&ctx, &p, &tools, false);
    assert_eq!(d.n_on, 0);
    assert!(
        !d.headings.contains(&Section::Machine),
        "nothing at the machine is on"
    );
    assert!(!d.rows.contains(&Setting::Air));
    // an air cut and a pause are on: their section shows while the switch is closed, and the switch counts them
    p.air = true;
    p.pause = Some(String::new());
    let d = draw(&ctx, &p, &tools, false);
    assert_eq!(d.n_on, 2);
    assert_eq!(
        super::super::advanced::toggle_text(false, d.n_on),
        "Advanced options (2 on)"
    );
    assert_eq!(
        super::super::advanced::toggle_text(true, d.n_on),
        "Advanced options"
    );
    assert!(d.headings.contains(&Section::Machine));
    assert!(d.rows.contains(&Setting::Air) && d.rows.contains(&Setting::Pause));
    assert!(
        !d.rows.contains(&Setting::Helix),
        "an option that is off stays behind the switch"
    );
    // a two-tool V-carve's wall stock stays behind the switch even when set (`opkind::folded`, the plan's acceptance check),
    // and the switch counts it
    let mut v = patiocnc_core::shapes::default_op_params("v60");
    v.kind = OpKind::VCarve;
    v.tool2 = Some("f3".into());
    v.flat = Some(1.0);
    let d0 = draw(&ctx, &v, &tools, false);
    assert!(!d0.rows.contains(&Setting::FlatStock));
    assert!(d0.text.iter().any(|t| t.contains("Details")));
    assert!(
        !d0.text.iter().any(|t| t.contains(" rpm · feed ")),
        "specifications stay under Details"
    );
    v.flat_stock = Some(0.3);
    let d1 = draw(&ctx, &v, &tools, false);
    assert!(
        !d1.rows.contains(&Setting::FlatStock),
        "wall stock stays behind the switch"
    );
    assert_eq!(d1.n_on, d0.n_on + 1);
    assert!(draw(&ctx, &v, &tools, true)
        .rows
        .contains(&Setting::FlatStock));
}

#[test]
fn a_plug_on_its_own_sheet_measures_its_depth_against_that_sheet() {
    let stock = board();
    let mut d = patiocnc_core::shapes::blank_project().data;
    let mut p = patiocnc_core::shapes::default_op_params("v60");
    p.kind = OpKind::Plug;
    p.depth = stock.t - 4.0;
    d.ops.push(Operation {
        id: patiocnc_core::ids::OperationId::from_wire(7).unwrap(),
        name: String::new(),
        p,
    });
    crate::audit::own_sheet(&mut d, 0, [stock.w, stock.h, stock.t - 6.0]);
    let tools: Vec<Tool> = serde_json::from_value(fixture()["tools"].clone()).unwrap();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    // as the panel hands it to the card
    let texts = |d: &patiocnc_core::ProjectData| {
        let o = &d.ops[0];
        let on = patiocnc_core::model::Stock {
            t: patiocnc_core::sheets::Cuts::new(d).thicknesses(d, 0)[0],
            ..stock.clone()
        };
        draw_on(&ctx, &o.p, &tools, false, 1, &on).text
    };
    let has = |text: &[String], w: &str| text.iter().any(|t| t.contains(w));
    let text = texts(&d);
    assert!(has(&text, "cuts through"), "{text:?}");
    assert!(has(&text, "more than the stock thickness"), "{text:?}");
    // beside the pocket, the same depth stays inside the main stock
    d.ops[0].p.sheet = None;
    let text = texts(&d);
    assert!(!has(&text, "cuts through"), "{text:?}");
    assert!(!has(&text, "more than the stock thickness"), "{text:?}");
}

#[test]
fn cut_through_card_shows_offset_and_effective_depth() {
    crate::widgets::set_mm_decimals(2);
    let tools: Vec<Tool> = serde_json::from_value(fixture()["tools"].clone()).unwrap();
    let ctx = crate::fields::number::tests::styled(11.0 * 96.0 / 72.0);
    let stock_t = patiocnc_core::shapes::blank_project().data.stock.t;

    let mut p = patiocnc_core::shapes::default_op_params("f6");
    p.kind = OpKind::Outside;
    p.depth = 4.0;
    p.through = false;

    // Unchecked: shows Cut through checkbox and Depth from stock top.
    let d_off = draw(&ctx, &p, &tools, false);
    assert!(d_off.rows.contains(&Setting::CutThrough));
    assert!(d_off.rows.contains(&Setting::Depth));
    assert!(d_off.text.iter().any(|t| t.contains("Cut through")));
    assert!(d_off.text.iter().any(|t| t.contains("from stock top")));

    // Checked with positive offset: hides Depth, shows Offset and resolved stock_t + 0.2.
    p.through = true;
    p.through_offset = Some(0.2);
    let d_on = draw(&ctx, &p, &tools, false);
    assert!(d_on.rows.contains(&Setting::CutThrough));
    assert!(!d_on.rows.contains(&Setting::Depth));
    assert!(d_on.text.iter().any(|t| t.contains("Offset")));
    let want = format!("= {:.1} mm", stock_t + 0.2);
    assert!(
        d_on.text.iter().any(|t| t.contains(&want)),
        "expected {want:?} in {:?}",
        d_on.text
    );

    // Negative offset: shows stock_t - 0.5.
    p.through_offset = Some(-0.5);
    let d_neg = draw(&ctx, &p, &tools, false);
    let want_neg = format!("= {:.1} mm", stock_t - 0.5);
    assert!(
        d_neg.text.iter().any(|t| t.contains(&want_neg)),
        "expected {want_neg:?} in {:?}",
        d_neg.text
    );
}

#[test]
fn folded_sections_follow_operation_identity_and_preserve_the_advanced_count() {
    use super::super::{all_folded, fold_all};
    use patiocnc_core::ids::OperationId;
    let ctx = crate::fields::number::tests::styled(super::FONT_1);
    let id = OperationId::from_wire(7).unwrap();
    let other = OperationId::from_wire(8).unwrap();
    let tools: Vec<Tool> = serde_json::from_value(fixture()["tools"].clone()).unwrap();
    let mut p = patiocnc_core::shapes::default_op_params("f6");
    p.kind = OpKind::Outside;
    p.air = true;
    p.tabs = true;
    p.tab_n = Some(6.);
    p.depth = 2.;
    let expanded = draw(&ctx, &p, &tools, false);
    assert!(!all_folded(&ctx, [id].into_iter()));
    fold_all(&ctx, [id].into_iter(), true);
    assert!(all_folded(&ctx, [id].into_iter()));
    assert!(!all_folded(&ctx, [other].into_iter()));
    let folded = draw(&ctx, &p, &tools, false);
    assert_eq!(folded.n_on, expanded.n_on);
    assert_eq!(folded.headings, expanded.headings);
    assert!(folded.rows.is_empty(), "{:?}", folded.rows);
    for value in ["Profile outside", "2 mm", "6 tabs", "Air cut"] {
        assert!(
            folded.text.iter().any(|t| t.contains(value)),
            "{value}: {:?}",
            folded.text
        );
    }
    // A row that loses its last shape must still provide a way to attach new ones.
    let empty = draw_with_count(&ctx, &p, &tools, false, 0);
    assert!(empty.rows.contains(&Setting::Shapes));
    assert!(empty.text.iter().any(|t| t.contains("Add selected shapes")));
    fold_all(&ctx, [id].into_iter(), false);
    let reopened = draw(&ctx, &p, &tools, false);
    assert_eq!(reopened.rows, expanded.rows);
}

#[test]
fn closed_chamfer_shows_width_and_side_and_never_treats_width_as_cut_depth() {
    let ctx = crate::fields::number::tests::styled(super::FONT_1);
    let tools: Vec<Tool> = serde_json::from_value(fixture()["tools"].clone()).unwrap();
    let mut p = patiocnc_core::shapes::default_op_params("v60");
    p.kind = OpKind::Chamfer;
    p.side = Some("inside".into());
    p.depth = 25.0;
    let id = patiocnc_core::ids::OperationId::from_wire(7).unwrap();
    super::super::fold_all(&ctx, [id].into_iter(), true);
    let folded = draw(&ctx, &p, &tools, false);
    let has = |w: &str| folded.text.iter().any(|t| t.contains(w));
    assert!(has("Width 25 mm") && has("Inside"), "{:?}", folded.text);
    assert!(!has("cuts through") && !has("more than the stock thickness"));
}

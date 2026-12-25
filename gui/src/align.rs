//! Align's face: a row of buttons under its palette button (not a window) to align the selection to the stock, align objects
//! to each other, or distribute them with equal gaps. Align is the registered tool `patiocnc_core::tools::align`: each button
//! sets its two choices and commits one plan through the tool host, so it is one undo step like any tool's Apply.
use crate::app::App;
use crate::icons::Icon;
use eframe::egui::{self, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::tools::align;

/// The selection as things that move as one (`tools::align::units`).
pub fn units(app: &App) -> Vec<Vec<ObjectId>> {
    align::units(app.doc.data(), app.doc.selection())
}

/// The tool's [`align::HOW`] choices: the edges and centres in screen order, then the two ways to distribute.
const HOWS: [&str; 9] = [
    align::LEFT,
    align::CENTER_X,
    align::RIGHT,
    align::TOP,
    align::CENTER_Y,
    align::BOTTOM,
    align::CENTER,
    align::SPREAD_X,
    align::SPREAD_Y,
];

/// Aligns the selection as button `k` of the panel does. `each` = false: to the stock (0 left, 1 centre horizontally, 2 right,
/// 3 top, 4 centre vertically, 5 bottom, 6 centre on both). `each` = true: to each other (0..5 the same edges), 6 and 7
/// distribute horizontally and vertically. True when the drawing changed.
pub fn align_selection(app: &mut App, each: bool, k: u8) -> bool {
    let i = k as usize + usize::from(each && k >= 6);
    let Some(how) = HOWS.get(i) else {
        return false;
    };
    let to = if each {
        align::EACH_OTHER
    } else {
        align::STOCK
    };
    app.apply_shape_tool_with(
        align::ID,
        &[
            (align::TO, FieldValue::Choice(to)),
            (align::HOW, FieldValue::Choice(how)),
        ],
    )
}

/// The panel under the button, while Align is the open tool. It stays open so several alignments can follow each other; Esc
/// or a click outside it closes it.
pub fn popover(ctx: &egui::Context, app: &mut App) {
    if app.doc.selection().is_empty() || app.doc.sel_locked() {
        app.tools.host.close();
        return;
    }
    let anchor = crate::csd::anchor(app);
    // The Align button sets the anchor each frame it is drawn. Opened from a menu, the palette or a context row that has
    // no Align button (Operations, a drawing tool), there is none: open at the tool dialogs' spot instead of not at all.
    let btn = app
        .tools
        .host
        .anchor
        .unwrap_or_else(|| egui::Rect::from_min_size(anchor, Vec2::ZERO));
    let canvas_right = app.canvas.canvas_right;
    let n = units(app).len();
    let mut pick: Option<(bool, u8)> = None;
    let (t_stock, t_each, t_dist) = (
        tr("To the stock"),
        if n >= 2 {
            tr("To each other")
        } else {
            tr("To each other (2+)")
        },
        if n >= 3 {
            tr("Distribute")
        } else {
            tr("Distribute (3+)")
        },
    );
    // the label column as wide as its longest label, so no label runs out of the panel (a fixed width did with "(2+)" at a larger scale)
    let lw = {
        let font = egui::TextStyle::Body.resolve(&ctx.global_style());
        ctx.fonts_mut(|f| {
            [t_stock, t_each, t_dist]
                .iter()
                .map(|t| {
                    f.layout_no_wrap(t.to_string(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                })
                .fold(0.0_f32, f32::max)
        }) + 4.0
    };
    let pop_id = egui::Id::unique("align_pop");
    // kept inside the drawing area at its real width (from the last frame)
    let pop_w = ctx
        .memory(|m| m.area_rect(pop_id))
        .map_or(445.0, |r| r.width());
    let resp = egui::Area::new(pop_id)
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(
            anchor.x.min(canvas_right - pop_w).max(4.0),
            anchor.y.max(btn.bottom() + 4.0),
        ))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);
                    let row = |ui: &mut egui::Ui,
                               title: &str,
                               items: &[(u8, Icon, &str, bool)],
                               each: bool,
                               pick: &mut Option<(bool, u8)>| {
                        ui.horizontal(|ui| {
                            // labels flush right in one column, so the three rows line up
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(lw, 36.0), egui::Sense::hover());
                            ui.painter().text(
                                r.right_center(),
                                egui::Align2::RIGHT_CENTER,
                                title,
                                egui::TextStyle::Body.resolve(ui.style()),
                                ui.visuals().text_color(),
                            );
                            ui.add_space(14.0);
                            for (pos, (k, icon, tip, on)) in items.iter().enumerate() {
                                if pos == 3 || pos == 6 {
                                    ui.add_space(6.0);
                                }
                                let why = (!*on).then(|| {
                                    if *k >= 6 && each {
                                        tr("Select three or more objects to distribute")
                                    } else {
                                        tr("Select two or more objects to align to each other")
                                    }
                                });
                                if crate::icons::icon_button_why(ui, *icon, false, why, tip)
                                    .clicked()
                                {
                                    *pick = Some((each, *k));
                                }
                            }
                        });
                    };
                    row(
                        ui,
                        t_stock,
                        &[
                            (
                                0,
                                Icon::AlignL,
                                tr("Align to the left edge of the stock"),
                                true,
                            ),
                            (
                                1,
                                Icon::AlignHC,
                                tr("Centre horizontally on the stock"),
                                true,
                            ),
                            (
                                2,
                                Icon::AlignR,
                                tr("Align to the right edge of the stock"),
                                true,
                            ),
                            (
                                3,
                                Icon::AlignT,
                                tr("Align to the top edge of the stock"),
                                true,
                            ),
                            (4, Icon::AlignVC, tr("Centre vertically on the stock"), true),
                            (
                                5,
                                Icon::AlignB,
                                tr("Align to the bottom edge of the stock"),
                                true,
                            ),
                            (6, Icon::CenterBoth, tr("Centre on the stock"), true),
                        ],
                        false,
                        &mut pick,
                    );
                    row(
                        ui,
                        t_each,
                        &[
                            (0, Icon::AlignL, tr("Align the shapes' left edges"), n >= 2),
                            (
                                1,
                                Icon::AlignHC,
                                tr("Centre the shapes horizontally on each other"),
                                n >= 2,
                            ),
                            (2, Icon::AlignR, tr("Align the shapes' right edges"), n >= 2),
                            (3, Icon::AlignT, tr("Align the shapes' top edges"), n >= 2),
                            (
                                4,
                                Icon::AlignVC,
                                tr("Centre the shapes vertically on each other"),
                                n >= 2,
                            ),
                            (
                                5,
                                Icon::AlignB,
                                tr("Align the shapes' bottom edges"),
                                n >= 2,
                            ),
                        ],
                        true,
                        &mut pick,
                    );
                    row(
                        ui,
                        t_dist,
                        &[
                            (
                                6,
                                Icon::DistH,
                                tr("Equal gaps between the shapes, left to right"),
                                n >= 3,
                            ),
                            (
                                7,
                                Icon::DistV,
                                tr("Equal gaps between the shapes, bottom to top"),
                                n >= 3,
                            ),
                        ],
                        true,
                        &mut pick,
                    );
                });
        });
    if let Some((each, k)) = pick {
        align_selection(app, each, k);
    }
    // a click outside the panel and its button closes it (Esc closes it with the other tool windows)
    let (clicked, pos) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos()));
    let outside = pos.is_some_and(|p| !resp.response.rect.contains(p) && !btn.contains(p));
    if clicked && outside {
        app.tools.host.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    fn app3() -> App {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.stock.w = 200.0;
        });
        a.edit(None, |d| {
            d.stock.h = 100.0;
        });
        a.edit(None, |d| {
            d.loops = vec![
                shapes::new_rect([10.0, 10.0], [30.0, 20.0], 0.0, None),
                shapes::new_rect([50.0, 40.0], [60.0, 80.0], 0.0, None),
                shapes::new_rect([150.0, 5.0], [190.0, 15.0], 0.0, None),
            ]
        });
        a.edit(None, |d| {
            patiocnc_core::ids::normalize(d);
        });
        a.doc
            .set_selection((1..=3).map(ObjectId::from_wire).collect());
        a
    }

    fn boxes(a: &App) -> Vec<[f64; 4]> {
        a.doc
            .data()
            .loops
            .iter()
            .map(|l| shapes::bbox(l).unwrap())
            .collect()
    }

    #[test]
    fn aligning_to_the_stock_moves_the_selection_as_one() {
        let mut a = app3();
        align_selection(&mut a, false, 6); // centre on the stock
        let b = shapes::bbox_many(a.doc.data().loops.iter()).unwrap();
        assert!(
            ((b[0] + b[2]) / 2.0 - 100.0).abs() < 1e-6 && ((b[1] + b[3]) / 2.0 - 50.0).abs() < 1e-6,
            "{b:?}"
        );
        a.do_undo();
        assert_eq!(boxes(&a)[0], [10.0, 10.0, 30.0, 20.0]);
        align_selection(&mut a, false, 0); // left edge
        assert!((shapes::bbox_many(a.doc.data().loops.iter()).unwrap()[0]).abs() < 1e-6);
    }

    #[test]
    fn aligning_to_each_other_and_distributing() {
        let mut a = app3();
        align_selection(&mut a, true, 5); // bottoms
        assert!(boxes(&a).iter().all(|b| (b[1] - 5.0).abs() < 1e-6));
        let mut a = app3();
        align_selection(&mut a, true, 6); // equal gaps horizontally
        let b = boxes(&a);
        let (g1, g2) = (b[1][0] - b[0][2], b[2][0] - b[1][2]);
        assert!((g1 - g2).abs() < 1e-6, "{g1} {g2}");
        // two shapes cannot be distributed, and nothing selected does nothing
        let mut a = app3();
        a.doc
            .set_selection([1, 2].into_iter().map(ObjectId::from_wire).collect());
        align_selection(&mut a, true, 6);
        assert_eq!(boxes(&a)[0], [10.0, 10.0, 30.0, 20.0]);
        a.doc.sel_mut().clear();
        align_selection(&mut a, false, 6);
        assert_eq!(boxes(&a)[0], [10.0, 10.0, 30.0, 20.0]);
    }

    #[test]
    fn a_placed_text_aligns_and_distributes_as_one_thing() {
        use patiocnc_core::model::{ShapeGroup, TextSpec};
        use patiocnc_core::text::{Align, Flow};
        let mut a = app3();
        // loops 0 and 1 are two letters of one text; loop 2 is a separate shape
        a.edit(None, |d| {
            for i in [0, 1] {
                d.loops[i].grp = Some(1);
            }
            d.groups.push(ShapeGroup {
                id: 1,
                name: "Text: AB".into(),
                locked: false,
                linked: None,
                generated: None,
                text: Some(TextSpec {
                    content: "AB".into(),
                    font: "Hack".into(),
                    size: 10.0,
                    spacing: 0.0,
                    word_spacing: 0.0,
                    kerning: false,
                    align: Align::Left,
                    flow: Flow::Straight,
                    radius: 0.0,
                    arc_deg: 90.0,
                    arc_in: false,
                    fit_width: 0.0,
                    shadow: [0.0, 0.0],
                    path: vec![],
                    outside: false,
                    path_src: None,
                }),
            })
        });
        a.doc
            .set_selection((1..=3).map(ObjectId::from_wire).collect());
        assert_eq!(units(&a).len(), 2, "the two letters count as one");
        let before = boxes(&a);
        align_selection(&mut a, true, 4);
        let after = boxes(&a);
        // the letters kept their positions relative to each other
        assert!(((after[1][0] - after[0][0]) - (before[1][0] - before[0][0])).abs() < 1e-9);
        assert!(((after[1][1] - after[0][1]) - (before[1][1] - before[0][1])).abs() < 1e-9);
        // two things cannot be distributed
        let moved = boxes(&a);
        align_selection(&mut a, true, 6);
        assert_eq!(boxes(&a), moved);
    }

    fn select(a: &mut App, ids: &[u64]) {
        let ids = ids.iter().copied().map(ObjectId::from_wire);
        a.doc.set_selection(ids.collect());
    }

    #[test]
    fn a_group_is_aligned_and_copied_as_one_thing() {
        let mut a = app3();
        let gap = boxes(&a)[1][0] - boxes(&a)[0][0];
        select(&mut a, &[1, 2]);
        a.group_selection();
        let d = a.doc.data();
        assert_eq!((d.loops.len(), d.instances.len()), (1, 1));
        let first = d.instances[0].id;
        assert!(a.doc.selection().iter().eq([&first]));
        assert_eq!(units(&a).len(), 1);
        align_selection(&mut a, false, 0);
        let cut = patiocnc_core::expand::cutting(a.doc.data());
        // the loose shape first
        let [one, two] = [1, 2].map(|k| shapes::bbox(&cut.loops[k]).unwrap());
        assert!(
            (two[0] - one[0] - gap).abs() < 1e-6,
            "the group moved as a whole"
        );
        a.duplicate_selection();
        assert_eq!(a.doc.data().instances.len(), 2);
        // a group with another shape is a new group, with the first one in it
        a.doc
            .set_selection([first, ObjectId::from_wire(3)].into_iter().collect());
        a.group_selection();
        let d = a.doc.data();
        assert!(d.loops.is_empty() && d.instances.len() == 2);
        assert!(d
            .parts
            .iter()
            .any(|p| p.children.iter().any(|c| c.id == first)));
    }

    /// Ctrl+G asks nothing for shapes on two layers, and they stay there. Each command is one step to undo.
    #[test]
    fn grouping_keeps_the_layers_and_undoes_in_one_step() {
        let mut a = app3();
        let lay = a.edit(None, |d| {
            let lay = d.add_layer("Second");
            d.loops[1].lay = Some(lay);
            lay
        });
        let start = a.doc.data().loops.clone();
        a.group_selection();
        let grouped = a.doc.data().clone();
        assert!(grouped.loops.is_empty() && grouped.instances.len() == 1);
        assert_eq!(grouped.parts[0].loops[1].lay, Some(lay));
        // a group alone is not grouped again, and the window says why
        a.group_selection();
        assert!(*a.doc.data() == grouped);
        a.ungroup_selection();
        assert_eq!(a.doc.data().loops, start);
        assert!(a.doc.data().parts.is_empty());
        assert_eq!(a.doc.selection().len(), 3);
        a.do_undo();
        assert_eq!(a.doc.data().instances, grouped.instances);
        a.do_undo();
        assert_eq!(a.doc.data().loops, start);
    }

    #[test]
    fn a_single_shape_is_not_grouped() {
        let mut a = app3();
        select(&mut a, &[2]);
        let before = a.doc.data().clone();
        a.group_selection();
        assert!(*a.doc.data() == before);
    }
}

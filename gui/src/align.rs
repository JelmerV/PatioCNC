//! The Align tool: a button in the palette that opens a small panel to align the selection to the stock,
//! align shapes to each other, or distribute them with equal gaps.
use crate::app::App;
use crate::icons::Icon;
use eframe::egui::{self, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;

/// Aligns the selection. `each` = false: to the stock (0 left, 1 centre horizontally, 2 right, 3 top, 4 centre
/// vertically, 5 bottom, 6 centre on both). `each` = true: to each other (0..5 the same edges), 6 and 7 distribute
/// horizontally and vertically (three shapes or more).
/// The selection as things that move as one: a placed text, a linked feature and a group are single things (their parts keep
/// their places), a linked result goes with its selected sources (`selection::join_linked`), anything else is one shape per entry.
pub fn units_doc(doc: &crate::app::Document) -> Vec<Vec<ObjectId>> {
    let d = doc.data();
    let mut out: Vec<Vec<ObjectId>> = Vec::new();
    let mut seen: Selection = Default::default();
    // a placed Part instance is a unit of its own
    for id in
        doc.selection().iter().copied().filter(|&id| {
            d.loops.iter().any(|l| l.id == id) || d.instances.iter().any(|i| i.id == id)
        })
    {
        if seen.contains(&id) {
            continue;
        }
        let u = doc.unit_of(&[id]);
        seen.extend(u.iter().copied());
        out.push(u);
    }
    patiocnc_core::selection::join_linked(d, out)
}

pub fn units(app: &App) -> Vec<Vec<ObjectId>> {
    units_doc(&app.doc)
}

/// Aligns the selection in `doc`; returns `true` when the document changed.
pub fn align_selection(doc: &mut crate::app::Document, each: bool, k: u8) -> bool {
    if doc.selection().is_empty() || doc.sel_locked() {
        return false;
    }
    let units = units_doc(doc);
    let ubox = |d: &patiocnc_core::model::ProjectData, u: &[ObjectId]| {
        patiocnc_core::parts::selection_bbox(d, &u.iter().copied().collect())
    };
    let Some(b) = patiocnc_core::parts::selection_bbox(doc.data(), doc.selection()) else {
        return false;
    };
    if each && units.len() < 2 {
        return false;
    }
    if each && k >= 6 && units.len() < 3 {
        return false;
    }
    let (sw, sh) = (doc.data().stock.w, doc.data().stock.h);
    let d = doc.data();
    let mut moves: Vec<(Selection, f64, f64)> = Vec::new();
    {
        let mut mv = |_: &patiocnc_core::model::ProjectData, u: &[ObjectId], dx: f64, dy: f64| {
            moves.push((u.iter().copied().collect(), dx, dy));
        };
        if !each {
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let dx = match k {
                0 => -b[0],
                1 | 6 => sw / 2.0 - cx,
                2 => sw - b[2],
                _ => 0.0,
            };
            let dy = match k {
                3 => sh - b[3],
                4 | 6 => sh / 2.0 - cy,
                5 => -b[1],
                _ => 0.0,
            };
            for u in &units {
                mv(d, u, dx, dy);
            }
        } else if k < 6 {
            for u in &units {
                let Some(lb) = ubox(d, u) else { continue };
                let dx = match k {
                    0 => b[0] - lb[0],
                    1 => (b[0] + b[2]) / 2.0 - (lb[0] + lb[2]) / 2.0,
                    2 => b[2] - lb[2],
                    _ => 0.0,
                };
                let dy = match k {
                    3 => b[3] - lb[3],
                    4 => (b[1] + b[3]) / 2.0 - (lb[1] + lb[3]) / 2.0,
                    5 => b[1] - lb[1],
                    _ => 0.0,
                };
                mv(d, u, dx, dy);
            }
        } else {
            // equal gaps between the shapes, keeping the outermost two where they are
            let horiz = k == 6;
            let ax = |bb: [f64; 4]| {
                if horiz {
                    (bb[0], bb[2])
                } else {
                    (bb[1], bb[3])
                }
            };
            let mut items: Vec<(usize, f64, f64)> = units
                .iter()
                .enumerate()
                .filter_map(|(n, u)| {
                    ubox(d, u).map(|bb| {
                        let (lo, hi) = ax(bb);
                        (n, lo, hi)
                    })
                })
                .collect();
            items.sort_by(|p, q| (p.1 + p.2).total_cmp(&(q.1 + q.2)));
            let (lo, hi) = ax(b);
            let total: f64 = items.iter().map(|t| t.2 - t.1).sum();
            let gap = (hi - lo - total) / (items.len() - 1) as f64;
            let mut pos = lo;
            for (n, l0, l1) in items {
                let delta = pos - l0;
                if horiz {
                    mv(d, &units[n], delta, 0.0);
                } else {
                    mv(d, &units[n], 0.0, delta);
                }
                pos += (l1 - l0) + gap;
            }
        }
    }
    let r = patiocnc_core::commands::translate_each(
        doc,
        Some(patiocnc_core::i18n::tr("Align")),
        &moves,
    );
    r.is_ok_and(|o| o.changed.any())
}

/// The palette button. Greyed out until something is selected (and for a locked drawing).
/// Returns `true` when clicked to open the Align popover.
pub fn button(
    ui: &mut egui::Ui,
    doc: &crate::app::Document,
    align: &mut crate::app::tool_windows::AlignTool,
) -> bool {
    let locked = doc.sel_locked();
    let tip = if locked {
        tr("Align: this drawing is locked")
    } else {
        tr("Align the selection to the stock or to each other, or distribute shapes evenly")
    };
    let why = patiocnc_core::why::editable(doc.data(), doc.selection()).map(tr);
    let r = crate::icons::icon_button_why(ui, Icon::AlignMenu, align.open, why, tip);
    align.btn = Some(r.rect);
    if r.clicked() {
        if align.open {
            align.open = false;
            false
        } else {
            true
        }
    } else {
        false
    }
}

/// The panel under the button. It stays open so several alignments can follow each other.
/// Returns `true` when an alignment edited the document.
pub fn popover(
    ctx: &egui::Context,
    doc: &mut crate::app::Document,
    align: &mut crate::app::tool_windows::AlignTool,
    anchor: egui::Pos2,
    canvas_right: f32,
) -> bool {
    if doc.selection().is_empty() || doc.sel_locked() {
        align.open = false;
    }
    if !align.open {
        return false;
    }
    let Some(btn) = align.btn else { return false };
    let n = units_doc(doc).len();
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
    let edited = pick.is_some_and(|(each, k)| align_selection(doc, each, k));
    // Esc, or a click outside the panel and its button, closes it
    let (esc, clicked, pos) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::Escape),
            i.pointer.any_pressed(),
            i.pointer.interact_pos(),
        )
    });
    let outside = pos.is_some_and(|p| !resp.response.rect.contains(p) && !btn.contains(p));
    if (clicked && outside) || (esc && !ctx.egui_wants_keyboard_input()) {
        align.open = false;
    }
    edited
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
        align_selection(&mut a.doc, false, 6); // centre on the stock
        let b = shapes::bbox_many(a.doc.data().loops.iter()).unwrap();
        assert!(
            ((b[0] + b[2]) / 2.0 - 100.0).abs() < 1e-6 && ((b[1] + b[3]) / 2.0 - 50.0).abs() < 1e-6,
            "{b:?}"
        );
        a.do_undo();
        assert_eq!(boxes(&a)[0], [10.0, 10.0, 30.0, 20.0]);
        align_selection(&mut a.doc, false, 0); // left edge
        assert!((shapes::bbox_many(a.doc.data().loops.iter()).unwrap()[0]).abs() < 1e-6);
    }

    #[test]
    fn aligning_to_each_other_and_distributing() {
        let mut a = app3();
        align_selection(&mut a.doc, true, 5); // bottoms
        assert!(boxes(&a).iter().all(|b| (b[1] - 5.0).abs() < 1e-6));
        let mut a = app3();
        align_selection(&mut a.doc, true, 6); // equal gaps horizontally
        let b = boxes(&a);
        let (g1, g2) = (b[1][0] - b[0][2], b[2][0] - b[1][2]);
        assert!((g1 - g2).abs() < 1e-6, "{g1} {g2}");
        // two shapes cannot be distributed, and nothing selected does nothing
        let mut a = app3();
        a.doc
            .set_selection([1, 2].into_iter().map(ObjectId::from_wire).collect());
        align_selection(&mut a.doc, true, 6);
        assert_eq!(boxes(&a)[0], [10.0, 10.0, 30.0, 20.0]);
        a.doc.sel_mut().clear();
        align_selection(&mut a.doc, false, 6);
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
                }),
            })
        });
        a.doc
            .set_selection((1..=3).map(ObjectId::from_wire).collect());
        assert_eq!(units(&a).len(), 2, "the two letters count as one");
        let before = boxes(&a);
        align_selection(&mut a.doc, true, 4);
        let after = boxes(&a);
        // the letters kept their positions relative to each other
        assert!(((after[1][0] - after[0][0]) - (before[1][0] - before[0][0])).abs() < 1e-9);
        assert!(((after[1][1] - after[0][1]) - (before[1][1] - before[0][1])).abs() < 1e-9);
        // two things cannot be distributed
        let moved = boxes(&a);
        align_selection(&mut a.doc, true, 6);
        assert_eq!(boxes(&a), moved);
    }

    #[test]
    fn a_group_is_selected_aligned_and_copied_as_one_thing() {
        let mut a = app3();
        a.doc
            .set_selection([1, 2].into_iter().map(ObjectId::from_wire).collect());
        a.group_selection();
        let g = a.doc.data().loops[0].ug;
        assert!(g.is_some() && a.doc.data().loops[1].ug == g && a.doc.data().loops[2].ug.is_none());
        // picking one shape of the group takes the other along, and not the loose one
        assert_eq!(
            a.text_siblings(ObjectId::from_wire(1)),
            [1, 2].map(ObjectId::from_wire)
        );
        assert_eq!(
            a.text_siblings(ObjectId::from_wire(3)),
            [ObjectId::from_wire(3)]
        );
        // aligning treats the group as one unit: the two keep their distance
        a.doc
            .set_selection([1, 2].into_iter().map(ObjectId::from_wire).collect());
        let gap = boxes(&a)[1][0] - boxes(&a)[0][0];
        align_selection(&mut a.doc, false, 0);
        assert!(
            (boxes(&a)[1][0] - boxes(&a)[0][0] - gap).abs() < 1e-6,
            "the group moved as a whole"
        );
        assert_eq!(units(&a).len(), 1);
        // a copy of the group is a group of its own
        a.duplicate_selection();
        let copy = a.doc.data().loops[3].ug;
        assert!(copy.is_some() && copy != g && a.doc.data().loops[4].ug == copy);
        assert_eq!(a.doc.data().loops[0].ug, g);
        // grouping a group with another shape merges them into one group
        a.doc
            .set_selection([1, 3].into_iter().map(ObjectId::from_wire).collect());
        a.group_selection();
        let big = a.doc.data().loops[0].ug;
        assert!([0, 1, 2].iter().all(|&i| a.doc.data().loops[i].ug == big));
        assert_eq!(a.doc.selection().len(), 3);
        assert_eq!(
            a.doc.data().loops[3].ug,
            copy,
            "the other group is untouched"
        );
    }

    #[test]
    fn grouping_undoes_saves_and_ungroups() {
        let mut a = app3();
        a.group_selection();
        assert!(a.sel_in_group() && a.group_is_whole_selection());
        // saved and read back with the group
        let json = serde_json::to_string(a.doc.data()).unwrap();
        let back: patiocnc_core::model::ProjectData = serde_json::from_str(&json).unwrap();
        assert!(back
            .loops
            .iter()
            .all(|l| l.ug == a.doc.data().loops[0].ug && l.ug.is_some()));
        // grouping again changes nothing
        let before = a.doc.data().loops.clone();
        a.group_selection();
        assert_eq!(a.doc.data().loops, before);
        a.ungroup_selection();
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
        a.do_undo(); // back to grouped, and the whole group stays selected
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_some()));
        assert_eq!(a.doc.selection().len(), 3);
        a.do_undo(); // back to no group
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
    }

    #[test]
    fn a_single_shape_cannot_be_grouped() {
        let mut a = app3();
        a.doc
            .set_selection([2].into_iter().map(ObjectId::from_wire).collect());
        a.group_selection();
        assert!(a.doc.data().loops.iter().all(|l| l.ug.is_none()));
    }
}

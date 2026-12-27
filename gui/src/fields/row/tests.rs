//! A section lays its rows out together: labels beside the controls while they fit, all above them when not, with the same
//! widget ids and Tab order either way, and the numeric fields' keys (Tab, Enter, Esc) as everywhere else.
use super::*;
use crate::fields::number::tests::styled;
use egui::{Event, Key, Modifiers, Pos2, Rect};

const LENGTH: FieldKind = FieldKind::Length {
    min: 0.01,
    max: 1000.0,
    speed: 0.25,
    decimals: 2,
};

/// A section of three numbers in a panel `w` wide, drawn frame by frame with the events given.
struct Rig {
    ctx: egui::Context,
    vals: [f64; 3],
    time: f64,
    w: f32,
    out: SectionOutput,
}

impl Rig {
    fn new(w: f32) -> Rig {
        Rig {
            ctx: styled(11.0 * 96.0 / 72.0),
            vals: [10.5, -45.5, 2.0],
            time: 0.0,
            w,
            out: SectionOutput::default(),
        }
    }

    fn frame(&mut self, events: Vec<Event>, m: Modifiers) {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(self.w, 600.0))),
            time: Some(self.time),
            events: std::iter::once(Event::ModifiersChanged(m))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let (vals, out) = (&mut self.vals, &mut self.out);
        let [a, b, c] = vals;
        let _ = crate::headless::run_ui(&self.ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                *out = Section::new("rig")
                    .number("depth", "Depth of the cut below the top", LENGTH, a)
                    .reset(3.0)
                    .number(
                        "angle",
                        "Angle",
                        FieldKind::Angle {
                            min: -180.0,
                            max: 180.0,
                        },
                        b,
                    )
                    .tip("The angle of the lines")
                    .number("count", "Count", FieldKind::Count { min: 1, max: 50 }, c)
                    .reset(2.0)
                    .show(ui);
            });
        });
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![], Modifiers::NONE);
        }
    }

    fn key(&mut self, key: Key, m: Modifiers) {
        let ev = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: m,
        };
        self.frame(vec![ev(true)], m);
        self.frame(vec![ev(false)], m);
        self.settle();
    }

    fn ids(&self) -> Vec<egui::Id> {
        self.out.rows.iter().map(|r| r.id).collect()
    }

    /// Which row's field is being typed in.
    fn editing(&self) -> Vec<bool> {
        self.ids()
            .iter()
            .map(|id| {
                self.ctx
                    .data(|d| d.get_temp::<String>(id.with("edit")))
                    .is_some()
            })
            .collect()
    }

    fn click_at(&mut self, p: Pos2) {
        self.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
        for pressed in [true, false] {
            self.frame(
                vec![Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
                Modifiers::NONE,
            );
        }
        self.frame(vec![Event::PointerGone], Modifiers::NONE);
        self.settle();
    }

    fn click(&mut self, row: usize) {
        let p = self.out.rows[row].rects.1.left_center() + egui::vec2(8.0, 0.0);
        self.click_at(p);
    }
}

#[test]
fn a_narrow_section_puts_every_label_above_and_keeps_its_ids_and_order() {
    let mut wide = Rig::new(420.0);
    wide.settle();
    assert!(!wide.out.stacked, "420 points hold a label column");
    let mut narrow = Rig::new(150.0);
    narrow.settle();
    assert!(narrow.out.stacked, "150 points do not");
    assert_eq!(wide.ids(), narrow.ids(), "the same widgets in both layouts");
    for rig in [&wide, &narrow] {
        let rows = &rig.out.rows;
        for pair in rows.windows(2) {
            assert!(
                pair[0].rects.1.top() < pair[1].rects.1.top(),
                "rows in order"
            );
        }
        for r in rows {
            let (label, control) = r.rects;
            if rig.out.stacked {
                assert!(label.bottom() <= control.top() + 0.5, "the label is above");
            } else {
                assert!(label.right() <= control.left(), "the label is beside");
                assert!(label.center().y >= control.top() && label.center().y <= control.bottom());
            }
        }
        // the numeric fields share one width and start at one place; the rows that can reset keep their slot in one place,
        // also where the button is not shown (the count is at its default)
        let (x, w) = (rows[0].rects.1.left(), rows[0].rects.1.width());
        assert!(rows.iter().all(|r| (r.rects.1.left() - x).abs() < 0.5));
        assert!(rows.iter().all(|r| (r.rects.1.width() - w).abs() < 0.5));
        let slot = rows[0].reset_slot.expect("a reset slot");
        let other = rows[2].reset_slot.expect("a reset slot at the default too");
        assert!((other.left() - slot.left()).abs() < 0.5);
        assert!(rows[1].reset_slot.is_none());
    }
    // 8 points between the label column and the controls
    let r = &wide.out.rows[0];
    assert!((r.rects.1.left() - r.rects.0.right() - GAP).abs() < 0.5);
}

#[test]
fn tab_and_shift_tab_follow_the_rows_in_both_layouts_and_typing_survives_the_switch() {
    for w in [420.0, 150.0] {
        let mut r = Rig::new(w);
        r.settle();
        r.click(0);
        assert_eq!(r.editing(), [true, false, false], "at {w}");
        r.key(Key::Tab, Modifiers::NONE);
        // the first row's reset button (10.5 is not its default) comes next, in the visual order
        assert_eq!(r.editing(), [false, false, false], "at {w}");
        let reset = r.ctx.memory(|m| m.focused());
        assert!(reset.is_some_and(|f| !r.ids().contains(&f)), "at {w}");
        r.key(Key::Tab, Modifiers::NONE);
        assert_eq!(
            r.editing(),
            [false, true, false],
            "Tab goes to the next row at {w}"
        );
        r.key(Key::Tab, Modifiers::NONE);
        assert_eq!(r.editing(), [false, false, true], "at {w}");
        r.key(Key::Tab, Modifiers::SHIFT);
        assert_eq!(
            r.editing(),
            [false, true, false],
            "Shift+Tab goes back at {w}"
        );
        assert_eq!(r.vals, [10.5, -45.5, 2.0], "moving through changes nothing");
    }
    // typing goes on when the panel narrows under the field (the ids do not depend on the layout)
    let mut r = Rig::new(420.0);
    r.settle();
    r.click(1);
    r.key(Key::A, Modifiers::COMMAND);
    r.frame(vec![Event::Text("-12.25".into())], Modifiers::NONE);
    r.w = 150.0;
    r.settle();
    assert!(r.out.stacked);
    assert_eq!(
        r.editing(),
        [false, true, false],
        "still typing in the same field"
    );
    r.key(Key::Enter, Modifiers::NONE);
    assert_eq!(r.vals[1], -12.25, "Enter applies what was typed");
}

#[test]
fn escape_restores_and_the_reset_button_puts_the_default_back_without_moving_anything() {
    let mut r = Rig::new(420.0);
    r.settle();
    r.click(0);
    r.key(Key::A, Modifiers::COMMAND);
    r.frame(vec![Event::Text("7".into())], Modifiers::NONE);
    r.key(Key::Escape, Modifiers::NONE);
    assert_eq!(r.vals[0], 10.5, "Esc restores the starting value");
    assert_eq!(r.editing(), [false, false, false]);
    let before: Vec<Rect> = r.out.rows.iter().map(|x| x.rects.1).collect();
    let slot = r.out.rows[0].reset_slot.expect("a reset slot");
    r.click_at(slot.center());
    assert_eq!(r.vals[0], 3.0, "the reset button puts the default back");
    let after: Vec<Rect> = r.out.rows.iter().map(|x| x.rects.1).collect();
    assert_eq!(before, after, "nothing moved");
    // at the default there is no button; the slot stays
    assert_eq!(r.out.rows[0].reset_slot, Some(slot));
}

/// Two sections of a group (an operation card's): side by side their controls start in one column, and when one of them has
/// to put its labels above, both do.
#[test]
fn the_sections_of_a_group_share_their_label_column_and_their_layout() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    let group = egui::Id::unique("card");
    let draw = |w: f32| {
        let (mut a, mut b) = (1.0, 2.0);
        let mut outs = vec![];
        for i in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 600.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    outs = vec![
                        Section::new("one")
                            .group(group)
                            .number("a", "A", LENGTH, &mut a)
                            .show(ui),
                        Section::new("two")
                            .group(group)
                            .number("b", "Pneumatically", LENGTH, &mut b)
                            .show(ui),
                    ];
                });
            });
        }
        outs
    };
    let wide = draw(420.0);
    assert!(!wide[0].stacked && !wide[1].stacked);
    assert_eq!(
        wide[0].rows[0].rects.1.left(),
        wide[1].rows[0].rects.1.left(),
        "one column of controls"
    );
    // the second section's long word no longer fits beside its field; the first section's short one still would
    let narrow = draw(170.0);
    assert!(narrow[1].stacked);
    assert!(narrow[0].stacked, "the group stacks together");
}

/// An override the caller clears: the reset button shows while the row says it holds one, whatever the value, and the
/// output says the button was used.
#[test]
fn an_override_shows_its_reset_button_and_says_when_it_was_used() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    let mut v = 3.0;
    let mut out = SectionOutput::default();
    let frame = |events: Vec<Event>, t: f64, out: &mut SectionOutput, v: &mut f64| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                *out = Section::new("over")
                    .number("v", "Lift", LENGTH, v)
                    .reset(3.0)
                    .overridden(true)
                    .reset_tip("Back to 3 mm")
                    .show(ui);
            });
        });
    };
    for i in 0..3 {
        frame(vec![], 0.1 * i as f64, &mut out, &mut v);
    }
    let slot = out.rows[0].reset_slot.expect("a reset slot").center();
    let mut t = 1.0;
    for ev in [
        Event::PointerMoved(slot),
        Event::PointerButton {
            pos: slot,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos: slot,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ] {
        t += 0.1;
        frame(vec![ev], t, &mut out, &mut v);
        if out.rows[0].reset {
            break;
        }
    }
    assert!(
        out.rows[0].reset,
        "the button shows at the default value and says it was used"
    );
    assert!(out.rows[0].changed);
    assert_eq!(v, 3.0);
}

/// A wider label column (a card's, `label_min`) leaves less room on the line: a row that would share the line of the row
/// before gets its own when the two no longer fit, rather than running past the edge.
#[test]
fn a_wider_label_column_moves_a_row_beside_to_its_own_line() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    let lines = |label_min: f32| {
        let (mut a, mut b) = (10.5, 1.75);
        let mut out = SectionOutput::default();
        for i in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(460.0, 600.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    out = Section::new("beside")
                        .label_min(label_min)
                        .number("depth", "Depth", LENGTH, &mut a)
                        .number("pass", "Pass", LENGTH, &mut b)
                        .reset(2.0)
                        .beside()
                        .show(ui);
                });
            });
        }
        let r = &out.rows;
        let right = r
            .iter()
            .filter_map(|x| x.reset_slot)
            .map(|s| s.right())
            .fold(r[1].rects.1.right(), f32::max);
        assert!(right <= 460.0, "nothing runs past the edge ({right})");
        (r[1].rects.1.top() - r[0].rects.1.top()).abs() < 1.0
    };
    assert!(lines(0.0), "Depth and Pass share a line");
    assert!(!lines(160.0), "with a wider label column Pass gets its own");
}

/// Two rows share a line only when the whole line fits: label, gap, control and unit, the gap between the rows, then the
/// second label, gap, control and unit (the width proof found a pair 12 points too wide at text scale 1.5: one gap was not
/// counted). Swept across the widths where the pair stops fitting.
#[test]
fn a_shared_line_fits_its_section_at_every_width() {
    let ctx = styled(22.0);
    let mut shared = 0;
    for w in (380..=640).step_by(3) {
        let (mut a, mut b) = (120.0, 80.0);
        let (mut out, mut used, mut room) = (SectionOutput::default(), 0.0, 0.0);
        for i in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w as f32, 600.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    room = ui.max_rect().right();
                    out = Section::new("pair")
                        .number("w", "Width", LENGTH, &mut a)
                        .number("h", "Height", LENGTH, &mut b)
                        .beside()
                        .show(ui);
                    used = ui.min_rect().right();
                });
            });
        }
        assert!(
            used <= room + 0.5,
            "{w}: the line takes {used}, the section has {room}"
        );
        let r = &out.rows;
        shared += usize::from((r[1].rects.1.top() - r[0].rects.1.top()).abs() < 1.0);
    }
    assert!(shared > 0, "the pair shares a line where it fits");
}

/// A setting without a numeric field draws no row, and what is said about it (its reset, help, unit, place beside) does not
/// land on the row before it.
#[test]
fn what_is_said_about_a_setting_that_draws_nothing_stays_off_the_row_before() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    for s in [Setting::Shapes, Setting::Dir, Setting::Ramp] {
        let (mut a, mut b) = (1.0, 2.0);
        let mut out = SectionOutput::default();
        for i in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 600.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    out = Section::new("skip")
                        .number("a", "A", LENGTH, &mut a)
                        .setting(OpKind::Pocket, s, "Not a number", &mut b)
                        .reset(3.0)
                        .beside()
                        .show(ui);
                });
            });
        }
        assert_eq!(out.rows.len(), 1, "{s:?} draws no row");
        assert!(
            out.rows[0].reset_slot.is_none(),
            "{s:?}: its reset went to row a"
        );
    }
}

/// Hovering the label of a greyed-out row shows its help once, with the reason under it, whether the label is beside the
/// control or above it (the label also took the plain help from the control, so it showed twice).
#[test]
fn a_greyed_out_label_shows_its_help_once() {
    for w in [600.0, 140.0] {
        let ctx = styled(11.0 * 96.0 / 72.0);
        let mut v = 4.0;
        let (mut out, mut label) = (SectionOutput::default(), Rect::NOTHING);
        let mut seen = vec![];
        for i in 0..40 {
            let at = (i == 4).then(|| label.center());
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 600.0))),
                time: Some(0.1 * f64::from(i)),
                events: at.map(Event::PointerMoved).into_iter().collect(),
                ..Default::default()
            };
            let full = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    out = Section::new("off")
                        .number("d", "Depth of the cut below the top", LENGTH, &mut v)
                        .tip("HELPTEXT")
                        .off(Some("REASONTEXT"))
                        .show(ui);
                });
            });
            label = out.rows[0].rects.0;
            seen = full
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().contains("HELPTEXT") => {
                        Some(t.galley.text().to_string())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
        }
        assert_eq!(out.stacked, w < 200.0, "{w}");
        assert_eq!(seen.len(), 1, "{w}: {seen:?}");
        assert!(seen[0].contains("REASONTEXT"), "{w}: {seen:?}");
    }
}

/// A group whose widest label gets shorter (another language, another word) asks for one more frame, so the card does not keep
/// the wider column until the next input; a settled group asks for none.
#[test]
fn a_group_whose_column_shrinks_lays_itself_out_again() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    let group = egui::Id::unique("card");
    let (mut a, mut b) = (1.0, 2.0);
    let mut t = 0.0;
    let mut frame = |long: &str| {
        t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 600.0))),
            time: Some(t),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                Section::new("one")
                    .group(group)
                    .number("a", "A", LENGTH, &mut a)
                    .show(ui);
                Section::new("two")
                    .group(group)
                    .number("b", long, LENGTH, &mut b)
                    .show(ui);
            });
        });
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay == std::time::Duration::ZERO
    };
    for _ in 0..4 {
        frame("Pneumatically");
    }
    assert!(!frame("Pneumatically"), "a settled group asks for no frame");
    assert!(
        frame("B"),
        "the narrower column is laid out in the next frame"
    );
    let seq: Vec<bool> = (0..5).map(|_| frame("B")).collect();
    assert!(!seq[4], "and then it is settled {seq:?}");
}

/// A group whose widest section is gone (not just narrower) is laid out again with the sections that are left: no section of
/// it can tell within the frame, so the end of the frame does.
#[test]
fn a_group_whose_widest_section_goes_lays_itself_out_again() {
    let ctx = styled(11.0 * 96.0 / 72.0);
    let group = egui::Id::unique("card_gone");
    let (mut a, mut b) = (1.0, 2.0);
    let mut t = 0.0;
    let mut frame = |both: bool| {
        t += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(420.0, 600.0))),
            time: Some(t),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                Section::new("one")
                    .group(group)
                    .number("a", "A", LENGTH, &mut a)
                    .show(ui);
                if both {
                    Section::new("two")
                        .group(group)
                        .number("b", "Pneumatically", LENGTH, &mut b)
                        .show(ui);
                }
            });
        });
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay == std::time::Duration::ZERO
    };
    for _ in 0..4 {
        frame(true);
    }
    assert!(!frame(true), "a settled group asks for no frame");
    assert!(
        frame(false),
        "the column of the section that went is let go in the next frame"
    );
    let seq: Vec<bool> = (0..5).map(|_| frame(false)).collect();
    assert!(!seq[4], "and then it is settled {seq:?}");
}

/// Three words in a switch that does not fit beside its label go under it, and the rows around it keep their columns; where the
/// other rows do not fit either, all have their label above.
#[test]
fn one_switch_that_is_too_wide_does_not_stack_the_section() {
    use patiocnc_core::settings::Choice;
    const WAYS: &[Choice] = &[
        Choice {
            key: "a",
            label: "Operation",
            tip: None,
        },
        Choice {
            key: "b",
            label: "Tool",
            tip: None,
        },
        Choice {
            key: "c",
            label: "Size",
            tip: None,
        },
    ];
    let draw = |w: f32| {
        let ctx = styled(11.0 * 96.0 / 72.0);
        let (mut a, mut b) = (10.5, 2.0);
        let mut way = FieldValue::Choice("a");
        let fields = FieldContext::default();
        let mut out = SectionOutput::default();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 600.0))),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    out = Section::new("switch")
                        .number("a", "Finger width", LENGTH, &mut a)
                        .value("way", "Cutter", FieldKind::Choice(WAYS), &mut way, &fields)
                        .number("b", "Clearance", LENGTH, &mut b)
                        .show(ui);
                });
            });
        }
        out
    };
    let under = |r: &RowOutput| r.rects.0.bottom() <= r.rects.1.top() + 0.5;
    let layout = |w: f32| draw(w).rows.iter().map(under).collect::<Vec<_>>();
    assert_eq!(layout(420.0), [false; 3]);
    assert_eq!(layout(110.0), [true; 3]);
    let out = draw(280.0);
    let rows = &out.rows;
    assert_eq!(layout(280.0), [false, true, false]);
    assert!(!out.stacked);
    let x = |i: usize| (rows[i].rects.0.left(), rows[i].rects.1.left());
    assert_eq!(x(0), x(2), "one column");
    assert_eq!(
        x(1),
        (x(0).0, x(0).0),
        "the switch at the edge of the section"
    );
    assert!(rows[0].rects.1.bottom() < rows[1].rects.0.top());
    assert!(rows[1].rects.1.bottom() < rows[2].rects.0.top());
}

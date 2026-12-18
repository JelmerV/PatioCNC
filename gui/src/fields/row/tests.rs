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
        let slot = rows[0].reset.expect("a reset slot");
        let other = rows[2].reset.expect("a reset slot at the default too");
        assert!((other.left() - slot.left()).abs() < 0.5);
        assert!(rows[1].reset.is_none());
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
    let slot = r.out.rows[0].reset.expect("a reset slot");
    r.click_at(slot.center());
    assert_eq!(r.vals[0], 3.0, "the reset button puts the default back");
    let after: Vec<Rect> = r.out.rows.iter().map(|x| x.rects.1).collect();
    assert_eq!(before, after, "nothing moved");
    // at the default there is no button; the slot stays
    assert_eq!(r.out.rows[0].reset, Some(slot));
}

/// A pair beside each other shares a line only while the whole line fits: label, gap, control, two gaps, then the second
/// label, gap, control and unit (one gap was not counted, so a pair near the limit ran past the section's right edge).
/// Swept across the widths where the pair stops fitting.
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
            out.rows[0].reset.is_none(),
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

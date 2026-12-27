//! Tab in each stage: down the navigator, then down the inspector, then round again. The header, the bars and the drawing are not stops:
//! they have shortcuts, the menus and the command palette.
use super::*;

/// The control with the keyboard focus, and the side it is on.
fn stop(rig: &Rig) -> (egui::Id, Side, Rect) {
    let id = rig.ctx.memory(|m| m.focused()).expect("a control");
    let rect = rig.ctx.read_response(id).expect("it is drawn").rect;
    let (left, right) = (crate::LEFT_W, rig.width - crate::right_w(&rig.ctx));
    assert!(rect.top() >= crate::csd::HEADER_H, "{rect:?}");
    let side = match rect {
        r if r.right() <= left => Side::Left,
        r if r.left() >= right => Side::Right,
        r => panic!("{r:?} is on the drawing"),
    };
    (id, side, rect)
}

impl Rig {
    /// Every stop until Tab comes back to one of them, and which one that is.
    fn round(&mut self) -> (Vec<(egui::Id, Side, Rect)>, usize) {
        let mut stops: Vec<(egui::Id, Side, Rect)> = vec![];
        for _ in 0..200 {
            self.frame(vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            // it passes what Tab does not stop at one by one
            let mut still = 0;
            let mut at = None;
            while still < 4 {
                self.frame(vec![]);
                let now = self.ctx.memory(|m| m.focused());
                still = if now.is_some() && now == at {
                    still + 1
                } else {
                    0
                };
                at = now;
            }
            let next = stop(self);
            if let Some(back) = stops.iter().position(|s| s.0 == next.0) {
                return (stops, back);
            }
            stops.push(next);
        }
        panic!("Tab never comes round");
    }
}

/// Never back up; within a row the controls at its right end are taken from the right.
fn assert_down(stops: &[(egui::Id, Side, Rect)]) {
    for two in stops.windows(2) {
        let (a, b) = (two[0].2, two[1].2);
        assert!(b.center().y > a.top(), "{b:?} after {a:?}");
    }
}

fn walk(step: Step) {
    let mut rig = Rig::new(1354., 1.);
    // so that no part of a panel has to be scrolled to
    rig.height = 1600.;
    rig.app.ui.step = step;
    rig.settle();
    let (stops, back) = rig.round();
    let left = stops.iter().take_while(|s| s.1 == Side::Left).count();
    let (navigator, inspector) = stops.split_at(left);
    assert!(inspector.iter().all(|s| s.1 == Side::Right), "{step:?}");
    assert!(navigator.len() > 4 && inspector.len() > 4, "{step:?}");
    assert_down(navigator);
    if step == Step::Operations {
        // the form of an operation keeps Tab to itself until Esc; the button at its foot comes before it
        assert_down(&inspector[1..]);
        assert_eq!(back, left + 1);
        assert!(inspector[0].2.top() > inspector.last().unwrap().2.bottom());
        rig.escape();
        assert_eq!(rig.round().0[0].0, navigator[0].0);
    } else {
        assert_down(inspector);
        assert_eq!(back, 0);
    }
}

#[test]
fn tab_goes_down_design_from_the_navigator_to_the_inspector() {
    walk(Step::Design);
}

#[test]
fn tab_goes_down_operations_from_the_navigator_to_the_inspector() {
    walk(Step::Operations);
}

#[test]
fn tab_goes_down_preview_from_the_navigator_to_the_inspector() {
    walk(Step::Export);
}

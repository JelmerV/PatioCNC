//! `PATIOCNC_HIDE`: what a screenshot leaves out of the drawing and the 3D preview (`scenes.rs` hides the side panels).
use crate::app::App;

impl App {
    /// Hides the parts named in `list` (`machine`, `toolpaths`, `step`, `checks`) in the step the scene opens. Entering a step sets
    /// its overlays, so it is entered here first: the first frame would show the toolpaths again.
    pub(super) fn apply_hide_scene(&mut self, list: &str) {
        let hidden = |part: &str| list.split(',').any(|p| p.trim() == part);
        self.canvas.enter_step(self.ui.step);
        self.canvas.overlays.machine_area = !hidden("machine");
        self.canvas.overlays.toolpath &= !hidden("toolpaths");
        self.ui.v3.hide_step = hidden("step");
        self.ui.v3.hide_checks = hidden("checks");
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, Step};
    use crate::scenes::Scenes;

    #[test]
    fn hidden_toolpaths_stay_hidden_when_the_scene_opens_a_later_step() {
        for (hide, shown) in [("left,toolpaths,step,checks", false), ("left", true)] {
            let scenes = Scenes {
                step: Some("export".into()),
                hide: Some(hide.into()),
                ..Scenes::default()
            };
            let mut a = App::with(None, &scenes);
            assert_eq!(a.ui.step, Step::Export);
            // what the first frame does
            a.canvas.enter_step(a.ui.step);
            assert_eq!(a.canvas.overlays.toolpath, shown, "{hide}");
            assert_eq!(a.ui.v3.hide_step && a.ui.v3.hide_checks, !shown);
        }
    }
}

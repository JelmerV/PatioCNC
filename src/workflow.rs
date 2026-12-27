//! The three steps of a job, `Design` → `Operations` → `Export` (shown as *Preview*), and what each step has: which side panels,
//! whether toolpaths are generated, and which step an action belongs to. The GUI asks these; nothing here knows about the interface.

/// One step of the workflow, shown as the centred tabs of the header bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Step {
    /// Drawing and job setup (machine, stock).
    #[default]
    Design,
    /// Operations, tabs, start points and clamps on the drawing.
    Operations,
    /// *Preview*: the 3D simulation, what the job will do and its G-code. The key it is saved under is from when it was called Export.
    Export,
}

/// Every step, in order.
pub const STEPS: [Step; 3] = [Step::Design, Step::Operations, Step::Export];

impl Step {
    /// The name kept in `workspaces.json` and the settings, and read by `PATIOCNC_STEP`.
    pub fn as_str(self) -> &'static str {
        match self {
            Step::Design => "design",
            Step::Operations => "operations",
            Step::Export => "export",
        }
    }
    /// Reads `as_str`'s names; anything else (an old or damaged value) is `Design`.
    pub fn parse(s: &str) -> Step {
        match s.trim().to_ascii_lowercase().as_str() {
            "operations" => Step::Operations,
            "export" => Step::Export,
            _ => Step::Design,
        }
    }
    /// The label key of the step's tab (translated where shown).
    pub fn label(self) -> &'static str {
        match self {
            Step::Design => crate::i18n::n_("Design"),
            Step::Operations => crate::i18n::n_("Operations"),
            Step::Export => crate::i18n::n_("Preview"),
        }
    }
}

/// The step an action belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOf {
    Design,
    Operations,
    Export,
    /// Works in every step without switching.
    Any,
}

/// The step to switch to before running an action of `of` while in `now`: `Some` when the action belongs to another step.
pub fn step_for(of: StepOf, now: Step) -> Option<Step> {
    let want = match of {
        StepOf::Design => Step::Design,
        StepOf::Operations => Step::Operations,
        StepOf::Export => Step::Export,
        StepOf::Any => return None,
    };
    (want != now).then_some(want)
}

/// Whether `step` needs toolpath generation without waiting for idle time.
pub fn generates(step: Step) -> bool {
    step != Step::Design
}

/// The side panels `step` has: (left, right). The user's toggles can hide one of these, never show another.
pub fn panels(step: Step) -> (bool, bool) {
    match step {
        Step::Design | Step::Operations | Step::Export => (true, true),
    }
}

/// Why the selected shapes are not deleted in `step` while its left panel lists the operations (`operations`): in *Preview* that list
/// only shows the job, and what is selected in the drawing is not on screen.
pub fn delete_why(step: Step, operations: bool) -> crate::why::Reason {
    (step == Step::Export && operations).then(|| {
        crate::i18n::n_("Preview only shows the operations: delete in Design or Operations")
    })
}

/// What a press on the canvas may start in a step: the canvas asks before it starts a drag or a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasPolicy {
    /// Moving, resizing and rotating shapes (and the imported model and the backdrop) by dragging them or their handles, and
    /// nudging them with the arrow keys.
    pub move_shapes: bool,
    /// Drawing tools (line, rectangle, text…).
    pub draw: bool,
    /// Editing the points of a shape.
    pub edit_points: bool,
    /// Placing and dragging manual holding tabs.
    pub tabs: bool,
    /// Dragging a profile's start marker.
    pub start_points: bool,
    /// Moving clamps.
    pub clamps: bool,
    /// A click on a placed Part picks the feature (the Part's shape, on every instance at once) instead of the whole instance.
    pub features: bool,
}

/// The canvas rules of `step`. `Design` draws and moves; `Operations` is pick-safe: a click selects and never moves, unless the
/// user turns `arrange` on, and its own handles are tabs, start points and clamps; `Export` has no 2D canvas.
pub fn canvas_policy(step: Step, arrange: bool) -> CanvasPolicy {
    match step {
        Step::Design => CanvasPolicy {
            move_shapes: true,
            draw: true,
            edit_points: true,
            tabs: false,
            start_points: false,
            clamps: false,
            features: false,
        },
        Step::Operations => CanvasPolicy {
            move_shapes: arrange,
            draw: false,
            edit_points: false,
            tabs: true,
            start_points: true,
            clamps: true,
            features: !arrange,
        },
        Step::Export => CanvasPolicy {
            move_shapes: false,
            draw: false,
            edit_points: false,
            tabs: false,
            start_points: false,
            clamps: false,
            features: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_unknown_reads_as_design() {
        for s in STEPS {
            assert_eq!(Step::parse(s.as_str()), s);
        }
        assert_eq!(Step::parse(" Export "), Step::Export);
        for old in ["", "split", "preview", "3d", "ops"] {
            assert_eq!(Step::parse(old), Step::Design, "{old}");
        }
        assert_eq!(Step::default(), Step::Design);
    }

    #[test]
    fn an_action_of_another_step_switches_and_any_never_does() {
        assert_eq!(
            step_for(StepOf::Design, Step::Operations),
            Some(Step::Design)
        );
        assert_eq!(step_for(StepOf::Export, Step::Design), Some(Step::Export));
        assert_eq!(step_for(StepOf::Operations, Step::Operations), None);
        for s in STEPS {
            assert_eq!(step_for(StepOf::Any, s), None);
        }
    }

    #[test]
    fn design_pauses_generation() {
        assert!(!generates(Step::Design));
        assert!(generates(Step::Operations) && generates(Step::Export));
    }

    #[test]
    fn each_step_has_its_panels() {
        assert_eq!(panels(Step::Design), (true, true));
        assert_eq!(panels(Step::Operations), (true, true));
        assert_eq!(panels(Step::Export), (true, true));
    }

    #[test]
    fn preview_keeps_its_saved_key() {
        assert_eq!(
            (Step::Export.as_str(), Step::Export.label()),
            ("export", "Preview")
        );
    }

    #[test]
    fn delete_waits_for_a_step_that_shows_what_goes() {
        assert!(delete_why(Step::Export, true).is_some());
        assert_eq!(delete_why(Step::Export, false), None);
        for operations in [true, false] {
            assert_eq!(delete_why(Step::Design, operations), None);
            assert_eq!(delete_why(Step::Operations, operations), None);
        }
    }

    #[test]
    fn operations_is_pick_safe_until_arrange_is_on() {
        let ops = canvas_policy(Step::Operations, false);
        assert!(
            !ops.move_shapes && !ops.draw && !ops.edit_points,
            "a click in Operations never moves or reshapes"
        );
        assert!(
            ops.tabs && ops.start_points && ops.clamps,
            "its own handles stay"
        );
        assert!(
            canvas_policy(Step::Operations, true).move_shapes,
            "Arrange moves shapes"
        );
        assert!(
            ops.features && !canvas_policy(Step::Operations, true).features,
            "a click picks a Part's feature, or with Arrange the whole instance"
        );
        let design = canvas_policy(Step::Design, false);
        assert!(design.move_shapes && design.draw && design.edit_points && !design.clamps);
        assert_eq!(
            canvas_policy(Step::Design, true),
            design,
            "Arrange means nothing in Design"
        );
        assert!(!canvas_policy(Step::Export, true).move_shapes);
    }
}

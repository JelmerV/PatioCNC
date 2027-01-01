//! Point editing: moving, adding and removing the points of a shape.
use super::*;
use patiocnc_core::ids::ObjectId;

// ------------------------------------------------------------------- point editing

/// Switches tool. Leaves point editing; the node tool starts on the selected shape when there is exactly one.
pub(super) fn set_mode(app: &mut App, m: Mode) {
    // one tool at a time: another tool closes the windows of the selection tools, and leaving Text closes its window.
    // Select is how the shapes for those tools are picked, so it leaves them open.
    let tile_edit = app.tools.tile_fill.open
        && app.tools.tile_fill.edit_tile
        && matches!(
            m,
            Mode::Node | Mode::Line | Mode::Path | Mode::Rect | Mode::Ellipse | Mode::Polygon
        );
    if m != Mode::Select
        && !tile_edit
        && !(m == Mode::Node && app.tools.tile_fill.keeps_node_tool())
    {
        app.close_tool_windows();
    }
    if m != Mode::Text {
        app.close_text_window();
    }
    app.canvas.mode = m;
    app.canvas.poly.clear();
    app.canvas.pen.clear();
    app.canvas.tab_edit = None;
    app.canvas.leave_node_edit();
    // the drawing tools start from a clean slate: nothing stays selected behind the new shape
    if super::tools::of(m).clears_selection {
        app.doc.sel_mut().clear();
    }
    // the text window opens with the tool, so a position can be typed without clicking first
    if m == Mode::Text {
        app.tools.text.open = true;
        app.tools.text.focus = true;
    }
    if m == Mode::Node && app.doc.selection().len() == 1 {
        if let Some(&id) = app.doc.selection().iter().next() {
            enter_node_edit(app, id);
        }
    }
}

pub(super) fn enter_node_edit(app: &mut App, id: ObjectId) {
    let Some(l) = app.doc.data().loops.iter().find(|l| l.id == id) else {
        let in_groups = app.doc.data().parts.iter().flat_map(|p| &p.loops);
        if in_groups
            .into_iter()
            .any(|l| l.id == id && !shapes::is_point(l))
        {
            app.blocked(patiocnc_core::i18n::tr(patiocnc_core::why::GROUP_POINTS));
        }
        return;
    };
    if shapes::is_point(l) {
        return;
    }
    // a locked shape and a linked result cannot be reshaped: the message bar says why
    let why = patiocnc_core::why::edit_points(app.doc.data(), l);
    if let Some(why) = why {
        app.canvas.mode = Mode::Select;
        app.canvas.leave_node_edit();
        app.say(crate::app::Level::Info, patiocnc_core::i18n::tr(why).into());
        return;
    }
    app.canvas.mode = Mode::Node;
    app.canvas.poly.clear();
    app.canvas.leave_node_edit();
    app.canvas.node_edit = Some(id);
    app.canvas.tab_edit = None;
    app.doc.sel_mut().clear();
    app.doc.sel_mut().insert(id);
}

impl App {
    /// A click of Edit points at `w`, beside the points and edges of shape `now`: the shape there is edited instead. One of a group
    /// says that the group is opened for that, and changes nothing. False when no other shape is there.
    pub(super) fn edit_points_at(&mut self, w: [f64; 2], tol: f64, now: Option<ObjectId>) -> bool {
        match self.pick_loose(w, tol) {
            Some(h) if Some(h) == now => return false,
            Some(h) => enter_node_edit(self, h),
            None if self.group_shape_at(w, tol) => {
                self.blocked(patiocnc_core::i18n::tr(patiocnc_core::why::GROUP_POINTS));
            }
            None => return false,
        }
        true
    }
}

/// Index of the point under the pointer, if any (8 px reach).
pub(super) fn node_at(app: &App, pts: &[[f64; 2]], w: [f64; 2]) -> Option<usize> {
    let s = app.canvas.scale as f64;
    pts.iter()
        .enumerate()
        .map(|(i, p)| (i, (p[0] - w[0]).hypot(p[1] - w[1]) * s))
        .filter(|(_, d)| *d <= 8.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tool_window_tests {
    use super::*;
    use crate::app::ToolWin;

    fn open_count(a: &App) -> usize {
        [
            a.tools.host.is_open(patiocnc_core::tools::align::ID),
            a.tools.host.is_open(patiocnc_core::tools::combine::ID),
            a.tools.array.open,
            a.tools.host.is_open(patiocnc_core::tools::offset::ID),
            a.tools.host.is_open(patiocnc_core::tools::corners::ID),
            a.tools.host.is_open(patiocnc_core::tools::clean::ID),
        ]
        .iter()
        .filter(|o| **o)
        .count()
    }

    #[test]
    fn opening_a_tool_window_closes_the_others() {
        let mut a = App::new(None);
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
        a.open_tool_window(ToolWin::Array);
        assert!(
            a.tools.array.open
                && !a.tools.host.is_open(patiocnc_core::tools::combine::ID)
                && open_count(&a) == 1
        );
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::clean::ID));
        assert!(a.tools.host.is_open(patiocnc_core::tools::clean::ID) && open_count(&a) == 1);
    }

    #[test]
    fn a_drawing_tool_closes_the_selection_tool_windows_but_select_does_not() {
        let mut a = App::new(None);
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        set_mode(&mut a, Mode::Select);
        assert!(
            a.tools.host.is_open(patiocnc_core::tools::offset::ID),
            "Select is how the shapes are picked"
        );
        set_mode(&mut a, Mode::Rect);
        assert_eq!(open_count(&a), 0);
        assert_eq!(a.canvas.mode, Mode::Rect);
    }

    #[test]
    fn text_and_the_selection_tools_exclude_each_other() {
        let mut a = App::new(None);
        set_mode(&mut a, Mode::Text);
        assert!(a.tools.text.open && a.canvas.mode == Mode::Text);
        assert!(a.tools.text.focus, "its field takes the keyboard");
        a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
        assert!(
            !a.tools.text.open
                && a.canvas.mode == Mode::Select
                && a.tools.host.is_open(patiocnc_core::tools::combine::ID)
        );
        set_mode(&mut a, Mode::Text);
        assert!(a.tools.text.open && !a.tools.host.is_open(patiocnc_core::tools::combine::ID));
        set_mode(&mut a, Mode::Line);
        assert!(!a.tools.text.open);
        // leaving Text for Select closes the Text window as well
        set_mode(&mut a, Mode::Text);
        set_mode(&mut a, Mode::Select);
        assert!(!a.tools.text.open);
    }

    #[test]
    fn the_toolbar_buttons_toggle_one_window_at_a_time() {
        let mut a = App::new(None);
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        assert!(
            a.tools.host.is_open(patiocnc_core::tools::offset::ID)
                && !a.tools.host.is_open(patiocnc_core::tools::corners::ID)
                && open_count(&a) == 1
        );
        a.toggle_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        assert_eq!(open_count(&a), 0);
    }

    #[test]
    fn any_other_way_of_opening_a_second_window_leaves_only_the_newest() {
        let mut a = App::new(None);
        a.tools.host.open = Some(patiocnc_core::tools::offset::ID);
        a.one_tool_window();
        // a window opened by a path that does not know the rule
        a.tools.array.open = true;
        a.one_tool_window();
        assert!(
            a.tools.array.open
                && !a.tools.host.is_open(patiocnc_core::tools::offset::ID)
                && open_count(&a) == 1
        );
        a.tools.host.open = Some(patiocnc_core::tools::corners::ID);
        a.one_tool_window();
        assert!(a.tools.host.is_open(patiocnc_core::tools::corners::ID) && open_count(&a) == 1);
    }
}

//! What a click on the canvas takes: the core picker, plus the repeats that Tile Fill shows.
use super::*;
use patiocnc_core::model::LoopData;
use patiocnc_core::pick::{self, Hit};
use patiocnc_core::selection::Selection;

impl App {
    /// The shape whose outline is nearest to `p`, for picking one that need not be selected (a path to follow, points to edit). In
    /// Operations (without Arrange) a placed Part gives its feature, elsewhere the whole instance.
    pub fn pick_shape(&self, p: [f64; 2], tol: f64) -> Option<ObjectId> {
        self.pick_edge(p, tol, &Default::default())
            .map(|h| h.id(self.ui.canvas_policy().features))
    }

    /// What a click on `hit` selects: a loose shape, in Design the whole group, and in Operations (without Arrange) the shape in it, but
    /// for a group made with Group, which is one thing there too (`pick::whole_group`).
    pub fn picked_id(&self, hit: &Hit) -> ObjectId {
        let features = self.ui.canvas_policy().features;
        let whole = features.then(|| pick::whole_group(self.doc.data(), hit));
        whole.flatten().unwrap_or_else(|| hit.id(features))
    }

    /// Whether a group on the drawing is selected, alone or with others.
    pub fn selection_has_group(&self) -> bool {
        let sel = self.doc.selection();
        self.doc
            .data()
            .instances
            .iter()
            .any(|i| sel.contains(&i.id))
    }

    /// What the Select tool takes at `p`: the outline it touches (a selected one when outlines lie on each other), else the selected
    /// shape it is inside.
    pub fn pick_target(&self, p: [f64; 2], tol: f64) -> Option<Hit> {
        let sel = self.doc.selection();
        self.pick_edge(p, tol, sel)
            .or_else(|| {
                let features = self.ui.canvas_policy().features;
                pick::selected_inside(self.doc.data(), p, features, sel)
            })
            .or_else(|| {
                self.pick_repeat(|repeats| {
                    repeats
                        .iter()
                        .position(|l| sel.contains(&l.id) && shapes::point_in_loop(l, p))
                })
            })
    }

    fn pick_edge(&self, p: [f64; 2], tol: f64, sel: &Selection) -> Option<Hit> {
        let features = self.ui.canvas_policy().features;
        pick::edge(self.doc.data(), p, tol, features, sel)
            .or_else(|| self.pick_repeat(|repeats| shapes::pick(repeats, p, tol)))
    }

    /// The master shape of the repeat that `find` picks, while Tile Fill shows its master tile.
    fn pick_repeat(&self, find: impl Fn(&[LoopData]) -> Option<usize>) -> Option<Hit> {
        let (_, repeats) = crate::tile_fill::tile_scene(&self.tools.tile_fill, self.doc.data())?;
        let shape = repeats.get(find(&repeats)?)?.id;
        Some(Hit {
            shape,
            instance: None,
        })
    }
}

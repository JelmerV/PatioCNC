//! What a click on the canvas takes: the core picker, plus the repeats that Tile Fill shows.
use super::*;
use patiocnc_core::model::LoopData;
use patiocnc_core::pick::{self, Hit};
use patiocnc_core::selection::Selection;

impl App {
    /// The shape whose outline is nearest to `p`, for picking one that need not be selected (a path to follow, points to edit). In
    /// Operations (without Arrange) a placed Part gives its feature, elsewhere the whole instance.
    #[cfg(test)]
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

    /// The loose shape whose outline is nearest to `p`, for a tool that changes loose shapes only.
    pub fn pick_loose(&self, p: [f64; 2], tol: f64) -> Option<ObjectId> {
        pick::edge_of(self.doc.data(), p, tol, |h| h.instance.is_none())
            .or_else(|| self.pick_repeat(|repeats| shapes::pick(repeats, p, tol)))
            .map(|h| h.shape)
    }

    /// Whether a shape of a group is within reach of `p`.
    pub fn group_shape_at(&self, p: [f64; 2], tol: f64) -> bool {
        pick::edge_of(self.doc.data(), p, tol, |h| h.instance.is_some()).is_some()
    }

    /// The nearest shape to `p` that a path can be read from: a loose one, or one in a group that is in one place only.
    pub fn pick_path(&self, p: [f64; 2], tol: f64) -> Option<Hit> {
        pick::edge_of(self.doc.data(), p, tol, |h| {
            self.shape_in_place(h.shape).is_some()
        })
        .or_else(|| self.pick_repeat(|repeats| shapes::pick(repeats, p, tol)))
    }

    /// Runs `f` on the shapes that shape `id` is among, where they are on the stock: the drawing's, or with those of its group loose.
    /// None when the shape is gone, or in a group with linked copies or in a live array.
    pub fn among<R>(
        &self,
        id: ObjectId,
        f: impl FnOnce(&patiocnc_core::ProjectData) -> R,
    ) -> Option<R> {
        let one = Selection::from([id]);
        let ctx = patiocnc_core::tools::ToolContext {
            selection: &one,
            ..patiocnc_core::tools::ToolContext::of(&self.doc)
        };
        match ctx.lifted() {
            Some(l) => l.ok().map(|l| f(&l.data)),
            None => Some(f(self.doc.data())),
        }
    }

    /// Shape `id` where it is on the stock ([`App::among`]).
    pub fn shape_in_place(&self, id: ObjectId) -> Option<LoopData> {
        self.among(id, |d| d.loops.iter().find(|l| l.id == id).cloned())?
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

    /// The shape that a click at `p` finds selected by its own id, also one in a group where a click takes the whole group: the outline
    /// it touches, else the one it is inside.
    pub fn pick_selected(&self, p: [f64; 2], tol: f64) -> Option<Hit> {
        let sel = self.doc.selection();
        pick::target(self.doc.data(), p, tol, true, sel).filter(|h| sel.contains(&h.shape))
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

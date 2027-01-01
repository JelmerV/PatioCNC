//! Previews for the tools that change the drawing: the tool is run for real on a scratch copy, what it would change is kept as a
//! "ghost" drawn over the canvas, and everything is put back. Applying then does exactly what the ghost showed.
use crate::app::App;
use patiocnc_core::expand::{CellId, ShapeRef};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::LoopData;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

/// Drawings with more shapes than this get no preview: comparing before and after would make typing sluggish.
pub(crate) const MAX_SHAPES: usize = 2000;

/// One shape of one copy in a live array: the original, the group it is in, and the cell.
pub type ArrayCopy = (ObjectId, Option<ObjectId>, CellId);

/// The copy that `from` is, if it is one.
pub fn array_copy(from: &ShapeRef) -> Option<ArrayCopy> {
    Some((from.shape, from.within, from.cell?))
}

#[derive(Default)]
pub struct Ghost {
    /// Which tool the ghost belongs to ("" when there is none).
    pub owner: &'static str,
    key: u64,
    /// The key says nothing: what it shows is out of date.
    again: bool,
    /// What the tool would add or change.
    pub loops: Vec<LoopData>,
    /// Shapes of the drawing the tool would replace or remove: drawn faded while the ghost shows.
    pub hide: BTreeSet<usize>,
    /// The same for shapes of placed groups, by id.
    pub hide_placed: BTreeSet<ObjectId>,
    /// The copies in live arrays that it would replace or remove; those that stay as they are keep being drawn.
    pub hide_copies: BTreeSet<ArrayCopy>,
    /// The sheets it would add, mm.
    pub sheets: Vec<[f64; 4]>,
    /// They were not looked for on the screen yet: the view zooms out when they are not all in it.
    pub sheets_unseen: bool,
    /// What the tool says about the result (shapes too small, nothing to do...).
    pub note: Option<String>,
}

impl Ghost {
    pub fn clear(&mut self) {
        *self = Ghost::default();
    }
    pub fn clear_if(&mut self, owner: &str) {
        if self.owner == owner {
            self.clear();
        }
    }
    /// Draws the ghost of `owner` again the next time; until then it shows what it did.
    pub fn again_if(&mut self, owner: &str) {
        self.again |= self.owner == owner;
    }
    pub fn note_of(&self, owner: &str) -> Option<&str> {
        if self.owner == owner {
            self.note.as_deref()
        } else {
            None
        }
    }
}

impl App {
    /// Shows what `run` (a tool's real apply) would do. `params` are the tool's settings: the preview is redone when they, the
    /// selection or the selected shapes change, and left alone otherwise.
    pub fn preview(
        &mut self,
        owner: &'static str,
        params: &[u64],
        run: impl FnOnce(&mut App) -> Option<String>,
    ) {
        if !self.canvas.preview_on {
            self.canvas.ghost.clear_if(owner);
            return;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        owner.hash(&mut h);
        params.hash(&mut h);
        self.doc.data().loops.len().hash(&mut h);
        self.doc.selection().hash(&mut h);
        for l in &self.doc.data().loops {
            if self.doc.selection().contains(&l.id) {
                l.id.hash(&mut h);
                l.pts.hash(&mut h);
                l.c.hash(&mut h);
            }
        }
        let key = h.finish();
        self.ghost_for(owner, key, |a| {
            // run the tool on a scratch copy of the document (same project and selection, empty history) and put the real one
            // back untouched: its data, history, selection, edit version and unsaved-changes flag
            let (gen_pending, note, error) = (
                a.tp.state.gen_pending,
                a.ui.note.clone(),
                (a.ui.error.clone(), a.ui.banner_level.clone()),
            );
            let orig = a.doc.take_scratch();
            a.canvas.previewing = true;
            let msg = run(a);
            a.canvas.previewing = false;
            let after = a.doc.restore_scratch(orig);
            a.tp.state.gen_pending = gen_pending;
            a.ui.note = note;
            (a.ui.error, a.ui.banner_level) = error;
            Some((after, msg))
        });
    }

    /// Sets the ghost of `owner` for inputs `key` (left alone when it already shows them): `after` gives the project as the tool
    /// would leave it and what the tool says, or `None` for no ghost. The registered tools' host (`toolhost`) and [`App::preview`]
    /// share it.
    pub fn ghost_for(
        &mut self,
        owner: &'static str,
        key: u64,
        after: impl FnOnce(&mut App) -> Option<(patiocnc_core::model::ProjectData, Option<String>)>,
    ) {
        let ghost = &self.canvas.ghost;
        if ghost.owner == owner && ghost.key == key && !ghost.again {
            return;
        }
        if shapes_drawn(self.doc.data()) > MAX_SHAPES {
            self.canvas.ghost = Ghost {
                owner,
                key,
                note: Some(patiocnc_core::i18n::tr("Too many shapes for a preview.").into()),
                ..Default::default()
            };
            return;
        }
        let Some((after, msg)) = after(self) else {
            self.canvas.ghost.clear_if(owner);
            return;
        };
        let had: BTreeSet<ObjectId> = self.doc.data().sheets.iter().map(|s| s.id).collect();
        let sheets: Vec<[f64; 4]> = (patiocnc_core::sheets::all(&after).iter().skip(1))
            .filter(|s| !had.contains(&s.id))
            .map(|s| s.rect())
            .collect();
        // what changed: shapes only in the result are the ghost, shapes only in the drawing are faded
        let before_exp = patiocnc_core::expand::for_cutting(self.doc.data());
        let after_exp = patiocnc_core::expand::cutting(&after);
        let mut used = vec![false; after_exp.loops.len()];
        let (mut hide, mut hide_placed) = (BTreeSet::new(), BTreeSet::new());
        let mut hide_copies = BTreeSet::new();
        let of = &before_exp.provenance;
        for (i, l) in before_exp.data.loops.iter().enumerate() {
            match after_exp
                .loops
                .iter()
                .enumerate()
                .position(|(k, a)| !used[k] && a == l)
            {
                Some(k) => used[k] = true,
                None => match of.get(i) {
                    Some(r) if r.cell.is_some() => hide_copies.extend(array_copy(r)),
                    Some(r) if r.instance.is_some() => {
                        hide_placed.insert(r.shape);
                    }
                    Some(r) => {
                        let loose = &self.doc.data().loops;
                        hide.extend(loose.iter().position(|l| l.id == r.shape));
                    }
                    None => {}
                },
            }
        }
        let loops: Vec<LoopData> = after_exp
            .into_owned()
            .loops
            .into_iter()
            .zip(used)
            .filter(|(_, u)| !*u)
            .map(|(l, _)| l)
            .collect();
        self.canvas.ghost = Ghost {
            owner,
            key,
            again: false,
            loops,
            hide,
            hide_placed,
            hide_copies,
            // a better plan with as many leaves the view as it is
            sheets_unseen: sheets.len() > self.canvas.ghost.sheets.len(),
            sheets,
            note: msg,
        };
    }
}

/// The shapes as they are cut, those of groups and live arrays included, as far as is needed to know there are too many.
fn shapes_drawn(d: &patiocnc_core::model::ProjectData) -> usize {
    match d.loops.len() {
        n if n > MAX_SHAPES || d.instances.is_empty() => n,
        _ => patiocnc_core::expand::cutting(d).loops.len(),
    }
}

pub fn bits(v: f64) -> u64 {
    v.to_bits()
}

#[cfg(test)]
mod tests {
    use super::*;
    use patiocnc_core::shapes;

    #[test]
    fn a_preview_shows_the_result_and_leaves_the_project_alone() {
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.loops = vec![shapes::new_poly(
                &[[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]],
                true,
                None,
            )
            .unwrap()]
        });
        let first = a.doc.data().loops[0].id;
        a.doc.set_selection([first].into_iter().collect());
        a.tools.array.cols = 3.0;
        let (before, undo, modified, edit_ver) = (
            a.doc.data().clone(),
            a.doc.history().undo_len(),
            a.doc.dirty(),
            a.doc.edit_ver(),
        );
        a.preview("array", &[3], |x| x.array_selection());
        assert_eq!(a.canvas.ghost.loops.len(), 2, "two more copies are shown");
        assert!(
            a.canvas.ghost.hide.is_empty(),
            "an array keeps its originals"
        );
        assert!(*a.doc.data() == before, "the drawing is untouched");
        assert_eq!(a.doc.history().undo_len(), undo, "nothing to undo");
        assert_eq!(a.doc.dirty(), modified);
        assert_eq!(
            a.doc.edit_ver(),
            edit_ver,
            "a preview must not invalidate edit-keyed caches"
        );
        assert_eq!(a.doc.selection().len(), 1);
        // a tool that replaces the shape fades the original
        use patiocnc_core::tools::corners;
        let chamfer = corners::DESCRIPTOR;
        a.tools.host.set(
            chamfer.id,
            corners::CORNER,
            patiocnc_core::settings::FieldValue::Choice(corners::CHAMFER),
            &Default::default(),
        );
        a.shape_tool_preview(&corners::CORNERS_TOOL);
        assert_eq!(a.canvas.ghost.hide.len(), 1);
        assert_eq!(a.canvas.ghost.loops.len(), 1);
        assert_eq!(
            a.doc.edit_ver(),
            edit_ver,
            "a replacing preview must also keep edit_ver unchanged"
        );
        // switched off: no ghost
        a.canvas.preview_on = false;
        a.shape_tool_preview(&corners::CORNERS_TOOL);
        assert!(a.canvas.ghost.loops.is_empty());
    }
}

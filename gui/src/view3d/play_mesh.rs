//! The 3D toolpath while it plays, without tessellating every move each frame.
//!
//! As the play position moves, only the colour of the moves it passes changes: those before it are drawn as executed, those after
//! it faint. So the toolpath is tessellated twice, once with every move executed and once with none, and each frame is put together
//! from the first mesh up to the play position and the second from it, with only the run of moves at the play position tessellated
//! again. The pieces, drawn in order, are the mesh `build_3d_toolpath_mesh` makes, vertex for vertex (a test compares them), for a
//! toolpath without pens (a pen's stroke in progress splits the mesh; those keep the full build).
use super::{p3, Cam, ToolpathStyle};
use eframe::egui::{self, epaint::Tessellator, Stroke};
use patiocnc_core::replay::Replay;
use patiocnc_core::toolpath::Move;

/// How many moves at least between two places a walk can be started again from (fewer: less memory, more to tessellate per frame).
const EVERY: usize = 32;

/// A place in a walk where no run of moves is open: the next move starts with an empty path and this run key, and the mesh so far
/// has `ni` indices and `nv` vertices.
#[derive(Clone, Copy)]
struct Checkpoint {
    i: usize,
    key: Option<(usize, bool)>,
    ni: usize,
    nv: usize,
}

/// The whole toolpath tessellated with every move executed (or none), with the places a walk can start again from.
pub(super) struct Walked {
    mesh: egui::Mesh,
    cps: Vec<Checkpoint>,
}

/// Both walks of one toolpath, for one camera and style.
pub(super) struct PlayMesh {
    executed: Walked,
    to_come: Walked,
}

/// The moves walked in order as `build_3d_toolpath_mesh` walks them when there is no pen: consecutive cutting moves of one operation
/// and state are one path (a run), drawn when the run ends.
struct Walk<'a> {
    cam: &'a Cam,
    style: &'a ToolpathStyle,
    tess: Tessellator,
    mesh: egui::Mesh,
    path: egui::epaint::PathShape,
    key: Option<(usize, bool)>,
}

impl<'a> Walk<'a> {
    fn new(
        cam: &'a Cam,
        style: &'a ToolpathStyle,
        tess: Tessellator,
        key: Option<(usize, bool)>,
    ) -> Self {
        Self {
            cam,
            style,
            tess,
            mesh: egui::Mesh::default(),
            path: egui::epaint::PathShape::line(Vec::with_capacity(256), Stroke::NONE),
            key,
        }
    }

    fn flush(&mut self) {
        if self.path.points.len() >= 2 {
            if let Some((op, executed)) = self.key {
                let c = crate::theme::op_color(op, self.style.dark);
                let hot = self.style.hot_ops.get(op).copied().unwrap_or(false);
                let (c, wd) = if hot {
                    (c, 2.8_f32)
                } else if executed {
                    (c, 1.6_f32)
                } else {
                    (c.gamma_multiply(0.35), 1.0_f32)
                };
                self.path.stroke = Stroke::new(wd, c).into();
                self.tess.tessellate_path(&self.path, &mut self.mesh);
            }
        }
        self.path.points.clear();
    }

    fn step(&mut self, m: &Move, executed: bool) {
        if self.style.skip.get(m.op).copied().unwrap_or(false) {
            self.flush();
            self.key = None;
            return;
        }
        if !m.cut {
            self.flush();
            self.key = None;
            if self.style.show_rapids {
                if let (Some(a), Some(b)) = (self.cam.p(p3(m.from)), self.cam.p(p3(m.to))) {
                    let grey = super::rapid_grey(executed);
                    self.tess.tessellate_line_segment(
                        [a, b],
                        Stroke::new(1.0_f32, grey),
                        &mut self.mesh,
                    );
                }
            }
            return;
        }
        if !self.style.show_toolpath {
            self.flush();
            self.key = None;
            return;
        }
        let key = (m.op, executed);
        if self.key != Some(key) {
            self.flush();
            self.key = Some(key);
        }
        let (Some(a), Some(b)) = (self.cam.p(p3(m.from)), self.cam.p(p3(m.to))) else {
            self.flush();
            return;
        };
        if self.path.points.is_empty() {
            self.path.points.push(a);
        }
        self.path.points.push(b);
    }

    fn checkpoint(&self, i: usize) -> Checkpoint {
        Checkpoint {
            i,
            key: self.key,
            ni: self.mesh.indices.len(),
            nv: self.mesh.vertices.len(),
        }
    }
}

/// Whether a toolpath drawn in `style` can be put together this way: no operation draws with a pen.
pub(super) fn applies(style: &ToolpathStyle) -> bool {
    style.pen_dia.iter().all(Option::is_none)
}

impl PlayMesh {
    /// Tessellates the toolpath both ways (twice the work of one frame, done once while the camera and style stay the same).
    pub(super) fn new(o: &Replay, cam: &Cam, style: &ToolpathStyle, ctx: &egui::Context) -> Self {
        let walk = |executed: bool| {
            let mut w = Walk::new(cam, style, style.tessellator(ctx), None);
            let mut cps = Vec::new();
            for (i, m) in o.moves.iter().enumerate() {
                if w.path.points.is_empty()
                    && cps.last().is_none_or(|c: &Checkpoint| i - c.i >= EVERY)
                {
                    cps.push(w.checkpoint(i));
                }
                w.step(m, executed);
            }
            w.flush();
            Walked { mesh: w.mesh, cps }
        };
        Self {
            executed: walk(true),
            to_come: walk(false),
        }
    }

    /// The meshes to draw, in order, with moves before `done` drawn as executed: what `build_3d_toolpath_mesh` makes for `done`.
    pub(super) fn frame(
        &self,
        o: &Replay,
        done: usize,
        cam: &Cam,
        style: &ToolpathStyle,
        ctx: &egui::Context,
    ) -> [egui::Mesh; 4] {
        let done = done.min(o.moves.len());
        // executed: the first walk up to its last checkpoint at or before `done`, then the moves from there to `done`
        let e = &self.executed;
        let c = e.cps[e.cps.partition_point(|c| c.i <= done).saturating_sub(1)];
        let head = egui::Mesh {
            indices: e.mesh.indices[..c.ni].to_vec(),
            vertices: e.mesh.vertices[..c.nv].to_vec(),
            texture_id: e.mesh.texture_id,
        };
        let mut w = Walk::new(cam, style, style.tessellator(ctx), c.key);
        for m in &o.moves[c.i..done] {
            w.step(m, true);
        }
        w.flush();
        let near = w.mesh;
        // to come: the moves from `done` until the walk is where the second walk is at one of its checkpoints, then that walk's rest
        let s = &self.to_come;
        let mut w = Walk::new(cam, style, style.tessellator(ctx), None);
        let mut rest = None;
        for (i, m) in o.moves.iter().enumerate().skip(done) {
            if w.path.points.is_empty() {
                if let Ok(k) = s.cps.binary_search_by_key(&i, |c| c.i) {
                    if s.cps[k].key == w.key {
                        rest = Some(s.cps[k]);
                        break;
                    }
                }
            }
            w.step(m, false);
        }
        if rest.is_none() {
            w.flush();
        }
        let tail = match rest {
            Some(c) => egui::Mesh {
                indices: s.mesh.indices[c.ni..]
                    .iter()
                    .map(|&k| k - c.nv as u32)
                    .collect(),
                vertices: s.mesh.vertices[c.nv..].to_vec(),
                texture_id: s.mesh.texture_id,
            },
            None => egui::Mesh::default(),
        };
        [head, near, w.mesh, tail]
    }
}

#[cfg(test)]
mod tests {
    use super::super::{build_3d_toolpath_mesh, Cam, State};
    use super::*;
    use eframe::egui::{Pos2, Rect, Vec2};

    fn joined(parts: [egui::Mesh; 4]) -> egui::Mesh {
        let mut all = egui::Mesh::default();
        for p in parts {
            if !p.is_empty() {
                all.append(p);
            }
        }
        all
    }

    /// Put together at any play position, the pieces are the full build for that position, vertex for vertex: for a toolpath with
    /// rapids, runs that change operation, moves the camera cannot see, hidden and hovered operations, and the overlays off.
    #[test]
    fn the_pieces_are_the_full_build_at_every_play_position() {
        let ctx = egui::Context::default();
        let o = super::super::toolpath_mesh_tests::big_replay(3_000);
        let n = o.moves.len();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        let mut compared = 0;
        for variant in 0..5 {
            let mut style = super::super::toolpath_mesh_tests::ctx_style(&ctx, n);
            match variant {
                1 => style.hot_ops = vec![false, true],
                2 => style.skip = vec![true, false],
                3 => {
                    style.dark = true;
                    style.show_rapids = false;
                }
                4 => style.show_toolpath = false,
                _ => {}
            }
            style.pen_dia = vec![None; style.pen_dia.len()];
            assert!(applies(&style));
            let mut st = State::default();
            // close enough that part of the path is behind the camera in the first variant
            if variant == 0 {
                st.dist = 20.0;
            }
            let cam = Cam::new(&st, rect);
            let play = PlayMesh::new(&o, &cam, &style, &ctx);
            for done in (0..=n)
                .step_by(37)
                .chain([0, 1, 31, 32, 33, 4_999, n - 1, n])
            {
                let done = done.min(n);
                let (full, above) =
                    build_3d_toolpath_mesh(&o, done, &cam, &style, style.tessellator(&ctx));
                assert!(above.is_empty());
                let ours = joined(play.frame(&o, done, &cam, &style, &ctx));
                assert_eq!(ours.indices, full.indices, "variant {variant} at {done}");
                assert!(
                    ours.vertices == full.vertices,
                    "variant {variant} at {done}"
                );
                compared += 1;
            }
        }
        assert!(compared > 300);
    }
}

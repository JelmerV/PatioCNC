//! 3D preview: the simulated stock (height field) seen through an orbit camera, the toolpath and a
//! playback bar that replays the job move by move.
use crate::app::App;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use eframe::glow::{self, HasContext};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{ProjectData, Stock};
use patiocnc_core::replay::{Kind, Replay};
use patiocnc_core::sim::{GridLimits, Sim};
use patiocnc_core::toolpath::{Cancel, Move, Output};
use std::sync::Arc;
use std::time::Duration;

mod cutter;
mod keep_out;
mod play_mesh;
mod run_line;
mod skip_tiles;
use run_line::RunLine;

pub const SPEEDS: [(f64, &str); 6] = [
    (1.0, "1×"),
    (5.0, "5×"),
    (20.0, "20×"),
    (60.0, "60×"),
    (200.0, "200×"),
    (1000.0, "1000×"),
];
/// How fine the simulated stock may be: 4 million grid points (16 MB) over the part of the stock the program cuts, at most 4096 on a
/// side (the height texture's width) and no finer than 0.05 mm. A small design on a big sheet gets fine cells, because only the area
/// it cuts is simulated. A long program with a small cutter gets coarser cells, so that cutting all of it visits about 150 million grid
/// points per cutting thread (four threads' worth at most): about a second on a laptop
/// (`perf::the_preview_of_a_busy_toolpath_keeps_a_usable_frame_time` is such a program).
fn grid_limits() -> GridLimits {
    GridLimits {
        cells: 4_000_000,
        side: 4096,
        finest: 0.05,
        work: 150e6 * patiocnc_core::sim::cutting_threads().min(4) as f64,
    }
}

type V3 = [f32; 3];
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-9);
    [a[0] / l, a[1] / l, a[2] / l]
}

pub struct State {
    pub sim: Option<Sim>,
    /// Which job the view shows: 0 = the main one, 1.. = a separate piece of stock (inlay plug), in the order of `App::pieces`.
    pub part: usize,
    /// The part the simulation was built for.
    pub built_part: usize,
    /// A warning's move to jump to once the simulation of its part is built.
    pub goto_mv: Option<usize>,
    /// The G-code text played back as steps (what the machine will do): the preview plays this, not the generator's own list of moves.
    pub rp: std::sync::Arc<patiocnc_core::replay::Replay>,
    /// A line of the G-code the person clicked: the preview goes to where the machine is when it reaches that line's event
    /// (`gcodelink::step_for_line`).
    pub goto_line: Option<usize>,
    /// An operation picked in the list of Preview: the replay goes to where it starts, in the part it is cut in. It is of the project as it
    /// is now, so it waits for the program of that project.
    pub goto_op: Option<OperationId>,
    /// The operation gone to last, and when it starts: the replay is at that one until it moves, also when it takes no time.
    went: Option<(OperationId, f64)>,
    /// The operations of the project `rp` was made from: `Move::op` is a place in this list, not in the project's of now.
    ops: Vec<OperationId>,
    /// The line of the G-code each step comes from (`rp.info`), for the link between the G-code tab and the steps (`gcodelink`).
    pub step_lines: Vec<usize>,
    /// Where the program stops for the operator (time, message), from operations that are shown.
    pub stops: Vec<(f64, String)>,
    /// The spindle starting or stopping: (step, on).
    pub spindle: Vec<(usize, bool)>,
    pub ver: u64,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: V3,
    /// Orthographic projection instead of perspective.
    pub ortho: bool,
    /// How far behind the target the orthographic eye sits (mm): beyond the whole stock.
    pub back: f32,
    pub framed: bool,
    /// The camera is gliding to a view picked on the view cube.
    pub anim: Option<crate::viewcube::Anim>,
    /// End time (minutes) of every move, and the total.
    pub cum: Vec<f64>,
    /// Per operation: left out of the preview (what the sim was built with).
    pub hid: Vec<bool>,
    pub total: f64,
    pub t: f64,
    pub playing: bool,
    pub speed_idx: usize,
    /// Fraction to jump to after the first build (testing aid).
    /// Screenshots only (`PATIOCNC_HIDE=step`): leave out the highlight of the step the preview is at.
    pub hide_step: bool,
    /// Screenshots only (`PATIOCNC_HIDE=checks`): leave out the bar and the markers of the toolpath checks.
    pub hide_checks: bool,
    pub init_frac: Option<f64>,
    pub gen: u64,
    pub uploaded: Option<(u64, usize)>,
    /// The simulation is still replaying the moves up to the play position.
    pub catching_up: bool,
    pub last_upload: Option<std::time::Instant>,
    pub glres: std::sync::Arc<std::sync::Mutex<GlRes>>,
    pub pending: std::sync::Arc<PendingHeightmap>,
    /// The simulation being made on a worker thread (`prepare`): ahead of the view being opened, or while it waits for it.
    pub prep: Option<Prep>,
    /// The view is waiting for `prep`: it shows that it is getting ready.
    pub loading: bool,
    prep_failed: bool,
}

/// Heights handed from the UI thread to the GL paint callback: the grid points in `rect` (`[ix0, iy0, ix1, iy1]`, inclusive) of a grid of
/// `n` points, row by row. Only what changed is sent; a new grid is sent whole.
pub struct HeightUpload {
    pub n: (usize, usize),
    pub rect: [usize; 4],
    pub z: Vec<f32>,
    /// The tiles those points reach and the highest surface in each (`skip_tiles`).
    pub tiles: ([usize; 4], Vec<f32>),
}

/// The upload waiting for the next paint.
pub type PendingHeightmap = std::sync::Mutex<Option<HeightUpload>>;

/// What a simulation is made for: the program version, the part and the operations left out.
type PrepKey = (u64, usize, Vec<bool>);

/// A simulation made on a worker thread for the current toolpath and visibility.
pub struct Prep {
    key: PrepKey,
    job: crate::jobs::Job<Option<Prepared>>,
    cancel: Cancel,
}

impl Drop for Prep {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct Prepared {
    sim: Sim,
    rp: Arc<Replay>,
    step_lines: Vec<usize>,
    cum: Vec<f64>,
    stops: Vec<(f64, String)>,
    spindle: Vec<(usize, bool)>,
    total: f64,
}

impl Prepared {
    fn new(data: &ProjectData, out: Option<&Output>, hid: Vec<bool>) -> Self {
        let rp: Arc<Replay> = Arc::new(
            out.map(|o| patiocnc_core::replay::replay(&o.lines, data))
                .unwrap_or_default(),
        );
        let sim = Sim::for_moves(data, &rp.moves, &hid, grid_limits());
        let mut total = 0.0;
        let cum: Vec<_> = rp
            .moves
            .iter()
            .map(|m| {
                if !sim.skip.get(m.op).copied().unwrap_or(false) {
                    total += m.dt;
                }
                total
            })
            .collect();
        let mut step_lines = Vec::with_capacity(rp.info.len());
        let mut stops = Vec::new();
        let mut spindle = Vec::new();
        for (i, info) in rp.info.iter().enumerate() {
            step_lines.push(info.line);
            match &info.kind {
                Kind::Stop(msg) if !sim.skip.get(rp.moves[i].op).copied().unwrap_or(false) => {
                    stops.push((cum[i], msg.clone()))
                }
                Kind::Spindle(on) => spindle.push((i, *on)),
                _ => {}
            }
        }
        Self {
            sim,
            rp,
            step_lines,
            cum,
            stops,
            spindle,
            total,
        }
    }
}

/// Whether the simulation is made on a worker thread. The tests build it in the frame, so that a few frames give a finished view.
const BACKGROUND: bool = !cfg!(test);

impl Default for State {
    fn default() -> Self {
        State {
            sim: None,
            part: 0,
            built_part: 0,
            goto_mv: None,
            rp: Default::default(),
            goto_line: None,
            goto_op: None,
            went: None,
            ops: vec![],
            step_lines: vec![],
            stops: vec![],
            spindle: vec![],
            ver: u64::MAX,
            yaw: -1.15,
            pitch: 0.62,
            dist: 300.0,
            target: [0.0; 3],
            ortho: false,
            back: 1000.0,
            framed: false,
            anim: None,
            cum: vec![],
            hid: vec![],
            total: 0.0,
            t: 0.0,
            playing: false,
            speed_idx: 2,
            init_frac: None,
            hide_step: false,
            hide_checks: false,
            gen: 0,
            uploaded: None,
            catching_up: false,
            last_upload: None,
            glres: Default::default(),
            pending: Default::default(),
            prep: None,
            loading: false,
            prep_failed: false,
        }
    }
}

impl State {
    /// Takes the replay to where operation `id` starts, as soon as the program of the project as it is now is there.
    pub fn go_to_operation(&mut self, id: OperationId) {
        self.goto_op = Some(id);
        (self.goto_mv, self.goto_line) = (None, None);
    }

    /// The operation the replay is at. `None` before the start and once the program is over.
    pub fn operation(&self) -> Option<OperationId> {
        if let Some((id, _)) = self.went.filter(|&(_, t)| t == self.t && !self.playing) {
            return Some(id);
        }
        if self.t <= 0.0 {
            return None;
        }
        let step = self.cum.partition_point(|&c| c <= self.t + 1e-12);
        let m = self.rp.moves.get(step)?;
        self.ops.get(m.op).copied()
    }

    /// Where the perspective camera is.
    fn eye(&self) -> V3 {
        let (cy, sy) = (self.yaw.cos(), self.yaw.sin());
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        [
            self.target[0] + self.dist * cp * cy,
            self.target[1] + self.dist * cp * sy,
            self.target[2] + self.dist * sp,
        ]
    }
}

struct Cam {
    eye: V3,
    f: V3,
    r: V3,
    u: V3,
    focal: f32,
    c: Pos2,
    ortho: bool,
    target: V3,
    half: f32,
    /// Where on screen the picture is.
    view: Rect,
}

impl Cam {
    fn new(s: &State, rect: Rect) -> Cam {
        let eye = s.eye();
        let f = norm(sub(s.target, eye));
        let r = norm(cross(f, [0.0, 0.0, 1.0]));
        let u = cross(r, f);
        let tanh = (35.0_f32.to_radians() * 0.5).tan();
        let focal = rect.height() * 0.5 / tanh;
        // orthographic: the eye moves back past the whole stock and the picture keeps the size it has at the target
        let eye = if s.ortho {
            [
                s.target[0] - f[0] * s.back,
                s.target[1] - f[1] * s.back,
                s.target[2] - f[2] * s.back,
            ]
        } else {
            eye
        };
        Cam {
            eye,
            f,
            r,
            u,
            focal,
            c: rect.center(),
            ortho: s.ortho,
            target: s.target,
            half: s.dist * tanh,
            view: rect,
        }
    }
    fn p(&self, q: V3) -> Option<Pos2> {
        if self.ortho {
            let d = sub(q, self.target);
            let k = self.focal / (self.half / (35.0_f32.to_radians() * 0.5).tan());
            return Some(Pos2::new(
                self.c.x + dot(d, self.r) * k,
                self.c.y - dot(d, self.u) * k,
            ));
        }
        let d = sub(q, self.eye);
        let z = dot(d, self.f);
        if z < 1.0 {
            return None;
        }
        Some(Pos2::new(
            self.c.x + dot(d, self.r) / z * self.focal,
            self.c.y - dot(d, self.u) / z * self.focal,
        ))
    }
}

/// Zooms to `distance` from the target with what is at `pointer` staying there, no further than the stock.
pub(crate) fn zoom_at(st: &mut State, rect: Rect, pointer: Pos2, distance: f32, stock: &Stock) {
    st.anim = None;
    if distance == st.dist || rect.height() <= 0.0 {
        return;
    }
    let cam = Cam::new(st, rect);
    // Move the perspective eye along the cursor ray. In orthographic mode the
    // same sideways shift compensates for the change in scale.
    let aim = (pointer - cam.c) / cam.focal;
    let mut by = st.dist - distance;
    if !st.ortho && by > 0.0 {
        let way = [0, 1, 2].map(|i| (cam.f[i] + cam.r[i] * aim.x - cam.u[i] * aim.y) * by);
        by *= keep_out::free_part(cam.eye, way, stock);
    }
    let offset = aim * by;
    for (i, target) in st.target.iter_mut().enumerate() {
        *target += cam.r[i] * offset.x - cam.u[i] * offset.y;
    }
    st.dist -= by;
}

impl State {
    /// The lines of the G-code the preview is at, for the G-code tab to highlight: every line of the event that wrote the line of the step
    /// in progress (through the source map, `gcodelink::lines_for_step`, whatever the post writes); `None` while the preview is not in step
    /// with this program.
    pub fn gcode_lines(&self, tp: &crate::app::Toolpaths) -> Option<std::ops::Range<usize>> {
        if tp.gen_stale()
            || self.ver != tp.state.out_ver
            || self.built_part != self.part
            || self.rp.moves.is_empty()
        {
            return None;
        }
        let i = self
            .cum
            .partition_point(|&c| c <= self.t + 1e-12)
            .min(self.rp.moves.len() - 1);
        // 0 = the main stock, n = the n-th plug piece
        let program = match self.part.checked_sub(1) {
            Some(i) => tp.state.pieces.get(i).map(|pp| &pp.output),
            None => tp.state.output.as_ref(),
        };
        let source = program.map_or(&[][..], |o| o.source.as_slice());
        patiocnc_core::gcodelink::lines_for_step(source, &self.step_lines, i)
    }
}

impl App {
    /// The job the 3D view shows: the project itself, or one separate piece of stock (its stock and its shapes, in its own frame).
    pub fn v3_data(&self) -> &patiocnc_core::ProjectData {
        match self
            .ui
            .v3
            .part
            .checked_sub(1)
            .and_then(|i| self.tp.state.pieces.get(i))
        {
            Some(pp) => &pp.job.data,
            None => self.doc.data(),
        }
    }
}

/// A Z of the preview (mm from the stock top) as the program writes it, with the stock top at `top` in work coordinates.
fn program_z(z: f64, top: f64, inches: bool) -> String {
    use patiocnc_core::toolpath::to_fixed;
    // (adding 0 turns a rounded -0 into 0)
    if inches {
        format!("{:.4} in", to_fixed((z + top) / 25.4, 4) + 0.0)
    } else {
        format!("{:.3} mm", to_fixed(z + top, 3) + 0.0)
    }
}

fn fmt_time(min: f64) -> String {
    let s = (min * 60.0).round().max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The operations the 3D view leaves out: the hidden ones, or all but the one shown alone.
fn hidden(app: &App) -> Vec<bool> {
    app.doc
        .data()
        .ops
        .iter()
        .map(|o| match app.canvas.solo_op {
            Some(id) => id != o.id,
            None => app.doc.data().hidden_ops.contains(&o.id),
        })
        .collect()
}

/// Starts a preview for this output, or reuses the work started while the viewer was closed.
fn ensure_prep(app: &mut App, ctx: &egui::Context, key: PrepKey) {
    if app.ui.v3.prep.as_ref().is_some_and(|p| p.key == key) {
        return;
    }
    let (data, out) = match key
        .1
        .checked_sub(1)
        .and_then(|i| app.tp.state.pieces.get(i))
    {
        Some(pp) => (Arc::new(pp.job.data.clone()), Some(pp.output.clone())),
        None => (
            app.tp
                .state
                .out_from
                .clone()
                .unwrap_or_else(|| app.doc.edit_snapshot()),
            app.tp.state.output.clone(),
        ),
    };
    let hid = key.2.clone();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let job = crate::jobs::Job::spawn(ctx, "3d-preview", move || {
        if worker_cancel.is_cancelled() {
            return None;
        }
        let mut ready = Prepared::new(&data, out.as_deref(), hid);
        while !worker_cancel.is_cancelled() {
            if ready.sim.advance_for(
                &ready.rp.moves,
                ready.rp.moves.len(),
                Some(Duration::from_millis(100)),
            ) {
                return Some(ready);
            }
        }
        None
    });
    app.ui.v3.prep = Some(Prep { key, job, cancel });
}

/// Prepare the current output as soon as generation has settled while the 3D view is closed.
pub fn prepare(app: &mut App, ctx: &egui::Context) {
    // the 3D view is closed: once the program it showed is gone (a new output, another project, the output cleared) its toolpath mesh
    // can never be drawn again, so it is not kept in egui's memory until the view next opens
    if app.tp.state.output.is_none() || app.ui.v3.ver != app.tp.state.out_ver {
        drop_toolpath_mesh(ctx);
    }
    if !BACKGROUND {
        return;
    }
    if app.gen_stale() || app.tp.state.output.is_none() {
        app.ui.v3.prep = None;
        return;
    }
    let part = if app.ui.v3.part <= app.tp.state.pieces.len() {
        app.ui.v3.part
    } else {
        0
    };
    let key = (app.tp.state.out_ver, part, hidden(app));
    let st = &app.ui.v3;
    let built = st.sim.is_some() && st.ver == key.0 && st.built_part == part && st.hid == key.2;
    if built {
        app.ui.v3.prep = None;
    } else {
        ensure_prep(app, ctx, key);
    }
}

/// Paint the status on the first frame, without waiting for a floating area's sizing pass.
fn status_card(ui: &mut Ui, rect: Rect, text: &str, loading: bool) {
    let style = egui::Frame::popup(ui.style());
    let painter = ui.painter_at(rect);
    let icon_space = if loading { 25.0 } else { 0.0 };
    let padding = icon_space + 20.0;
    let label = painter.layout(
        text.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
        (rect.width() - padding).max(1.0),
    );
    let card = Rect::from_center_size(
        rect.center(),
        Vec2::new(label.size().x + padding, label.size().y.max(18.0) + 16.0),
    );
    painter.rect(
        card,
        style.corner_radius,
        style.fill,
        style.stroke,
        egui::StrokeKind::Middle,
    );
    let pos = card.left_center() + Vec2::new(10.0, 0.0);
    if loading {
        let spinner = Rect::from_center_size(pos + Vec2::new(9.0, 0.0), Vec2::splat(18.0));
        ui.put(spinner, egui::Spinner::new().size(18.0));
    }
    let text_pos = pos + Vec2::new(icon_space, -label.size().y / 2.0);
    painter.galley(text_pos, label, ui.visuals().text_color());
}

/// Keep the simulation in step with the toolpath and the playback position.
fn sync(app: &mut App, ctx: &egui::Context) {
    let stale = app.gen_stale();
    app.ui.v3.loading = stale;
    app.ui.v3.prep_failed = false;
    if stale {
        app.ui.v3.prep = None;
        return;
    }
    if app.ui.v3.part > app.tp.state.pieces.len() {
        app.ui.v3.part = 0;
    }
    let hid = hidden(app);
    let st = &mut app.ui.v3;
    // a warning's move or a line of the G-code picked since
    if st.goto_mv.is_some() || st.goto_line.is_some() {
        st.goto_op = None;
    }
    if let Some(id) = st.goto_op {
        let mut pieces = app.tp.state.pieces.iter();
        let piece = pieces.position(|pp| pp.job.op_id == id);
        st.part = piece.map_or(0, |i| i + 1);
        app.tp.state.gcode_part = st.part;
    }
    let st = &app.ui.v3;
    let same_output =
        st.sim.is_some() && st.ver == app.tp.state.out_ver && st.built_part == st.part;
    let only_hid = same_output && st.hid != hid;
    let rebuild = !same_output || only_hid;
    let mut made = None;
    if BACKGROUND && rebuild {
        let key = (app.tp.state.out_ver, st.part, hid.clone());
        ensure_prep(app, ctx, key);
        let st = &mut app.ui.v3;
        match st.prep.as_ref().map(|p| p.job.poll()) {
            Some(crate::jobs::Poll::Ready(Some(ready))) => {
                made = Some(ready);
                st.prep = None;
            }
            Some(crate::jobs::Poll::Running) => {
                st.loading = true;
                return;
            }
            _ => {
                st.prep_failed = true;
                return;
            }
        }
    } else {
        app.ui.v3.prep = None;
    }
    let (data, out) = match app
        .ui
        .v3
        .part
        .checked_sub(1)
        .and_then(|i| app.tp.state.pieces.get(i))
    {
        Some(pp) => (&pp.job.data, Some(&pp.output)),
        None => (app.doc.data(), app.tp.state.output.as_ref()),
    };
    let st = &mut app.ui.v3;
    if rebuild {
        let other_part = st.built_part != st.part;
        let was_end = st.t >= st.total - 1e-9 || other_part;
        let frac = if st.total > 0.0 { st.t / st.total } else { 0.0 };
        let Prepared {
            sim,
            rp,
            step_lines,
            cum,
            stops,
            spindle,
            total,
        } = made.unwrap_or_else(|| Prepared::new(data, out.map(Arc::as_ref), hid.clone()));
        st.sim = Some(sim);
        st.hid = hid;
        st.gen += 1;
        st.went = None;
        let made = app.tp.state.out_from.as_ref().filter(|_| st.part == 0);
        let made = made.map_or(&data.ops, |from| &from.ops);
        st.ops = made.iter().map(|o| o.id).collect();
        // the old program's toolpath mesh can never be shown again (its key holds the old `gen`): free it now, not at the next draw
        drop_toolpath_mesh(ctx);
        st.rp = rp;
        st.step_lines = step_lines;
        st.cum = cum;
        st.stops = stops;
        st.spindle = spindle;
        st.total = total;
        st.t = if was_end {
            st.total
        } else if only_hid {
            st.total * frac
        } else {
            st.t.min(st.total)
        };
        st.ver = app.tp.state.out_ver;
        if other_part {
            st.framed = false;
            st.playing = false;
        }
        st.built_part = st.part;
        if st.total > 0.0 {
            if let Some(f) = st.init_frac.take() {
                st.t = if f < 0.0 {
                    st.stops.get((-f) as usize - 1).map_or(0.0, |s| s.0)
                } else {
                    st.total * f
                };
            }
        }
        if !st.framed {
            frame(st, &data.stock);
        }
        // The playback controls and G-code panel were laid out before the simulation was installed.
        ctx.request_repaint();
    }
    let rp = st.rp.clone();
    let moves: &[Move] = &rp.moves;
    if st.built_part == st.part {
        // a warning points at one of the generator's moves; the same place in the text's steps is the first one of that operation and pass that passes through it
        if let Some(mv) = st.goto_mv.take() {
            let at = out
                .and_then(|o| o.moves.get(mv))
                .map(|g| (g.op, g.pass, g.cut, g.to));
            let step = at.and_then(|(op, pass, cut, p)| {
                let near = |m: &Move| {
                    let (a, b) = (m.from, m.to);
                    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                    let t = if l2 > 0.0 {
                        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / l2)
                            .clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ((a[0] + d[0] * t - p[0]).powi(2)
                        + (a[1] + d[1] * t - p[1]).powi(2)
                        + (a[2] + d[2] * t - p[2]).powi(2))
                    .sqrt()
                        < 0.03
                };
                moves
                    .iter()
                    .position(|m| m.op == op && m.cut == cut && (m.pass == pass || !cut) && near(m))
            });
            if let Some(&c) = step.and_then(|i| st.cum.get(i)) {
                st.t = c;
                st.playing = false;
            }
        }
    }
    // a line of the G-code was clicked: go to where the machine is just before it runs the event of that line (the source map)
    if st.built_part == st.part && out.is_some() {
        if let Some(line) = st.goto_line.take() {
            let step = patiocnc_core::gcodelink::step_for_line(
                out.map_or(&[][..], |o| o.source.as_slice()),
                &st.step_lines,
                line,
            );
            st.t = if step == 0 {
                0.0
            } else {
                st.cum.get(step - 1).copied().unwrap_or(st.total)
            };
            st.playing = false;
        }
    }
    let mut nothing = false;
    if let Some(id) = st.goto_op.take().filter(|_| out.is_some()) {
        let op = st.ops.iter().position(|o| *o == id);
        let step = op.and_then(|op| moves.iter().position(|m| m.op == op));
        if let Some(step) = step {
            st.t = step
                .checked_sub(1)
                .and_then(|before| st.cum.get(before).copied())
                .unwrap_or(0.0);
            st.playing = false;
            st.went = Some((id, st.t));
        }
        nothing = op.is_some() && step.is_none();
    }
    if st.playing {
        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        let next = st.t + dt * SPEEDS[st.speed_idx].0 / 60.0;
        // the program stops where it says M0, like the machine: playback waits there until Play is pressed again
        let stop = st
            .stops
            .iter()
            .map(|s| s.0)
            .find(|&c| c > st.t + 1e-12 && c <= next + 1e-12);
        match stop {
            Some(c) => {
                st.t = c;
                st.playing = false;
            }
            None => {
                st.t = next;
                if st.t >= st.total {
                    st.t = st.total;
                    st.playing = false;
                }
            }
        }
        ctx.request_repaint();
    }
    let idx = st.cum.partition_point(|&c| c <= st.t + 1e-12);
    // the move in progress is cut as far as the cutter has got
    let f = moves.get(idx).map_or(0.0, |m| {
        let start = idx
            .checked_sub(1)
            .and_then(|i| st.cum.get(i).copied())
            .unwrap_or(0.0);
        if m.dt > 1e-12 {
            ((st.t - start) / m.dt).clamp(0.0, 1.0)
        } else {
            1.0
        }
    });
    // the simulation catches up in slices, so the window keeps answering while a long program is replayed
    if let Some(sim) = st.sim.as_mut() {
        // a slow frame (software drawing, big window) gets a longer slice, so the replay does not crawl
        let slice = (ctx.input(|i| i.stable_dt) * 0.6).clamp(0.010, 0.05);
        st.catching_up = !sim.seek(
            moves,
            idx,
            f,
            Some(std::time::Duration::from_secs_f32(slice)),
        );
        if st.catching_up {
            ctx.request_repaint();
        }
    }
    if nothing {
        app.blocked(tr(
            "This operation cuts nothing, so there is nothing to replay.",
        ));
    }
}

pub(crate) fn frame(st: &mut State, stock: &patiocnc_core::model::Stock) {
    st.target = [
        stock.w as f32 / 2.0,
        stock.h as f32 / 2.0,
        -(stock.t as f32) / 2.0,
    ];
    let diag = ((stock.w * stock.w + stock.h * stock.h + stock.t * stock.t) as f32).sqrt();
    st.dist = diag * 1.9;
    st.back = diag * 3.0 + 100.0;
    if let Some(z) = std::env::var("PATIOCNC_ZOOM")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
    {
        st.dist *= z;
        st.target = [stock.w as f32 * 0.35, stock.h as f32 * 0.55, 0.0];
    }
    st.framed = true;
}

/// Painted play / pause / restart glyphs.
fn glyph_button(ui: &mut Ui, kind: u8, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
    let resp = resp.on_hover_text(tip);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let col = ui.visuals().text_color();
    let c = rect.center();
    let p = ui.painter();
    match kind {
        0 => {
            p.add(Shape::convex_polygon(
                vec![
                    c + Vec2::new(-4.5, -6.0),
                    c + Vec2::new(-4.5, 6.0),
                    c + Vec2::new(6.0, 0.0),
                ],
                col,
                Stroke::NONE,
            ));
        }
        1 => {
            p.rect_filled(
                Rect::from_center_size(c + Vec2::new(-3.5, 0.0), Vec2::new(3.5, 12.0)),
                1.0,
                col,
            );
            p.rect_filled(
                Rect::from_center_size(c + Vec2::new(3.5, 0.0), Vec2::new(3.5, 12.0)),
                1.0,
                col,
            );
        }
        _ => {
            p.rect_filled(
                Rect::from_center_size(c + Vec2::new(-5.0, 0.0), Vec2::new(2.5, 12.0)),
                1.0,
                col,
            );
            p.add(Shape::convex_polygon(
                vec![
                    c + Vec2::new(6.0, -6.0),
                    c + Vec2::new(6.0, 6.0),
                    c + Vec2::new(-3.0, 0.0),
                ],
                col,
                Stroke::NONE,
            ));
        }
    }
    resp
}

/// Restart, play, the progress slider and the time. It fills the width it is given; the speed box and the
/// view toggles sit to its right, in the bottom bar (`panels::tool_bar`).
pub fn play_bar(ui: &mut Ui, v3: &mut State) {
    let have = v3.total > 0.0 && !v3.loading && !v3.prep_failed;
    crate::widgets::why_ui(
        ui.add_enabled_ui(have, |ui| {
            if glyph_button(ui, 2, tr("Restart from the beginning")).clicked() {
                v3.t = 0.0;
                v3.playing = true;
            }
            let playing = v3.playing;
            if glyph_button(
                ui,
                if playing { 1 } else { 0 },
                if playing { tr("Pause") } else { tr("Play") },
            )
            .clicked()
            {
                if playing {
                    v3.playing = false;
                } else {
                    if v3.t >= v3.total - 1e-9 {
                        v3.t = 0.0;
                    }
                    v3.playing = true;
                }
            }
        }),
        (!have).then(|| tr("No toolpath to play yet")),
    );
    let label = format!("{} / {}", fmt_time(v3.t), fmt_time(v3.total));
    // room for the longest time this job can show (its total), at most 3 digits of minutes: no spare space either side
    let digits = ((v3.total.max(0.0) as u64).to_string().len()).clamp(1, 3);
    let wide = "0".repeat(digits);
    let lw = crate::panels::tw(ui, &format!("{wide}:00 / {wide}:00")) + 2.0;
    // the slider takes everything the time label leaves
    ui.spacing_mut().slider_width =
        (ui.available_width() - lw - 2.0 * ui.spacing().item_spacing.x - 8.0).max(40.0);
    let total = v3.total.max(1e-6);
    let mut t = v3.t;
    let r = crate::widgets::why_ui(
        ui.add_enabled_ui(have, |ui| {
            crate::theme::components::slider(
                ui,
                egui::Slider::new(&mut t, 0.0..=total).show_value(false),
            )
        }),
        (!have).then(|| tr("No toolpath to play yet")),
    )
    .inner;
    if r.changed() {
        v3.t = t;
        v3.playing = false;
    }
    ui.allocate_ui_with_layout(
        Vec2::new(lw, ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.label(label);
        },
    );
}

/// The playback speed box, `width` wide (the width of the Guides button in the 2D bar, so the toggles next to it stay put).
pub fn speed_box(ui: &mut Ui, v3: &mut State, width: f32) {
    crate::widgets::why_ui(
        ui.add_enabled_ui(v3.total > 0.0, |ui| {
            egui::ComboBox::from_id_salt("speed")
                .width(width)
                .selected_text(SPEEDS[v3.speed_idx].1)
                .show_ui(ui, |ui| {
                    for (i, (_, n)) in SPEEDS.iter().enumerate() {
                        ui.selectable_value(&mut v3.speed_idx, i, *n);
                    }
                })
                .response
                .on_hover_text(tr("Playback speed relative to the machine's real time"));
        }),
        (!(v3.total > 0.0)).then(|| tr("No toolpath to play yet")),
    );
}

pub fn preview(ui: &mut Ui, app: &mut App) {
    let ctx = ui.ctx().clone();
    sync(app, &ctx);
    let renderer_ready = warm_gl(ui, app);
    let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = resp.rect;
    let painter = painter.with_clip_rect(rect);
    let dark = app.ui.theme.dark;
    // what is drawn over the bottom of the view starts here (the navigation hint is in the status bar, `panels::status`)
    let above_bottom = rect.bottom() - 10.0;
    // and what is written at the top starts under the notices
    let clear = crate::notices::clear_of(&app.canvas, rect);

    // camera controls
    crate::viewcube::step(&mut app.ui.v3, &ctx);
    {
        let stock = app.v3_data().stock.clone();
        let st = &mut app.ui.v3;
        if resp.dragged() {
            st.anim = None;
        }
        let pan = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Primary) && ctx.input(|i| i.modifiers.shift));
        if pan {
            let cam = Cam::new(st, rect);
            let d = resp.drag_delta();
            let k = st.dist / cam.focal;
            for i in 0..3 {
                st.target[i] += (-cam.r[i] * d.x + cam.u[i] * d.y) * k;
            }
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            st.yaw -= d.x * 0.008;
            st.pitch = (st.pitch + d.y * 0.008).clamp(0.0, 1.57);
        }
        if let Some(pointer) = resp.hover_pos() {
            let s = ctx.input(|i| i.smooth_scroll_delta.y);
            if s != 0.0 {
                zoom_at(
                    st,
                    rect,
                    pointer,
                    (st.dist * (-s * 0.0015).exp()).clamp(5.0, 20000.0),
                    &stock,
                );
            }
            // a pinch on a trackpad, or Ctrl and the wheel
            let z = crate::zoomcard::pinch(&ctx);
            if (z - 1.0).abs() > 1e-4 {
                let to = (st.dist / z).clamp(5.0, 20000.0);
                zoom_at(st, rect, pointer, to, &stock);
            }
        }
        if resp.double_clicked() {
            st.framed = false;
            st.yaw = -1.15;
            st.pitch = 0.62;
            frame(st, &stock);
        }
    }

    // the view cube, top right
    crate::viewcube::show(&ctx, app, rect);
    // whatever moved the camera, it is not in the stock when the picture is made
    let stock = app.v3_data().stock.clone();
    keep_out::push_out(&mut app.ui.v3, &stock);
    // The preview is still being prepared.
    if app.ui.v3.prep_failed {
        status_card(ui, rect, tr("Could not prepare the 3D preview"), false);
    } else if !renderer_ready || app.ui.v3.loading {
        status_card(ui, rect, tr("Preparing the 3D preview…"), true);
    }

    // a job with plugs on separate pieces of stock: which piece the preview shows. It comes with the program, so under every window
    if !app.tp.state.pieces.is_empty() {
        let names = app.tp.piece_names(app.doc.data());
        let mut part = app.ui.v3.part;
        egui::Area::new(egui::Id::unique("v3_part")).order(crate::notices::layer().order).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(Pos2::new(rect.left() + 12.0, above_bottom - 8.0)).show(&ctx, |ui| {
            // the two tabs, or a list when there are more pieces or the view is too narrow for both tabs (a 2D + 3D view in Italian)
            let pad = 2.0 * ui.spacing().button_padding.x + 8.0;
            let tabs_w = crate::panels::tw(ui, tr("Main stock")) + crate::panels::tw(ui, tr("Plug piece")) + 2.0 * pad;
            if names.len() == 1 && tabs_w <= rect.width() - 24.0 {
                let (c, _) = crate::zoomcard::seg2(ui, [tr("Main stock"), tr("Plug piece")], [tr("Shows the main stock, where the pocket is cut"), tr("Shows the separate piece of stock the plug is cut from (its own G-code file)")], part.min(1));
                if let Some(i) = c { part = i; }
            } else {
                egui::ComboBox::from_id_salt("v3_part_pick").selected_text(if part == 0 { tr("Main stock").to_string() } else { names[part - 1].clone() }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut part, 0, tr("Main stock"));
                    for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut part, i + 1, n.as_str()); }
                });
            }
        });
        if app.ui.v3.part != part {
            app.ui.v3.part = part;
            ctx.request_repaint();
            return;
        }
    }
    if !renderer_ready || app.ui.v3.loading || app.ui.v3.prep_failed {
        return;
    }
    let cam = Cam::new(&app.ui.v3, rect);
    let gen = app.ui.v3.gen;
    let Some(sim) = app.ui.v3.sim.as_mut() else {
        return;
    };
    // hand the new heights to the GPU only when the simulation changed
    let stamp = (gen, sim.rev as usize);
    // while catching up the copy for the GPU is made a few times a second only
    let due = !app.ui.v3.catching_up
        || app
            .ui
            .v3
            .last_upload
            .is_none_or(|t| t.elapsed().as_millis() > 150);
    if app.ui.v3.uploaded != Some(stamp) && due {
        let n = (sim.nx, sim.ny);
        let whole = [0, 0, n.0 - 1, n.1 - 1];
        // only the grid points that changed, or all of a new simulation's
        let dirty = sim.take_dirty();
        let mut rect = if app.ui.v3.uploaded.map(|u| u.0) != Some(gen) {
            Some(whole)
        } else {
            dirty
        };
        let mut slot = app.ui.v3.pending.lock().unwrap_or_else(|e| e.into_inner());
        // what was handed over but not painted yet goes again with this
        if let Some(prev) = slot.take() {
            let r = if prev.n == n { prev.rect } else { whole };
            rect = Some(rect.map_or(r, |c| {
                [
                    c[0].min(r[0]),
                    c[1].min(r[1]),
                    c[2].max(r[2]),
                    c[3].max(r[3]),
                ]
            }));
        }
        if let Some(rect) = rect {
            *slot = Some(HeightUpload {
                n,
                rect,
                z: sim.heights_in(rect),
                tiles: skip_tiles::heights(sim, rect),
            });
        }
        drop(slot);
        app.ui.v3.uploaded = Some(stamp);
        app.ui.v3.last_upload = Some(std::time::Instant::now());
    }
    let Some(sim) = app.ui.v3.sim.as_ref() else {
        return;
    };
    let (w, h, t) = (sim.w as f32, sim.h as f32, sim.t as f32);
    let cell = sim.cell as f32;
    let col = |c: Color32| {
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
        ]
    };
    let u = Uniforms {
        eye: cam.eye,
        f: cam.f,
        r: cam.r,
        u: cam.u,
        tanh: (35.0_f32.to_radians() * 0.5).tan(),
        ortho: if cam.ortho { cam.half } else { 0.0 },
        bx: [w, h, t],
        cell,
        org: [sim.ox as f32, sim.oy as f32],
        n: [sim.nx as i32, sim.ny as i32],
        wood: col(app.ui.theme.material(&app.v3_data().stock.mat).top),
        floor: col(if dark {
            Color32::from_rgb(70, 70, 76)
        } else {
            Color32::from_rgb(120, 120, 128)
        }),
        side: col(app.ui.theme.material(&app.v3_data().stock.mat).side),
        grain: app.ui.theme.material(&app.v3_data().stock.mat).grain,
        rings: app.ui.theme.material(&app.v3_data().stock.mat).rings,
        brush: app.ui.theme.material(&app.v3_data().stock.mat).brush,
    };
    let (glres, pending) = (app.ui.v3.glres.clone(), app.ui.v3.pending.clone());
    painter.add(egui::PaintCallback {
        rect,
        callback: std::sync::Arc::new(eframe::egui_glow::CallbackFn::new(move |info, p| {
            draw_gl(&glres, &pending, &u, &info, p)
        })),
    });
    let Some(sim) = app.ui.v3.sim.as_ref() else {
        return;
    };

    // where the tool is now and which clamps it is in the way of (the cutter, or the holder when the machine and the tool say how big it is)
    let now = cutter::tool_now(app);
    let contacts: Vec<(usize, patiocnc_core::checks::Part)> = match &now {
        Some(n) if app.canvas.overlays.clamps => {
            let d = app.v3_data();
            let r = patiocnc_core::checks::tool_of(d, n.op, n.role).map_or(0.0, |t| t.dia / 2.0);
            let h = patiocnc_core::checks::holder_of(d, n.op, n.role);
            d.clamps
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    patiocnc_core::checks::clamp_contact(c, n.tip, r, h).map(|p| (i, p))
                })
                .collect()
        }
        _ => vec![],
    };

    // clamps: translucent red boxes from the table to their top; one the tool is in the way of turns solid
    for (ci, c) in app
        .v3_data()
        .clamps
        .iter()
        .enumerate()
        .filter(|_| app.canvas.overlays.clamps)
    {
        let hit = contacts.iter().any(|(i, _)| *i == ci);
        let (z0, z1) = (-(app.v3_data().stock.t as f32), c.height as f32);
        let (x0, y0, x1, y1) = (
            c.x as f32,
            c.y as f32,
            (c.x + c.w) as f32,
            (c.y + c.h) as f32,
        );
        let corner = |i: usize, z: f32| {
            cam.p([
                if i == 1 || i == 2 { x1 } else { x0 },
                if i >= 2 { y1 } else { y0 },
                z,
            ])
        };
        let fill = Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, if hit { 185 } else { 70 });
        let edge = Stroke::new(
            if hit { 2.5_f32 } else { 1.5_f32 },
            Color32::from_rgb(0xe0, 0x1b, 0x24),
        );
        for i in 0..4 {
            let j = (i + 1) % 4;
            if let (Some(a), Some(b), Some(c2), Some(d)) =
                (corner(i, z0), corner(j, z0), corner(j, z1), corner(i, z1))
            {
                painter.add(Shape::convex_polygon(vec![a, b, c2, d], fill, Stroke::NONE));
            }
        }
        let top: Vec<Pos2> = (0..4).filter_map(|i| corner(i, z1)).collect();
        if top.len() == 4 {
            painter.add(Shape::convex_polygon(top.clone(), fill, edge));
        }
        for i in 0..4 {
            if let (Some(a), Some(b)) = (corner(i, z0), corner(i, z1)) {
                painter.line_segment([a, b], edge);
            }
            if let (Some(a), Some(b)) = (corner(i, z0), corner((i + 1) % 4, z0)) {
                painter.line_segment([a, b], edge);
            }
        }
    }

    // toolpath: a pre-tessellated mesh, cached while nothing it shows changes (see `Toolpath3dMeshKey`)
    let rp_arc = app.ui.v3.rp.clone();
    {
        let o = &*rp_arc;
        let done = sim.done;
        let style = ToolpathStyle::new(ui.ctx(), app, o.moves.len(), &sim.skip);
        let cache_key = Toolpath3dMeshKey::new(&app.ui.v3, done, rect, style);
        let cache_id = toolpath_mesh_id();
        let old = ui
            .ctx()
            .data(|d| d.get_temp::<Arc<Cached3dToolpathMesh>>(cache_id));
        // While playing (the picture changes only in which moves are drawn as executed): from the second such frame on, the frame is put
        // together from the toolpath tessellated both ways (`play_mesh`) instead of tessellating every move again each frame.
        let still = Toolpath3dMeshKey {
            done: 0,
            ..cache_key.clone()
        };
        let play_id = play_mesh_id();
        let mut play = ui
            .ctx()
            .data(|d| d.get_temp::<PlayCache>(play_id))
            .filter(|p| p.0 == still);
        if !app.ui.v3.playing {
            play = None;
        }
        if play.is_none()
            && app.ui.v3.playing
            && play_mesh::applies(&cache_key.style)
            && old.as_ref().is_some_and(|c| {
                c.key != cache_key
                    && Toolpath3dMeshKey {
                        done: 0,
                        ..c.key.clone()
                    } == still
            })
        {
            let p = Arc::new((
                still.clone(),
                play_mesh::PlayMesh::new(o, &cam, &cache_key.style, ui.ctx()),
            ));
            ui.ctx().data_mut(|d| {
                d.remove::<Arc<Cached3dToolpathMesh>>(cache_id);
                d.insert_temp(play_id, Arc::clone(&p));
            });
            play = Some(p);
        }
        if let Some(p) = &play {
            for m in p.1.frame(o, done, &cam, &cache_key.style, ui.ctx()) {
                if !m.is_empty() {
                    painter.add(Shape::mesh(m));
                }
            }
        } else {
            ui.ctx().data_mut(|d| d.remove::<PlayCache>(play_id));
        }
        let cached: Arc<Cached3dToolpathMesh> = match old {
            _ if play.is_some() => Arc::new(Cached3dToolpathMesh {
                key: cache_key,
                below: Arc::default(),
                above: Arc::default(),
            }),
            Some(c) if c.key == cache_key => c,
            _ => {
                let tess = cache_key.style.tessellator(ui.ctx());
                let (below, above) = build_3d_toolpath_mesh(o, done, &cam, &cache_key.style, tess);
                let arc = Arc::new(Cached3dToolpathMesh {
                    key: cache_key,
                    below: Arc::new(below),
                    above: Arc::new(above),
                });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(cache_id, Arc::clone(&arc)));
                arc
            }
        };
        // `Shape::Mesh` holds an `Arc<Mesh>` (since epaint 0.28), so the cached mesh goes to the painter without copying its vertices
        // (with epaint 0.27 that copy took about 1 ms a frame for the 212k-move busy project, against the 40 ms it took to project and
        // tessellate every move each frame).
        if !cached.below.is_empty() {
            painter.add(Shape::mesh(Arc::clone(&cached.below)));
        }
        // The pen's stroke in progress (move `done`, as far as the play position has got): it follows `st.t` from frame to frame, so it
        // is drawn here and not cached. It goes between the two halves of the mesh, where the per-frame drawing before the cache put it:
        // over everything drawn for the moves before it, under the faint lines of the moves still to come.
        if let Some((a, b, w, ink_col)) =
            pen_in_progress(&app.ui.v3, o, done, &cam, &cached.key.style)
        {
            painter.line_segment([a, b], Stroke::new(w, ink_col));
            painter.circle_filled(b, w / 2.0, ink_col);
        }
        if !cached.above.is_empty() {
            painter.add(Shape::mesh(Arc::clone(&cached.above)));
        }
        // the steps of the G-code lines highlighted in the G-code tab (the event in progress, or the one clicked): drawn over the toolpath
        if let Some(r) = app
            .ui
            .v3
            .gcode_lines(&app.tp)
            .filter(|_| !app.ui.v3.hide_step)
        {
            let st = &app.ui.v3;
            let (a, b) = (
                st.step_lines.partition_point(|&l| l < r.start),
                st.step_lines.partition_point(|&l| l < r.end),
            );
            // amber with a dark edge: it stands out from every operation's colour, the wood and the cut
            let amber = Color32::from_rgb(0xff, 0xb3, 0x00);
            for m in o.moves.get(a..b).unwrap_or(&[]) {
                if sim.skip.get(m.op).copied().unwrap_or(false) {
                    continue;
                }
                let (Some(p), Some(q)) = (
                    cam.p([m.from[0] as f32, m.from[1] as f32, m.from[2] as f32]),
                    cam.p([m.to[0] as f32, m.to[1] as f32, m.to[2] as f32]),
                ) else {
                    continue;
                };
                painter.line_segment([p, q], Stroke::new(6.0_f32, Color32::from_black_alpha(150)));
                painter.line_segment([p, q], Stroke::new(3.5_f32, amber));
            }
        }
        // the places of an older program's findings are not marked on this one
        let found = if app.tp.checks_current() {
            app.tp.state.checks.len()
        } else {
            0
        };
        for i in (0..found)
            .filter(|&i| app.tp.state.checks.part(i) == Some(app.ui.v3.part))
            .filter(|_| !app.ui.v3.hide_checks)
        {
            let Some(f) = app.tp.state.checks.get(i) else {
                continue;
            };
            if f.mv.is_none()
                || f.op
                    .is_some_and(|o| sim.skip.get(o).copied().unwrap_or(false))
            {
                continue;
            }
            if let Some(a) = cam.p([f.at[0] as f32, f.at[1] as f32, f.at[2] as f32]) {
                crate::checkui::marker(&painter, a, app.ui.check_sel == Some(i), f.kind.title());
            }
        }
        // the tool glides along the move in progress, so rapids and plunges are not shown as jumps
        if let Some(n) = &now {
            cutter::draw(&painter, &cam, app, sim, n, &contacts);
        }
    }

    // where the playback line ends, for the reminder under it
    let mut label_bottom = clear.top();
    // which operation and pass the replay is on. Retracts and rapids carry no pass, so the last real pass is kept; and at high
    // speed the label changes at most a few times a second and its box keeps one width, so it does not flicker
    if let (o, Some(sim)) = (&*rp_arc, app.ui.v3.sim.as_ref()) {
        let mut cur = sim
            .done
            .saturating_sub(1)
            .min(o.moves.len().saturating_sub(1));
        while cur > 0 && sim.skip.get(o.moves[cur].op).copied().unwrap_or(false) {
            cur -= 1;
        }
        if let Some(m) = o.moves.get(cur) {
            let pass = o.moves[..=cur]
                .iter()
                .rev()
                .take_while(|x| x.op == m.op)
                .find(|x| x.pass > 0)
                .map_or(0, |x| x.pass);
            let name = app
                .doc
                .data()
                .ops
                .get(m.op)
                .map(crate::panels::operation_name)
                .unwrap_or_default();
            // the Z the pass cuts down to, as the G-code writes it (a ramp reaches it by the end of the pass)
            let (imp, top) = (app.ui.imperial, app.v3_data().stock.top_z());
            let zfmt = |z: f64| program_z(z, top, imp);
            // lowest Z of each pass of this operation, worked out once per output
            let cid = egui::Id::unique(("v3_pass_z", m.op, app.ui.v3.gen));
            let lows: std::sync::Arc<Vec<f64>> =
                ui.data(|d| d.get_temp(cid)).unwrap_or_else(|| {
                    let of_op = || o.moves.iter().filter(|x| x.op == m.op);
                    let passes = of_op().map(|x| x.pass).max().unwrap_or(0);
                    let mut v = vec![f64::INFINITY; passes + 1];
                    for x in of_op().filter(|x| x.cut && x.pass > 0) {
                        v[x.pass] = v[x.pass].min(x.from[2]).min(x.to[2]);
                    }
                    let v = std::sync::Arc::new(v);
                    ui.data_mut(|d| d.insert_temp(cid, v.clone()));
                    v
                });
            let passes = lows.len() - 1;
            let zof = |_op: usize, pass: usize| -> Option<f64> {
                lows.get(pass).copied().filter(|z| z.is_finite())
            };
            let fmt = |op: usize, pass: usize, lap: bool| {
                if pass > 0 && passes > 0 {
                    let what = if lap {
                        tr("Levelling lap").to_string()
                    } else {
                        tr_f(
                            "Pass {pass} of {passes}",
                            &[("pass", &pass), ("passes", &passes)],
                        )
                    };
                    match zof(op, pass) {
                        Some(z) => tr_f(
                            "Operation {n} · {name}  ·  {what}  ·  to Z {z}",
                            &[
                                ("n", &(op + 1)),
                                ("name", &name),
                                ("what", &what),
                                ("z", &zfmt(z)),
                            ],
                        ),
                        None => tr_f(
                            "Operation {n} · {name}  ·  {what}",
                            &[("n", &(op + 1)), ("name", &name), ("what", &what)],
                        ),
                    }
                } else {
                    tr_f(
                        "Operation {n} · {name}",
                        &[("n", &(op + 1)), ("name", &name)],
                    )
                }
            };
            let lap = m.lap && m.cut;
            let hid = egui::Id::unique("v3_label");
            let now = ui.input(|i| i.time);
            let (mut shown, since): ((usize, usize, bool), f64) = ui
                .data(|d| d.get_temp(hid))
                .unwrap_or(((m.op, pass, lap), -1.0));
            let mut since = since;
            if shown != (m.op, pass, lap) {
                if now - since > 0.3 || shown.0 != m.op && now - since > 0.1 {
                    shown = (m.op, pass, lap);
                    since = now;
                }
                // HUD label debounce: wait briefly before swapping pass/op text during fast playback.
                else {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
            ui.data_mut(|d| d.insert_temp(hid, (shown, since)));
            let widest = {
                let widest_z = (1..=passes)
                    .filter_map(|p| zof(m.op, p))
                    .map(&zfmt)
                    .max_by_key(String::len);
                // the widest text this operation can show: every digit as an 8
                let what = tr_f(
                    "Pass {pass} of {passes}",
                    &[
                        ("pass", &"8".repeat(passes.max(1).to_string().len())),
                        ("passes", &passes),
                    ],
                );
                if let Some(z) = widest_z {
                    tr_f(
                        "Operation {n} · {name}  ·  {what}  ·  to Z {z}",
                        &[
                            ("n", &(m.op + 1)),
                            ("name", &name),
                            ("what", &what),
                            ("z", &z.replace(|c: char| c.is_ascii_digit(), "8")),
                        ],
                    )
                } else {
                    tr_f(
                        "Operation {n} · {name}  ·  {what}",
                        &[("n", &(m.op + 1)), ("name", &name), ("what", &what)],
                    )
                }
            };
            // no wider than the room left of the view cube: in a narrow view the line wraps instead of running under it
            let max_w = (rect.width() - 20.0 - 18.0 - 150.0).max(140.0);
            let wg = painter.layout(widest, FontId::proportional(13.0), Color32::WHITE, max_w);
            let g = painter.layout(
                fmt(shown.0, shown.1, shown.2),
                FontId::proportional(13.0),
                Color32::WHITE,
                max_w,
            );
            let r = Rect::from_min_size(
                clear.left_top() + Vec2::new(10.0, 10.0),
                Vec2::new(wg.size().x.max(g.size().x), g.size().y) + Vec2::new(18.0, 10.0),
            );
            painter.rect_filled(r, 6.0, Color32::from_black_alpha(150));
            painter.galley(r.min + Vec2::new(9.0, 5.0), g, Color32::WHITE);
            label_bottom = r.bottom();
        }
    }

    // what the program is doing when it is not cutting: a stop for the operator, or the wait for the spindle
    {
        let st = &app.ui.v3;
        let step = st
            .cum
            .partition_point(|&c| c <= st.t + 1e-12)
            .min(rp_arc.moves.len().saturating_sub(1));
        let stop = st
            .stops
            .iter()
            .find(|s| (s.0 - st.t).abs() < 1e-9 && !st.playing)
            .map(|s| s.1.clone());
        let touch = contacts.first().map(|(ci, p)| {
            let n = ci + 1;
            (
                if *p == patiocnc_core::checks::Part::Holder {
                    tr_f("The tool holder runs into Clamp {n}", &[("n", &n)])
                } else {
                    tr_f("The tool runs into Clamp {n}", &[("n", &n)])
                },
                tr("Move the clamp, raise the safe height or use a longer tool.").to_string(),
                2u8,
            )
        });
        let msg = match (stop, rp_arc.info.get(step).map(|i| &i.kind)) {
            (Some(m), _) => Some((
                tr_f("Paused: {m}", &[("m", &m)]),
                tr("Press Play to continue").to_string(),
                1u8,
            )),
            _ if touch.is_some() => touch,
            (None, Some(patiocnc_core::replay::Kind::Wait(s))) if st.playing || st.t > 0.0 => {
                Some((
                    tr_f("Waiting {s} s for the spindle to reach speed", &[("s", &s)]),
                    String::new(),
                    0u8,
                ))
            }
            _ => None,
        };
        if let Some((a, b, amber)) = msg {
            let free = crate::checkui::list::clear_of(ui.ctx(), rect);
            let font = FontId::proportional(13.0);
            let g1 = painter.layout(
                a,
                font.clone(),
                Color32::WHITE,
                (free.width() - 80.0).max(120.0),
            );
            let g2 = (!b.is_empty()).then(|| {
                painter.layout_no_wrap(
                    b,
                    FontId::proportional(12.0),
                    Color32::from_white_alpha(200),
                )
            });
            let w = g1.size().x.max(g2.as_ref().map_or(0.0, |g| g.size().x)) + 24.0;
            let h = g1.size().y + g2.as_ref().map_or(0.0, |g| g.size().y + 2.0) + 14.0;
            let r = Rect::from_center_size(
                Pos2::new(
                    free.center().x,
                    rect.bottom().min(above_bottom + 34.0) - 70.0 - h / 2.0,
                ),
                Vec2::new(w, h),
            );
            painter.rect_filled(
                r,
                8.0,
                match amber {
                    2 => Color32::from_rgba_unmultiplied(170, 25, 30, 230),
                    1 => Color32::from_rgba_unmultiplied(150, 100, 0, 225),
                    _ => Color32::from_black_alpha(170),
                },
            );
            let y2 = r.min.y + 7.0 + g1.size().y + 2.0;
            painter.galley(
                Pos2::new(r.center().x - g1.size().x / 2.0, r.min.y + 7.0),
                g1,
                Color32::WHITE,
            );
            if let Some(g) = g2 {
                painter.galley(
                    Pos2::new(r.center().x - g.size().x / 2.0, y2),
                    g,
                    Color32::WHITE,
                );
            }
        }
    }

    // a reminder that part of the job is left out of the picture, with a way back
    // (under the playback line, which can take two lines in a narrow view)
    let n_hid = app.ui.v3.hid.iter().filter(|&&h| h).count();
    if n_hid > 0 {
        let text = if app.canvas.solo_op.is_some() {
            tr("Exit Solo").to_string()
        } else {
            patiocnc_core::i18n::tr_n(
                n_hid as u64,
                "{n} operation hidden · Show all",
                "{n} operations hidden · Show all",
            )
        };
        let g = painter.layout_no_wrap(text, FontId::proportional(12.5), Color32::WHITE);
        let r = Rect::from_min_size(
            Pos2::new(
                rect.left() + 10.0,
                (clear.top() + 50.0).max(label_bottom + 8.0),
            ),
            g.size() + Vec2::new(18.0, 8.0),
        );
        let resp = ui
            .interact(r, ui.scope_id().with("v3_show_all"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        painter.rect_filled(
            r,
            6.0,
            Color32::from_black_alpha(if resp.hovered() { 200 } else { 150 }),
        );
        painter.galley(r.min + Vec2::new(9.0, 4.0), g, Color32::WHITE);
        if resp.clicked() {
            if app.canvas.solo_op.is_some() {
                app.canvas.solo_op = None;
            } else {
                app.doc.set_hidden_ops(vec![]);
            }
        }
    }
    if app.ui.v3.catching_up {
        let total = rp_arc.moves.len().max(1);
        let pct = (app.ui.v3.sim.as_ref().map_or(0, |s| s.done) * 100 / total).min(99);
        let r = Rect::from_center_size(rect.center(), Vec2::new(240.0, 44.0));
        painter.rect_filled(r, 8.0, Color32::from_black_alpha(170));
        let c = r.left_center() + Vec2::new(26.0, 0.0);
        let a = ui.input(|i| i.time) as f32 * 6.0;
        let pts: Vec<Pos2> = (0..=18)
            .map(|k| {
                let t = a + k as f32 * 0.2;
                c + Vec2::new(t.cos(), t.sin()) * 9.0
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(2.5_f32, Color32::WHITE)));
        painter.text(
            c + Vec2::new(24.0, 0.0),
            egui::Align2::LEFT_CENTER,
            tr_f("Preparing 3D preview… {pct}%", &[("pct", &pct)]),
            FontId::proportional(13.0),
            Color32::WHITE,
        );
    }
    if let Some(e) = &app.tp.state.gen_error {
        // framed like the message bars: the panel colour, the error icon, and the same softer red (plain red on the dark canvas is hard to read)
        let col = crate::msg::colour(crate::app::Level::Error, dark);
        let g = painter.layout(
            e.text.clone(),
            FontId::proportional(13.0),
            col,
            (rect.width() - 24.0 - 44.0 - 150.0).max(100.0),
        );
        let r = Rect::from_min_size(
            clear.left_top() + Vec2::new(12.0, 10.0),
            g.size() + Vec2::new(44.0, 20.0),
        );
        painter.rect_filled(r, 8.0, app.ui.theme.header());
        painter.rect_stroke(
            r,
            8.0,
            Stroke::new(1.0_f32, col.gamma_multiply(0.55)),
            egui::StrokeKind::Middle,
        );
        let c = Pos2::new(r.left() + 20.0, r.top() + 10.0 + 9.0);
        painter.circle_filled(c, 8.0, col);
        painter.line_segment(
            [c + Vec2::new(0.0, -3.5), c + Vec2::new(0.0, 1.0)],
            Stroke::new(1.8_f32, Color32::WHITE),
        );
        painter.circle_filled(c + Vec2::new(0.0, 4.0), 1.1, Color32::WHITE);
        painter.galley(r.left_top() + Vec2::new(36.0, 10.0), g, col);
    } else if rp_arc.moves.is_empty() {
        painter.text(
            clear.center_top() + Vec2::new(0.0, 14.0),
            egui::Align2::CENTER_TOP,
            tr("No toolpaths yet: add an operation to preview the cut"),
            FontId::proportional(13.0),
            ui.visuals().weak_text_color(),
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Pre-tessellated 3D toolpath mesh cache (avoids re-projecting & re-tessellating every idle frame)

/// Above this many moves the 3D toolpath is tessellated without feathering (egui's anti-aliasing), as the 2D canvas does
/// (`canvas::render`): feathering about doubles the vertices to build, keep and copy every frame.
const FEATHER_MAX_MOVES: usize = 20_000;

/// The one slot in egui's temp memory for the 3D toolpath mesh: one for the whole preview, not one per part. The part is in the key,
/// so switching parts rebuilds into the same slot and at most one mesh is kept.
fn toolpath_mesh_id() -> egui::Id {
    egui::Id::unique("v3_toolpath_mesh")
}

/// The colour of a rapid's line in the 3D toolpath: stronger once executed.
fn rapid_grey(executed: bool) -> Color32 {
    Color32::from_rgba_unmultiplied(160, 160, 160, if executed { 150 } else { 50 })
}

/// Where the toolpath tessellated both ways for playing (`play_mesh`) is kept, with the key (its `done` at 0) it was made for.
fn play_mesh_id() -> egui::Id {
    egui::Id::unique("v3_toolpath_play_mesh")
}

type PlayCache = Arc<(Toolpath3dMeshKey, play_mesh::PlayMesh)>;

/// Frees the cached 3D toolpath meshes; egui never drops temp memory by itself.
fn drop_toolpath_mesh(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<Arc<Cached3dToolpathMesh>>(toolpath_mesh_id());
        d.remove::<PlayCache>(play_mesh_id());
    });
}

/// egui's tessellation options for a toolpath of `n_moves` moves: feathering off above `FEATHER_MAX_MOVES`.
fn toolpath_tess_options(
    mut opts: egui::epaint::TessellationOptions,
    n_moves: usize,
) -> egui::epaint::TessellationOptions {
    opts.feathering &= n_moves <= FEATHER_MAX_MOVES;
    opts
}

/// Everything besides the program, the step and the camera that decides how the 3D toolpath looks.
#[derive(Clone, PartialEq)]
struct ToolpathStyle {
    ppp: f32,
    dark: bool,
    show_toolpath: bool,
    show_rapids: bool,
    /// Per operation: the pointer is over it in a list (drawn wider).
    hot_ops: Vec<bool>,
    /// Per operation: hidden from the preview.
    skip: Vec<bool>,
    /// Per operation: a pen's width and ink colour.
    pen_dia: Vec<Option<(f64, Color32)>>,
    /// egui's tessellation options (Preferences can change them), with feathering off for a big program.
    tess: egui::epaint::TessellationOptions,
    /// The font atlas's size and its pre-rasterized discs. egui 0.38 no longer lets an app read the discs, so they stay empty and
    /// small filled circles (the pen's dots) are tessellated as polygons, which looks the same.
    font_tex_size: [usize; 2],
    discs: Vec<(f32, f32, Rect)>,
}

impl ToolpathStyle {
    fn new(ctx: &egui::Context, app: &App, n_moves: usize, skip: &[bool]) -> Self {
        let hover_ops = crate::hoverlink::ids(ctx);
        let data = app.v3_data();
        // a pen leaves ink: a line as wide as the pen, on the paper, as far as the replay has got
        let pen_dia = data
            .ops
            .iter()
            .map(|op| {
                if op.p.kind != patiocnc_core::opkind::OpKind::Draw {
                    return None;
                }
                data.tools.iter().find(|t| t.id == op.p.tool).map(|t| {
                    let c = t.ink_rgb().unwrap_or(crate::toolmgr::DEFAULT_INK);
                    (t.dia, Color32::from_rgb(c[0], c[1], c[2]))
                })
            })
            .collect();
        let tess = toolpath_tess_options(ctx.tessellation_options(|o| *o), n_moves);
        let (font_tex_size, discs) = ctx.fonts(|f| (f.font_image_resolution(), Vec::new()));
        ToolpathStyle {
            ppp: ctx.pixels_per_point(),
            dark: app.ui.theme.dark,
            show_toolpath: app.canvas.overlays.toolpath,
            show_rapids: app.canvas.overlays.rapids,
            hot_ops: data
                .ops
                .iter()
                .map(|op| hover_ops.contains(&op.id))
                .collect(),
            skip: skip.to_vec(),
            pen_dia,
            tess,
            font_tex_size,
            discs,
        }
    }

    /// A tessellator set up as egui's own for the frame (`Context::tessellate`), so the cached mesh matches the shapes it replaces.
    /// Without the atlas's discs (egui 0.38 does not give them out), small circles are tessellated as polygons.
    fn tessellator(&self, _ctx: &egui::Context) -> egui::epaint::Tessellator {
        egui::epaint::Tessellator::new(self.ppp, self.tess, self.font_tex_size, Vec::new())
    }
}

/// What the cached 3D toolpath mesh was made from. Equal keys draw the same picture:
/// - the program: `gen` moves on with every new output, project, part or set of hidden operations (`sync`), and is never reset
///   (`State` lives as long as the app), so a new project cannot meet an old count; the part is kept too;
/// - the step: `done`, which moves are drawn as executed (the stroke in progress is drawn outside the cache);
/// - the camera: what `Cam::new` reads (yaw, pitch, distance, target, orthographic, how far back the orthographic eye is) and the
///   viewport, whose height sets the focal length and whose centre the picture's centre (the field of view is fixed);
/// - the style: DPI, theme, hover, hidden operations, overlays, pens, tessellation (`ToolpathStyle`).
#[derive(Clone, PartialEq)]
struct Toolpath3dMeshKey {
    v3_gen: u64,
    part: usize,
    done: usize,
    yaw_bits: u32,
    pitch_bits: u32,
    dist_bits: u32,
    target_bits: [u32; 3],
    ortho: bool,
    back_bits: u32,
    rect_bits: [u32; 4],
    style: ToolpathStyle,
}

impl Toolpath3dMeshKey {
    fn new(st: &State, done: usize, rect: Rect, style: ToolpathStyle) -> Self {
        Self {
            v3_gen: st.gen,
            part: st.part,
            done,
            yaw_bits: st.yaw.to_bits(),
            pitch_bits: st.pitch.to_bits(),
            dist_bits: st.dist.to_bits(),
            target_bits: st.target.map(f32::to_bits),
            ortho: st.ortho,
            back_bits: st.back.to_bits(),
            rect_bits: [
                rect.min.x.to_bits(),
                rect.min.y.to_bits(),
                rect.max.x.to_bits(),
                rect.max.y.to_bits(),
            ],
            style,
        }
    }
}

/// The 3D toolpath, tessellated: when move `done` is a pen's stroke, `below` holds what is drawn for the moves before it and `above`
/// the rest, and the stroke in progress goes between the two, where the per-frame drawing put it; otherwise all is in `below`.
struct Cached3dToolpathMesh {
    key: Toolpath3dMeshKey,
    below: Arc<egui::Mesh>,
    above: Arc<egui::Mesh>,
}

impl Cam {
    /// The ends of a move on screen, for a line up to `w` wide; `None` when the camera cannot see it or it is off the picture. Close up
    /// most of a program is off the picture, and leaving it out keeps zooming in quick.
    fn segment(&self, m: &Move, w: f32) -> Option<(Pos2, Pos2)> {
        let (a, b) = (self.p(p3(m.from))?, self.p(p3(m.to))?);
        // room for the line's width, its corners and its soft edge
        let seen = self.view.expand(w * 4.0 + 4.0);
        let off = a.x.max(b.x) < seen.min.x
            || a.x.min(b.x) > seen.max.x
            || a.y.max(b.y) < seen.min.y
            || a.y.min(b.y) > seen.max.y;
        (!off).then_some((a, b))
    }
}

/// The widest line of the toolpath (the hovered operation), points.
const WIDEST: f32 = 2.8;

/// A move along the paper (not the pen going down or up).
fn sideways(m: &Move) -> bool {
    (m.to[0] - m.from[0]).abs() + (m.to[1] - m.from[1]).abs() > 1e-9
}

/// The pen's line width on screen at `at`: the pen's diameter seen from the camera, 2 to 40 points.
fn ink_w(cam: &Cam, at: [f32; 3], dia: f64) -> f32 {
    match (cam.p(at), cam.p([at[0] + dia as f32, at[1], at[2]])) {
        (Some(a), Some(b)) => a.distance(b).clamp(2.0, 40.0),
        _ => 1.6,
    }
}

fn p3(q: [f64; 3]) -> [f32; 3] {
    [q[0] as f32, q[1] as f32, q[2] as f32]
}

/// The pen's stroke in progress: the part of move `done` the play position has got through, when that move draws (a pen operation's
/// sideways cut, not hidden) and play has started. Its ends on screen, width and ink.
fn pen_in_progress(
    st: &State,
    o: &Replay,
    done: usize,
    cam: &Cam,
    style: &ToolpathStyle,
) -> Option<(Pos2, Pos2, f32, Color32)> {
    let m = o.moves.get(done)?;
    if !(done > 0 || st.t > 0.0) || style.skip.get(m.op).copied().unwrap_or(false) {
        return None;
    }
    let (dia, ink) = style.pen_dia.get(m.op).copied().flatten()?;
    if !(m.cut && sideways(m)) {
        return None;
    }
    let start = if done > 0 {
        st.cum.get(done - 1).copied().unwrap_or(0.0)
    } else {
        0.0
    };
    let progress = if m.dt > 1e-12 {
        ((st.t - start) / m.dt).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let end = [0, 1, 2].map(|k| (m.from[k] + (m.to[k] - m.from[k]) * progress) as f32);
    let beg = p3(m.from);
    Some((cam.p(beg)?, cam.p(end)?, ink_w(cam, beg, dia), ink))
}

/// Tessellates the 3D toolpath as the per-frame drawing did, shape for shape and in the same order: executed moves in their
/// operation's colour, those to come faint, the hovered operation wider, rapids grey, a pen's executed strokes as ink with a dot at
/// the end. Returns the meshes before and from move `done` when that move is a pen's stroke (see `Cached3dToolpathMesh`).
fn build_3d_toolpath_mesh(
    o: &Replay,
    done: usize,
    cam: &Cam,
    style: &ToolpathStyle,
    mut tess: egui::epaint::Tessellator,
) -> (egui::Mesh, egui::Mesh) {
    let mut below: Option<egui::Mesh> = None;
    let mut mesh = egui::Mesh::default();
    let mut run = RunLine::new(style.ppp);
    let mut run_key: Option<(usize, bool)> = None;

    for (i, m) in o.moves.iter().enumerate() {
        // split only where a stroke in progress can go, so a program without pens builds one mesh in one growing buffer
        if i == done && style.pen_dia.get(m.op).copied().flatten().is_some() && m.cut && sideways(m)
        {
            below = Some(std::mem::take(&mut mesh));
        }
        if style.skip.get(m.op).copied().unwrap_or(false) {
            run.flush(run_key, style, &mut tess, &mut mesh);
            run_key = None;
            continue;
        }
        let executed = i < done;
        if let Some((dia, ink_col)) = style.pen_dia.get(m.op).copied().flatten() {
            // only the moves along the paper draw, and only those the replay has passed (the one in progress is drawn per frame)
            if m.cut && sideways(m) && executed {
                let beg = p3(m.from);
                let w = ink_w(cam, beg, dia);
                if let Some((a, b)) = cam.segment(m, w) {
                    tess.tessellate_line_segment([a, b], Stroke::new(w, ink_col), &mut mesh);
                    tess.tessellate_circle(
                        egui::epaint::CircleShape::filled(b, w / 2.0, ink_col),
                        &mut mesh,
                    );
                }
            }
            // what is drawn is shown as ink, not as a coloured toolpath line over it; what is still to come stays a faint line
            if m.cut && executed {
                run.flush(run_key, style, &mut tess, &mut mesh);
                run_key = None;
                continue;
            }
        }
        if !m.cut {
            run.flush(run_key, style, &mut tess, &mut mesh);
            run_key = None;
            if style.show_rapids {
                if let Some((a, b)) = cam.segment(m, WIDEST) {
                    let grey = rapid_grey(executed);
                    tess.tessellate_line_segment([a, b], Stroke::new(1.0_f32, grey), &mut mesh);
                }
            }
            continue;
        }
        if !style.show_toolpath {
            run.flush(run_key, style, &mut tess, &mut mesh);
            run_key = None;
            continue;
        }
        let key = (m.op, executed);
        if run_key != Some(key) {
            run.flush(run_key, style, &mut tess, &mut mesh);
            run_key = Some(key);
        }
        let Some((a, b)) = cam.segment(m, WIDEST) else {
            run.flush(run_key, style, &mut tess, &mut mesh);
            continue;
        };
        run.push(a, b);
    }
    run.flush(run_key, style, &mut tess, &mut mesh);
    match below {
        Some(below) => (below, mesh),
        None => (mesh, egui::Mesh::default()),
    }
}

// ---------------------------------------------------------------------------------------------
// GPU renderer: a full-screen pass that ray-marches the height texture, so walls and floors are
// shaded per pixel at the simulation's resolution instead of through a coarse mesh.

#[derive(Default)]
pub struct GlRes {
    prog: Option<glow::Program>,
    vao: Option<glow::VertexArray>,
    tex: Option<glow::Texture>,
    dims: (usize, usize),
    /// The highest surface per tile of the grid (`skip_tiles`).
    tiles: Option<glow::Texture>,
    tile_dims: (usize, usize),
    tried: bool,
    pub ok: bool,
}

#[derive(Clone, Copy)]
pub struct Uniforms {
    eye: V3,
    f: V3,
    r: V3,
    u: V3,
    tanh: f32,
    ortho: f32,
    /// Where the height grid starts on the stock, mm.
    org: [f32; 2],
    bx: V3,
    cell: f32,
    n: [i32; 2],
    wood: V3,
    floor: V3,
    side: V3,
    grain: f32,
    rings: f32,
    brush: f32,
}

const VS: &str = "void main(){ vec2 p = vec2(float(gl_VertexID & 1) * 2.0 - 1.0, float(gl_VertexID >> 1) * 2.0 - 1.0); gl_Position = vec4(p, 0.0, 1.0); }";

const FS: &str = r#"
uniform sampler2D u_h, u_top;
uniform vec3 u_eye, u_f, u_r, u_u;
uniform vec2 u_org, u_res, u_o;
uniform float u_tanh, u_cell, u_ortho;
uniform vec3 u_box, u_wood, u_floor, u_side;
uniform float u_grain, u_rings, u_brush;
uniform ivec2 u_n;
out vec4 o;

// the grid covers only what the program cuts (from u_o on): the stock around it is uncut
float Hc(int i, int j) { return (i < 0 || j < 0 || i >= u_n.x || j >= u_n.y) ? 0.0 : texelFetch(u_h, ivec2(i, j), 0).r; }
float H(vec2 p) {
    vec2 q = clamp(p, vec2(0.0), u_box.xy);
    vec2 g = (q - u_o) / u_cell; vec2 f = floor(g); vec2 a = g - f; int i = int(f.x), j = int(f.y);
    return mix(mix(Hc(i, j), Hc(i + 1, j), a.x), mix(Hc(i, j + 1), Hc(i + 1, j + 1), a.x), a.y);
}
// how far along the ray `p + d * s` nothing can be hit: to the edge of the tile `p` is in, or down to the highest surface in it
float clear_run(vec3 p, vec3 d) {
    vec2 g = (p.xy - u_o) / u_cell;
    if (g.x < 0.0 || g.y < 0.0 || g.x >= float(u_n.x - 1) || g.y >= float(u_n.y - 1)) return 0.0;
    vec2 tile = floor(g / TILE);
    float top = texelFetch(u_top, ivec2(tile), 0).r;
    if (p.z <= top) return 0.0;
    vec2 lo = (tile * TILE - g) * u_cell, hi = lo + TILE * u_cell;
    vec2 e = vec2(d.x > 0.0 ? hi.x : lo.x, d.y > 0.0 ? hi.y : lo.y) / (d.xy + vec2(1e-9));
    float s = min(abs(e.x), abs(e.y));
    return d.z < 0.0 ? min(s, (top - p.z) / d.z) : s;
}
const vec3 L = vec3(-0.45, -0.55, 0.75) / 1.0;

float hash3(vec3 q) { q = fract(q * 0.3183099 + vec3(0.71, 0.113, 0.419)); q *= 17.0; return fract(q.x * q.y * q.z * (q.x + q.y + q.z)); }
// speckle for foam: pores of about half a millimetre plus coarser blotches
float grain(vec3 p) { return 0.65 * (hash3(floor(p / 0.5)) - 0.5) + 0.35 * (hash3(floor(p / 2.0) + 7.0) - 0.5); }

// stylised wood: soft wavy growth lines running along X, plus long thin fibres
float wood(vec3 p) {
    float w = p.y * 0.55 + 2.2 * sin(p.x * 0.021 + p.y * 0.07) + 0.8 * sin(p.x * 0.067 - p.y * 0.11);
    float lines = sin(w * 2.1 + 0.9 * sin(p.x * 0.05 + w));
    float fibre = hash3(vec3(floor(p.x / 9.0), floor(p.y * 2.2), floor(p.z * 2.2))) - 0.5;
    return 0.65 * lines + 0.35 * fibre;
}

// brushed metal: very fine streaks along X, some of them longer than others
float brushed(vec3 p) {
    float fine = hash3(vec3(floor(p.x / 14.0), floor(p.y * 14.0), floor(p.z * 14.0))) - 0.5;
    float broad = hash3(vec3(floor(p.x / 60.0) + 3.0, floor(p.y * 3.0), floor(p.z * 3.0))) - 0.5;
    return 0.7 * fine + 0.3 * broad;
}

// returns colour in rgb, coverage in a
vec4 shade(vec2 pix) {
    vec2 ndc = pix / u_res * 2.0 - 1.0;
    vec3 d = normalize(u_f + u_r * (ndc.x * u_tanh * u_res.x / u_res.y) + u_u * (ndc.y * u_tanh));
    vec3 ro = u_eye;
    if (u_ortho > 0.0) { d = u_f; ro = u_eye + u_r * (ndc.x * u_ortho * u_res.x / u_res.y) + u_u * (ndc.y * u_ortho); }
    vec3 bmin = vec3(0.0, 0.0, -u_box.z), bmax = vec3(u_box.x, u_box.y, 0.0);
    vec3 inv = 1.0 / (d + vec3(1e-9));
    vec3 a = (bmin - ro) * inv, b = (bmax - ro) * inv;
    vec3 tn = min(a, b), tf = max(a, b);
    float tin = max(max(tn.x, tn.y), tn.z), tout = min(min(tf.x, tf.y), tf.z);
    if (tout <= max(tin, 0.0)) return vec4(0.0);
    vec3 fn = vec3(0.0);
    if (tin == tn.x) fn = vec3(-sign(d.x), 0.0, 0.0); else if (tin == tn.y) fn = vec3(0.0, -sign(d.y), 0.0); else fn = vec3(0.0, 0.0, -sign(d.z));
    float t = tin; vec3 p = ro + d * t;
    bool hit = false, face = false;
    if (p.z <= H(p.xy) + 1e-4) { hit = true; face = fn.z == 0.0; }
    else {
        float prev = t;
        float span = tout - tin;
        // steps of a little over half a cell, or half a pixel where a pixel is larger (zoomed out on a fine grid): the search below
        // finds the surface within the step, and detail smaller than a pixel cannot be seen anyway
        for (int i = 0; i < 2000; i++) {
            float px = 2.0 * (u_ortho > 0.0 ? u_ortho : t * u_tanh) / u_res.y;
            float base = max(u_cell * 0.6, px * 0.5);
            // grow step gently with step count and guarantee the loop reaches `tout` even when zoomed in on a fine grid
            float st = max(base * (1.0 + float(i) * 0.004), span / 2000.0);
            // open space over a pocket's floor is crossed a tile at a time
            t += max(st, clear_run(p, d));
            bool last = false;
            if (t > tout) { t = tout; last = true; }
            p = ro + d * t;
            if (p.z <= H(p.xy)) {
                float lo = prev, hi = t;
                for (int k = 0; k < 7; k++) { float m = 0.5 * (lo + hi); vec3 q = ro + d * m; if (q.z <= H(q.xy)) hi = m; else lo = m; }
                t = hi; p = ro + d * t; hit = true; break;
            }
            if (last) break;
            prev = t;
        }
    }
    if (!hit) return vec4(0.0);
    vec3 Ln = normalize(L);
    float flat_ = 0.45 + 0.55 * Ln.z;
    vec3 c;
    bool through = false;
    if (face) {
        c = u_side * (0.55 + 0.45 * max(dot(fn, Ln), 0.0));
        // darker towards the bottom edge, like a real cross-section
        c *= 1.0 - 0.18 * clamp(-p.z / u_box.z, 0.0, 1.0);
    } else {
        // the slope over a cell and a half each way (or a pixel, zoomed out): wider makes every edge look rounded
        float e = max(u_cell * 1.5, 2.0 * (u_ortho > 0.0 ? u_ortho : length(p - ro) * u_tanh) / u_res.y);
        float gx = (H(p.xy + vec2(e, 0.0)) - H(p.xy - vec2(e, 0.0))) / (2.0 * e);
        float gy = (H(p.xy + vec2(0.0, e)) - H(p.xy - vec2(0.0, e))) / (2.0 * e);
        vec3 n = normalize(vec3(-gx, -gy, 1.0));
        float k = (0.45 + 0.55 * max(dot(n, Ln), 0.0)) / flat_;
        k *= 1.0 - 0.32 * clamp(-p.z / u_box.z, 0.0, 1.0);
        through = H(p.xy) <= -u_box.z + 1e-3;
        c = (through ? u_floor : u_wood) * k;
    }
    if (u_grain > 0.0) c *= 1.0 + u_grain * 0.28 * grain(p);
    if (u_brush > 0.0 && (face || !through)) c *= 1.0 + u_brush * 0.05 * brushed(face ? vec3(p.x, p.y + p.z * 1.4, p.z) : p);
    if (u_rings > 0.0 && (face || !through)) c *= 1.0 + u_rings * 0.075 * wood(face ? vec3(p.x, p.y + p.z * 1.4, p.z) : p);
    return vec4(c, 1.0);
}

void main() {
    vec2 pix = gl_FragCoord.xy - u_org;
    vec2 offs[4] = vec2[4](vec2(-0.125, -0.375), vec2(0.375, -0.125), vec2(0.125, 0.375), vec2(-0.375, 0.125));
    vec4 r0 = shade(pix + offs[0]), r2 = shade(pix + offs[2]);
    r0.rgb *= r0.a; r2.rgb *= r2.a;
    vec4 acc = r0 + r2;
    // the other two samples only where there is an edge to smooth: these two differ, or the pixels next to this one do
    vec4 diff = max(abs(r0 - r2), 0.4 * fwidth(acc));
    if (max(max(diff.r, diff.g), max(diff.b, diff.a)) > 0.02) {
        for (int s = 1; s < 4; s += 2) {
            vec4 r = shade(pix + offs[s]);
            acc += vec4(r.rgb * r.a, r.a);
        }
        acc *= 0.5;
    }
    acc *= 0.5;
    if (acc.a <= 0.0) discard;
    o = vec4(min(acc.rgb, vec3(1.0)), acc.a);
}
"#;

fn build(
    gl: &glow::Context,
    sv: eframe::egui_glow::ShaderVersion,
) -> Result<(glow::Program, glow::VertexArray), String> {
    unsafe {
        let head = format!(
            "{}{}",
            sv.version_declaration(),
            if sv.is_embedded() {
                "precision highp float;\nprecision highp int;\nprecision highp sampler2D;\n"
            } else {
                ""
            }
        );
        let head = format!("{head}#define TILE {}.0\n", skip_tiles::TILE);
        let mk = |kind: u32, src: &str| -> Result<glow::Shader, String> {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, &format!("{head}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                return Err(gl.get_shader_info_log(s));
            }
            Ok(s)
        };
        let vs = mk(glow::VERTEX_SHADER, VS)?;
        let fs = mk(glow::FRAGMENT_SHADER, FS)?;
        let p = gl.create_program()?;
        gl.attach_shader(p, vs);
        gl.attach_shader(p, fs);
        gl.link_program(p);
        if !gl.get_program_link_status(p) {
            return Err(gl.get_program_info_log(p));
        }
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        let vao = gl.create_vertex_array()?;
        Ok((p, vao))
    }
}

/// Issue a tiny draw after the first frame. Some drivers specialize the shader on its first draw, even after it is linked.
/// The ray points away from the dummy stock, so this paints no visible pixels.
pub fn warm_gl(ui: &Ui, app: &App) -> bool {
    if cfg!(test) || app.ui.v3.glres.lock().is_ok_and(|r| r.tried) {
        return true;
    }
    let ctx = ui.ctx().clone();
    if ctx.cumulative_frame_nr() == 0 {
        ctx.request_repaint();
        return false;
    }
    let rect = Rect::from_min_size(ui.max_rect().min, Vec2::splat(1.0));
    let glres = app.ui.v3.glres.clone();
    ui.painter().add(egui::PaintCallback {
        rect,
        callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
            let pending = PendingHeightmap::new(Some(HeightUpload {
                n: (1, 1),
                rect: [0, 0, 0, 0],
                z: vec![0.0],
                tiles: ([0; 4], vec![0.0]),
            }));
            let u = Uniforms {
                eye: [2.0, 0.5, 0.0],
                f: [1.0, 0.0, 0.0],
                r: [0.0, 1.0, 0.0],
                u: [0.0, 0.0, 1.0],
                tanh: 0.3,
                ortho: 0.0,
                bx: [1.0; 3],
                cell: 1.0,
                org: [0.0; 2],
                n: [1, 1],
                wood: [0.0; 3],
                side: [0.0; 3],
                floor: [0.0; 3],
                grain: 0.0,
                rings: 0.0,
                brush: 0.0,
            };
            draw_gl(&glres, &pending, &u, &info, painter);
            ctx.request_repaint();
        })),
    });
    false
}

fn compile(r: &mut GlRes, gl: &glow::Context) {
    if !r.tried {
        r.tried = true;
        let sv = eframe::egui_glow::ShaderVersion::get(gl);
        if sv.is_new_shader_interface() {
            match build(gl, sv) {
                Ok((p, v)) => {
                    r.prog = Some(p);
                    r.vao = Some(v);
                    r.ok = true;
                }
                Err(e) => eprintln!("3D preview shader failed: {e}"),
            }
        } else {
            eprintln!("3D preview needs OpenGL 3.1 or newer");
        }
    }
}

/// Values for part of a grid: the size of the whole grid, the rectangle they fill (`[x0, y0, x1, y1]`, inclusive), and the values row
/// by row.
type GridPart<'a> = ((usize, usize), [usize; 4], &'a [f32]);

/// Binds a texture of one float per point to `unit` (made on first use), after writing the points of `up` to it.
fn bind_grid(
    gl: &glow::Context,
    unit: u32,
    tex: &mut Option<glow::Texture>,
    dims: &mut (usize, usize),
    up: Option<GridPart>,
) {
    unsafe {
        gl.active_texture(unit);
        if tex.is_none() {
            *tex = gl.create_texture().ok();
        }
        gl.bind_texture(glow::TEXTURE_2D, *tex);
        let Some(((nx, ny), [x0, y0, x1, y1], z)) = up else {
            return;
        };
        let valid =
            x0 <= x1 && y0 <= y1 && x1 < nx && y1 < ny && z.len() == (x1 + 1 - x0) * (y1 + 1 - y0);
        let whole = valid && x0 == 0 && y0 == 0 && x1 + 1 == nx && y1 + 1 == ny;
        if *dims != (nx, ny) {
            // a grid of a new size: the whole grid directly when we have it, otherwise zeros first
            let zero;
            let all = if whole {
                z
            } else {
                zero = vec![0.0_f32; nx * ny];
                &zero
            };
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R32F as i32,
                nx as i32,
                ny as i32,
                0,
                glow::RED,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(as_bytes(all))),
            );
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::NEAREST),
                (glow::TEXTURE_MAG_FILTER, glow::NEAREST),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            *dims = (nx, ny);
            if whole {
                return;
            }
        }
        if valid {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x0 as i32,
                y0 as i32,
                (x1 + 1 - x0) as i32,
                (y1 + 1 - y0) as i32,
                glow::RED,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(as_bytes(z))),
            );
        }
    }
}

/// The floats as the bytes OpenGL reads.
fn as_bytes(z: &[f32]) -> &[u8] {
    // any bit pattern is a valid byte, and the bytes of the slice live as long as it does
    unsafe { std::slice::from_raw_parts(z.as_ptr() as *const u8, std::mem::size_of_val(z)) }
}

fn draw_gl(
    res: &std::sync::Mutex<GlRes>,
    pending: &PendingHeightmap,
    u: &Uniforms,
    info: &egui::PaintCallbackInfo,
    painter: &eframe::egui_glow::Painter,
) {
    let gl: &glow::Context = painter.gl();
    let mut r = res.lock().unwrap_or_else(|e| e.into_inner());
    compile(&mut r, gl);
    if !r.ok {
        return;
    }
    unsafe {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        let up = pending.lock().unwrap_or_else(|e| e.into_inner()).take();
        let (heights, tiles) = match &up {
            Some(u) => (
                Some((u.n, u.rect, &u.z[..])),
                Some((skip_tiles::count(u.n), u.tiles.0, &u.tiles.1[..])),
            ),
            None => (None, None),
        };
        let r = &mut *r;
        bind_grid(gl, glow::TEXTURE2, &mut r.tiles, &mut r.tile_dims, tiles);
        bind_grid(gl, glow::TEXTURE1, &mut r.tex, &mut r.dims, heights);
        if r.dims == (0, 0) {
            gl.active_texture(glow::TEXTURE0);
            return;
        }
        let vp = info.viewport_in_pixels();
        let Some(prog) = r.prog else {
            gl.active_texture(glow::TEXTURE0);
            return;
        };
        gl.use_program(Some(prog));
        let loc = |n: &str| gl.get_uniform_location(prog, n);
        gl.uniform_1_i32(loc("u_h").as_ref(), 1);
        gl.uniform_1_i32(loc("u_top").as_ref(), 2);
        gl.uniform_3_f32_slice(loc("u_eye").as_ref(), &u.eye);
        gl.uniform_3_f32_slice(loc("u_f").as_ref(), &u.f);
        gl.uniform_3_f32_slice(loc("u_r").as_ref(), &u.r);
        gl.uniform_3_f32_slice(loc("u_u").as_ref(), &u.u);
        gl.uniform_2_f32(
            loc("u_org").as_ref(),
            vp.left_px as f32,
            vp.from_bottom_px as f32,
        );
        gl.uniform_2_f32(
            loc("u_res").as_ref(),
            vp.width_px as f32,
            vp.height_px as f32,
        );
        gl.uniform_1_f32(loc("u_tanh").as_ref(), u.tanh);
        gl.uniform_1_f32(loc("u_ortho").as_ref(), u.ortho);
        gl.uniform_1_f32(loc("u_cell").as_ref(), u.cell);
        gl.uniform_2_f32(loc("u_o").as_ref(), u.org[0], u.org[1]);
        gl.uniform_3_f32_slice(loc("u_box").as_ref(), &u.bx);
        gl.uniform_3_f32_slice(loc("u_wood").as_ref(), &u.wood);
        gl.uniform_3_f32_slice(loc("u_floor").as_ref(), &u.floor);
        gl.uniform_3_f32_slice(loc("u_side").as_ref(), &u.side);
        gl.uniform_1_f32(loc("u_grain").as_ref(), u.grain);
        gl.uniform_1_f32(loc("u_rings").as_ref(), u.rings);
        gl.uniform_1_f32(loc("u_brush").as_ref(), u.brush);
        gl.uniform_2_i32(loc("u_n").as_ref(), u.n[0], u.n[1]);
        gl.bind_vertex_array(r.vao);
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        gl.active_texture(glow::TEXTURE0);
    }
}

#[cfg(test)]
mod camera_tests {
    use super::*;

    /// Close up, the moves off the picture are left out of the toolpath's mesh; every move that reaches into it stays.
    #[test]
    fn only_moves_off_the_picture_are_left_out() {
        let o = toolpath_mesh_tests::big_replay(3_000);
        let rect = Rect::from_min_size(Pos2::new(40.0, 30.0), Vec2::new(900.0, 700.0));
        let (mut kept, mut left) = (0, 0);
        for ortho in [false, true] {
            let st = State {
                dist: 40.0,
                ortho,
                ..Default::default()
            };
            let cam = Cam::new(&st, rect);
            for m in &o.moves {
                let (Some(a), Some(b)) = (cam.p(p3(m.from)), cam.p(p3(m.to))) else {
                    assert!(cam.segment(m, WIDEST).is_none());
                    continue;
                };
                let inside = (0..=20).any(|k| rect.contains(a.lerp(b, k as f32 / 20.0)));
                match cam.segment(m, WIDEST) {
                    Some(s) => {
                        assert_eq!(s, (a, b));
                        kept += usize::from(inside);
                    }
                    None => {
                        assert!(!inside, "{a:?} to {b:?} is on the picture");
                        left += 1;
                    }
                }
            }
        }
        assert!(
            kept > 50 && left > 50,
            "both happen: {kept} kept, {left} left out"
        );
    }

    #[test]
    fn zoom_keeps_the_projected_point_under_the_cursor() {
        let rect = Rect::from_min_size(Pos2::new(700.0, 40.0), Vec2::new(520.0, 680.0));
        let point = [40.0, 25.0, -6.0];
        let stock = crate::audit::project_for_tests().doc.data().stock.clone();
        for ortho in [false, true] {
            let mut st = State {
                ortho,
                ..Default::default()
            };
            let cursor = Cam::new(&st, rect).p(point).unwrap();
            assert!(rect.contains(cursor) && cursor.distance(rect.center()) > 10.0);
            for distance in [210.0, 400.0] {
                zoom_at(&mut st, rect, cursor, distance, &stock);
                assert!((st.dist - distance).abs() < 1e-3);
                let projected = Cam::new(&st, rect).p(point).unwrap();
                assert!(
                    projected.distance(cursor) < 0.01,
                    "ortho={ortho}: {projected:?} vs {cursor:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod split_layout_tests {
    use super::*;
    #[test]
    fn both_split_orientations_render_and_keep_their_preference() {
        for vertical in [false, true] {
            let mut a = App::new(None);
            a.ui.step = crate::app::Step::Operations;
            a.ui.ops_split = true;
            a.ui.prefs.split_vertical = vertical;
            let ctx = egui::Context::default();
            for n in 0..4 {
                let _ = crate::headless::run_ui(
                    &ctx,
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600.0, 1000.0),
                        )),
                        time: Some(n as f64 * 0.1),
                        ..Default::default()
                    },
                    |ui| a.ui_frame(ui),
                );
            }
            let r = a.canvas.split_rect.expect("3D has a separate panel");
            if vertical {
                assert!(r.width() > r.height(), "{r:?}");
            } else {
                assert!(r.height() > r.width(), "{r:?}");
            }
            assert_eq!(a.ui.prefs.split_vertical, vertical);
        }
    }
}

#[cfg(test)]
mod solo_tests {
    use super::*;
    #[test]
    fn solo_changes_only_the_views_and_restores_previous_visibility() {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.regenerate();
        let id = app.doc.data().ops[0].id;
        app.doc.set_hidden_ops(vec![id]);
        app.ui.step = crate::app::Step::Operations;
        app.ui.ops_split = true;
        let ctx = egui::Context::default();
        let frame = |app: &mut App| {
            let _ = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                    ..Default::default()
                },
                |ui| app.ui_frame(ui),
            );
        };
        for _ in 0..4 {
            frame(&mut app);
        }
        let before = app.doc.data().clone();
        let program = app.tp.state.output.as_ref().unwrap().lines.clone();
        app.canvas.solo_op = Some(id);
        for _ in 0..4 {
            frame(&mut app);
        }
        assert_eq!(app.ui.v3.hid, vec![false, true]);
        assert_eq!(
            *app.doc.data(),
            before,
            "Solo is temporary view state, not project/operation membership"
        );
        assert_eq!(app.tp.state.output.as_ref().unwrap().lines, program);
        app.canvas.solo_op = None;
        for _ in 0..4 {
            frame(&mut app);
        }
        assert_eq!(app.ui.v3.hid, vec![true, false]);
    }
}

#[cfg(test)]
mod scrub_tests {
    use super::*;
    /// Moving the play position back along the timeline keeps the simulation (no rebuild) and starts from a kept copy of the surface,
    /// not from the uncut stock.
    #[test]
    fn scrubbing_back_neither_rebuilds_nor_starts_from_the_uncut_stock() {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.regenerate();
        app.ui.step = crate::app::Step::Export;
        let ctx = egui::Context::default();
        let mut t = 0.0;
        let mut frame = |app: &mut App| {
            t += 0.1;
            let _ = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| app.ui_frame(ui),
            );
        };
        // The simulation advances in slices of wall-clock time per frame (`advance_for`), so a loaded machine needs more frames
        // to catch up: draw until it has (the bound only turns a hang into a failure), never a fixed number of frames.
        for _ in 0..2000 {
            frame(&mut app);
            if app.ui.v3.sim.is_some()
                && !app.ui.v3.catching_up
                && app.ui.v3.ver == app.tp.state.out_ver
            {
                break;
            }
        }
        let n = app.ui.v3.rp.moves.len();
        assert!(
            n > 20 && app.ui.v3.sim.as_ref().unwrap().done == n,
            "built to the end"
        );
        let gen = app.ui.v3.gen;
        for frac in [0.6, 0.3, 0.55, 0.35] {
            let before = app.ui.v3.sim.as_ref().unwrap().replayed;
            app.ui.v3.t = app.ui.v3.total * frac;
            for _ in 0..2000 {
                frame(&mut app);
                if !app.ui.v3.catching_up {
                    break;
                }
            }
            let idx = app.ui.v3.cum.partition_point(|&c| c <= app.ui.v3.t + 1e-12);
            let sim = app.ui.v3.sim.as_ref().unwrap();
            assert_eq!(app.ui.v3.gen, gen, "the simulation is not made again");
            assert_eq!(sim.done, idx, "at {frac}");
            // from the uncut stock it would cut all `idx` moves again; from the nearest kept copy only the few after it
            let work = (sim.replayed - before) as usize;
            assert!(
                work <= n / 4 && work < idx,
                "at {frac}: {work} moves cut again to reach step {idx} of {n}"
            );
        }
    }

    /// The GPU gets only the grid points that changed, and what it is handed adds up to the simulated surface, also when a paint is
    /// missed (the next upload carries both) and after going back along the timeline.
    #[test]
    fn the_height_texture_gets_only_what_changed_and_stays_equal_to_the_simulation() {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.regenerate();
        app.ui.step = crate::app::Step::Export;
        let ctx = egui::Context::default();
        let mut t = 0.0;
        let mut frame = |app: &mut App| {
            t += 0.1;
            let _ = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| app.ui_frame(ui),
            );
        };
        for _ in 0..2000 {
            frame(&mut app);
            if app.ui.v3.sim.is_some()
                && !app.ui.v3.catching_up
                && app.ui.v3.ver == app.tp.state.out_ver
            {
                break;
            }
        }
        frame(&mut app);
        // what the paint callback does with an upload, on a copy of the texture
        let (nx, ny) = {
            let sim = app.ui.v3.sim.as_ref().unwrap();
            (sim.nx, sim.ny)
        };
        let mut tex = vec![f32::NAN; nx * ny];
        let mut partial = 0;
        let paint = |app: &App, tex: &mut Vec<f32>, partial: &mut usize| {
            let Some(up) = app.ui.v3.pending.lock().unwrap().take() else {
                return;
            };
            assert_eq!(up.n, (nx, ny));
            let [x0, y0, x1, y1] = up.rect;
            if (x1 + 1 - x0) * (y1 + 1 - y0) < nx * ny {
                *partial += 1;
            }
            for (k, iy) in (y0..=y1).enumerate() {
                let w = x1 + 1 - x0;
                tex[iy * nx + x0..=iy * nx + x1].copy_from_slice(&up.z[k * w..(k + 1) * w]);
            }
        };
        paint(&app, &mut tex, &mut partial);
        assert_eq!(partial, 0, "a new simulation is sent whole");
        assert_eq!(tex, app.ui.v3.sim.as_ref().unwrap().z);
        for (i, frac) in [0.3, 0.33, 0.36, 0.6, 0.2, 0.22].into_iter().enumerate() {
            app.ui.v3.t = app.ui.v3.total * frac;
            for f in 0..2000 {
                frame(&mut app);
                // some paints are missed: the upload waiting then grows to take in the new changes
                if (f + i) % 3 != 0 {
                    paint(&app, &mut tex, &mut partial);
                }
                if !app.ui.v3.catching_up {
                    break;
                }
            }
            frame(&mut app);
            paint(&app, &mut tex, &mut partial);
            assert_eq!(tex, app.ui.v3.sim.as_ref().unwrap().z, "at {frac}");
        }
        assert!(partial > 0, "moving forward sends only part of the grid");
    }

    #[test]
    fn a_paused_preview_stays_put() {
        let mut app = App::new(None);
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        app.regenerate();
        app.ui.step = crate::app::Step::Export;
        let ctx = egui::Context::default();
        let mut t = 0.0;
        let mut frame = |app: &mut App| {
            t += 0.1;
            let _ = crate::headless::run_ui(
                &ctx,
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                    time: Some(t),
                    ..Default::default()
                },
                |ui| app.ui_frame(ui),
            );
        };
        fn caught_up(app: &mut App, frame: &mut impl FnMut(&mut App)) {
            for _ in 0..2000 {
                frame(app);
                if app.ui.v3.sim.is_some()
                    && !app.ui.v3.catching_up
                    && app.ui.v3.ver == app.tp.state.out_ver
                {
                    return;
                }
            }
            panic!("the simulation never caught up");
        }
        caught_up(&mut app, &mut frame);
        // paused halfway along a cutting move in the second half of the program, away from the start and any kept copy
        let st = &app.ui.v3;
        let n = st.rp.moves.len();
        let k = (n * 2 / 3..n)
            .find(|&i| st.rp.moves[i].cut && st.rp.moves[i].dt > 1e-6)
            .expect("a cutting move");
        app.ui.v3.t = app.ui.v3.cum[k - 1] + app.ui.v3.rp.moves[k].dt / 2.0;
        app.ui.v3.playing = false;
        caught_up(&mut app, &mut frame);
        let sim = app.ui.v3.sim.as_ref().unwrap();
        let (done, rev, replayed) = (sim.done, sim.rev, sim.replayed);
        assert_eq!(done, k);
        // every later frame shows the same place: no catching up (its overlay), no moves cut again, no new surface to upload
        for i in 0..20 {
            frame(&mut app);
            let sim = app.ui.v3.sim.as_ref().unwrap();
            assert!(!app.ui.v3.catching_up, "frame {i} went back to catching up");
            assert_eq!(
                (sim.done, sim.rev, sim.replayed),
                (done, rev, replayed),
                "frame {i}"
            );
        }
    }
}

#[cfg(test)]
mod toolpath_mesh_tests {
    use super::*;

    /// The label over the preview names the Z that the G-code has, wherever Z0 is.
    #[test]
    fn the_pass_label_counts_z_from_the_work_zero() {
        assert_eq!(program_z(-18.0, 0.0, false), "-18.000 mm");
        assert_eq!(program_z(-18.0, 18.0, false), "0.000 mm");
        assert_eq!(program_z(-18.0 - 1e-9, 18.0, false), "0.000 mm");
        assert_eq!(program_z(-2.0, 18.0, false), "16.000 mm");
        assert_eq!(program_z(-25.4, 0.0, true), "-1.0000 in");
    }

    fn cached(ctx: &egui::Context) -> Option<Arc<Cached3dToolpathMesh>> {
        ctx.data(|d| d.get_temp::<Arc<Cached3dToolpathMesh>>(toolpath_mesh_id()))
    }

    /// How many 3D toolpath meshes egui's memory holds, under any id.
    fn retained(ctx: &egui::Context) -> usize {
        ctx.data(|d| d.count::<Arc<Cached3dToolpathMesh>>())
    }

    fn bytes(m: &egui::Mesh) -> usize {
        m.vertices.len() * std::mem::size_of::<egui::epaint::Vertex>()
            + m.indices.len() * std::mem::size_of::<u32>()
    }

    /// An app in Preview with `project` generated, and a frame function at a screen size and DPI of the test's choosing.
    struct Rig {
        app: App,
        ctx: egui::Context,
        t: f64,
        size: Vec2,
    }

    impl Rig {
        fn new(project: &str) -> Rig {
            let mut app = App::new(None);
            app.doc
                .replace(patiocnc_core::load_project(project).unwrap(), String::new());
            app.regenerate();
            app.ui.step = crate::app::Step::Export;
            Rig {
                app,
                ctx: egui::Context::default(),
                t: 0.0,
                size: Vec2::new(1600.0, 1000.0),
            }
        }
        /// Two inlays, each plug cut from its own piece of stock: three parts (the main stock and two plug pieces).
        fn with_pieces() -> Rig {
            use patiocnc_core::shapes;
            let mut app = App::new(None);
            app.edit(None, |d| {
                d.loops
                    .push(shapes::new_rect([10.0, 10.0], [60.0, 40.0], 0.0, None));
                d.loops.push(shapes::new_circle([120.0, 60.0], 20.0, None));
            });
            for k in 0..2 {
                let shape = app.doc.data().loops[k].id;
                app.edit(None, |d| {
                    shapes::add_inlay(d, &[shape].into_iter().collect());
                });
                let (pocket, plug) = {
                    let o = &app.doc.data().ops;
                    (o[o.len() - 2].id, o[o.len() - 1].id)
                };
                let pc = patiocnc_core::pieces::default_piece(&app.doc.data().stock);
                app.edit(None, |d| {
                    shapes::put_plug_on_piece(d, pocket, plug, Some(pc))
                });
            }
            app.after_doc_edit();
            crate::fuzz::settle(&mut app).expect("the toolpath settles");
            app.ui.step = crate::app::Step::Export;
            Rig {
                app,
                ctx: egui::Context::default(),
                t: 0.0,
                size: Vec2::new(1600.0, 1000.0),
            }
        }
        fn frame(&mut self) {
            self.t += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.t),
                ..Default::default()
            };
            let app = &mut self.app;
            let _ = crate::headless::run_ui(&self.ctx, input, |ui| app.ui_frame(ui));
        }
        fn settle(&mut self) {
            for _ in 0..60 {
                self.frame();
                let st = &self.app.ui.v3;
                if st.sim.is_some()
                    && !st.catching_up
                    && st.ver == self.app.tp.state.out_ver
                    && st.built_part == st.part
                {
                    break;
                }
            }
            self.frame();
        }
        /// One frame; whether it built a new mesh (a different `Arc` than before it).
        fn rebuilt(&mut self) -> bool {
            let before = cached(&self.ctx).expect("a mesh before");
            self.frame();
            let after = cached(&self.ctx).expect("a mesh after");
            !Arc::ptr_eq(&before, &after)
        }
    }

    /// What the view shows can come after a window was opened, the switch between the pieces with a new program and the cube with the
    /// stage: it stays under it.
    #[test]
    fn the_switch_of_the_pieces_and_the_cube_are_never_over_a_window() {
        let mut r = Rig::with_pieces();
        let pieces = std::mem::take(&mut r.app.tp.state.pieces);
        r.app.ui.step = crate::app::Step::Design;
        r.app.ui.win.export = true;
        r.settle();
        r.app.tp.state.pieces = pieces;
        r.app.ui.step = crate::app::Step::Export;
        r.settle();
        assert!(r.app.ui.win.export);
        let layers: Vec<_> = r.ctx.memory(|m| m.layer_ids().collect());
        let window = layers.iter().position(|l| l.order == egui::Order::Middle);
        for part in ["v3_part", "viewcube"] {
            let id = egui::Id::unique(part);
            assert!(r.ctx.memory(|m| m.area_rect(id)).is_some(), "{part}");
            let at = layers.iter().position(|l| l.id == id).unwrap();
            assert!(window.is_some_and(|window| at < window), "{layers:?}");
        }
    }

    #[test]
    fn toolpath_3d_mesh_cache_reuses_on_idle_and_invalidates_on_view_change() {
        let mut r = Rig::new(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ));
        r.settle();
        let first = cached(&r.ctx).expect("3D toolpath mesh cached");
        assert!(!first.below.is_empty());
        assert!(!r.rebuilt(), "an idle frame reuses the cached mesh");
        // the camera
        r.app.ui.v3.yaw += 0.25;
        assert!(r.rebuilt(), "orbit");
        r.app.ui.v3.target[0] += 3.0;
        assert!(r.rebuilt(), "pan");
        r.app.ui.v3.dist *= 0.8;
        assert!(r.rebuilt(), "zoom");
        r.app.ui.v3.ortho = !r.app.ui.v3.ortho;
        assert!(r.rebuilt(), "orthographic");
        // the viewport and the DPI
        r.size = Vec2::new(1400.0, 900.0);
        assert!(r.rebuilt(), "resize");
        r.ctx.set_pixels_per_point(1.5);
        assert!(r.rebuilt(), "DPI");
        // the panels settle into the new scale over a few frames, then the mesh stays
        for _ in 0..5 {
            r.frame();
        }
        assert!(!r.rebuilt(), "steady at the new DPI");
        assert_eq!(cached(&r.ctx).unwrap().key.style.ppp, 1.5);
        // the theme
        r.app.ui.theme.dark = !r.app.ui.theme.dark;
        assert!(r.rebuilt(), "theme");
        // the play position: `done` moves
        let total = r.app.ui.v3.total;
        r.app.ui.v3.t = total * 0.5;
        r.frame();
        r.frame();
        let half = cached(&r.ctx).unwrap();
        assert!(
            half.key.done < r.app.ui.v3.rp.moves.len() && half.above.is_empty(),
            "no pen: one mesh, nothing to split"
        );
        // hiding an operation (a new simulation, a new `gen`, and the skip list)
        let id = r.app.doc.data().ops[0].id;
        r.app.canvas.solo_op = Some(id);
        r.settle();
        let solo = cached(&r.ctx).unwrap();
        assert!(solo.key.v3_gen > half.key.v3_gen && solo.key.style.skip == vec![false, true]);
        r.app.canvas.solo_op = None;
        r.settle();
        // the overlays
        r.app.canvas.overlays.rapids = !r.app.canvas.overlays.rapids;
        assert!(r.rebuilt(), "rapids toggled");
        r.app.canvas.overlays.rapids = false;
        r.frame();
        r.app.canvas.overlays.toolpath = false;
        r.frame();
        let hidden = cached(&r.ctx).unwrap();
        assert!(
            hidden.below.is_empty() && hidden.above.is_empty(),
            "hiding toolpath and rapids leaves nothing to draw"
        );
        assert_eq!(retained(&r.ctx), 1, "one mesh in egui's memory all along");
    }

    /// A job with plugs on separate stock: every part viewed leaves no mesh behind but the one on screen.
    #[test]
    fn toolpath_3d_mesh_cache_keeps_one_entry_across_parts() {
        let mut r = Rig::with_pieces();
        r.settle();
        let parts = r.app.tp.state.pieces.len() + 1;
        assert!(parts >= 3, "the fixture cuts plugs from separate stock");
        for part in (1..parts).chain([0]) {
            r.app.ui.v3.part = part;
            r.settle();
            let c = cached(&r.ctx).expect("a mesh for the part on screen");
            assert_eq!(c.key.part, part);
            assert_eq!(
                retained(&r.ctx),
                1,
                "only the mesh of the part on screen is kept (at part {part})"
            );
            // the per-part slot of the first version of the cache is never filled
            assert!(r
                .ctx
                .data(
                    |d| d.get_temp::<Arc<Cached3dToolpathMesh>>(egui::Id::unique((
                        "v3_toolpath_mesh",
                        part
                    )))
                )
                .is_none());
        }
    }

    /// The plug piece on screen is deleted: the camera goes to the part that takes its place, as it does when that is picked.
    #[test]
    fn the_camera_leaves_a_piece_that_is_gone() {
        let mut r = Rig::with_pieces();
        r.app.edit(None, |d| {
            for piece in d.ops.iter_mut().filter_map(|o| o.p.piece.as_mut()) {
                (piece.w, piece.h) = (90.0, 80.0);
            }
        });
        r.app.after_doc_edit();
        crate::fuzz::settle(&mut r.app).expect("the toolpath settles");
        r.settle();
        let main = r.app.ui.v3.target;
        r.app.ui.v3.part = 1;
        r.settle();
        assert_ne!(r.app.ui.v3.target, main, "the piece has another size");
        let plug = r.app.tp.state.pieces[0].job.op_id;
        r.app.edit(None, |d| {
            patiocnc_core::shapes::remove_operation(d, plug);
        });
        r.app.after_doc_edit();
        crate::fuzz::settle(&mut r.app).expect("the toolpath settles");
        r.settle();
        let v3 = &r.app.ui.v3;
        assert_eq!((v3.part, v3.built_part, v3.target), (0, 0, main));
    }

    /// Opening another project frees the old mesh as soon as the 3D view is closed, and a new `gen` keeps an open view from using it.
    #[test]
    fn toolpath_3d_mesh_is_dropped_when_the_project_is_replaced() {
        let mut r = Rig::new(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ));
        r.settle();
        let old = cached(&r.ctx).unwrap();
        // with the 3D view closed
        r.app.ui.step = crate::app::Step::Design;
        r.frame();
        assert!(
            cached(&r.ctx).is_some(),
            "the 3D view closed with the same output keeps its mesh for when it opens again"
        );
        r.app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        r.app.tp.clear_on_load();
        r.frame();
        assert_eq!(
            retained(&r.ctx),
            0,
            "the old project's mesh is freed while the 3D view is closed"
        );
        r.app.regenerate();
        r.app.ui.step = crate::app::Step::Export;
        r.settle();
        let new = cached(&r.ctx).unwrap();
        assert!(
            new.key.v3_gen > old.key.v3_gen,
            "the new program has a new gen"
        );
        // with the 3D view open: the rebuild in `sync` frees the old mesh before the new one is made
        r.app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        r.app.tp.clear_on_load();
        r.app.regenerate();
        r.settle();
        let again = cached(&r.ctx).unwrap();
        assert!(again.key.v3_gen > new.key.v3_gen && !Arc::ptr_eq(&again, &new));
        assert_eq!(retained(&r.ctx), 1);
    }

    fn base_style() -> ToolpathStyle {
        ToolpathStyle {
            ppp: 1.0,
            dark: false,
            show_toolpath: true,
            show_rapids: true,
            hot_ops: vec![false, false],
            skip: vec![false, false],
            pen_dia: vec![Some((1.0, Color32::from_rgb(24, 28, 48))), None],
            tess: Default::default(),
            font_tex_size: [1, 1],
            discs: vec![],
        }
    }

    /// A named change to one input of the key.
    type Tweak<T> = (&'static str, fn(&mut T));

    #[test]
    fn toolpath_3d_mesh_key_changes_with_every_visual_input() {
        let st = State::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let key = |st: &State, done: usize, rect: Rect, style: ToolpathStyle| {
            Toolpath3dMeshKey::new(st, done, rect, style)
        };
        let base = key(&st, 5, rect, base_style());
        assert!(
            base == key(&st, 5, rect, base_style()),
            "the same inputs make the same key"
        );
        let states: [Tweak<State>; 10] = [
            ("gen", |s| s.gen += 1),
            ("part", |s| s.part += 1),
            ("yaw", |s| s.yaw += 0.01),
            ("pitch", |s| s.pitch += 0.01),
            ("dist", |s| s.dist += 1.0),
            ("target x", |s| s.target[0] += 1.0),
            ("target y", |s| s.target[1] += 1.0),
            ("target z", |s| s.target[2] += 1.0),
            ("ortho", |s| s.ortho = !s.ortho),
            ("back", |s| s.back += 1.0),
        ];
        for (what, f) in states {
            let mut s = State::default();
            f(&mut s);
            assert!(base != key(&s, 5, rect, base_style()), "{what}");
        }
        assert!(base != key(&st, 6, rect, base_style()), "done");
        assert!(
            base != key(&st, 5, rect.translate(Vec2::new(10.0, 0.0)), base_style()),
            "viewport moved"
        );
        assert!(
            base != key(
                &st,
                5,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0)),
                base_style()
            ),
            "viewport resized"
        );
        let styles: [Tweak<ToolpathStyle>; 13] = [
            ("ppp", |s| s.ppp = 2.0),
            ("dark", |s| s.dark = true),
            ("toolpath overlay", |s| s.show_toolpath = false),
            ("rapids overlay", |s| s.show_rapids = false),
            ("hover", |s| s.hot_ops[1] = true),
            ("skip", |s| s.skip[0] = true),
            ("pen width", |s| {
                s.pen_dia[0] = Some((2.0, Color32::from_rgb(24, 28, 48)))
            }),
            ("pen colour", |s| s.pen_dia[0] = Some((1.0, Color32::RED))),
            ("pen op", |s| s.pen_dia[1] = Some((1.0, Color32::RED))),
            ("feathering", |s| s.tess.feathering = false),
            ("feathering size", |s| {
                s.tess.feathering_size_in_pixels = 2.0
            }),
            ("discs", |s| s.discs.push((1.0, 2.0, Rect::ZERO))),
            ("atlas size", |s| s.font_tex_size = [2, 2]),
        ];
        for (what, f) in styles {
            let mut s = base_style();
            f(&mut s);
            assert!(base != key(&st, 5, rect, s), "{what}");
        }
    }

    fn mv(from: [f64; 3], to: [f64; 3], cut: bool, op: usize) -> Move {
        Move {
            from,
            to,
            cut,
            dt: 0.01,
            feed: 1000.0,
            stop: false,
            pass: 1,
            op,
            role: patiocnc_core::role::ToolRole::Main,
            lap: false,
        }
    }

    /// A pen drawing (op 0) and a milled pocket (op 1), with the rapids between: pen down, strokes, pen up.
    fn pen_replay() -> Replay {
        let mut m = vec![
            mv([0.0, 0.0, 5.0], [10.0, 10.0, 5.0], false, 0),
            mv([10.0, 10.0, 5.0], [10.0, 10.0, 0.0], true, 0),
        ];
        let mut p = [10.0, 10.0, 0.0];
        for k in 1..=12 {
            let q = [
                10.0 + 4.0 * (k as f64 * 0.7).cos() * k as f64,
                10.0 + 3.0 * k as f64,
                0.0,
            ];
            m.push(mv(p, q, true, 0));
            p = q;
        }
        m.push(mv(p, [p[0], p[1], 5.0], true, 0));
        m.push(mv([p[0], p[1], 5.0], [-20.0, -20.0, 5.0], false, 1));
        let mut p = [-20.0, -20.0, -1.0];
        m.push(mv([-20.0, -20.0, 5.0], p, true, 1));
        for k in 1..=10 {
            let q = [-20.0 + (k % 3) as f64 * 6.0, -20.0 + k as f64 * 2.0, -1.0];
            m.push(mv(p, q, true, 1));
            p = q;
        }
        Replay {
            moves: m,
            ..Default::default()
        }
    }

    /// The pre-cache drawing (`git show 4230f55:gui/src/view3d.rs`, the toolpath section of `preview`), shape for shape.
    fn reference_shapes(
        o: &Replay,
        done: usize,
        cam: &Cam,
        style: &ToolpathStyle,
        st: &State,
    ) -> Vec<Shape> {
        let mut out = vec![];
        let mut run: Vec<Pos2> = Vec::new();
        let mut run_key: Option<(usize, bool)> = None;
        let flush = |out: &mut Vec<Shape>, run: &mut Vec<Pos2>, key: Option<(usize, bool)>| {
            if run.len() >= 2 {
                if let Some((op, executed)) = key {
                    let c = crate::theme::op_color(op, style.dark);
                    let hot = style.hot_ops.get(op).copied().unwrap_or(false);
                    let (c, wd) = if hot {
                        (c, 2.8_f32)
                    } else if executed {
                        (c, 1.6_f32)
                    } else {
                        (c.gamma_multiply(0.35), 1.0_f32)
                    };
                    // drawn from fewer points since, by a rule with a test of its own
                    let run = run_line::tests::run_of(run);
                    out.push(Shape::line(run, Stroke::new(wd, c)));
                }
            }
            run.clear();
        };
        let progress = if (done > 0 || st.t > 0.0) && done < o.moves.len() {
            let m = &o.moves[done];
            let start = if done > 0 {
                st.cum.get(done - 1).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            if m.dt > 1e-12 {
                ((st.t - start) / m.dt).clamp(0.0, 1.0)
            } else {
                1.0
            }
        } else {
            1.0
        };
        for (i, m) in o.moves.iter().enumerate() {
            if style.skip.get(m.op).copied().unwrap_or(false) {
                flush(&mut out, &mut run, run_key);
                run_key = None;
                continue;
            }
            let executed = i < done;
            if let Some((dia, ink_col)) = style.pen_dia.get(m.op).copied().flatten() {
                let sideways = (m.to[0] - m.from[0]).abs() + (m.to[1] - m.from[1]).abs() > 1e-9;
                if m.cut && sideways && (executed || i == done && (done > 0 || st.t > 0.0)) {
                    let f = if executed { 1.0 } else { progress };
                    let end = [0, 1, 2].map(|k| (m.from[k] + (m.to[k] - m.from[k]) * f) as f32);
                    let beg = [m.from[0] as f32, m.from[1] as f32, m.from[2] as f32];
                    if let (Some(a), Some(b)) = (cam.p(beg), cam.p(end)) {
                        let w = ink_w(cam, beg, dia);
                        out.push(Shape::line_segment([a, b], Stroke::new(w, ink_col)));
                        out.push(Shape::circle_filled(b, w / 2.0, ink_col));
                    }
                }
                if m.cut && executed {
                    flush(&mut out, &mut run, run_key);
                    run_key = None;
                    continue;
                }
            }
            if !m.cut {
                flush(&mut out, &mut run, run_key);
                run_key = None;
                if style.show_rapids {
                    if let (Some(a), Some(b)) = (cam.p(p3(m.from)), cam.p(p3(m.to))) {
                        out.push(Shape::line_segment(
                            [a, b],
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(
                                    160,
                                    160,
                                    160,
                                    if executed { 150 } else { 50 },
                                ),
                            ),
                        ));
                    }
                }
                continue;
            }
            if !style.show_toolpath {
                flush(&mut out, &mut run, run_key);
                run_key = None;
                continue;
            }
            let key = (m.op, executed);
            if run_key != Some(key) {
                flush(&mut out, &mut run, run_key);
                run_key = Some(key);
            }
            let (Some(a), Some(b)) = (cam.p(p3(m.from)), cam.p(p3(m.to))) else {
                flush(&mut out, &mut run, run_key);
                continue;
            };
            if run.is_empty() {
                run.push(a);
            }
            run.push(b);
        }
        flush(&mut out, &mut run, run_key);
        out
    }

    /// A style with egui's real disc atlas, as `preview` gets it.
    pub(super) fn ctx_style(ctx: &egui::Context, n_moves: usize) -> ToolpathStyle {
        let _ = crate::headless::run_pass(ctx, Default::default(), |_| {});
        let (font_tex_size, discs) = ctx.fonts(|f| (f.font_image_resolution(), Vec::new()));
        ToolpathStyle {
            tess: toolpath_tess_options(ctx.tessellation_options(|o| *o), n_moves),
            font_tex_size,
            discs,
            ..base_style()
        }
    }

    /// What the cached path puts on screen (lower half, the stroke in progress, upper half) against the pre-cache shapes, as one mesh.
    fn compare(
        o: &Replay,
        st: &State,
        cam: &Cam,
        style: &ToolpathStyle,
        ctx: &egui::Context,
    ) -> (egui::Mesh, egui::Mesh) {
        let done = st
            .cum
            .partition_point(|&c| c <= st.t + 1e-12)
            .min(o.moves.len());
        let (below, above) = build_3d_toolpath_mesh(o, done, cam, style, style.tessellator(ctx));
        let mut ours = below;
        let mut tess = style.tessellator(ctx);
        if let Some((a, b, w, ink)) = pen_in_progress(st, o, done, cam, style) {
            tess.tessellate_shape(Shape::line_segment([a, b], Stroke::new(w, ink)), &mut ours);
            tess.tessellate_shape(Shape::circle_filled(b, w / 2.0, ink), &mut ours);
        }
        ours.append(above);
        let mut theirs = egui::Mesh::default();
        let mut tess = style.tessellator(ctx);
        for s in reference_shapes(o, done, cam, style, st) {
            tess.tessellate_shape(s, &mut theirs);
        }
        (ours, theirs)
    }

    fn timed_state(o: &Replay, t_frac: f64) -> State {
        let mut st = State::default();
        let mut acc = 0.0;
        st.cum = o
            .moves
            .iter()
            .map(|m| {
                acc += m.dt;
                acc
            })
            .collect();
        st.total = acc;
        st.t = acc * t_frac;
        st
    }

    #[test]
    fn toolpath_3d_mesh_matches_the_per_frame_drawing_of_a_pen_replay() {
        let ctx = egui::Context::default();
        let o = pen_replay();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        let mut checked_stroke = false;
        // every play position: before the start, inside each move (a pen stroke half drawn), at the end
        let n = o.moves.len();
        let fracs: Vec<f64> = std::iter::once(0.0)
            .chain((0..n).map(|i| (i as f64 + 0.5) / n as f64))
            .chain([1.0])
            .collect();
        for variant in 0..4 {
            let mut style = ctx_style(&ctx, n);
            match variant {
                1 => style.hot_ops = vec![true, true],
                2 => style.skip = vec![false, true],
                3 => {
                    style.dark = true;
                    style.show_rapids = false;
                }
                _ => {}
            }
            for &f in &fracs {
                let st = timed_state(&o, f);
                let cam = Cam::new(&st, rect);
                let (ours, theirs) = compare(&o, &st, &cam, &style, &ctx);
                assert!(!theirs.is_empty());
                assert_eq!(ours.indices, theirs.indices, "variant {variant} at {f}");
                assert!(ours.vertices == theirs.vertices, "variant {variant} at {f}");
                let done = st.cum.partition_point(|&c| c <= st.t + 1e-12);
                checked_stroke |= pen_in_progress(&st, &o, done, &cam, &style).is_some();
            }
        }
        assert!(checked_stroke, "a pen stroke in progress was compared");
    }

    pub(super) fn big_replay(n: usize) -> Replay {
        let moves = (0..n)
            .map(|i| {
                let (a, b) = (i as f64 * 0.01, (i + 1) as f64 * 0.01);
                mv(
                    [a.cos() * 40.0, a.sin() * 30.0, -1.0],
                    [b.cos() * 40.0, b.sin() * 30.0, -1.0],
                    i % 50 != 0,
                    (i / 5000) % 2,
                )
            })
            .collect();
        Replay {
            moves,
            ..Default::default()
        }
    }

    #[test]
    fn toolpath_3d_mesh_feathers_up_to_20000_moves_only() {
        assert!(toolpath_tess_options(Default::default(), FEATHER_MAX_MOVES).feathering);
        assert!(!toolpath_tess_options(Default::default(), FEATHER_MAX_MOVES + 1).feathering);
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0));
        let mut verts = vec![];
        for n in [FEATHER_MAX_MOVES, FEATHER_MAX_MOVES + 1] {
            let o = big_replay(n);
            let mut style = ctx_style(&ctx, n);
            style.pen_dia = vec![None, None];
            let st = timed_state(&o, 0.4);
            let cam = Cam::new(&st, rect);
            let (ours, theirs) = compare(&o, &st, &cam, &style, &ctx);
            assert!(
                ours.vertices == theirs.vertices && ours.indices == theirs.indices,
                "{n} moves: the same mesh as the shapes tessellated with the same options"
            );
            verts.push(ours.vertices.len());
        }
        assert!(
            verts[0] > verts[1] * 3 / 2,
            "feathering about doubles the vertices: {verts:?}"
        );
    }

    /// Release only, `--ignored`: the busy 212k-move project of `perf.rs` and an inlay job with plug pieces. Prints the mesh size, what
    /// the per-frame copy costs, what egui's memory holds after viewing every part with one slot versus the first version's slot per
    /// part, and the process's memory.
    #[test]
    #[ignore]
    fn toolpath_3d_mesh_memory_and_clone_cost() {
        fn status(k: &str) -> String {
            std::fs::read_to_string("/proc/self/status")
                .unwrap_or_default()
                .lines()
                .find(|l| l.starts_with(k))
                .unwrap_or("")
                .split_whitespace()
                .nth(1)
                .unwrap_or("?")
                .to_string()
                + " kB"
        }
        // the busy project: mesh size and the per-frame copy
        // `perf::busy_project(12)`: a pocket of 12 circles with a 1 mm tool, 20 % stepover, 0.5 mm passes
        let mut a = App::new(None);
        a.edit(None, |d| {
            d.stock.w = 300.0;
            d.stock.h = 200.0;
            d.stock.t = 12.0;
            d.tools[0].dia = 1.0;
            d.tools[0].so = 20.0;
            d.tools[0].pd = 0.5;
            let mut p = patiocnc_core::shapes::default_op_params(&d.tools[0].id.clone());
            p.kind = patiocnc_core::opkind::OpKind::Pocket;
            p.depth = 6.0;
            d.ops.push(patiocnc_core::model::Operation {
                name: String::new(),
                id: patiocnc_core::ids::OperationId::from_wire(1).unwrap(),
                p,
            });
            d.loops.clear();
            for i in 0..12 {
                d.loops.push(patiocnc_core::shapes::new_circle(
                    [14.0 + (i % 18) as f64 * 16.0, 14.0 + (i / 18) as f64 * 16.0],
                    7.0,
                    patiocnc_core::ids::OperationId::from_wire(1),
                ));
            }
        });
        crate::fuzz::settle(&mut a).expect("the toolpath settles");
        let mut r = Rig {
            app: a,
            ctx: egui::Context::default(),
            t: 0.0,
            size: Vec2::new(1500.0, 900.0),
        };
        r.app.ui.step = crate::app::Step::Export;
        r.settle();
        let c = cached(&r.ctx).unwrap();
        let mesh_bytes = bytes(&c.below) + bytes(&c.above);
        let t0 = std::time::Instant::now();
        let reps = 50;
        for _ in 0..reps {
            std::hint::black_box(((*c.below).clone(), (*c.above).clone()));
        }
        let clone_ms = t0.elapsed().as_secs_f64() * 1000.0 / reps as f64;
        let rp_bytes = r.app.ui.v3.rp.moves.len() * std::mem::size_of::<Move>();
        eprintln!("busy project: {} moves, mesh {} vertices + {} indices = {:.1} MB (feathering {}), clone {clone_ms:.2} ms/frame; the replay's moves alone {:.1} MB",
            r.app.ui.v3.rp.moves.len(), c.below.vertices.len() + c.above.vertices.len(), c.below.indices.len() + c.above.indices.len(),
            mesh_bytes as f64 / 1e6, c.key.style.tess.feathering, rp_bytes as f64 / 1e6);
        // the same program feathered, for the threshold's sake
        let mut style = c.key.style.clone();
        style.tess.feathering = true;
        let cam = Cam::new(
            &r.app.ui.v3,
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1500.0, 900.0)),
        );
        let t0 = std::time::Instant::now();
        let (fb, fa) = build_3d_toolpath_mesh(
            &r.app.ui.v3.rp,
            c.key.done,
            &cam,
            &style,
            style.tessellator(&r.ctx),
        );
        let build_f = t0.elapsed().as_secs_f64() * 1000.0;
        let t0 = std::time::Instant::now();
        let _ = build_3d_toolpath_mesh(
            &r.app.ui.v3.rp,
            c.key.done,
            &cam,
            &c.key.style,
            c.key.style.tessellator(&r.ctx),
        );
        let build_nf = t0.elapsed().as_secs_f64() * 1000.0;
        let t0 = std::time::Instant::now();
        for _ in 0..reps {
            std::hint::black_box((fb.clone(), fa.clone()));
        }
        let clone_f = t0.elapsed().as_secs_f64() * 1000.0 / reps as f64;
        eprintln!("  feathered: {:.1} MB, build {build_f:.1} ms, clone {clone_f:.2} ms/frame; unfeathered build {build_nf:.1} ms",
            (bytes(&fb) + bytes(&fa)) as f64 / 1e6);
        drop(r);
        // the inlay job: every part in turn
        eprintln!(
            "before the inlay job: VmRSS {} VmHWM {}",
            status("VmRSS:"),
            status("VmHWM:")
        );
        let mut r = Rig::with_pieces();
        r.settle();
        let parts = r.app.tp.state.pieces.len() + 1;
        let mut per_part = vec![];
        for part in (0..parts).chain([0]) {
            r.app.ui.v3.part = part;
            r.settle();
            let c = cached(&r.ctx).unwrap();
            if per_part.len() < parts {
                per_part.push(bytes(&c.below) + bytes(&c.above));
            }
        }
        let one_slot = cached(&r.ctx).map_or(0, |c| bytes(&c.below) + bytes(&c.above));
        eprintln!("inlay job, {parts} parts, mesh bytes per part {per_part:?}: retained now {} entries = {one_slot} B; a slot per part would retain {} B",
            retained(&r.ctx), per_part.iter().sum::<usize>());
        eprintln!(
            "after the inlay job: VmRSS {} VmHWM {}",
            status("VmRSS:"),
            status("VmHWM:")
        );
    }
}

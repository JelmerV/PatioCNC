//! `PATIOCNC_SHOWCASE=script.json` with `PATIOCNC_SHOWCASE_OUT=folder`: the app plays a script of clicks, drags and typing on
//! itself and writes the pictures and video frames of the project page (`scripts/site-captures.py`, docs/screenshots.md).
//!
//! Three things keep the result the same on any machine and across changes to the layout:
//! * a step names the control by the text a person reads on it (or an icon button's tip), never by a position. A name that is
//!   gone, or that two controls share, stops the run with the names that are on screen;
//! * time is the script's own: each written frame is 1/30 s later than the one before, however long it took to draw. While a
//!   toolpath, its checks or the simulated stock are being worked out, time stands still and nothing is written;
//! * the frames are read back from the window's own framebuffer, so nothing of the desktop is in them.
//!
//! Read once, from `main.rs` only (never by `App::new` or a test). Without the variable every hook returns at once.
use crate::app::{App, Level, Step as Stage, View};
use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use patiocnc_core::persist;
use script::{Script, Step};
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

mod names;
mod script;

const FPS: f64 = 30.0;
/// Points per second the pointer travels, with a shortest and a longest trip in seconds.
const POINTER_SPEED: f32 = 1700.0;
const TRIP: (f32, f32) = (0.3, 0.65);
/// Frames a name may take to show up (a menu that opens, a panel that slides in) before the run fails.
const PATIENCE: u32 = 60;
/// Seconds the app may stay busy between two frames.
const BUSY_LIMIT: u64 = 180;
/// Frames the ring of a click stays visible.
const RING: u32 = 12;

type Frames = Arc<Mutex<std::fs::File>>;

/// Pictures asked for and not delivered yet. The window hands one over a frame or more later, so the script waits for it.
static ASKED: AtomicUsize = AtomicUsize::new(0);

struct Player {
    steps: VecDeque<Step>,
    /// The input of the frames to come, for the step being played: one entry per frame.
    queue: VecDeque<Vec<Event>>,
    out: PathBuf,
    /// Raw RGBA frames go here (a pipe to the encoder); without it only `shot` steps write pictures.
    frames: Option<Frames>,
    written: u64,
    time: f64,
    pointer: Pos2,
    /// Frames since the last press, for its ring.
    pressed: u32,
    modifiers: Modifiers,
    names: names::Names,
    missing: u32,
    busy_since: Option<Instant>,
    captions: Vec<(f64, String)>,
    failed: Option<String>,
    /// The script is played or has failed: the program ends once its last picture is written.
    done: bool,
}

/// Ends the run: the reason goes to standard error, where the script that started the app reads it.
fn fail(why: &str) -> ! {
    eprintln!("showcase: {why}");
    std::process::exit(3);
}

fn player() -> Option<&'static Mutex<Player>> {
    static PLAYER: OnceLock<Option<Mutex<Player>>> = OnceLock::new();
    PLAYER
        .get_or_init(|| {
            let script = std::env::var_os("PATIOCNC_SHOWCASE")?;
            let out = std::env::var_os("PATIOCNC_SHOWCASE_OUT").map_or_else(
                || fail("PATIOCNC_SHOWCASE_OUT names no folder"),
                PathBuf::from,
            );
            let steps = std::fs::read_to_string(&script)
                .map_err(|e| e.to_string())
                .and_then(|text| Script::parse(&text))
                .unwrap_or_else(|e| fail(&format!("{}: {e}", Path::new(&script).display())));
            // a named pipe that ffmpeg reads: there is nothing to replace atomically
            let pipe = out.join("frames");
            let frames = pipe.exists().then(|| {
                let open = std::fs::OpenOptions::new().write(true).open(&pipe);
                Arc::new(Mutex::new(open.unwrap_or_else(|e| fail(&format!("{e}")))))
            });
            Some(Mutex::new(Player {
                steps: steps.steps.into(),
                queue: VecDeque::new(),
                out,
                frames,
                written: 0,
                time: 0.0,
                pointer: Pos2::new(-20.0, -20.0),
                pressed: RING,
                modifiers: Modifiers::NONE,
                names: names::Names::default(),
                missing: 0,
                busy_since: None,
                captions: Vec::new(),
                failed: None,
                done: false,
            }))
        })
        .as_ref()
}

/// Hands `take` the frame being drawn.
fn picture(ctx: &egui::Context, take: impl FnOnce(&egui::ColorImage) + Send + 'static) {
    ASKED.fetch_add(1, Ordering::SeqCst);
    ctx.request_screenshot(move |image| {
        take(&image);
        ASKED.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Work that the next frame has to wait for. (A toolpath that is only due starts by itself, in script time.)
fn busy(app: &App) -> bool {
    let shows_3d =
        app.ui.step == Stage::Export || (app.ui.step == Stage::Operations && app.ui.ops_split);
    app.tp.jobs.gen_job.is_some()
        || app.tp.jobs.checks_job.is_some()
        || (shows_3d && (app.ui.v3.catching_up || app.ui.v3.loading))
}

/// Replaces the window's input by the script's, one frame at a time, and asks for the picture of the frame.
pub(crate) fn input(ctx: &egui::Context, app: &App, raw: &mut egui::RawInput) {
    let Some(player) = player() else { return };
    let mut p = player.lock().unwrap_or_else(|e| e.into_inner());
    ctx.enable_accesskit();
    ctx.request_repaint();
    raw.events.clear();
    raw.focused = true;
    raw.predicted_dt = 1.0 / FPS as f32;
    raw.time = Some(p.time);

    if ASKED.load(Ordering::SeqCst) > 0 {
        return;
    }
    if p.done {
        p.finish();
    }
    if busy(app) {
        let since = *p.busy_since.get_or_insert_with(Instant::now);
        if since.elapsed().as_secs() > BUSY_LIMIT {
            fail("the app was still working after three minutes");
        }
        return;
    }
    p.busy_since = None;

    p.time += 1.0 / FPS;
    raw.time = Some(p.time);
    while p.queue.is_empty() {
        let Some(step) = p.steps.pop_front() else {
            p.done = true;
            return;
        };
        let screen = raw.screen_rect.unwrap_or(Rect::ZERO);
        if !p.plan(ctx, app, step, screen) {
            return;
        }
    }
    let events = p.queue.pop_front().unwrap_or_default();
    p.pressed = p.pressed.saturating_add(1);
    for e in &events {
        match e {
            Event::PointerMoved(at) => p.pointer = *at,
            Event::PointerButton { pressed: true, .. } => p.pressed = 0,
            _ => {}
        }
    }
    raw.events = events;
    if let Some(frames) = p.frames.clone() {
        p.written += 1;
        picture(ctx, move |image| {
            let mut to = frames.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = to.write_all(image.as_raw()) {
                fail(&format!("the video frames could not be written: {e}"));
            }
        });
    }
}

/// Notes what is on screen, for the names of the next steps.
pub(crate) fn output(output: &egui::FullOutput) {
    if let Some(player) = player() {
        let mut p = player.lock().unwrap_or_else(|e| e.into_inner());
        p.names = names::Names::read(output);
    }
}

/// The pointer and the ring of a click, in a video only: neither is in the framebuffer by itself.
pub(crate) fn paint(ctx: &egui::Context) {
    let Some(player) = player() else { return };
    let p = player.lock().unwrap_or_else(|e| e.into_inner());
    if p.frames.is_none() {
        return;
    }
    let painter = ctx.debug_painter();
    let visuals = &ctx.global_style().visuals;
    if p.pressed < RING {
        let t = p.pressed as f32 / RING as f32;
        let ring = visuals.selection.bg_fill;
        painter.circle_stroke(
            p.pointer,
            6.0 + 16.0 * t,
            egui::Stroke::new(3.0, ring.gamma_multiply(1.0 - t)),
        );
    }
    let at = |x: f32, y: f32| p.pointer + Vec2::new(x, y);
    let (fill, edge) = (visuals.strong_text_color(), visuals.extreme_bg_color);
    // an arrow is not convex: its head and its tail are filled apart, the outline goes round both
    let tail = vec![at(4.2, 13.6), at(7.6, 21.4), at(10.6, 20.1), at(7.3, 12.4)];
    let head = vec![at(0.0, 0.0), at(0.0, 17.6), at(4.2, 13.6), at(12.6, 12.4)];
    let outline = [
        (0.0, 0.0),
        (0.0, 17.6),
        (4.2, 13.6),
        (7.6, 21.4),
        (10.6, 20.1),
        (7.3, 12.8),
        (12.6, 12.4),
    ]
    .map(|(x, y)| at(x, y));
    for part in [tail, head] {
        painter.add(egui::Shape::convex_polygon(part, fill, egui::Stroke::NONE));
    }
    painter.add(egui::Shape::closed_line(
        outline.to_vec(),
        egui::Stroke::new(1.4, edge),
    ));
}

impl Player {
    /// Puts the frames of `step` in the queue. False when it has to be tried again next frame (its name is not there yet).
    fn plan(&mut self, ctx: &egui::Context, app: &App, step: Step, screen: Rect) -> bool {
        let view = View {
            scale: app.canvas.scale,
            offset: app.canvas.offset,
            origin: app.canvas.view_origin,
        };
        match step {
            Step::Say(text) => self.captions.push((self.written as f64 / FPS, text)),
            Step::Hold(seconds) => self.idle((seconds * FPS).round() as usize),
            Step::Click(ref target) | Step::Hover(ref target) => {
                let rect = match self.names.find(target, screen) {
                    Ok(rect) => rect,
                    Err(why) => {
                        self.missing += 1;
                        if self.missing > PATIENCE {
                            self.stop(ctx, &why);
                            return false;
                        }
                        self.steps.push_front(step);
                        return false;
                    }
                };
                self.missing = 0;
                self.travel(rect.center());
                if matches!(step, Step::Click(_)) {
                    self.click(rect.center());
                }
            }
            Step::ClickMm(p) => {
                self.travel(view.w2s(p));
                self.click(view.w2s(p));
            }
            Step::DragMm(from, to) => self.drag(view.w2s(from), view.w2s(to)),
            Step::Drag(from, to) => {
                let at = |p: [f32; 2]| screen.min + screen.size() * Vec2::from(p);
                self.drag(at(from), at(to));
            }
            Step::Type(text) => {
                for c in text.chars() {
                    self.queue.push_back(vec![Event::Text(c.to_string())]);
                    self.idle(2);
                }
                self.idle(6);
            }
            Step::Key(ref keys) => {
                let Some((modifiers, key)) = script::key(keys) else {
                    fail(&format!("there is no key {keys}"));
                };
                let press = |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                self.queue
                    .push_back(vec![Event::ModifiersChanged(modifiers), press(true)]);
                self.queue
                    .push_back(vec![press(false), Event::ModifiersChanged(Modifiers::NONE)]);
                self.idle(6);
            }
            Step::Modifiers(names) => {
                self.modifiers = script::modifiers(&names).unwrap_or_default();
                self.queue
                    .push_back(vec![Event::ModifiersChanged(self.modifiers)]);
            }
            Step::UntilStopped => {
                if app.ui.v3.playing {
                    self.steps.push_front(step);
                    self.idle(1);
                }
            }
            Step::Shot(name) => {
                // a project that did not open still makes a picture, of the wrong thing
                let message = app.ui.error.as_ref();
                if let Some(m) = message.filter(|_| app.ui.banner_level_now() != Level::Info) {
                    self.stop(ctx, &format!("the app shows a warning or an error: {m}"));
                    return false;
                }
                self.snap(ctx, &name);
                self.idle(1);
            }
        }
        true
    }

    fn idle(&mut self, frames: usize) {
        self.queue.extend(std::iter::repeat_n(Vec::new(), frames));
    }

    /// Moves the pointer to `to`, starting and stopping gently.
    fn travel(&mut self, to: Pos2) {
        let from = self.pointer;
        let seconds = (from.distance(to) / POINTER_SPEED).clamp(TRIP.0, TRIP.1);
        self.glide(from, to, seconds);
        self.idle(4);
    }

    fn glide(&mut self, from: Pos2, to: Pos2, seconds: f32) {
        // a picture without a video needs no trip, only the pointer in its place
        let n = if self.frames.is_some() {
            (seconds * FPS as f32).ceil() as usize
        } else {
            2
        };
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let eased = t * t * (3.0 - 2.0 * t);
            self.queue
                .push_back(vec![Event::PointerMoved(from.lerp(to, eased))]);
        }
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.queue.push_back(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }]);
    }

    fn click(&mut self, pos: Pos2) {
        self.button(pos, true);
        self.idle(1);
        self.button(pos, false);
        self.idle(8);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.travel(from);
        self.button(from, true);
        self.glide(from, to, (from.distance(to) / 500.0).clamp(0.8, 2.2));
        self.idle(3);
        self.button(to, false);
        self.idle(8);
    }

    /// Ends the run as failed, with a picture of the window as it is.
    fn stop(&mut self, ctx: &egui::Context, why: &str) {
        self.snap(ctx, "failed");
        self.failed = Some(why.to_string());
        self.steps.clear();
        self.done = true;
    }

    /// Writes the coming frame as `<name>.png`.
    fn snap(&self, ctx: &egui::Context, name: &str) {
        let file = self.out.join(format!("{name}.png"));
        picture(ctx, move |image| {
            if let Err(e) = save(&file, image) {
                fail(&format!("{}: {e}", file.display()));
            }
        });
    }

    fn finish(&self) -> ! {
        if let Some(why) = &self.failed {
            fail(why);
        }
        if !self.captions.is_empty() {
            let file = self.out.join("captions.vtt");
            let text = vtt(&self.captions, self.written as f64 / FPS);
            if let Err(e) = persist::write_atomic(&file, text.as_bytes()) {
                fail(&format!("{}: {e}", file.display()));
            }
        }
        std::process::exit(0)
    }
}

fn save(file: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = image.resolution();
    let mut bytes = Vec::new();
    let mut png = png::Encoder::new(&mut bytes, w as u32, h as u32);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .and_then(|mut w| w.write_image_data(image.as_raw()))
        .map_err(|e| e.to_string())?;
    persist::write_atomic(file, &bytes).map_err(|e| e.to_string())
}

/// The captions as WebVTT: each lasts until the next one.
fn vtt(captions: &[(f64, String)], end: f64) -> String {
    let clock = |s: f64| {
        let ms = (s * 1000.0).round() as u64;
        let (m, s) = (ms / 60_000, ms / 1000 % 60);
        format!("{:02}:{m:02}:{s:02}.{:03}", m / 60, ms % 1000)
    };
    let mut out = String::from("WEBVTT\n");
    for (i, (from, text)) in captions.iter().enumerate() {
        let to = captions.get(i + 1).map_or(end, |c| c.0);
        let _ = write!(out, "\n{} --> {}\n{text}\n", clock(*from), clock(to));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_lasts_until_the_next_one() {
        let c = [(0.0, "One".to_string()), (61.5, "Two".to_string())];
        assert_eq!(
            vtt(&c, 70.0),
            "WEBVTT\n\n00:00:00.000 --> 00:01:01.500\nOne\n\n00:01:01.500 --> 00:01:10.000\nTwo\n"
        );
    }
}

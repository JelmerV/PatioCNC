//! The setup assistant: units, machine and starter tools in a few steps. It opens by itself the first time the app runs
//! (no settings file yet) and from Help → Setup assistant. The first time it replaces the default machine and the tools of the
//! current library; later it only adds a new machine and a new library, so nothing the user made is lost.
use crate::app::App;
use crate::csd::ShowFollowing;
use crate::widgets::Tip;
use eframe::egui::{self, Color32};
use patiocnc_core::i18n::{n_, tr, tr_f, tr_n};
use patiocnc_core::post::Dialect;
use patiocnc_core::setup::{self, MachineSetup, ToolChoice, PRESETS};

const STEPS: usize = 5;

pub struct Wizard {
    pub open: bool,
    pub step: usize,
    /// First run: replace the defaults instead of adding to them.
    pub first: bool,
    pub inches: bool,
    pub preset: usize,
    /// The maker picked in the list (empty = a machine that is not listed).
    pub maker: String,
    /// The catalogue entry picked (index into `setup::catalog()`).
    pub pick: Option<usize>,
    pub machine: MachineSetup,
    pub tools: ToolChoice,
    /// Words typed in the machine search box.
    pub query: String,
}

impl Default for Wizard {
    fn default() -> Self {
        Wizard {
            open: false,
            step: 0,
            first: false,
            inches: false,
            preset: 0,
            maker: String::new(),
            pick: None,
            machine: MachineSetup::from_preset(&PRESETS[0]),
            tools: ToolChoice::default(),
            query: String::new(),
        }
    }
}

impl Wizard {
    pub fn start(&mut self, first: bool) {
        *self = Wizard {
            open: true,
            first,
            ..Default::default()
        };
    }
    /// Fills the machine from a catalogue entry.
    pub fn pick_machine(&mut self, i: usize) {
        let Some(c) = setup::catalog().get(i) else {
            return;
        };
        self.pick = Some(i);
        self.maker = c.maker.clone();
        self.machine = c.setup();
        self.machine.inches = self.inches;
    }
    /// The machine takes inches, as chosen in the first step: a post of its own may write millimetres only, and the app shows the
    /// units of its machine.
    fn in_inches(&self) -> bool {
        self.inches && self.machine.takes_inches()
    }
    fn pick_other(&mut self) {
        self.pick = None;
        self.maker.clear();
        let i = self.preset;
        self.pick_preset(i);
        self.machine.notes.clear();
    }
    fn pick_preset(&mut self, i: usize) {
        self.preset = i;
        let name = self.machine.name.clone();
        let post = self.machine.post.clone();
        self.machine = MachineSetup::from_preset(&PRESETS[i]);
        self.machine.name = name;
        // a post of a catalogue machine's own goes with that machine
        if Dialect::from_ref(&post).is_some() {
            self.machine.post = post;
        }
        self.machine.inches = self.inches;
    }
}

impl App {
    /// Puts the choices to work.
    pub fn finish_setup(&mut self) {
        let w = std::mem::take(&mut self.ui.setup);
        self.apply_setup(w);
        crate::prefs::modify(|s| s.setup_done = Some(true));
    }

    fn apply_setup(&mut self, w: Wizard) {
        let was_dirty = self.doc.dirty();
        let mut ms = w.machine.clone();
        ms.inches = w.inches;
        let m = ms.into_machine();
        let id = m.id.clone();
        let tools = setup::starter_tools(ToolChoice {
            inch_sizes: w.inches,
            ..w.tools
        });
        if w.first {
            self.libs.machines.list = vec![m];
            self.libs.tool_libs.current_mut().tools = tools;
        } else {
            self.libs.machines.push_unique(m);
            let name = self.libs.tool_libs.unique_name("My tools", None);
            self.libs.tool_libs.new_library();
            self.libs.tool_libs.current_mut().tools = tools;
            self.libs.tool_libs.rename_current(&name);
        }
        self.libs.machines.def = id.clone();
        self.ui.disp_in = w.inches;
        self.ui.imperial = w.inches;
        self.set_machine(&id);
        self.apply_lib_tools();
        self.libs.libs_dirty = true;
        self.libs.machines_dirty = true;
        self.tp.state.gen_pending = true;
        // `set_machine` marked the document edited; the first run leaves the project as it was found
        if w.first && !was_dirty {
            self.doc.clear_dirty();
        }
    }

    /// Closing the assistant without finishing keeps everything as it was; the first run does not ask again.
    pub fn skip_setup(&mut self) {
        self.ui.setup.open = false;
        crate::prefs::modify(|s| s.setup_done = Some(true));
    }
}

/// What the controller step offers: each built-in post, as the value the machine stores (`"builtin:<name>"`) and its name.
pub fn controller_choices() -> Vec<(String, &'static str)> {
    Dialect::ALL
        .iter()
        .map(|d| (d.post_ref(), d.name()))
        .collect()
}

/// The name of the post the assistant has chosen: a built-in's, or the machine's own (the value itself when it is neither).
fn post_name(m: &MachineSetup) -> String {
    match Dialect::from_ref(&m.post) {
        Some(d) => d.name().to_string(),
        None => m
            .own_post()
            .filter(|(post, _)| *post == m.post)
            .map_or_else(|| m.post.clone(), |(_, name)| name),
    }
}

const NAMES: [&str; STEPS] = [
    n_("Units"),
    n_("Machine"),
    n_("Details"),
    n_("Tools"),
    n_("Finish"),
];
// the same field sizes and spacing as the machine library
const LABEL_W: f32 = 130.0;
const UNIT_W: f32 = 60.0;
const SP: f32 = 8.0;
const GAP: f32 = 20.0;

/// A grid row's label: right-aligned in a fixed column, like the machine library.
fn key(ui: &mut egui::Ui, t: &str) {
    crate::toolmgr::rlabel(ui, LABEL_W, t);
}

/// A section title with a hairline under it ([`crate::theme::components::section_header`]).
pub(crate) fn section(ui: &mut egui::Ui, t: &str) {
    crate::theme::components::section_header(ui, t);
}

/// A number field followed by its unit; it shows a length or a speed in the chosen unit (`k` mm or mm/min per unit) while the value is kept in mm.
#[allow(clippy::too_many_arguments)] // Numeric field helper mirroring widgets::num arguments
fn field(
    ui: &mut egui::Ui,
    v: &mut f64,
    k: f64,
    lo: f64,
    hi: f64,
    step: f64,
    unit: &str,
    tip: &str,
) {
    let mut x = *v / k;
    if num_unit_w(ui, &mut x, lo / k, hi / k, step / k, unit)
        .tip(tip)
        .changed()
    {
        *v = (x * k).clamp(lo, hi);
    }
}

/// A field and its unit in a cell of a fixed width, so the columns of the separate grids of a step line up whatever their units are.
fn num_unit_w(
    ui: &mut egui::Ui,
    x: &mut f64,
    lo: f64,
    hi: f64,
    step: f64,
    unit: &str,
) -> egui::Response {
    let size = [crate::widgets::FIELD_W, 22.0];
    let r = match unit {
        "mm" | "in" => crate::widgets::num_with(
            ui,
            size,
            x,
            lo,
            hi,
            step,
            3,
            "",
            Some(if unit == "in" { 25.4 } else { 1.0 }),
        ),
        "rpm" => crate::widgets::num_kind(
            ui,
            size,
            x,
            lo,
            hi,
            step,
            3,
            "",
            crate::widgets::NumberKind::Rpm,
        ),
        "mm/min" | "in/min" => crate::widgets::num_kind(
            ui,
            size,
            x,
            lo,
            hi,
            step,
            3,
            "",
            crate::widgets::NumberKind::Feed(if unit == "in/min" { 25.4 } else { 1.0 }),
        ),
        _ => crate::widgets::num(ui, size, x, lo, hi, step, 3, ""),
    };
    // wide enough for "mm/min" and "in/min"
    ui.allocate_ui_with_layout(
        egui::vec2(UNIT_W, 22.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(UNIT_W);
            ui.weak(unit);
        },
    );
    r
}

/// The same for a limit, where 0 means no limit.
fn limit(ui: &mut egui::Ui, v: &mut Option<f64>, k: f64, hi: f64, step: f64, unit: &str) {
    let mut x = v.unwrap_or(0.0) / k;
    if num_unit_w(ui, &mut x, 0.0, hi / k, step / k, unit)
        .tip(tr("0 = no limit"))
        .changed()
    {
        *v = (x > 0.0).then_some(x * k);
    }
}

fn spacer(ui: &mut egui::Ui) {
    ui.allocate_exact_size(egui::vec2(GAP, 1.0), egui::Sense::hover());
}

/// A large choice button with a title and a second line.
fn card(ui: &mut egui::Ui, w: f32, on: bool, title: &str, sub: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 48.0), egui::Sense::click());
    let v = ui.visuals();
    let (fill, stroke) = if on {
        (v.selection.bg_fill, v.selection.bg_fill)
    } else if resp.hovered() {
        (
            v.widgets.hovered.weak_bg_fill,
            v.widgets.hovered.bg_stroke.color,
        )
    } else {
        (egui::Color32::TRANSPARENT, egui::Color32::TRANSPARENT)
    };
    ui.painter().rect(
        rect,
        crate::theme::radius::M,
        fill,
        egui::Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Middle,
    );
    let (c1, c2) = if on {
        (v.selection.stroke.color, v.selection.stroke.color)
    } else {
        (v.text_color(), v.weak_text_color())
    };
    let f = egui::TextStyle::Button.resolve(ui.style());
    // both lines centred on the card, whatever their lengths
    let (y1, y2) = if sub.is_empty() {
        (rect.center().y, rect.center().y)
    } else {
        (rect.center().y - 9.0, rect.center().y + 9.0)
    };
    ui.painter().text(
        egui::pos2(rect.center().x, y1),
        egui::Align2::CENTER_CENTER,
        title,
        f.clone(),
        c1,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, y2),
        egui::Align2::CENTER_CENTER,
        sub,
        egui::FontId::proportional(f.size - 2.0),
        c2,
    );
    resp.clicked()
}

// ------------------------------------------------------------------------------------------------ look

/// Width of the brand panel at the left of the window.
const BRAND_W: f32 = 250.0;
/// Width of the whole window.
const WIN_W: f32 = 900.0;

fn polyline(p: &egui::Painter, pts: Vec<egui::Pos2>, st: egui::Stroke) {
    p.add(egui::Shape::line(pts, st));
}

fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().selection.bg_fill
}

/// `s` cut with an ellipsis so that it is at most `w` wide in `font`.
fn clip(p: &egui::Painter, s: &str, font: &egui::FontId, w: f32) -> String {
    let wide = |t: &str| {
        p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if wide(s) <= w {
        return s.to_string();
    }
    let mut c: Vec<char> = s.chars().collect();
    while !c.is_empty() {
        c.pop();
        let t = format!("{}\u{2026}", c.iter().collect::<String>().trim_end());
        if wide(&t) <= w {
            return t;
        }
    }
    String::new()
}

/// A large choice tile with a border, a tint and a check mark when chosen; `draw` paints what is in it (inside the rectangle given).
fn tile(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    on: bool,
    draw: impl FnOnce(&egui::Painter, egui::Rect, Color32, Color32),
) -> bool {
    tile_at(ui, size, on, draw).0
}

fn tile_at(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    on: bool,
    draw: impl FnOnce(&egui::Painter, egui::Rect, Color32, Color32),
) -> (bool, egui::Rect) {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let (acc, v) = (accent(ui), ui.visuals());
    let fill = if on {
        acc.gamma_multiply(0.16)
    } else if resp.hovered() {
        v.widgets.hovered.weak_bg_fill
    } else {
        v.widgets.inactive.weak_bg_fill
    };
    let stroke = if on {
        egui::Stroke::new(2.5_f32, acc)
    } else if resp.hovered() {
        egui::Stroke::new(1.5_f32, acc.gamma_multiply(0.7))
    } else {
        v.widgets.noninteractive.bg_stroke
    };
    let (ink, weak) = (v.text_color(), v.weak_text_color());
    let p = ui
        .painter()
        .with_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
    p.rect(
        rect,
        crate::theme::radius::L,
        fill,
        stroke,
        egui::StrokeKind::Middle,
    );
    draw(&p, rect.shrink2(egui::vec2(14.0, 12.0)), ink, weak);
    if on {
        let c = egui::pos2(rect.max.x - 18.0, rect.min.y + 18.0);
        p.circle_filled(c, 10.0, acc);
        polyline(
            &p,
            vec![
                c + egui::vec2(-4.5, 0.5),
                c + egui::vec2(-1.5, 3.5),
                c + egui::vec2(4.5, -3.5),
            ],
            egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
        );
    }
    (
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
        rect,
    )
}

/// The brand panel at the left: what the program is, and where the person is in the setup.
fn brand(ui: &mut egui::Ui, h: f32, step: usize, first: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(BRAND_W, h), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let k = crate::theme::tokens(ui.ctx());
    p.rect_filled(rect, crate::theme::radius::L, k.brand_fill);
    let white = k.text_on_brand;
    crate::theme::paint_mark(ui.ctx(), &p, rect.min + egui::vec2(28.0, 32.0), 56.0, white);
    p.text(
        rect.min + egui::vec2(28.0, 104.0),
        egui::Align2::LEFT_TOP,
        "PatioCNC",
        egui::FontId::new(26.0, egui::TextStyle::Heading.resolve(ui.style()).family),
        white,
    );
    p.text(
        rect.min + egui::vec2(28.0, 142.0),
        egui::Align2::LEFT_TOP,
        tr("Design and CAM software\nfor CNC routers.\nFrom design to machining."),
        crate::theme::font(ui.ctx(), crate::theme::type_scale::BODY),
        white.gamma_multiply(0.85),
    );
    for (i, t) in [
        tr("Draw or import shapes"),
        tr("See the toolpath in 3D"),
        tr("Catch mistakes early"),
    ]
    .iter()
    .enumerate()
    {
        let y = rect.min.y + 232.0 + i as f32 * 34.0;
        let c = egui::pos2(rect.min.x + 38.0, y + 9.0);
        p.circle_stroke(
            c,
            8.0,
            egui::Stroke::new(1.6_f32, white.gamma_multiply(0.9)),
        );
        polyline(
            &p,
            vec![
                c + egui::vec2(-3.5, 0.0),
                c + egui::vec2(-1.0, 2.5),
                c + egui::vec2(3.5, -2.5),
            ],
            egui::Stroke::new(1.6_f32, white.gamma_multiply(0.9)),
        );
        p.text(
            egui::pos2(rect.min.x + 56.0, y),
            egui::Align2::LEFT_TOP,
            *t,
            crate::theme::font(ui.ctx(), crate::theme::type_scale::BODY),
            white,
        );
    }
    let _ = first;
    p.text(
        egui::pos2(rect.min.x + 28.0, rect.max.y - 30.0),
        egui::Align2::LEFT_TOP,
        tr_f(
            "Step {n} of {total}",
            &[("n", &(step + 1)), ("total", &STEPS)],
        ),
        crate::theme::font(ui.ctx(), crate::theme::type_scale::SMALL),
        white.gamma_multiply(0.75),
    );
}

/// Dots for the steps, then the name of this one.
fn dots(ui: &mut egui::Ui, step: usize) {
    ui.horizontal(|ui| {
        let acc = accent(ui);
        let off = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(STEPS as f32 * 20.0, 18.0), egui::Sense::hover());
        for i in 0..STEPS {
            let c = egui::pos2(rect.min.x + 6.0 + i as f32 * 20.0, rect.center().y);
            ui.painter().circle_filled(
                c,
                if i == step { 5.5 } else { 4.5 },
                if i <= step { acc } else { off },
            );
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(tr(NAMES[step]).to_uppercase())
                .small()
                .weak(),
        );
    });
}

fn title(ui: &mut egui::Ui, t: &str) {
    ui.label(
        egui::RichText::new(t)
            .size(crate::theme::font_size(
                ui.ctx(),
                crate::theme::type_scale::DISPLAY,
            ))
            .strong(),
    );
}

fn sub(ui: &mut egui::Ui, t: &str) {
    ui.add(egui::Label::new(egui::RichText::new(t).weak()).wrap());
}

// A picture of a wooden ruler and a sheet of wood: the colours of the real things, the same in both themes.
const WOOD: Color32 = Color32::from_rgb(0xf6, 0xe7, 0xbd);
const WOOD_EDGE: Color32 = Color32::from_rgb(0xbe, 0xa0, 0x5a);
const WOOD_INK: Color32 = Color32::from_rgb(0x6f, 0x5a, 0x28);

/// A ruler for the unit tiles: ticks every unit, longer every fifth (mm) or at the halves (inches).
fn ruler(p: &egui::Painter, r: egui::Rect, inches: bool) {
    let bar = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 30.0));
    p.rect(
        bar,
        3.0,
        WOOD,
        egui::Stroke::new(1.0_f32, WOOD_EDGE),
        egui::StrokeKind::Middle,
    );
    let n = if inches { 8 } else { 20 };
    let ink = WOOD_INK;
    for k in 1..n {
        let x = bar.min.x + bar.width() * k as f32 / n as f32;
        let long = if inches { k % 4 == 0 } else { k % 5 == 0 };
        let mid = inches && k % 2 == 0;
        p.line_segment(
            [
                egui::pos2(x, bar.min.y),
                egui::pos2(
                    x,
                    bar.min.y
                        + if long {
                            17.0
                        } else if mid {
                            13.0
                        } else {
                            8.0
                        },
                ),
            ],
            egui::Stroke::new(1.3_f32, ink),
        );
    }
}

fn units_step(ui: &mut egui::Ui, w: &mut Wizard) {
    title(
        ui,
        if w.first {
            tr("Welcome")
        } else {
            tr("Set up another machine")
        },
    );
    ui.add_space(4.0);
    sub(
        ui,
        if w.first {
            tr("A minute of setup matches the work area, the feeds and the tool list to your machine. Everything can be changed later in the File menu (Machines and Tool library).")
        } else {
            tr("This adds a new machine and a new tool library. Your existing machines, libraries and projects are not touched.")
        },
    );
    ui.add_space(12.0);
    // the language first: everything after it is read in it (the same choice as View > Language)
    // one card per language, like the unit cards below: a flag and the language's own name. With more languages the cards get narrower
    // (up to four to a row) and wrap onto further rows of the same length.
    let now = patiocnc_core::i18n::language();
    let mut pick: Option<&str> = None;
    ui.label(
        egui::RichText::new(tr("Language"))
            .strong()
            .size(crate::theme::font_size(
                ui.ctx(),
                crate::theme::type_scale::HEADING,
            )),
    );
    ui.add_space(8.0);
    let langs = patiocnc_core::i18n::LANGUAGES;
    // more than four: even rows (six languages are three and three, not four and two)
    let cols = if langs.len() > 4 {
        langs.len().div_ceil(2).clamp(1, 4)
    } else {
        langs.len().clamp(1, 4)
    };
    let tw = (ui.available_width() - 14.0 * (cols as f32 - 1.0)) / cols as f32;
    let th = 96.0;
    for row in langs.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (code, name, _) in row {
                if tile(ui, egui::vec2(tw, th), now == *code, |p, r, ink, _| {
                    crate::widgets::paint_flag(
                        p,
                        egui::Rect::from_center_size(
                            egui::pos2(r.center().x, r.min.y + 18.0),
                            egui::vec2(48.0, 32.0),
                        ),
                        code,
                        ink,
                    );
                    p.text(
                        egui::pos2(r.center().x, r.min.y + 48.0),
                        egui::Align2::CENTER_TOP,
                        *name,
                        crate::theme::font(p.ctx(), crate::theme::type_scale::TITLE),
                        ink,
                    );
                }) {
                    pick = Some(code);
                }
            }
        });
        ui.add_space(6.0);
    }
    if let Some(code) = pick {
        if now != code {
            patiocnc_core::i18n::set_language(code);
            crate::prefs::modify(|s| s.language = Some(code.to_string()));
        }
    }
    ui.add_space(12.0);
    ui.label(
        egui::RichText::new(tr("How do you measure?"))
            .strong()
            .size(crate::theme::font_size(
                ui.ctx(),
                crate::theme::type_scale::HEADING,
            )),
    );
    ui.add_space(8.0);
    let tw = (ui.available_width() - 14.0) / 2.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for inch in [false, true] {
            let (name, hint) = if inch {
                (tr("Inches"), tr("fractions like 3/16 are fine"))
            } else {
                (tr("Millimetres"), tr("sizes, tools and G-code in mm"))
            };
            if tile(
                ui,
                egui::vec2(tw, 150.0),
                w.inches == inch,
                |p, r, ink, weak| {
                    ruler(
                        p,
                        egui::Rect::from_min_size(
                            r.min + egui::vec2(8.0, 6.0),
                            egui::vec2(r.width() - 16.0, 30.0),
                        ),
                        inch,
                    );
                    p.text(
                        egui::pos2(r.center().x, r.min.y + 60.0),
                        egui::Align2::CENTER_TOP,
                        name,
                        crate::theme::font(p.ctx(), crate::theme::type_scale::TITLE),
                        ink,
                    );
                    p.text(
                        egui::pos2(r.center().x, r.min.y + 90.0),
                        egui::Align2::CENTER_TOP,
                        hint,
                        crate::theme::font(p.ctx(), crate::theme::type_scale::SMALL),
                        weak,
                    );
                },
            ) {
                w.inches = inch;
                w.machine.inches = inch;
            }
        }
    });
    ui.add_space(14.0);
    ui.weak(tr("You can change this any time in View \u{2192} Units."));
}

/// What the machine picker lists: the catalogue entries whose maker and model hold every word typed.
fn matches(q: &str) -> Vec<usize> {
    // "tx35" finds the TX-35
    let plain = |x: &str| x.to_lowercase().replace('-', "");
    let words: Vec<String> = q.split_whitespace().map(plain).collect();
    setup::catalog()
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let h = plain(&c.name());
            words.iter().all(|x| h.contains(x))
        })
        .map(|(i, _)| i)
        .collect()
}

fn size_text(x: f64, y: f64, inches: bool) -> String {
    if inches {
        format!("{:.1} \u{d7} {:.1} in", x / 25.4, y / 25.4)
    } else {
        format!("{:.0} \u{d7} {:.0} mm", x, y)
    }
}

fn machine_step(ui: &mut egui::Ui, w: &mut Wizard) {
    title(ui, tr("Which machine do you have?"));
    ui.add_space(4.0);
    sub(ui, tr("Pick yours and the sizes, speeds and controller fill in. Not listed? Choose \u{201c}Other\u{201d}."));
    ui.add_space(10.0);
    crate::theme::components::field(
        ui,
        egui::TextEdit::singleline(&mut w.query)
            .hint_text(tr("Search: maker or model"))
            .desired_width(ui.available_width())
            .margin(egui::vec2(10.0, 6.0)),
    );
    ui.add_space(8.0);
    let list = matches(&w.query);
    let cols = 3;
    let tw = (ui.available_width() - 8.0 - (cols as f32 - 1.0) * 10.0) / cols as f32;
    let other = w.pick.is_none();
    let mut pick: Option<Option<usize>> = None;
    {
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
        let mut cells: Vec<Option<usize>> = vec![None];
        cells.extend(list.iter().map(|&i| Some(i)));
        for row in cells.chunks(cols) {
            ui.horizontal(|ui| {
                for cell in row {
                    let on = match cell {
                        None => other,
                        Some(i) => w.pick == Some(*i),
                    };
                    let (t1, t2, t3) = match cell {
                        None => (
                            tr("Other / not listed").to_string(),
                            String::new(),
                            tr("I will type the sizes").to_string(),
                        ),
                        Some(i) => {
                            let c = &setup::catalog()[*i];
                            let size = size_text(c.x, c.y, w.inches);
                            if c.published() {
                                (c.model.clone(), c.maker.clone(), size)
                            } else {
                                (c.name(), String::new(), size)
                            }
                        }
                    };
                    let (clicked, trect) =
                        tile_at(ui, egui::vec2(tw, 72.0), on, |p, r, ink, weak| {
                            let (f1, f2) = (
                                crate::theme::font(p.ctx(), crate::theme::type_scale::BODY),
                                crate::theme::font(p.ctx(), crate::theme::type_scale::SMALL),
                            );
                            let room = r.width() - 20.0;
                            p.text(
                                r.min,
                                egui::Align2::LEFT_TOP,
                                clip(p, &t1, &f1, room),
                                f1.clone(),
                                ink,
                            );
                            if !t2.is_empty() {
                                p.text(
                                    r.min + egui::vec2(0.0, 22.0),
                                    egui::Align2::LEFT_TOP,
                                    clip(p, &t2, &f2, room),
                                    f2.clone(),
                                    weak,
                                );
                            }
                            p.text(
                                r.min + egui::vec2(0.0, if t2.is_empty() { 22.0 } else { 40.0 }),
                                egui::Align2::LEFT_TOP,
                                clip(p, &t3, &f2, room),
                                f2.clone(),
                                weak,
                            );
                        });
                    if clicked {
                        pick = Some(*cell);
                    }
                    // a machine chosen before (coming back to this step) is brought into view once
                    if on {
                        let key = egui::Id::unique(("setup_seen", cell.unwrap_or(usize::MAX)));
                        if !ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
                            ui.data_mut(|d| d.insert_temp(key, true));
                            ui.scroll_to_rect(trect, None);
                        }
                    }
                }
            });
        }
        if list.is_empty() {
            ui.add_space(6.0);
            ui.weak(tr(
                "Nothing matches. Choose \u{201c}Other\u{201d} to type the sizes.",
            ));
        }
    }
    match pick {
        Some(Some(i)) => w.pick_machine(i),
        Some(None) if w.pick.is_some() || !w.machine.notes.is_empty() => w.pick_other(),
        _ => {}
    }
}

/// The second part of the machine: its name, the figures, and every value to adjust.
fn details_step(ui: &mut egui::Ui, w: &mut Wizard) {
    title(ui, tr("Name it and check the sizes"));
    ui.add_space(4.0);
    let picked = w.pick.and_then(|i| setup::catalog().get(i));
    sub(
        ui,
        if picked.is_some_and(|c| !c.published()) {
            tr("The post is ready. This machine is sold in several sizes: change any figure that differs on yours.")
        } else if picked.is_some() {
            tr("These are published figures. Change any that differ on your machine.")
        } else {
            tr("Pick the closest size class, then type the real values.")
        },
    );
    if w.inches && !w.in_inches() {
        ui.add_space(4.0);
        sub(
            ui,
            tr("This post writes millimetres only, so the program and the app use millimetres."),
        );
    }
    ui.add_space(12.0);
    spec_card(ui, w);
    adjust_form(ui, w);
}

/// The chosen machine: its work area drawn to scale, a name to change, and the figures that matter.
fn spec_card(ui: &mut egui::Ui, w: &mut Wizard) {
    let acc = accent(ui);
    egui::Frame::NONE
        .fill(ui.visuals().widgets.inactive.weak_bg_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(crate::theme::radius::L)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // the work area, to scale in a 110 x 76 box
                let (box_rect, _) =
                    ui.allocate_exact_size(egui::vec2(124.0, 84.0), egui::Sense::hover());
                let (mx, my) = (w.machine.x.max(1.0), w.machine.y.max(1.0));
                let k = ((box_rect.width() - 8.0) / mx as f32)
                    .min((box_rect.height() - 8.0) / my as f32);
                let r = egui::Rect::from_center_size(
                    box_rect.center(),
                    egui::vec2(mx as f32 * k, my as f32 * k),
                );
                ui.painter().rect(
                    r,
                    3.0,
                    WOOD,
                    egui::Stroke::new(1.5_f32, WOOD_EDGE),
                    egui::StrokeKind::Middle,
                );
                ui.painter().circle_filled(r.left_bottom(), 3.5, acc);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Name"));
                        crate::theme::components::field(
                            ui,
                            egui::TextEdit::singleline(&mut w.machine.name)
                                .desired_width(ui.available_width().min(300.0)),
                        );
                    });
                    let m = &w.machine;
                    let area = if w.inches {
                        format!(
                            "{:.1} \u{d7} {:.1} \u{d7} {:.1} in",
                            m.x / 25.4,
                            m.y / 25.4,
                            m.z / 25.4
                        )
                    } else {
                        format!("{:.0} \u{d7} {:.0} \u{d7} {:.0} mm", m.x, m.y, m.z)
                    };
                    let spindle = m.rpm_max.map_or(tr("not set").to_string(), |r| {
                        tr_f("up to {rpm} rpm", &[("rpm", &format!("{:.0}", r))])
                    });
                    ui.add_space(2.0);
                    egui::Grid::new("setup_facts")
                        .num_columns(2)
                        .spacing([14.0, 3.0])
                        .show(ui, |ui| {
                            ui.weak(tr("Work area"));
                            ui.label(area);
                            ui.end_row();
                            ui.weak(tr("Spindle"));
                            ui.label(spindle);
                            ui.end_row();
                            ui.weak(tr("G-code for"));
                            ui.label(post_name(m));
                            ui.end_row();
                        });
                });
            });
            if let Some(c) = w.pick.and_then(|i| setup::catalog().get(i)) {
                ui.add_space(6.0);
                if c.published() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr(
                                "Published figures; check them against your machine's manual.",
                            ))
                            .weak(),
                        )
                        .wrap(),
                    );
                    ui.hyperlink_to(tr("Source of the figures"), &c.source);
                } else {
                    ui.hyperlink_to(tr("About this machine"), &c.source);
                }
                if !c.note.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(&c.note).weak().small()).wrap());
                }
            }
        });
}

/// Every value of the machine (for one that is not listed, or whose figures differ).
fn adjust_form(ui: &mut egui::Ui, w: &mut Wizard) {
    if w.pick.is_none() {
        ui.add_space(4.0);
        ui.label(tr("Closest size class:"));
        let cw = (ui.available_width() - 8.0) / 2.0;
        let mut pick = None;
        for row in 0..2 {
            ui.horizontal(|ui| {
                for col in 0..2 {
                    let i = row * 2 + col;
                    let (t, s) = PRESETS[i]
                        .label
                        .split_once(" (")
                        .map_or((PRESETS[i].label, ""), |(a, b)| {
                            (a, b.trim_end_matches(')'))
                        });
                    if card(ui, cw, w.preset == i, t, s) {
                        pick = Some(i);
                    }
                }
            });
        }
        if let Some(i) = pick {
            w.pick_preset(i);
        }
        ui.weak(tr("Only a starting point: set the real values below."));
    }
    let (lu, su) = if w.inches {
        ("in", "in/min")
    } else {
        ("mm", "mm/min")
    };
    let (k, sk) = if w.inches { (25.4, 25.4) } else { (1.0, 1.0) };
    section(ui, tr("Travel and speed"));
    egui::Grid::new("setup_travel").num_columns(7).spacing([SP, 8.0]).show(ui, |ui| {
        key(ui, tr("Travel X")); field(ui, &mut w.machine.x, k, 10.0, 100000.0, 1.0, lu, tr("How far the tool can move in X"));
        spacer(ui);
        key(ui, tr("Travel Y")); field(ui, &mut w.machine.y, k, 10.0, 100000.0, 1.0, lu, tr("How far the tool can move in Y"));
        ui.end_row();
        key(ui, tr("Travel Z")); field(ui, &mut w.machine.z, k, 5.0, 10000.0, 1.0, lu, tr("How far the tool can move in Z"));
        spacer(ui);
        key(ui, tr("Rapid rate")); field(ui, &mut w.machine.rapid, sk, 1.0, 1.0e6, 10.0, su, tr("How fast the machine travels in its rapid moves. Used for the time estimate only."));
        ui.end_row();
    });
    section(ui, tr("Limits (0 = no limit)"));
    egui::Grid::new("setup_limits")
        .num_columns(7)
        .spacing([SP, 8.0])
        .show(ui, |ui| {
            key(ui, tr("Spindle max"));
            limit(ui, &mut w.machine.rpm_max, 1.0, 200000.0, 100.0, "rpm");
            spacer(ui);
            key(ui, tr("Max feed"));
            limit(ui, &mut w.machine.feed_max, sk, 1.0e6, 10.0, su);
            ui.end_row();
            key(ui, tr("Max plunge"));
            limit(ui, &mut w.machine.plunge_max, sk, 1.0e6, 10.0, su);
            ui.end_row();
        });
    ui.add_space(4.0);
    ui.weak(tr(
        "A tool that asks for more is held to the limit in the G-code, with a warning.",
    ));
    section(ui, tr("Controller"));
    let mut choices: Vec<(String, String)> = controller_choices()
        .into_iter()
        .map(|(post, name)| (post, name.to_string()))
        .collect();
    choices.splice(0..0, w.machine.own_post());
    let gw = crate::widgets::combo_fit(
        ui,
        &choices.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(),
    )
    .max(100.0);
    egui::Grid::new("setup_ctl").num_columns(2).spacing([SP, 8.0]).show(ui, |ui| {
        key(ui, tr("G-code output for"));
        egui::ComboBox::from_id_salt("setup_post").width(gw).selected_text(post_name(&w.machine)).show_ui(ui, |ui| {
            for (post, name) in choices { ui.selectable_value(&mut w.machine.post, post, name); }
        });
        ui.end_row();
        key(ui, tr("Rigidity"));
        let cur = patiocnc_core::feeds::RIGIDITY.iter().find(|r| r.0 == w.machine.rigid).map_or("", |r| tr(r.1));
        egui::ComboBox::from_id_salt("setup_rigid").selected_text(cur).show_ui(ui, |ui| {
            for (id, name) in patiocnc_core::feeds::RIGIDITY { ui.selectable_value(&mut w.machine.rigid, id.to_string(), tr(name)); }
        }).response.on_hover_text(tr("How stiff the machine is: the feeds and speeds suggestion takes heavier chips and deeper cuts from a stiffer one. Start with light unless you know better"));
        ui.end_row();
    });
}

fn tools_step(ui: &mut egui::Ui, w: &mut Wizard) {
    title(ui, tr("Which tools do you have?"));
    ui.add_space(4.0);
    sub(
        ui,
        tr("Tick what you own; more can be added any time in the tool library."),
    );
    ui.add_space(14.0);
    ui.label(
        egui::RichText::new(if w.inches {
            tr("Always included: straight end mills, 1/8\u{2033} and 1/4\u{2033}")
        } else {
            tr("Always included: straight end mills, 1 to 8 mm")
        })
        .strong(),
    );
    ui.add_space(10.0);
    let tw = (ui.available_width() - 12.0) / 2.0;
    let opts: [(&str, &str); 4] = [
        (tr("V-bits and engraving bits"), tr("V-carving, lettering")),
        (tr("Ball nose bits"), tr("3D relief carving")),
        (tr("Surfacing bit"), tr("Flattening the spoilboard")),
        (tr("Pens and markers"), tr("Plotting on paper")),
    ];
    for row in 0..2 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for col in 0..2 {
                let i = row * 2 + col;
                let on = match i {
                    0 => w.tools.vbits,
                    1 => w.tools.ball,
                    2 => w.tools.surfacing,
                    _ => w.tools.pens,
                };
                if tile(ui, egui::vec2(tw, 74.0), on, |p, r, ink, weak| {
                    p.text(
                        r.min + egui::vec2(0.0, 4.0),
                        egui::Align2::LEFT_TOP,
                        opts[i].0,
                        crate::theme::font(p.ctx(), crate::theme::type_scale::BODY),
                        ink,
                    );
                    p.text(
                        r.min + egui::vec2(0.0, 30.0),
                        egui::Align2::LEFT_TOP,
                        opts[i].1,
                        crate::theme::font(p.ctx(), crate::theme::type_scale::SMALL),
                        weak,
                    );
                }) {
                    match i {
                        0 => w.tools.vbits = !on,
                        1 => w.tools.ball = !on,
                        2 => w.tools.surfacing = !on,
                        _ => w.tools.pens = !on,
                    }
                }
            }
        });
        ui.add_space(2.0);
    }
    let n = setup::starter_tools(ToolChoice {
        inch_sizes: w.inches,
        ..w.tools
    })
    .len();
    ui.add_space(12.0);
    ui.weak(tr_n(
        n as u64,
        "{n} tool will be added.",
        "{n} tools will be added.",
    ));
}

fn finish_step(ui: &mut egui::Ui, w: &Wizard) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
    let green = crate::theme::status(ui.visuals().dark_mode).success;
    ui.painter()
        .circle_filled(rect.center(), 30.0, green.gamma_multiply(0.18));
    ui.painter().circle_filled(rect.center(), 22.0, green);
    polyline(
        ui.painter(),
        vec![
            rect.center() + egui::vec2(-9.0, 1.0),
            rect.center() + egui::vec2(-2.5, 8.0),
            rect.center() + egui::vec2(10.0, -7.0),
        ],
        egui::Stroke::new(3.5_f32, crate::theme::ink_on(green)),
    );
    ui.add_space(8.0);
    title(ui, tr("You're set up"));
    ui.add_space(4.0);
    sub(
        ui,
        if w.first {
            tr("The default machine and the tools of the current library are replaced.")
        } else {
            tr("A new machine and a new library \u{201c}My tools\u{201d} are added and selected.")
        },
    );
    ui.add_space(16.0);
    let m = &w.machine;
    let area = if w.in_inches() {
        format!(
            "{:.1} \u{d7} {:.1} \u{d7} {:.1} in",
            m.x / 25.4,
            m.y / 25.4,
            m.z / 25.4
        )
    } else {
        format!("{:.0} \u{d7} {:.0} \u{d7} {:.0} mm", m.x, m.y, m.z)
    };
    let ntools = setup::starter_tools(ToolChoice {
        inch_sizes: w.inches,
        ..w.tools
    })
    .len();
    let cards = [
        (tr("Machine"), m.name.trim().to_string(), area),
        (
            tr("Units and G-code"),
            (if w.in_inches() {
                tr("Inches")
            } else {
                tr("Millimetres")
            })
            .to_string(),
            post_name(m),
        ),
        (
            tr("Tools"),
            tr_n(ntools as u64, "{n} tool", "{n} tools"),
            tr("end mills and your picks").to_string(),
        ),
    ];
    let tw = (ui.available_width() - 24.0) / 3.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for (a, b, c) in &cards {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(tw, 92.0), egui::Sense::hover());
            let v = ui.visuals();
            ui.painter().rect(
                rect,
                crate::theme::radius::L,
                v.widgets.inactive.weak_bg_fill,
                v.widgets.noninteractive.bg_stroke,
                egui::StrokeKind::Middle,
            );
            let (ink, weak) = (v.text_color(), v.weak_text_color());
            let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            let (f1, f2, f3) = (
                crate::theme::font(ui.ctx(), crate::theme::type_scale::SMALL),
                crate::theme::font(ui.ctx(), crate::theme::type_scale::BODY),
                crate::theme::font(ui.ctx(), crate::theme::type_scale::SMALL),
            );
            p.text(
                rect.min + egui::vec2(12.0, 10.0),
                egui::Align2::LEFT_TOP,
                a.to_uppercase(),
                f1,
                weak,
            );
            p.text(
                rect.min + egui::vec2(12.0, 32.0),
                egui::Align2::LEFT_TOP,
                clip(&p, b, &f2, tw - 24.0),
                f2.clone(),
                ink,
            );
            p.text(
                rect.min + egui::vec2(12.0, 58.0),
                egui::Align2::LEFT_TOP,
                clip(&p, c, &f3, tw - 24.0),
                f3.clone(),
                weak,
            );
        }
    });
    ui.add_space(14.0);
    ui.weak(tr(
        "Open this again any time from Help \u{2192} Setup assistant.",
    ));
    ui.weak(tr(
        "There is more than one sample project: see Generate \u{2192} Sample projects.",
    ));
}

/// Dims the program behind the window so that the window is the one thing to look at. It is an area of its own, shown before the
/// window so it lies under it; it takes no clicks.
fn dim(ctx: &egui::Context) {
    egui::Area::new(egui::Id::unique("setup_dim"))
        .order(egui::Order::Middle)
        .fixed_pos(egui::Pos2::ZERO)
        .interactable(false)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(ctx.content_rect(), 0.0, crate::theme::tokens(ctx).scrim);
        });
}

pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.ui.setup.open {
        return;
    }
    let (mut next, mut back, mut done, mut skip, mut tour, mut sample) =
        (false, false, false, false, false, false);
    dim(ctx);
    let name = tr("Setup assistant");
    let scr = ctx.content_rect();
    let win_w = WIN_W.min(scr.width() - 40.0).max(640.0);
    // one size for every step, so the window does not jump about
    let body_h = (scr.height() - 130.0).clamp(380.0, 580.0);
    egui::Window::new(name).frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, name, scr.center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(win_w);
        if crate::csd::dialog_header(ui, name, true) { skip = true; }
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            brand(ui, body_h, app.ui.setup.step, app.ui.setup.first);
            ui.vertical(|ui| {
                let pane_w = win_w - BRAND_W - 20.0 - 4.0;
                ui.set_width(pane_w);
                ui.set_min_height(body_h);
                dots(ui, app.ui.setup.step);
                ui.add_space(8.0);
                egui::ScrollArea::vertical().id_salt("setup_body").max_height(body_h - 80.0).auto_shrink([false, false]).show_following(ui, |ui| {
                    ui.set_width(pane_w - 14.0);
                    match app.ui.setup.step {
                        0 => units_step(ui, &mut app.ui.setup),
                        1 => machine_step(ui, &mut app.ui.setup),
                        2 => details_step(ui, &mut app.ui.setup),
                        3 => tools_step(ui, &mut app.ui.setup),
                        _ => finish_step(ui, &app.ui.setup),
                    }
                    ui.add_space(6.0);
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if app.ui.setup.step + 1 < STEPS && ui.button(if app.ui.setup.first { tr("Skip setup") } else { tr("Cancel") }).clicked() { skip = true; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let last = app.ui.setup.step + 1 >= STEPS;
                        let label = if last { tr("  Start  ") } else { tr("  Next \u{2192}  ") };
                        let go = crate::theme::components::primary(ui, label).min_size(egui::vec2(96.0, ui.spacing().interact_size.y));
                        if ui.add(go).clicked() { if last { done = true; } else { next = true; } }
                        if last && ui.add(egui::Button::new(tr("Start with a quick tour")).min_size(egui::vec2(72.0, ui.spacing().interact_size.y))).on_hover_text(tr("Finish the setup, then a two-minute look at where things are")).clicked() { done = true; tour = true; }
                        if last && ui.add(egui::Button::new(tr("Try a sample")).min_size(egui::vec2(72.0, ui.spacing().interact_size.y))).on_hover_text(tr("Finish the setup and open a small name plate made to fit your machine. Help \u{2192} Try a sample has more samples")).clicked() { done = true; sample = true; }
                        if app.ui.setup.step > 0 && ui.add(egui::Button::new(tr("\u{2190} Back")).min_size(egui::vec2(72.0, ui.spacing().interact_size.y))).clicked() { back = true; }
                    });
                });
            });
        });
        ui.add_space(4.0);
    }));
    if next {
        app.ui.setup.step += 1;
    }
    if back {
        app.ui.setup.step = app.ui.setup.step.saturating_sub(1);
    }
    if done {
        app.finish_setup();
        if tour {
            app.ui.tour.start();
        }
        if sample {
            app.request(crate::app::Action::Sample(
                patiocnc_core::sample::Kind::NamePlate,
            ));
        }
    } else if skip || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.skip_setup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wiz(first: bool, inches: bool) -> Wizard {
        let mut w = Wizard::default();
        w.start(first);
        w.inches = inches;
        w.machine.name = "Shop router".into();
        w.machine.x = 800.0;
        w.tools.ball = true;
        w
    }

    /// The brand panel paints its texts straight on a panel of fixed width, which cuts off what is longer.
    #[test]
    fn the_brand_panel_holds_its_texts_in_every_language() {
        let ctx = egui::Context::default();
        crate::theme::apply_fonts(&ctx, false);
        let _ = crate::headless::run_pass(&ctx, Default::default(), |_| {});
        let font = egui::FontId::proportional(crate::theme::DEFAULT_FONT_SIZE);
        for (code, _, json) in patiocnc_core::i18n::LANGUAGES {
            let loc: std::collections::HashMap<String, String> =
                serde_json::from_str(json).unwrap_or_default();
            for (left, text) in [
                (
                    28.0,
                    "Design and CAM software\nfor CNC routers.\nFrom design to machining.",
                ),
                (56.0, "Draw or import shapes"),
                (56.0, "See the toolpath in 3D"),
                (56.0, "Catch mistakes early"),
            ] {
                let shown = loc.get(text).map_or(text, String::as_str).to_string();
                let p = ctx.debug_painter();
                let w = p
                    .layout_no_wrap(shown.clone(), font.clone(), Color32::WHITE)
                    .size()
                    .x;
                assert!(
                    left + w <= BRAND_W - 6.0,
                    "{code}: {shown:?} is {w:.0} wide"
                );
            }
        }
    }

    #[test]
    fn first_run_replaces_the_defaults_and_leaves_the_project_unmodified() {
        let mut a = App::new(None);
        a.doc.clear_dirty();
        a.apply_setup(wiz(true, false));
        assert_eq!(a.libs.machines.list.len(), 1);
        assert_eq!(
            a.libs.machines.resolve(&a.libs.machines.def).name,
            "Shop router"
        );
        assert_eq!(a.doc.data().machine.as_ref().map(|m| m.x), Some(800.0));
        assert!(!a.libs.tool_libs.current().tools.is_empty());
        assert_eq!(
            a.doc.data().tools.len(),
            a.libs.tool_libs.current().tools.len()
        );
        assert!(!a.doc.dirty() && !a.ui.imperial);
    }

    #[test]
    fn a_catalogue_machine_ends_up_on_the_project() {
        let mut a = App::new(None);
        let mut w = wiz(true, false);
        let i = patiocnc_core::setup::catalog()
            .iter()
            .position(|c| c.maker == "NymoLabs" && c.model == "NBS-6050 PRO")
            .unwrap();
        w.pick_machine(i);
        a.apply_setup(w);
        let m = a.doc.data().machine.as_ref().unwrap();
        assert_eq!(m.name, "NymoLabs NBS-6050 PRO");
        assert_eq!(
            (m.x, m.y, m.z, m.rapid, m.rpm_max),
            (615.0, 504.0, 117.0, 6221.0, Some(30000.0))
        );
        assert!(m.notes.contains("nymolabs.com"));
    }

    #[test]
    fn the_tx35_is_found_and_brings_its_own_post_to_the_project() {
        let i = matches("tx35")[0];
        assert_eq!(matches("TX-35 atc"), [i]);
        let mut w = wiz(true, true);
        w.pick_machine(i);
        assert_eq!(post_name(&w.machine), "TX-35 ATC");
        // what the last step says is what the machine gets
        assert!(w.inches && !w.in_inches());
        let mut other = wiz(true, true);
        other.pick_machine(i);
        other.machine.post = "builtin:mach".into();
        assert!(other.in_inches(), "a built-in post writes both");
        let mut a = App::new(None);
        a.apply_setup(w);
        let m = a.doc.data().machine.as_ref().unwrap();
        assert_eq!(
            (m.name.as_str(), m.post.as_deref()),
            ("TX-35 ATC", Some("local"))
        );
        assert!(m.post_package.is_some());
        assert_eq!(a.doc.data().post_name(), "TX-35 ATC");
        assert!(!a.ui.imperial, "its post writes millimetres only");
        // changing to a machine that is not listed leaves its post behind
        let mut w = wiz(true, false);
        w.pick_machine(i);
        w.pick_other();
        assert_eq!(w.machine.post, "builtin:grbl");
        assert!(w.machine.base.is_none());
    }

    #[test]
    fn going_back_to_other_restores_a_size_class() {
        let mut w = wiz(true, false);
        w.pick_machine(0);
        assert!(w.pick.is_some() && !w.maker.is_empty());
        w.pick_other();
        assert!(w.pick.is_none() && w.maker.is_empty() && w.machine.notes.is_empty());
        assert_eq!(w.machine.x, PRESETS[w.preset].x);
    }

    #[test]
    fn the_machine_search_takes_words_of_maker_and_model() {
        let all = matches("").len();
        assert_eq!(all, setup::catalog().len());
        let c = &setup::catalog()[0];
        let hits = matches(&format!("{} {}", c.maker.to_uppercase(), c.model));
        assert!(hits.contains(&0));
        assert!(hits.len() < all);
        assert!(matches("zzzz-no-such-machine").is_empty());
        // words in any order
        assert!(matches(&format!("{} {}", c.model, c.maker)).contains(&0));
    }

    #[test]
    fn the_controller_step_offers_the_built_ins_and_the_machine_gets_builtin_name() {
        let c = controller_choices();
        assert_eq!(
            c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            [
                "builtin:grbl",
                "builtin:grblhal",
                "builtin:fluidnc",
                "builtin:mach",
                "builtin:marlin"
            ]
        );
        assert_eq!(c[3].1, "Mach3 / LinuxCNC");
        // a fresh assistant starts on GRBL; a catalogue machine brings its own
        assert_eq!(wiz(true, false).machine.post, "builtin:grbl");
        let mut w = wiz(true, false);
        w.pick_machine(0);
        assert!(
            Dialect::from_ref(&w.machine.post).is_some(),
            "{}",
            w.machine.post
        );
        // picking an entry of the combo (what `selectable_value` does with the choice) and finishing
        for (post, name) in c {
            let mut a = App::new(None);
            let mut w = wiz(true, false);
            w.machine.post = post.clone();
            assert_eq!(post_name(&w.machine), name);
            // going back to a size class keeps the controller
            w.pick_other();
            assert_eq!(w.machine.post, post);
            a.apply_setup(w);
            assert_eq!(
                a.libs
                    .machines
                    .resolve(&a.libs.machines.def)
                    .post
                    .as_deref(),
                Some(post.as_str())
            );
            assert_eq!(
                a.doc
                    .data()
                    .machine
                    .as_ref()
                    .and_then(|m| m.post.as_deref()),
                Some(post.as_str())
            );
            assert_eq!(a.doc.data().post_name(), name);
        }
    }

    #[test]
    fn running_it_again_only_adds() {
        let mut a = App::new(None);
        let (m0, l0) = (a.libs.machines.list.len(), a.libs.tool_libs.libs.len());
        let old_tools = a.libs.tool_libs.current().tools.len();
        a.apply_setup(wiz(false, true));
        assert_eq!(a.libs.machines.list.len(), m0 + 1);
        assert_eq!(a.libs.tool_libs.libs.len(), l0 + 1);
        assert_eq!(
            a.libs.tool_libs.libs[0].tools.len(),
            old_tools,
            "the old library is untouched"
        );
        assert!(
            a.ui.imperial
                && a.libs
                    .tool_libs
                    .current()
                    .tools
                    .iter()
                    .any(|t| t.name.contains('″'))
        );
        assert!(a.doc.dirty());
    }
}

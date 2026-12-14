//! Text tool: click where the text starts, type it, pick a font and place it as cuttable outlines.
use crate::app::{App, Mode};
use crate::csd::ShowFollowing;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::linetext::line_text_loops;
use patiocnc_core::model::LoopData;
use patiocnc_core::shapes;
use patiocnc_core::text::{apply_affine, fit_affine, text_loops, Affine, Align, Flow, TextStyle};
use std::sync::Arc;

#[derive(Clone)]
pub struct FontEntry {
    pub label: String,
    /// None for the fonts built into the app (the label tells which one).
    id: Option<fontdb::ID>,
    /// A single-line (stroke) font built into the app: its id in `patiocnc_core::linetext`.
    line: Option<&'static str>,
}

/// The single-line fonts, first in the list.
fn line_entries() -> Vec<FontEntry> {
    patiocnc_core::linetext::fonts()
        .into_iter()
        .map(|(id, label)| FontEntry {
            label: label.into(),
            id: None,
            line: Some(id),
        })
        .collect()
}

pub struct TextTool {
    pub open: bool,
    pub focus: bool,
    /// Where the first line starts (baseline, left), mm.
    pub pos: Option<[f64; 2]>,
    pub content: String,
    pub size: f64,
    /// Space between letters and extra space at word gaps, as a percentage of the height; and whether the font's kerning pairs apply.
    pub letter_pct: f64,
    pub word_pct: f64,
    pub kerning: bool,
    pub align: Align,
    pub flow: Flow,
    /// Radius of the circle for the arc layouts, mm.
    pub radius: f64,
    pub arc_deg: f64,
    pub arc_in: bool,
    /// Along a shape: the outline of the shape (mm), and the distance from its edge to the letters.
    pub path: Vec<[f64; 2]>,
    pub gap: f64,
    /// Along a shape: round its outside instead of along the inside of its edge.
    pub outside: bool,
    /// Fit the text to a width: the height follows from it.
    pub fit_on: bool,
    pub fit_w: f64,
    fit_key: String,
    /// Offset of the shadow copy, mm; 0 and 0 means no shadow.
    pub shadow: [f64; 2],
    /// Which sections of the dialog are open (kept in the settings).
    pub sections: std::collections::BTreeSet<String>,
    /// The turn of the text, degrees counter-clockwise about its start point.
    pub angle: f64,
    /// What remains of the transform of text being edited after the turn and the size (a stretch or a flip); the identity for new text.
    pub rest: [f64; 4],
    /// The text group being edited (its letters are replaced when the text is updated), and the one waiting for the fonts to be listed.
    pub edit: Option<i64>,
    pub edit_req: Option<i64>,
    pub fonts: Vec<FontEntry>,
    pub sel: usize,
    /// The font was picked by the user, so a finished font search must not change it.
    picked: bool,
    filter: String,
    /// How many fonts were found on the computer (None while still looking).
    pub found: Option<usize>,
    pub preview: Vec<LoopData>,
    pub err: Option<String>,
    db: Option<Arc<fontdb::Database>>,
    job: Option<crate::jobs::Job<(Arc<fontdb::Database>, Vec<FontEntry>)>>,
    loading: bool,
    key: String,
    bytes_for: Option<usize>,
    /// Each font's name drawn in its own letters, made when its row first scrolls into view (None: the font cannot draw its name).
    previews: std::collections::HashMap<usize, Option<egui::TextureHandle>>,
    bytes: Option<(Vec<u8>, u32)>,
}

/// Width (points) a font name may take in the Font menu; longer names are drawn smaller to fit.
const NAME_W: f64 = 280.0;

fn builtin(name: &str) -> Option<Vec<u8>> {
    egui::FontDefinitions::default()
        .font_data
        .get(name)
        .map(|d| d.font.as_ref().as_ref().to_vec())
}

impl Default for TextTool {
    fn default() -> Self {
        let mut fonts = line_entries();
        let first_outline = fonts.len();
        fonts.extend([
            FontEntry {
                label: "Hack".into(),
                id: None,
                line: None,
            },
            FontEntry {
                label: "Ubuntu Light".into(),
                id: None,
                line: None,
            },
        ]);
        TextTool {
            open: false,
            focus: false,
            pos: None,
            content: String::new(),
            size: 10.0,
            letter_pct: 0.0,
            word_pct: 0.0,
            kerning: true,
            align: Align::Left,
            flow: Flow::Straight,
            radius: 60.0,
            arc_deg: 90.0,
            arc_in: false,
            path: vec![],
            gap: 6.0,
            outside: false,
            fit_on: false,
            fit_w: 100.0,
            fit_key: String::new(),
            shadow: [0.0, 0.0],
            sections: Default::default(),
            angle: 0.0,
            rest: [1.0, 0.0, 0.0, 1.0],
            edit: None,
            edit_req: None,
            fonts,
            sel: first_outline,
            picked: false,
            filter: String::new(),
            found: None,
            preview: vec![],
            err: None,
            db: None,
            job: None,
            loading: false,
            key: String::new(),
            bytes_for: None,
            bytes: None,
            previews: Default::default(),
        }
    }
}

impl TextTool {
    /// Starts listing the fonts installed on the computer (on a thread; it takes a moment).
    fn load(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.job = Some(crate::jobs::Job::spawn(ctx, "font-scan", || {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let mut v: Vec<FontEntry> = db
                .faces()
                .filter_map(|f| {
                    let fam = f.families.first()?.0.clone();
                    let mut label = fam;
                    match f.weight.0 {
                        0..=299 => label += " Light",
                        500..=599 => label += " Medium",
                        600..=699 => label += " SemiBold",
                        700..=799 => label += " Bold",
                        800..=u16::MAX => label += " Black",
                        _ => {}
                    }
                    if f.stretch != fontdb::Stretch::Normal {
                        label += " Condensed";
                    }
                    if f.style != fontdb::Style::Normal {
                        label += " Italic";
                    }
                    Some(FontEntry {
                        label,
                        id: Some(f.id),
                        line: None,
                    })
                })
                .collect();
            v.sort_by_key(|a| a.label.to_lowercase());
            v.dedup_by(|a, b| a.label == b.label);
            (Arc::new(db), v)
        }));
    }

    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.poll() {
            crate::jobs::Poll::Ready((db, list)) => {
                let current = self.fonts.get(self.sel).map(|f| f.label.clone());
                let first_time = !self.picked;
                self.found = Some(list.len());
                let mut all = list;
                for b in ["Ubuntu Light", "Hack"] {
                    all.push(FontEntry {
                        label: b.into(),
                        id: None,
                        line: None,
                    });
                }
                all.sort_by_key(|a| a.label.to_lowercase());
                let mut fonts = line_entries();
                let first_outline = fonts.len();
                fonts.extend(all);
                self.fonts = fonts;
                self.db = Some(db);
                self.job = None;
                // keep the chosen font; a fresh tool starts on a plain, sturdy sans if there is one
                let want = if first_time {
                    [
                        "DejaVu Sans",
                        "Liberation Sans",
                        "Arial",
                        "Noto Sans",
                        "Cantarell",
                    ]
                    .iter()
                    .find(|w| self.fonts.iter().any(|f| f.label == **w))
                    .map(|s| s.to_string())
                    .or(current)
                } else {
                    current
                };
                self.sel = want
                    .and_then(|w| self.fonts.iter().position(|f| f.label == w))
                    .unwrap_or(first_outline);
                self.key.clear();
                self.bytes_for = None;
                self.previews.clear();
            }
            crate::jobs::Poll::Lost => {
                self.job = None;
            }
            crate::jobs::Poll::Running => {}
        }
    }

    /// The font's name in its own letters as a white-on-clear texture, made once per font.
    fn name_preview(&mut self, ctx: &egui::Context, i: usize) -> Option<egui::TextureHandle> {
        if let Some(p) = self.previews.get(&i) {
            return p.clone();
        }
        let e = self.fonts.get(i)?.clone();
        // the stroke fonts have no outlines to draw their names with
        if e.line.is_some() {
            return None;
        }
        let ppp = ctx.pixels_per_point() as f64;
        let draw = |data: &[u8], idx: u32| {
            patiocnc_core::text::name_bitmap(
                data,
                idx,
                &e.label,
                17.0 * ppp,
                11.0 * ppp,
                (NAME_W * ppp) as usize,
                (30.0 * ppp) as usize,
            )
        };
        let bmp = match e.id {
            Some(id) => self
                .db
                .as_ref()
                .and_then(|d| d.with_face_data(id, |data, idx| draw(data, idx)).flatten()),
            None => builtin(if e.label == "Hack" {
                "Hack"
            } else {
                "Ubuntu-Light"
            })
            .and_then(|b| draw(&b, 0)),
        };
        let tex = bmp.map(|(w, h, a)| {
            // egui blends in gamma space, which makes thin strokes look heavy; thin the coverage a little to compensate
            let rgba: Vec<u8> = a
                .iter()
                .flat_map(|&v| [255, 255, 255, (255.0 * (v as f32 / 255.0).powf(1.5)) as u8])
                .collect();
            ctx.load_texture(
                format!("font_name_{i}"),
                egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba),
                egui::TextureOptions::LINEAR,
            )
        });
        // fonts still loading must not be remembered as failures
        if self.db.is_some() {
            self.previews.insert(i, tex.clone());
        }
        tex
    }

    /// The letters of `text` in the chosen font: None when the font cannot be loaded.
    fn loops(&mut self, text: &str, style: TextStyle) -> Option<Result<Vec<LoopData>, String>> {
        // along a shape: the text is set straight, then bent along the inside of the shape's edge
        if style.flow == Flow::Shape {
            let flat = TextStyle {
                flow: Flow::Straight,
                shadow: [0.0, 0.0],
                ..style
            };
            let r = if let Some(id) = self.fonts.get(self.sel).and_then(|f| f.line) {
                line_text_loops(id, text, flat, [0.0, 0.0], None)
            } else {
                let (data, idx) = self.font_bytes()?;
                text_loops(&data, idx, text, flat, [0.0, 0.0], None)
            };
            return Some(r.and_then(|l| {
                let mut out = patiocnc_core::text::along_shape(
                    &l,
                    &self.path,
                    style.size_mm,
                    style.radius_mm,
                    style.arc_deg,
                    style.arc_in,
                    self.outside,
                )?;
                if style.shadow != [0.0, 0.0] {
                    let (dx, dy) = (
                        (style.shadow[0] * shapes::S).round() as i64,
                        (style.shadow[1] * shapes::S).round() as i64,
                    );
                    let mut sh: Vec<LoopData> = out
                        .iter()
                        .map(|l| LoopData {
                            pts: l
                                .pts
                                .chunks(2)
                                .flat_map(|p| [p[0] + dx, p[1] + dy])
                                .collect(),
                            ..l.clone()
                        })
                        .collect();
                    sh.extend(out);
                    out = sh;
                }
                Ok(out)
            }));
        }
        if let Some(id) = self.fonts.get(self.sel).and_then(|f| f.line) {
            return Some(line_text_loops(id, text, style, [0.0, 0.0], None));
        }
        let (data, idx) = self.font_bytes()?;
        Some(text_loops(&data, idx, text, style, [0.0, 0.0], None))
    }

    /// Chooses the font with this label, if the list has it.
    pub fn select_font(&mut self, label: &str) -> bool {
        let Some(i) = self.fonts.iter().position(|f| f.label == label) else {
            return false;
        };
        self.sel = i;
        self.picked = true;
        true
    }

    /// Whether the chosen font draws single strokes (for a pen) rather than outlines.
    pub fn is_line_font(&self) -> bool {
        self.fonts.get(self.sel).is_some_and(|f| f.line.is_some())
    }

    fn font_bytes(&mut self) -> Option<(Vec<u8>, u32)> {
        if self.bytes_for != Some(self.sel) {
            let e = self.fonts.get(self.sel)?.clone();
            self.bytes = match e.id {
                Some(id) => self
                    .db
                    .as_ref()
                    .and_then(|d| d.with_face_data(id, |data, idx| (data.to_vec(), idx))),
                None => builtin(if e.label == "Hack" {
                    "Hack"
                } else {
                    "Ubuntu-Light"
                })
                .map(|b| (b, 0)),
            };
            self.bytes_for = Some(self.sel);
        }
        self.bytes.clone()
    }

    fn style(&self) -> TextStyle {
        TextStyle {
            size_mm: self.size,
            spacing_mm: self.size * self.letter_pct / 100.0,
            word_spacing_mm: self.size * self.word_pct / 100.0,
            kerning: self.kerning,
            align: self.align,
            flow: self.flow,
            radius_mm: if self.flow == Flow::Shape {
                self.gap
            } else {
                self.radius
            },
            arc_deg: self.arc_deg,
            arc_in: self.arc_in,
            shadow: self.shadow,
        }
    }

    /// With fit to width on, sets the height so the widest line is as wide as asked (width grows in step with the height).
    fn fit(&mut self) {
        if !self.fit_on || self.flow != Flow::Straight || self.content.trim().is_empty() {
            return;
        }
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{:?}",
            self.content,
            self.sel,
            self.letter_pct,
            self.word_pct,
            self.kerning,
            self.fit_w,
            self.align
        );
        if key == self.fit_key {
            return;
        }
        self.fit_key = key;
        let probe = TextStyle {
            size_mm: 10.0,
            spacing_mm: 10.0 * self.letter_pct / 100.0,
            word_spacing_mm: 10.0 * self.word_pct / 100.0,
            flow: Flow::Straight,
            align: Align::Left,
            shadow: [0.0, 0.0],
            ..self.style()
        };
        let content = self.content.clone();
        if let Some(b) = self
            .loops(&content, probe)
            .and_then(|r| r.ok())
            .and_then(|l| shapes::bbox_many(l.iter()))
        {
            let w = b[2] - b[0];
            if w > 1e-6 && self.fit_w > 0.0 {
                self.size = (self.fit_w * 10.0 / w).clamp(0.5, 500.0);
            }
        }
    }

    fn refresh(&mut self) {
        self.fit();
        let key = format!(
            "{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}|{:?}|{:?}|{}|{:?}|{}|{}|{}|{}|{:?}|{:?}|{}",
            self.content,
            self.sel,
            self.size,
            self.letter_pct,
            self.word_pct,
            self.kerning,
            self.align,
            self.pos,
            self.angle,
            self.rest,
            self.flow,
            self.radius,
            self.shadow,
            self.arc_deg,
            self.arc_in,
            self.fit_on,
            self.gap,
            self.path.len(),
            self.path.first().zip(self.path.get(self.path.len() / 2)),
            self.outside
        );
        if key == self.key {
            return;
        }
        self.key = key;
        self.preview.clear();
        self.err = None;
        // along a shape the place comes from the shape, so no click is needed
        let Some(pos) = self
            .pos
            .or((self.flow == Flow::Shape).then_some([0.0, 0.0]))
        else {
            return;
        };
        if self.content.trim().is_empty() {
            return;
        }
        let (content, style) = (self.content.clone(), self.style());
        match self.loops(&content, style) {
            None => self.err = Some(tr("This font could not be loaded.").into()),
            Some(r) => match r {
                Ok(mut l) => {
                    if l.is_empty() {
                        self.err = Some(tr("This font has none of those letters.").into());
                    }
                    // set at the origin, then turned and moved: the same steps the editor takes back later
                    // (along a shape the letters are already where they belong: no move or turn)
                    if self.flow != Flow::Shape {
                        apply_affine(
                            &mut l,
                            &Affine::compose(self.angle.to_radians(), self.rest, pos),
                        );
                    }
                    self.preview = l;
                    // text longer than the circle would run into its own start
                    if self.flow == Flow::Arc && self.err.is_none() {
                        let flat = TextStyle {
                            flow: Flow::Straight,
                            align: Align::Left,
                            shadow: [0.0, 0.0],
                            ..self.style()
                        };
                        if let Some(b) = self
                            .loops(&content, flat)
                            .and_then(|r| r.ok())
                            .and_then(|f| shapes::bbox_many(f.iter()))
                        {
                            let circle = std::f64::consts::TAU * self.radius.max(self.size);
                            if b[2] - b[0] > circle {
                                self.err = Some(tr_f("The text is {len} mm long but the circle is only {round} mm round: the letters will overlap. Use a bigger radius or less text.", &[("len", &format!("{:.0}", b[2] - b[0])), ("round", &format!("{:.0}", circle))]));
                            }
                        }
                    }
                }
                Err(e) => self.err = Some(e),
            },
        }
    }
}

/// The outline of the shape with id `id` as a path to set text along: one closed outline that is not a point or a letter.
pub fn shape_path(d: &patiocnc_core::ProjectData, id: impl TryInto<u64>) -> Option<Vec<[f64; 2]>> {
    let id = id.try_into().ok()?;
    let l = d.loops.iter().find(|l| l.id.get() == id)?;
    if !l.closed()
        || shapes::is_point(l)
        || l.grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()))
    {
        return None;
    }
    Some(
        l.pts
            .chunks_exact(2)
            .map(|p| [p[0] as f64 / shapes::S, p[1] as f64 / shapes::S])
            .collect(),
    )
}

/// Adds the previewed text to the drawing, in no operation, and selects it. The shapes form a group that
/// remembers the settings, so the text can be edited later; when a text is being edited its letters are replaced.
pub fn place(app: &mut App) {
    app.tools.text.key.clear();
    app.tools.text.refresh();
    let mut loops = std::mem::take(&mut app.tools.text.preview);
    if loops.is_empty() {
        return;
    }
    let t = &app.tools.text;
    let spec = patiocnc_core::model::TextSpec {
        content: t.content.clone(),
        font: t
            .fonts
            .get(t.sel)
            .map(|f| f.label.clone())
            .unwrap_or_default(),
        size: t.size,
        spacing: t.size * t.letter_pct / 100.0,
        word_spacing: t.size * t.word_pct / 100.0,
        kerning: t.kerning,
        align: t.align,
        flow: t.flow,
        radius: if t.flow == Flow::Shape {
            t.gap
        } else {
            t.radius
        },
        arc_deg: t.arc_deg,
        arc_in: t.arc_in,
        fit_width: if t.fit_on && t.flow == Flow::Straight {
            t.fit_w
        } else {
            0.0
        },
        shadow: t.shadow,
        path: if t.flow == Flow::Shape {
            t.path.clone()
        } else {
            vec![]
        },
        outside: t.flow == Flow::Shape && t.outside,
    };
    let first = t
        .content
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(24)
        .collect::<String>();
    let name = format!("Text: {first}");
    let edit_gid = app.tools.text.edit;
    let layer = app.new_shape_layer();
    let new_sel: std::collections::BTreeSet<u64> =
        app.edit(Some(patiocnc_core::i18n::tr("Place text")), |d| {
            if let Some(gid) = edit_gid {
                let old: Vec<usize> = d
                    .loops
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.grp == Some(gid))
                    .map(|(i, _)| i)
                    .collect();
                let first_ops = old
                    .first()
                    .map(|&i| d.loops[i].ops.clone())
                    .unwrap_or_default();
                let same = old.len() == loops.len();
                for (k, l) in loops.iter_mut().enumerate() {
                    l.grp = Some(gid);
                    l.ops = if same {
                        d.loops[old[k]].ops.clone()
                    } else {
                        first_ops.clone()
                    };
                }
                let sel = if same {
                    // the same number of letters: they take each other's place, keeping their ids, so tabs and order stay as they are
                    for (k, mut l) in loops.into_iter().enumerate() {
                        l.id = d.loops[old[k]].id;
                        d.loops[old[k]] = l;
                    }
                    patiocnc_core::ids::normalize(d);
                    old.iter()
                        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                        .map(|id| id.get())
                        .collect()
                } else {
                    let gone: Vec<u64> = old
                        .iter()
                        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
                        .map(|id| id.get())
                        .collect();
                    shapes::tabs_drop(&mut d.ops, &gone);
                    for &i in old.iter().rev() {
                        d.loops.remove(i);
                    }
                    let start = d.loops.len();
                    shapes::with_fresh_ids(d, |d| d.loops.extend(loops));
                    (start..d.loops.len())
                        .filter_map(|i| d.loops.get(i).map(|l| l.id))
                        .map(|id| id.get())
                        .collect()
                };
                if let Some(g) = d.groups.iter_mut().find(|g| g.id == gid) {
                    g.text = Some(spec);
                    g.name = name;
                }
                sel
            } else {
                let gid = d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
                d.groups.push(patiocnc_core::model::ShapeGroup {
                    id: gid,
                    name,
                    locked: false,
                    linked: None,
                    text: Some(spec),
                });
                for l in &mut loops {
                    l.set_operation(None);
                    l.grp = Some(gid);
                    l.lay = layer;
                }
                let start = d.loops.len();
                shapes::with_fresh_ids(d, |d| d.loops.extend(loops));
                (start..d.loops.len())
                    .filter_map(|i| d.loops.get(i).map(|l| l.id))
                    .map(|id| id.get())
                    .collect()
            }
        });
    app.doc.set_selection(new_sel);
    app.tools.text.open = false;
    app.tools.text.content.clear();
    app.tools.text.key.clear();
    app.tools.text.edit = None;
    app.tools.text.angle = 0.0;
    app.tools.text.rest = [1.0, 0.0, 0.0, 1.0];
    app.canvas.mode = Mode::Select;
}

impl App {
    /// Opens the Text window on a placed text, to change its words, font, size or place. The window fills in
    /// once the fonts are listed.
    pub fn edit_text(&mut self, gid: i64) {
        if self
            .doc
            .data()
            .groups
            .iter()
            .all(|g| g.id != gid || g.text.is_none())
        {
            return;
        }
        self.canvas.mode = Mode::Text;
        self.tools.text.open = true;
        self.tools.text.edit_req = Some(gid);
        self.tools.text.edit = None;
        self.tools.text.preview.clear();
        self.tools.text.key.clear();
    }

    /// Whether shape `i` is drawn faded because a preview stands in for it: a tool's ghost replaces it, or it is a letter of the text being edited
    /// while the preview of the new settings shows.
    pub fn dimmed_by_preview(&self, i: usize) -> bool {
        if self.canvas.ghost.hide.contains(&i) {
            return true;
        }
        match (
            self.tools.text.open,
            self.tools.text.edit,
            self.doc.data().loops.get(i),
        ) {
            (true, Some(gid), Some(l)) => l.grp == Some(gid) && !self.tools.text.preview.is_empty(),
            _ => false,
        }
    }

    /// Drops the link to the settings: the letters stay as they are, as plain outlines.
    pub fn text_to_outlines(&mut self, gid: i64) {
        self.edit(
            Some(patiocnc_core::i18n::tr("Convert text to outlines")),
            |d| {
                for l in d.loops.iter_mut().filter(|l| l.grp == Some(gid)) {
                    l.grp = None;
                }
                d.groups.retain(|g| g.id != gid);
            },
        );
    }

    /// Everything that is selected together with the shape with id `i`: all the letters of a placed text, and all the shapes of a group
    /// made with Edit > Group (and so on, when a text is part of a group or a group holds a text). Just `i` for any other shape.
    pub fn text_siblings(&self, id: u64) -> Vec<u64> {
        self.doc.text_siblings(id)
    }

    /// Edit > Group: the selected shapes (a placed text counts as one) become one group.
    /// When the selection spans multiple layers, opens the destination-layer prompt rather than silently moving shapes.
    pub fn group_selection(&mut self) {
        if !patiocnc_core::selection::can_group(self.doc.data(), self.doc.selection()) {
            return;
        }
        let sel = self.doc.selection().clone();
        let layers = patiocnc_core::selection::group_layers(self.doc.data(), &sel);
        if layers.len() > 1 {
            let active = self.doc.data().active_layer;
            let target = if layers.contains(&active) {
                active
            } else {
                layers
                    .first()
                    .copied()
                    .unwrap_or(patiocnc_core::ids::LayerId::FIRST)
            };
            self.ui.group_ask = Some(crate::groupask::GroupAsk {
                shapes: sel,
                target,
            });
            return;
        }
        if let Some(sel) = self.edit(None, |d| patiocnc_core::selection::group(d, &sel)) {
            self.doc.set_selection(sel);
        }
    }

    /// Edit > Ungroup: the groups in the selection fall apart; the shapes stay selected.
    pub fn ungroup_selection(&mut self) {
        if !self.sel_in_group() {
            return;
        }
        let sel = self.doc.selection().clone();
        self.edit(None, |d| patiocnc_core::selection::ungroup(d, &sel));
    }

    /// The selection is exactly one group already, so grouping it again would change nothing.
    pub fn group_is_whole_selection(&self) -> bool {
        patiocnc_core::selection::is_whole_group(self.doc.data(), self.doc.selection())
    }

    pub fn sel_in_group(&self) -> bool {
        patiocnc_core::selection::in_group(self.doc.data(), self.doc.selection())
    }

    pub fn expand_text_selection(&mut self) {
        let seed: Vec<u64> = self.doc.selection().iter().copied().collect();
        let all = self.doc.unit_of(&seed);
        self.doc.sel_mut().extend(all);
    }

    /// The group of the letters when the selection is one placed text (or part of it).
    pub fn selected_text(&self) -> Option<i64> {
        if self.doc.selection().is_empty() {
            return None;
        }
        let d = self.doc.data();
        let mut gid = None;
        let mut matched = 0usize;
        for l in &d.loops {
            if !self.doc.selection().contains(&l.id.get()) {
                continue;
            }
            matched += 1;
            let g = l.grp?;
            if *gid.get_or_insert(g) != g {
                return None;
            }
        }
        if matched != self.doc.selection().len() {
            return None;
        }
        let g = gid?;
        d.groups
            .iter()
            .find(|x| x.id == g)
            .and_then(|x| x.text.as_ref())
            .map(|_| g)
    }
}

/// Fills the window from a placed text: its settings, with the move, turn and size it has had since.
/// `false` while the fonts are still being listed.
fn begin_edit(app: &mut App, gid: i64) -> bool {
    let Some(spec) = app
        .doc
        .data()
        .groups
        .iter()
        .find(|g| g.id == gid)
        .and_then(|g| g.text.clone())
    else {
        return true;
    };
    let Some(idx) = app
        .tools
        .text
        .fonts
        .iter()
        .position(|f| f.label == spec.font)
    else {
        if app.tools.text.found.is_none() {
            return false;
        }
        let msg = tr_f("The font \"{font}\" is not on this computer, so this text cannot be edited here. You can still convert it to outlines.", &[("font", &spec.font)]);
        app.ui
            .notes
            .push((crate::app::NoteUntil::NotText(gid), msg.clone()));
        app.say(crate::app::Level::Warning, msg);
        app.tools.text.open = false;
        app.canvas.mode = Mode::Select;
        return true;
    };
    app.tools.text.sel = idx;
    app.tools.text.picked = true;
    app.tools.text.bytes_for = None;
    app.tools.text.path = spec.path.clone();
    app.tools.text.outside = spec.outside;
    let style = TextStyle {
        size_mm: spec.size,
        spacing_mm: spec.spacing,
        word_spacing_mm: spec.word_spacing,
        kerning: spec.kerning,
        align: spec.align,
        flow: spec.flow,
        radius_mm: spec.radius,
        arc_deg: spec.arc_deg,
        arc_in: spec.arc_in,
        shadow: spec.shadow,
    };
    let g0 = app
        .tools
        .text
        .loops(&spec.content, style)
        .and_then(|r| r.ok())
        .unwrap_or_default();
    let now: Vec<&LoopData> = app
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| l.grp == Some(gid))
        .collect();
    let fit = fit_affine(&g0, &now).filter(|(_, res)| *res < 0.02);
    let Some((af, _)) = fit else {
        // the letters were edited point by point (or the font draws them differently now): they stay as outlines
        app.text_to_outlines(gid);
        app.say(crate::app::Level::Info, tr("These letters were edited as shapes, so they can no longer be edited as text. They are plain outlines now.").into());
        app.tools.text.open = false;
        app.canvas.mode = Mode::Select;
        return true;
    };
    let (s, turn, rest) = af.decompose();
    let t = &mut app.tools.text;
    t.content = spec.content;
    t.size = spec.size * s;
    t.letter_pct = if spec.size > 0.0 {
        spec.spacing / spec.size * 100.0
    } else {
        0.0
    };
    t.word_pct = if spec.size > 0.0 {
        spec.word_spacing / spec.size * 100.0
    } else {
        0.0
    };
    t.kerning = spec.kerning;
    t.align = spec.align;
    // the two old circle choices are just arcs at the top and at the bottom
    (t.flow, t.arc_deg, t.arc_in) = match spec.flow {
        Flow::ArcTop => (Flow::Arc, 90.0, false),
        Flow::ArcBottom => (Flow::Arc, 270.0, true),
        f => (f, spec.arc_deg, spec.arc_in),
    };
    if spec.flow == Flow::Shape {
        t.gap = spec.radius * s;
    } else {
        t.radius = spec.radius * s;
    }
    t.fit_on = spec.fit_width > 0.0 && spec.flow == Flow::Straight;
    if t.fit_on {
        t.fit_w = spec.fit_width * s;
    }
    t.fit_key.clear();
    t.shadow = [spec.shadow[0] * s, spec.shadow[1] * s];
    t.angle = turn.to_degrees();
    t.rest = rest;
    t.pos = Some(af.t);
    t.edit = Some(gid);
    t.key.clear();
    true
}

/// A folding section: a header with a chevron, the title and, in grey at the right, what it is set to. `open` holds the names of the
/// sections left open (kept between sessions in the settings).
fn section(
    ui: &mut egui::Ui,
    open: &mut std::collections::BTreeSet<String>,
    key: &str,
    title: &str,
    summary: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(2.0);
    ui.separator();
    let is_open = open.contains(key);
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Sense::click(),
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(0.0, 2.0)),
            crate::theme::radius::M,
            ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.5),
        );
    }
    let ink = ui.visuals().text_color();
    crate::icons::paint_icon(
        ui.painter(),
        if is_open {
            crate::icons::Icon::ChevD
        } else {
            crate::icons::Icon::ChevR
        },
        egui::pos2(rect.min.x + 12.0, rect.center().y),
        ink,
        crate::theme::icon::SMALL,
    );
    let g = ui.painter().layout_no_wrap(
        title.to_string(),
        egui::TextStyle::Body.resolve(ui.style()),
        ink,
    );
    let tw = g.size().x;
    ui.painter().galley(
        egui::pos2(rect.min.x + 26.0, rect.center().y - g.size().y / 2.0),
        g,
        ink,
    );
    // the summary is shown only if there is room beside the title
    let room = rect.width() - 26.0 - tw - 16.0;
    let gs = ui.painter().layout_no_wrap(
        summary.to_string(),
        egui::TextStyle::Small.resolve(ui.style()),
        ui.visuals().weak_text_color(),
    );
    if gs.size().x <= room {
        ui.painter().galley(
            egui::pos2(
                rect.max.x - 8.0 - gs.size().x,
                rect.center().y - gs.size().y / 2.0,
            ),
            gs,
            ui.visuals().weak_text_color(),
        );
    }
    if resp.clicked() {
        if is_open {
            open.remove(key);
        } else {
            open.insert(key.to_string());
        }
    }
    if is_open {
        ui.add_space(4.0);
        body(ui);
        ui.add_space(4.0);
    }
}

/// What the "?" in the header says: what the tool does, and which fonts it found.
fn help_text(ui: &mut egui::Ui, editing: bool, found: Option<usize>) {
    if editing {
        ui.label(tr(
            "The letters are set again from these settings, where the text is now.",
        ));
    } else {
        ui.label(tr("Letters become outlines (holes in A, O, B… are cut out). The text stays editable: double-click it later."));
        ui.add_space(4.0);
        ui.label(tr(
            "Click the drawing, or open Position and type X and Y, to move it.",
        ));
    }
    ui.add_space(4.0);
    ui.weak(match found {
        None => tr("Looking for the fonts installed on this computer…").to_string(),
        Some(n) => tr_n(
            n as u64,
            "{n} font found on this computer, plus Hack and Ubuntu Light.",
            "{n} fonts found on this computer, plus Hack and Ubuntu Light.",
        ),
    });
}

pub fn dialog(ctx: &egui::Context, app: &mut App) {
    if app.canvas.mode != Mode::Text {
        app.tools.text.open = false;
    }
    if !app.tools.text.open {
        return;
    }
    app.tools.text.poll();
    if app.tools.text.db.is_none() {
        app.tools.text.load(ctx);
    }
    if let Some(gid) = app.tools.text.edit_req {
        if begin_edit(app, gid) {
            app.tools.text.edit_req = None;
            // PATIOCNC_EDIT_SIZE=mm: the height is changed as editing starts, so the preview differs from the text (for screenshots)
            if let Some(h) = std::env::var("PATIOCNC_EDIT_SIZE")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
            {
                app.tools.text.size = h;
            }
        } else {
            return;
        }
        if !app.tools.text.open {
            return;
        }
    }
    // text starts at the XY zero until a position is clicked or typed
    if app.tools.text.pos.is_none() {
        let (zx, zy) = app.doc.data().stock.work_zero_xy();
        app.tools.text.pos = Some([zx, zy]);
    }
    app.tools.text.refresh();
    let stock = app.doc.data().stock.clone();
    let (mut do_place, mut cancel) = (false, false);
    let editing = app.tools.text.edit.is_some();
    // along a shape: the shape selected in the drawing (one closed outline that is not a letter) can be taken as the one to follow
    let pick_shape: Option<Vec<[f64; 2]>> = {
        let mut it = app.doc.selection().iter();
        match (it.next(), it.next()) {
            (Some(&id), None) => app
                .doc
                .data()
                .loops
                .iter()
                .position(|l| l.id.get() == id)
                .and_then(|i| shape_path(app.doc.data(), i)),
            _ => None,
        }
    };
    egui::Window::new("Text").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Text", crate::csd::anchor(app))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(376.0));
        let found = app.tools.text.found;
        if crate::csd::dialog_header_help(ui, if editing { tr("Edit text") } else { tr("Text") }, true, |ui| help_text(ui, editing, found)) { cancel = true; }
        crate::csd::scroll(ui, 96.0, |ui| {
        let t = &mut app.tools.text;
        let te = crate::theme::components::field(ui, egui::TextEdit::multiline(&mut t.content).desired_rows(3).desired_width(f32::INFINITY).hint_text(tr("Type your text")));
        if t.focus { te.request_focus(); t.focus = false; }
        ui.add_space(6.0);
        let (zx, zy) = stock.work_zero_xy();
        // one label column width for the whole dialog, so every field lines up whichever section it is in
        let lw = [tr("Font"), tr("Height"), tr("Align"), tr("Letters"), tr("Words"), tr("Layout"), tr("Width"), tr("Radius"), tr("Position"), tr("Start"), tr("Angle"), tr("Shadow")].iter().map(|s| crate::panels::tw(ui, s)).fold(0.0_f32, f32::max);
        // the things set every time stay in view: font, height, alignment
        egui::Grid::new("text_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            crate::toolmgr::rlabel(ui, lw, tr("Font"));
            let cur = t.fonts.get(t.sel).map(|f| f.label.clone()).unwrap_or_default();
            // a long name is shortened, so the box keeps its width
            let cur = crate::widgets::combo_elide(ui, &cur, 190.0);
            let mut keep = false;
            // PATIOCNC_FONT_LIST[=text]: the font list stays open, filtered by the text (for screenshots)
            if let Ok(q) = std::env::var("PATIOCNC_FONT_LIST") { if t.filter.is_empty() && q != "1" { t.filter = q; } crate::widgets::reopen_combo(ui, "text_font"); }
            egui::ComboBox::from_id_salt("text_font").width(190.0).height(400.0).selected_text(cur).show_ui(ui, |ui| {
                let mut picked = false;
                ui.set_min_width(NAME_W as f32 + 40.0);
                crate::theme::components::field(ui, egui::TextEdit::singleline(&mut t.filter).hint_text(tr("Search fonts")).desired_width(f32::INFINITY));
                ui.add_space(2.0);
                let q = t.filter.to_lowercase();
                egui::ScrollArea::vertical().max_height(340.0).show_following(ui, |ui| {
                    let mut any = false;
                    for i in 0..t.fonts.len() {
                        if !q.is_empty() && !t.fonts[i].label.to_lowercase().contains(&q) { continue; }
                        any = true;
                        let label = t.fonts[i].label.clone();
                        // a row as tall as the preview: the name in the font's own letters, or in the plain one when it cannot draw it
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
                        if ui.is_rect_visible(rect) {
                            let v = ui.style().interact_selectable(&resp, t.sel == i);
                            if t.sel == i || resp.hovered() { ui.painter().rect(rect, v.corner_radius, if t.sel == i { ui.visuals().selection.bg_fill } else { v.weak_bg_fill }, egui::Stroke::NONE, egui::StrokeKind::Middle); }
                            let col = if t.sel == i { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() };
                            // whatever is drawn stays inside the row, beside the scroll bar
                            let row = rect.shrink2(egui::vec2(0.0, 0.0)).with_max_x(rect.max.x - 14.0);
                            let painter = ui.painter().with_clip_rect(row.intersect(ui.clip_rect()));
                            match t.name_preview(ui.ctx(), i) {
                                Some(tex) => {
                                    let ppp = ui.ctx().pixels_per_point();
                                    let sz = tex.resolution_vec2() / ppp;
                                    let r = egui::Rect::from_min_size(egui::pos2(rect.min.x + 6.0, rect.center().y - sz.y / 2.0), sz);
                                    painter.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), col);
                                }
                                None => { painter.text(egui::pos2(rect.min.x + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, crate::widgets::elide_text(ui, &label, row.width() - 12.0), egui::TextStyle::Button.resolve(ui.style()), col); }
                            }
                        }
                        if resp.clicked() { t.sel = i; t.picked = true; picked = true; }
                        resp.tip(&label);
                    }
                    if !any { ui.weak(tr("No font matches.")); }
                });
                if picked { ui.close(); }
                // a click on the search box or beside the list leaves the menu open
                else if crate::widgets::click_inside_popup(ui) { keep = true; }
            });
            if keep { crate::widgets::reopen_combo(ui, "text_font"); }
            ui.end_row();
            crate::toolmgr::rlabel(ui, lw, tr("Height"));
            ui.horizontal(|ui| {
                let fitted = t.fit_on && t.flow == Flow::Straight;
                crate::widgets::why_ui(ui.add_enabled_ui(!fitted, |ui| { crate::widgets::len(ui, [60.0, 24.0], &mut t.size, 0.5, 500.0, 0.1, 2, ""); }), fitted.then(|| tr("The size follows the width while Fit to width is on")));
                ui.weak(format!("{}{}", crate::widgets::len_unit(ui), if fitted { tr(", from the width") } else { tr(", capital letters") }));
            });
            ui.end_row();
            crate::toolmgr::rlabel(ui, lw, tr("Align"));
            {
                const ALIGNS: [Align; 3] = [Align::Left, Align::Center, Align::Right];
                let cur = ALIGNS.iter().position(|a| *a == t.align).unwrap_or(0);
                let (c, _) = crate::zoomcard::seg3(ui, [tr("Left"), tr("Centre"), tr("Right")], [tr("Lines start at the left edge"), tr("Lines are centred"), tr("Lines end at the right edge")], cur);
                if let Some(i) = c { t.align = ALIGNS[i]; }
            }
            ui.end_row();
        });

        // the rest folds away; each header says in grey what it is set to, and stays open or shut as the user left it
        let grid = |id: &'static str| egui::Grid::new(id).num_columns(2).spacing([10.0, 8.0]);
        let line_font = t.is_line_font();
        let sum_spacing = if line_font { tr_f("letters {l} · words {w}", &[("l", &crate::panels::fmt_num(t.letter_pct)), ("w", &crate::panels::fmt_num(t.word_pct))]) }
        else if t.kerning { tr_f("kerning on · letters {l} · words {w}", &[("l", &crate::panels::fmt_num(t.letter_pct)), ("w", &crate::panels::fmt_num(t.word_pct))]) }
        else { tr_f("kerning off · letters {l} · words {w}", &[("l", &crate::panels::fmt_num(t.letter_pct)), ("w", &crate::panels::fmt_num(t.word_pct))]) };
        section(ui, &mut t.sections, "spacing", tr("Spacing"), &sum_spacing, |ui| {
            crate::widgets::why_ui(ui.add_enabled_ui(!line_font, |ui| crate::widgets::check(ui, &mut t.kerning, tr("Kerning"))), line_font.then(|| tr("This single-line font has no kerning information"))).inner.tip(tr("Move pairs of letters like AV, To or Ty together or apart the way the font says (not every font has the information)"));
            ui.add_space(4.0);
            grid("text_spacing").show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Letters"));
                ui.horizontal(|ui| { crate::widgets::num(ui, [60.0, 24.0], &mut t.letter_pct, -30.0, 300.0, 0.5, 1, ""); ui.weak(tr("% of the height")); });
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Words"));
                ui.horizontal(|ui| { crate::widgets::num(ui, [60.0, 24.0], &mut t.word_pct, -100.0, 500.0, 1.0, 1, ""); ui.weak(tr("% of the height, at the gaps")); });
                ui.end_row();
            });
        });
        let sum_layout = match t.flow {
            Flow::Straight if t.fit_on => tr_f("straight · {w} wide", &[("w", &crate::widgets::fmt_len(ui, t.fit_w))]),
            Flow::Straight => tr("straight").to_string(),
            Flow::Vertical => tr("stacked").to_string(),
            Flow::Shape => tr_f("along a shape · {deg}°", &[("deg", &crate::panels::fmt_num(t.arc_deg))]),
            _ => tr_f("arc, r {r} · {deg}°", &[("r", &crate::panels::fmt_num(t.radius)), ("deg", &crate::panels::fmt_num(t.arc_deg))]),
        };
        section(ui, &mut t.sections, "layout", tr("Layout"), &sum_layout, |ui| {
            grid("text_layout").show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Layout"));
                let flow_resp = egui::ComboBox::from_id_salt("text_flow").width(crate::widgets::combo_fit(ui, &[tr("Straight"), tr("Along an arc"), tr("Along a shape"), tr("Stacked, top to bottom")]).max(190.0)).selected_text(match t.flow {
                    Flow::Straight => tr("Straight"), Flow::Vertical => tr("Stacked, top to bottom"), Flow::Shape => tr("Along a shape"), _ => tr("Along an arc"),
                }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut t.flow, Flow::Straight, tr("Straight"));
                    ui.selectable_value(&mut t.flow, Flow::Arc, tr("Along an arc"));
                    ui.selectable_value(&mut t.flow, Flow::Shape, tr("Along a shape"));
                    ui.selectable_value(&mut t.flow, Flow::Vertical, tr("Stacked, top to bottom"));
                }).response;
                if !crate::widgets::any_popup_open(ui.ctx()) { flow_resp.tip(tr("Along an arc: Start is where the text touches the circle, and Align says which part of the text sits there. Along a shape: the letters follow the inside of the edge of a shape you select, such as an oval")); }
                ui.end_row();
                if t.flow == Flow::Straight {
                    crate::toolmgr::rlabel(ui, lw, tr("Width"));
                    ui.horizontal(|ui| {
                        crate::widgets::check(ui, &mut t.fit_on, tr("Fit to"));
                        crate::widgets::why_ui(ui.add_enabled_ui(t.fit_on, |ui| { crate::widgets::len(ui, [60.0, 24.0], &mut t.fit_w, 1.0, 5000.0, 1.0, 1, ""); }), (!t.fit_on).then(|| tr("Turn on Fit to width first")));
                        ui.weak(crate::widgets::len_unit(ui));
                    }).response.tip(tr("Sets the height so the longest line is exactly this wide"));
                    ui.end_row();
                }
                if t.flow == Flow::Shape {
                    crate::toolmgr::rlabel(ui, lw, tr("Shape"));
                    ui.horizontal(|ui| {
                        let b = ui.add_enabled(pick_shape.is_some(), egui::Button::new(tr("Use the selected shape"))).on_disabled_hover_text(tr("Select a closed shape in the drawing first")).on_hover_text(tr("Click a closed shape in the drawing (an oval, a rounded rectangle, any outline), or select it and press this: the text follows its edge, on the side chosen below. It is taken as it is now: if the shape changes, press again"));
                        if b.clicked() { if let Some(p) = &pick_shape { t.path = p.clone(); } }
                        ui.weak(if t.path.len() >= 3 { tr("set") } else { tr("none yet") });
                    });
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Side"));
                    ui.horizontal(|ui| {
                        let (c, _) = crate::zoomcard::seg2(ui, [tr("Inside"), tr("Outside")], [tr("The text follows the inside of the shape's edge"), tr("The text goes round the outside of the shape")], t.outside as usize);
                        if let Some(i) = c { t.outside = i == 1; }
                    });
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Distance"));
                    ui.horizontal(|ui| { crate::widgets::len(ui, [60.0, 24.0], &mut t.gap, 0.0, 1000.0, 0.5, 2, ""); ui.weak(tr_f("{unit}, from the edge to the letters", &[("unit", &crate::widgets::len_unit(ui))])); });
                    ui.end_row();
                }
                if t.flow == Flow::Arc || t.flow == Flow::Shape {
                    if t.flow == Flow::Arc {
                    crate::toolmgr::rlabel(ui, lw, tr("Radius"));
                    ui.horizontal(|ui| { crate::widgets::len(ui, [60.0, 24.0], &mut t.radius, 5.0, 5000.0, 0.5, 2, ""); ui.weak(tr_f("{unit}, of the baseline", &[("unit", &crate::widgets::len_unit(ui))])); });
                    ui.end_row();
                    }
                    crate::toolmgr::rlabel(ui, lw, tr("Position"));
                    ui.horizontal(|ui| {
                        crate::widgets::num_kind(ui, [60.0, 24.0], &mut t.arc_deg, -360.0, 720.0, 1.0, 1, "", crate::widgets::NumberKind::Angle);
                        ui.weak(tr("° (90 top, 270 bottom)"));
                    }).response.tip(tr("Where the text sits round the circle: 0 is the right, 90 the top, 180 the left, 270 the bottom"));
                    ui.end_row();
                    crate::toolmgr::rlabel(ui, lw, tr("Letters"));
                    ui.horizontal(|ui| {
                        let (c, _) = crate::zoomcard::seg2(ui, [tr("Face outwards"), tr("Face the centre")], ["", ""], t.arc_in as usize);
                        if let Some(i) = c { t.arc_in = i == 1; }
                    });
                    ui.end_row();
                }
            });
        });
        let p0 = t.pos.unwrap_or([zx, zy]);
        let sum_pos = format!("X {} · Y {} · {}°", crate::panels::fmt_num(p0[0] - zx), crate::panels::fmt_num(p0[1] - zy), crate::panels::fmt_num(t.angle));
        if t.flow != Flow::Shape {
        section(ui, &mut t.sections, "position", tr("Position"), &sum_pos, |ui| {
            grid("text_position").show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Start"));
                ui.horizontal(|ui| {
                    // where the first line begins (left end of its baseline), from the XY zero like the rulers
                    let p = t.pos.unwrap_or([zx, zy]);
                    let (mut x, mut y) = (p[0] - zx, p[1] - zy);
                    ui.label("X");
                    let cx = crate::widgets::len(ui, [64.0, 24.0], &mut x, -100000.0, 100000.0, 0.5, 2, "").changed();
                    ui.add_space(4.0);
                    ui.label("Y");
                    let cy = crate::widgets::len(ui, [64.0, 24.0], &mut y, -100000.0, 100000.0, 0.5, 2, "").changed();
                    ui.weak(crate::widgets::len_unit(ui));
                    if cx || cy { t.pos = Some([x + zx, y + zy]); }
                });
                ui.end_row();
                crate::toolmgr::rlabel(ui, lw, tr("Angle"));
                ui.horizontal(|ui| { crate::widgets::num_kind(ui, [60.0, 24.0], &mut t.angle, -360.0, 360.0, 1.0, 1, "", crate::widgets::NumberKind::Angle); ui.weak(tr("degrees, counter-clockwise")); });
                ui.end_row();
            });
        });
        }
        let sum_shadow = if t.shadow == [0.0, 0.0] { tr("none").to_string() } else { format!("X {} · Y {}", crate::widgets::fmt_len(ui, t.shadow[0]), crate::widgets::fmt_len(ui, t.shadow[1])) };
        section(ui, &mut t.sections, "shadow", tr("Shadow"), &sum_shadow, |ui| {
            grid("text_shadow").show(ui, |ui| {
                crate::toolmgr::rlabel(ui, lw, tr("Shadow"));
                ui.horizontal(|ui| {
                    ui.label("X");
                    crate::widgets::len(ui, [50.0, 24.0], &mut t.shadow[0], -100.0, 100.0, 0.1, 2, "");
                    ui.add_space(4.0);
                    ui.label("Y");
                    crate::widgets::len(ui, [50.0, 24.0], &mut t.shadow[1], -100.0, 100.0, 0.1, 2, "");
                    ui.weak(tr_f("{unit}; 0 and 0 = none", &[("unit", &crate::widgets::len_unit(ui))]));
                }).response.tip(tr("A second copy of the letters, moved by this much. Give it an operation of its own (for example a shallower V-carve) to cut a drop shadow"));
                ui.end_row();
            });
        });
        if let Some(e) = &t.err { ui.add_space(4.0); ui.colored_label(ui.visuals().warn_fg_color, e); }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!t.preview.is_empty(), egui::Button::new(if editing { tr("Update") } else { tr("Place") })).on_disabled_hover_text(tr("Type some text first")).clicked() { do_place = true; }
            if ui.button(tr("Cancel")).clicked() { cancel = true; }
        });
        });
    }));
    if do_place {
        place(app);
    }
    if cancel {
        app.tools.text.open = false;
        app.tools.text.edit = None;
        app.tools.text.angle = 0.0;
        app.tools.text.rest = [1.0, 0.0, 0.0, 1.0];
        app.canvas.mode = Mode::Select;
    }
}

#[cfg(test)]
mod tests;

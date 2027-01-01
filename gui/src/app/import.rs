//! Import adapters, placement and optional tool previews.
use super::file_work::Access;
use super::*;
use crate::app::actions::ActionId;
use crate::clipboard::{read_artwork, Artwork};
use crate::imagechoice::{Pick, Picture};
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::imports::passes::{self, Finding, Preview};
use patiocnc_core::imports::{self, Artifact, Kind};
use patiocnc_core::selection::Selection;
use std::path::Path;
/// The picker's first filter: the kind's name (a plural noun, translated) and every extension the catalogue holds for it.
fn filter_label(kind: Kind) -> String {
    let name = match kind {
        Kind::Drawing => tr("Drawings"),
        Kind::Bitmap => tr("Pictures"),
        Kind::Model => tr("3D models"),
    };
    let list = imports::extensions(imports::FORMATS, kind).join(", ");
    format!("{name} ({})", list.to_ascii_uppercase())
}

fn import_file_dialog(kind: Kind) -> rfd::FileDialog {
    let extensions = imports::extensions(imports::FORMATS, kind);
    let mut dlg = rfd::FileDialog::new().add_filter(filter_label(kind), &extensions);
    for f in imports::FORMATS.iter().filter(|f| f.kind == kind) {
        if let Some(name) = f.filter {
            dlg = dlg.add_filter(tr(name), f.extensions);
        }
    }
    dlg.add_filter(tr("All files"), &["*"])
}

/// The steps that usually follow an import, offered under its summary while the imported drawing stays selected.
#[derive(Clone, Debug, PartialEq)]
pub struct NextSteps {
    pub selection: Selection,
    /// What was imported, as the summary calls it.
    pub name: String,
    /// What the inspections of the drawing offer, and the version of the project they looked at.
    pub offers: Vec<Preview>,
    pub version: u64,
}

impl App {
    pub fn dispatch_import(&mut self, path: &str) -> bool {
        match imports::kind(path) {
            Some(Kind::Drawing) => self.import_file(path),
            Some(Kind::Bitmap) => self.import_bitmap(path),
            Some(Kind::Model) => self.import_model(path),
            None => return false,
        }
        true
    }

    pub fn import_dialog(&mut self) {
        self.pick_import(DlgKind::Import, Kind::Drawing);
    }
    pub fn import_model_dialog(&mut self) {
        self.pick_import(DlgKind::Model, Kind::Model);
    }
    pub fn import_bitmap_dialog(&mut self) {
        self.pick_import(DlgKind::Bitmap, Kind::Bitmap);
    }
    fn pick_import(&mut self, dialog: DlgKind, kind: Kind) {
        let dir = crate::prefs::StartDir::default()
            .or(&self.ui.prefs.dir_svg)
            .or(&self.ui.prefs.dir_project);
        self.spawn_dialog(dialog, move || {
            let mut dlg = import_file_dialog(kind);
            if let Some(d) = dir.find() {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn paste_artwork(&mut self) {
        let result = match read_artwork() {
            Ok(Some(Artwork::Svg(bytes))) => {
                let options = crate::prefs::import_options(&self.ui.prefs);
                imports::decode_with(imports::FORMATS, "clipboard.svg", bytes, &options)
                    .and_then(imports::drawing)
                    .map(|drawing| self.place_import(drawing, "Clipboard drawing".into()))
            }
            Ok(Some(Artwork::Picture(bytes))) => self.tools.pic.load(Picture {
                name: "Clipboard picture".into(),
                bytes,
            }),
            Ok(None) => {
                self.say(
                    Level::Info,
                    tr("Copy an SVG or picture to the clipboard first.").into(),
                );
                return;
            }
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f("Could not paste from the clipboard: {e}", &[("e", &e)]),
            );
        }
    }

    /// Ask whether to trace the picture, show it as a backdrop, or V-carve it.
    pub fn import_bitmap(&mut self, path: &str) {
        let path = path.to_string();
        self.file_work(Path::new(&path.clone()), Access::Read, move || {
            let picture = Picture::from_file(&path);
            Box::new(move |a: &mut App| {
                if let Err(e) = picture.and_then(|picture| a.tools.pic.load(picture)) {
                    a.say(
                        Level::Error,
                        tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
                    );
                }
            })
        });
    }

    pub fn finish_picture_import(&mut self, pick: Pick, picture: Picture) {
        let st = self.sheet().stock.clone();
        let result = match pick {
            Pick::Trace => {
                self.tools
                    .trace
                    .load(&picture, (st.w, st.h), self.ui.prefs.trace.clone())
            }
            Pick::Photo => self.tools.picrelief.load(&picture, (st.w, st.h, st.t)),
            Pick::Backdrop => self.place_backdrop(&picture),
        };
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f(
                    "Could not import {path}: {e}",
                    &[("path", &picture.name), ("e", &e)],
                ),
            );
        }
    }

    pub fn import_picture_as(&mut self, path: &str, pick: Pick) {
        match Picture::from_file(path) {
            Ok(picture) => self.finish_picture_import(pick, picture),
            Err(e) => self.say(
                Level::Error,
                tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
            ),
        }
    }

    /// Put the picture behind the drawing, as large as fits on the stock and centred.
    fn place_backdrop(&mut self, picture: &Picture) -> Result<(), String> {
        let on = self.sheet();
        let st = on.stock;
        let mut bd = patiocnc_core::backdrop::Backdrop::from_bytes(
            &picture.name,
            &picture.bytes,
            st.w,
            0.0,
            0.0,
        )?;
        bd.w = (st.w.min(st.h / bd.aspect) * 10.0).floor() / 10.0;
        bd.x = on.x + ((st.w - bd.w) / 2.0 * 10.0).round() / 10.0;
        bd.y = on.y + ((st.h - bd.h()) / 2.0 * 10.0).round() / 10.0;
        let r = patiocnc_core::commands::set_backdrop(
            &mut self.doc,
            Some(tr("Place backdrop picture")),
            Some(bd),
        );
        self.command(r);
        Ok(())
    }

    /// Import a model as a height map for relief operations. It is centred on the stock, and scaled
    /// down (keeping its proportions) when it is bigger than the stock.
    pub fn import_model(&mut self, path: &str) {
        let path = path.to_string();
        self.file_work(Path::new(&path.clone()), Access::Read, move || {
            let model = imports::load(&path, Kind::Model);
            Box::new(move |a: &mut App| a.show_model(&path, model))
        });
    }

    fn show_model(&mut self, path: &str, model: Result<Artifact, String>) {
        match model {
            Ok(Artifact::Model { mesh, y_up }) => {
                let saved = if y_up {
                    self.ui.prefs.model_orient_obj
                } else {
                    self.ui.prefs.model_orient_stl
                };
                self.tools.model3d.load(path, mesh, y_up, saved);
            }
            other => {
                let e = other
                    .err()
                    .unwrap_or_else(|| tr("Unsupported file format.").into());
                self.tools.model3d.error = Some(tr_f(
                    "Could not import {path}: {e}",
                    &[("path", &path), ("e", &e)],
                ))
            }
        }
    }

    /// Put a height map on the stock, centred, and scaled down (keeping its proportions) when it is bigger than the stock.
    pub fn place_relief(&mut self, rel: patiocnc_core::model::Relief) {
        let mut rel = rel;
        let (mw, mh) = rel.size();
        let mut note = vec![tr_f(
            "Imported {name}: {w} × {h} × {z} mm.",
            &[
                ("name", &rel.name),
                ("w", &format!("{:.1}", mw)),
                ("h", &format!("{:.1}", mh)),
                ("z", &format!("{:.1}", rel.zmax)),
            ],
        )];
        let on = self.sheet();
        let (st, corner) = (on.stock.clone(), [on.x, on.y]);
        if mw > st.w || mh > st.h {
            rel.scale = (st.w / mw).min(st.h / mh);
            note.push(tr_f("Scaled down to {pct}% to fit the stock ({w} × {h} mm); change the size with Width in the Imported section.", &[("pct", &format!("{:.0}", rel.scale * 100.0)), ("w", &format!("{:.1}", rel.size().0)), ("h", &format!("{:.1}", rel.size().1))]));
        }
        let (mw, mh) = rel.size();
        rel.x = corner[0] + (st.w - mw) / 2.0;
        rel.y = corner[1] + (st.h - mh) / 2.0;
        let r = patiocnc_core::commands::set_relief(
            &mut self.doc,
            Some(tr("Import 3D model")),
            Some(rel),
        );
        self.command(r);
        self.say(Level::Info, note.join(" "));
    }

    /// Import a vector drawing into the current project. The drawing is centred on the stock when it
    /// fits, otherwise its lower-left corner is put at the stock origin. New shapes are put
    /// in no operation and become the selection.
    pub fn import_file(&mut self, path: &str) {
        let options = crate::prefs::import_options(&self.ui.prefs);
        let path = path.to_string();
        let project = self.ui.file_work.project();
        let asked = (self.canvas.part_edit.as_ref()).map_or(vec![], |p| p.opened());
        self.file_work(Path::new(&path.clone()), Access::Read, move || {
            let drawing =
                imports::load_with(&path, Kind::Drawing, &options).and_then(imports::drawing);
            Box::new(move |a: &mut App| {
                if a.ui.file_work.project() != project {
                    a.say_not_imported(&path);
                    return;
                }
                a.place_where_asked(asked, path, drawing)
            })
        });
    }

    pub(super) fn say_not_imported(&mut self, path: &str) {
        self.say(
            crate::app::Level::Warning,
            tr_f(
                "{path} was not imported: another project is open now.",
                &[("path", &path)],
            ),
        );
    }

    /// Places a drawing asked for with the groups `asked` open: in the innermost of them, or in the project when they are not open any
    /// more. A group opened since closes first, and gets the drawing only when it refuses to.
    fn place_where_asked(
        &mut self,
        asked: Vec<(patiocnc_core::ids::ObjectId, u64)>,
        path: String,
        drawing: Result<patiocnc_core::svg::Imported, String>,
    ) {
        let now = (self.canvas.part_edit.as_ref()).map_or(vec![], |p| p.opened());
        let depth = if now.starts_with(&asked) {
            asked.len()
        } else {
            0
        };
        if self.close_groups_to(depth) {
            self.place_import_file(&path, drawing);
        } else if self.tabs_awaited() {
            let file = path.clone();
            let then = move |x: &mut App| x.place_where_asked(asked, path, drawing);
            self.import_when_closed(depth, file, Box::new(then));
        } else {
            let refused = self.ui.error.take();
            self.place_import_file(&path, drawing);
            // why the group stays open is still true: after what the import says, for Done to find it (`finish_part_edit`)
            if let Some(refused) = refused {
                let offers = self.ui.import_offers.take();
                let note = self.ui.error.take().map(|n| n + " ");
                let both = note.unwrap_or_default() + refused.as_str();
                self.say(crate::app::Level::Error, both);
                self.ui.import_offers = offers;
            }
        }
    }

    fn place_import_file(
        &mut self,
        path: &str,
        drawing: Result<patiocnc_core::svg::Imported, String>,
    ) {
        let imp = match drawing {
            Ok(i) => i,
            Err(e) => {
                self.say(
                    crate::app::Level::Error,
                    tr_f(
                        "Could not import {path}: {e}",
                        &[("path", &path), ("e", &e)],
                    ),
                );
                return;
            }
        };
        let gname = std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "drawing".into());
        self.place_import(imp, gname);
    }

    /// Put imported shapes on the stock as one group (a drawing of one shape stays that shape): centred when it fits, otherwise its lower-left corner
    /// at the stock origin. The shapes are in no operation and become the selection.
    pub fn place_import(&mut self, imp: patiocnc_core::svg::Imported, gname: String) {
        if imp.loops.is_empty() {
            self.say(crate::app::Level::Warning, imp.warnings.join(" "));
            return;
        }
        let Some(b) = shapes::bbox_many(imp.loops.iter()) else {
            return;
        };
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        let on = self.sheet();
        let (st, corner) = (on.stock.clone(), [on.x, on.y]);
        let (ox, oy) = if let Some(o) = self.tools.place_origin.take() {
            (o[0], o[1])
        } else if bw <= st.w && bh <= st.h {
            (
                corner[0] + (st.w - bw) / 2.0 - b[0],
                corner[1] + (st.h - bh) / 2.0 - b[1],
            )
        } else {
            (corner[0] - b[0], corner[1] - b[1])
        };
        let mut note = vec![patiocnc_core::i18n::tr_nf(
            imp.loops.len() as u64,
            "Imported {name}: {n} shape, {w} × {h} mm.",
            "Imported {name}: {n} shapes, {w} × {h} mm.",
            &[
                ("name", &gname),
                ("w", &format!("{bw:.1}")),
                ("h", &format!("{bh:.1}")),
            ],
        )];
        note.extend(imp.warnings.iter().cloned());
        type Until = fn(Selection) -> super::NoteUntil;
        let mut sentences: Vec<(Until, String)> = Vec::new();
        let mut offers = Vec::new();
        // the summary is news, not a problem
        let mut informational = vec![0];
        for report in passes::inspect(passes::PASSES, &imp) {
            offers.extend(report.offer);
            match report.finding {
                Finding::OpenContours(open) => {
                    note.push(patiocnc_core::i18n::tr_n(
                        open as u64,
                        "{n} open outline: its loose ends are marked.",
                        "{n} open outlines: their loose ends are marked.",
                    ));
                    sentences.push((
                        super::NoteUntil::Closed,
                        note.last().cloned().unwrap_or_default(),
                    ));
                    self.canvas.overlays.open_ends = true;
                }
                Finding::Joints {
                    thickness_mm,
                    min_confidence,
                } => {
                    let mm = thickness_mm
                        .iter()
                        .map(|t| format!("{t:.2}"))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    note.push(tr_f("Design thickness {mm} mm. Minimum joint confidence {pct}%. Check the thickness before fitting. Only enabled, adjustable joints can change.", &[("mm",&mm),("pct",&format!("{:.0}",min_confidence*100.))]));
                    // found joinery is news, not a problem: alone it is said as information
                    informational.push(note.len() - 1);
                }
                Finding::JointsNotChecked { shapes } => {
                    note.push(tr_f("{n} closed shapes: too many to look for joints while importing. To fit joints, select the parts and use Modify > Fit joints.", &[("n", &shapes)]));
                    informational.push(note.len() - 1);
                }
            }
        }
        if bw > st.w || bh > st.h {
            note.push(tr("The drawing is larger than the stock.").to_string());
            sentences.push((
                super::NoteUntil::Fits,
                note.last().cloned().unwrap_or_default(),
            ));
        }
        let done = patiocnc_core::commands::groups::import(&mut self.doc, imp, &gname, [ox, oy]);
        let Some(done) = self.group_answer(done) else {
            return;
        };
        note.extend(done.notices);
        let d = self.doc.data();
        let mut placed = d
            .instances
            .iter()
            .filter(|i| done.selection.contains(&i.id));
        let mut shapes: Selection = (placed.next())
            .and_then(|i| d.parts.iter().find(|p| p.id == i.part))
            .into_iter()
            .flat_map(|p| p.loops.iter().map(|l| l.id))
            .collect();
        if shapes.is_empty() {
            shapes = done.selection;
        }
        self.canvas.mode = Mode::Select;
        // a warning when anything needs fixing (open contours, a drawing larger than the stock); the joints note alone is
        // information (maintainer decision on the import offers review)
        let level = if informational.len() == note.len() {
            Level::Info
        } else {
            Level::Warning
        };
        self.say(level, note.join(" "));
        self.ui.notes = (sentences.into_iter())
            .map(|(until, text)| (until(shapes.clone()), text))
            .collect();
        let selection = self.doc.selection().clone();
        let summary = super::NoteUntil::Selected(selection.clone());
        self.ui.notes.push((summary, note.swap_remove(0)));
        self.ui.import_offers = Some(NextSteps {
            selection,
            name: gname,
            offers,
            version: self.doc.edit_ver(),
        });
    }

    /// The next steps under the summary of an import: check the size, clean up, place, cut whole layers. They go, with the summary,
    /// when something else is selected; what an inspection offered goes with the first edit, which it knows nothing of.
    pub fn import_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(next) = &mut self.ui.import_offers else {
            return;
        };
        if self.ui.error.is_none() || next.selection != *self.doc.selection() {
            self.ui.import_offers = None;
            self.clear_fixed_notes();
            return;
        }
        if next.version != self.doc.edit_ver() {
            next.offers.clear();
        }
        let offers = next.offers.clone();
        ui.horizontal_wrapped(|ui| {
            let size = ui.button(tr("Check the size")).on_hover_text(tr("Goes to the width of the drawing in the inspector. A wrong size often comes from a file without units"));
            if size.clicked() {
                self.check_size(ui.ctx());
            }
            for offer in offers {
                let (id, label) = match offer {
                    Preview::Clean => (
                        ActionId::Clean,
                        tr(patiocnc_core::tools::clean::DESCRIPTOR.name),
                    ),
                    Preview::FitJoints => (ActionId::FitJoints, tr("Fit joints to the stock")),
                };
                self.action_button(ui, id, egui::Button::new(label));
            }
            let place = tr(patiocnc_core::tools::align::DESCRIPTOR.name);
            self.action_button(ui, ActionId::Align, egui::Button::new(place));
            self.layer_buttons(ui);
        });
    }

    /// The imported layers as a menu: a layer, then the operation that cuts all of it.
    fn layer_buttons(&mut self, ui: &mut egui::Ui) {
        let d = self.doc.data();
        let selected = self.doc.selection().iter().copied().collect();
        let shapes = patiocnc_core::parts::lift::placed_shapes(d, &selected);
        let layers: Vec<_> = (d.all_layers().into_iter())
            .filter(|l| shapes.iter().any(|s| d.layer_of(s) == l.id))
            .collect();
        let menu = crate::widgets::menu_button(ui, tr("Cut whole layers"), |ui| {
            let mut act = None;
            for layer in &layers {
                let name = egui::RichText::new(&layer.name);
                let kinds = crate::widgets::menu_button(ui, name, |ui| {
                    crate::objlist::layer_operations(ui, d, layer.id)
                });
                act = act.or(kinds.inner.flatten());
            }
            act
        });
        menu.response.on_hover_text(tr(
            "Adds an operation that cuts every shape on a layer, also the ones drawn on it later",
        ));
        match menu.inner.flatten() {
            Some(Ok(kind)) => self.add_layer_operation(ui, kind),
            Some(Err(why)) => self.blocked(tr(why)),
            None => {}
        }
    }

    /// Takes the keyboard to the width of what is selected, in the inspector. The height goes along: a wrong size is wrong both ways,
    /// and a width alone would stretch the drawing.
    fn check_size(&mut self, ctx: &egui::Context) {
        self.ui.step = super::Step::Design;
        self.ui.inspector = None;
        self.ui.reveal_panel(crate::frame::Side::Right);
        self.canvas.selection_aspect_lock = true;
        crate::panels::type_width(ctx);
    }
}
#[cfg(test)]
mod tests;

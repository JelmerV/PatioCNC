//! Import adapters, placement and optional tool previews.
use super::*;
use crate::app::actions::ActionId;
use crate::clipboard::{read_artwork, Artwork};
use crate::imagechoice::{Pick, Picture};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::imports::passes::{self, Finding, Preview};
use patiocnc_core::imports::{self, Artifact, Kind};
fn import_dialog(kind: Kind, label: &str) -> rfd::FileDialog {
    let mut dlg =
        rfd::FileDialog::new().add_filter(label, &imports::extensions(imports::FORMATS, kind));
    for f in imports::FORMATS.iter().filter(|f| f.kind == kind) {
        if let Some(name) = f.filter {
            dlg = dlg.add_filter(tr(name), f.extensions);
        }
    }
    dlg.add_filter(tr("All files"), &["*"])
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
        self.pick_import(DlgKind::Import, Kind::Drawing, tr("Drawings (SVG, DXF)"));
    }
    pub fn import_model_dialog(&mut self) {
        self.pick_import(DlgKind::Model, Kind::Model, tr("Import 3D model"));
    }
    pub fn import_bitmap_dialog(&mut self) {
        self.pick_import(
            DlgKind::Bitmap,
            Kind::Bitmap,
            tr("Pictures (PNG, JPG, BMP)"),
        );
    }
    fn pick_import(&mut self, dialog: DlgKind, kind: Kind, label: &'static str) {
        let dir = crate::prefs::existing_dir(&self.ui.prefs.dir_svg)
            .or_else(|| crate::prefs::existing_dir(&self.ui.prefs.dir_project));
        self.spawn_dialog(dialog, move || {
            let mut dlg = import_dialog(kind, label);
            if let Some(d) = dir {
                dlg = dlg.set_directory(d);
            }
            dlg.pick_file()
        });
    }

    pub fn paste_artwork(&mut self) {
        let result = match read_artwork() {
            Ok(Some(Artwork::Svg(bytes))) => {
                imports::decode(imports::FORMATS, "clipboard.svg", bytes)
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
        let result = Picture::from_file(path).and_then(|picture| self.tools.pic.load(picture));
        if let Err(e) = result {
            self.say(
                Level::Error,
                tr_f("Could not open {path}: {e}", &[("path", &path), ("e", &e)]),
            );
        }
    }

    pub fn finish_picture_import(&mut self, pick: Pick, picture: Picture) {
        let st = &self.doc.data().stock;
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
        let st = &self.doc.data().stock;
        let mut bd = patiocnc_core::backdrop::Backdrop::from_bytes(
            &picture.name,
            &picture.bytes,
            st.w,
            0.0,
            0.0,
        )?;
        bd.w = (st.w.min(st.h / bd.aspect) * 10.0).floor() / 10.0;
        bd.x = ((st.w - bd.w) / 2.0 * 10.0).round() / 10.0;
        bd.y = ((st.h - bd.h()) / 2.0 * 10.0).round() / 10.0;
        let r = patiocnc_core::commands::set_backdrop(
            &mut self.doc,
            Some(tr("Place backdrop picture")),
            Some(bd),
        );
        self.command(r);
        Ok(())
    }

    /// Import an STL model as a height map for relief operations. It is centred on the stock, and scaled
    /// down (keeping its proportions) when it is bigger than the stock.
    pub fn import_model(&mut self, path: &str) {
        let bytes = match imports::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.tools.model3d.error = Some(tr_f(
                    "Could not read {path}: {e}",
                    &[("path", &path), ("e", &e)],
                ));
                return;
            }
        };
        match imports::decode(imports::FORMATS, path, bytes) {
            Ok(Artifact::Model { mesh, y_up }) => {
                let saved = if y_up {
                    self.ui.prefs.model_orient_obj
                } else {
                    self.ui.prefs.model_orient_stl
                };
                self.tools.model3d.load(path, mesh, y_up, saved);
            }
            Err(e) => {
                self.tools.model3d.error = Some(tr_f(
                    "Could not import {path}: {e}",
                    &[("path", &path), ("e", &e)],
                ))
            }
            _ => self.tools.model3d.error = Some(tr("Unsupported file format.").into()),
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
        let st = self.doc.data().stock.clone();
        if mw > st.w || mh > st.h {
            rel.scale = (st.w / mw).min(st.h / mh);
            note.push(tr_f("Scaled down to {pct}% to fit the stock ({w} × {h} mm); change the size with Width in the Imported section.", &[("pct", &format!("{:.0}", rel.scale * 100.0)), ("w", &format!("{:.1}", rel.size().0)), ("h", &format!("{:.1}", rel.size().1))]));
        }
        let (mw, mh) = rel.size();
        rel.x = (st.w - mw) / 2.0;
        rel.y = (st.h - mh) / 2.0;
        let r = patiocnc_core::commands::set_relief(
            &mut self.doc,
            Some(tr("Import 3D model")),
            Some(rel),
        );
        self.command(r);
        self.say(Level::Info, note.join(" "));
    }

    /// Import an SVG or DXF file into the current project. The drawing is centred on the stock when it
    /// fits, otherwise its lower-left corner is put at the stock origin. New shapes are put
    /// in no operation and become the selection.
    pub fn import_file(&mut self, path: &str) {
        let imp = match imports::load(path, Kind::Drawing).and_then(imports::drawing) {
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

    /// Put imported shapes on the stock as one drawing: centred when it fits, otherwise its lower-left corner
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
        let st = self.doc.data().stock.clone();
        let (ox, oy) = if let Some(o) = self.tools.place_origin.take() {
            (o[0], o[1])
        } else if bw <= st.w && bh <= st.h {
            ((st.w - bw) / 2.0 - b[0], (st.h - bh) / 2.0 - b[1])
        } else {
            (-b[0], -b[1])
        };
        let mut note = imp.warnings.clone();
        let mut sentences: Vec<(super::NoteUntil, String)> = Vec::new();
        let gid = self
            .doc
            .data()
            .groups
            .iter()
            .map(|g| g.id)
            .max()
            .unwrap_or(0)
            + 1;
        let mut offers = Vec::new();
        for report in passes::inspect(passes::PASSES, &imp) {
            offers.extend(report.offer);
            match report.finding {
                Finding::OpenContours(open) => {
                    note.push(patiocnc_core::i18n::tr_n(open as u64, "{n} open contour (loose ends are marked): Modify > Clean up drawing can join it.", "{n} open contours (loose ends are marked): Modify > Clean up drawing can join them."));
                    sentences.push((
                        super::NoteUntil::Closed(gid),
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
                }
            }
        }
        if bw > st.w || bh > st.h {
            note.push(tr_f("The drawing ({w} × {h} mm) is larger than the stock; resize it with Width/Height in the Selection panel.", &[("w", &format!("{:.1}", bw)), ("h", &format!("{:.1}", bh))]));
            sentences.push((
                super::NoteUntil::Fits(gid),
                note.last().cloned().unwrap_or_default(),
            ));
        }
        let r =
            patiocnc_core::commands::generate::place_import(&mut self.doc, imp, gid, gname, ox, oy);
        if self.command(r).is_none() {
            return;
        }
        self.canvas.mode = Mode::Select;
        if note.is_empty() {
            self.ui.error = None;
        } else {
            self.say(Level::Warning, note.join(" "));
        }
        self.ui.notes = sentences;
        self.ui.import_offers = (!offers.is_empty())
            .then(|| (self.doc.edit_ver(), self.doc.selection().clone(), offers));
    }

    pub fn import_buttons(&mut self, ui: &mut eframe::egui::Ui) {
        let Some((version, selection, offers)) = &self.ui.import_offers else {
            return;
        };
        if self.ui.error.is_none()
            || *version != self.doc.edit_ver()
            || selection != self.doc.selection()
        {
            self.ui.import_offers = None;
            return;
        }
        let offers = offers.clone();
        ui.horizontal_wrapped(|ui| {
            for offer in offers {
                let (id, label) = match offer {
                    Preview::Clean => (
                        ActionId::Clean,
                        tr(patiocnc_core::tools::clean::DESCRIPTOR.name),
                    ),
                    Preview::FitJoints => (ActionId::FitJoints, tr("Fit joints to the stock")),
                };
                if self.action_button(ui, id, eframe::egui::Button::new(label)) {
                    self.ui.import_offers = None;
                    break;
                }
            }
        });
    }
}
#[cfg(test)]
mod import_tests {
    use super::*;
    use patiocnc_core::history::Scope;
    #[test]
    fn import_suffixes() {
        for p in ["a.SvG", "x.svgZ", "a.DXF"] {
            assert_eq!(imports::kind(p), Some(Kind::Drawing));
        }
        for p in ["a.PNG", "x.jpg", "a.JpEg", "a.bmp"] {
            assert_eq!(imports::kind(p), Some(Kind::Bitmap));
        }
        for p in ["a.OBJ", "x.stl"] {
            assert_eq!(imports::kind(p), Some(Kind::Model));
        }
        assert_eq!(imports::kind("a.svg.tmp"), None);
    }
    #[test]
    fn import_open_path_is_one_reversible_group() {
        let mut a = App::new(None);
        let before = a.doc.data().loops.len();
        let drawing=patiocnc_core::svg::import(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path stroke="black" d="M0 0 L50 50"/></svg>"#).unwrap();
        a.place_import(drawing, "line".into());
        let d = a.doc.data();
        assert_eq!(d.loops.len(), before + 1);
        let b = shapes::bbox_many(d.loops[before..].iter()).unwrap();
        assert!((b[0] + b[2] - d.stock.w).abs() < 0.01);
        assert!(d.loops[before].grp.is_some());
        assert!(a.canvas.overlays.open_ends && a.ui.error.is_some());
        let before_preview = a.doc.edit_ver();
        click_offer(&mut a);
        assert!(a.tools.host.is_open(patiocnc_core::tools::clean::ID));
        assert_eq!(a.doc.edit_ver(), before_preview);
        a.tools.host.close();
        assert!(a.doc.undo(Scope::All).is_some());
        assert_eq!(a.doc.data().loops.len(), before);
        assert!(a.doc.redo(Scope::All).is_some());
        assert_eq!(a.doc.data().loops.len(), before + 1);
    }
    fn click_offer(a: &mut App) {
        use eframe::egui;
        let ctx = egui::Context::default();
        for pressed in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput::default();
            if let Some(pressed) = pressed {
                let pos = egui::pos2(12., 10.);
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let _ = crate::headless::run_ui(&ctx, input, |ui| a.import_buttons(ui));
        }
    }

    #[test]
    fn fitting_an_import_requires_separate_confirmation() {
        use patiocnc_core::settings::{FieldContext, FieldValue};
        use patiocnc_core::tools::fit_joints as fj;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/fit_joints/box-3mm.svg"
        );
        let a = App::new(Some(path.into()));
        assert_eq!(a.ui.import_offers.as_ref().unwrap().2, [Preview::Clean]);
        // Simulate importing a design exported with closed outlines.
        let mut drawing = imports::drawing(imports::load(path, Kind::Drawing).unwrap()).unwrap();
        let options = patiocnc_core::cleanup::Options {
            join: true,
            duplicates: true,
            tiny: true,
            tol: 0.05,
        };
        drawing.loops = patiocnc_core::cleanup::clean(&drawing.loops, None, options).0;
        let mut a = App::new(None);
        a.edit(None, |d| d.stock.t = 4.);
        a.place_import(drawing, "box".into());
        assert_eq!(a.ui.import_offers.as_ref().unwrap().2, [Preview::FitJoints]);
        assert!(a.ui.error.as_ref().unwrap().contains("3.00"));
        let before = a.doc.data().clone();
        let steps = a.doc.history().undo_len();
        click_offer(&mut a);
        assert!(a.tools.host.is_open(fj::ID));
        let ctx = FieldContext::default();
        let tool = patiocnc_core::tools::find(fj::ID).unwrap();
        a.tools.host.values(tool);
        assert!(a
            .tools
            .host
            .set(fj::ID, fj::DESIGN, FieldValue::Choice(fj::TYPED), &ctx));
        assert!(a
            .tools
            .host
            .set(fj::ID, fj::DESIGN_MM, FieldValue::Length(3.05), &ctx));
        a.shape_tool_preview(tool);
        a.tools.host.close();
        assert_eq!(a.doc.data(), &before);
        assert_eq!(a.doc.history().undo_len(), steps);
        a.run_action(&eframe::egui::Context::default(), ActionId::FitJoints);
        assert!(a.apply_shape_tool(fj::ID));
        assert_eq!(a.doc.history().undo_len(), steps + 1);
        assert!(a.doc.undo(Scope::All).is_some());
        assert_eq!(a.doc.data(), &before);
        assert!(a.doc.redo(Scope::All).is_some());
    }

    #[test]
    fn cancelled_pickers_and_pending_pictures_are_read_only() {
        let mut a = App::new(Some(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../assets/icons/patiocnc-16.png"
            )
            .into(),
        ));
        assert!(a.tools.pic.is_open());
        let before = a.doc.edit_ver();
        for kind in [DlgKind::Import, DlgKind::Model, DlgKind::Bitmap] {
            a.spawn_dialog(kind, || None);
            let d = a.ui.dlg.take().unwrap();
            a.ui.dlg = Some(Dlg {
                kind,
                job: d.job.finished(),
            });
            a.poll_dialog();
            assert!(a.ui.dlg.is_none());
            assert_eq!(a.doc.edit_ver(), before);
        }
    }

    #[test]
    fn stale_offers_expire_and_oversize_placement_honours_explicit_origin() {
        let mut a = App::new(None);
        for origin in [None, Some([12., 15.])] {
            let width = a.doc.data().stock.w + 100.;
            let imp = patiocnc_core::svg::Imported {
                loops: vec![shapes::new_rect([0., 0.], [width, 10.], 0., None)],
                width_mm: width,
                height_mm: 10.,
                layers: vec![],
                warnings: vec![],
            };
            a.tools.place_origin = origin;
            a.place_import(imp, "wide".into());
            let b = shapes::bbox_many(a.doc.data().loops.last().into_iter()).unwrap();
            assert_eq!([b[0], b[1]], origin.unwrap_or_default());
            assert!(a.ui.import_offers.is_none());
            assert!(a.ui.error.is_some());
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/fit_joints/box-3mm.svg"
        );
        assert!(a.dispatch_import(path));
        assert!(a.ui.import_offers.is_some());
        a.doc.set_selection(Default::default());
        click_offer(&mut a);
        assert!(a.ui.import_offers.is_none());
        assert!(a.tools.host.open.is_none());
    }
}

//! The question asked when a picture is imported: trace its outlines into shapes, show it behind the drawing as a
//! backdrop, or V-carve it as a photo.
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use patiocnc_core::backdrop::Backdrop;
use patiocnc_core::i18n::tr;

#[derive(Default)]
pub struct ImageChoice {
    picture: Option<Picture>,
    size: (usize, usize),
    pixels: Option<Vec<u8>>,
    tex: Option<egui::TextureHandle>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Trace,
    Backdrop,
    Photo,
}

pub struct Picture {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Picture {
    pub fn from_file(path: &str) -> Result<Self, String> {
        let name = std::path::Path::new(path).file_stem().map_or_else(
            || "picture".into(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        Ok(Self {
            name,
            bytes: match patiocnc_core::imports::load(path, patiocnc_core::imports::Kind::Bitmap)? {
                patiocnc_core::imports::Artifact::Bitmap { bytes, .. } => bytes,
                _ => return Err(tr("Unsupported file format.").into()),
            },
        })
    }
}

impl ImageChoice {
    pub fn is_open(&self) -> bool {
        self.picture.is_some()
    }

    pub fn load(&mut self, picture: Picture) -> Result<(), String> {
        let (w, h, pixels) = Backdrop::preview(&picture.bytes, 640)?;
        *self = Self {
            picture: Some(picture),
            size: (w, h),
            pixels: Some(pixels),
            tex: None,
        };
        Ok(())
    }
}

pub fn dialog(ctx: &egui::Context, pic: &mut ImageChoice) -> Option<(Pick, Picture)> {
    if !pic.is_open() {
        return None;
    }
    if pic.tex.is_none() {
        if let Some(px) = &pic.pixels {
            let (w, h) = pic.size;
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], px);
            pic.tex = Some(ctx.load_texture("pic_choice", img, egui::TextureOptions::LINEAR));
        }
    }
    let mut pick: Option<Pick> = None;
    let mut cancel = false;
    let dw = crate::csd::dialog_w(440.0);
    egui::Window::new("Import picture").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .current_pos(crate::csd::spot(ctx, "Import picture", egui::pos2(600.0, 150.0))).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(dw);
        if crate::csd::dialog_header(ui, tr("Import picture"), true) { cancel = true; }
        let (bw, bh) = (pic.size.0.max(1) as f32, pic.size.1.max(1) as f32);
        let size = Vec2::new(dw, (dw * bh / bw).min(230.0));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, crate::theme::radius::M, ui.visuals().extreme_bg_color);
        let k = (size.x / bw).min(size.y / bh);
        let img = Rect::from_center_size(rect.center(), Vec2::new(bw * k, bh * k));
        if let Some(t) = &pic.tex { painter.image(t.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE); }
        ui.add_space(8.0);
        ui.label(tr("What is this picture for?"));
        ui.add_space(4.0);
        for (p, name, text, tip) in [
            (Pick::Trace, tr("Trace outlines"), tr("Turns the dark parts into shapes you can cut."), tr("Opens the trace settings; the picture itself is not kept")),
            (Pick::Backdrop, tr("Use as backdrop"), tr("Shows it behind the drawing, to draw over it. It is never cut."), tr("The picture is kept in the project. Set its size and opacity in the inspector under Job setup.")),
            (Pick::Photo, tr("V-carve as photo"), tr("Etched with a V-bit: wider, deeper lines where it is darker."), tr("Opens the photo settings; a V-carve photo operation is added with the picture")),
        ] {
            let w = dw - 4.0;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 50.0), Sense::click());
            let resp = resp.tip(tip);
            let v = ui.visuals();
            let fill = if resp.hovered() { v.widgets.hovered.bg_fill } else { v.widgets.inactive.bg_fill };
            ui.painter().rect(rect, crate::theme::radius::M, fill, if resp.hovered() { v.widgets.hovered.bg_stroke } else { v.widgets.inactive.bg_stroke }, egui::StrokeKind::Middle);
            ui.painter().text(Pos2::new(rect.left() + 12.0, rect.top() + 9.0), egui::Align2::LEFT_TOP, name, egui::TextStyle::Button.resolve(ui.style()), v.strong_text_color());
            let galley = ui.painter().layout(text.to_string(), egui::TextStyle::Small.resolve(ui.style()), v.weak_text_color(), w - 24.0);
            ui.painter().galley(Pos2::new(rect.left() + 12.0, rect.top() + 28.0), galley, v.weak_text_color());
            if resp.clicked() { pick = Some(p); }
            ui.add_space(2.0);
        }
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr("Cancel")).clicked() { cancel = true; }
        });
    }));
    if cancel || pick.is_some() {
        let picture = std::mem::take(pic).picture;
        return pick.zip(picture);
    }
    None
}

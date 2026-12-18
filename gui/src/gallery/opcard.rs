//! The parts of an operation card in the gallery: section headings over form rows (`fields::row::heading`), the *Advanced
//! options* count and the header badges of every operation state and mode (`panels::opstate`), at the inspector width.
use crate::fields::row::{heading, Section};
use crate::panels::opstate::{self, Badge};
use crate::theme::{components, radius, space};
use eframe::egui::{self, RichText, Ui};
use patiocnc_core::opstate::{Nothing, OpState};

/// A card-like surface `w` wide.
fn frame(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::group(ui.style())
        .corner_radius(radius::M)
        .inner_margin(egui::Margin::same(space::M as i8))
        .show(ui, |ui| {
            ui.set_width(w);
            ui.vertical(add);
        });
}

/// One line of badges, as a card header draws them, `room` wide.
fn line(ui: &mut Ui, badges: &[Badge], room: f32) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(room, font.size * 1.4), egui::Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    let _ = opstate::paint(
        ui,
        &p,
        egui::pos2(rect.min.x, rect.center().y),
        room,
        badges,
        &font,
    );
}

pub fn show(ui: &mut Ui) {
    components::section_header(ui, "Operation card");
    ui.label(
        RichText::new(
            "Section headings carry the grouping (12 points between sections, no line); the header's second line has the state \
             and the modes that are on, each a sign and a word; a word without room gives way to its sign.",
        )
        .weak(),
    );
    let key = egui::Id::unique("gallery-opcard");
    let mut v: (f64, f64, bool) = ui.data_mut(|d| d.get_temp(key)).unwrap_or((3.0, 1.0, true));
    ui.vertical(|ui| {
        frame(ui, 360.0, |ui| {
            heading(ui, "Depth", true);
            let depth = patiocnc_core::settings::FieldKind::Length {
                min: 0.01,
                max: 1000.0,
                speed: 0.25,
                decimals: 2,
            };
            Section::new("gallery-opcard-depth")
                .number("depth", "Depth", depth, &mut v.0)
                .note("from stock top")
                .number("pass", "Pass", depth, &mut v.1)
                .beside()
                .show(ui);
            heading(ui, "At the machine", false);
            Section::new("gallery-opcard-machine")
                .check("air", "Air cut (run without cutting)", &mut v.2)
                .show(ui);
            ui.add_space(space::L);
            ui.label(RichText::new("▸ Advanced options (2 on)").weak());
        });
        ui.add_space(space::M);
        frame(ui, 360.0, |ui| {
            let states = [
                OpState::Updating,
                OpState::Error { count: 1 },
                OpState::Warning { count: 3 },
                OpState::NothingToCut {
                    reason: Nothing::NoShapes,
                },
                OpState::UpToDate,
            ];
            let mut p = patiocnc_core::shapes::default_op_params("f6");
            p.air = true;
            p.pause = Some(String::new());
            let modes = opstate::modes(&p);
            for s in states {
                line(ui, &[opstate::of_state(s, false)], 300.0);
            }
            // making the whole job's toolpath failed: the error names no operation and no count
            line(
                ui,
                &[opstate::of_state(OpState::Error { count: 1 }, true)],
                300.0,
            );
            ui.label(
                RichText::new("With the modes, 300 and 90 wide:")
                    .small()
                    .weak(),
            );
            let all: Vec<Badge> = std::iter::once(opstate::of_state(OpState::UpToDate, false))
                .chain(modes)
                .collect();
            line(ui, &all, 300.0);
            line(ui, &all, 90.0);
        });
    });
    ui.data_mut(|d| d.insert_temp(key, v));
}

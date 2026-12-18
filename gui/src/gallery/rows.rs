//! The form rows of `fields::row` in the gallery: one section at an inspector width (labels beside the controls) and at a
//! narrow width (labels above), and the numeric field in millimetres, decimal inches and fractional inches with a long label,
//! a negative value, a reset button, a greyed-out row and a long cutter name.
use crate::fields::{number, row::Section};
use crate::theme::{components, radius, space};
use eframe::egui::{self, RichText, Ui};
use patiocnc_core::opkind::{OpKind, Setting};
use patiocnc_core::settings::{Choice, FieldContext, FieldKind, FieldValue};

const DIRS: &[Choice] = &[
    Choice {
        key: "climb",
        label: "Climb",
        tip: None,
    },
    Choice {
        key: "conv",
        label: "Conventional",
        tip: None,
    },
];

/// What the gallery's rows edit, kept between frames.
#[derive(Clone)]
struct State {
    depth: f64,
    pass: f64,
    angle: f64,
    stepover: f64,
    rest: f64,
    width: f64,
    height: f64,
    tool: FieldValue,
    dir: FieldValue,
    ramp: bool,
    flat: f64,
}

impl Default for State {
    fn default() -> State {
        State {
            depth: 10.5,
            pass: 5.25018,
            angle: -45.5,
            stepover: 12.5,
            rest: 1.5,
            width: 405.02062,
            height: 2.0,
            tool: FieldValue::Tool(Some("long".into())),
            dir: FieldValue::Choice("climb"),
            ramp: true,
            flat: 3.0,
        }
    }
}

/// The cutters of the tool row: the blank project's, and one with a long name.
fn tools() -> &'static Vec<patiocnc_core::model::Tool> {
    static TOOLS: std::sync::OnceLock<Vec<patiocnc_core::model::Tool>> = std::sync::OnceLock::new();
    TOOLS.get_or_init(|| {
        let mut t = patiocnc_core::shapes::blank_project().data.tools;
        if let Some(first) = t.first().cloned() {
            t.push(patiocnc_core::model::Tool {
                id: "long".into(),
                name: "Fresa a candela 6,35 mm a due taglienti, elicoidale in salita, metallo duro"
                    .into(),
                ..first
            });
        }
        t
    })
}

pub fn show(ui: &mut Ui) {
    let key = egui::Id::unique("gallery-form-rows");
    let mut st: State = ui.data_mut(|d| d.get_temp(key)).unwrap_or_default();
    ui.label(
        RichText::new(
            "fields::row::Section: one layout for a group of rows. At 360 the labels share a column; at 220 every label goes \
             above its control. Numeric fields are as wide as their text needs, never shrunk.",
        )
        .weak(),
    );
    // the same numbers in the three display units, whatever the app's own setting is
    let (inches, fractions) = (crate::widgets::inches(ui), crate::widgets::fractions(ui));
    ui.horizontal_top(|ui| {
        for (name, i, f) in [
            ("millimetres", false, false),
            ("decimal inches", true, false),
            ("fractional inches", true, true),
        ] {
            crate::widgets::set_inches(ui.ctx(), i);
            crate::widgets::set_fractions(ui.ctx(), f);
            frame(ui, 240.0, |ui| {
                ui.label(RichText::new(name).strong());
                let depth = FieldKind::Length {
                    min: 0.01,
                    max: 1000.0,
                    speed: 0.25,
                    decimals: 2,
                };
                let need = number::need_width(ui, depth, st.width);
                Section::new(("gallery-units", name))
                    .number("depth", "Depth", depth, &mut st.depth)
                    .number("pass", "Pass", depth, &mut st.pass)
                    .number("width", "Width", depth, &mut st.width)
                    .show(ui);
                ui.label(
                    RichText::new(format!(
                        "{} needs {need:.0} pt",
                        number::text(ui, depth, st.width)
                    ))
                    .small()
                    .weak(),
                );
            });
            ui.add_space(space::M);
        }
    });
    crate::widgets::set_inches(ui.ctx(), inches);
    crate::widgets::set_fractions(ui.ctx(), fractions);
    ui.add_space(space::M);
    ui.horizontal_top(|ui| {
        for (name, w) in [("inspector 360", 360.0), ("narrow 220", 220.0)] {
            frame(ui, w, |ui| {
                let out = section(ui, name, &mut st);
                ui.label(
                    RichText::new(if out { "labels above" } else { "labels beside" })
                        .small()
                        .weak(),
                );
            });
            ui.add_space(space::L);
        }
    });
    ui.data_mut(|d| d.insert_temp(key, st));
}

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

/// The sample section. True when its labels were above the controls.
fn section(ui: &mut Ui, name: &str, st: &mut State) -> bool {
    components::section_header(ui, "Cut");
    let ctx = FieldContext { tools: tools() };
    let percent = FieldKind::Percent {
        min: 2.0,
        max: 40.0,
    };
    let out = Section::new(("gallery-rows", name))
        .value("tool", "Tool", FieldKind::Tool, &mut st.tool, &ctx)
        .tip("The cutter of this operation")
        .setting(OpKind::Pocket, Setting::Depth, "Depth", &mut st.depth)
        .reset(3.0)
        .setting(
            OpKind::Pocket,
            Setting::PassDepth,
            "Profondità massima di ogni passata",
            &mut st.pass,
        )
        .tip("Maximum depth of a single pass")
        .setting(OpKind::Draw, Setting::HatchAngle, "Angle", &mut st.angle)
        .reset(45.0)
        .number("stepover", "Stepover", percent, &mut st.stepover)
        .setting(OpKind::Draw, Setting::Dwell, "Pause", &mut st.rest)
        .setting(OpKind::Pocket, Setting::TabWidth, "Width", &mut st.width)
        .setting(OpKind::Pocket, Setting::TabHeight, "Height", &mut st.height)
        .beside()
        .value(
            "dir",
            "Direction",
            FieldKind::Choice(DIRS),
            &mut st.dir,
            &ctx,
        )
        .setting(OpKind::VCarve, Setting::Flat, "Flat depth", &mut st.flat)
        .off(Some("Choose a clearing tool first"))
        .check(
            "ramp",
            "Ramp in along the profile instead of plunging",
            &mut st.ramp,
        )
        .custom("note", "Custom", 80.0, |ui, w| {
            ui.add_sized(
                [w, ui.spacing().interact_size.y],
                egui::Button::new("Edit…"),
            )
        })
        .unit("each")
        .show(ui);
    crate::fields::row::section_gap(ui);
    out.stacked
}

//! Client-side decorations: our own header bar (menus, Undo/Redo, the step tabs, Generate, Checks, Export, window buttons), window dragging
//! and edge resizing, so the window looks like a GNOME/libadwaita app on Wayland and X11 alike.
use crate::app::actions::{self, ActionId};
use crate::app::{App, Step};
use crate::frame::Side;
use crate::icons::Icon;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, ViewportCommand};
use egui::viewport::ResizeDirection;
use patiocnc_core::i18n::tr;
use patiocnc_core::workflow::STEPS;

pub const RADIUS: f32 = 12.0;
/// Header bar content height (a bit taller than a plain menu bar, like a GNOME header bar).
pub const HEIGHT: f32 = 34.0;
/// Height of the header bar content.
pub const HEADER_H: f32 = 36.0;

pub fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)
    })
}

/// Corner rounding for the outer bars (none when maximized).
pub fn corners(ctx: &egui::Context, top: bool) -> egui::CornerRadius {
    if is_maximized(ctx) {
        return egui::CornerRadius::ZERO;
    }
    if top {
        egui::CornerRadius {
            nw: RADIUS as u8,
            ne: RADIUS as u8,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: RADIUS as u8,
            se: RADIUS as u8,
        }
    }
}

/// The header bar contents: menus on the left, title in the middle, window buttons on the right.
/// Where the header put its parts this frame (`None`: hidden for want of room); the width tests read it.
#[derive(Clone, Copy, Debug)]
pub struct HeaderLayout {
    pub menus: Option<Rect>,
    /// The `☰` button the menus fold into on a narrow window.
    pub burger: Option<Rect>,
    pub undo: Option<Rect>,
    pub name: Option<Rect>,
    pub steps: Rect,
    #[cfg(test)]
    pub overflow: Option<Rect>,
    pub command_center: Option<Rect>,
    pub generate: Option<Rect>,
    pub checks: Rect,
    pub export: Rect,
    pub left: Option<Rect>,
    pub right: Option<Rect>,
    pub controls: Rect,
}

pub const HEADER_PAD: f32 = crate::theme::space::S;
const GAP: f32 = crate::theme::space::M;
const ICON_W: f32 = 30.0;
const STEP_PAD: f32 = 14.0;

pub(crate) fn text_w(ui: &Ui, s: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            s.to_string(),
            egui::TextStyle::Button.resolve(ui.style()),
            egui::Color32::WHITE,
        )
        .size()
        .x
}

/// The width of the seven menus in a row (as `panels::menu_bar` lays them out).
fn menus_w(ui: &Ui) -> f32 {
    ["File", "Edit", "Draw", "Modify", "Generate", "View", "Help"]
        .iter()
        .map(|m| text_w(ui, tr(m)) + 2. * HEADER_PAD + crate::theme::space::XS)
        .sum::<f32>()
        + 4.0
}

/// Stage names collapse to their shortcut numbers only if the translated labels do not fit.
fn tab_label(step: Step, numbered: bool) -> &'static str {
    if !numbered {
        return tr(step.label());
    }
    match step {
        Step::Design => "1",
        Step::Operations => "2",
        Step::Export => "3",
    }
}

/// Shared overflow affordance for the header and the drawing context row.
/// Paint the three dots so the button works with desktop fonts missing U+22EF.
pub fn overflow(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) -> Rect {
    let button = egui::Button::new("").min_size(egui::Vec2::splat(crate::theme::button::MEDIUM));
    let (response, _) = egui::containers::menu::MenuButton::from_button(button)
        .config(crate::widgets::menu_config())
        .ui(ui, contents);
    let ink = ui.style().interact(&response).fg_stroke.color;
    for dx in [-6., 0., 6.] {
        ui.painter()
            .circle_filled(response.rect.center() + egui::vec2(dx, 0.), 1.6, ink);
    }
    response.on_hover_text(tr("Menu")).rect
}

/// Keep both panel toggles, Checks and Export reachable, even below 680 effective points.
/// The menus fold first. The palette already uses an icon. Undo, Redo and Generate remain
/// in the menus when the full set of buttons cannot fit.
pub fn header(ui: &mut Ui, app: &mut App) -> HeaderLayout {
    let ctx = ui.ctx().clone();
    ui.set_min_height(HEIGHT);
    let rect = ui.max_rect();
    let maximized = is_maximized(&ctx);
    let mut out = HeaderLayout {
        menus: None,
        burger: None,
        undo: None,
        name: None,
        steps: Rect::NOTHING,
        #[cfg(test)]
        overflow: None,
        command_center: None,
        generate: None,
        checks: Rect::NOTHING,
        export: Rect::NOTHING,
        left: None,
        right: None,
        controls: Rect::NOTHING,
    };

    // empty header space drags the window; double click maximizes
    let drag = ui.interact(
        rect,
        egui::Id::unique("header_drag"),
        Sense::click_and_drag(),
    );
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    // window buttons and the toggles of the panels the step has
    let bw = 30.0;
    let (has_l, has_r) = patiocnc_core::workflow::panels(app.ui.step);
    let n_toggles = has_l as usize + has_r as usize;
    let ctl_w = 3.0 * bw
        + 8.0
        + if n_toggles > 0 {
            n_toggles as f32 * 30.0 + 14.0
        } else {
            0.0
        };
    let ctl = Rect::from_min_max(
        Pos2::new(rect.max.x - ctl_w, rect.min.y),
        Pos2::new(rect.max.x, rect.min.y + HEADER_H),
    );
    out.controls = ctl;
    ui.scope_builder(egui::UiBuilder::new().max_rect(ctl), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            if win_button(ui, WinIcon::Close, tr("Close")) {
                app.request(crate::app::Action::Quit);
            }
            if win_button(
                ui,
                if maximized {
                    WinIcon::Restore
                } else {
                    WinIcon::Maximize
                },
                if maximized {
                    tr("Restore")
                } else {
                    tr("Maximize")
                },
            ) {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            if win_button(ui, WinIcon::Minimize, tr("Minimize")) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            if n_toggles == 0 {
                return;
            }
            ui.add_space(10.0);
            if has_r {
                let on = app.ui.panel_visible(Side::Right);
                let response = panel_toggle(ui, false, on, tr("Show / hide the inspector"));
                out.right = Some(response.rect);
                if response.clicked() {
                    app.run_action_from(
                        &ctx,
                        ActionId::ShowRight,
                        patiocnc_core::usage::Surface::Header,
                    );
                }
            }
            if has_l {
                let response = panel_toggle(
                    ui,
                    true,
                    app.ui.panel_visible(Side::Left),
                    tr("Show / hide the project panel"),
                );
                out.left = Some(response.rect);
                if response.clicked() {
                    app.run_action_from(
                        &ctx,
                        ActionId::ShowLeft,
                        patiocnc_core::usage::Surface::Header,
                    );
                }
            }
        });
    });

    let menus_full = menus_w(ui);
    let generate =
        app.ui.step == Step::Operations && app.gen_stale() && !app.doc.data().ops.is_empty();
    let name_min = 64.0;
    let mark_h = crate::theme::icon::HEADER;
    let mark_w =
        crate::theme::space::L + crate::theme::mark_width(mark_h) + crate::theme::space::XS;
    let button_w = |id| text_w(ui, tr(actions::action(id).label)) + 2. * HEADER_PAD;
    let checks = crate::checkui::counts::button_widths(ui);
    let mut checks_w = checks[0];
    let full_export_w = button_w(ActionId::Export);
    let generate_w = button_w(ActionId::Generate);
    let undo_w = crate::theme::button::LARGE * 2. + 4.;
    let tab_width = |numbered| {
        STEPS
            .iter()
            .map(|&s| text_w(ui, tab_label(s, numbered)) + 2.0 * STEP_PAD)
            .sum::<f32>()
            + 18.0
    };
    let full_tabs = tab_width(false);
    let short_tabs = tab_width(true);
    let (mut menus_on, mut name_on, mut undo_on, mut cc_on) = (true, true, true, true);
    let mut generate_on = generate;
    let mut numbered = false;
    let mut export_icon = false;
    let mut compact = false;
    // Keep the tabs centred while there is space on both sides, then slide them
    // towards the free space. Fold only when the whole row no longer fits.
    let (x0, steps_w, export_w) = loop {
        let left = rect.min.x
            + mark_w
            + if menus_on { menus_full } else { ICON_W + 16. }
            + if undo_on { GAP + undo_w } else { 0.0 }
            + if name_on { GAP + name_min } else { 0.0 };
        let steps_w = if compact {
            // Reserve a short, visible current-step number beside the menu.
            text_w(ui, tab_label(app.ui.step, true)) + GAP + crate::theme::button::LARGE
        } else if numbered {
            short_tabs
        } else {
            full_tabs
        };
        let export_w = if export_icon {
            crate::theme::button::LARGE
        } else {
            full_export_w
        };
        let right_need = GAP
            + checks_w
            + GAP
            + export_w
            + GAP
            + if cc_on { ICON_W + GAP } else { 0. }
            + if generate_on { generate_w + GAP } else { 0. };
        let latest = ctl.min.x - right_need - steps_w;
        // Checks narrows first, and not as Generate comes and goes
        let spare = if generate_on { 0. } else { generate_w + GAP };
        if menus_on && checks_w > checks[1] && left + GAP + spare > latest {
            checks_w = checks[1];
            continue;
        }
        if left + GAP <= latest || compact {
            break (
                (rect.center().x - steps_w / 2.0)
                    .min(latest)
                    .max(left + GAP),
                steps_w,
                export_w,
            );
        }
        if menus_on {
            menus_on = false;
            checks_w = checks[0];
        } else if name_on {
            name_on = false;
        } else if undo_on {
            undo_on = false;
        } else if !export_icon {
            export_icon = true;
        } else if !numbered {
            numbered = true;
        } else if generate_on {
            generate_on = false;
        } else if let Some(&w) = checks.iter().find(|w| **w < checks_w) {
            checks_w = w;
        } else if cc_on {
            cc_on = false;
        } else {
            compact = true;
        }
    };
    let steps = Rect::from_min_size(
        Pos2::new(x0, rect.min.y + (HEADER_H - 30.0) / 2.0),
        egui::vec2(steps_w, 30.0),
    );
    out.steps = steps;

    // left: the mark, the menus (or ☰), Undo / Redo, the project name
    crate::theme::paint_mark(
        &ctx,
        ui.painter(),
        Pos2::new(
            rect.min.x + crate::theme::space::L,
            rect.min.y + (HEADER_H - mark_h) / 2.0,
        ),
        mark_h,
        crate::theme::mark_ink(ui.visuals().dark_mode),
    );
    let left0 = rect.min + egui::vec2(mark_w, 0.0);
    let mut x;
    let left_r = Rect::from_min_max(left0, Pos2::new(steps.min.x - GAP, rect.max.y));
    if menus_on {
        let end = ui
            .scope_builder(egui::UiBuilder::new().max_rect(left_r), |ui| {
                ui.set_min_height(HEADER_H);
                crate::panels::menu_bar(ui, app, false)
            })
            .inner;
        out.menus = Some(Rect::from_min_max(left0, Pos2::new(end, rect.max.y)));
        x = end;
    } else {
        let r = Rect::from_min_size(
            Pos2::new(left0.x, rect.min.y + (HEADER_H - 30.0) / 2.0),
            egui::vec2(ICON_W + 6.0, 30.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            crate::panels::menu_bar(ui, app, true)
        });
        out.burger = Some(r);
        x = r.max.x;
    }
    if undo_on {
        let r = Rect::from_min_size(Pos2::new(x + GAP, rect.min.y), egui::vec2(undo_w, HEADER_H));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.spacing_mut().interact_size.y = 28.0;
                app.action_icon_button(ui, ActionId::Undo, Icon::Undo, false);
                app.action_icon_button(ui, ActionId::Redo, Icon::Redo, false);
            })
        });
        out.undo = Some(r);
        x = r.max.x;
    }
    let room = steps.min.x - GAP - (x + GAP);
    if name_on && room >= name_min {
        let name = app.file_name();
        let title = format!("{}{}", name, if app.doc.dirty() { " •" } else { "" });
        let font = egui::TextStyle::Body.resolve(ui.style());
        let mut job = egui::text::LayoutJob::single_section(
            title,
            egui::TextFormat {
                font_id: font,
                color: ui.visuals().strong_text_color(),
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: room,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let g = ui.painter().layout_job(job);
        let at = Pos2::new(x + GAP, rect.center().y - g.size().y / 2.0);
        let name_rect = Rect::from_min_size(at, g.size());
        out.name = Some(name_rect);
        if g.elided {
            ui.interact(
                name_rect,
                egui::Id::unique("header_filename"),
                Sense::hover(),
            )
            .on_hover_text(name);
        }
        ui.painter().galley(at, g, ui.visuals().strong_text_color());
    }

    // centre: the step tabs, then the command palette button
    let has_ops = !app.doc.data().ops.is_empty();
    let badge = if has_ops && app.gen_running() {
        OpsBadge::Updating
    } else if has_ops && app.gen_deferred() {
        OpsBadge::Stale
    } else {
        OpsBadge::None
    };
    if compact {
        ui.scope_builder(egui::UiBuilder::new().max_rect(steps), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.label(tab_label(app.ui.step, true))
                    .on_hover_text(tr(app.ui.step.label()));
                let _button = overflow(ui, |ui| {
                    // the step tabs this menu stands in for count as the header, as the tabs themselves do
                    let _surface =
                        crate::usage::MenuSurface::enter(patiocnc_core::usage::Surface::Header);
                    for id in [
                        ActionId::StepDesign,
                        ActionId::StepOperations,
                        ActionId::StepExport,
                    ] {
                        app.menu_item(ui, id);
                    }
                    ui.separator();
                    app.menu_item(ui, ActionId::Palette);
                    if generate {
                        app.menu_item(ui, ActionId::Generate);
                    }
                });
                // the narrow header keeps the Operations badge: out of date or updating shows on the menu that holds the tab
                if badge != OpsBadge::None {
                    let corner = Pos2::new(_button.max.x - 4.0, _button.min.y + 4.0);
                    ui.painter()
                        .circle_filled(corner, 3.5, ui.visuals().selection.bg_fill);
                }
                #[cfg(test)]
                {
                    out.overflow = Some(_button);
                }
            });
        });
    } else if let Some(id) = step_tabs(ui, steps, app.ui.step, badge, numbered) {
        app.run_action_from(&ctx, id, patiocnc_core::usage::Surface::Header);
    }
    crate::tour::note(&ctx, "steps", steps);
    let rx = steps.max.x + GAP;
    if cc_on {
        let r = Rect::from_min_size(
            Pos2::new(rx, rect.min.y + (HEADER_H - 28.0) / 2.0),
            egui::vec2(ICON_W, 28.0),
        );
        if search_button(
            ui,
            r,
            &format!(
                "{} ({})",
                tr("Command palette"),
                crate::app::actions::key_text(crate::app::actions::action(
                    crate::app::actions::ActionId::Palette
                ))
            ),
        ) {
            let ctx = ctx.clone();
            app.run_action_from(
                &ctx,
                ActionId::Palette,
                patiocnc_core::usage::Surface::Header,
            );
        }
        out.command_center = Some(r);
    }

    let mut edge = ctl.min.x;
    for (id, w) in [
        (ActionId::Export, export_w),
        (ActionId::Checks, checks_w),
        (ActionId::Generate, generate_w),
    ] {
        if id == ActionId::Generate && !generate_on {
            continue;
        }
        edge -= GAP + w;
        let r = Rect::from_min_size(Pos2::new(edge, rect.min.y), egui::vec2(w, HEADER_H));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            let primary = match app.ui.step {
                Step::Export => ActionId::Export,
                _ => ActionId::Generate,
            };
            if id == ActionId::Export && export_icon {
                app.action_icon_button(ui, id, Icon::Export, id == primary);
            } else {
                let label = tr(actions::action(id).label);
                let button = if id == primary {
                    crate::theme::components::primary(ui, label)
                } else {
                    egui::Button::new(label)
                };
                ui.spacing_mut().button_padding.x = HEADER_PAD;
                ui.spacing_mut().interact_size.y = crate::theme::CONTROL_HEIGHT;
                ui.horizontal_centered(|ui| {
                    if id == ActionId::Checks {
                        return app.checks_button(ui, w);
                    }
                    app.action_button(
                        ui,
                        id,
                        button.min_size(egui::vec2(w, crate::theme::CONTROL_HEIGHT)),
                    );
                });
            }
        });
        match id {
            ActionId::Checks => out.checks = r,
            ActionId::Export => out.export = r,
            _ => out.generate = Some(r),
        }
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("header_layout"), out));
    out
}

/// The badge of the `Operations` tab.
#[derive(Clone, Copy, PartialEq, Debug)]
enum OpsBadge {
    None,
    /// Toolpaths are out of date and wait (edited in Design): a dot.
    Stale,
    /// Toolpaths are being worked out: a spinner.
    Updating,
}

/// The segmented control of the three steps. Returns the action of the step clicked (`Ctrl+1/2/3`).
fn step_tabs(ui: &mut Ui, r: Rect, now: Step, badge: OpsBadge, numbered: bool) -> Option<ActionId> {
    let vis = ui.visuals().clone();
    ui.painter()
        .rect_filled(r, crate::theme::radius::M, vis.widgets.inactive.bg_fill);
    let mut x = r.min.x + 3.0;
    let mut clicked = None;
    for step in STEPS {
        let label = tab_label(step, numbered);
        let w = text_w(ui, label) + 2.0 * STEP_PAD + 4.0;
        let cell =
            Rect::from_min_size(Pos2::new(x, r.min.y + 3.0), egui::vec2(w, r.height() - 6.0));
        x += w;
        let id = match step {
            Step::Design => ActionId::StepDesign,
            Step::Operations => ActionId::StepOperations,
            Step::Export => ActionId::StepExport,
        };
        let a = actions::action(id);
        let resp = ui.interact(
            cell,
            egui::Id::unique(("step_tab", step.as_str())),
            Sense::click(),
        );
        // one translatable pattern, so a language can put the step, its description and its keys in its own order
        let resp = resp.on_hover_text(patiocnc_core::i18n::tr_f(
            "{step} — {tip} ({keys})",
            &[
                ("step", &tr(step.label())),
                ("tip", &tr(a.tip.unwrap_or(a.label))),
                ("keys", &actions::key_text(a)),
            ],
        ));
        let on = now == step;
        if on {
            ui.painter()
                .rect_filled(cell, crate::theme::radius::M, vis.selection.bg_fill);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(cell, crate::theme::radius::M, vis.widgets.hovered.bg_fill);
        }
        let col = if on {
            vis.selection.stroke.color
        } else {
            vis.text_color()
        };
        ui.painter().text(
            cell.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::TextStyle::Button.resolve(ui.style()),
            col,
        );
        // the badges sit in the top right corner of the tab
        let corner = Pos2::new(cell.max.x - 6.0, cell.min.y + 6.0);
        if step == Step::Operations && badge == OpsBadge::Stale {
            ui.painter()
                .circle_filled(corner, 3.5, if on { col } else { vis.selection.bg_fill });
        }
        if step == Step::Operations && badge == OpsBadge::Updating {
            let t = ui.input(|i| i.time) as f32;
            ui.painter().add(egui::Shape::line(
                (0..8)
                    .map(|k| {
                        let a = t * 6.0 + k as f32 * 0.6;
                        corner + egui::vec2(a.cos(), a.sin()) * 3.5
                    })
                    .collect(),
                Stroke::new(1.5_f32, col),
            ));
            ui.ctx().request_repaint();
        }
        if resp.clicked() {
            clicked = Some(id);
        }
    }
    clicked
}

/// The command palette button beside the step tabs (VS Code's Command Center): a painted magnifier.
fn search_button(ui: &mut Ui, r: Rect, tip: &str) -> bool {
    let resp = ui
        .interact(r, egui::Id::unique("command_center"), Sense::click())
        .on_hover_text(tip);
    let vis = ui.visuals();
    if resp.hovered() {
        ui.painter()
            .rect_filled(r, crate::theme::radius::M, vis.widgets.hovered.bg_fill);
    }
    let col = vis.text_color();
    let c = r.center() + egui::vec2(-2.0, -2.0);
    ui.painter()
        .circle_stroke(c, 5.5, Stroke::new(1.6_f32, col));
    ui.painter().line_segment(
        [c + egui::vec2(4.0, 4.0), c + egui::vec2(8.0, 8.0)],
        Stroke::new(1.8_f32, col),
    );
    resp.clicked()
}

/// A small window glyph with the left or right strip filled while that panel is visible.
/// One of the two panel buttons of the header.
fn panel_toggle(ui: &mut Ui, left: bool, on: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 28.0), Sense::click());
    let vis = ui.visuals().clone();
    if resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(1.0, 1.0)),
            crate::theme::radius::M,
            vis.widgets.hovered.bg_fill,
        );
    }
    let col = if on {
        vis.text_color()
    } else {
        vis.text_color().gamma_multiply(0.65)
    };
    let st = Stroke::new(1.5_f32, col);
    let body = Rect::from_center_size(rect.center(), egui::vec2(18.0, 14.0));
    let strip_w = 6.0;
    let strip = if left {
        Rect::from_min_size(body.min, egui::vec2(strip_w, body.height()))
    } else {
        Rect::from_min_size(
            Pos2::new(body.max.x - strip_w, body.min.y),
            egui::vec2(strip_w, body.height()),
        )
    };
    if on {
        ui.painter()
            .rect_filled(strip.shrink(1.0), 1.0, col.gamma_multiply(0.8));
    }
    ui.painter()
        .rect_stroke(body, crate::theme::radius::S, st, egui::StrokeKind::Middle);
    let x = if left { strip.max.x } else { strip.min.x };
    ui.painter().line_segment(
        [Pos2::new(x, body.min.y), Pos2::new(x, body.max.y)],
        Stroke::new(1.2_f32, col),
    );
    resp.on_hover_text(tip)
}

#[derive(Clone, Copy, PartialEq)]
enum WinIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn win_button(ui: &mut Ui, icon: WinIcon, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    let vis = ui.visuals().clone();
    if resp.hovered() || resp.is_pointer_button_down_on() {
        let c = if resp.is_pointer_button_down_on() {
            vis.widgets.active.bg_fill
        } else {
            vis.widgets.hovered.bg_fill
        };
        ui.painter().circle_filled(rect.center(), 12.0, c);
    }
    let st = Stroke::new(1.6_f32, vis.text_color());
    let c = rect.center();
    let p = ui.painter();
    match icon {
        WinIcon::Minimize => {
            p.line_segment([c + egui::vec2(-5.0, 3.0), c + egui::vec2(5.0, 3.0)], st);
        }
        WinIcon::Maximize => {
            p.rect_stroke(
                Rect::from_center_size(c, egui::vec2(10.0, 10.0)),
                1.5,
                st,
                egui::StrokeKind::Middle,
            );
        }
        WinIcon::Restore => {
            p.rect_stroke(
                Rect::from_center_size(c + egui::vec2(-1.0, 1.0), egui::vec2(8.0, 8.0)),
                1.5,
                st,
                egui::StrokeKind::Middle,
            );
            p.line_segment([c + egui::vec2(-1.0, -5.0), c + egui::vec2(5.0, -5.0)], st);
            p.line_segment([c + egui::vec2(5.0, -5.0), c + egui::vec2(5.0, 1.0)], st);
        }
        WinIcon::Close => {
            p.line_segment([c + egui::vec2(-4.5, -4.5), c + egui::vec2(4.5, 4.5)], st);
            p.line_segment([c + egui::vec2(-4.5, 4.5), c + egui::vec2(4.5, -4.5)], st);
        }
    }
    resp.on_hover_text(tip).clicked()
}

/// Resize from the window edges and corners, and draw the thin window outline.
pub fn edges(ctx: &egui::Context) {
    if is_maximized(ctx) {
        return;
    }
    let screen = ctx.content_rect();
    // outline
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("csd_outline"),
    ))
    .rect_stroke(
        screen.shrink(0.5),
        egui::CornerRadius::same(RADIUS as u8),
        Stroke::new(1.0_f32, Color32::from_black_alpha(70)),
        egui::StrokeKind::Middle,
    );

    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let (m, cm) = (5.0_f32, 14.0_f32);
    let left = pos.x - screen.min.x < m;
    let right = screen.max.x - pos.x < m;
    let top = pos.y - screen.min.y < m;
    let bottom = screen.max.y - pos.y < m;
    let near_x = |edge: f32| (pos.x - edge).abs() < cm;
    let near_y = |edge: f32| (pos.y - edge).abs() < cm;
    use ResizeDirection as D;
    let dir = if (left || top) && near_x(screen.min.x) && near_y(screen.min.y) && (left || top) {
        Some(D::NorthWest)
    } else if (right || top) && near_x(screen.max.x) && near_y(screen.min.y) && (right || top) {
        Some(D::NorthEast)
    } else if (left || bottom) && near_x(screen.min.x) && near_y(screen.max.y) && (left || bottom) {
        Some(D::SouthWest)
    } else if (right || bottom) && near_x(screen.max.x) && near_y(screen.max.y) && (right || bottom)
    {
        Some(D::SouthEast)
    } else if left {
        Some(D::West)
    } else if right {
        Some(D::East)
    } else if top {
        Some(D::North)
    } else if bottom {
        Some(D::South)
    } else {
        None
    };
    if let Some(d) = dir {
        ctx.set_cursor_icon(match d {
            D::North => CursorIcon::ResizeNorth,
            D::South => CursorIcon::ResizeSouth,
            D::East => CursorIcon::ResizeEast,
            D::West => CursorIcon::ResizeWest,
            D::NorthEast => CursorIcon::ResizeNorthEast,
            D::NorthWest => CursorIcon::ResizeNorthWest,
            D::SouthEast => CursorIcon::ResizeSouthEast,
            D::SouthWest => CursorIcon::ResizeSouthWest,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

/// Header row for dialogs: the title centred on the row's middle line and, when `closable`, a round
/// close button on the same line, followed by a thin divider. Returns true when close was clicked.
/// (egui's own window title bar can't centre its title and button in a custom-sized bar.)
pub fn dialog_header(ui: &mut Ui, title: &str, closable: bool) -> bool {
    dialog_header_inner(ui, title, closable, None::<fn(&mut Ui)>)
}

/// Has the dialog on layer `id` close as its close button does, when its header is drawn next.
pub fn close_dialog(ctx: &egui::Context, id: egui::Id) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("close_dialog"), (id, frame)));
    ctx.request_repaint();
}

/// The same header with a round "?" at its left end: hover it for `help`, the explanations that do not need to
/// stay on screen. It mirrors the close button at the right end.
pub fn dialog_header_help(
    ui: &mut Ui,
    title: &str,
    closable: bool,
    help: impl FnOnce(&mut Ui),
) -> bool {
    dialog_header_inner(ui, title, closable, Some(help))
}

fn dialog_header_inner(
    ui: &mut Ui,
    title: &str,
    closable: bool,
    help: Option<impl FnOnce(&mut Ui)>,
) -> bool {
    let h = 34.0;
    let (alloc, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::hover());
    // The header reaches the window's real right edge: a window grows to its widest content, which can be wider than the room the
    // header was offered, so last frame's window rectangle (less the frame's side margin and stroke) decides where the title is
    // centred, the close button sits and the divider ends. Nothing is allocated for it, so a window can still shrink again.
    let edge = ui
        .ctx()
        .memory(|m| m.area_rect(ui.layer_id().id))
        .map_or(alloc.max.x, |r| r.max.x - 13.0);
    let rect = Rect::from_min_max(alloc.min, Pos2::new(alloc.max.x.max(edge), alloc.max.y));
    #[cfg(test)]
    crate::audit::note(
        ui.ctx(),
        crate::audit::HeaderNote {
            title: title.to_string(),
            layer: ui.layer_id().id,
            header: rect,
            close: Rect::from_center_size(
                Pos2::new(rect.max.x - 15.0, rect.center().y),
                egui::vec2(28.0, 28.0),
            ),
            has_header: true,
        },
    );
    // the header is the handle that moves the dialog, where the dialog goes where it is put (`spot`): one that is anchored has no handle
    let key = ui.layer_id();
    let moves = ui
        .ctx()
        .data(|d| d.get_temp::<egui::Vec2>(shown_key(key)).is_some());
    let grab = moves.then(|| {
        ui.interact(
            rect,
            ui.scope_id().with(("dialog_drag", title)),
            Sense::drag(),
        )
        .on_hover_cursor(egui::CursorIcon::Grab)
    });
    if let Some(grab) = grab.filter(|g| g.dragged()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // a drag moves the dialog from where it is shown, which can differ from where it was put if the window got too small for that
        let shown = ui
            .ctx()
            .data(|d| {
                d.get_temp::<egui::Vec2>(shown_key(key))
                    .or_else(|| d.get_temp::<egui::Vec2>(dialog_key(key)))
            })
            .unwrap_or_default();
        let off = shown + grab.drag_delta();
        ui.ctx().data_mut(|d| d.insert_temp(dialog_key(key), off));
        ui.ctx().request_repaint();
    }
    let vis = ui.visuals().clone();
    let font = crate::theme::font(ui.ctx(), crate::theme::type_scale::BODY);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        title,
        font,
        vis.strong_text_color(),
    );
    let mut clicked = false;
    if closable {
        let b = Rect::from_center_size(
            Pos2::new(rect.max.x - 15.0, rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        let resp = ui.interact(
            b,
            ui.scope_id().with(("dialog_close", title)),
            Sense::click(),
        );
        if resp.hovered() || resp.is_pointer_button_down_on() {
            let c = if resp.is_pointer_button_down_on() {
                vis.widgets.active.bg_fill
            } else {
                vis.widgets.hovered.bg_fill
            };
            ui.painter().circle_filled(b.center(), 12.0, c);
        }
        let st = Stroke::new(1.6_f32, vis.text_color());
        let c = b.center();
        ui.painter()
            .line_segment([c + egui::vec2(-4.5, -4.5), c + egui::vec2(4.5, 4.5)], st);
        ui.painter()
            .line_segment([c + egui::vec2(-4.5, 4.5), c + egui::vec2(4.5, -4.5)], st);
        clicked = resp.on_hover_text(tr("Close")).clicked();
    }
    let asked = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::unique("close_dialog")));
    clicked |= closable && asked == Some((key.id, ui.ctx().cumulative_frame_nr()));
    if let Some(help) = help {
        let b = Rect::from_center_size(
            Pos2::new(rect.min.x + 15.0, rect.center().y),
            egui::vec2(28.0, 28.0),
        );
        crate::theme::components::help_mark(ui, b, help);
    }
    // divider spanning the full dialog width (through the window's padding)
    let y = rect.max.y + 2.0;
    ui.painter().line_segment(
        [
            Pos2::new(rect.min.x - 12.0, y),
            Pos2::new(rect.max.x + 12.0, y),
        ],
        vis.widgets.noninteractive.bg_stroke,
    );
    ui.add_space(8.0);
    clicked
}

pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::symmetric(12, 6))
}

/// What was pressed in the row of buttons under a dialog.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Footer {
    pub go: bool,
    pub leave: bool,
}

/// The row of buttons under a dialog, from the right: `go`, which does what the dialog is for, and `leave`. `why` says why it cannot
/// be done yet. Enter presses `go` ([`enter`]); Esc is the dialog's own.
pub fn footer(ui: &mut Ui, go: egui::Button, why: Option<&str>, leave: &str) -> Footer {
    let enter = enter(ui);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            let pressed = ui
                .add_enabled(why.is_none(), go)
                .on_disabled_hover_text(why.unwrap_or_default())
                .clicked();
            Footer {
                go: pressed || (enter && why.is_none()),
                leave: ui.button(leave).clicked(),
            }
        },
    )
    .inner
}

/// Says in this frame that the command palette is open: the keys are for it, not for the windows under it, which are drawn earlier.
pub fn palette_open(ctx: &egui::Context) {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("palette_open"), now));
}

fn under_palette(ctx: &egui::Context) -> bool {
    let at: Option<u64> = ctx.data(|d| d.get_temp(egui::Id::unique("palette_open")));
    at.is_some_and(|at| at + 1 >= ctx.cumulative_frame_nr())
}

/// Whether Esc leaves the dialog that asks, which then is the only one it leaves.
pub fn escape(ctx: &egui::Context) -> bool {
    !crate::widgets::any_popup_open(ctx)
        && !under_palette(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// Whether Enter confirms the dialog `ui` is in. Not while a control has the keyboard, in the dialog or beside it: there it ends the
/// typing or presses that control. And not in its first frame, when it is the Enter that opened it.
pub fn enter(ui: &Ui) -> bool {
    let (ctx, layer) = (ui.ctx(), ui.layer_id());
    let busy = ctx.memory(|m| m.focused()).is_some();
    let (key, now) = (
        egui::Id::unique(("dialog_enter", layer.id)),
        ctx.cumulative_frame_nr(),
    );
    let before: Option<(u64, bool)> = ctx.data(|d| d.get_temp(key));
    ctx.data_mut(|d| d.insert_temp(key, (now, busy)));
    !busy
        && before.is_some_and(|(frame, busy)| frame + 1 >= now && !busy)
        && !crate::widgets::any_popup_open(ctx)
        && !under_palette(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}

/// What [`footer`] takes below a [`scroll`], with the space over it: what the scrolling part leaves free for it, so that the buttons
/// stay on screen in a low window.
pub fn footer_room(ui: &Ui) -> f32 {
    let s = ui.spacing();
    8.0 + s.interact_size.y + 2.0 * s.item_spacing.y
}

/// The body of a dialog below its pinned header: it scrolls when the window is too short to show all of it.
/// `reserve` is the height taken by everything else in the dialog (header, padding, any pinned footer). A dialog with only the
/// header reserves 96: the program's header bar (36) and the dialog's header, frame margins and border (60; egui counts the
/// border into the frame's size since 0.31). The dialog audit checks that a long dialog stays on a 640-point high screen.
pub fn scroll<R>(ui: &mut Ui, reserve: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    // (two points for the border, which egui counts into the size of the window)
    let h = (ui.ctx().content_rect().height() - reserve - 2.0).max(160.0);
    // A window starts out 420 points tall and only grows to what its content asked for, and a scroll area asks for no more
    // than it is offered, so it would stay stuck at 420. Giving it its own room of `h` lets it take exactly what the content
    // needs, up to the window's height, and scroll only beyond that.
    ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
        egui::ScrollArea::vertical()
            .max_height(h)
            .auto_shrink([false, true])
            .show_following(ui, add)
            .inner
    })
    .inner
}

/// The layer egui draws `egui::Window::new(title)` on. egui makes the id from the title's text, which is an `Option` (a title can be
/// only an icon): the id of the bare title is another one, and what is kept under it is never found again.
pub(crate) fn window_layer(title: &str) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, egui::Id::unique(Some(title)))
}

/// How far the user has moved a dialog from its starting spot: only dragging its header changes it.
fn dialog_key(layer: egui::LayerId) -> egui::Id {
    egui::Id::unique(("dialog_offset", layer))
}
/// How far from its starting spot the dialog is shown this frame: where it was put, kept inside the window.
fn shown_key(layer: egui::LayerId) -> egui::Id {
    egui::Id::unique(("dialog_shown_offset", layer))
}

/// Where the tool dialogs (array, surface, relief, text, edit points) open: at the top left of the drawing, under the palette and
/// the option bar that is showing, where the tools' own options appear.
pub fn anchor(app: &crate::app::App) -> Pos2 {
    if app.canvas.bars_bottom <= 0.0 {
        return Pos2::new(650.0, 300.0);
    }
    Pos2::new(app.canvas.canvas_left + 10.0, app.canvas.bars_bottom + 8.0)
}

/// A dialog's width: the same in every language. The side panels are widened for a language with longer words (`i18n::width_factor`) because
/// their layouts are fixed, but a dialog's controls fit in the English width in Italian too (the dialog audit checks it), and a window that
/// changed its size with the language would only waste room. A dialog whose content really is wider grows by itself.
pub fn dialog_w(base: f32) -> f32 {
    base.round()
}

/// Where a dialog may be as a whole: the whole window below the header.
pub fn dialog_bounds(ctx: &egui::Context) -> Rect {
    let mut r = ctx.content_rect();
    r.min.y = (r.min.y + HEADER_H).min(r.max.y);
    r
}

/// The height limits of a dialog the user can make taller or shorter (the tool library, the machines). egui keeps such a window no
/// taller than its bounds counting only the content, so with the frame's margins it came out a little taller than a small window and
/// was pushed up under the title bar, where its header was cut off. And a window that was squeezed by a small program window stayed
/// squeezed when the program window grew again. This keeps the whole dialog inside its bounds and gives it back the height it had
/// (or the one the user dragged it to) when there is room again.
pub fn tall_dialog<'a>(
    ctx: &egui::Context,
    title: &str,
    win: egui::Window<'a>,
    width: f32,
    default_h: f32,
) -> egui::Window<'a> {
    let layer = window_layer(title);
    let frame = dialog_frame(ctx);
    // the frame around the content: margins, the border, and a point to spare for rounding
    let edge = f32::from(frame.inner_margin.top)
        + f32::from(frame.inner_margin.bottom)
        + 2.0 * frame.stroke.width
        + 1.0;
    let max_h = (dialog_bounds(ctx).height() - edge).max(1.0);
    let (want_key, max_key) = (
        egui::Id::unique(("dialog_want_h", title)),
        egui::Id::unique(("dialog_max_h", title)),
    );
    let (want, last_max) = ctx.data(|d| (d.get_temp::<f32>(want_key), d.get_temp::<f32>(max_key)));
    let mut want = want.unwrap_or(default_h);
    let shown = ctx
        .memory(|m| m.area_rect(layer.id))
        .map(|r| r.height() - edge + 1.0);
    let mut win = win.max_height(max_h);
    if let (Some(h), Some(last)) = (shown, last_max) {
        if (last - max_h).abs() < 0.5 {
            // the program window kept its size: a different height is the user's (or the content's) doing, unless it is the limit
            if (h - want).abs() > 1.0 && h < max_h - 1.0 {
                want = h;
            }
        } else if max_h > last && h + 1.0 < want.min(max_h) {
            // the program window grew: back towards the height it had
            win = win.fixed_size([width, want.min(max_h)]);
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(want_key, want);
        d.insert_temp(max_key, max_h);
    });
    win
}

/// Whether the user has moved the dialog from its starting spot.
pub fn moved(ctx: &egui::Context, title: &str) -> bool {
    let off = ctx.data(|d| d.get_temp::<egui::Vec2>(dialog_key(window_layer(title))));
    off.is_some_and(|v| v != egui::Vec2::ZERO)
}

/// Where a dialog goes: its starting spot plus however far the user has dragged it by the header. The dialog as a whole (its borders,
/// not its anchor point) stays inside the window below the header, so it can go over the side panels and the 3D half.
pub fn spot(ctx: &egui::Context, title: &str, base: Pos2) -> Pos2 {
    let layer = window_layer(title);
    let off = ctx
        .data(|d| d.get_temp::<egui::Vec2>(dialog_key(layer)))
        .unwrap_or_default();
    let last_key = egui::Id::unique(("dialog_last_spot", title));
    let mut p = base + off;
    // where the dialog's borders were, relative to the anchor it was given last frame (any pivot works)
    let last = ctx.data(|d| d.get_temp::<Pos2>(last_key));
    let area = ctx.memory(|m| m.area_rect(layer.id));
    let b = dialog_bounds(ctx);
    if let (Some(prev), Some(r)) = (last, area) {
        let (lo, hi) = (r.min - prev, r.max - prev);
        p.x = p.x.min(b.max.x - hi.x).max(b.min.x - lo.x);
        p.y = p.y.min(b.max.y - hi.y).max(b.min.y - lo.y);
    } else {
        let s = b.shrink(30.0);
        p = Pos2::new(
            p.x.clamp(s.min.x, s.max.x.max(s.min.x)),
            p.y.clamp(s.min.y, s.max.y.max(s.min.y)),
        );
    }
    // only where it is shown is kept: where it was put stays as it was, so a dialog pushed in by a small window goes back to its place when
    // the window grows again (issue #37: it used to stay pushed in, at the bottom, until the program was restarted)
    ctx.data_mut(|d| {
        d.insert_temp(shown_key(layer), p - base);
        d.insert_temp(last_key, p);
    });
    p
}

// ---- Tab stays inside a dialog ----
// egui moves keyboard focus through every widget in the order they were made, dialogs and panels alike. Each dialog is bracketed
// by two invisible stops. Tab that reaches the end stop wraps to the first control, Shift+Tab that reaches the start stop wraps to
// the last. egui has no call to move focus by one step, so the wrap puts focus on the stop and has `tab_hook` send the key again.

const TAB_PENDING: &str = "tab_trap_pending";
const TAB_SHIFT: &str = "tab_trap_last_shift";
const TAB_SPIN: &str = "tab_trap_spin";

const KEYBOARD_FOCUS: &str = "keyboard_focus";
/// The parts of the main window Tab may visit (the two side panels), this frame; and whether Tab was pressed for this frame, and how many stops it has skipped.
const TAB_REGIONS: &str = "tab_regions";
/// The layers of the dialogs drawn this frame: floating things on the drawing (the tool palette, the zoom buttons) are not among them.
const TAB_DIALOGS: &str = "tab_dialogs";
const TAB_THIS_FRAME: &str = "tab_this_frame";
const TAB_HOPS: &str = "tab_hops";
/// The frame a point-drawing box was last open: it takes Tab for itself.
pub const DYN_ACTIVE: &str = "dyn_active";
/// (frame, the open dialog's start stop, whether the focus is inside it): the last dialog drawn, for `tab_hook`.
const OPEN_DIALOG: &str = "open_dialog_stop";

pub fn dialog_layer(ctx: &egui::Context) -> Option<egui::Id> {
    let (_, start, _) =
        ctx.data(|d| d.get_temp::<(u64, egui::Id, bool)>(egui::Id::unique(OPEN_DIALOG)))?;
    ctx.read_response(start).map(|r| r.layer_id.id)
}

/// Call before every frame (`eframe::App::raw_input_hook`): remembers which way Tab was pressed and sends the key a wrap asked for.
pub fn tab_hook(ctx: &egui::Context, raw: &mut egui::RawInput) {
    // what waits for a typed number comes to `tab_keys` when it is given to the window
    if !crate::widgets::typed::waiting(ctx) {
        tab_keys(ctx, raw);
    }
}

/// [`tab_hook`] for the events that the window is given now.
pub(crate) fn tab_keys(ctx: &egui::Context, raw: &mut egui::RawInput) {
    for e in &raw.events {
        // focus that came from the keyboard is drawn; a click on something does not make a ring
        match e {
            egui::Event::Key {
                key: egui::Key::Tab,
                pressed: true,
                ..
            } => ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique(KEYBOARD_FOCUS), true);
                d.insert_temp(egui::Id::unique("follow_focus_seen"), egui::Id::NULL);
            }),
            egui::Event::PointerButton { pressed: true, .. } => ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique(KEYBOARD_FOCUS), false);
            }),
            _ => {}
        }
        if let egui::Event::Key {
            key: egui::Key::Tab,
            pressed: true,
            modifiers,
            ..
        } = e
        {
            let s = modifiers.shift;
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique(TAB_SHIFT), s);
                d.insert_temp(egui::Id::unique(TAB_THIS_FRAME), true);
            });
        }
    }
    // Tab with nothing focused (a click on the drawing leaves it so), or with the focus outside the open dialog, goes to the dialog's
    // first control rather than to the panels behind it: it takes the Tab key out of this frame and has the next one send it again
    let now = ctx.cumulative_frame_nr();
    if let Some((stamp, start, inside)) =
        ctx.data(|d| d.get_temp::<(u64, egui::Id, bool)>(egui::Id::unique(OPEN_DIALOG)))
    {
        let tab = raw.events.iter().position(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    ..
                }
            )
        });
        // Child menus and combo boxes have their own foreground layer.
        // Leave focus there until the popup has finished handling the key.
        if let (Some(i), true, false) = (
            tab,
            now <= stamp + 2 && !crate::widgets::any_popup_open(ctx),
            inside,
        ) {
            if let egui::Event::Key { modifiers, .. } = raw.events.remove(i) {
                ctx.memory_mut(|m| m.request_focus(start));
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_PENDING), modifiers.shift));
                ctx.request_repaint();
            }
        }
    }
    // Enter the navigator directly, skipping the header and toolbars.
    let (dialog, dynin) = ctx.data(|d| {
        (
            d.get_temp::<(u64, egui::Id, bool)>(egui::Id::unique(OPEN_DIALOG))
                .is_some_and(|(st, _, _)| now <= st + 2),
            d.get_temp::<u64>(egui::Id::unique(DYN_ACTIVE))
                .is_some_and(|st| now <= st + 2),
        )
    });
    if !dialog && !dynin && crate::frame::enter_navigator(ctx, raw) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_THIS_FRAME), false));
    }
    if let Some(shift) = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(TAB_PENDING))) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_THIS_FRAME), true));
        let modifiers = if shift {
            egui::Modifiers::SHIFT
        } else {
            egui::Modifiers::NONE
        };
        raw.events.push(egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
    }
}

/// Names a part of the main window Tab may visit (call for each side panel, every frame, after `tab_regions_reset`).
pub fn allow_tab(ctx: &egui::Context, r: Rect) {
    ctx.data_mut(|d| {
        let mut v = d
            .get_temp::<Vec<Rect>>(egui::Id::unique(TAB_REGIONS))
            .unwrap_or_default();
        v.push(r);
        d.insert_temp(egui::Id::unique(TAB_REGIONS), v);
    });
}
pub fn allow_tab_in(ctx: &egui::Context, layer: egui::LayerId) {
    ctx.data_mut(|d| {
        if let Some(mut v) = d.get_temp::<Vec<egui::LayerId>>(egui::Id::unique(TAB_DIALOGS)) {
            v.push(layer);
            d.insert_temp(egui::Id::unique(TAB_DIALOGS), v);
        }
    });
}
/// Rings the control that just got the focus, as Tab does.
pub fn show_focus(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(KEYBOARD_FOCUS), true));
}
/// Frontmost dialog from the last pass, before this pass clears the layer list.
/// A floating side panel has its own Escape handling.
pub fn top_dialog(ctx: &egui::Context) -> Option<egui::Id> {
    let dialogs = ctx.data(|d| d.get_temp::<Vec<egui::LayerId>>(egui::Id::unique(TAB_DIALOGS)))?;
    ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| l.id != crate::frame::overlay_id() && dialogs.contains(l))
            .last()
            .map(|l| l.id)
    })
}

pub fn tab_regions_reset(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(TAB_REGIONS), Vec::<Rect>::new());
        d.insert_temp(egui::Id::unique(TAB_DIALOGS), Vec::<egui::LayerId>::new());
    });
}

/// Whether Tab may stop at this widget: anything in a window, popup or menu, and in the main window only the side panels. The menu,
/// the toolbars, the status bar and the drawing have shortcuts and the mouse.
fn tab_allowed(ctx: &egui::Context, id: egui::Id) -> bool {
    let Some(r) = ctx.read_response(id) else {
        return true;
    };
    if r.layer_id.order == egui::Order::Middle {
        return ctx
            .data(|d| d.get_temp::<Vec<egui::LayerId>>(egui::Id::unique(TAB_DIALOGS)))
            .is_none_or(|v| v.contains(&r.layer_id));
    }
    if r.layer_id.order != egui::Order::Background {
        return true;
    }
    let c = r.interact_rect.center();
    ctx.data(|d| d.get_temp::<Vec<Rect>>(egui::Id::unique(TAB_REGIONS)))
        .is_none_or(|v| v.iter().any(|x| x.contains(c)))
}

/// Call at the end of every frame: when Tab has landed on a control it may not visit, press it again (the same way a dialog wraps).
pub fn tab_skip(ctx: &egui::Context) {
    let pressed = ctx
        .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(TAB_THIS_FRAME)))
        .unwrap_or(false);
    let skipping = ctx
        .data(|d| d.get_temp::<u32>(egui::Id::unique(TAB_HOPS)))
        .unwrap_or(0)
        > 0;
    let kb = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(KEYBOARD_FOCUS)))
        .unwrap_or(false);
    if !pressed && !skipping && !kb {
        return;
    }
    let now = ctx.cumulative_frame_nr();
    if ctx
        .data(|d| d.get_temp::<u64>(egui::Id::unique(DYN_ACTIVE)))
        .is_some_and(|st| now <= st + 2)
    {
        return;
    }
    let done =
        |ctx: &egui::Context| ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_HOPS), 0u32));
    let Some(id) = ctx.memory(|m| m.focused()) else {
        // at the end of the whole order egui lets go of the focus for a frame before it starts again at the first control
        if pressed || skipping {
            let waited = ctx.data_mut(|d| {
                let n = d.get_temp::<u32>(egui::Id::unique(TAB_HOPS)).unwrap_or(0) + 1;
                d.insert_temp(egui::Id::unique(TAB_HOPS), n);
                n
            });
            if waited < 200 {
                ctx.request_repaint();
            } else {
                done(ctx);
            }
        }
        return;
    };
    // the focus moves a frame after the key, so this is checked every frame while the keyboard has the focus, not only when Tab was pressed
    if !kb || tab_allowed(ctx, id) {
        done(ctx);
        return;
    }
    let hops = ctx.data_mut(|d| {
        let n = d.get_temp::<u32>(egui::Id::unique(TAB_HOPS)).unwrap_or(0) + 1;
        d.insert_temp(egui::Id::unique(TAB_HOPS), n);
        n
    });
    if hops > 200 {
        ctx.memory_mut(|m| m.surrender_focus(id));
        done(ctx);
        return;
    }
    let shift = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(TAB_SHIFT)))
        .unwrap_or(false);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_PENDING), shift));
    ctx.request_repaint();
}

/// A ring round the control that has the keyboard focus, drawn after everything else so that every control shows it the same way, the
/// custom ones (tick boxes, icon buttons, the zero corner picker) included. Not while a text field is being typed in: it has its cursor.
pub fn focus_ring(ctx: &egui::Context) {
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return;
    };
    // A text field being typed in always shows its ring, however it got the focus: egui outlines a focused field in the colour
    // of selected text (the light text on the accent), which does not show on a white field.
    let field = egui::text_edit::TextEditState::load(ctx, id).is_some();
    let keyboard = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(KEYBOARD_FOCUS)))
        .unwrap_or(false);
    if !field && !(keyboard && tab_allowed(ctx, id)) {
        return;
    }
    let Some(r) = ctx.read_response(id) else {
        return;
    };
    let rect = r.interact_rect;
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let col = crate::theme::tokens(ctx).focus;
    let ring = Stroke::new(crate::theme::stroke::FOCUS, col);
    if field {
        // on the field's own outline, clipped to the part of it that is shown (a field in a scrolled list)
        ctx.layer_painter(r.layer_id)
            .with_clip_rect(rect.expand(ring.width))
            .rect_stroke(
                r.rect,
                crate::theme::radius::M,
                ring,
                egui::StrokeKind::Middle,
            );
    } else {
        ctx.layer_painter(r.layer_id).rect_stroke(
            rect.expand(2.0),
            crate::theme::radius::M,
            Stroke::new(2.0_f32, col),
            egui::StrokeKind::Middle,
        );
    }
}

/// Call at the end of a scroll area's contents: when Tab has just moved the focus to a control inside it, the area scrolls to show it
/// (egui does not, so Tab would land on controls that are cut off, with no ring in sight).
pub fn follow_focus(ui: &Ui) {
    let ctx = ui.ctx();
    if !ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(KEYBOARD_FOCUS)))
        .unwrap_or(false)
    {
        return;
    }
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return;
    };
    let seen = egui::Id::unique("follow_focus_seen");
    // only when the focus has just arrived: scrolling with the wheel afterwards must not be undone
    if ctx.data(|d| d.get_temp::<egui::Id>(seen)) == Some(id) {
        return;
    }
    let Some(r) = ctx.read_response(id) else {
        return;
    };
    if r.layer_id != ui.layer_id() || !ui.min_rect().contains_rect(r.rect) {
        return;
    }
    ui.scroll_to_rect(r.rect.expand(4.0), None);
    ctx.data_mut(|d| d.insert_temp(seen, id));
}

/// Scroll areas that follow the keyboard focus: `ScrollArea::vertical().show_following(ui, |ui| ...)`.
pub trait ShowFollowing {
    fn show_following<R>(
        self,
        ui: &mut Ui,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> egui::scroll_area::ScrollAreaOutput<R>;
}
impl ShowFollowing for egui::ScrollArea {
    fn show_following<R>(
        self,
        ui: &mut Ui,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> egui::scroll_area::ScrollAreaOutput<R> {
        self.show(ui, |ui| {
            let r = add(ui);
            follow_focus(ui);
            r
        })
    }
}

/// Wraps a dialog's contents so that Tab and Shift+Tab stay inside it: `.show(ctx, trapped(|ui| { ... }))`.
pub fn trapped<R>(f: impl FnOnce(&mut Ui) -> R) -> impl FnOnce(&mut Ui) -> R {
    trapped_if(true, f)
}

/// [`trapped`], but Tab from outside comes in only when `calls`: something else on screen is nearer.
pub fn trapped_if<R>(calls: bool, f: impl FnOnce(&mut Ui) -> R) -> impl FnOnce(&mut Ui) -> R {
    move |ui| {
        let (a, b) = (
            ui.scope_id().with("trap_start"),
            ui.scope_id().with("trap_end"),
        );
        let at = ui.min_rect().min;
        let start = tab_stop(ui, a, at);
        let r = f(ui);
        let end = tab_stop(ui, b, Pos2::new(at.x, ui.min_rect().max.y));
        {
            let ctx = ui.ctx();
            let inside = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| r.layer_id == ui.layer_id());
            let now = ctx.cumulative_frame_nr();
            if calls || inside {
                ctx.data_mut(|d| d.insert_temp(egui::Id::unique(OPEN_DIALOG), (now, a, inside)));
            }
            allow_tab_in(ctx, ui.layer_id());
        }
        if start.gained_focus() || end.gained_focus() {
            tab_wrap(ui.ctx(), a, b);
        }
        r
    }
}

/// Keeps Tab and Shift+Tab inside one card of a panel (an operation card): call `card_begin` before drawing it and `card_end` after.
/// The same two stops as a dialog's, without the dialog's own handling (the panel stays reachable with the mouse and the other panels
/// with Tab from outside). A card with nothing to focus must not get stops: Tab would bounce between them.
pub struct CardTrap {
    a: egui::Id,
    b: egui::Id,
    start: egui::Response,
}
pub fn card_begin(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug) -> CardTrap {
    let base = ui.scope_id().with(("card_trap", key));
    let (a, b) = (base.with("start"), base.with("end"));
    let at = ui.next_widget_position();
    CardTrap {
        a,
        b,
        start: tab_stop(ui, a, at),
    }
}
pub fn card_end(ui: &mut Ui, t: CardTrap) {
    let at = ui.next_widget_position();
    let end = tab_stop(ui, t.b, at);
    if t.start.gained_focus() || end.gained_focus() {
        tab_wrap(ui.ctx(), t.a, t.b);
    }
}

impl CardTrap {
    /// The keyboard goes into the card: to its first control, or to its last one after Shift+Tab.
    pub fn enter(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(self.a));
    }
}

fn tab_stop(ui: &mut Ui, id: egui::Id, at: Pos2) -> egui::Response {
    ui.interact(
        Rect::from_min_size(at, egui::Vec2::ZERO),
        id,
        Sense::FOCUSABLE,
    )
}

fn tab_wrap(ctx: &egui::Context, start: egui::Id, end: egui::Id) {
    let shift = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique(TAB_SHIFT)))
        .unwrap_or(false);
    let now = ctx.cumulative_frame_nr();
    // a dialog with nothing to focus would bounce between its stops for ever
    let spin = ctx.data_mut(|d| {
        let (last, n) = d
            .get_temp::<(u64, u32)>(egui::Id::unique(TAB_SPIN))
            .unwrap_or((0, 0));
        let n = if now <= last + 3 { n + 1 } else { 0 };
        d.insert_temp(egui::Id::unique(TAB_SPIN), (now, n));
        n
    });
    if spin >= 4 {
        ctx.memory_mut(|m| {
            m.surrender_focus(start);
            m.surrender_focus(end);
        });
        return;
    }
    ctx.memory_mut(|m| m.request_focus(if shift { end } else { start }));
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(TAB_PENDING), shift));
    ctx.request_repaint();
}

#[cfg(test)]
mod trap_tests {
    use super::*;
    use egui::{Event, Key, Modifiers};

    struct Rig {
        ctx: egui::Context,
        time: f64,
        ids: Vec<egui::Id>,
        rings: usize,
        /// the dialog's middle button is greyed out
        two_off: bool,
    }
    impl Rig {
        fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
            self.time += 0.1;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(500.0, 400.0))),
                time: Some(self.time),
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            tab_hook(&self.ctx, &mut input);
            let ids = &mut self.ids;
            let two_off = self.two_off;
            let out = crate::headless::run_ui(&self.ctx, input, |root| {
                let ctx = &root.ctx().clone();
                ids.clear();
                egui::CentralPanel::default().show(root, |ui| {
                    let r = ui.button("before");
                    ids.push(r.id);
                });
                egui::Window::new("d").show(
                    ctx,
                    trapped(|ui| {
                        for n in ["one", "two", "three"] {
                            let r = ui.add_enabled(!(two_off && n == "two"), egui::Button::new(n));
                            ids.push(r.id);
                        }
                    }),
                );
                egui::Panel::bottom("p").show(root, |ui| {
                    let r = ui.button("after");
                    ids.push(r.id);
                });
                focus_ring(ctx);
            });
            let col = crate::theme::tokens(&self.ctx).focus;
            fn rings(s: &egui::Shape, col: egui::Color32, n: &mut usize) {
                match s {
                    egui::Shape::Rect(r)
                        if r.stroke.width == 2.0
                            && r.stroke.color == col
                            && r.fill == egui::Color32::TRANSPARENT =>
                    {
                        *n += 1
                    }
                    egui::Shape::Vec(v) => {
                        for x in v {
                            rings(x, col, n);
                        }
                    }
                    _ => {}
                }
            }
            self.rings = 0;
            for c in &out.shapes {
                rings(&c.shape, col, &mut self.rings);
            }
        }
        fn tab(&mut self, shift: bool) {
            let m = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            self.frame(
                vec![Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                }],
                m,
            );
            for _ in 0..6 {
                self.frame(vec![], m);
            }
        }
        fn at(&self) -> Option<usize> {
            self.ids
                .iter()
                .position(|i| self.ctx.memory(|m| m.has_focus(*i)))
        }
    }

    #[test]
    fn a_dialog_pushed_in_by_a_small_window_goes_back_when_the_window_grows() {
        // issue #37: the push used to be kept as if the user had dragged the dialog there, until the program was restarted
        let ctx = egui::Context::default();
        let frame = |w: f32, h: f32| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, h))),
                ..Default::default()
            };
            let mut at = Pos2::ZERO;
            for _ in 0..3 {
                let _ = crate::headless::run_pass(&ctx, input.clone(), |ctx| {
                    let p = spot(ctx, "Big dialog", Pos2::new(560.0, 120.0));
                    let r = egui::Window::new("Big dialog")
                        .title_bar(false)
                        .resizable(false)
                        .constrain_to(dialog_bounds(ctx))
                        .current_pos(p)
                        .show(ctx, |ui| {
                            ui.allocate_space(egui::vec2(420.0, 500.0));
                        });
                    at = r.unwrap().response.rect.min;
                });
            }
            at
        };
        let roomy = frame(1500.0, 1000.0);
        let small = frame(800.0, 520.0);
        assert!(
            small.x < roomy.x - 1.0 && small.y < roomy.y - 1.0,
            "the small window pushes it in: {roomy:?} {small:?}"
        );
        let again = frame(1500.0, 1000.0);
        assert!(
            (again - roomy).length() < 1.0,
            "back where it was: {roomy:?} then {again:?}"
        );
    }

    #[test]
    fn tab_stays_inside_a_card_both_ways() {
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut ids: Vec<egui::Id> = vec![];
        let mut frame = |ids: &mut Vec<egui::Id>, focus: Option<usize>, tab: Option<bool>| {
            time += 0.1;
            let m = if tab == Some(true) {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            let events = if tab.is_some() {
                vec![Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                }]
            } else {
                vec![]
            };
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(500.0, 400.0))),
                time: Some(time),
                events: std::iter::once(egui::Event::ModifiersChanged(m))
                    .chain(events)
                    .collect(),
                ..Default::default()
            };
            tab_hook(&ctx, &mut input);
            let prev = ids.clone();
            let _ = crate::headless::run_ui(&ctx, input, |root| {
                let ctx = &root.ctx().clone();
                ids.clear();
                egui::CentralPanel::default().show(root, |ui| {
                    for card in 0..2 {
                        let t = card_begin(ui, card);
                        for n in 0..2 {
                            let r = ui.button(format!("c{card}b{n}"));
                            ids.push(r.id);
                        }
                        card_end(ui, t);
                    }
                });
                if let Some(f) = focus {
                    if let Some(id) = prev.get(f) {
                        ctx.memory_mut(|m| m.request_focus(*id));
                    }
                }
            });
        };
        let at = |ids: &Vec<egui::Id>| ids.iter().position(|i| ctx.memory(|m| m.has_focus(*i)));
        frame(&mut ids, None, None);
        frame(&mut ids, Some(0), None);
        frame(&mut ids, None, None);
        assert_eq!(at(&ids), Some(0));
        let mut press = |ids: &mut Vec<egui::Id>, shift: bool| {
            frame(ids, None, Some(shift));
            for _ in 0..8 {
                frame(ids, None, None);
            }
        };
        press(&mut ids, false);
        assert_eq!(
            at(&ids),
            Some(1),
            "Tab goes to the next control of the card"
        );
        press(&mut ids, false);
        assert_eq!(
            at(&ids),
            Some(0),
            "Tab at the end of the card wraps to its first control, not into the next card"
        );
        press(&mut ids, true);
        assert_eq!(
            at(&ids),
            Some(1),
            "Shift+Tab at the start wraps to the last control of the card"
        );
    }

    #[test]
    fn tab_wraps_inside_the_dialog_both_ways() {
        let mut r = Rig {
            ctx: egui::Context::default(),
            time: 0.0,
            ids: vec![],
            rings: 0,
            two_off: false,
        };
        r.frame(vec![], Modifiers::NONE);
        r.ctx.memory_mut(|m| m.request_focus(r.ids[1]));
        r.frame(vec![], Modifiers::NONE);
        assert_eq!(r.at(), Some(1));
        r.tab(false);
        assert_eq!(r.at(), Some(2));
        r.tab(false);
        assert_eq!(r.at(), Some(3));
        r.tab(false);
        assert_eq!(
            r.at(),
            Some(1),
            "Tab from the last control comes back to the first, not to the panel behind"
        );
        r.tab(true);
        assert_eq!(
            r.at(),
            Some(3),
            "Shift+Tab from the first control goes to the last"
        );
        r.tab(true);
        assert_eq!(r.at(), Some(2));
    }

    /// egui 0.27 gave a greyed-out control the Tab focus for a frame and then dropped it, so Tab could not get past it; since 0.28
    /// (`interested_in_focus` needs an enabled widget) Tab skips it.
    #[test]
    fn tab_skips_a_greyed_out_button() {
        let mut r = Rig {
            ctx: egui::Context::default(),
            time: 0.0,
            ids: vec![],
            rings: 0,
            two_off: true,
        };
        r.frame(vec![], Modifiers::NONE);
        r.ctx.memory_mut(|m| m.request_focus(r.ids[1]));
        r.frame(vec![], Modifiers::NONE);
        r.tab(false);
        assert_eq!(r.at(), Some(3), "Tab goes past the greyed-out button");
        r.tab(true);
        assert_eq!(r.at(), Some(1), "and Shift+Tab back past it");
    }

    #[test]
    fn the_control_that_tab_reaches_gets_a_ring_and_a_click_takes_it_away() {
        let mut r = Rig {
            ctx: egui::Context::default(),
            time: 0.0,
            ids: vec![],
            rings: 0,
            two_off: false,
        };
        r.frame(vec![], Modifiers::NONE);
        assert_eq!(r.rings, 0, "no ring before anything has focus");
        r.ctx.memory_mut(|m| m.request_focus(r.ids[1]));
        r.frame(vec![], Modifiers::NONE);
        assert_eq!(r.rings, 0, "focus that did not come from Tab is not drawn");
        r.tab(false);
        assert_eq!(r.at(), Some(2));
        assert_eq!(r.rings, 1, "Tab puts one ring round the control");
        r.frame(
            vec![Event::PointerButton {
                pos: Pos2::new(5.0, 5.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            }],
            Modifiers::NONE,
        );
        assert_eq!(r.rings, 0, "a click takes it away");
    }

    #[test]
    fn tab_scrolls_a_scroll_area_to_the_control_that_got_the_focus() {
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut ids: Vec<egui::Id> = vec![];
        let mut tops: Vec<f32> = vec![];
        let mut run = |events: Vec<egui::Event>, ids: &mut Vec<egui::Id>| -> f32 {
            time += 0.1;
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            tab_hook(&ctx, &mut input);
            let mut off = 0.0;
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ids.clear();
                    let o = egui::ScrollArea::vertical()
                        .max_height(100.0)
                        .auto_shrink([false, false])
                        .show_following(ui, |ui| {
                            for n in 0..30 {
                                let r = ui.button(format!("button {n}"));
                                ids.push(r.id);
                            }
                        });
                    off = o.state.clamped_offset().y;
                });
            });
            off
        };
        run(vec![], &mut ids);
        let tab = || egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        ctx.memory_mut(|m| m.request_focus(ids[0]));
        run(vec![], &mut ids);
        let mut last = 0.0;
        for _ in 0..12 {
            run(vec![tab()], &mut ids);
            last = run(vec![], &mut ids);
        }
        assert!(
            last > 40.0,
            "twelve Tabs later the list must have scrolled with the focus: offset {last}"
        );
        let _ = &mut tops;
    }
}

#[cfg(test)]
mod tests;

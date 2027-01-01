//! The command palette (`Ctrl+K`): a search over the actions of the action list (`app::actions::ACTIONS`) that have palette words.
use crate::app::actions::{self, ActionId, ACTIONS};
use crate::app::App;
use eframe::egui::{self, Key};
use patiocnc_core::i18n::tr;

#[derive(Default)]
pub struct State {
    pub open: bool,
    query: String,
    index: usize,
    focus: bool,
    /// How many actions the list showed in the last frame (the usage recorder tells a search with no match from one given up).
    pub shown: usize,
}

impl State {
    /// Opens the palette with an empty search, or closes it.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.focus = true;
        self.query.clear();
        self.index = 0;
    }

    /// Whether something was typed in the search (never what: the usage recorder only needs to know there was a search).
    pub fn has_query(&self) -> bool {
        !self.query.trim().is_empty()
    }
}

fn matches(query: &str, label: &str, aliases: &str) -> bool {
    let hay = format!("{label} {aliases}").to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| hay.contains(word))
}

/// The actions the palette lists for `query`, in the order of the action list.
fn rows(app: &App, query: &str) -> Vec<ActionId> {
    ACTIONS
        .iter()
        .filter_map(|a| a.palette.map(|w| (a, w)))
        .filter(|(a, w)| matches(query, &format!("{} {}", actions::label(app, a), a.label), w))
        .map(|(a, _)| a.id)
        .collect()
}

pub fn window(ctx: &egui::Context, app: &mut App) {
    if !app.ui.commands.open {
        return;
    }
    crate::csd::palette_open(ctx);
    let (run, down, up, escape) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::NONE, Key::Enter),
            i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
            i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
            i.consume_key(egui::Modifiers::NONE, Key::Escape),
        )
    });
    let mut chosen = None;
    let mut close = false;
    egui::Area::new(egui::Id::unique("commands_shield"))
        .order(egui::Order::Foreground)
        .fixed_pos(ctx.content_rect().min)
        .show(ctx, |ui| {
            let (r, _) =
                ui.allocate_exact_size(ctx.content_rect().size(), egui::Sense::click_and_drag());
            ui.painter()
                .rect_filled(r, 0.0, crate::theme::tokens(ctx).scrim);
        });
    egui::Area::new(egui::Id::unique("command_palette"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 90.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(
                ui,
                crate::csd::trapped(|ui| {
                    ui.set_width(crate::csd::dialog_w(440.0));
                    if crate::csd::dialog_header(ui, tr("Command palette"), true) {
                        close = true;
                    }
                    let r = crate::theme::components::field(
                        ui,
                        egui::TextEdit::singleline(&mut app.ui.commands.query)
                            .hint_text(tr("Search commands…"))
                            .desired_width(f32::INFINITY),
                    );
                    if app.ui.commands.focus || !ctx.egui_wants_keyboard_input() {
                        r.request_focus();
                        app.ui.commands.focus = false;
                    }
                    if r.changed() {
                        app.ui.commands.index = 0;
                    }
                    let rows = rows(app, &app.ui.commands.query);
                    app.ui.commands.shown = rows.len();
                    if rows.is_empty() {
                        ui.weak(tr("No matching commands"));
                    } else {
                        app.ui.commands.index = app.ui.commands.index.min(rows.len() - 1);
                        if down {
                            app.ui.commands.index = (app.ui.commands.index + 1) % rows.len();
                        }
                        if up {
                            app.ui.commands.index =
                                (app.ui.commands.index + rows.len() - 1) % rows.len();
                        }
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for (i, id) in rows.iter().enumerate() {
                                    let a = actions::action(*id);
                                    let why = (a.why)(app);
                                    let selected = i == app.ui.commands.index;
                                    let text = match a.checked {
                                        Some(on) => format!(
                                            "{} {}",
                                            if on(app) { "☑" } else { "☐" },
                                            actions::label(app, a)
                                        ),
                                        None => actions::label(app, a),
                                    };
                                    let r = ui
                                        .add_enabled(
                                            why.is_none(),
                                            egui::Button::selectable(selected, text),
                                        )
                                        .on_disabled_hover_text(why.unwrap_or_default());
                                    if r.clicked() {
                                        chosen = Some(*id);
                                    }
                                    if selected {
                                        r.scroll_to_me(Some(egui::Align::Center));
                                    }
                                }
                            });
                        if run {
                            let id = rows[app.ui.commands.index];
                            if (actions::action(id).why)(app).is_none() {
                                chosen = Some(id);
                            }
                        }
                    }
                    ui.weak(tr("↑ ↓ choose · Enter run · Esc close"));
                }),
            );
        });
    if escape {
        close = true;
    }
    if close || chosen.is_some() {
        app.ui.commands.open = false;
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }
    if let Some(id) = chosen {
        app.run_action_from(ctx, id, patiocnc_core::usage::Surface::Palette);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Mode, Step};

    #[test]
    fn enter_runs_the_filtered_command_before_text_edit_consumes_it() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.ui.commands.open = true;
        app.ui.commands.query = "add pocket".into();
        app.doc.replace(
            patiocnc_core::load_project(include_str!(
                "../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        // the selection names shape ids: pick the loaded rectangle so "Add pocket operation" can run
        let first = app.doc.data().loops[0].id;
        app.doc.set_selection([first].into_iter().collect());
        let count = app.doc.data().ops.len();
        for _ in 0..3 {
            let _ =
                crate::headless::run_pass(&ctx, Default::default(), |ctx| window(ctx, &mut app));
        }
        let _ = crate::headless::run_pass(
            &ctx,
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| window(ctx, &mut app),
        );
        assert!(!app.ui.commands.open);
        assert_eq!(app.doc.data().ops.len(), count + 1);
        assert_eq!(
            app.ui.step,
            Step::Operations,
            "an operation is added in Operations"
        );
        assert_eq!(app.doc.data().loops.len(), 2);
        app.do_undo();
        assert_eq!(app.doc.data().ops.len(), count);
    }

    #[test]
    fn drawing_command_leaves_node_edit_and_selection_tools() {
        let ctx = egui::Context::default();
        let mut app = App::new(None);
        app.canvas.node_edit = Some(patiocnc_core::ids::ObjectId::NONE);
        app.doc.sel_mut().insert(patiocnc_core::ids::ObjectId::NONE);
        app.open_tool_window(crate::app::ToolWin::Shape(patiocnc_core::tools::offset::ID));
        app.run_action(&ctx, ActionId::ToolRect);
        assert_eq!(app.canvas.mode, Mode::Rect);
        assert!(app.canvas.node_edit.is_none() && app.doc.selection().is_empty());
        assert!(app.tools.host.open.is_none());
    }

    #[test]
    fn search_aliases_and_selection_guards() {
        assert!(matches(
            "flip x",
            "Mirror horizontally",
            "flip horizontal x"
        ));
        assert!(matches("pocket", "Add pocket operation", "cut"));
        assert!(!matches("pocket drill", "Add pocket operation", "cut"));
        let app = App::new(None);
        assert!(rows(&app, "flip x").contains(&ActionId::MirrorX));
        assert!(
            rows(&app, "ctrl+k").is_empty(),
            "the palette does not list itself"
        );
        let why = |id| (actions::action(id).why)(&app);
        assert!(
            why(ActionId::MirrorX).is_some()
                && why(ActionId::AddPocket).is_some()
                && why(ActionId::Stock).is_none()
        );
    }

    #[test]
    fn every_action_but_the_palette_itself_is_in_the_palette() {
        let missing: Vec<ActionId> = ACTIONS
            .iter()
            .filter(|a| a.palette.is_none() && a.id != ActionId::Palette)
            .map(|a| a.id)
            .collect();
        assert!(missing.is_empty(), "no palette words: {missing:?}");
    }
}

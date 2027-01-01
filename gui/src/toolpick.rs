//! The tool field of an operation: a button that opens a panel with a search box on top and the tools below it, grouped by
//! unit and type. Typing narrows the list (all words must match the name, type or size); Enter takes the first match.
use crate::csd::ShowFollowing;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::Tool;
use patiocnc_core::toollib;

/// What the user chose in the panel.
pub enum Picked {
    Tool(String),
    Manage,
}

/// Plain quote instead of the inch sign, which the default font cannot draw.
fn clean(s: &str) -> String {
    s.replace('″', "\"")
}

/// A tool's line in the list. Many names already carry the size, as in "90° V-bit (6 mm)", and then it is not repeated.
pub fn tool_line(t: &Tool) -> String {
    let (name, dia) = (clean(&t.name), toollib::fmt_dia(t.dia, &t.sys, true));
    if name.contains(&dia) {
        name
    } else {
        format!("{name}  ({dia})")
    }
}

/// True when every word of `words` (lower case) is found in the tool's name, type, size or notes.
pub fn matches(t: &Tool, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {} {}",
        t.name,
        toollib::shape_label(&t.shape),
        toollib::category(&t.shape).1,
        toollib::fmt_dia(t.dia, &t.sys, false),
        t.dia,
        t.notes
    )
    .to_lowercase()
    .replace(['\u{2033}', '″'], "\"");
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// The two lists at the top of the picker: the tools of `list` in the rack (in slot order, with their slot), and the other tools the job
/// uses (in the order of `used`). Each tool is listed once.
fn top_lists<'a, 'b>(
    rack: &[(String, u16)],
    used: &[String],
    list: &'b [&'a Tool],
) -> (Vec<(&'b &'a Tool, u16)>, Vec<&'b &'a Tool>) {
    let mut slots: Vec<&(String, u16)> = rack.iter().collect();
    slots.sort_by_key(|(_, n)| *n);
    let mut in_rack: Vec<(&'b &'a Tool, u16)> = Vec::new();
    for (id, n) in slots {
        if in_rack.iter().any(|(t, _)| &t.id == id) {
            continue;
        }
        if let Some(t) = list.iter().find(|t| &t.id == id) {
            in_rack.push((t, *n));
        }
    }
    let job = job_list(used, list)
        .into_iter()
        .filter(|t| !in_rack.iter().any(|(r, _)| r.id == t.id))
        .collect();
    (in_rack, job)
}

/// The tools of `list` that the job uses, in the order of `used`, each once: several operations (or the rows of a rack) often share a tool.
fn job_list<'a, 'b>(used: &[String], list: &'b [&'a Tool]) -> Vec<&'b &'a Tool> {
    let mut seen: Vec<&str> = Vec::new();
    used.iter()
        .filter_map(|id| {
            if seen.contains(&id.as_str()) {
                return None;
            }
            seen.push(id.as_str());
            list.iter().find(|t| &t.id == id)
        })
        .collect()
}

fn words(q: &str) -> Vec<String> {
    q.to_lowercase()
        .replace(['\u{2033}', '″'], "\"")
        .split_whitespace()
        .map(String::from)
        .collect()
}

/// The selector. `current` is the id of the tool in use; `rack` the tools in the machine's tool rack with their slot (`T#`): they are
/// loaded already, so they come first; `used` are the tools the job's operations already use (offered next while nothing is typed);
/// the rest of the library follows, folded. `only` limits which tools are offered (for example flat end mills).
#[allow(clippy::too_many_arguments)]
pub fn picker(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    shown: String,
    current: Option<&str>,
    rack: &[(String, u16)],
    used: &[String],
    tools: &[Tool],
    only: impl Fn(&Tool) -> bool,
) -> (egui::Response, Option<Picked>) {
    let (r, picked, _) = picker_with(ui, id, width, shown, current, rack, used, tools, only, None);
    (r, picked)
}

/// [`picker`] with one more choice that is no tool, `none` (its text and tip), above the list. The last value is true when it was
/// chosen; it is marked as the choice in use while `current` is empty.
#[allow(clippy::too_many_arguments)]
pub fn picker_with(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    width: f32,
    shown: String,
    current: Option<&str>,
    rack: &[(String, u16)],
    used: &[String],
    tools: &[Tool],
    only: impl Fn(&Tool) -> bool,
    none: Option<(&str, &str)>,
) -> (egui::Response, Option<Picked>, bool) {
    let mut none_picked = false;
    let cid = egui::Id::unique(id);
    let (qid, oid) = (cid.with("q"), cid.with("opened"));
    let mut picked: Option<Picked> = None;
    let mut keep = false;
    let out = egui::ComboBox::from_id_salt(cid).width(width).height(460.0).selected_text(shown).show_ui(ui, |ui| {
        ui.set_min_width(width.max(280.0));
        let first = !ui.data(|d| d.get_temp::<bool>(oid)).unwrap_or(false);
        let mut q: String = ui.data(|d| d.get_temp(qid)).unwrap_or_default();
        let te = crate::theme::components::field(ui, egui::TextEdit::singleline(&mut q).hint_text(tr("Search tools (name, type, size)")).desired_width(f32::INFINITY));
        if first { te.request_focus(); ui.data_mut(|d| d.insert_temp(oid, true)); }
        ui.add_space(4.0);
        let w = words(&q);
        let list: Vec<&Tool> = tools.iter().filter(|t| only(t) && matches(t, &w)).collect();
        if te.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some(t) = list.first() { picked = Some(Picked::Tool(t.id.clone())); }
        }
        // above the list, so it needs no scrolling; the list gives up that room, or the last row would fall outside the panel
        let mut list_h = 340.0;
        if let Some((text, tip)) = none {
            none_picked = ui.selectable_label(current == Some(""), text).on_hover_text(tip).clicked();
            ui.add_space(4.0);
            list_h -= 60.0;
        }
        egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show_following(ui, |ui| {
            if list.is_empty() { ui.weak(tr("No tool matches.")); }
            let mut job_shown = false;
            // the tools in the machine's rack come first (they are loaded already), then the others this job uses: most jobs need only
            // two or three; while searching every match is in the groups below
            if w.is_empty() {
                let (in_rack, job) = top_lists(rack, used, &list);
                if !in_rack.is_empty() {
                    job_shown = true;
                    ui.label(egui::RichText::new(tr("In the tool rack")).strong()).on_hover_text(tr("The tools in the machine's tool changer: they are loaded already"));
                    for (t, slot) in in_rack {
                        let sel = current == Some(t.id.as_str());
                        if ui.selectable_label(sel, format!("T{slot}  {}", tool_line(t))).clicked() { picked = Some(Picked::Tool(t.id.clone())); }
                    }
                    ui.add_space(4.0);
                }
                if !job.is_empty() {
                    job_shown = true;
                    ui.label(egui::RichText::new(tr("In this job")).strong());
                    for t in job {
                        let sel = current == Some(t.id.as_str());
                        if ui.selectable_label(sel, tool_line(t)).clicked() { picked = Some(Picked::Tool(t.id.clone())); }
                    }
                    ui.add_space(4.0);
                }
                if job_shown { ui.separator(); ui.weak(tr("Library")); }
            }
            // the groups fold; what the user opens or closes stays that way. They open by themselves while searching, and around the
            // tool in use (unless it is already listed under "In this job")
            let searching = !w.is_empty();
            for (sys, label) in [("mm", tr("Metric")), ("in", tr("Imperial"))] {
                let g: Vec<&&Tool> = list.iter().filter(|t| t.sys == sys).collect();
                if g.is_empty() { continue; }
                let sys_cur = g.iter().any(|t| current == Some(t.id.as_str()));
                let mut h = egui::CollapsingHeader::new(egui::RichText::new(format!("{label}  ({})", g.len())).strong()).id_salt(("toolpick_sys", sys)).default_open(sys_cur);
                if searching || (first && sys_cur && !job_shown) { h = h.open(Some(true)); }
                h.show(ui, |ui| {
                    let mut kinds: Vec<(usize, &str)> = g.iter().map(|t| toollib::category(&t.shape)).collect();
                    kinds.sort();
                    kinds.dedup();
                    for (ko, kname) in kinds {
                        let in_kind: Vec<&&&Tool> = g.iter().filter(|t| toollib::category(&t.shape).0 == ko).collect();
                        let kind_cur = in_kind.iter().any(|t| current == Some(t.id.as_str()));
                        let mut kh = egui::CollapsingHeader::new(egui::RichText::new(format!("{kname}  ({})", in_kind.len())).small().weak()).id_salt(("toolpick_kind", sys, ko)).default_open(kind_cur);
                        if searching || (first && kind_cur && !job_shown) { kh = kh.open(Some(true)); }
                        kh.show(ui, |ui| {
                            for t in in_kind {
                                let sel = current == Some(t.id.as_str());
                                let r = ui.selectable_label(sel, tool_line(t));
                                if sel && first && !searching && !job_shown { r.scroll_to_me(Some(egui::Align::Center)); }
                                if r.clicked() { picked = Some(Picked::Tool(t.id.clone())); }
                            }
                        });
                    }
                });
            }
        });
        ui.separator();
        if ui.selectable_label(false, tr("Manage tools…")).on_hover_text(tr("Open the tool library")).clicked() { picked = Some(Picked::Manage); }
        if picked.is_some() || none_picked { ui.close(); }
        ui.data_mut(|d| d.insert_temp(qid, q));
        // egui closes a combo popup on any click inside it; a click on a group header or the search box should leave it open
        let inside = ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| ui.min_rect().expand(8.0).contains(p)));
        if inside && picked.is_none() && !none_picked { keep = true; }
    });
    if keep {
        crate::widgets::reopen_combo(ui, cid);
    }
    if out.inner.is_none() {
        ui.data_mut(|d| {
            d.remove::<String>(qid);
            d.remove::<bool>(oid);
        });
    }
    (out.response, picked, none_picked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, shape: &str, dia: f64, sys: &str) -> Tool {
        let mut t = patiocnc_core::toollib::seed_tools()
            .into_iter()
            .next()
            .unwrap();
        t.name = name.into();
        t.shape = shape.into();
        t.dia = dia;
        t.sys = sys.into();
        t.notes = String::new();
        t
    }

    #[test]
    fn a_tool_shared_by_operations_is_listed_once_under_in_this_job() {
        let mut a = tool("8 mm flat end mill", "flat", 8.0, "mm");
        a.id = "a".into();
        let mut b = tool("90 V-bit", "vbit", 6.0, "mm");
        b.id = "b".into();
        let list = vec![&a, &b];
        let used = vec!["a".to_string(), "b".to_string(), "a".to_string()];
        let ids: Vec<&str> = job_list(&used, &list)
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn rack_tools_come_first_in_slot_order_and_are_not_listed_again() {
        let mk = |id: &str, name: &str| {
            let mut t = tool(name, "flat", 6.0, "mm");
            t.id = id.into();
            t
        };
        let (a, b, c) = (mk("a", "6 mm"), mk("b", "3 mm"), mk("c", "8 mm"));
        let list = vec![&a, &b, &c];
        let rack = vec![
            ("b".to_string(), 11),
            ("a".to_string(), 10),
            ("gone".to_string(), 12),
        ];
        let used = vec!["c".to_string(), "b".to_string()];
        let (r, j) = top_lists(&rack, &used, &list);
        assert_eq!(
            r.iter()
                .map(|(t, n)| (t.id.as_str(), *n))
                .collect::<Vec<_>>(),
            [("a", 10), ("b", 11)],
            "slot order; a slot of a tool not offered is left out"
        );
        assert_eq!(
            j.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["c"],
            "a rack tool is not repeated under In this job"
        );
    }

    #[test]
    fn every_word_must_match_name_type_or_size() {
        let a = tool("1/8\" flat end mill", "flat", 3.175, "in");
        let b = tool("60 degree V-bit", "vbit", 12.7, "mm");
        assert!(matches(&a, &words("")));
        assert!(matches(&a, &words("flat")));
        assert!(matches(&a, &words("1/8 end")));
        assert!(!matches(&a, &words("v-bit")));
        assert!(
            matches(&b, &words("v-grooving")),
            "the type name counts too"
        );
        assert!(matches(&b, &words("12.7")), "so does the size");
        assert!(!matches(&b, &words("flat 12.7")));
    }

    /// The list opened with a click: what is typed then searches it, and chooses no drawing tool.
    #[test]
    fn the_search_has_the_keyboard_as_soon_as_the_list_opens() {
        use eframe::egui::{pos2, vec2, Event, PointerButton, Rect};
        let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
        let tools = vec![
            tool("6 mm flat", "flat", 6.0, "mm"),
            tool("3 mm flat", "flat", 3.0, "mm"),
        ];
        let mut at = None;
        let button = |pressed| Event::PointerButton {
            pos: pos2(40.0, 20.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let clicks = vec![
            vec![Event::PointerMoved(pos2(40.0, 20.0))],
            vec![button(true)],
            vec![button(false)],
        ];
        for (i, events) in clicks.into_iter().chain(vec![vec![]; 3]).enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 600.0))),
                time: Some(i as f64 * 0.1),
                events,
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                let shown = "6 mm flat".to_string();
                let _ = picker_with(
                    ui,
                    "t",
                    200.0,
                    shown,
                    None,
                    &[],
                    &[],
                    &tools,
                    |_| true,
                    None,
                );
                at = Some(ui.min_rect());
            });
        }
        assert!(crate::widgets::any_popup_open(&ctx), "{at:?}");
        assert!(ctx.egui_wants_keyboard_input());
    }
}

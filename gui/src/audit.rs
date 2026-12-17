//! Dialog audit: every dialog is drawn for real (in millimetres and in inches, on a roomy and on the smallest window) and checked for
//! the faults that keep coming back: a close button that is not at the right edge of its window, a window that leaves the screen,
//! text that runs out of its window or is cut by it, and texts drawn over each other.
use crate::app::{App, ToolWin};
use crate::update::{Release, Status};
use eframe::egui::{self, Pos2, Rect};
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;

/// What a dialog's header says about itself (written by `csd::dialog_header` in test builds).
#[derive(Clone, Debug)]
pub struct HeaderNote {
    pub title: String,
    pub layer: egui::Id,
    pub header: Rect,
    pub close: Rect,
    /// False for a prompt that has no header or close button (the unsaved-changes question): only the other checks apply.
    pub has_header: bool,
}

pub fn note(ctx: &egui::Context, n: HeaderNote) {
    let id = egui::Id::unique("audit_headers");
    ctx.data_mut(|d| {
        let mut v: Vec<HeaderNote> = d.get_temp(id).unwrap_or_default();
        v.push(n);
        d.insert_temp(id, v);
    });
}

fn take_notes(ctx: &egui::Context) -> Vec<HeaderNote> {
    let id = egui::Id::unique("audit_headers");
    ctx.data_mut(|d| {
        let v: Vec<HeaderNote> = d.get_temp(id).unwrap_or_default();
        d.insert_temp(id, Vec::<HeaderNote>::new());
        v
    })
}

/// The project the audits draw (for the tour's test as well).
pub fn project_for_tests() -> App {
    project()
}

fn project() -> App {
    let mut a = App::new(None);
    a.ui.step = crate::app::Step::Operations;
    a.edit(None, |d| {
        d.loops.clear();
    });
    a.edit(None, |d| {
        d.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [90.0, 60.0],
            0.0,
            OperationId::from_wire(1),
        ));
    });
    a.edit(None, |d| {
        d.loops.push(shapes::new_circle(
            [40.0, 40.0],
            10.0,
            OperationId::from_wire(1),
        ));
    });
    a.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    let sel: Selection = a.doc.data().loops.iter().map(|l| l.id).collect();
    let _ = a.edit(None, |d| {
        shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Outside)
    });
    a.after_doc_edit();
    let _ = crate::fuzz::settle(&mut a);
    a
}

struct T {
    rect: Rect,
    text: String,
    clip: Rect,
}

/// Boxes that look like fields or buttons (a filled rounded rectangle of control size), with the clip they are drawn in.
fn boxes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Rect, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(Rect, Rect)>) {
        match s {
            egui::Shape::Rect(r)
                if r.fill != egui::Color32::TRANSPARENT
                    && r.rect.height().between(16.0, 34.0)
                    && r.rect.width().between(24.0, 400.0) =>
            {
                out.push((r.rect, clip))
            }
            egui::Shape::Vec(v) => {
                for x in v {
                    walk(x, clip, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<T> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<T>) {
        match s {
            egui::Shape::Text(t) => out.push(T {
                rect: t.galley.rect.translate(t.pos.to_vec2()),
                text: t.galley.text().to_string(),
                clip,
            }),
            egui::Shape::Vec(v) => {
                for x in v {
                    walk(x, clip, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

/// Draws `a` for a while at `screen` size and returns the problems of every dialog found.
fn audit(label: &str, a: &mut App, screen: egui::Vec2) -> Vec<String> {
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut last = None;
    for _ in 0..10 {
        t += 0.1;
        take_notes(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(t),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        last = Some(out);
    }
    let out = last.unwrap();
    let notes = take_notes(&ctx);
    let mut bad = vec![];
    if notes.is_empty() {
        bad.push(format!("{label}: no dialog was drawn"));
    }
    let scr = Rect::from_min_size(Pos2::ZERO, screen);
    let all = texts(&out.shapes);
    for n in &notes {
        // a text another window is over (the ready-made library over the tool library) is not this window's
        let over = |t: &T| {
            ctx.layer_id_at(t.rect.center())
                .is_some_and(|l| l.id != n.layer)
        };
        let at = |s: String| format!("{label} / {}: {s}", n.title);
        let Some(area) = ctx.memory(|m| m.area_rect(n.layer)) else {
            bad.push(at("no window".into()));
            continue;
        };
        // the close button sits at the right end of the window's header, the header spans the window
        if n.has_header && (n.header.max.x - (area.max.x - 13.0)).abs() > 1.5 {
            bad.push(at(format!(
                "the header ends at {:.0} but the window's inside ends at {:.0}",
                n.header.max.x,
                area.max.x - 13.0
            )));
        }
        if n.has_header && (n.header.min.x - (area.min.x + 13.0)).abs() > 1.5 {
            bad.push(at(format!(
                "the header starts at {:.0} but the window's inside starts at {:.0}",
                n.header.min.x,
                area.min.x + 13.0
            )));
        }
        if n.has_header && !(area.max.x - n.close.center().x).between(20.0, 36.0) {
            bad.push(at(format!(
                "the close button is {:.0} from the window's right edge",
                area.max.x - n.close.center().x
            )));
        }
        if area.min.x < scr.min.x - 1.0
            || area.min.y < scr.min.y - 1.0
            || area.max.x > scr.max.x + 1.0
            || area.max.y > scr.max.y + 1.0
        {
            bad.push(at(format!("the window {area:?} leaves the screen")));
        }
        // the texts of this window: those clipped to something inside it
        // (the shapes come in paint order: those of the dialog follow its title)
        let from = all
            .iter()
            .position(|t| t.text == n.title && area.expand(2.0).contains_rect(t.clip))
            .unwrap_or(all.len());
        let mine: Vec<&T> = all[from..]
            .iter()
            .filter(|t| {
                !over(t)
                    && area.expand(2.0).contains_rect(t.clip)
                    && t.clip.width() > 1.0
                    && t.clip.height() > 0.5
                    && t.rect.intersects(t.clip)
                    && t.rect.intersects(area)
            })
            .collect();
        // a window taller than the screen is kept on it by egui and its bottom is cut away: a text clipped by the window itself
        // (not by a scroll area inside it) that lies below the window's bottom cannot be seen, nor its button pressed (U0 audit P1-1)
        for t in &all[from..] {
            if !t.text.trim().is_empty()
                && !over(t)
                && area.expand(2.0).contains_rect(t.clip)
                && t.clip.min.y <= area.min.y + 8.0
                && t.clip.max.y >= area.max.y - 8.0
                && t.rect.max.y > t.clip.max.y + 0.75
            {
                bad.push(at(format!(
                    "\"{}\" is below the window's bottom ({:.0} > {:.0}): the dialog is taller than the screen",
                    t.text, t.rect.max.y, t.clip.max.y
                )));
            }
        }
        for t in &mine {
            if t.text.trim().is_empty() {
                continue;
            }
            if t.rect.max.x > t.clip.max.x + 0.75 || t.rect.min.x < t.clip.min.x - 0.75 {
                bad.push(at(format!(
                    "\"{}\" is cut off ({:.0}..{:.0} in {:.0}..{:.0})",
                    t.text, t.rect.min.x, t.rect.max.x, t.clip.min.x, t.clip.max.x
                )));
            } else if t.rect.max.x > area.max.x - 6.0 {
                bad.push(at(format!(
                    "\"{}\" runs to the window's edge ({:.0} of {:.0})",
                    t.text, t.rect.max.x, area.max.x
                )));
            }
        }
        // fields in neighbouring rows whose edges miss each other by a few points (the same column drawn a little off)
        let mut fields: Vec<Rect> = vec![];
        for (r, clip) in boxes(&out.shapes) {
            if area.expand(2.0).contains_rect(clip)
                && area.contains_rect(r)
                && r.min.y > area.min.y + 40.0
                && !fields
                    .iter()
                    .any(|f| f.min.distance(r.min) < 0.5 && f.max.distance(r.max) < 0.5)
            {
                fields.push(r);
            }
        }
        // (the shortcut list is a flow of key caps, not columns of fields)
        if n.title.contains("shortcuts") {
            fields.clear();
        }
        for (i, p) in fields.iter().enumerate() {
            for q in &fields[i + 1..] {
                let (hi, lo) = if p.min.y <= q.min.y { (p, q) } else { (q, p) };
                let gap = lo.min.y - hi.max.y;
                if !(-0.5..=70.0).contains(&gap) {
                    continue;
                }
                // only boxes of the same width make a column of equal fields; buttons, key caps and wide fields differ in width
                if (hi.width() - lo.width()).abs() > 0.75 {
                    continue;
                }
                for (a, b, side) in [(hi.min.x, lo.min.x, "left"), (hi.max.x, lo.max.x, "right")] {
                    let d = (a - b).abs();
                    if d > 0.75 && d <= 40.0 {
                        bad.push(at(format!("fields at y {:.0} and {:.0} have their {side} edges {d:.1} apart ({a:.1} / {b:.1})", hi.min.y, lo.min.y)));
                    }
                }
            }
        }
        for (i, p) in mine.iter().enumerate() {
            for q in &mine[i + 1..] {
                if p.text.trim().is_empty() || q.text.trim().is_empty() {
                    continue;
                }
                let o = p.rect.intersect(p.clip).intersect(q.rect.intersect(q.clip)); // only what is visible
                if o.is_positive()
                    && o.width() > 2.0
                    && o.height() > 4.0
                    && p.rect.center() != q.rect.center()
                {
                    bad.push(at(format!("\"{}\" and \"{}\" overlap", p.text, q.text)));
                }
            }
        }
    }
    bad
}

trait Between {
    fn between(self, lo: f32, hi: f32) -> bool;
}
impl Between for f32 {
    fn between(self, lo: f32, hi: f32) -> bool {
        self >= lo && self <= hi
    }
}

type Setup = fn(&mut App);

/// A release as the update window shows it: notes with long lines and a list, and a download for this platform (or not).
fn release(asset: bool) -> Release {
    Release { version: "0.9.0".into(), page: "https://github.com/JelmerV/PatioCNC/releases/tag/v0.9.0".into(),
        notes: "## What's new in 0.9.0 (a sample release for the screenshots)\n\n### New\n- **A long first entry.** It runs on past the width of the window, so that the screenshot shows how the notes wrap: two lines or more, with the bullet hanging.\n- **A second entry.** Short.\n\n### Fixed\n- A third entry, under its own heading.".into(),
        asset: if asset { Some(("patiocnc-0.9.0-x86_64.AppImage".into(), "https://example.invalid/patiocnc-0.9.0-x86_64.AppImage".into())) } else { None } }
}

/// The TX-35 of `examples/machines/tx35` in the app's machine list (read from its folder, kept in memory only: these apps never write
/// the machine folders the other tests of this process share), selected in the machine manager. Returns its id.
pub fn with_tx35(a: &mut App) -> String {
    a.libs.mach_store = patiocnc_core::machines::Store::none();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/machines/tx35");
    let (m, _) = patiocnc_core::machines::read_folder(&dir, "machines/tx35").unwrap();
    let id = m.id.clone();
    if a.libs.machines.get(&id).is_none() {
        a.libs.machines.list.push(m);
    }
    a.libs.mach_sel = id.clone();
    id
}

/// The TX-35 comparison project open, its toolpath made, with the TX-35 in the list.
pub fn tx35_project(a: &mut App) {
    with_tx35(a);
    a.open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/data/tx35_two_tools.project.json"
    ));
    let _ = crate::fuzz::settle(a);
}

/// A machine whose own post does not load, selected.
pub fn with_broken_post(a: &mut App) {
    with_tx35(a);
    let mut m = a.libs.machines.get("tx35").unwrap().clone();
    m.id = "broken".into();
    m.name = "Broken post".into();
    m.post_package = Some(patiocnc_core::model::PostPackage::new(
        "machines/broken",
        [(
            "post.toml".to_string(),
            "[post]\nformat_version = 1\nname = \"B\"\n[caps]\narcs = \"spiral\"\n".to_string(),
        )]
        .into(),
    ));
    a.libs.machines.list.push(m);
    a.libs.mach_sel = "broken".into();
}

/// The TX-35's own `.patiomachine`, written to the temp folder.
pub fn tx35_file() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "patiocnc-audit-tx35-{}.patiomachine",
        std::process::id()
    ));
    std::fs::write(
        &p,
        patiocnc_core::machines::export_folder(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/machines/tx35"),
        )
        .unwrap(),
    )
    .unwrap();
    p
}

/// A setup backup waiting in the import window: a tool library with a tool, a machine with a rack and a post of its own.
fn setup_backup_pending() -> crate::backup::Pending {
    use patiocnc_core::backup::{Bundle, Manifest};
    let mut b = Bundle::new();
    b.put(
        patiocnc_core::backup::MANIFEST,
        &Manifest::now("0.8.0").to_json(),
    );
    b.put(patiocnc_core::backup::SETTINGS, r#"{"update_check":true}"#);
    b.put(patiocnc_core::backup::TOOL_LIBS, r#"{"app":"patio-cnc-toollibs","v":1,"cur":"l","libs":[{"id":"l","name":"My tools","tools":[{"id":"t","dia":3.0,"rpm":1000,"feed":100,"plunge":50,"so":50,"pd":1}]}]}"#);
    b.put(patiocnc_core::backup::WORKSPACES, r#"{"projects":{}}"#);
    b.put(
        "machines/index.json",
        r#"{"v":2,"def":"shop","order":["shop"]}"#,
    );
    b.put("machines/shop/machine.json", r#"{"id":"shop","name":"Shop","rapid":1000.0,"tsc":1.0,"x":300.0,"y":200.0,"z":50.0,"post":"local","toolTable":[{"tool_id":"t","number":1}]}"#);
    b.put(
        "machines/shop/post.toml",
        include_str!("../../examples/machines/tx35/post.toml"),
    );
    let manifest = Manifest::now("0.8.0");
    let summary = crate::backup::Summary::of(&b, &manifest);
    crate::backup::Pending {
        path: std::path::PathBuf::from("setup.patiobackup"),
        bundle: b,
        summary,
    }
}

fn dialogs() -> Vec<(&'static str, Setup)> {
    fn all_sel(a: &mut App) {
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    }
    // point editing is a Design tool (`workflow::canvas_policy`)
    fn first_shape(a: &mut App) {
        a.ui.step = crate::app::Step::Design;
        let id = a.doc.data().loops[0].id;
        a.doc.set_selection([id].into_iter().collect());
        a.canvas.mode = crate::app::Mode::Node;
        a.canvas.node_edit = Some(id);
        a.canvas.node_sel = [0, 1].into_iter().collect();
    }
    use crate::machmgr::MachTab;
    vec![
        ("about", |a| a.ui.win.about = true),
        ("preferences", |a| a.ui.win.prefs = true),
        ("array", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Array);
        }),
        ("array circle", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Array);
            a.tools.array.circular = true;
        }),
        ("box", |a| {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::boxes::ID))
        }),
        ("fit joints", crate::fitjoints::open_on_fitted_sample),
        ("surface", |a| a.open_tool_window(ToolWin::Surface)),
        ("relief from shapes", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Relief);
        }),
        ("surface spoilboard", |a| {
            a.open_tool_window(ToolWin::Surface);
            a.tools.surface.spoil = true;
        }),
        ("box dogbones", |a| {
            use patiocnc_core::tools::boxes;
            a.open_tool_window(ToolWin::Shape(boxes::ID));
            let fctx = patiocnc_core::settings::FieldContext::default();
            let on = patiocnc_core::settings::FieldValue::Bool(true);
            a.tools.host.set(boxes::ID, boxes::DOGBONE, on, &fctx);
        }),
        ("combine", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::combine::ID));
        }),
        ("clean up", |a| {
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::clean::ID))
        }),
        ("fillet", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
        }),
        ("edit points", |a| first_shape(a)),
        ("fillet on points", |a| {
            first_shape(a);
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::corners::ID));
        }),
        ("export", |a| a.ui.win.export = true),
        ("fingers", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::fingers::ID));
        }),
        ("machines", |a| a.ui.win.machines = true),
        // the machine manager's posts: the Post tab (a built-in with its settings, the TX-35's own post, a post that does not load), Test post, the Tool rack
        // tab (empty, filled, with a slot twice), the question about the project's post, the export window of a tool changer, the import
        ("post tab GRBL", |a| {
            a.libs.mach_store = patiocnc_core::machines::Store::none();
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
            let id = a.libs.machines.def.clone();
            a.libs.mach_sel = id.clone();
            let m = a.libs.machines.get_mut(&id).unwrap();
            patiocnc_core::machines::set_post(m, "builtin:grbl");
            patiocnc_core::machines::set_prop(
                m,
                patiocnc_core::post::LINE_NUMBERS,
                patiocnc_core::post::PropValue::Bool(true),
            );
            patiocnc_core::machines::set_prop(
                m,
                patiocnc_core::post::START_CODE,
                patiocnc_core::post::PropValue::Text("M8\nG4 P1".into()),
            );
        }),
        ("post tab TX-35", |a| {
            with_tx35(a);
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
        }),
        ("post tab broken post", |a| {
            with_broken_post(a);
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
        }),
        ("post tab customise asks", |a| {
            a.libs.mach_store = patiocnc_core::machines::Store::none();
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
            a.libs.customise_ask = true;
        }),
        ("test post TX-35", |a| {
            with_tx35(a);
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
            a.ui.win.test_post = true;
        }),
        ("test post broken", |a| {
            with_broken_post(a);
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Post;
            a.ui.win.test_post = true;
        }),
        ("tool rack empty", |a| {
            with_tx35(a);
            a.libs.machines.get_mut("tx35").unwrap().tool_table.clear();
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Rack;
        }),
        ("tool rack TX-35", |a| {
            tx35_project(a);
            a.libs.mach_sel = "tx35".into();
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Rack;
        }),
        ("tool rack with a slot twice", |a| {
            tx35_project(a);
            a.libs.mach_sel = "tx35".into();
            let t = a.libs.tool_libs.current().tools[0].id.clone();
            let m = a.libs.machines.get_mut("tx35").unwrap();
            m.tool_table.push(patiocnc_core::model::ToolSlot {
                tool_id: t.clone(),
                number: 11,
                length_offset: Some(21),
            });
            m.tool_table.push(patiocnc_core::model::ToolSlot {
                tool_id: t,
                number: 0,
                length_offset: None,
            });
            a.ui.win.machines = true;
            a.libs.mach_tab = MachTab::Rack;
        }),
        ("installed post question", |a| {
            with_tx35(a);
            let mut copy = a.libs.machines.get("tx35").unwrap().clone();
            let src = copy.post_package.as_ref().unwrap().files["post.toml"]
                .replace("name = \"TX-35 ATC\"", "name = \"TX-35 (an older copy)\"")
                .replace("default = 29.52", "default = 40.0");
            copy.post_package = Some(patiocnc_core::model::PostPackage::new(
                "machines/tx35",
                [("post.toml".to_string(), src)].into(),
            ));
            copy.post_props.insert(
                "park_z".into(),
                patiocnc_core::post::PropValue::Number(31.0),
            );
            let diff = patiocnc_core::machines::post_difference(&copy, &a.libs.machines).unwrap();
            a.libs.post_question = Some(crate::postask::Question { diff, copy });
        }),
        // three operations whose depths no longer fit the stock: the review lists every operation and warning (U0 audit P1-1)
        ("export with warnings", |a| {
            tx35_project(a);
            let t = a.doc.data().stock.t;
            // thinner than the operations cut: each one is a warning in the review
            a.edit(None, |d| d.stock.t = (t / 4.0).min(2.0));
            let _ = crate::fuzz::settle(a);
            for _ in 0..600 {
                if !a.poll_checks() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            // a file per operation: the review lists each file and explains the split
            a.ui.export_split = patiocnc_core::split::Split::PerOperation;
            a.ui.win.export = true;
        }),
        ("export tool changer", |a| {
            tx35_project(a);
            a.ui.win.export = true;
        }),
        ("import machine", |a| {
            a.libs.mach_store = patiocnc_core::machines::Store::none();
            a.read_mach_import(tx35_file());
        }),
        ("import machine replacing", |a| {
            with_tx35(a);
            a.read_mach_import(tx35_file());
        }),
        ("import app setup", |a| {
            a.ui.setup_import = Some(setup_backup_pending());
        }),
        ("offset", |a| {
            all_sel(a);
            a.open_tool_window(ToolWin::Shape(patiocnc_core::tools::offset::ID));
        }),
        ("shortcuts", |a| a.ui.win.shortcuts = true),
        ("time", |a| a.ui.win.time = true),
        ("tool library", |a| a.ui.win.tools = true),
        ("text", |a| {
            a.ui.step = crate::app::Step::Design;
            a.canvas.mode = crate::app::Mode::Text;
            a.tools.text.open = true;
            a.tools.text.pos = Some([10.0, 20.0]);
            a.tools.text.content = "Hello".into();
        }),
        ("warnings", |a| a.ui.win.checks = true),
        ("before you export", |a| {
            a.tp.state.checks.set(vec![(
                0,
                patiocnc_core::checks::Finding {
                    kind: patiocnc_core::checks::Kind::OutOfArea,
                    op: Some(0),
                    mv: Some(0),
                    at: [0.0; 3],
                    count: 3,
                    msg: "The toolpath goes past the edge of the machine by 12 mm in X.".into(),
                    clamps: vec![],
                },
            )]);
            a.tp.state.checks_ver = a.tp.state.out_ver;
            a.ui.win.export_warn = true;
        }),
        ("import bitmap", |a| {
            a.import_picture_as(
                concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/data/sketch.png"),
                crate::imagechoice::Pick::Trace,
            )
        }),
        ("V-carve picture as photo", |a| {
            a.import_picture_as(
                concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/data/sketch.png"),
                crate::imagechoice::Pick::Photo,
            )
        }),
        ("import 3d model", |a| {
            // a pyramid, as an ASCII STL
            let p = std::env::temp_dir().join("patiocnc_audit_pyramid.stl");
            let tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| {
                format!("facet normal 0 0 1\nouter loop\nvertex {} {} {}\nvertex {} {} {}\nvertex {} {} {}\nendloop\nendfacet\n", a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2])
            };
            let (p0, p1, p2, p3, top) = (
                [0.0, 0.0, 0.0],
                [40.0, 0.0, 0.0],
                [40.0, 40.0, 0.0],
                [0.0, 40.0, 0.0],
                [20.0, 20.0, 20.0],
            );
            let s = format!(
                "solid p\n{}{}{}{}{}{}endsolid p\n",
                tri(p0, p1, top),
                tri(p1, p2, top),
                tri(p2, p3, top),
                tri(p3, p0, top),
                tri(p0, p2, p1),
                tri(p0, p3, p2)
            );
            std::fs::write(&p, s).unwrap();
            a.import_model(p.to_str().unwrap());
        }),
        ("ready-made library", |a| {
            a.ui.win.tools = true;
            a.libs.ready_open = true;
        }),
        ("updates", |a| a.ui.updater.open = true),
        ("updates up to date", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::UpToDate;
        }),
        ("updates available", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::Available(release(true));
        }),
        ("updates available, no download", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::Available(release(false));
        }),
        ("updates downloading", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::Downloading(release(true));
        }),
        ("updates installed", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::Installed(release(true));
        }),
        ("updates failed", |a| {
            a.ui.updater.open = true;
            a.ui.updater.status = Status::Failed("Could not reach github.com: error sending request for url (https://api.github.com/repos/JelmerV/PatioCNC/releases/latest): connection timed out".into());
        }),
        ("unsaved changes", |a| {
            a.doc.mark_dirty();
            a.ui.pending = Some(crate::app::Action::Quit);
        }),
        ("unsaved changes, long name", |a| {
            a.doc.mark_dirty();
            a.doc.set_path(format!(
                "/home/antonio/{}.project.json",
                "a_very_long_project_name_".repeat(5)
            ));
            a.ui.pending = Some(crate::app::Action::Quit);
        }),
        ("setup 1", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 0;
        }),
        ("setup 2", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 1;
        }),
        ("setup 2 machine picked", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 1;
            a.ui.setup.pick_machine(0);
        }),
        ("setup 3 other", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 2;
        }),
        ("setup 3 machine picked", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 2;
            a.ui.setup.pick_machine(0);
        }),
        ("setup 4", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 3;
        }),
        ("setup 5", |a| {
            a.ui.setup.open = true;
            a.ui.setup.step = 4;
        }),
    ]
}

#[test]
fn every_dialog_is_laid_out_properly() {
    let mut problems = vec![];
    for (name, setup) in dialogs() {
        for inches in [false, true] {
            for (sw, sh) in [(1500.0, 1000.0), (1354.0, 640.0)] {
                let mut a = project();
                a.ui.disp_in = inches;
                a.ui.frac_in = inches;
                setup(&mut a);
                problems.extend(audit(
                    &format!("{name} ({}, {sw}x{sh})", if inches { "in" } else { "mm" }),
                    &mut a,
                    egui::vec2(sw, sh),
                ));
            }
        }
    }
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// The hints are in the status bar's left zone (workspace decision W9): no hint text is drawn inside the drawing or the 3D view.
#[test]
fn no_hint_text_is_drawn_inside_the_canvas() {
    use crate::app::{Mode, Step};
    let mut bad = vec![];
    for (step, mode, split) in [
        (Step::Design, Mode::Select, false),
        (Step::Design, Mode::Line, false),
        (Step::Operations, Mode::Select, true),
        (Step::Export, Mode::Select, false),
    ] {
        let (mut a, ctx, mut views) = (project(), egui::Context::default(), vec![]);
        (a.ui.step, a.ui.ops_split) = (step, split);
        a.choose_tool(mode);
        let mut out = None;
        for i in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            out = Some(crate::headless::run_ui(&ctx, input, |ui| {
                a.ui_frame(ui);
                views = [
                    Some(crate::canvas::central_rect(ui.ctx())),
                    a.canvas.split_rect,
                ]
                .to_vec();
            }));
        }
        let all = texts(&out.unwrap().shapes);
        let of = |h: &str, t: &T| {
            !t.text.trim().is_empty() && h.starts_with(t.text.trim_end_matches('…'))
        };
        for h in [crate::canvas::tool_hint(&a), crate::canvas::view3d_hint(&a)]
            .into_iter()
            .flatten()
        {
            for t in all
                .iter()
                .filter(|t| of(h, t) && views.iter().flatten().any(|v| v.intersects(t.rect)))
            {
                bad.push(format!(
                    "{step:?} {mode:?}: \"{}\" is drawn inside the view at {:?}",
                    t.text, t.rect
                ));
            }
        }
        // it is in the status bar's left zone instead
        let (hint, zone) = (
            crate::panels::status::hint(&ctx, &a),
            crate::panels::status::last_zones(&ctx),
        );
        if !all.iter().any(|t| {
            hint.is_some_and(|h| of(h, t)) && zone.is_some_and(|z| z.left.contains(t.rect.center()))
        }) {
            bad.push(format!(
                "{step:?} {mode:?}: {hint:?} is not in the status bar's left zone {zone:?}"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A very long name (an imported file, a tool, a machine, the project) must be cut short where it is shown, not run out of its panel.
#[test]
fn long_names_do_not_run_out_of_the_panels() {
    let long = "75739279-nature-4-elements-circle-line-logo-sign-water-fire-earth-air-on-dark-background-and-then-some-more-words".to_string();
    let mut problems = vec![];
    for (tab, tname) in [
        (crate::app::ExportTab::Export, "ops"),
        (crate::app::ExportTab::Export, "export"),
        (crate::app::ExportTab::Gcode, "gcode"),
        (crate::app::ExportTab::Notes, "notes"),
    ] {
        for (sw, sh) in [(1500.0, 1000.0), (1354.0, 640.0)] {
            let mut a = project();
            if tname == "ops" {
                a.ui.step = crate::app::Step::Operations;
            } else {
                a.ui.show_export_tab(tab);
            }
            a.doc.set_path(format!("{long}.patio"));
            a.edit(None, |d| {
                d.groups.push(patiocnc_core::model::ShapeGroup {
                    id: 77,
                    name: long.clone(),
                    locked: false,
                    linked: None,
                    generated: None,
                    text: None,
                });
            });
            a.edit(None, |d| {
                for l in d.loops.iter_mut() {
                    l.grp = Some(77);
                }
            });
            a.edit(None, |d| {
                for t in d.tools.iter_mut() {
                    t.name = long.clone();
                }
            });
            for m in a.libs.machines.list.iter_mut() {
                m.name = long.clone();
            }
            a.after_doc_edit();
            let _ = crate::fuzz::settle(&mut a);
            let ctx = egui::Context::default();
            let mut last = None;
            for i in 0..8 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(sw, sh))),
                    time: Some(0.1 * (i + 1) as f64),
                    ..Default::default()
                };
                last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
            }
            let out = last.unwrap();
            // a long name used to push text out of the left panel (the panel itself has a fixed width, so the text ran over the drawing)
            for t in texts(&out.shapes) {
                // (Export has no left panel)
                if tname == "ops"
                    && t.rect.min.y >= 70.0
                    && t.rect.min.x < 390.0
                    && t.rect.max.x > 396.0
                    && t.rect.min.y < sh - 60.0
                {
                    problems.push(format!("{tname} {sw}x{sh}: \"{}\" at {:.0},{:.0} reaches {:.0}, past the left panel's edge (394)", t.text.chars().take(30).collect::<String>(), t.rect.min.x, t.rect.min.y, t.rect.max.x));
                }
                // (a ruler's number is clipped by design, and the G-code view scrolls)
                if t.text.trim().is_empty()
                    || t.clip.width() < 1.0
                    || t.rect.min.y < 70.0
                    || t.text.starts_with('(')
                    || t.text.parse::<f64>().is_ok()
                {
                    continue;
                }
                if t.rect.max.x > t.clip.max.x + 0.75 {
                    problems.push(format!("{tname} {sw}x{sh}: \"{}\" at {:.0},{:.0} runs out of its panel ({:.0} > {:.0})", t.text.chars().take(40).collect::<String>(), t.rect.min.x, t.rect.min.y, t.rect.max.x, t.clip.max.x));
                }
            }
        }
    }
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The buttons of the tool windows follow one rule: a window that does its job once has OK and Cancel; one that is used again and again
/// has Apply (does it, stays open) and Close. They sit in one row, the first label first.
#[test]
fn tool_windows_have_the_agreed_buttons() {
    let rule: &[(&str, &[&str])] = &[
        ("box", &["OK", "Cancel"]),
        ("surface", &["OK", "Cancel"]),
        ("surface spoilboard", &["OK", "Cancel"]),
        ("fingers", &["OK", "Cancel"]),
        ("combine", &["OK", "Cancel"]),
        ("fit joints", &["OK", "Cancel"]),
        ("offset", &["Apply", "Close"]),
        ("array", &["Apply", "Close"]),
        ("fillet", &["Apply", "Close"]),
        ("edit points", &["Apply", "Close"]),
        ("fillet on points", &["Apply", "Close"]),
    ];
    let mut problems = vec![];
    for (name, setup) in dialogs() {
        let Some((_, want)) = rule.iter().find(|(n, _)| *n == name) else {
            continue;
        };
        let mut a = project();
        setup(&mut a);
        let ctx = egui::Context::default();
        let mut last = None;
        for i in 0..8 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1500.0, 1000.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
        }
        let all = texts(&last.unwrap().shapes);
        let find = |l: &str| {
            all.iter().find(|t| {
                t.text == l && t.rect.min.x > 400.0 && t.rect.min.x < 1060.0 && t.rect.min.y > 100.0
            })
        };
        let found: Vec<_> = want.iter().map(|l| find(l)).collect();
        for (l, f) in want.iter().zip(&found) {
            if f.is_none() {
                problems.push(format!("{name}: no \"{l}\" button"));
            }
        }
        if found.iter().all(|f| f.is_some()) {
            let r: Vec<Rect> = found.iter().map(|f| f.unwrap().rect).collect();
            if (r[0].center().y - r[1].center().y).abs() > 3.0 {
                problems.push(format!("{name}: the buttons are not in one row"));
            }
            if r[0].min.x >= r[1].min.x {
                problems.push(format!(
                    "{name}: \"{}\" should come before \"{}\"",
                    want[0], want[1]
                ));
            }
        }
        for other in ["Apply", "OK", "Cancel", "Close", "Add box"] {
            if !want.contains(&other)
                && find(other)
                    .is_some_and(|t| t.rect.min.y > 150.0 && name != "box" || other == "Add box")
                && other != "Close"
            {
                problems.push(format!("{name}: has a \"{other}\" button it should not"));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The operation cards, every kind of operation with its options switched on, must not push text out of the right panel: a row that cannot wrap
/// (a hint next to a field) used to widen the card past the panel and cut off the text below it.
/// Since the inch fields were widened, text could also run past a card's own border while staying inside the panel (the unit after the plug
/// piece's Position Y, issue #11): every text must stay inside the card it is in. Run in English and Italian, each in a process of its own
/// (the language is global), in millimetres and in inches. The four are separate tests so that they run at the same time.
fn cards_fit_the_panel(code: &str, inches: bool) {
    let exe = std::env::current_exe().unwrap();
    let units = if inches { "in" } else { "mm" };
    let out = std::process::Command::new(&exe)
        .args(["--exact", "audit::cards_in_one_language", "--nocapture"])
        .env("PATIOCNC_CARDS_LANG", code)
        .env("PATIOCNC_CARDS_INCHES", if inches { "1" } else { "0" })
        .env(
            "PATIOCNC_CONFIG_DIR",
            std::env::temp_dir().join(format!("patiocnc-cards-{code}-{units}")),
        )
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{code}, {units}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn operation_cards_do_not_run_out_of_the_panel_en_mm() {
    cards_fit_the_panel("en", false);
}
#[test]
fn operation_cards_do_not_run_out_of_the_panel_en_in() {
    cards_fit_the_panel("en", true);
}
#[test]
fn operation_cards_do_not_run_out_of_the_panel_it_mm() {
    cards_fit_the_panel("it", false);
}
#[test]
fn operation_cards_do_not_run_out_of_the_panel_it_in() {
    cards_fit_the_panel("it", true);
}

/// The child process of `operation_cards_do_not_run_out_of_the_panel_*`: does nothing unless it is told which language to try.
/// `PATIOCNC_CARDS_INCHES` picks millimetres (`0`) or inches (`1`); without it, both.
#[test]
fn cards_in_one_language() {
    let Ok(code) = std::env::var("PATIOCNC_CARDS_LANG") else {
        return;
    };
    patiocnc_core::i18n::set_language(&code);
    let units: &[bool] = match std::env::var("PATIOCNC_CARDS_INCHES").as_deref() {
        Ok("0") => &[false],
        Ok("1") => &[true],
        _ => &[false, true],
    };
    let mut problems = vec![];
    for kind in patiocnc_core::opkind::OpKind::ALL {
        // 0: plain, 1: every option on, 2: a flat depth with no end mill (an older project; its hint line is the longest text), 3: a plug cut
        // from a separate piece (its own size and position fields), 4: the same piece taking the main stock's place
        for state in 0..5 {
            let (busy, flat_only, piece) = (state == 1, state == 2, state >= 3);
            if flat_only && kind != patiocnc_core::opkind::OpKind::VCarve
                || piece && kind != patiocnc_core::opkind::OpKind::Plug
            {
                continue;
            }
            for &inches in units {
                for (sw, sh) in [(1500.0_f32, 1000.0_f32), (1354.0, 640.0)] {
                    let mut a = project();
                    a.ui.disp_in = inches;
                    a.ui.frac_in = inches;
                    a.edit(None, |d| {
                        let id = |shape: &str| {
                            d.tools
                                .iter()
                                .find(|t| t.shape == shape)
                                .map(|t| t.id.clone())
                        };
                        let (flat, vbit, ball) = (id("flat"), id("vbit"), id("ball"));
                        let o = &mut d.ops[0];
                        o.p.kind = kind;
                        o.p.tool = match kind {
                            patiocnc_core::opkind::OpKind::VCarve
                            | patiocnc_core::opkind::OpKind::Photo => vbit.clone(),
                            patiocnc_core::opkind::OpKind::Relief => ball.clone(),
                            _ => flat.clone(),
                        }
                        .unwrap_or_default();
                        if busy {
                            o.p.tabs = true;
                            o.p.helix = true;
                            o.p.adaptive = true;
                            o.p.air = true;
                            o.p.pause = Some(String::new());
                            o.p.lead = Some(2.0);
                            o.p.w_leave = Some(0.3);
                            o.p.flat = Some(1.0);
                            o.p.tool2 = flat.clone();
                            o.p.rest = flat.clone();
                            o.p.custom = Some(patiocnc_core::model::CustomFeeds {
                                rpm: Some(9000.0),
                                feed: Some(700.0),
                                plunge: Some(200.0),
                                so: Some(30.0),
                            });
                            o.p.custom2 = o.p.custom.clone();
                        } else if flat_only {
                            o.p.flat = Some(1.0);
                        } else if kind == patiocnc_core::opkind::OpKind::VCarve
                            || kind == patiocnc_core::opkind::OpKind::Inlay
                            || kind == patiocnc_core::opkind::OpKind::Plug
                        {
                            o.p.tool2 = flat.clone();
                        }
                        if piece {
                            o.p.piece = Some(patiocnc_core::model::PlugPiece {
                                x: 1234.5678,
                                y: -1234.5678,
                                w: 1234.5678,
                                h: 1234.5678,
                                t: 12.3456,
                                mat: "wood".into(),
                                zr: "ll".into(),
                                zm: "top".into(),
                                zh: 0.0,
                                same: state == 4,
                            });
                        }
                    });
                    a.after_doc_edit();
                    let _ = crate::fuzz::settle(&mut a);
                    let ctx = egui::Context::default();
                    let mut last = None;
                    for i in 0..8 {
                        let input = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(sw, sh))),
                            time: Some(0.1 * (i + 1) as f64),
                            ..Default::default()
                        };
                        last = Some(crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)));
                    }
                    let out = last.unwrap();
                    // the cards: the outlined rectangles in the right panel, as wide as most of it
                    let cards = card_rects(&out.shapes, sw);
                    for t in texts(&out.shapes) {
                        // text in the right panel only (a label on the drawing can be drawn under it, clipped to the drawing)
                        if t.text.trim().is_empty()
                            || t.rect.min.x < sw - 470.0
                            || t.clip.max.x < sw - 30.0
                            || t.rect.min.y < 70.0
                            || t.rect.min.y > sh - 40.0
                        {
                            continue;
                        }
                        let what = if busy {
                            " with every option"
                        } else if flat_only {
                            " with a flat depth and no end mill"
                        } else if piece {
                            " cut from a separate piece"
                        } else {
                            ""
                        };
                        let card = cards
                            .iter()
                            .filter(|c| c.contains(t.rect.left_center()))
                            .min_by(|a, b| a.width().total_cmp(&b.width()));
                        if let Some(c) = card {
                            if t.rect.max.x > c.max.x - 1.0 && t.rect.max.x <= t.clip.max.x + 0.75 {
                                problems.push(format!("{kind}{what} ({}, {sw}x{sh}): \"{}\" runs past the card's border ({:.0} > {:.0})", if inches { "in" } else { "mm" }, t.text.chars().take(50).collect::<String>(), t.rect.max.x, c.max.x - 1.0));
                            }
                        }
                        if t.rect.max.x > t.clip.max.x + 0.75 || t.rect.max.x > sw - 6.0 {
                            problems.push(format!("{kind}{what} ({}, {sw}x{sh}): \"{}\" runs out of the panel ({:.0} > {:.0})", if inches { "in" } else { "mm" }, t.text.chars().take(50).collect::<String>(), t.rect.max.x, t.clip.max.x.min(sw - 6.0)));
                        }
                    }
                }
            }
        }
    }
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "{code}: {} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// The outlined rectangles in the right panel at least 150 wide: the operation cards and the frames inside them.
fn card_rects(shapes: &[egui::epaint::ClippedShape], sw: f32) -> Vec<Rect> {
    fn walk(s: &egui::Shape, sw: f32, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Rect(r)
                if r.stroke.width > 0.0 && r.rect.width() >= 150.0 && r.rect.min.x > sw - 480.0 =>
            {
                out.push(r.rect)
            }
            egui::Shape::Vec(v) => {
                for x in v {
                    walk(x, sw, out);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, sw, &mut out);
    }
    out
}

/// A dialog is as wide in Italian as in English: only the side panels are widened for the language (`i18n::width_factor`, used in main.rs).
/// A dialog's controls fit at the English width in every language (the dialog audit checks them), so a window that grew with the language
/// would only be empty room. (The language is a global, so this reads the source instead of switching it under the other tests.)
#[test]
fn dialogs_are_not_widened_for_the_language() {
    fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, bad);
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || ["main.rs", "audit.rs"].contains(&name.as_str()) {
                continue;
            }
            for (n, l) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
                if l.contains("width_factor") && !l.trim_start().starts_with("//") {
                    bad.push(format!("{name}:{}", n + 1));
                }
            }
        }
    }
    let mut bad = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut bad,
    );
    assert!(
        bad.is_empty(),
        "a dialog must not change its width with the language: {bad:?}"
    );
}

/// Survey (run with `--ignored --nocapture`): every number field drawn in the dialogs and operation cards, in mm and in inches, with the
/// width it has and the width its longest likely text needs. Prints the fields whose text does not fit.
#[test]
#[ignore]
fn survey_of_number_fields() {
    use std::collections::BTreeMap;
    let mut suffixed: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: BTreeMap<(String, bool), (f32, f32, f32, f64)> = BTreeMap::new(); // (at, inches) -> (min width, need dec, need frac, hi)
    let mut run = |a: &mut App, screen: egui::Vec2| {
        let ctx = egui::Context::default();
        for i in 0..8 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
            if i < 7 {
                crate::widgets::numlog::take(&ctx);
            }
        }
        for e in crate::widgets::numlog::take(&ctx) {
            if !e.suffix.is_empty() {
                suffixed.insert(e.at.clone(), e.suffix.clone());
            }
            let k = (e.at.clone(), e.inches);
            let cur = seen.entry(k).or_insert((f32::MAX, 0.0, 0.0, e.hi));
            cur.0 = cur.0.min(e.width);
            cur.1 = cur.1.max(e.need_dec);
            cur.2 = cur.2.max(e.need_frac.unwrap_or(0.0));
        }
    };
    for inches in [false, true] {
        for (sw, sh) in [(1500.0_f32, 1000.0_f32), (1354.0, 640.0)] {
            for (_, setup) in dialogs() {
                let mut a = project();
                a.ui.disp_in = inches;
                a.ui.frac_in = inches;
                setup(&mut a);
                run(&mut a, egui::vec2(sw, sh));
            }
            for kind in patiocnc_core::opkind::OpKind::ALL {
                let mut a = project();
                a.ui.disp_in = inches;
                a.ui.frac_in = inches;
                a.edit(None, |d| {
                    let id = |shape: &str| {
                        d.tools
                            .iter()
                            .find(|t| t.shape == shape)
                            .map(|t| t.id.clone())
                    };
                    let (flat, vbit, ball) = (id("flat"), id("vbit"), id("ball"));
                    let o = &mut d.ops[0];
                    o.p.kind = kind;
                    o.p.tool = match kind {
                        patiocnc_core::opkind::OpKind::VCarve
                        | patiocnc_core::opkind::OpKind::Photo => vbit.clone(),
                        patiocnc_core::opkind::OpKind::Relief => ball.clone(),
                        _ => flat.clone(),
                    }
                    .unwrap_or_default();
                    o.p.tabs = true;
                    o.p.helix = true;
                    o.p.adaptive = true;
                    o.p.air = true;
                    o.p.pause = Some(String::new());
                    o.p.lead = Some(2.0);
                    o.p.w_leave = Some(0.3);
                    o.p.flat = Some(1.0);
                    o.p.tool2 = flat.clone();
                    o.p.rest = flat.clone();
                    o.p.custom = Some(patiocnc_core::model::CustomFeeds {
                        rpm: Some(9000.0),
                        feed: Some(700.0),
                        plunge: Some(200.0),
                        so: Some(30.0),
                    });
                    o.p.custom2 = o.p.custom.clone();
                });
                a.after_doc_edit();
                let _ = crate::fuzz::settle(&mut a);
                run(&mut a, egui::vec2(sw, sh));
            }
            let mut a = project();
            a.ui.disp_in = inches;
            a.ui.frac_in = inches;
            a.doc
                .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
            run(&mut a, egui::vec2(sw, sh));
        }
    }
    println!(
        "{:<34} {:>5} {:>7} {:>6}  {:<4} verdict",
        "field made at", "wide", "needDec", "needFr", "unit"
    );
    for ((at, inches), (w, nd, nf, hi)) in &seen {
        let need = if *inches { nd.max(*nf) } else { *nd };
        let verdict = if *w + 0.5 >= need {
            "fits"
        } else if *w + 0.5 >= need * 0.75 {
            "tight (shrinks)"
        } else {
            "SHRINKS MUCH"
        };
        if verdict != "fits" {
            println!(
                "{:<34} {:>5.0} {:>7.0} {:>6.0}  {:<4} {}  (max {hi})",
                at,
                w,
                nd,
                nf,
                if *inches { "in" } else { "mm" },
                verdict
            );
        }
    }
    for (at, sfx) in &suffixed {
        println!("unit or sign inside the field: {at} {sfx:?}");
    }
    println!("{} field sites seen", seen.len());
}

/// A number field holds only the number: the unit (mm, in, %, °) is a label after it, so that the field has room for the digits.
/// (Reads the source: a call of `num`, `len`, `dv_w`, `dv_r`, `dl_w` or `dl_r` must end with an empty suffix.)
#[test]
fn units_are_outside_the_number_fields() {
    fn walk(dir: &std::path::Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, bad);
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || ["audit.rs", "widgets.rs"].contains(&name.as_str()) {
                continue;
            }
            for (n, l) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
                let t = l.trim_start();
                if t.starts_with("//") || t.contains("fn ") || t.contains("assert") {
                    continue;
                }
                for call in [
                    "widgets::num(",
                    "widgets::len(",
                    "dv_w(",
                    "dv_r(",
                    "dl_w(",
                    "dl_r(",
                ] {
                    let Some(i) = l.find(call) else { continue };
                    // the call's last argument: what follows the last comma before its closing bracket
                    let rest = &l[i + call.len()..];
                    let mut depth = 1;
                    let mut end = None;
                    for (j, c) in rest.char_indices() {
                        match c {
                            '(' | '[' | '{' => depth += 1,
                            ')' | ']' | '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    end = Some(j);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    let Some(end) = end else { continue };
                    let mut depth = 0;
                    let mut last = 0;
                    for (j, c) in rest[..end].char_indices() {
                        match c {
                            '(' | '[' | '{' => depth += 1,
                            ')' | ']' | '}' => depth -= 1,
                            ',' if depth == 0 => last = j + 1,
                            _ => {}
                        }
                    }
                    let arg = rest[last..end].trim();
                    if arg != "\"\"" && arg != "suffix" {
                        bad.push(format!("{name}:{}: last argument {arg}", n + 1));
                    }
                }
            }
        }
    }
    let mut bad = Vec::new();
    walk(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut bad,
    );
    assert!(
        bad.is_empty(),
        "a unit goes after the number field, not inside it: {bad:#?}"
    );
}

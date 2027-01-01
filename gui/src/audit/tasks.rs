//! The audit of the tools in the inspector: every one of them, with every setting that brings up others, fits the panel's width at
//! both text scales, in both units and in every language.
use super::*;
use crate::toolhost::panel::tests::{parts, tasks};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldValue};
use patiocnc_core::tools::{corners, fit_joints, ShapeTool};

pub(crate) type Setup = Box<dyn Fn(&mut App)>;

/// Opens `t` on every shape of the project, with `choice` made and every switch on when `on`.
fn open(
    a: &mut App,
    t: &'static dyn ShapeTool,
    on: bool,
    choice: Option<(&'static str, &'static str)>,
) {
    let d = t.descriptor();
    a.ui.step = crate::app::Step::Design;
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a.open_tool_window(ToolWin::Shape(d.id));
    let ctx = FieldContext::default();
    if on {
        for f in d.fields.iter().filter(|f| f.kind == FieldKind::Bool) {
            a.tools.host.set(d.id, f.key, FieldValue::Bool(true), &ctx);
        }
    }
    if let Some((key, value)) = choice {
        a.tools.host.set(d.id, key, FieldValue::Choice(value), &ctx);
    }
}

/// Every tool in the inspector as it opens, and with each of its choices made and every switch on; and the ones that show
/// something else for what they were opened on.
pub(crate) fn all() -> Vec<(String, Setup)> {
    let mut out: Vec<(String, Setup)> = vec![];
    for t in tasks() {
        let d = t.descriptor();
        out.push((
            d.id.0.to_string(),
            Box::new(move |a| open(a, t, false, None)),
        ));
        let has = |of: fn(&FieldKind) -> bool| d.fields.iter().any(|f| of(&f.kind));
        if has(|k| *k == FieldKind::Bool) && !has(|k| matches!(k, FieldKind::Choice(_))) {
            let name = format!("{}, every switch on", d.id.0);
            out.push((name, Box::new(move |a| open(a, t, true, None))));
        }
        for f in d.fields {
            let FieldKind::Choice(choices) = f.kind else {
                continue;
            };
            for c in choices {
                let name = format!("{}, {} {}", d.id.0, f.key, c.key);
                let choice = Some((f.key, c.key));
                out.push((name, Box::new(move |a| open(a, t, true, choice))));
            }
        }
    }
    out.push((
        "fit joints on a fitted sample".into(),
        Box::new(|a| {
            a.ui.step = crate::app::Step::Design;
            crate::fitjoints::open_on_fitted_sample(a);
            assert!(a.tools.host.is_open(fit_joints::ID));
        }),
    ));
    out.push((
        "corners on points".into(),
        Box::new(|a| {
            a.ui.step = crate::app::Step::Design;
            let id = a.doc.data().loops[0].id;
            a.doc.set_selection([id].into_iter().collect());
            a.canvas.mode = crate::app::Mode::Node;
            a.canvas.node_edit = Some(id);
            a.canvas.node_sel = [0, 1].into_iter().collect();
            a.open_tool_window(ToolWin::Shape(corners::ID));
        }),
    ));
    let own = own().into_iter();
    out.extend(own.map(|(name, setup)| (name.to_string(), Box::new(setup) as Setup)));
    out
}

/// A state of a tool: its name and what opens it.
pub(crate) type Task = (&'static str, fn(&mut App));

/// The tools that are not registered shape tools (`OWN_TOOLS`), in each state that shows other rows.
pub(crate) fn own() -> Vec<Task> {
    use patiocnc_core::shapes::{linked::Feature, LinkedOffset, OffsetSide};
    fn on_all(a: &mut App, w: ToolWin) {
        a.ui.step = crate::app::Step::Design;
        a.doc
            .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
        a.open_tool_window(w);
    }
    fn linked(a: &mut App, of: impl Fn(patiocnc_core::ids::ObjectId) -> Feature) {
        let id = a.doc.data().loops[0].id;
        a.ui.step = crate::app::Step::Design;
        a.doc.set_selection([id].into_iter().collect());
        a.open_tool_window(ToolWin::TileFill);
        a.tools.tile_fill.open_geometry(None, of(id));
    }
    fn with_cutters(a: &mut App) {
        let tools = patiocnc_core::setup::starter_tools(Default::default());
        a.edit(None, |d| d.tools = tools);
    }
    vec![
        ("array", |a| on_all(a, ToolWin::Array)),
        ("array, circle", |a| {
            on_all(a, ToolWin::Array);
            a.tools.array.circular = true;
        }),
        ("array, path", |a| {
            on_all(a, ToolWin::Array);
            a.tools.array.along = true;
            a.tools.array.path = Some(a.doc.data().loops[0].id);
            a.tools.array.picking = true;
        }),
        ("array, a live one", |a| {
            let id = a.doc.data().loops[0].id;
            a.ui.step = crate::app::Step::Design;
            a.doc.set_selection([id].into_iter().collect());
            a.tools.array.cols = 2.0;
            assert_eq!(a.array_selection(), None);
            a.open_tool_window(ToolWin::Array);
            assert!(a.tools.array.editing.is_some());
        }),
        ("surface, no cutter", |a| {
            a.edit(None, |d| d.tools.clear());
            on_all(a, ToolWin::Surface);
        }),
        ("surface", |a| {
            with_cutters(a);
            on_all(a, ToolWin::Surface);
        }),
        ("surface, spoilboard", |a| {
            with_cutters(a);
            on_all(a, ToolWin::Surface);
            a.tools.surface.spoil = true;
            a.tools.surface.fill_area = false;
        }),
        ("relief", |a| on_all(a, ToolWin::Relief)),
        ("relief, rounded and too high", |a| {
            on_all(a, ToolWin::Relief);
            let p = &mut a.tools.reliefgen.params;
            p.profile = patiocnc_core::reliefshapes::Profile::Rounded;
            p.height = 190.0;
        }),
        ("tile fill", |a| {
            let id = a.doc.data().loops[0].id;
            a.ui.step = crate::app::Step::Design;
            a.doc.set_selection([id].into_iter().collect());
            a.open_tool_window(ToolWin::TileFill);
        }),
        ("tile fill, own tile", |a| {
            on_all(a, ToolWin::TileFill);
            a.tools.tile_fill.own_tile();
        }),
        ("linked offset", |a| {
            linked(a, |source| Feature::Offset {
                offset: LinkedOffset {
                    source,
                    distance_mm: 2.0,
                    side: OffsetSide::Outside,
                },
            })
        }),
    ]
}

/// What is wrong with the tool's panel of `a`, drawn for a while on a screen of this size.
fn problems(a: &mut App, screen: egui::Vec2, scale: f32) -> Vec<String> {
    let ctx = crate::fields::number::tests::styled(scale * crate::theme::DEFAULT_FONT_SIZE);
    let mut shapes = vec![];
    for i in 0..60 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        shapes = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui)).shapes;
        if i > 6 && a.tools.host.search_why().is_none() {
            break;
        }
        if i > 6 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let Some(panel) = parts(&ctx) else {
        return vec!["no panel".into()];
    };
    let (left, right) = (panel.foot.left(), panel.foot.right());
    let mut bad = vec![];
    let mine: Vec<T> = texts(&shapes)
        .into_iter()
        .filter(|t| {
            let own = t.clip.left() >= left - 9. * scale && t.clip.right() > right - 2.;
            own && !t.text.trim().is_empty() && t.rect.intersect(t.clip).is_positive()
        })
        .filter(|t| t.rect.top() >= panel.fields.top() - 40. * scale)
        .filter(|t| t.rect.bottom() <= panel.foot.bottom() + 1.)
        .collect();
    if mine.len() < 5 {
        let found: Vec<&str> = mine.iter().map(|t| t.text.as_str()).collect();
        bad.push(format!("only these texts were found: {found:?}"));
    }
    for (i, t) in mine.iter().enumerate() {
        if t.rect.left() < left - 0.75 || t.rect.right() > right + 0.75 {
            let r = t.rect.x_range();
            bad.push(format!(
                "{:?} leaves the panel: {r:?} of {left}..{right}",
                t.text
            ));
        }
        for q in &mine[i + 1..] {
            let o = t.rect.intersect(t.clip).intersect(q.rect.intersect(q.clip));
            if o.is_positive() && o.width() > 2. && o.height() > 5. {
                bad.push(format!("{:?} and {:?} are over each other", t.text, q.text));
            }
        }
    }
    bad
}

const SCREENS: [(f32, f32, f32); 6] = [
    (1354., 640., 1.),
    (1354., 1400., 1.),
    (1354., 640., 1.5),
    (1354., 1400., 1.5),
    (680., 640., 1.),
    (680., 640., 1.5),
];

fn check(lang: Option<&str>, screens: &[(f32, f32, f32)]) {
    let mut bad = vec![];
    for (name, setup) in all() {
        for inches in [false, true] {
            if inches && lang.is_some() {
                continue;
            }
            let mut a = project();
            if let Some(lang) = lang {
                patiocnc_core::i18n::set_language(lang);
            }
            (a.ui.disp_in, a.ui.frac_in) = (inches, inches);
            setup(&mut a);
            for &(w, h, scale) in screens {
                a.tools.host.call();
                let found = problems(&mut a, egui::vec2(w, h), scale);
                let at = format!("{name}, inches {inches}, {w}x{h} x{scale} {lang:?}");
                bad.extend(found.iter().map(|p| format!("{at}: {p}")));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} problems:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn every_tool_fits_the_inspector() {
    check(None, &SCREENS);
}

/// The same in the other languages, in a process of their own (the language is global).
#[test]
fn every_tool_fits_the_inspector_in_every_language() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "audit::tasks::tools_in_the_languages",
            "--nocapture",
        ])
        .env("PATIOCNC_TASKS_LANG", "1")
        .env(
            "PATIOCNC_CONFIG_DIR",
            std::env::temp_dir().join("patiocnc-tasks-lang"),
        )
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let n = patiocnc_core::i18n::LANGUAGES.len();
    assert_eq!(text.matches("LANGUAGE\t").count(), n, "{text}");
}

/// The child process of `every_tool_fits_the_inspector_in_every_language`: does nothing unless it is told to.
#[test]
fn tools_in_the_languages() {
    if std::env::var("PATIOCNC_TASKS_LANG").is_err() {
        return;
    }
    for (code, ..) in patiocnc_core::i18n::LANGUAGES {
        check(Some(code), &[SCREENS[1], SCREENS[3], SCREENS[5]]);
        assert_eq!(patiocnc_core::i18n::language(), *code);
        println!("\nLANGUAGE\t{code}");
    }
}

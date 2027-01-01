//! Every way a selection reaches the project through a command of the core: none changes, copies or deletes the loose shapes of a selection
//! and leaves a placed group, or a shape of one, behind without saying so. A new command that takes a selection fails
//! `every_command_that_takes_a_selection_is_listed` until it is put in the list here, with what it does about groups.
use patiocnc_core::commands::{self, arrays, curves, fit_joints, groups, modify};
use patiocnc_core::curve::primitive::PrimitiveValue;
use patiocnc_core::document::Document;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::*;
use patiocnc_core::selection::Selection;
use patiocnc_core::tools::{ToolContext, Unavailable, REGISTRY};
use patiocnc_core::{parts, shapes, why};
use std::collections::BTreeSet;

/// What a command does with a selection of loose shapes and a placed group, or a shape of the group.
enum Does {
    /// Changes everything selected, or nothing: run below.
    All(fn(&mut Document, &Selection)),
    /// Changes the shapes of groups with the loose ones (`parts::lift`): run below. More: `grouped_tools`.
    Lifts(fn(&mut Document, &Selection)),
    /// Works on shapes of a group as on loose shapes, and on whole placed groups or not at all: tested where the note says.
    Links(&'static str),
    /// Takes no mixed selection, for the reason given.
    Other(&'static str),
}
use Does::{All, Lifts, Links, Other};

const FROM: [f64; 4] = [0.0, 0.0, 50.0, 50.0];
const TO: [f64; 4] = [0.0, 0.0, 70.0, 60.0];

fn grid() -> GridArray {
    GridArray {
        cols: 2,
        rows: 1,
        sx: 150.0,
        sy: 10.0,
        ..GridArray::default()
    }
}

const COMMANDS: &[(&str, Does)] = &[
    (
        "arrays::create_for",
        All(|d, s| {
            arrays::create_for(d, s, grid(), true).unwrap();
        }),
    ),
    (
        "arrays::copy_grid",
        All(|d, s| {
            arrays::copy_grid(d, s, &grid()).unwrap();
        }),
    ),
    (
        "arrays::copy_steps",
        All(|d, s| {
            let step = [arrays::Step::Turn(90.0)];
            arrays::copy_steps(d, s, &step, [0.0; 2], [0.0; 2]).unwrap();
        }),
    ),
    (
        "curves::reverse_curves",
        Lifts(|d, s| {
            let _ = curves::reverse_curves(d, s);
        }),
    ),
    (
        "curves::convert::convert_to_polylines",
        Lifts(|d, s| {
            let _ = curves::convert_to_polylines(d, s);
        }),
    ),
    (
        "curves::convert::convert_to_curves",
        Lifts(|d, s| {
            let _ = curves::convert_to_curves(d, s, Some(0.1));
        }),
    ),
    (
        "curves::convert::convert_to_paths",
        Lifts(|d, s| {
            let _ = curves::convert_to_paths(d, s);
        }),
    ),
    (
        "curves::convert::set_primitive_value",
        Lifts(|d, s| {
            let _ = curves::set_primitive_value(d, s, PrimitiveValue::Width(30.0), false);
        }),
    ),
    ("drawing::detach", Other("the delete question gives it the loose shapes, and lists the groups beside them without a Detach button")),
    (
        "fit_joints::fit_selection",
        All(|d, s| {
            let p = fit_joints::carried_overrides(d.data(), s);
            let p = fit_joints::FitParams { overrides: p, ..Default::default() };
            let _ = fit_joints::fit_selection(d, s, &p).unwrap();
        }),
    ),
    ("fit_joints::carried_overrides", Other("reads")),
    ("fit_joints::selected_fit_set", Other("reads: a set is selected only when nothing else is")),
    ("fit_joints::selected_fit_values", Other("reads")),
    ("groups::copies::array", All(|d, s| { let _ = groups::array(d, s, grid()); })),
    ("groups::copies::duplicate_independent", All(|d, s| { let _ = groups::duplicate_independent(d, s, [90.0, 0.0]); })),
    ("groups::copies::duplicate_linked", Other("one placed group, refused with anything beside it: run below")),
    ("groups::copies::unlink", Other("the same")),
    (
        "sheets::move_to_sheet",
        All(|d, s| {
            let to = commands::sheets::add(d, ObjectId::NONE).unwrap().value.id;
            if !commands::sheets::move_to_sheet(d, s, to).unwrap().changed.any() {
                d.undo(patiocnc_core::history::Scope::All);
            }
        }),
    ),
    ("groups::resize::fit_to_stock", All(|d, s| { let _ = groups::fit_to_stock(d, s); })),
    ("groups::resize::resize_drag", All(|d, s| {
        let start = d.data().clone();
        let _ = groups::resize_drag(d, &start, s, FROM, TO);
        d.end_continuous();
    })),
    ("groups::resize::resize_unlinked", All(|d, s| { let _ = groups::resize_unlinked(d, s, FROM, TO); })),
    ("groups::structure::add_to_group", Other("takes the target by its id: run below")),
    ("groups::structure::group", All(|d, s| { let _ = groups::group(d, s); })),
    ("groups::structure::remove_from_group", Other("things of one group: run below")),
    ("groups::structure::ungroup", Other("placed groups; a loose shape beside them has no group to end: run below")),
    (
        "linked::add_inlay",
        All(|d, s| {
            let _ = commands::linked::add_inlay(d, s, None).unwrap();
        }),
    ),
    ("update_shapes", Other("builds changes for the commands here")),
    ("edit_shapes", Other("one loose shape by its id, or a caller that is listed here")),
    ("translate_changes", Other("builds changes: Align and Nest refuse before they plan")),
    ("translate_each_changes", Other("the same")),
    ("translate_each", Other("the same")),
    (
        "translate_selection",
        All(|d, s| {
            commands::translate_selection(d, s, 5.0, 3.0).unwrap();
        }),
    ),
    (
        "drag_selection",
        All(|d, s| {
            commands::drag_selection(d, s, 5.0, 3.0).unwrap();
            d.end_continuous();
        }),
    ),
    ("delete_changes", Other("builds changes for delete_selection")),
    (
        "delete_selection",
        All(|d, s| {
            commands::delete_selection(d, s).unwrap();
        }),
    ),
    ("add_operation_changes", Other("builds changes for add_operation")),
    ("add_operation", Links("whole_groups::an_operation_added_to_a_group_cuts_all_its_shapes")),
    (
        "modify::duplicate",
        All(|d, s| {
            modify::duplicate(d, s).unwrap();
        }),
    ),
    (
        "modify::offset",
        Lifts(|d, s| {
            modify::offset(d, s, 2.0, true).unwrap();
        }),
    ),
    (
        "modify::mirror",
        All(|d, s| {
            modify::mirror(d, s, true).unwrap();
        }),
    ),
    (
        "modify::mirror_copy",
        All(|d, s| {
            modify::mirror_copy(d, s, true, 7.0).unwrap();
        }),
    ),
    (
        "modify::rotate",
        All(|d, s| {
            modify::rotate(d, s, [55.0, 52.5], 30.0).unwrap();
        }),
    ),
    (
        "modify::rotate_frame",
        All(|d, s| {
            modify::rotate_frame(d, s, [55.0, 52.5], 30.0).unwrap();
            d.end_continuous();
        }),
    ),
    (
        "modify::rotate_drag",
        All(|d, s| {
            let start = modify::TurnStart::of(d.data(), s);
            modify::rotate_drag(d, s, &start, [55.0, 52.5], 30.0).unwrap();
            d.end_continuous();
        }),
    ),
    (
        "modify::resize_drag",
        All(|d, s| {
            let shapes = d.data().loops.iter().filter(|l| s.contains(&l.id));
            let orig: Vec<_> = shapes.map(|l| (l.id, l.clone())).collect();
            modify::resize_drag(d, s, &orig, FROM, TO).unwrap();
            d.end_continuous();
        }),
    ),
    (
        "modify::selection_bar_frame",
        All(|d, s| {
            let fit = Some((FROM, TO));
            let edit = modify::BarEdit { fit, ..Default::default() };
            modify::selection_bar_frame(d, s, edit).unwrap();
            d.end_continuous();
        }),
    ),
    (
        "parts::make_part",
        All(|d, s| {
            commands::parts::make_part(d, s).unwrap();
        }),
    ),
    ("parts::make_unique", Other("works on placed parts by name; loose shapes have nothing to make unique")),
    ("parts::break_into_shapes", Other("the same: loose shapes are shapes already")),
    ("parts::set_skip", Other("the same: a loose shape is not cut by taking it out of its operations")),
    ("project::apply_preset", Links("whole_groups::a_preset_applies_to_a_group")),
    ("project::add_inlay", Links("whole_groups::an_inlay_on_a_group_has_its_pocket_and_plug_on_every_shape")),
    ("project::move_to_layer", Links("whole_groups::a_move_to_a_layer_takes_the_shapes_of_a_group_along_or_nothing")),
    ("regen::selected_box", Other("reads: a box is selected only when nothing else is")),
    ("regen::build_relief", Other("reads the shapes, those of groups included, or refuses: grouped_tools::shape_tools::a_relief_follows_shapes_in_groups")),
];

/// The names of the commands in `src/commands` that take a selection, with their module. The shapes named inside a
/// `commands::panel::Intent` are not found this way: those are the ones a card or a menu of the operations panel was opened for, and
/// a new kind of intent needs a test of its own (`whole_groups`, and `cards/tests/rows.rs` in the app).
fn taking_a_selection() -> BTreeSet<String> {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            if name == "tests" {
                continue;
            }
            if p.is_dir() {
                files(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut all = vec![];
    files(&root, &mut all);
    let mut out = BTreeSet::new();
    for f in all {
        let module = f.strip_prefix(&root).unwrap().with_extension("");
        let module = module.to_string_lossy().replace('/', "::");
        let text = std::fs::read_to_string(&f).unwrap();
        for part in text.split("\npub fn ").skip(1) {
            let name = part.split(['(', '<']).next().unwrap();
            let params = part.split(") ->").next().unwrap();
            if params.contains("Selection") || params.contains("&[ObjectId]") {
                out.insert(match module.as_str() {
                    "mod" => name.to_string(),
                    m => format!("{m}::{name}"),
                });
            }
        }
    }
    out
}

#[test]
fn every_command_that_takes_a_selection_is_listed() {
    let found = taking_a_selection();
    let listed: BTreeSet<String> = COMMANDS.iter().map(|c| c.0.to_string()).collect();
    assert_eq!(listed.len(), COMMANDS.len(), "listed twice");
    assert_eq!(found, listed);
    // a test that is pointed at is there
    let tests = include_str!("whole_groups.rs");
    for (name, does) in COMMANDS {
        match does {
            Links(t) => {
                let t = t.strip_prefix("whole_groups::").unwrap();
                assert!(tests.contains(&format!("fn {t}()")), "{name}: {t}");
            }
            Other(why) => assert!(!why.is_empty()),
            All(_) | Lifts(_) => {}
        }
    }
}

/// Two loose curves and a group of two more, the group one or two levels deep: the project, the loose shapes, a shape of the group and
/// the placed group.
fn drawing(deep: bool) -> (ProjectData, Vec<ObjectId>, ObjectId, ObjectId) {
    drawing_of(circles(&[[10.0, 10.0], [30.0, 10.0]]), deep)
}

fn circles(at: &[[f64; 2]]) -> Vec<LoopData> {
    at.iter()
        .map(|&c| {
            let mut l = LoopData::default();
            let circle = patiocnc_core::curve::Contour::circle_of(c, 8.0).unwrap();
            l.set_native(circle, None).unwrap();
            l
        })
        .collect()
}

/// [`drawing`] with `loose` in place of the two loose curves.
fn drawing_of(
    loose: Vec<LoopData>,
    deep: bool,
) -> (ProjectData, Vec<ObjectId>, ObjectId, ObjectId) {
    let mut d = shapes::blank_project().data;
    let n = loose.len();
    d.loops = loose;
    d.loops.extend(circles(&[[60.0, 10.0], [60.0, 40.0]]));
    d.add_layer("Second");
    patiocnc_core::ids::normalize(&mut d);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let mut top =
        parts::make_part(&mut d, &Selection::from([ids[n], ids[n + 1]]), "Group").unwrap();
    if deep {
        let at = d.instances.iter().position(|i| i.id == top).unwrap();
        let child = d.instances.remove(at);
        let part = patiocnc_core::ids::fresh(&mut d);
        d.parts.push(PartDef {
            id: part,
            name: "Outer".into(),
            children: vec![child],
            ..PartDef::default()
        });
        top = patiocnc_core::ids::fresh(&mut d);
        d.instances.push(PartInstance {
            id: top,
            part,
            ..PartInstance::default()
        });
    }
    let inner = d.parts.iter().flat_map(|p| &p.loops).next().unwrap().id;
    (d, ids[..n].to_vec(), inner, top)
}

/// The outlines of the placed groups, at any depth, where they are on the stock.
fn placed(d: &ProjectData) -> Vec<Vec<i64>> {
    let mut d = d.clone();
    d.loops.clear();
    let cut = patiocnc_core::expand::cutting(&d);
    cut.loops.iter().map(|l| l.pts.to_vec()).collect()
}

fn document(d: &ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d.clone();
    Document::new(f, String::new())
}

#[test]
fn a_command_changes_all_of_the_selection_or_none_of_it() {
    let mut wrong = vec![];
    for deep in [false, true] {
        for (name, does) in COMMANDS {
            let All(run) = does else {
                continue;
            };
            let (d, lone, inner, top) = if *name == "fit_joints::fit_selection" {
                // the only one that needs more than two curves: a design with joints
                drawing_of(crate::fit_joints::imported("box-3mm.svg"), deep)
            } else {
                drawing(deep)
            };
            let with = |more: &[ObjectId]| lone.iter().chain(more).copied().collect::<Selection>();
            // it does something to loose shapes
            let mut doc = document(&d);
            run(&mut doc, &with(&[]));
            let works = doc.data() != &d;
            if !works {
                wrong.push(format!("{name}: nothing happens to loose shapes"));
            }
            // a shape of the group: nothing
            let mut doc = document(&d);
            run(&mut doc, &with(&[inner]));
            let now = doc.data();
            // an id that was handed out is not given again, also after an undo
            let same = now.sid >= d.sid && {
                let mut now = now.clone();
                now.sid = d.sid;
                now == d
            };
            if !same || doc.history().undo_len() != 0 {
                wrong.push(format!(
                    "{name}, deep {deep}: leaves a shape of a group behind"
                ));
            }
            // the whole group, also with one of its shapes: the loose shapes and the group, or nothing
            for sel in [with(&[top]), with(&[top, inner])] {
                let mut doc = document(&d);
                run(&mut doc, &sel);
                let now = doc.data();
                let loose =
                    now.loops != d.loops || now.relief != d.relief || now.groups != d.groups;
                if loose != (placed(now) != placed(&d)) {
                    wrong.push(format!("{name}, deep {deep}: leaves a whole group behind"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What works on the shapes of groups changes every shape selected, loose or not, in one step, or none when a group is linked.
#[test]
fn a_command_on_the_shapes_of_groups_changes_all_of_the_selection() {
    for deep in [false, true] {
        let (curves, lone, inner, top) = drawing(deep);
        let mut polylines = curves.clone();
        let of_groups = polylines.parts.iter_mut().flat_map(|p| &mut p.loops);
        for l in polylines.loops.iter_mut().chain(of_groups) {
            let b = shapes::bbox(l).unwrap();
            let made = shapes::new_ellipse([b[0], b[1]], [b[2], b[3]], None);
            *l = LoopData { id: l.id, ..made };
        }
        for (name, does) in COMMANDS {
            let Lifts(run) = does else { continue };
            // these need a drawn shape; a circle of two arcs is one with nothing left to convert
            let d = match *name {
                "curves::convert::convert_to_curves"
                | "curves::convert::convert_to_paths"
                | "curves::convert::set_primitive_value" => &polylines,
                _ => &curves,
            };
            for other in [inner, top] {
                let sel = Selection::from([lone[0], lone[1], other]);
                let mut doc = document(d);
                run(&mut doc, &sel);
                let now = doc.data();
                assert!(now.loops != d.loops && now.parts != d.parts, "{name}");
                assert_eq!(doc.history().undo_len(), 1, "{name}");
                // with a linked copy of the group: nothing
                let mut linked = d.clone();
                let mut copy = linked.instances[0].clone();
                copy.id = patiocnc_core::ids::fresh(&mut linked);
                copy.x += 100.0;
                linked.instances.push(copy);
                let mut doc = document(&linked);
                let linked = doc.data().clone();
                run(&mut doc, &sel);
                assert!(*doc.data() == linked, "{name}");
            }
        }
    }
}

/// The tool windows plan and apply through the registry, so a new tool is tested here without being listed.
#[test]
fn no_shape_tool_leaves_part_of_a_mixed_selection_behind() {
    let (d, lone, inner, top) = drawing(true);
    let values = |t: &dyn patiocnc_core::tools::ShapeTool| {
        patiocnc_core::settings::Values::defaults(t.descriptor().fields)
    };
    for other in [inner, top] {
        let sel = Selection::from([lone[0], lone[1], other]);
        let ctx = ToolContext {
            data: &d,
            selection: &sel,
            revision: 0,
            points: None,
            sheet: ObjectId::NONE,
            in_group: false,
            lifts: None,
            groups: None,
        };
        for t in REGISTRY {
            let id = t.descriptor().id.0;
            match (t.available(&ctx), id) {
                // a box is new shapes: it does not look at the selection
                (r, "box") => assert_eq!(r, Ok(()), "{id}"),
                // these move a whole group with the rest
                (r, "align" | "nest") if other == top => assert_eq!(r, Ok(()), "{id}"),
                // this works on the shapes of groups with the loose ones; Fillet does too, and needs a corner here (`grouped_tools`)
                (r, "offset") => {
                    assert_eq!(r, Ok(()), "{id}");
                    let mut doc = document(&d);
                    doc.set_selection(sel.clone());
                    let plan = t.plan(&ToolContext::of(&doc), &values(*t)).unwrap();
                    let (after, _) = plan.preview(doc.data());
                    assert_ne!(after.loops, d.loops, "{id}");
                    assert_ne!(after.parts, d.parts, "{id}");
                }
                // these as well, but there is nothing to do for them on circles
                (r, "combine" | "clean" | "fit_joints") => assert_eq!(r, Ok(()), "{id}"),
                (r, _) => {
                    let Err(Unavailable::Refused(why) | Unavailable::Needs(why)) = r else {
                        panic!("{id}: {r:?}");
                    };
                    assert!(!why.is_empty());
                    assert!(
                        t.plan(&ctx, &values(*t)).is_err(),
                        "{id} plans all the same"
                    );
                }
            }
        }
    }
}

/// A group selected together with one of its shapes is the whole group: nothing would be left behind.
#[test]
fn a_shape_selected_with_its_group_goes_with_it() {
    for deep in [false, true] {
        let (mut d, lone, inner, top) = drawing(deep);
        let both = Selection::from([lone[0], inner, top]);
        assert_eq!(why::group_shape(&d, &both), None);
        assert_eq!(why::movable(&d, &both), None);
        assert_eq!(why::editable(&d, &both), None);
        let (mut a, mut b) = (document(&d), document(&d));
        commands::translate_selection(&mut a, &both, 5.0, 3.0).unwrap();
        commands::translate_selection(&mut b, &Selection::from([lone[0], top]), 5.0, 3.0).unwrap();
        assert_ne!(a.data(), &d);
        assert_eq!(a.data(), b.data());
        // another group beside it does not carry that shape
        let mut other = d.instances[0].clone();
        other.id = patiocnc_core::ids::fresh(&mut d);
        other.part = patiocnc_core::ids::fresh(&mut d);
        d.parts.push(PartDef {
            id: other.part,
            name: "Other".into(),
            ..PartDef::default()
        });
        let apart = Selection::from([inner, other.id]);
        d.instances.push(other);
        assert_eq!(why::group_shape(&d, &apart), Some(why::GROUP_SHAPE));
    }
}

#[test]
fn a_selection_with_a_group_of_groups_can_be_exported() {
    use patiocnc_core::drawing_export::{can_export, encode, Format};
    for deep in [false, true] {
        let (d, _, _, top) = drawing(deep);
        let sel = Selection::from([top]);
        assert!(can_export(&d, Some(&sel)), "deep {deep}");
        assert!(encode(&d, Some(&sel), Format::Svg).is_some());
    }
}

type GroupCommand = fn(&mut Document, &Selection) -> groups::Answer;

/// The group commands that work on something in particular refuse a selection that mixes places or holds more than that.
#[test]
fn the_group_commands_refuse_what_they_would_leave_behind() {
    for deep in [false, true] {
        let (d, lone, inner, top) = drawing(deep);
        for sel in [
            Selection::from([lone[0], inner]),
            Selection::from([lone[0], inner, top]),
            Selection::from([lone[0], top]),
        ] {
            let runs: [(&str, GroupCommand); 4] = [
                ("duplicate_linked", |d, s| {
                    groups::duplicate_linked(d, s, [90.0, 0.0])
                }),
                ("unlink", groups::unlink),
                ("ungroup", groups::ungroup),
                ("remove_from_group", groups::remove_from_group),
            ];
            for (name, run) in runs {
                if name == "ungroup" && !sel.contains(&inner) {
                    continue; // the group ends and the shape beside it stays selected: all of it is there
                }
                let mut doc = document(&d);
                let r = run(&mut doc, &sel);
                assert!(
                    matches!(r, Err(groups::Refused::Why(_))),
                    "{name} {sel:?}: {r:?}"
                );
                assert_eq!(doc.data(), &d, "{name}");
            }
        }
        // into the group: the loose shape goes, a shape already in a group does not come along unsaid
        let mut doc = document(&d);
        let r = groups::add_to_group(&mut doc, &Selection::from([lone[0], inner]), top);
        assert!(matches!(r, Err(groups::Refused::Why(_))), "{r:?}");
        assert_eq!(doc.data(), &d);
    }
}

/// Join paths joins loose paths with a group or a shape of one in the selection too, and leaves the group as it is. A group with a linked copy is refused.
#[test]
fn join_paths_joins_beside_a_group_and_moves_none() {
    let line = |x: f64| shapes::new_poly(&[[x, 0.0], [x + 10.0, 5.0]], false, None).unwrap();
    let mut d = shapes::blank_project().data;
    d.loops = vec![line(0.0), line(50.0), line(100.0), line(50.0), line(200.0)];
    // the second and fourth meet
    d.loops[3].pts = Points::new(vec![60_000, 5_000, 70_000, 0]);
    patiocnc_core::ids::normalize(&mut d);
    let id: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let mut doc = document(&d);
    let grouped = groups::group(&mut doc, &[id[0], id[2]].into()).unwrap();
    let top = *grouped.value.selection.iter().next().unwrap();
    let at = |doc: &Document| -> Vec<i64> {
        let e = patiocnc_core::expand::cutting(doc.data());
        e.loops.iter().map(|l| l.pts[0] / 1000).collect()
    };
    assert_eq!(at(&doc), [50, 60, 200, 0, 100]);
    let before = doc.data().clone();
    for sel in [vec![], vec![top], vec![id[2]]] {
        doc.set_selection(sel.into_iter().chain([id[1], id[3]]).collect());
        commands::join::join_paths(&mut doc).unwrap();
        assert_eq!(at(&doc), [50, 200, 0, 100]);
        assert_eq!(doc.data().parts, before.parts);
        doc.undo(patiocnc_core::history::Scope::All).unwrap();
        assert_eq!(*doc.data(), before);
    }
    groups::duplicate_linked(&mut doc, &[top].into(), [0.0, 90.0]).unwrap();
    let before = doc.data().clone();
    for other in [top, id[2]] {
        doc.set_selection([id[1], id[3], other].into());
        let r = commands::join::join_paths(&mut doc);
        assert!(matches!(r, Err(commands::join::JoinError::Refused(_))));
        assert_eq!(*doc.data(), before);
    }
}

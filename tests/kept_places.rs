//! Manual tabs, chosen starts and the corners of linked fillets stay where they are: series of random edits on a mixed drawing, through
//! every edit command and tool, with undo, save and open in between (contract 7 of `docs/plans/all-curves.md`). After each edit every
//! place is found in space ([`seen`]) and compared with where the rules put it, worked out from the outlines alone ([`judge`]).
//!
//! A new command in `src/commands`, tool or kind of panel intent fails `every_edit_is_listed` until it is in the lists here.
//! `KEPT_PLACES_SEEDS` sets how many series are run and `KEPT_PLACES_FROM` the first; `KEPT_PLACES_SHOW` prints the first faults.
use judge::{Did, What, Wrong};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::document::Document;
use patiocnc_core::model::ProjectData;
use patiocnc_core::selection::Selection;
use patiocnc_core::tools::REGISTRY;
use std::collections::{BTreeMap, BTreeSet};

mod alike;
mod boards;
mod drawing;
mod follow;
mod judge;
mod outlines;
mod overlaps;
mod seen;
mod whole;

/// A project that is edited.
pub struct Stage {
    pub doc: Document,
    pub r: drawing::Rng,
    /// The edit said something.
    pub said: bool,
    before: ProjectData,
    /// What the edits that take some things take, when it is not for them to choose.
    sets: Option<Selection>,
}

impl Stage {
    /// What comes next is judged from here: a shape was added for the edit to work with.
    fn settled(&mut self) {
        self.before = self.doc.data().clone();
        self.doc.take_follow_note();
    }
    fn before(&self) -> &ProjectData {
        &self.before
    }
    /// The shapes that were there and are not any more.
    fn gone(&self) -> Selection {
        let all = |d: &ProjectData| -> Selection {
            let parts = d.parts.iter().flat_map(|p| &p.loops);
            d.loops.iter().chain(parts).map(|l| l.id).collect()
        };
        &all(&self.before) - &all(self.doc.data())
    }
}

/// An edit at random: `None` when this drawing has nothing for it.
type Edit = fn(&mut Stage) -> Option<Did>;

enum Does {
    /// These edits run it.
    Runs(&'static [Edit]),
    /// It touches no outline and nothing on one, or is only read or built with, for the reason given.
    #[expect(dead_code, reason = "for who reads the list")]
    Other(&'static str),
}
use Does::{Other, Runs};

/// Every function of `src/commands` that others can call.
const COMMANDS: &[(&str, Does)] = &[
    ("arrays::copy_grid", Runs(&[whole::copy_grid])),
    ("arrays::copy_steps", Runs(&[whole::copy_steps])),
    ("arrays::create_for", Runs(&[whole::array])),
    ("arrays::flatten", Runs(&[whole::array])),
    ("arrays::remove", Runs(&[whole::array])),
    ("arrays::update", Runs(&[whole::array])),
    ("curves::add_contour", Other("adds a shape: add_shapes")),
    ("curves::add_drawn", Other("adds a shape: add_shapes")),
    ("curves::arc_to_cubic_tolerance", Other("reads")),
    ("curves::contour_of", Other("reads")),
    ("curves::reverse_curves", Runs(&[outlines::reverse])),
    (
        "curves::set_contour",
        Runs(&[outlines::drag_node, outlines::split_seg]),
    ),
    ("curves::set_seg_kinds", Runs(&[outlines::seg_kinds])),
    ("curves::shape_to_edit", Other("reads")),
    (
        "curves::convert::convert_to_curves",
        Runs(&[outlines::to_curves]),
    ),
    (
        "curves::convert::convert_to_paths",
        Runs(&[outlines::to_paths]),
    ),
    (
        "curves::convert::convert_to_polylines",
        Runs(&[outlines::to_polylines]),
    ),
    (
        "curves::convert::set_primitive_value",
        Runs(&[outlines::primitive_value, outlines::primitive_corners]),
    ),
    (
        "curves::nodes::break_at_node",
        Runs(&[outlines::break_at_node]),
    ),
    (
        "curves::nodes::delete_nodes",
        Runs(&[outlines::delete_nodes]),
    ),
    (
        "curves::nodes::delete_segment",
        Runs(&[outlines::delete_segment]),
    ),
    ("curves::nodes::join_nodes", Runs(&[outlines::join_nodes])),
    (
        "curves::nodes::set_node_types",
        Runs(&[outlines::node_types]),
    ),
    ("drawing::detach", Runs(&[whole::detach])),
    (
        "drawing::edit_points",
        Runs(&[
            outlines::move_points,
            outlines::insert_point,
            outlines::delete_points,
        ]),
    ),
    ("drawing::replace_shape", Runs(&[outlines::simplify])),
    ("fit_joints::afresh_fit_set", Other(FITTED)),
    ("fit_joints::carried_overrides", Other("reads")),
    ("fit_joints::carried_overrides_at", Other("reads")),
    ("fit_joints::edit_fit_set", Other(FITTED)),
    ("fit_joints::fit_afresh", Other(FITTED)),
    ("fit_joints::fit_selection", Other(FITTED)),
    ("fit_joints::refit_set", Other(FITTED)),
    ("fit_joints::selected_fit_set", Other("reads")),
    ("fit_joints::selected_fit_values", Other("reads")),
    ("fit_joints::selected_fit_values_at", Other("reads")),
    (
        "generate::add_box",
        Other("adds shapes: the drawing has a box"),
    ),
    (
        "generate::add_surfacing",
        Other("adds a rectangle and an operation of its own"),
    ),
    ("generate::drag_feature_start", Runs(&[whole::start])),
    ("generate::drag_start", Runs(&[whole::start])),
    (
        "generate::finger_joints",
        Other("only tests call it: the tool is in the list of tools"),
    ),
    (
        "generate::place_text",
        Runs(&[outlines::text_edited, outlines::text_added]),
    ),
    ("generate::reset_feature_start", Runs(&[whole::start])),
    (
        "generate::text_to_outlines",
        Runs(&[outlines::text_to_outlines]),
    ),
    ("groups::copies::array", Runs(&[whole::array])),
    (
        "groups::copies::duplicate_independent",
        Runs(&[whole::copy_groups]),
    ),
    (
        "groups::copies::duplicate_linked",
        Runs(&[whole::copy_groups]),
    ),
    ("groups::copies::unlink", Runs(&[whole::unlink])),
    ("groups::resize::fit_to_stock", Runs(&[whole::fit_to_stock])),
    ("groups::resize::resize_drag", Runs(&[whole::resize_groups])),
    (
        "groups::resize::resize_unlinked",
        Runs(&[whole::resize_groups]),
    ),
    (
        "groups::structure::add_to_group",
        Runs(&[whole::add_to_group]),
    ),
    ("groups::structure::group", Runs(&[whole::group])),
    ("groups::structure::import", Runs(&[whole::import])),
    (
        "groups::structure::remove_from_group",
        Runs(&[whole::remove_from_group]),
    ),
    ("groups::structure::ungroup", Runs(&[whole::ungroup])),
    ("join::join_paths", Runs(&[outlines::join_paths])),
    ("linked::add_inlay", Runs(&[whole::inlay])),
    (
        "linked::put",
        Runs(&[outlines::feature_added, outlines::feature_edited]),
    ),
    ("add_operation", Runs(&[whole::more_operations])),
    (
        "add_operation_changes",
        Other("builds changes for add_operation"),
    ),
    ("add_shapes", Runs(&[outlines::shapes_added])),
    (
        "delete_changes",
        Other("builds changes for delete_selection"),
    ),
    ("delete_selection", Runs(&[whole::delete])),
    ("drag_selection", Runs(&[whole::translate])),
    ("edit_backdrop", Other("the backdrop")),
    ("edit_clamps", Other("the clamps")),
    ("edit_operation", Runs(&[whole::more_operations])),
    ("edit_relief", Other("the 3D model")),
    (
        "edit_shapes",
        Other("the app changes names and marks with it"),
    ),
    ("job_wcs_changes", Other("the work offset")),
    ("set_backdrop", Other("the backdrop")),
    ("set_job_wcs", Other("the work offset")),
    ("set_relief", Other("the 3D model")),
    (
        "translate_changes",
        Other("builds changes for translate_selection"),
    ),
    ("translate_each", Runs(&[whole::translate])),
    (
        "translate_each_changes",
        Other("builds changes for translate_each"),
    ),
    ("translate_selection", Runs(&[whole::translate])),
    (
        "update_operations",
        Other("builds changes for the commands here"),
    ),
    (
        "update_shapes",
        Other("builds changes for the commands here"),
    ),
    ("modify::add_shape", Other("adds a shape: add_shapes")),
    ("modify::duplicate", Runs(&[whole::duplicate])),
    ("modify::mirror", Runs(&[whole::mirror])),
    ("modify::mirror_copy", Runs(&[whole::mirror_copy])),
    ("modify::nest", Runs(&[whole::nested])),
    ("modify::offset", Runs(&[outlines::modify_offset])),
    ("modify::resize_drag", Runs(&[whole::resize])),
    ("modify::rotate", Runs(&[whole::rotate])),
    ("modify::rotate_drag", Runs(&[whole::rotate])),
    ("modify::rotate_frame", Runs(&[whole::rotate])),
    ("modify::selection_bar_frame", Runs(&[whole::resize])),
    (
        "panel::apply",
        Runs(&[whole::operations, whole::layers, whole::detach]),
    ),
    ("parts::break_into_shapes", Runs(&[whole::ungroup])),
    ("parts::commit_session", Runs(&[whole::session])),
    ("parts::commit_session_with", Runs(&[whole::session])),
    ("parts::make_part", Runs(&[whole::group])),
    ("parts::make_unique", Runs(&[whole::unlink])),
    ("parts::set_skip", Runs(&[whole::skip])),
    ("project::add_inlay", Runs(&[whole::inlay])),
    ("project::apply_preset", Runs(&[whole::more_operations])),
    ("project::delete_layer", Runs(&[whole::layers])),
    (
        "project::duplicate_operation",
        Runs(&[whole::more_operations]),
    ),
    ("project::duplicate_operation_why", Other("reads")),
    ("project::link_preset", Other("the name of a preset")),
    ("project::move_to_layer", Runs(&[whole::layers])),
    ("project::put_plug_on_sheet", Runs(&[whole::inlay])),
    ("project::choose_tool", Other("the cutters")),
    ("project::reassign_missing_tools", Other("the cutters")),
    ("project::replace_tools", Other("the cutters")),
    ("project::set_machine", Other("the machine")),
    ("project::set_machine_keeping_post", Other("the machine")),
    ("project::set_notes", Other("the notes")),
    ("project::set_stock", Runs(&[whole::operations])),
    ("regen::build_relief", Other("the 3D model")),
    (
        "regen::commit_plan",
        Other("the generators' worker: the box is made again here"),
    ),
    ("regen::edit_box", Runs(&[outlines::box_edited])),
    ("regen::keep_relief_as_built", Other("the 3D model")),
    (
        "regen::plan_edit",
        Other("the generators' worker: the box is made again here"),
    ),
    ("regen::plan_relief_rebuild", Other("the 3D model")),
    ("regen::rebuild_relief", Other("the 3D model")),
    (
        "regen::regenerate",
        Other("the generators' worker: the box is made again here"),
    ),
    ("regen::selected_box", Other("reads")),
    ("regen::selected_box_at", Other("reads")),
    ("regen::shapes_relief", Other("reads")),
    ("sheets::add", Runs(&[boards::added])),
    ("sheets::add_here", Runs(&[boards::added])),
    ("sheets::duplicate", Runs(&[boards::duplicated])),
    ("sheets::move_to_sheet", Runs(&[boards::moved_to])),
    ("sheets::remove", Runs(&[boards::removed])),
    ("sheets::rename", Other("the name of a sheet")),
    ("sheets::set_clamps", Other("the clamps")),
    ("sheets::set_nest_lock", Other("a mark that Nest reads")),
    ("sheets::set_stock", Runs(&[boards::larger])),
    ("tabs::add", Runs(&[whole::tab])),
    ("tabs::add_part_tab", Runs(&[whole::group_tab])),
    ("tabs::drag", Runs(&[whole::tab])),
    ("tabs::drag_part_tab", Runs(&[whole::group_tab])),
    ("tabs::remove", Runs(&[whole::tab])),
    ("tabs::remove_part_tab", Runs(&[whole::group_tab])),
    (
        "tools::commit",
        Runs(&[outlines::fillet, outlines::chamfer]),
    ),
    ("tools::commit_at", Runs(&[outlines::fillet_points])),
    ("tools::is_current", Other("reads")),
    ("trim::extend", Runs(&[outlines::extended])),
    ("trim::from_group", Other("reads")),
    ("trim::in_view", Other("reads")),
    ("trim::trim", Runs(&[outlines::trimmed])),
];

/// A fitted joint needs a design with joints in it: `fit_joints::sets` looks at its tabs.
const FITTED: &str = "a design with joints: fit_joints::sets";

/// Every tool of the registry.
const TOOLS: &[(&str, Does)] = &[
    ("combine", Runs(&[outlines::combined])),
    ("align", Runs(&[whole::aligned])),
    (
        "corners",
        Runs(&[outlines::fillet, outlines::chamfer, outlines::dogbone]),
    ),
    ("offset", Runs(&[outlines::offsets])),
    ("clean", Runs(&[outlines::clean_up])),
    ("to_curve", Runs(&[outlines::tool_to_curve])),
    ("nest", Runs(&[whole::nested, boards::nested_over])),
    ("fingers", Runs(&[outlines::fingers])),
    ("fit_joints", Other(FITTED)),
    ("box", Runs(&[outlines::box_edited])),
];

/// What is no command.
const MORE: &[(&str, Edit)] = &[
    ("tabs on a linked outline", whole::made_tabs),
    ("undo and redo", whole::undone),
    ("save and open", whole::reopened),
];

/// The edits that lose a place or put it wrong today, or made outlines that do, and the step that takes them off this list.
const KNOWN: &[(&str, &str)] = &[
    // (also loose, turned to another sheet in one step: its start can be 80 mm from where two steps leave it; on a fillet of picked
    // corners of a plate 6 mm)
    ("Offset made again", "AC3c"),
    ("Tile made again", "AC3c"),
    ("Plug made again", "AC3c"),
    ("combine", "AC3d"),
    ("curves::set_primitive_value (corners)", GENERATED),
    ("fingers", GENERATED),
    ("generate::place_text", GENERATED),
    ("offset (without the originals)", "AC3c"),
    ("regen::edit_box", GENERATED),
    ("tool corners (dogbone)", "AC3b"),
    ("trim::trim", "AC3a"),
    (OTHER_SHEET, GENERATED),
];
/// A box on a sheet of another thickness, whatever brought it there; finger joints and fitted sets have to be right. That a move in the same step changes nothing
/// about its places is tested by itself (`tests/sheet_places.rs`).
const OTHER_SHEET: &str = "a box made for another sheet";
/// What makes its outlines from settings: the second part.
const GENERATED: &str = "AC2b, second part";

/// An edit on that list that ran this often without a fault does not belong there. Only the series that CI runs count: they are the
/// same every time, and in others a fault can be left out by chance.
const OFTEN: usize = 60;

fn edits() -> Vec<(&'static str, Edit)> {
    let mut out: Vec<(&'static str, Edit)> = vec![];
    let listed = COMMANDS.iter().map(|(n, d)| (*n, d));
    let tools = TOOLS.iter().map(|(n, d)| (*n, d));
    for (name, does) in listed.chain(tools) {
        let Runs(edits) = does else { continue };
        for e in *edits {
            let known = |x: &(&str, Edit)| std::ptr::fn_addr_eq(x.1, *e);
            if !out.iter().any(known) {
                out.push((name, *e));
            }
        }
    }
    out.extend(MORE.iter().copied());
    out
}

/// The names of the functions in `src/commands` that others can call, with their module.
fn commands() -> BTreeSet<String> {
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() && !p.ends_with("tests") {
                files(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("tests.rs") {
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
            out.insert(match module.as_str() {
                "mod" => name.to_string(),
                m => format!("{m}::{name}"),
            });
        }
    }
    out
}

/// A new kind of intent does not compile here until it is said whether an edit runs it.
fn runs(i: &Intent) -> bool {
    match i {
        Intent::Stock(_)
        | Intent::Sheet(..)
        | Intent::AddOperation(..)
        | Intent::AddLayerOperation(..)
        | Intent::Operation(_)
        | Intent::Operations(..)
        | Intent::ActivateOperation(_)
        | Intent::ReorderOperation(..)
        | Intent::ShiftOperation(..)
        | Intent::UseShapes(..)
        | Intent::AddLayer
        | Intent::Hidden(..)
        | Intent::Name(..) => true,
        // the tabs go, or are set, with the operation
        Intent::RemoveOperation(_) | Intent::PartTabs(..) => false,
        // nothing on an outline
        Intent::Clamps(..)
        | Intent::OwnClamps(..)
        | Intent::ReapplyPreset(..)
        | Intent::UnlinkPreset(_)
        | Intent::Layer(_)
        | Intent::ActivateLayer(_)
        | Intent::Locked(..)
        | Intent::Skip(..)
        | Intent::RenamePart(..)
        | Intent::Backdrop(_)
        | Intent::Relief(_) => false,
    }
}

#[test]
fn every_edit_is_listed() {
    let names = |v: &[(&str, Does)]| -> BTreeSet<String> {
        let all: BTreeSet<String> = v.iter().map(|c| c.0.to_string()).collect();
        assert_eq!(all.len(), v.len(), "listed twice");
        all
    };
    assert_eq!(commands(), names(COMMANDS));
    let tools = REGISTRY.iter().map(|t| t.descriptor().id.0.to_string());
    assert_eq!(tools.collect::<BTreeSet<_>>(), names(TOOLS));
    assert!(runs(&Intent::AddLayer));
}

#[derive(Default)]
struct Tally {
    /// How often each edit changed something.
    ran: BTreeMap<String, usize>,
    /// The faults, by what made them.
    faults: BTreeMap<String, BTreeMap<(What, Wrong), usize>>,
    /// And in how many of its edits there were any.
    bad: BTreeMap<String, usize>,
    /// The places looked at.
    places: usize,
}

fn series(seed: u64, steps: usize, edits: &[(&'static str, Edit)], tally: &mut Tally) {
    let show = std::env::var("KEPT_PLACES_SHOW").unwrap_or_default();
    let mut r = drawing::Rng::new(seed);
    let doc = drawing::drawing(&mut r, seed);
    let before = doc.data().clone();
    let mut s = Stage {
        doc,
        r,
        said: false,
        before,
        sets: None,
    };
    // a drawing with a box and other sets over two sheets
    let sets = seed % 8 == 4;
    for n in 0..steps {
        let (name, edit) = match sets && n % 5 == 2 {
            true => ("a set brought to another sheet", boards::set_over as Edit),
            false => edits[s.r.below(edits.len())],
        };
        s.said = false;
        s.settled();
        let did = edit(&mut s);
        s.doc.end_continuous();
        let Some(mut did) = did else { continue };
        if *s.doc.data() == s.before {
            continue;
        }
        did.said = s.said | s.doc.take_follow_note().is_some();
        let name = did.name.unwrap_or(name);
        *tally.ran.entry(name.to_string()).or_default() += 1;
        let ops = s.before.ops.iter().map(|o| o.id).collect();
        let (a, b) = (seen::seen(&s.before), seen::seen(s.doc.data()));
        let of = |s: &seen::Seen| s.tabs.len() + s.corners.len() + usize::from(s.start.is_some());
        tally.places += a.iter().map(of).sum::<usize>();
        // the plates of a box made for another sheet apart: the rest has to be right
        let again = boards::boxes_made_otherwise(&s.before, s.doc.data());
        let split = |v: Vec<seen::Seen>| v.into_iter().partition(|x| again.contains(&x.shape));
        let (a_set, a): (Vec<_>, Vec<_>) = split(a);
        let (b_set, b): (Vec<_>, Vec<_>) = split(b);
        let mut faults = judge::judge(&a, &b, &did, &ops);
        faults.sort_by_key(|f| f.wrong == Wrong::Silent);
        let of_sets = judge::judge(&a_set, &b_set, &did, &ops);
        // a place that was set shows as one that was lost, moved or came
        for _ in 0..did.set {
            let own = |f: &judge::Fault| f.made.is_none();
            if let Some(k) = faults.iter().position(own) {
                faults.remove(k);
            }
        }
        let on_nothing = seen::on_nothing(s.doc.data());
        assert!(on_nothing.is_empty(), "{seed}.{n} {name}: {on_nothing:?}");
        let mut whose = BTreeSet::new();
        let all = faults.iter().map(|f| (f, false));
        for (f, set) in all.chain(of_sets.iter().map(|f| (f, true))) {
            // an offset in the place of what it is made from takes a set linked to that with it
            let taken = f.wrong == Wrong::Lost && name == "offset (without the originals)";
            let made = f.made.filter(|_| !taken);
            let by = match made {
                _ if set => OTHER_SHEET.to_string(),
                Some(m) => format!("{m:?} made again"),
                None => name.to_string(),
            };
            if !show.is_empty() && (show == "all" || by.contains(&show)) {
                let (what, wrong) = (f.what, f.wrong);
                println!("{seed}.{n} {by} ({name}): {what:?} {wrong:?}: {}", f.text);
            }
            let all = tally.faults.entry(by.clone()).or_default();
            *all.entry((f.what, f.wrong)).or_default() += 1;
            whose.insert(by);
        }
        for by in whose {
            *tally.bad.entry(by).or_default() += 1;
        }
    }
}

fn from_env(name: &str) -> Option<u64> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

#[test]
fn every_edit_keeps_tabs_starts_and_corners() {
    let (from, seeds) = (from_env("KEPT_PLACES_FROM"), from_env("KEPT_PLACES_SEEDS"));
    let other = from.or(seeds);
    let (from, seeds) = (from.unwrap_or(0), seeds.unwrap_or(40));
    let edits = edits();
    let mut tally = Tally::default();
    for seed in from..from + seeds {
        series(seed, 25, &edits, &mut tally);
    }
    println!("{} places looked at in {seeds} series", tally.places);
    for (by, faults) in &tally.faults {
        let (bad, ran) = (tally.bad[by], tally.ran.get(by));
        println!("{by}: {bad} of {ran:?}: {faults:?}");
    }
    let good = tally.ran.iter().filter(|r| !tally.faults.contains_key(r.0));
    println!("without a fault: {good:?}", good = good.collect::<Vec<_>>());
    let known: BTreeSet<&str> = KNOWN.iter().map(|k| k.0).collect();
    let found: BTreeSet<&str> = tally.faults.keys().map(String::as_str).collect();
    let new: Vec<_> = found.difference(&known).collect();
    assert!(
        new.is_empty(),
        "these lose a place or put it wrong: {new:?}"
    );
    if other.is_some() {
        return;
    }
    // the same edits on every run of the series CI has: whether one on that list shows a fault does not depend on chance
    let ran = |by: &str| tally.ran.get(by).copied().unwrap_or_default();
    let good = |by: &&str| !found.contains(by) && ran(by) >= OFTEN;
    let done: Vec<_> = known.iter().copied().filter(good).collect();
    assert!(
        done.is_empty(),
        "these keep every place now, take them off the list: {done:?}"
    );
}

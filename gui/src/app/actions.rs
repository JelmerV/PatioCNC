//! Every user action, once: the menus, the command palette (`Ctrl+K`), the right-click menu, the shortcut window, the header's
//! Undo/Redo, step tabs, Generate, Checks and Export, and the global keys all read [`ACTIONS`]. An action belongs to a step
//! (`workflow::StepOf`): run from another step, it switches there first (`workflow::step_for`). It changes the project only through
//! `App::edit`, so its undo is the same whichever way it was started.
use super::{Action as Request, App, Mode, Scope, Step, ToolWin};
use crate::frame::Side;
use eframe::egui::{self, Key, Modifiers, Ui};
use patiocnc_core::curve::{NodeType as Node, SegType};
use patiocnc_core::drawing_export::Format;
use patiocnc_core::i18n::{n_, tr, tr_f};
use patiocnc_core::tools::{Chord, ToolDescriptor};
use patiocnc_core::usage::Surface;
use patiocnc_core::workflow::{self, StepOf};

mod reasons;
use reasons::*;

/// One action. The order of the variants is the order of [`ACTIONS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionId {
    // File
    New,
    Open,
    ImportVectors,
    ImportBitmap,
    ImportModel,
    Save,
    SaveAs,
    Compare,
    ExportDrawingSvg,
    ExportDrawingDxf,
    ExportSelectionSvg,
    ExportSelectionDxf,
    Export,
    SetupSheet,
    ToolLibrary,
    Machines,
    Recover,
    ImportMachine,
    ExportMachine,
    ImportSetup,
    ExportSetup,
    Preferences,
    Quit,
    // Edit
    Undo,
    Redo,
    History,
    SelectAll,
    Duplicate,
    DuplicateLinked,
    PasteArtwork,
    Delete,
    Rename,
    Group,
    Ungroup,
    Unlink,
    EditGroup,
    SkipCut,
    // Draw
    ToolSelect,
    ToolNode,
    ToolLine,
    ToolPath,
    ToolRect,
    ToolEllipse,
    ToolPolygon,
    ToolPoint,
    ToolText,
    ToolTrim,
    ToolMeasure,
    // Modify
    MirrorX,
    MirrorY,
    MirrorCopyX,
    MirrorCopyY,
    RotateCcw,
    RotateCw,
    RotateAny,
    Align,
    Array,
    FitToStock,
    Nest,
    Offset,
    TileFill,
    LinkedOffset,
    LinkedFillet,
    LinkedInlay,
    EditFeature,
    Corners,
    Combine,
    Join,
    Fingers,
    FitJoints,
    Clean,
    CurveLines,
    CurveArcs,
    CurveCubics,
    CurveCorner,
    CurveSmooth,
    CurveSymmetric,
    CurveReverse,
    CurveOpenClose,
    CurveFromPolyline,
    CurveToPath,
    CurveToPolyline,
    // Generate
    GenBox,
    GenRelief,
    Surface,
    SampleNamePlate,
    SampleBox,
    SampleRelief,
    SampleShapedRelief,
    SampleDiamondSign,
    SampleOval,
    SampleFlutedColumn,
    // Operations
    AddPocket,
    AddProfile,
    Generate,
    // View
    Fit,
    ShowToolpaths,
    ShowRapids,
    ShowBadges,
    ShowGuides,
    ShowCutCues,
    ShowMachineArea,
    ShowClamps,
    ShowGrid,
    ShowRulers,
    ShowAxes,
    ShowOpenEnds,
    ShowJoints,
    ShowFlutePaths,
    ShowLeft,
    ShowRight,
    ResetPanelWidths,
    Checks,
    Arrange,
    Stock,
    // Steps
    StepDesign,
    StepOperations,
    StepExport,
    // Help
    Palette,
    Tour,
    SetupAssistant,
    Shortcuts,
    Updates,
    UsageData,
    About,
}

/// The menu an action is listed under; the shortcut window groups its keys the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    Edit,
    Draw,
    Modify,
    Generate,
    Operations,
    View,
    Steps,
    Help,
}

impl Group {
    /// The heading of the group's keys in the shortcut window.
    pub fn title(self) -> &'static str {
        match self {
            Group::File => n_("Project"),
            Group::Edit => n_("Editing"),
            Group::Draw => n_("Tools"),
            Group::Modify => n_("Modify"),
            Group::Generate => n_("Generate"),
            Group::Operations => n_("Operations"),
            Group::View => n_("View"),
            Group::Steps => n_("Steps"),
            Group::Help => n_("Help"),
        }
    }
}

/// A key combination (`Ctrl` is `Cmd` on a Mac, as everywhere in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Modifiers,
    pub key: Key,
}

const fn plain(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers::NONE,
        key,
    }
}
const fn cmd(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers::COMMAND,
        key,
    }
}
const fn cmd_shift(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers {
            alt: false,
            ctrl: false,
            shift: true,
            mac_cmd: false,
            command: true,
        },
        key,
    }
}

impl Shortcut {
    /// As the menus and the shortcut window write it: "Ctrl+Shift+Z", "Del", "F1".
    pub fn text(self) -> String {
        let mut s = String::new();
        if self.mods.command {
            s.push_str(if cfg!(target_os = "macos") {
                "Cmd+"
            } else {
                "Ctrl+"
            });
        }
        if self.mods.shift {
            s.push_str("Shift+");
        }
        s.push_str(match self.key {
            Key::Delete => "Del",
            Key::Comma => ",",
            Key::Backspace => "Backspace",
            Key::Num1 => "1",
            Key::Num2 => "2",
            Key::Num3 => "3",
            k => k.name(),
        });
        s
    }
    /// A plain letter or Delete: off while tabs are placed or points edited (those modes have keys of their own).
    fn is_plain(self) -> bool {
        !self.mods.command && !self.mods.alt && !matches!(self.key, Key::F1 | Key::F2)
    }
}

/// One user action.
pub struct Action {
    pub id: ActionId,
    /// The label (an `n_` key, translated where shown).
    pub label: &'static str,
    /// A shorter label for a submenu that already names the action ("Left to right" under "Mirror").
    pub short: Option<&'static str>,
    /// What it does, shown on hover in the menus (an `n_` key).
    pub tip: Option<&'static str>,
    /// The tip with a value of the project in it (already translated), where the action's buttons and menu entries show
    /// it; `tip` stays the plain text for the places without the app.
    pub tip_with: Option<fn(&App) -> String>,
    /// The keys, the first one shown in the menus; all of them work.
    pub keys: &'static [Shortcut],
    pub step: StepOf,
    pub group: Group,
    /// `Some(search words)` when the command palette lists it.
    pub palette: Option<&'static str>,
    /// Why it cannot run now (already translated), or `None` when it can.
    pub why: fn(&App) -> Option<String>,
    pub run: fn(&mut App, &egui::Context),
    /// For a toggle: whether it is on (the menus show a check box).
    pub checked: Option<fn(&App) -> bool>,
    /// The registered shape tool this action opens: its key, if it has one, comes from the descriptor.
    pub tool: Option<&'static ToolDescriptor>,
}

impl Action {
    /// Every key of the action: its own and its tool's. The first one is shown in the menus.
    pub fn shortcuts(&self) -> impl Iterator<Item = Shortcut> + '_ {
        self.keys
            .iter()
            .copied()
            .chain(if cfg!(target_os = "macos") {
                match self.id {
                    ActionId::Preferences => Some(cmd(Key::Comma)),
                    ActionId::Quit => Some(cmd(Key::W)),
                    _ => None,
                }
            } else {
                None
            })
            .chain(self.tool.and_then(|d| d.shortcut).and_then(chord))
    }
}

/// A tool descriptor's key combination as a [`Shortcut`] (`None` for a key egui does not name).
pub(crate) fn chord(c: Chord) -> Option<Shortcut> {
    Key::from_name(&c.key.to_string()).map(|key| Shortcut {
        mods: Modifiers {
            alt: false,
            ctrl: false,
            shift: c.shift,
            mac_cmd: false,
            command: c.command,
        },
        key,
    })
}

impl App {
    /// Adds an operation of `kind` for the selection and shows it (the palette's Add pocket / Add profile).
    fn add_operation_for_selection(&mut self, kind: patiocnc_core::opkind::OpKind) {
        if let Some(why) = patiocnc_core::shapes::tool_missing(self.doc.data(), kind) {
            self.ui.note = Some(why.to_string());
            return;
        }
        let sel = self.doc.selection().clone();
        if kind == patiocnc_core::opkind::OpKind::Inlay {
            let r = patiocnc_core::commands::project::add_inlay(&mut self.doc, &sel);
            self.command(r);
        } else {
            let r = patiocnc_core::commands::add_operation(&mut self.doc, &sel, kind);
            self.command(r);
        }
        self.ui.show_operations();
    }
}

macro_rules! act {
    ($id:ident, $label:expr, $group:ident, $step:ident, keys: [$($k:expr),*], palette: $pal:expr, why: $why:expr, run: $run:expr $(, short: $short:expr)? $(, tip: $tip:expr)? $(, tip_with: $tipw:expr)? $(, checked: $checked:expr)?) => {
        Action {
            id: ActionId::$id, label: $label, short: act!(@opt $($short)?), tip: act!(@opt $($tip)?), tip_with: act!(@optf $($tipw)?), keys: &[$($k),*],
            step: StepOf::$step, group: Group::$group, palette: $pal, why: $why, run: $run, checked: act!(@optf $($checked)?),
            tool: None,
        }
    };
    (@opt) => { None };
    (@opt $v:expr) => { Some($v) };
    (@optf) => { None };
    (@optf $v:expr) => { Some($v) };
}

/// The action of a registered shape tool: label, palette words, step and key come from its descriptor (`patiocnc_core::tools`),
/// so no metadata is written twice; it opens the tool in the inspector.
macro_rules! tool_act {
    ($id:ident, $desc:path, $group:ident) => {
        Action {
            id: ActionId::$id,
            label: $desc.name,
            short: None,
            tip: None,
            tip_with: None,
            keys: &[],
            step: $desc.step,
            group: Group::$group,
            palette: Some($desc.palette),
            why: |a| a.shape_tool_why(&$desc),
            run: |a, _| a.open_tool_window(ToolWin::Shape($desc.id)),
            checked: None,
            tool: Some(&$desc),
        }
    };
}

macro_rules! toggle {
    ($id:ident, $label:expr, $pal:expr, |$a:ident| $field:expr) => {
        act!($id, $label, View, Any, keys: [], palette: Some($pal), why: ok, run: |$a, _| { let v = !$field; $field = v; }, checked: |$a| $field)
    };
}

/// The toggle of a canvas overlay: its id, label, palette words and check box come from the overlay's switch
/// (`canvas::overlays`), so they are not written twice.
macro_rules! overlay_act {
    ($ov:ident) => {
        Action {
            id: crate::canvas::overlays::$ov.switch().action,
            label: crate::canvas::overlays::$ov.switch().label,
            short: None,
            tip: None,
            tip_with: None,
            keys: &[],
            step: StepOf::Any,
            group: Group::View,
            palette: Some(crate::canvas::overlays::$ov.switch().words),
            why: ok,
            run: |a, _| crate::canvas::overlays::$ov.flip(a),
            checked: Some(|a| (crate::canvas::overlays::$ov.switch().on)(a)),
            tool: None,
        }
    };
}

/// Every action.
pub static ACTIONS: &[Action] = &[
    // File
    act!(New, n_("New project"), File, Any, keys: [cmd(Key::N)], palette: Some("file blank"), why: ok, run: |a, _| a.request(Request::New)),
    act!(Open, n_("Open project…"), File, Any, keys: [cmd(Key::O)], palette: Some("file load"), why: ok, run: |a, _| a.open_dialog()),
    act!(ImportVectors, n_("Import vectors…"), File, Design, keys: [cmd(Key::I)], palette: Some("svg dxf pdf file"), why: ok, run: |a, _| a.import_dialog()),
    act!(ImportBitmap, n_("Import bitmap…"), File, Design, keys: [], palette: Some("picture photo image png jpg"), why: ok, run: |a, _| a.import_bitmap_dialog()),
    act!(ImportModel, n_("Import 3D model…"), File, Design, keys: [], palette: Some("stl relief mesh"), why: ok, run: |a, _| a.import_model_dialog()),
    act!(Save, n_("Save"), File, Any, keys: [cmd(Key::S)], palette: Some("file write project"), why: ok, run: |a, _| a.save()),
    act!(SaveAs, n_("Save as…"), File, Any, keys: [cmd_shift(Key::S)], palette: Some("file write copy"), why: ok, run: |a, _| a.save_as_dialog()),
    act!(Compare, n_("Compare with saved…"), File, Any, keys: [], palette: Some("diff changes file last version"), why: |a| crate::compareui::why_not(a).map(String::from), run: |a, _| a.ui.win.compare = true),
    act!(ExportDrawingSvg, n_("Export drawing as SVG…"), File, Any, keys: [], palette: Some("save drawing vector svg"), why: drawing_export_why, run: |a, _| a.export_drawing_dialog(Format::Svg, false), short: n_("SVG…")),
    act!(ExportDrawingDxf, n_("Export drawing as DXF…"), File, Any, keys: [], palette: Some("save drawing vector dxf cad"), why: drawing_export_why, run: |a, _| a.export_drawing_dialog(Format::Dxf, false), short: n_("DXF…")),
    act!(ExportSelectionSvg, n_("Export selection as SVG…"), File, Any, keys: [], palette: Some("save selection vector svg"), why: selection_export_why, run: |a, _| a.export_drawing_dialog(Format::Svg, true), short: n_("SVG…")),
    act!(ExportSelectionDxf, n_("Export selection as DXF…"), File, Any, keys: [], palette: Some("save selection vector dxf cad"), why: selection_export_why, run: |a, _| a.export_drawing_dialog(Format::Dxf, true), short: n_("DXF…")),
    act!(Export, n_("Export G-code…"), File, Export, keys: [cmd(Key::E)], palette: Some("nc save machine"), why: export_why, run: |a, _| a.export_gcode_dialog(), tip_with: export_tip),
    act!(SetupSheet, n_("Setup sheet…"), File, Any, keys: [], palette: Some("print paper job"), why: sheet_why, run: |a, _| a.setup_sheet_dialog()),
    act!(ToolLibrary, n_("Tool library…"), File, Any, keys: [], palette: Some("cutters bits"), why: ok, run: |a, _| a.ui.win.tools = true),
    act!(Machines, n_("Machines…"), File, Any, keys: [], palette: Some("post processor router"), why: ok, run: |a, _| a.ui.win.machines = true),
    act!(Recover, n_("Recover autosave…"), File, Any, keys: [], palette: Some("crash backup"), why: |a| (a.ui.recovery.candidates.is_empty()).then(|| tr("No recovery copy: nothing was left unsaved by an earlier session").into()), run: |a, _| a.ui.recovery.open = true),
    act!(ImportMachine, n_("Import machine…"), File, Any, keys: [], palette: Some("post"), why: ok, run: |a, _| a.import_machine_dialog()),
    act!(ExportMachine, n_("Export machine…"), File, Any, keys: [], palette: Some("post share"), why: ok, run: |a, _| a.export_machine_dialog()),
    act!(ImportSetup, n_("Import app setup…"), File, Any, keys: [], palette: Some("backup restore settings machines tools"), why: ok, run: |a, _| a.import_setup_dialog()),
    act!(ExportSetup, n_("Export app setup…"), File, Any, keys: [], palette: Some("backup settings machines tools"), why: ok, run: |a, _| a.export_setup_dialog()),
    act!(Preferences, n_("Preferences…"), File, Any, keys: [], palette: Some("settings options language units theme"), why: ok, run: |a, _| a.ui.win.prefs = true),
    act!(Quit, n_("Quit"), File, Any, keys: [cmd(Key::Q)], palette: Some("exit close"), why: ok, run: |a, _| a.request(Request::Quit)),
    // Edit
    act!(Undo, n_("Undo"), Edit, Any, keys: [cmd(Key::Z)], palette: Some("edit back"), why: |a| some(patiocnc_core::why::undo(a.doc.can_undo(Scope::All))), run: |a, _| a.do_undo()),
    act!(Redo, n_("Redo"), Edit, Any, keys: [cmd_shift(Key::Z), cmd(Key::Y)], palette: Some("edit again"), why: |a| some(patiocnc_core::why::redo(a.doc.history().can_redo(Scope::All))), run: |a, _| a.do_redo()),
    act!(History, n_("History…"), Edit, Any, keys: [cmd(Key::H)], palette: Some("undo redo steps changes"), why: ok, run: |a, _| a.ui.win.history = !a.ui.win.history),
    act!(SelectAll, n_("Select all"), Edit, Any, keys: [cmd(Key::A)], palette: Some("everything"), why: ok, run: |a, _| {
        let all = patiocnc_core::selection::all_shown(a.doc.data());
        a.doc.set_selection(all);
    }),
    act!(Duplicate, n_("Duplicate"), Edit, Any, keys: [cmd(Key::D)], palette: Some("copy clone"), why: |a| some(patiocnc_core::why::groups::duplicate_independent(a.doc.data(), a.doc.selection())), run: |a, _| a.duplicate_selection()),
    act!(DuplicateLinked, n_("Duplicate as linked copy"), Edit, Any, keys: [cmd_shift(Key::D)], palette: Some("part block symbol instance reuse"), why: |a| some(patiocnc_core::why::groups::duplicate_linked(a.doc.data(), a.doc.selection())), run: |a, _| a.duplicate_linked(), tip: n_("The same group once more: a change inside one copy changes them all")),
    act!(PasteArtwork, n_("Paste SVG or picture"), Edit, Design, keys: [cmd(Key::V)], palette: Some("clipboard svg image bitmap"), why: |a| a.tools.pic.is_open().then(|| tr("Choose how to import the current picture first.").into()), run: |a, _| a.paste_artwork()),
    act!(Delete, n_("Delete"), Edit, Any, keys: [plain(Key::Delete), plain(Key::Backspace)], palette: Some("remove erase"), why: delete_why, run: |a, _| a.request_delete()),
    act!(Rename, n_("Rename…"), Edit, Any, keys: [plain(Key::F2)], palette: Some("name object"), why: |a| (patiocnc_core::selection::unit_count(a.doc.data(), a.doc.selection()) != 1).then(|| tr("Select one object").into()), run: |a, ctx| {
        if let Some(&id) = a.doc.selection().iter().next() { a.ui.reveal_panel(Side::Left); crate::panels::show_objects(ctx, a.ui.step); crate::objlist::start_rename(ctx, id); }
    }),
    act!(Group, n_("Group"), Edit, Any, keys: [cmd(Key::G)], palette: Some("join together"), why: |a| some(patiocnc_core::why::groups::group(a.doc.data(), a.doc.selection())), run: |a, _| a.group_selection()),
    act!(Ungroup, n_("Ungroup"), Edit, Any, keys: [cmd_shift(Key::G)], palette: Some("split apart"), why: |a| some(patiocnc_core::why::groups::ungroup(a.doc.data(), a.doc.selection())), run: |a, _| a.ungroup_selection()),
    act!(Unlink, n_("Unlink"), Edit, Any, keys: [cmd_shift(Key::U)], palette: Some("part detach own make unique"), why: |a| some(patiocnc_core::why::groups::unlink(a.doc.data(), a.doc.selection())), run: |a, _| a.unlink_selection(), tip: n_("The selected copy becomes a group of its own: the other copies stay as they are")),
    act!(EditGroup, n_("Edit group"), Edit, Design, keys: [], palette: Some("part open inside change"), why: App::edit_group_why, run: |a, _| a.edit_group(), tip: n_("Opens the group to change what is in it (double-click a group does the same). Linked copies change with it")),
    act!(SkipCut, n_("Don't cut this group"), Edit, Any, keys: [], palette: Some("part skip omit exclude"), why: inst_why, run: |a, _| a.toggle_skip_selection(), tip: n_("The group stays in the drawing but no operation cuts it"), checked: |a| a.selection_skipped()),
    // Draw
    act!(ToolSelect, n_("Select / move"), Draw, Design, keys: [plain(Key::V)], palette: Some("tool selection pointer"), why: ok, run: |a, _| a.choose_tool(Mode::Select)),
    act!(ToolNode, n_("Edit points"), Draw, Design, keys: [plain(Key::N)], palette: Some("tool node vertex"), why: ok, run: |a, _| a.choose_tool(Mode::Node)),
    act!(ToolLine, n_("Line / polyline"), Draw, Design, keys: [plain(Key::L)], palette: Some("tool draw"), why: ok, run: |a, _| a.choose_tool(Mode::Line)),
    act!(ToolPath, n_("Path / curve"), Draw, Design, keys: [plain(Key::B)], palette: Some("tool draw bezier spline pen node handle smooth"), why: ok, run: |a, _| a.choose_tool(Mode::Path)),
    act!(ToolRect, n_("Rectangle"), Draw, Design, keys: [plain(Key::R)], palette: Some("tool draw square shape"), why: ok, run: |a, _| a.choose_tool(Mode::Rect)),
    act!(ToolEllipse, n_("Ellipse / circle"), Draw, Design, keys: [plain(Key::E)], palette: Some("tool draw round shape"), why: ok, run: |a, _| a.choose_tool(Mode::Ellipse)),
    act!(ToolPolygon, n_("Polygon / star"), Draw, Design, keys: [plain(Key::P)], palette: Some("tool draw hexagon"), why: ok, run: |a, _| a.choose_tool(Mode::Polygon)),
    act!(ToolPoint, n_("Drill point, bolt circle, grid"), Draw, Design, keys: [plain(Key::D)], palette: Some("tool hole"), why: ok, run: |a, _| a.choose_tool(Mode::Point)),
    act!(ToolText, n_("Text"), Draw, Design, keys: [plain(Key::T)], palette: Some("tool letters font"), why: ok, run: |a, ctx| {
        a.choose_tool(Mode::Text);
        // the key that opened the window must not be typed into it
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        a.tools.text.focus = true;
    }),
    act!(ToolTrim, n_("Trim / extend"), Draw, Design, keys: [plain(Key::X)], palette: Some("tool cut lines"), why: ok, run: |a, _| a.choose_tool(Mode::Trim)),
    act!(ToolMeasure, n_("Measure"), Draw, Any, keys: [plain(Key::M)], palette: Some("distance angle"), why: ok, run: |a, _| { if a.ui.step == Step::Export { a.ui.step = Step::Design; } a.choose_tool(Mode::Measure) }),
    // Modify
    act!(MirrorX, n_("Mirror horizontally"), Modify, Any, keys: [], palette: Some("flip horizontal x"), why: free_why, run: |a, _| a.mirror_selection(true), short: n_("Left to right")),
    act!(MirrorY, n_("Mirror vertically"), Modify, Any, keys: [], palette: Some("flip vertical y"), why: free_why, run: |a, _| a.mirror_selection(false), short: n_("Top to bottom")),
    act!(MirrorCopyX, n_("Mirror-copy horizontally"), Modify, Any, keys: [], palette: Some("flip copy duplicate horizontal x symmetric"), why: mirror_copy_why, run: |a, _| a.mirror_copy_selection(true), short: n_("Copy left to right"), tip: n_("A mirrored copy beside the selection, at the Array tool's spacing")),
    act!(MirrorCopyY, n_("Mirror-copy vertically"), Modify, Any, keys: [], palette: Some("flip copy duplicate vertical y symmetric"), why: mirror_copy_why, run: |a, _| a.mirror_copy_selection(false), short: n_("Copy top to bottom"), tip: n_("A mirrored copy above the selection, at the Array tool's spacing")),
    act!(RotateCcw, n_("Rotate 90° counter-clockwise"), Modify, Any, keys: [], palette: Some("turn left"), why: free_why, run: |a, _| a.rotate_selection_by(90.0), short: n_("90° counter-clockwise")),
    act!(RotateCw, n_("Rotate 90° clockwise"), Modify, Any, keys: [], palette: Some("turn right"), why: free_why, run: |a, _| a.rotate_selection_by(-90.0), short: n_("90° clockwise")),
    act!(RotateAny, n_("Rotate by any angle…"), Modify, Any, keys: [], palette: Some("turn angle"), why: free_why, run: |a, _| a.start_rotate(), short: n_("Any angle…")),
    tool_act!(Align, patiocnc_core::tools::align::DESCRIPTOR, Modify),
    act!(Array, n_("Array and copy…"), Modify, Any, keys: [], palette: Some("grid copies repeat"), why: copy_why, run: |a, _| a.open_tool_window(ToolWin::Array)),
    act!(FitToStock, n_("Fit to stock"), Modify, Design, keys: [], palette: Some("center centre scale shrink size"), why: |a| some(patiocnc_core::why::groups::fit_to_stock(a.doc.data(), a.doc.selection())), run: |a, _| a.fit_selection_to_stock(), tip: n_("Puts the selection in the middle of the stock, and makes it smaller when it is larger than the stock")),
    tool_act!(Nest, patiocnc_core::tools::nest::DESCRIPTOR, Modify),
    tool_act!(Offset, patiocnc_core::tools::offset::DESCRIPTOR, Modify),
    act!(TileFill, n_("Tile Fill…"), Modify, Design, keys: [], palette: Some("repeat pattern tile boundary"), why: ok, run: |a, _| a.open_tool_window(ToolWin::TileFill)),
    act!(LinkedOffset, n_("Linked Offset…"), Modify, Design, keys: [], palette: Some("parametric inset border"), why: |a| a.linked_outline_source().err().map(|w| tr(w).into()), run: |a, _| a.open_linked_outline(false)),
    act!(LinkedFillet, n_("Linked Fillet…"), Modify, Design, keys: [], palette: Some("parametric round corner"), why: |a| a.linked_outline_source().err().map(|w| tr(w).into()), run: |a, _| a.open_linked_outline(true)),
    act!(LinkedInlay, n_("Linked Inlay"), Modify, Design, keys: [], palette: Some("mirror pocket plug separate blank"), why: |a| a.doc.selection().is_empty().then(|| tr("Select closed outlines for the linked pocket.").into()), run: |a, _| a.add_linked_inlay()),
    act!(EditFeature, n_("Edit Feature…"), Modify, Design, keys: [], palette: Some("linked tile settings"), why: |a| patiocnc_core::shapes::linked::selected(a.doc.data(), a.doc.selection()).is_none().then(|| tr("Select one linked feature.").into()), run: |a, _| a.edit_linked_feature()),
    tool_act!(Corners, patiocnc_core::tools::corners::DESCRIPTOR, Modify),
    tool_act!(Combine, patiocnc_core::tools::combine::DESCRIPTOR, Modify),
    act!(Join, n_("Join paths"), Modify, Design, keys: [], palette: Some("connect merge weld lines curves ends"), why: |a| some(patiocnc_core::why::join_in(&patiocnc_core::tools::ToolContext::of(&a.doc), patiocnc_core::commands::join::TOLERANCE)), run: |a, _| a.join_selected_paths(), tip: n_("Open paths whose ends meet become one path, cut in one go; curves stay curves")),
    tool_act!(Fingers, patiocnc_core::tools::fingers::DESCRIPTOR, Modify),
    tool_act!(
        FitJoints,
        patiocnc_core::tools::fit_joints::DESCRIPTOR,
        Modify
    ),
    tool_act!(Clean, patiocnc_core::tools::clean::DESCRIPTOR, Modify),
    act!(CurveLines, n_("Segments to lines"), Modify, Design, keys: [], palette: Some("curve node segment straight"), why: |a| a.curve_segments_why(), run: |a, _| a.curve_segments_to(SegType::Line), tip: n_("The segments at the selected nodes of the curve become straight lines")),
    act!(CurveArcs, n_("Segments to arcs"), Modify, Design, keys: [], palette: Some("curve node segment arc circle round"), why: |a| a.curve_segments_why(), run: |a, _| a.curve_segments_to(SegType::Arc), tip: n_("The segments at the selected nodes of the curve become circular arcs")),
    act!(CurveCubics, n_("Segments to curves"), Modify, Design, keys: [], palette: Some("curve node segment bezier cubic handles"), why: |a| a.curve_segments_why(), run: |a, _| a.curve_segments_to(SegType::Cubic), tip: n_("The segments at the selected nodes of the curve become curves with handles. An arc becomes curves within a quarter of the job accuracy of it."), tip_with: |a| a.curve_cubics_tip()),
    act!(CurveCorner, n_("Corner node"), Modify, Design, keys: [], palette: Some("curve type corner cusp break handle"), why: |a| a.curve_type_why(Node::Corner), run: |a, _| a.set_curve_type(Node::Corner), short: n_("Corner"), tip: n_("Each handle of the selected nodes moves on its own")),
    act!(CurveSmooth, n_("Smooth node"), Modify, Design, keys: [], palette: Some("curve type smooth tangent align handle"), why: |a| a.curve_type_why(Node::Smooth), run: |a, _| a.set_curve_type(Node::Smooth), short: n_("Smooth"), tip: n_("The handles of the selected nodes stay in line through the node, each with its own length")),
    act!(CurveSymmetric, n_("Symmetric node"), Modify, Design, keys: [], palette: Some("curve type symmetric mirror equal handle"), why: |a| a.curve_type_why(Node::Symmetric), run: |a, _| a.set_curve_type(Node::Symmetric), short: n_("Symmetric"), tip: n_("The handles of the selected nodes stay in line through the node and equally long")),
    act!(CurveReverse, n_("Reverse curve"), Modify, Design, keys: [], palette: Some("curve direction flip"), why: |a| some(patiocnc_core::why::curves_in(&patiocnc_core::tools::ToolContext::of(&a.doc))), run: |a, _| a.reverse_selected_curves()),
    act!(CurveOpenClose, n_("Open or close curve"), Modify, Design, keys: [], palette: Some("curve closed open join"), why: |a| a.curve_close_why(), run: |a, _| a.toggle_curve_closed()),
    tool_act!(
        CurveFromPolyline,
        patiocnc_core::tools::to_curve::DESCRIPTOR,
        Modify
    ),
    act!(CurveToPath, n_("Convert to path"), Modify, Design, keys: [], palette: Some("curve rectangle ellipse polygon star plain outline"), why: |a| some(patiocnc_core::why::to_path(&patiocnc_core::tools::ToolContext::of(&a.doc))), run: |a, _| a.selected_shapes_to_paths(), tip: n_("The outline stays; the width, height, corners and fillet it was made with can then no longer be typed")),
    act!(CurveToPolyline, n_("Convert to polyline"), Modify, Design, keys: [], palette: Some("curve points flatten"), why: |a| some(patiocnc_core::why::curves_in(&patiocnc_core::tools::ToolContext::of(&a.doc))), run: |a, _| a.selected_curves_to_polylines(), tip: n_("The selected curves become polylines of their points; Undo brings the curves back")),
    // Generate
    tool_act!(GenBox, patiocnc_core::tools::boxes::DESCRIPTOR, Generate),
    act!(GenRelief, n_("Relief from shapes…"), Generate, Design, keys: [], palette: Some("3d height raise"), why: |a| (a.closed_selection() == 0).then(|| tr("Select one or more closed shapes").into()), run: |a, _| a.open_tool_window(ToolWin::Relief)),
    act!(Surface, n_("Surface the stock…"), Generate, Any, keys: [], palette: Some("flatten spoilboard facing"), why: ok, run: |a, _| a.open_tool_window(ToolWin::Surface)),
    act!(SampleNamePlate, n_("Name plate"), Generate, Any, keys: [], palette: Some("sample project example"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::NamePlate)), tip: n_("A plate with a recess and engraved lettering, made to fit your machine and tools; the Notes tab explains it")),
    act!(SampleBox, n_("Finger-joint box"), Generate, Any, keys: [], palette: Some("sample project example"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::Box)), tip: n_("The five plates of a small box with finger joints, laid out on your stock; the Notes tab explains it")),
    act!(SampleRelief, n_("3D relief"), Generate, Any, keys: [], palette: Some("sample project example rosette"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::Relief)), tip: n_("A six-petal rosette carved with roughing, finishing and detail tools, made to fit your machine and tools; the Notes tab explains it")),
    act!(SampleShapedRelief, n_("Relief from shapes"), Generate, Any, keys: [], palette: Some("sample project example cushion"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::ShapedRelief)), tip: n_("A cushion with a groove and a button, made from three closed shapes with Generate > Relief from shapes and carved as a 3D relief; the Notes tab explains it")),
    act!(SampleDiamondSign, n_("Diamond inlay sign"), Generate, Any, keys: [], palette: Some("sample project example showcase diamond engraving pocket plug"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::DiamondSign)), tip: n_("A framed sign with a V-engraved diamond pattern and a contrasting PatioCNC logo inlay")),
    act!(SampleOval, n_("Oval sign"), Generate, Any, keys: [], palette: Some("sample project example vcarve"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::Oval)), tip: n_("An oval plate with its name V-carved in the middle, text following the oval, a fine border and four holding tabs; needs a work area of about 260 x 170 mm; the Notes tab explains it")),
    act!(SampleFlutedColumn, n_("Fluted column"), Generate, Any, keys: [], palette: Some("sample project example flute groove pattern"), why: ok, run: |a, _| a.request(Request::Sample(patiocnc_core::sample::Kind::FlutedColumn)), tip: n_("The face of a column with carved flutes that run out at the capital and a woven band at each end, made to fit your machine; the Notes tab explains it")),
    // Operations
    act!(AddPocket, n_("Add pocket operation"), Operations, Operations, keys: [], palette: Some("machine cut geometry clear"), why: |a| some(patiocnc_core::why::add_operation(a.doc.data(), a.doc.selection(), patiocnc_core::opkind::OpKind::Pocket)), run: |a, _| a.add_operation_for_selection(patiocnc_core::opkind::OpKind::Pocket)),
    act!(AddProfile, n_("Add profile operation"), Operations, Operations, keys: [], palette: Some("outline outside cut"), why: |a| some(patiocnc_core::why::add_operation(a.doc.data(), a.doc.selection(), patiocnc_core::opkind::OpKind::Outside)), run: |a, _| a.add_operation_for_selection(patiocnc_core::opkind::OpKind::Outside)),
    act!(Generate, n_("Generate"), Operations, Any, keys: [], palette: Some("toolpaths update calculate"), why: |a| a.doc.data().ops.is_empty().then(|| tr("Add an operation to generate G-code.").into()), run: |a, _| a.start_generation(), tip: n_("Work out the toolpaths now")),
    // View
    act!(Fit, n_("Fit to stock"), View, Any, keys: [plain(Key::F)], palette: Some("zoom view bed"), why: ok, run: |a, _| a.fit_view()),
    overlay_act!(TOOLPATH),
    toggle!(
        ShowRapids,
        n_("Rapid moves"),
        "show hide view toggle",
        |a| a.canvas.overlays.rapids
    ),
    overlay_act!(BADGES),
    overlay_act!(ALIGNMENT),
    overlay_act!(CUT_CUES),
    overlay_act!(MACHINE_AREA),
    overlay_act!(CLAMPS),
    overlay_act!(GRID),
    overlay_act!(RULERS),
    overlay_act!(AXES),
    overlay_act!(LOOSE_ENDS),
    overlay_act!(JOINTS),
    overlay_act!(FLUTE),
    act!(ShowLeft, n_("Project panel"), View, Any, keys: [], palette: Some("show hide side panel left"), why: ok,
        run: |a,_| a.ui.toggle_panel(Side::Left), checked: |a| a.ui.panel_visible(Side::Left)),
    act!(ShowRight, n_("Inspector"), View, Any, keys: [], palette: Some("show hide side panel right"), why: ok,
        run: |a,_| a.ui.toggle_panel(Side::Right), checked: |a| a.ui.panel_visible(Side::Right)),
    act!(ResetPanelWidths, n_("Reset panel widths"), View, Any, keys: [], palette: Some("default side panel width size layout"),
        why: |a| a.ui.panel_widths_at_default().then(|| tr("Side panels are already at their default widths").into()),
        run: |a, _| a.ui.reset_panel_widths()),
    act!(Checks, n_("Checks"), View, Any, keys: [], palette: Some("toolpath warnings"), why: ok,
        run: App::toggle_checks, tip: n_("All the warnings about the toolpath"), checked: |a| a.ui.win.checks),
    act!(Arrange, n_("Arrange shapes"), View, Operations, keys: [plain(Key::A)], palette: Some("move shapes pick safe operations"), why: ok,
        run: |a, _| a.ui.arrange = !a.ui.arrange, checked: |a| a.ui.arrange),
    act!(Stock, n_("Job setup"), View, Any, keys: [], palette: Some("change stock material size zero thickness machine clamps project"), why: ok, run: App::open_job_setup, tip: n_("The machine, the stock with its zero, and the clamps")),
    // Steps
    act!(StepDesign, n_("Design"), Steps, Design, keys: [cmd(Key::Num1)], palette: Some("step drawing draw"), why: ok, run: |_, _| {}, tip: n_("Draw and set up the job: machine, stock, shapes")),
    act!(StepOperations, n_("Operations"), Steps, Operations, keys: [cmd(Key::Num2)], palette: Some("step toolpaths cuts"), why: ok, run: |_, _| {}, tip: n_("Add operations, tabs, start points and clamps")),
    act!(StepExport, n_("Preview"), Steps, Export, keys: [cmd(Key::Num3)], palette: Some("step 3d simulation gcode export"), why: ok, run: |_, _| {}, tip: n_("Replay the G-code in 3D and check the job before you export it")),
    // Help
    act!(Palette, n_("Command palette"), Help, Any, keys: [cmd(Key::K)], palette: None, why: ok, run: |a, _| { let c = &mut a.ui.commands; c.toggle(); }),
    act!(Tour, n_("Quick tour"), Help, Any, keys: [], palette: Some("help introduction"), why: ok, run: |a, _| a.ui.tour.start(), tip: n_("A two-minute look at where things are")),
    act!(SetupAssistant, n_("Setup assistant…"), Help, Any, keys: [], palette: Some("help first run wizard"), why: ok, run: |a, _| a.ui.setup.start(false), tip: n_("Set up a machine and a starter set of tools; nothing you have is deleted")),
    act!(Shortcuts, n_("Keyboard shortcuts"), Help, Any, keys: [plain(Key::F1)], palette: Some("help keys"), why: ok, run: |a, ctx| crate::shortcuts::toggle(ctx, &mut a.ui.win.shortcuts)),
    act!(Updates, n_("Check for updates…"), Help, Any, keys: [], palette: Some("help version release"), why: ok, run: |a, ctx| { a.ui.updater.open = true; a.ui.updater.check(ctx, false); }, tip: n_("Asks GitHub for the latest release; nothing is contacted unless you ask")),
    act!(UsageData, n_("Usage data…"), Help, Any, keys: [], palette: Some("help usage statistics diagnostics bundle privacy report"), why: ok, run: |a, ctx| a.ui.usage.open(ctx), tip: n_("What PatioCNC has recorded on this computer to help fix bugs; save it as a file to send, or delete it")),
    act!(About, n_("About PatioCNC…"), Help, Any, keys: [], palette: Some("help version license"), why: ok, run: |a, _| a.ui.win.about = true),
];

/// The action `id`.
pub fn action(id: ActionId) -> &'static Action {
    // in the order of ActionId (a test checks it)
    &ACTIONS[id as usize]
}

/// The label of `a` as the menus and the palette show it, translated: Undo and Redo name the step they take back.
pub fn label(app: &App, a: &Action) -> String {
    let step = |undo| app.doc.history().next_label(Scope::All, undo);
    match a.id {
        ActionId::Undo => step(true).map_or_else(
            || tr("Undo").to_string(),
            |l| tr_f("Undo {step}", &[("step", &l)]),
        ),
        ActionId::Redo => step(false).map_or_else(
            || tr("Redo").to_string(),
            |l| tr_f("Redo {step}", &[("step", &l)]),
        ),
        _ => tr(a.label).to_string(),
    }
}

/// The first key of `a`, as the menus show it ("" when it has none).
pub fn key_text(a: &Action) -> String {
    a.shortcuts().next().map(|k| k.text()).unwrap_or_default()
}

impl App {
    /// Runs `id`: when it cannot run now it only says why; otherwise it switches to its step first (`workflow::step_for`).
    /// Started from a panel or window; else [`App::run_action_from`].
    pub fn run_action(&mut self, ctx: &egui::Context, id: ActionId) {
        self.run_action_from(ctx, id, Surface::Panel);
    }

    /// [`App::run_action`], started from `surface` (menu bar, palette, key, right-click menu, header):
    /// the usage recorder keeps which, and whether the action could run.
    pub fn run_action_from(&mut self, ctx: &egui::Context, id: ActionId, surface: Surface) {
        let a = action(id);
        if self.waits_for_drag(a) {
            return;
        }
        let why = (a.why)(self);
        crate::usage::action(id, surface, why.is_some());
        if let Some(why) = why {
            return self.not_run(id, &why);
        }
        self.unblocked();
        if let Some(step) = workflow::step_for(a.step, self.ui.step) {
            self.ui.step = step;
        }
        (a.run)(self, ctx);
    }

    /// *Save* and *Save as* also work while a number or text field has the keyboard. The field takes what was typed first: it lets go in
    /// this frame, and the project is saved at the start of the next. A text field then has the keyboard again: what is typed on would
    /// be shortcuts, and Backspace would delete what is selected. A number is done, as after Enter.
    fn save_from_field(&mut self, ctx: &egui::Context) {
        // Ctrl+Shift+S first: `consume_key` ignores an extra Shift
        for id in [ActionId::SaveAs, ActionId::Save] {
            if ctx.input_mut(|i| action(id).shortcuts().any(|k| i.consume_key(k.mods, k.key))) {
                let field = ctx.memory(|m| m.focused());
                if let Some(field) = field {
                    ctx.memory_mut(|m| m.surrender_focus(field));
                }
                let back = field.filter(|_| !crate::widgets::numeric_editing(ctx));
                self.ui.after_field = Some((id, back));
                ctx.request_repaint();
                return;
            }
        }
    }

    /// Ctrl+K always works, help also in focused workspace controls. Tab placement and point editing reserve plain letters.
    /// More modifiers first: `consume_key` ignores an extra Shift.
    pub fn action_keyboard(&mut self, ctx: &egui::Context) {
        let palette = action(ActionId::Palette);
        if palette
            .shortcuts()
            .any(|k| ctx.input_mut(|i| i.consume_key(k.mods, k.key)))
        {
            self.run_action_from(ctx, ActionId::Palette, Surface::Shortcut);
        }
        if let Some((id, field)) = self.ui.after_field.take() {
            self.run_action_from(ctx, id, Surface::Shortcut);
            if let Some(field) = field {
                ctx.memory_mut(|m| m.request_focus(field));
            }
        }
        let focused = ctx.egui_wants_keyboard_input();
        if ctx.text_edit_focused() && !self.ui.commands.open && self.ui.delete_ask.is_none() {
            self.save_from_field(ctx);
        }
        if self.ui.commands.open
            || self.ui.delete_ask.is_some()
            || (focused && !crate::shortcuts::workspace_focus(ctx))
            || crate::widgets::numeric_escape(ctx)
        {
            return;
        }
        let modal = self.canvas.tab_edit.is_some() || self.canvas.node_edit.is_some();
        let actions = if focused {
            std::slice::from_ref(action(ActionId::Shortcuts))
        } else {
            ACTIONS
        };
        let mut keys: Vec<(Shortcut, ActionId)> = actions
            .iter()
            .filter(|a| a.id != ActionId::Palette)
            .flat_map(|a| a.shortcuts().map(move |k| (k, a.id)))
            .collect();
        keys.sort_by_key(|(k, _)| {
            std::cmp::Reverse(k.mods.command as u8 + k.mods.shift as u8 + k.mods.alt as u8)
        });
        for (k, id) in keys {
            if modal && k.is_plain() {
                continue;
            }
            let hit = ctx.input_mut(|i| {
                // a plain key with Ctrl or Alt held is another shortcut (or none)
                if k.mods.is_none() && (i.modifiers.command || i.modifiers.alt) {
                    return false;
                }
                i.consume_key(k.mods, k.key)
            });
            if hit {
                // F (fit) belongs to whichever view the pointer is over beside the 3D view; `fit_view` frames both
                self.run_action_from(ctx, id, Surface::Shortcut);
            }
        }
    }
}

impl App {
    /// A menu row for `id`: its label, first key, hover text, and why it is greyed out (a toggle is a check box). True when it
    /// was clicked (the menu is closed and the action run).
    pub fn menu_item(&mut self, ui: &mut Ui, id: ActionId) -> bool {
        self.menu_row(ui, id, false)
    }

    /// Like [`App::menu_item`], with the action's short label (inside a submenu that names it).
    pub fn menu_item_short(&mut self, ui: &mut Ui, id: ActionId) -> bool {
        self.menu_row(ui, id, true)
    }

    fn menu_row(&mut self, ui: &mut Ui, id: ActionId, short: bool) -> bool {
        let a = action(id);
        let text = match (short, a.short) {
            (true, Some(s)) => tr(s).to_string(),
            _ => label(self, a),
        };
        if let Some(checked) = a.checked {
            let mut on = checked(self);
            if crate::widgets::check(ui, &mut on, &text).changed() {
                crate::usage::action(id, crate::usage::menu_surface(), false);
                (a.run)(self, ui.ctx());
            }
            return false;
        }
        let why = (a.why)(self);
        let r = ui
            .add_enabled(
                why.is_none(),
                egui::Button::new(text).shortcut_text(key_text(a)),
            )
            .on_disabled_hover_text(why.unwrap_or_default());
        let r = match (a.tip_with, a.tip) {
            (Some(f), _) => r.on_hover_text(f(self)),
            (None, Some(t)) => r.on_hover_text(tr(t)),
            (None, None) => r,
        };
        if self.tried_action(&r, id, crate::usage::menu_surface()) {
            // the menu lies over the message
            ui.close();
            return false;
        }
        if r.clicked() {
            ui.close();
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, crate::usage::menu_surface());
            return true;
        }
        false
    }

    /// A button for `id` (a header action such as Generate, Checks or Export): greyed out with its reason when it cannot run. True when it was clicked and
    /// run.
    pub fn action_button(&mut self, ui: &mut Ui, id: ActionId, button: egui::Button) -> bool {
        let a = action(id);
        let why = (a.why)(self);
        let k = key_text(a);
        let what = match (a.tip_with, a.tip) {
            (Some(f), _) => f(self),
            (None, Some(t)) => tr(t).to_string(),
            (None, None) => label(self, a),
        };
        let tip = if k.is_empty() {
            what
        } else {
            format!("{what} ({k})")
        };
        let r = ui
            .add_enabled(why.is_none(), button)
            .on_disabled_hover_text(why.unwrap_or_default())
            .on_hover_text(tip);
        self.tried_action(&r, id, Surface::Header);
        if r.clicked() {
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, Surface::Header);
            return true;
        }
        false
    }

    /// An icon button for `id` (the header's Undo/Redo), with the action's label as its tip ("Undo Resize rectangle (Ctrl+Z)"),
    /// filled when it is the `primary` one of the step.
    pub fn action_icon_button(
        &mut self,
        ui: &mut Ui,
        id: ActionId,
        icon: crate::icons::Icon,
        primary: bool,
    ) -> bool {
        let a = action(id);
        let why = (a.why)(self);
        let k = key_text(a);
        let tip = if k.is_empty() {
            label(self, a)
        } else {
            format!("{} ({k})", label(self, a))
        };
        let r =
            crate::icons::icon_button_why(ui, icon, primary && why.is_none(), why.as_deref(), &tip);
        if r.clicked() && why.is_none() {
            let ctx = ui.ctx().clone();
            self.run_action_from(&ctx, id, Surface::Header);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;

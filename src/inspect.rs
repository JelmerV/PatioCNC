//! What a project holds and what is wrong with it, as one JSON document: `patio-gcode inspect` and `patio-gcode validate`
//! (automation plan R6.1a). Read-only: files are read, nothing is written, and the project is only changed in memory (by the
//! machine folder a [`Request`] names).
//!
//! No rule is decided here. The problems are the generator's own [`Note`]s in their serialized form, the findings of
//! [`checks`] in the same form, and the reasons the export refuses a project. [`Command::Inspect`] stops before generation;
//! [`Command::Validate`] makes every program in memory as an export does and runs the toolpath checks on them.
//!
//! The document is a contract: `docs/reference/cli-json.md` lists its fields, [`PROTOCOL`] says when it changes, and
//! `tests/cli_json.rs` pins the field names, the codes and the exit statuses.
use std::path::Path;

use serde::Serialize;

use crate::checks::job::Of;
use crate::checks::{self, Finding, Kind};
use crate::expand::{self, Expanded};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartInstance, ProjectData, Stock, Tool};
use crate::objects::RowKind;
use crate::opkind::OpKind;
use crate::toolpath::{accuracy::Budget, input, GenError, Note, NoteCode, NoteLevel};
use crate::{machines, objects, post, shapes, sheets, Units};

/// The version of the document. A field or code may be added without a new version; one that is removed, renamed or given
/// another meaning raises it.
pub const PROTOCOL: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    Inspect,
    Validate,
}

/// What to report on.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub command: Command,
    /// The project file.
    pub file: &'a str,
    /// Use the machine in this folder instead of the project's own copy, as the export's `--machine` does.
    pub machine: Option<&'a str>,
    /// The units of the programs `Validate` makes. The report itself is always in millimetres.
    pub units: Units,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// The request was answered; for `Validate`, also without a problem of level `error`.
    Ok,
    /// `Validate` found a problem of level `error`.
    Errors,
    /// The project, or the machine folder, could not be read: there is nothing to report on.
    Unreadable,
}

/// The whole document, in the order it is written.
#[derive(Debug, Serialize)]
pub struct Report {
    pub protocol: u32,
    pub command: Command,
    pub outcome: Outcome,
    /// How many of `problems` have level `error`, and how many `warning`.
    pub errors: usize,
    pub warnings: usize,
    /// The file as it was named, and the SHA-256 of its bytes: the revision the report is about (`None`: it could not be read).
    pub file: String,
    pub sha256: Option<String>,
    pub project: Option<Project>,
    /// The programs an export would write; `None` when none was made (always for `Inspect`).
    pub programs: Option<Vec<Program>>,
    pub problems: Vec<Problem>,
}

impl Report {
    /// The process exit status. 2 is a wrong command line, which has no report.
    pub fn exit_code(&self) -> i32 {
        match self.outcome {
            Outcome::Ok => 0,
            Outcome::Unreadable => 1,
            Outcome::Errors => 3,
        }
    }

    /// The document as text, ending in a newline.
    pub fn json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct Project {
    pub name: String,
    pub format: u32,
    /// The first sheet's.
    pub stock: StockInfo,
    /// Every sheet, the first included, in order.
    pub sheets: Vec<SheetInfo>,
    pub safe_height_mm: f64,
    pub machine: MachineInfo,
    pub clamps: Vec<ClampInfo>,
    pub layers: Vec<LayerInfo>,
    pub groups: Vec<GroupInfo>,
    /// The shapes of the drawing, in stock coordinates. Array copies and placed Parts are not listed one by one.
    pub shapes: Vec<ShapeInfo>,
    pub arrays: Vec<ArrayInfo>,
    /// The Parts, their shapes in the Part's own coordinates, and where they are placed.
    pub parts: Vec<PartInfo>,
    pub instances: Vec<InstanceInfo>,
    /// The name of the height map relief and photo operations carve.
    pub relief: Option<String>,
    /// In the order they are cut.
    pub operations: Vec<OperationInfo>,
    pub tools: Vec<ToolInfo>,
}

/// One sheet of stock.
#[derive(Debug, Serialize)]
pub struct SheetInfo {
    /// Its number, from 1, as the sentences and the file names say it.
    pub sheet: usize,
    /// Empty when the user gave none.
    pub name: String,
    /// Where its lower-left corner is in the drawing.
    pub corner_mm: [f64; 2],
    pub stock: StockInfo,
}

/// A piece of stock and its work zero.
#[derive(Debug, Serialize)]
pub struct StockInfo {
    pub width_mm: f64,
    pub height_mm: f64,
    pub thickness_mm: f64,
    /// `ll`, `lr`, `ul`, `ur` or `c`: the corner (lower/upper, left/right) or centre where X0 Y0 is.
    pub xy_zero: &'static str,
    /// Z0 above the bottom of the stock.
    pub z_zero_mm: f64,
}

#[derive(Debug, Serialize)]
pub struct MachineInfo {
    pub name: String,
    pub post: Option<String>,
    pub travel_mm: [f64; 3],
    /// The project names no machine, so these are the default machine's values.
    pub default: bool,
}

#[derive(Debug, Serialize)]
pub struct ClampInfo {
    /// `[x0, y0, x1, y1]`.
    pub bounds_mm: [f64; 4],
    /// Above the top of the stock.
    pub height_mm: f64,
}

#[derive(Debug, Serialize)]
pub struct LayerInfo {
    pub id: LayerId,
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
}

#[derive(Debug, Serialize)]
pub struct GroupInfo {
    pub id: i64,
    pub name: String,
    /// The words of a placed text.
    pub text: Option<String>,
    /// The shapes follow other shapes (offset, fillet, tile fill, inlay plug).
    pub linked: bool,
}

#[derive(Debug, Serialize)]
pub struct ShapeInfo {
    pub id: ObjectId,
    /// Empty when the user gave none.
    pub name: String,
    pub kind: &'static str,
    pub closed: bool,
    /// `[x0, y0, x1, y1]`; `None` for a shape without points.
    pub bounds_mm: Option<[f64; 4]>,
    pub layer: LayerId,
    pub group: Option<i64>,
    pub array: Option<i64>,
    /// Not drawn; operations still cut it.
    pub hidden: bool,
    pub locked: bool,
    /// The operations that cut it, linked to it or through its layer.
    pub operations: Vec<OperationId>,
}

#[derive(Debug, Serialize)]
pub struct ArrayInfo {
    pub id: i64,
    pub columns: u32,
    pub rows: u32,
}

#[derive(Debug, Serialize)]
pub struct PartInfo {
    pub id: ObjectId,
    pub name: String,
    pub groups: Vec<GroupInfo>,
    pub shapes: Vec<ShapeInfo>,
    /// The groups in it, placed in the Part's own coordinates.
    pub instances: Vec<InstanceInfo>,
}

#[derive(Debug, Serialize)]
pub struct InstanceInfo {
    pub id: ObjectId,
    pub part: ObjectId,
    pub name: String,
    pub x_mm: f64,
    pub y_mm: f64,
    /// Counter-clockwise, after the mirror.
    pub rotation_deg: f64,
    pub mirrored: bool,
    pub array: Option<i64>,
    /// Drawn but not cut.
    pub skipped: bool,
    pub hidden: bool,
    pub locked: bool,
}

#[derive(Debug, Serialize)]
pub struct OperationInfo {
    /// Its number in the list, from 1, as the sentences say it.
    pub op: usize,
    pub id: OperationId,
    /// Empty when the user gave none.
    pub name: String,
    pub kind: OpKind,
    /// The depth setting, following the stock for a through cut (for a Chamfer it is the chamfer's width).
    pub depth_mm: f64,
    /// The operation's own depth per pass; `None`: its tool's.
    pub pass_depth_mm: Option<f64>,
    pub through: bool,
    pub tabs: bool,
    /// Runs above the stock without cutting.
    pub air: bool,
    pub tools: Vec<ToolUse>,
    /// The shapes it cuts, of the drawing and of Parts.
    pub shapes: Vec<ObjectId>,
    /// The layers whose shapes it cuts.
    pub layers: Vec<LayerId>,
    /// The number of the sheet an inlay's plug was put on; `None` beside its pocket, and for every other kind.
    pub sheet: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct ToolUse {
    pub role: &'static str,
    pub tool: String,
    /// The project has no tool with this id.
    pub missing: bool,
}

/// A tool of the project. `None` stands for a value the tool does not know.
#[derive(Debug, Serialize)]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    pub shape: String,
    pub diameter_mm: f64,
    /// Of a cone-shaped tool.
    pub angle_deg: Option<f64>,
    pub flutes: u32,
    pub rpm: f64,
    pub feed_mm_min: f64,
    pub plunge_mm_min: f64,
    pub stepover_percent: f64,
    pub pass_depth_mm: f64,
    pub cutting_length_mm: Option<f64>,
    pub stickout_mm: Option<f64>,
    pub number: Option<u16>,
    pub operations: Vec<OperationId>,
}

/// One program an export would write.
#[derive(Debug, Serialize)]
pub struct Program {
    /// The number of the sheet it cuts, from 1.
    pub sheet: usize,
    /// What the export puts between the file's name and its extension.
    pub file_suffix: String,
    pub extension: String,
    pub lines: usize,
    pub cut_mm: f64,
    pub minutes: f64,
}

/// Which step found a problem, in the order the steps run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// Reading the project and the machine folder.
    Load,
    /// The settings, before any toolpath: what the export refuses.
    Setup,
    /// `checks::drawing`.
    Drawing,
    /// The generator, the post and the independent read-back.
    Generate,
    /// `checks::run` on the generated toolpath.
    Toolpath,
}

/// One problem: where it was found, then the diagnostic (`docs/architecture/diagnostics.md`, "Serialized form").
#[derive(Debug, Serialize)]
pub struct Problem {
    pub stage: Stage,
    /// The sheet of the program it is about, as [`Program::sheet`]; `None` for the project.
    pub sheet: Option<usize>,
    /// How many shapes, moves or Parts it is about.
    pub count: usize,
    #[serde(flatten)]
    pub diagnostic: Diagnostic,
}

/// A generator note, or something else said in the same fields.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Diagnostic {
    Note(Box<Note>),
    Other(Box<Other>),
}

/// The fields of a serialized [`Note`], in its order (`tests::every_problem_has_the_fields_of_a_note`).
#[derive(Debug, Default, Serialize)]
pub struct Other {
    pub code: String,
    pub category: String,
    pub level: &'static str,
    pub op: Option<usize>,
    pub operation: Option<OperationId>,
    pub setting: Option<&'static str>,
    pub role: Option<&'static str>,
    pub tool: Option<String>,
    pub shapes: Vec<ObjectId>,
    pub at: Option<[f64; 3]>,
    pub line: Option<usize>,
    pub event: Option<usize>,
    pub values: Vec<crate::toolpath::Value>,
    pub post_file: Option<String>,
    pub post_line: Option<usize>,
    pub text: String,
}

impl Problem {
    /// Something no generator code names. The category is the code's first word, as for a [`NoteCode`].
    fn other(stage: Stage, level: NoteLevel, code: &str, text: impl Into<String>) -> Self {
        Problem {
            stage,
            sheet: None,
            count: 1,
            diagnostic: Diagnostic::Other(Box::new(Other {
                code: code.into(),
                category: code.split('.').next().unwrap_or(code).into(),
                level: level.id(),
                text: text.into(),
                ..Other::default()
            })),
        }
    }

    /// Checks that stopped on a fault of their own: a script must not take what nobody looked at for good.
    fn not_run(stage: Stage, sheet: Option<usize>) -> Self {
        let (code, text) = (finding_code(Kind::Unchecked), Kind::Unchecked.title());
        Problem {
            sheet,
            ..Problem::other(stage, NoteLevel::Error, &code, text)
        }
    }

    /// A generator note; the shapes it names in the cutting view become the shapes they were made from.
    fn note(stage: Stage, sheet: Option<usize>, mut note: Note, cut: &Expanded) -> Self {
        if let Some(c) = note.ctx.as_mut().filter(|c| !c.shapes.is_empty()) {
            c.shapes = sources(
                cut,
                c.shapes
                    .iter()
                    .filter_map(|id| cut.data.loops.iter().position(|l| l.id == *id)),
            );
        }
        Problem {
            stage,
            sheet,
            count: 1,
            diagnostic: Diagnostic::Note(Box::new(note)),
        }
    }

    /// A finding of the checks, with the level the app signs it with: a clamp collision is an error, something that is not cut is
    /// information, and the rest warn.
    fn finding(
        stage: Stage,
        sheet: Option<usize>,
        f: Finding,
        d: &ProjectData,
        cut: &Expanded,
    ) -> Self {
        let located = f.mv.is_some()
            || !f.clamps.is_empty()
            || matches!(
                f.kind,
                Kind::OutsideStock
                    | Kind::BesideSheets
                    | Kind::OnTwoSheets
                    | Kind::NoOperation
                    | Kind::OpenContour
            );
        let level = if f.kind.is_error() {
            NoteLevel::Error
        } else if f.kind.is_info() {
            NoteLevel::Info
        } else {
            NoteLevel::Warning
        };
        let shapes = sources(cut, finding_shapes(&f, &cut.data));
        // the drawing's findings are measured in the drawing, a problem of a sheet from that sheet's corner
        let mut at = f.at;
        if let Some(s) = f.sheet.and_then(|k| sheets::all(d).get(k).copied()) {
            (at[0], at[1]) = (at[0] - s.x, at[1] - s.y);
        }
        let mut p = Problem::other(stage, level, &finding_code(f.kind), f.msg);
        p.sheet = sheet.or(f.sheet.map(|k| k + 1));
        p.count = f.count;
        if let Diagnostic::Other(o) = &mut p.diagnostic {
            o.op = f.op.map(|k| k + 1);
            o.operation = f.op.and_then(|k| d.ops.get(k)).map(|o| o.id);
            o.shapes = shapes;
            o.at = located.then_some(at);
        }
        p
    }

    pub fn code(&self) -> &str {
        match &self.diagnostic {
            Diagnostic::Note(n) => n.code.id(),
            Diagnostic::Other(o) => &o.code,
        }
    }

    pub fn level(&self) -> &'static str {
        match &self.diagnostic {
            Diagnostic::Note(n) => n.level.id(),
            Diagnostic::Other(o) => o.level,
        }
    }

    /// The operation's number, from 1.
    pub fn op(&self) -> Option<usize> {
        match &self.diagnostic {
            Diagnostic::Note(n) => n.op.map(|k| k + 1),
            Diagnostic::Other(o) => o.op,
        }
    }
}

/// The stable code of a check's finding: `check.` and the kind in kebab case (`CutLoose`: `check.cut-loose`). Made from the
/// variant's name, so a new kind has a code at once; renaming a variant would change a published code, which
/// `tests::finding_codes_are_pinned` refuses.
fn finding_code(kind: Kind) -> String {
    // published under the name of the kind it was part of
    let kind = match kind {
        Kind::SafeHeight => Kind::Setting,
        k => k,
    };
    let mut code = String::from("check.");
    for (i, c) in format!("{kind:?}").char_indices() {
        if c.is_ascii_uppercase() && i > 0 {
            code.push('-');
        }
        code.push(c.to_ascii_lowercase());
    }
    code
}

/// The shapes a finding about the drawing counts (indices into the cutting view `d`); the other findings point at a move.
fn finding_shapes(f: &Finding, d: &ProjectData) -> Vec<usize> {
    let which = |test: &dyn Fn(&LoopData) -> bool| {
        (0..d.loops.len())
            .filter(|&i| test(&d.loops[i]))
            .collect::<Vec<_>>()
    };
    match (f.kind, f.op.and_then(|k| d.ops.get(k))) {
        (Kind::OutsideStock, _) => checks::shapes_outside_stock_on(d, f.sheet),
        (Kind::BesideSheets, _) => checks::shapes_beside_sheets(d),
        (Kind::OnTwoSheets, _) => checks::shapes_on_two_sheets(d),
        (Kind::NoOperation, _) => which(&|l| !d.ops.iter().any(|o| l.uses_operation(o.id))),
        (Kind::OpenContour, Some(o)) => which(&|l| l.uses_operation(o.id) && !l.closed()),
        _ => vec![],
    }
}

/// The ids of the drawn shapes behind shapes of the cutting view, each once.
fn sources(cut: &Expanded, shapes: impl IntoIterator<Item = usize>) -> Vec<ObjectId> {
    let mut seen = std::collections::HashSet::new();
    shapes
        .into_iter()
        .filter_map(|i| cut.provenance.get(i))
        .map(|r| r.shape)
        .filter(|id| seen.insert(*id))
        .collect()
}

/// Answers `req`. Every failure is in the report.
pub fn run(req: &Request) -> Report {
    let mut report = Report {
        protocol: PROTOCOL,
        command: req.command,
        outcome: Outcome::Unreadable,
        errors: 0,
        warnings: 0,
        file: req.file.into(),
        sha256: None,
        project: None,
        programs: None,
        problems: vec![],
    };
    if let Err(p) = fill(req, &mut report) {
        report.problems.push(p);
    }
    let of_level = |l: NoteLevel| {
        let same = |p: &&Problem| p.level() == l.id();
        report.problems.iter().filter(same).count()
    };
    (report.errors, report.warnings) = (of_level(NoteLevel::Error), of_level(NoteLevel::Warning));
    if report.project.is_some() {
        report.outcome = if req.command == Command::Validate && report.errors > 0 {
            Outcome::Errors
        } else {
            Outcome::Ok
        };
    }
    report
}

/// Reads the project into `report`; the error is the reason it cannot be read.
fn fill(req: &Request, report: &mut Report) -> Result<(), Problem> {
    let refused =
        |code: &str, text: String| Problem::other(Stage::Load, NoteLevel::Error, code, text);
    let bytes = std::fs::read(req.file).map_err(|e| {
        refused(
            "project.unreadable",
            format!("cannot read {}: {e}", req.file),
        )
    })?;
    report.sha256 = Some(crate::sha256::hex(&bytes));
    let text = String::from_utf8(bytes).map_err(|e| {
        refused(
            "project.unreadable",
            format!("cannot read {}: {e}", req.file),
        )
    })?;
    let (mut file, notes) =
        crate::load_project_with_report(&text).map_err(|e| refused("project.refused", e))?;
    let warn =
        |code: &str, text: String| Problem::other(Stage::Load, NoteLevel::Warning, code, text);
    for n in notes {
        report
            .problems
            .push(warn("project.converted", n.to_string()));
    }
    if let Some(dir) = req.machine {
        let (m, notes) = machines::read_folder(Path::new(dir), dir)
            .map_err(|e| refused("machine.unreadable", e))?;
        for n in notes {
            report.problems.push(warn("machine.folder", n));
        }
        machines::apply_to_project(&mut file.data, &m);
    }

    let d = &file.data;
    let cut = expand::for_cutting(d);
    report.problems.extend(setup_problems(d, &cut));
    let found = checks::job::survived(Of::Drawing, || checks::drawing(d));
    if found.is_none() {
        report.problems.push(Problem::not_run(Stage::Drawing, None));
    }
    let found = found.into_iter().flatten();
    let found = found.map(|f| Problem::finding(Stage::Drawing, None, f, d, &cut));
    report.problems.extend(found);
    if req.command == Command::Validate {
        generate(d, &cut, req.units, report);
    }
    report.project = Some(describe(&file.name, file.v, d));
    Ok(())
}

/// What the export would refuse and can be found without making a toolpath: every such reason, where a generation stops at its first.
/// The refusals of the strategies (a V-carve with a flat end mill, a relief without a model) come from a generation only.
fn setup_problems(d: &ProjectData, cut: &Expanded) -> Vec<Problem> {
    let mut out = vec![];
    let mut refuse = |note: Note| out.push(Problem::note(Stage::Setup, None, note, cut));
    if let Err(e) = post::for_machine(&d.machine_or_default()) {
        refuse(Note::error(NoteCode::PostLoad, e));
    }
    for (k, e) in crate::parts::inlay_conflicts(d) {
        refuse(Note::error(NoteCode::InlayPlacement, e).op(k));
    }
    if let Err(e) = shapes::linked::check_cutting(d) {
        refuse(Note::error(NoteCode::LinkedShape, e));
    }
    if let Some(why) = crate::why::relief_out_of_date(d) {
        out.push(Problem::other(
            Stage::Setup,
            NoteLevel::Error,
            RELIEF_OUT_OF_DATE,
            crate::i18n::tr(why),
        ));
    }
    // each operation's settings, resolved as the generator does. An operation without shapes is a finding of the drawing
    let machine = input::machine_of(&cut.data);
    let budget = Budget::of(&cut.data).unwrap_or_default();
    for (i, o) in input::resolve_all(
        &cut.data,
        input::OpEnv::of(&cut.data, &machine),
        &input::PlanEnv::of(&cut.data, &machine),
        Units::Metric,
        &input::Reading::at(budget),
    )
    .iter()
    .zip(&d.ops)
    {
        let cuts = i.kind.cuts_model()
            || i.shapes
                .iter()
                .any(|l| i.kind == OpKind::Drill || !l.is_point());
        if let (true, Err(diags)) = (cuts, &i.op) {
            for diag in diags {
                let note = input::diag_note(*diag, i.k).for_op(i.k, o.id);
                out.push(Problem::note(Stage::Setup, None, note, cut));
            }
        }
    }
    out
}

const RELIEF_OUT_OF_DATE: &str = "geometry.relief-out-of-date";

/// Makes every program as an export does, with what the generator and the toolpath checks say about each.
fn generate(d: &ProjectData, cut: &Expanded, units: Units, report: &mut Report) {
    // the export refuses this before it generates; the generator itself would carve the old relief
    if report
        .problems
        .iter()
        .any(|p| p.code() == RELIEF_OUT_OF_DATE)
    {
        return;
    }
    let parts = match sheets::generate_cached(
        d,
        units,
        &crate::toolpath::Cache::new(),
        &crate::toolpath::Cancel::never(),
    ) {
        Ok(parts) => parts,
        Err(GenError::Failed(note)) => {
            // the refusal that stopped the generator is often one the setup stage has already reported
            let (code, op) = (note.code.id(), note.op.map(|k| k + 1));
            let mut said = report.problems.iter();
            if !said.any(|p| p.stage == Stage::Setup && p.code() == code && p.op() == op) {
                let p = Problem::note(Stage::Generate, None, *note, cut);
                report.problems.push(p);
            }
            return;
        }
        Err(e @ GenError::Cancelled) => {
            let note = Note::error(NoteCode::Internal, e.to_string());
            let p = Problem::note(Stage::Generate, None, note, cut);
            report.problems.push(p);
            return;
        }
    };
    let mut programs = vec![];
    for part in &parts {
        let sheet = part.index + 1;
        for n in &part.out.notes {
            let p = Problem::note(Stage::Generate, Some(sheet), n.clone(), cut);
            report.problems.push(p);
        }
        let found = checks::job::survived(Of::Programs, || {
            checks::run_sheet(d, part.index, &part.data, &part.out)
        });
        if found.is_none() {
            let p = Problem::not_run(Stage::Toolpath, Some(sheet));
            report.problems.push(p);
        }
        for f in found.unwrap_or_default() {
            let p = Problem::finding(Stage::Toolpath, Some(sheet), f, d, cut);
            report.problems.push(p);
        }
        programs.push(Program {
            sheet,
            file_suffix: sheets::file_suffix(d, part.index),
            extension: part.out.extension.clone(),
            lines: part.out.lines.len(),
            cut_mm: part.out.cut_len_mm,
            minutes: part.out.time_min,
        });
    }
    report.programs = Some(programs);
}

fn groups(source: &[crate::model::ShapeGroup]) -> Vec<GroupInfo> {
    source
        .iter()
        .map(|g| GroupInfo {
            id: g.id,
            name: g.name.clone(),
            text: g.text.as_ref().map(|t| t.content.clone()),
            linked: g.linked.is_some(),
        })
        .collect()
}

fn describe(name: &str, format: u32, d: &ProjectData) -> Project {
    let cuts = sheets::Cuts::new(d);
    let machine = d.machine_or_default();
    Project {
        name: name.into(),
        format,
        stock: stock(&d.stock),
        sheets: (sheets::all(d).iter().enumerate())
            .map(|(k, s)| SheetInfo {
                sheet: k + 1,
                name: s.stock.name.clone(),
                corner_mm: [s.x, s.y],
                stock: stock(s.stock),
            })
            .collect(),
        safe_height_mm: d.job.safe,
        machine: MachineInfo {
            name: machine.name.clone(),
            post: machine.post.clone(),
            travel_mm: [machine.x, machine.y, machine.z],
            default: d.machine.is_none(),
        },
        clamps: d
            .clamps
            .iter()
            .map(|c| ClampInfo {
                bounds_mm: [c.x, c.y, c.x + c.w, c.y + c.h],
                height_mm: c.height,
            })
            .collect(),
        layers: d
            .all_layers()
            .into_iter()
            .map(|l| LayerInfo {
                id: l.id,
                name: l.name,
                hidden: l.hidden,
                locked: l.locked,
            })
            .collect(),
        groups: groups(&d.groups),
        shapes: d.loops.iter().map(|l| shape(d, l)).collect(),
        arrays: d
            .arrays
            .iter()
            .map(|a| ArrayInfo {
                id: a.id,
                columns: a.cols,
                rows: a.rows,
            })
            .collect(),
        parts: d
            .parts
            .iter()
            .map(|p| PartInfo {
                id: p.id,
                name: p.name.clone(),
                groups: groups(&p.groups),
                shapes: p.loops.iter().map(|l| shape(d, l)).collect(),
                instances: p.children.iter().map(|i| instance(d, i)).collect(),
            })
            .collect(),
        instances: d.instances.iter().map(|i| instance(d, i)).collect(),
        relief: d.relief.as_ref().map(|r| r.name.clone()),
        operations: (d.ops.iter().enumerate())
            .map(|(k, o)| operation(d, k, o, &cuts))
            .collect(),
        tools: d.tools.iter().map(|t| tool(d, t)).collect(),
    }
}

fn stock(s: &Stock) -> StockInfo {
    StockInfo {
        width_mm: s.w,
        height_mm: s.h,
        thickness_mm: s.t,
        xy_zero: s.xy_zero().wire(),
        z_zero_mm: s.t - s.top_z(),
    }
}

fn shape(d: &ProjectData, l: &LoopData) -> ShapeInfo {
    ShapeInfo {
        id: l.id,
        name: l.name.clone(),
        kind: match objects::shape_row_kind(l) {
            RowKind::Point => "point",
            RowKind::Circle => "circle",
            RowKind::Ellipse => "ellipse",
            RowKind::Rect => "rectangle",
            RowKind::Polygon => "polygon",
            RowKind::Star => "star",
            RowKind::Line => "line",
            RowKind::OpenPath => "open-path",
            RowKind::Curve => "curve",
            // the rest are kinds of rows of the object list, not of one shape
            RowKind::Shape | RowKind::Text | RowKind::Group | RowKind::Feature => "shape",
        },
        closed: l.closed(),
        bounds_mm: shapes::bbox(l),
        layer: d.layer_of(l),
        group: l.grp,
        array: l.arr,
        hidden: d.shape_hidden(l),
        locked: d.shape_locked(l),
        operations: d
            .ops
            .iter()
            .filter(|o| d.op_cuts(o, l))
            .map(|o| o.id)
            .collect(),
    }
}

fn instance(d: &ProjectData, i: &PartInstance) -> InstanceInfo {
    let on_drawing = d.instances.iter().any(|top| top.id == i.id);
    let own = (d.parts.iter().find(|p| p.id == i.part)).map_or("", |p| &p.name);
    InstanceInfo {
        id: i.id,
        part: i.part,
        name: match i.name.trim() {
            // the number tells the copies on the drawing apart
            "" if on_drawing => objects::instance_label(d, i),
            "" => own.to_owned(),
            name => name.to_owned(),
        },
        x_mm: i.x,
        y_mm: i.y,
        rotation_deg: i.rot_deg,
        mirrored: i.mirror,
        array: i.arr,
        skipped: i.skip,
        hidden: i.hide,
        locked: i.lock,
    }
}

fn operation(d: &ProjectData, k: usize, o: &Operation, cuts: &sheets::Cuts) -> OperationInfo {
    let roles = o.p.roles();
    let tools = [
        ("main", Some(roles.main)),
        ("second", roles.second.id()),
        ("detail", roles.detail),
    ];
    OperationInfo {
        op: k + 1,
        id: o.id,
        name: o.name.clone(),
        kind: o.p.kind,
        depth_mm: (cuts.thicknesses(d, k).into_iter())
            .map(|t| o.p.effective_depth(t))
            .fold(f64::MIN, f64::max),
        pass_depth_mm: o.p.pass_depth,
        through: o.p.through && crate::opkind::supports_through(o.p.kind),
        tabs: o.p.tabs,
        air: o.p.air,
        tools: tools
            .into_iter()
            .filter_map(|(role, id)| {
                let id = id?;
                Some(ToolUse {
                    role,
                    tool: id.into(),
                    missing: !d.tools.iter().any(|t| t.id == id),
                })
            })
            .collect(),
        shapes: d
            .loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.loops))
            .filter(|l| d.op_cuts(o, l))
            .map(|l| l.id)
            .collect(),
        layers: o.p.layers.clone(),
        sheet: (o
            .p
            .sheet
            .filter(|_| o.p.kind == crate::opkind::OpKind::Plug))
        .and_then(|id| sheets::index_of(d, id))
        .map(|k| k + 1),
    }
}

fn tool(d: &ProjectData, t: &Tool) -> ToolInfo {
    let known = |v: f64| (v > 0.0).then_some(v);
    ToolInfo {
        id: t.id.clone(),
        name: t.name.clone(),
        shape: t.shape.clone(),
        diameter_mm: t.dia,
        angle_deg: crate::toollib::has_angle(&t.shape).then_some(t.angle),
        flutes: t.flutes,
        rpm: t.rpm,
        feed_mm_min: t.feed,
        plunge_mm_min: t.plunge,
        stepover_percent: t.so,
        pass_depth_mm: t.pd,
        cutting_length_mm: known(t.flute),
        stickout_mm: known(t.stick),
        number: t.number,
        operations: d
            .ops
            .iter()
            .filter(|o| o.p.roles().ids().any(|id| id == t.id))
            .map(|o| o.id)
            .collect(),
    }
}

#[cfg(test)]
mod tests;

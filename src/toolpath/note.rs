//! A generator note: what the generator says about the job, typed (`Output.notes`), and the failure a generation stops with
//! (`GenError::Failed` carries one at [`NoteLevel::Error`]). One model for both, so the workspace, the CLI and later adapters read
//! the same thing: the level, the stable [`NoteCode`] (its [`NoteCode::id`] never changes once released), the operation it is
//! about, and a [`Context`] naming the setting, tool, shapes, place, program line or post file involved, with the numbers in
//! millimetres. `text` is the sentence the generator has always written, translated, with its `⚠ ` sign and its `Op 3: ` prefix, so
//! the golden `.notes.txt` files stay byte for byte; a program never parses it.
use crate::i18n::tr_f;
use crate::ids::{ObjectId, OperationId};
use crate::opkind::Setting;
use crate::role::ToolRole;
use serde::ser::{SerializeStruct, Serializer};
use serde::Serialize;

/// How much a note matters: `Info` explains, `Warning` asks to look before cutting, `Error` stopped the generation (only the
/// note of a `GenError::Failed` has it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoteLevel {
    Info,
    Warning,
    Error,
}

impl NoteLevel {
    /// The stable name in serialized diagnostics.
    pub const fn id(self) -> &'static str {
        match self {
            NoteLevel::Info => "info",
            NoteLevel::Warning => "warning",
            NoteLevel::Error => "error",
        }
    }
}

/// What part of the job a diagnostic is about, which says where a fix is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// An operation's settings or shapes.
    Operation,
    /// A tool in the library (its geometry, speeds or type).
    Tool,
    /// The shapes themselves (open, too small, self-touching, linked).
    Geometry,
    /// The stock: its size, thickness, zero or clamps (edited in the Stock panel).
    Stock,
    /// The machine: its work area, travel and limits.
    Machine,
    /// The post processor or its properties.
    Post,
    /// The final text read back by the independent checker.
    Verification,
    /// A fault in the generator itself: report it.
    Internal,
    /// Not tied to one place.
    General,
}

impl Category {
    pub const fn id(self) -> &'static str {
        match self {
            Category::Operation => "operation",
            Category::Tool => "tool",
            Category::Geometry => "geometry",
            Category::Stock => "stock",
            Category::Machine => "machine",
            Category::Post => "post",
            Category::Verification => "verification",
            Category::Internal => "internal",
            Category::General => "general",
        }
    }
}

macro_rules! note_codes {
    ($( $(#[$doc:meta])* $name:ident => $id:literal, $cat:ident; )*) => {
        /// What a note says, as a stable code: the program acts on it instead of on the text. New codes are added; a released
        /// [`NoteCode::id`] is never renamed or reused (`tests::ids_are_unique_and_stable`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum NoteCode {
            $( $(#[$doc])* $name, )*
        }

        impl NoteCode {
            /// Every code, in declaration order.
            pub const ALL: &'static [NoteCode] = &[ $( NoteCode::$name, )* ];

            /// The stable identifier (`category.name`, kebab case) external consumers and the Checks surface key on.
            pub const fn id(self) -> &'static str {
                match self { $( NoteCode::$name => $id, )* }
            }

            /// Where the fix is made.
            pub const fn category(self) -> Category {
                match self { $( NoteCode::$name => Category::$cat, )* }
            }

            /// The code with this identifier.
            pub fn from_id(id: &str) -> Option<NoteCode> {
                Self::ALL.iter().copied().find(|c| c.id() == id)
            }
        }
    };
}

note_codes! {
    /// An operation has no shapes (`pieces` and `split` leave these out).
    NoShapes => "operation.no-shapes", Operation;
    /// An operation cuts deeper than the stock is thick (the toolpath checks say it too).
    DepthExceedsStock => "stock.depth-exceeds-thickness", Stock;
    /// Shapes reach beyond the stock (`checks::drawing` says it in Design).
    OutsideStock => "stock.shapes-outside", Stock;
    /// The stock is larger than the machine's work area (`checks::drawing` says it in Design).
    StockExceedsMachine => "machine.stock-exceeds-area", Machine;
    /// Shapes that no operation cuts (`checks::drawing` says it in Design).
    NoOperation => "general.shapes-without-operation", General;
    /// Feeds or speeds held to the machine's limits.
    MachineLimits => "machine.limits-held", Machine;
    /// Anything not yet given a code of its own: the text says it.
    Other => "general.other", General;

    // ---- the job as a whole (stage 1) ----
    /// An inlay on a repeated Part or a live array: it has no one placement.
    InlayPlacement => "operation.inlay-placement", Operation;
    /// A linked shape (offset, fillet, tile, inlay) cannot be cut as it stands.
    LinkedShape => "geometry.linked-shape", Geometry;
    /// A number no machine could use (a coordinate, a size or a depth out of range).
    OutOfRange => "general.out-of-range", General;
    /// Inches asked of a post that writes none.
    InchesUnsupported => "post.no-inches", Post;
    /// The machine's own post is missing or does not load.
    PostLoad => "post.load", Post;

    // ---- an operation's settings (`opsettings::Diag`) ----
    /// Draw without a pen.
    NoPen => "operation.no-pen", Operation;
    /// Draw with a tool that is not a pen.
    NotAPen => "operation.not-a-pen", Operation;
    /// A pen without a draw speed or pen-down speed.
    PenSpeeds => "tool.pen-speeds", Tool;
    /// A cutting operation without a tool.
    NoTool => "operation.no-tool", Operation;
    /// A cutting operation with a pen.
    PenCannotCut => "operation.pen-cannot-cut", Operation;
    /// A tool, depth or feed that is not a positive number.
    CutValues => "operation.cut-values", Operation;
    /// An operation kind no strategy serves.
    UnknownKind => "operation.unknown-kind", Operation;

    // ---- planning ----
    /// Helical entry skipped on some paths: no room for the circle.
    HelixSkipped => "operation.helix-skipped", Operation;
    /// Lead-in/out skipped on some paths: no room for the arc.
    LeadSkipped => "operation.lead-skipped", Operation;
    /// No operation produced a toolpath.
    NoToolpath => "general.no-toolpath", General;

    // ---- the program, the post and the machine ----
    /// The post's park height is below the last lift: it parks higher.
    ParkRaised => "post.park-raised", Post;
    /// A tool-changer post that writes no length offsets.
    NoLengthOffsets => "post.no-length-offsets", Post;
    /// The tools cannot be numbered (rack, tool numbers).
    ToolNumbers => "machine.tool-numbers", Machine;
    /// The post could not write the program.
    PostRender => "post.render", Post;
    /// Arcs written as G2/G3.
    ArcsWritten => "post.arcs-written", Post;
    /// Trochoidal loops written as arcs.
    TrochoidArcs => "post.trochoid-arcs", Post;
    /// A note of the post itself.
    PostNote => "post.note", Post;
    /// The machine's own start or end lines were added.
    MachineCode => "post.machine-code", Post;
    /// Cutting moves faster than an axis can go: the estimate holds them down.
    FeedCapped => "machine.feed-capped", Machine;

    // ---- the independent read-back ----
    /// A value in the text that is not a number. Do not run the program.
    ReadbackNotANumber => "verification.not-a-number", Verification;
    /// A cutting move while the spindle is off.
    ReadbackSpindleOff => "verification.cut-spindle-off", Verification;
    /// A cutting move with no feed rate set.
    ReadbackNoFeed => "verification.cut-without-feed", Verification;
    /// The spindle started without a speed.
    ReadbackNoSpeed => "verification.spindle-without-speed", Verification;
    /// A sideways move before the program has set the tool's height.
    ReadbackNoFirstLift => "verification.no-first-lift", Verification;
    /// The program ends with the spindle running.
    ReadbackSpindleRunning => "verification.spindle-left-running", Verification;
    /// The text does not do what the program says (`crosscheck`).
    Crosscheck => "verification.crosscheck", Verification;
    /// A tool change of a tool-changer program is not safe (`verify::AtcCheck`).
    ToolChangeCheck => "verification.tool-change", Verification;
    /// Moves in the machine's own start or end code, not checked against the toolpath.
    UncheckedMachineMoves => "verification.unchecked-machine-moves", Verification;

    // ---- strategies ----
    /// Drill points on an operation that is not a Drill: skipped.
    PointsSkipped => "operation.points-skipped", Operation;
    /// Open paths on an operation that cuts closed shapes only: skipped.
    OpenPathsSkipped => "operation.open-paths-skipped", Operation;
    /// An operation's custom feeds and speeds held to the machine's limits.
    CustomFeedsHeld => "machine.custom-feeds-held", Machine;
    /// The pass depth is so small that the depth would take too many passes.
    TooManyPasses => "operation.too-many-passes", Operation;
    /// An operation produced no toolpath (the tool is too large for its shapes).
    OpNoToolpath => "operation.no-toolpath", Operation;
    /// A Pocket or an inside Profile without closed shapes.
    NeedsClosedShapes => "operation.needs-closed-shapes", Operation;
    /// The tool is wider than the shapes it should cut.
    ToolTooWideForShape => "geometry.tool-too-wide-for-shape", Geometry;
    /// A cone tool on a Profile or a Pocket: the walls are sloped.
    ConeSlopedWalls => "tool.cone-sloped-walls", Tool;
    /// A ball nose shallower than its radius: the cut is narrower than the tool.
    BallNarrowerThanTool => "operation.ball-narrower-than-tool", Operation;
    /// No room to leave stock on the walls: cut to size in one go.
    WallLeaveNoRoom => "geometry.wall-leave-no-room", Geometry;
    /// The walls are cut oversize, then to size in a finishing pass.
    WallFinishPass => "operation.wall-finish-pass", Operation;
    /// The finishing pass steps down no more than the tool's cut length.
    FinishStepFlute => "tool.finish-step-flute-length", Tool;
    /// Tabs skipped: the tab height is not below the cut depth.
    TabsSkipped => "operation.tabs-skipped", Operation;
    /// Manual tabs that are not on the outline: skipped.
    ManualTabsOffOutline => "geometry.manual-tabs-off-outline", Geometry;
    /// Pocket rest machining skipped: its tool is not in the tool list.
    PocketRestMissing => "tool.pocket-rest-missing", Tool;
    /// Pocket rest machining needs flat end mills.
    PocketRestNeedsFlat => "tool.pocket-rest-needs-flat-mills", Tool;
    /// Pocket rest machining skipped: the cleanup tool is not smaller than the main tool.
    PocketRestNotSmaller => "tool.pocket-rest-not-smaller", Tool;
    /// Pocket rest machining skipped: the cleanup tool's values are not usable.
    PocketRestValues => "tool.pocket-rest-values", Tool;
    /// Pocket rest machining: nothing is left for the cleanup tool.
    PocketRestNothingLeft => "operation.pocket-rest-nothing-left", Operation;
    /// Pocket rest machining: what is left is too narrow for the cleanup tool.
    PocketRestTooNarrow => "geometry.pocket-rest-too-narrow", Geometry;
    /// The main tool is wider than the pocket: the cleanup tool cuts all of it.
    PocketRestWholePocket => "geometry.pocket-rest-whole-pocket", Geometry;
    /// A pocket (or the area a second tool clears) would need too many rings.
    PocketTooManyRings => "operation.pocket-too-many-rings", Operation;
    /// A pocket cut with a cone tool has a ridged floor.
    PocketConeFloor => "tool.pocket-cone-ridged-floor", Tool;
    /// Drill holes wider than the tool come out the tool's size.
    DrillHoleWider => "geometry.drill-hole-wider-than-tool", Geometry;
    /// Shapes of a Drill that are not circles: drilled at their centre.
    DrillNonCircle => "geometry.drill-non-circle", Geometry;
    /// Bore needs a flat end mill.
    BoreNeedsFlat => "tool.bore-needs-flat-mill", Tool;
    /// The tool's stepover would take too many rings per hole.
    BoreTooManyRings => "tool.bore-too-many-rings", Tool;
    /// The helix into a hole would take too many turns.
    BoreTooManyTurns => "operation.bore-too-many-turns", Operation;
    /// Shapes of a Bore that are not circles: skipped.
    BoreNonCircle => "geometry.bore-non-circle", Geometry;
    /// Holes no wider than the tool: skipped.
    BoreHoleNotWider => "geometry.bore-hole-not-wider-than-tool", Geometry;
    /// Holes smaller than the tool.
    BoreHoleSmaller => "geometry.bore-hole-smaller-than-tool", Geometry;
    /// A Chamfer needs a cone tool (V-bit, engraving bit or tapered ball nose).
    ChamferNeedsCone => "tool.chamfer-needs-cone", Tool;
    /// A Chamfer wider than the cone of its tool can cut.
    ChamferTooWide => "tool.chamfer-too-wide", Tool;
    /// A Chamfer's tip goes less deep than its automatic overrun: what limited it.
    ChamferOverrunReduced => "operation.chamfer-overrun-reduced", Operation;
    /// A Chamfer without overrun: the tip forms the lower edge of the chamfer.
    ChamferTipEdge => "operation.chamfer-tip-edge", Operation;
    /// How deep a Chamfer's tip goes and how far beyond the edge the tool reaches.
    ChamferReach => "operation.chamfer-reach", Operation;
    /// Draw fill without closed shapes.
    DrawNoClosedShapes => "operation.draw-no-closed-shapes", Operation;
    /// The Draw fill would need too many lines.
    DrawTooManyLines => "operation.draw-too-many-lines", Operation;
    /// Nothing to draw.
    DrawNothing => "geometry.draw-nothing", Geometry;
    /// The width of a flute's groove at its deepest.
    FluteGrooveWidth => "operation.flute-groove-width", Operation;
    /// The flute pattern would need too many points on one path.
    FlutePatternPoints => "operation.flute-pattern-points", Operation;
    /// The flute's depth never goes below the surface.
    FluteNothingBelowSurface => "operation.flute-nothing-below-surface", Operation;
    /// An inlay needs a V-bit, engraving or tapered tool.
    InlayNeedsVbit => "tool.inlay-needs-vbit", Tool;
    /// An inlay without the flat end mill that clears it.
    InlayNoFlatMill => "operation.inlay-no-flat-mill", Operation;
    /// An inlay's clearing tool is not a flat end mill.
    InlayMillNotFlat => "tool.inlay-mill-not-flat", Tool;
    /// A tool of the operation has values that cannot cut (the role says which).
    ToolValues => "tool.check-values", Tool;
    /// An inlay without closed shapes.
    InlayNoClosedShapes => "operation.inlay-no-closed-shapes", Operation;
    /// An inlay whose V-bit has a tip too round to close: where, how far the plug stays up and which tip radius closes it.
    InlayTipRadius => "tool.inlay-tip-radius", Tool;
    /// An inlay plug's room under it: more than the depth, or less than the V-bit leaves on the pocket's floor.
    InlayRoom => "operation.inlay-room", Operation;
    /// An inlay plug cut deeper than its blank is thick.
    InlayPlugTooTall => "operation.inlay-plug-too-tall", Operation;
    /// An inlay whose shapes the V-bit's passes could not be worked out for.
    InlayShapeRefused => "geometry.inlay-shape-refused", Geometry;
    /// An inlay's depth limited by the V-bit's diameter.
    InlayDepthLimited => "tool.inlay-depth-limited", Tool;
    /// An inlay's shapes are too thin for the V-bit at this depth.
    InlayNoVbitPath => "geometry.inlay-no-vbit-toolpath", Geometry;
    /// An inlay's floor is too narrow for the flat end mill: the V-bit clears it.
    InlayFloorTooNarrow => "geometry.inlay-floor-too-narrow", Geometry;
    /// An inlay plug with nothing to cut out.
    InlayNothingToCutOut => "geometry.inlay-nothing-to-cut-out", Geometry;
    /// An inlay plug cut free of its stock.
    InlayPlugCutFree => "operation.inlay-plug-cut-free", Operation;
    /// A Photo V-carve without a picture.
    PhotoNoPicture => "operation.photo-no-picture", Operation;
    /// Photo V-carve needs a V-bit or an engraving bit.
    PhotoNeedsVbit => "tool.photo-needs-vbit", Tool;
    /// The picture extends beyond the stock.
    PhotoOutsideStock => "stock.photo-outside", Stock;
    /// The picture's lines are closer than most machines can follow.
    PhotoLinesTooFine => "machine.photo-lines-too-fine", Machine;
    /// The picture is too light: nothing is cut.
    PhotoNothingCut => "operation.photo-nothing-cut", Operation;
    /// Photo lines in both directions.
    PhotoBothDirections => "operation.photo-both-directions", Operation;
    /// A Relief without a 3D model.
    ReliefNoModel => "operation.relief-no-model", Operation;
    /// A Relief with roughing and finishing both off.
    ReliefNothingOn => "operation.relief-rough-and-finish-off", Operation;
    /// The relief model extends beyond the stock.
    ReliefOutsideStock => "stock.relief-outside", Stock;
    /// The relief model is flat: nothing to rough.
    ReliefNothingToRough => "geometry.relief-nothing-to-rough", Geometry;
    /// The finishing tool does not reach below the top of the stock (a flat relief, or detail too fine for the ball).
    ReliefNothingToFinish => "geometry.relief-nothing-to-finish", Geometry;
    /// A Relief without a roughing tool: the finishing tool cuts everything.
    ReliefNoRoughingTool => "tool.relief-no-roughing-tool", Tool;
    /// The relief model's resolution limits the finishing line spacing.
    ReliefResolution => "geometry.relief-resolution", Geometry;
    /// Relief finishing in both directions.
    ReliefBothDirections => "operation.relief-both-directions", Operation;
    /// A flat end mill as a relief's finishing tool.
    ReliefFlatFinishing => "tool.relief-flat-finishing-tool", Tool;
    /// The relief detail tool is not smaller than the finishing tool.
    ReliefDetailNotSmaller => "tool.relief-detail-not-smaller", Tool;
    /// The relief detail tool is not needed.
    ReliefDetailNotNeeded => "operation.relief-detail-not-needed", Operation;
    /// The share of the relief surface the detail tool finishes.
    ReliefDetailCoverage => "operation.relief-detail-coverage", Operation;
    /// V-carve with a tool it cannot use.
    VcarveUnsupportedTool => "tool.vcarve-unsupported-tool", Tool;
    /// V-carve depth limited by the tool's diameter.
    VcarveDepthLimited => "tool.vcarve-depth-limited", Tool;
    /// The V-carve flat depth is deeper than the V-carve depth.
    VcarveFlatDepthClamped => "operation.vcarve-flat-depth-clamped", Operation;
    /// The V-carve clearing tool is not in the tool list.
    VcarveFlatMillMissing => "tool.vcarve-flat-mill-missing", Tool;
    /// The V-carve clearing tool is not a flat end mill with its values set.
    VcarveFlatMillUnfit => "tool.vcarve-flat-mill-unfit", Tool;
    /// The V-carve clearing tool would need too many passes.
    VcarveFlatTooManyPasses => "operation.vcarve-flat-too-many-passes", Operation;
    /// No room for the V-carve clearing tool with its wall stock.
    VcarveFlatMillNoRoomWallStock => "geometry.vcarve-flat-mill-no-room-wall-stock", Geometry;
    /// No room for the V-carve clearing tool at the clearing depths.
    VcarveFlatMillNoRoom => "geometry.vcarve-flat-mill-no-room", Geometry;
    /// The largest clearing tool that reaches every floor.
    VcarveFlatMillFit => "geometry.vcarve-flat-mill-fit", Geometry;
    /// The V-carve clearing tool reaches only part of the flat depth.
    VcarveFlatMillPartial => "geometry.vcarve-flat-mill-partial-depth", Geometry;
    /// The V-carve clearing tool clears the floor first.
    VcarveFlatMillClears => "operation.vcarve-flat-mill-clears", Operation;
    /// The effective V-carve depth limit.
    VcarveEffectiveDepth => "operation.vcarve-effective-depth", Operation;
    /// A V-carve clearing tool without a flat depth.
    VcarveFlatDepthUnset => "operation.vcarve-flat-depth-unset", Operation;
    /// The medial axis was unavailable: offset paths instead.
    VcarveMedialUnavailable => "geometry.vcarve-medial-unavailable", Geometry;
    /// The tool's profile uses offset paths.
    VcarveOffsetPaths => "tool.vcarve-offset-paths", Tool;
    /// The V-bit clears the floor the clearing tool cannot reach.
    VcarveVbitClearsFloor => "operation.vcarve-vbit-clears-floor", Operation;
    /// The depth the V-carve geometry reaches.
    VcarveGeometryDepth => "geometry.vcarve-geometry-depth", Geometry;
    /// The V-bit's passes stay within its stepdown limit.
    VcarvePassDepthLimited => "tool.vcarve-pass-depth-limited", Tool;
    /// The V-carve would need too many rings, on its floor or to the middle of a shape.
    VcarveFloorTooManyRings => "geometry.vcarve-floor-too-many-rings", Geometry;
    /// The V-carve floor path could not be validated.
    VcarveFloorPathInvalid => "geometry.vcarve-floor-path-invalid", Geometry;
    /// The V-carve floor cusp tolerance is not positive.
    VcarveFloorCuspInvalid => "operation.vcarve-floor-cusp-invalid", Operation;
    /// The floor cusp with this V-bit needs a stepover below the limit.
    VcarveFloorCuspStep => "tool.vcarve-floor-cusp-step", Tool;
    /// A narrow-angle V-bit needs a floor stepover below the limit.
    VcarveNarrowVbitStep => "tool.vcarve-narrow-vbit-step", Tool;
    /// The V-carve pass depth is not a positive number.
    VcarvePassDepthInvalid => "operation.vcarve-pass-depth-invalid", Operation;
    /// The V-carve would need too many roughing levels.
    VcarveTooManyRoughLevels => "operation.vcarve-too-many-rough-levels", Operation;
    /// The machine's travel is not known: moves between cuts are not checked against it.
    TravelUnknown => "machine.travel-unknown", Machine;
    /// The holder diameter or the tool's stick-out is not known.
    HolderUnknown => "tool.holder-unknown", Tool;
    /// The tool sticks out less than it cuts deep: the holder would reach the stock.
    HolderReach => "tool.holder-reach", Tool;
    /// A clamp with an invalid position or dimensions. Value `clamp`: the clamp's 1-based number, as the sentence says it.
    ClampInvalid => "stock.clamp-invalid", Stock;
    /// The tool, shank or holder would hit a clamp. Value `clamp`: the clamp's 1-based number, as the sentence says it.
    ClampCollision => "stock.clamp-collision", Stock;
    /// A move outside the machine's X/Y travel.
    OutsideTravel => "machine.outside-travel", Machine;
    /// A move outside the machine's Z travel.
    OutsideZTravel => "machine.outside-z-travel", Machine;
    /// The stock thickness plus safe Z needs more Z travel than the machine has.
    SafeZBeyondTravel => "machine.safe-z-beyond-travel", Machine;
    /// The safe Z is below the stock top.
    SafeZBelowStock => "stock.safe-z-below-top", Stock;
    /// Job accuracy out of range.
    JobAccuracy => "general.job-accuracy", General;
    /// A curve too coarse or fine for it.
    CurveAccuracy => "geometry.curve-accuracy", Geometry;

    /// Outlines drawn twice in the same place: cut once.
    DoubleOutline => "geometry.double-outline", Geometry;
    /// An outline almost on top of another one: the shape is the thin ring between them.
    NearDoubleOutline => "geometry.near-double-outline", Geometry;
    /// Corners too sharp for a corner relief: they go without one.
    CornerReliefTooSharp => "geometry.corner-relief-too-sharp", Geometry;
    /// Corners beside a wall too short or too thin for a T-bone in it: they go without one.
    CornerReliefNoRoom => "geometry.corner-relief-no-room", Geometry;
    /// A V-bit or engraving bit with a tip radius: with a flat point the walls come out wider.
    FlatPointWider => "tool.flat-point-wider", Tool;
    /// Parts of an adaptive pocket too narrow for an opening of loops: cut in the full width of the tool.
    AdaptiveNarrow => "geometry.adaptive-narrow", Geometry;

    /// A fault in the generator (an `internal:` message): report it with the project.
    Internal => "internal.fault", Internal;
}

/// The unit of a [`Value`]. Lengths are always millimetres, whatever the output units: the presentation converts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Mm,
    MmPerMin,
    Degrees,
    Seconds,
    Count,
}

impl Unit {
    pub const fn id(self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::MmPerMin => "mm/min",
            Unit::Degrees => "deg",
            Unit::Seconds => "s",
            Unit::Count => "count",
        }
    }
}

/// One named number a diagnostic is about (`depth`, `stock`, `limit`…), unrounded, in its [`Unit`]. A count that names something
/// (`clamp`) is the number the sentence shows (1-based), not an index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub name: &'static str,
    pub value: f64,
    pub unit: Unit,
}

/// A post package file and line a diagnostic points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostRef {
    pub file: String,
    /// 1-based, when known.
    pub line: Option<usize>,
}

/// Where a diagnostic happened and what it is about, beyond its operation. Every field is optional: a note says what it knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Context {
    /// The operation's stable id, as in the project (survives reordering, unlike `Note::op`).
    pub operation: Option<OperationId>,
    /// The setting to change: the row of the operation's card (`opkind::Setting`).
    pub setting: Option<Setting>,
    /// The operation's tool it is about.
    pub role: Option<ToolRole>,
    /// That tool's library id.
    pub tool: Option<String>,
    /// The shapes involved (ids of the cutting view: `ids::EXPANDED_ID` and above are copies made by `expand`).
    pub shapes: Vec<ObjectId>,
    /// A place, mm, stock coordinates (x, y from the work origin of the stock, z up from its top).
    pub at: Option<[f64; 3]>,
    /// A 1-based line of the G-code text as it is now: `Output::insert_lines` moves it with its line, and the number the sentence
    /// quotes with it.
    pub line: Option<usize>,
    /// An index into `Output.program.events`.
    pub event: Option<usize>,
    /// The numbers the sentence quotes, unrounded, or counts it stands for (a hazard's `lines`: every line with it, where the
    /// sentence names the first and how many more).
    pub values: Vec<Value>,
    /// The post package file it comes from.
    pub post: Option<PostRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub level: NoteLevel,
    /// The operation's position, as in `Move::op` and `checks::Finding::op`; `None` for the job as a whole.
    pub op: Option<usize>,
    pub code: NoteCode,
    /// The sentence, translated, as the generator writes it (sign and operation prefix included).
    pub text: String,
    /// The rest of what is known; boxed so a note without it stays small.
    pub ctx: Option<Box<Context>>,
}

/// What would resolve a diagnostic, derived from its code and context: where the workspace takes the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Remedy {
    /// Change this setting of the operation.
    Setting { op: Option<usize>, setting: Setting },
    /// Choose or edit the tool in this role of the operation.
    Tool { op: Option<usize>, role: ToolRole },
    /// Edit the shapes (or attach some to the operation).
    Shapes { op: Option<usize> },
    /// Change the stock.
    Stock,
    /// Change the machine (its work area, limits, post).
    Machine,
    /// Change the post or its properties.
    Post,
    /// Report it: the generator is at fault.
    Report,
    /// Read the sentence: nothing specific to change.
    None,
}

impl Note {
    pub fn new(level: NoteLevel, code: NoteCode, text: impl Into<String>) -> Self {
        Note {
            level,
            op: None,
            code,
            text: text.into(),
            ctx: None,
        }
    }
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(NoteLevel::Info, NoteCode::Other, text)
    }
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(NoteLevel::Warning, NoteCode::Other, text)
    }
    /// The failure a generation stops with (`GenError::Failed`).
    pub fn error(code: NoteCode, text: impl Into<String>) -> Self {
        Self::new(NoteLevel::Error, code, text)
    }
    pub fn code(mut self, code: NoteCode) -> Self {
        self.code = code;
        self
    }
    pub fn op(mut self, k: usize) -> Self {
        self.op = Some(k);
        self
    }
    fn ctx_mut(&mut self) -> &mut Context {
        self.ctx.get_or_insert_with(Default::default)
    }
    pub fn operation(mut self, id: OperationId) -> Self {
        self.ctx_mut().operation = Some(id);
        self
    }
    pub fn setting(mut self, s: Setting) -> Self {
        self.ctx_mut().setting = Some(s);
        self
    }
    /// The operation's tool in `role`, and its library id when known.
    pub fn tool(mut self, role: ToolRole, id: Option<&str>) -> Self {
        let c = self.ctx_mut();
        c.role = Some(role);
        c.tool = id.map(str::to_string);
        self
    }
    pub fn shape(mut self, id: ObjectId) -> Self {
        self.ctx_mut().shapes.push(id);
        self
    }
    pub fn at(mut self, p: [f64; 3]) -> Self {
        self.ctx_mut().at = Some(p);
        self
    }
    pub fn line(mut self, n: usize) -> Self {
        self.ctx_mut().line = Some(n);
        self
    }
    pub fn event(mut self, i: usize) -> Self {
        self.ctx_mut().event = Some(i);
        self
    }
    pub fn value(mut self, name: &'static str, value: f64, unit: Unit) -> Self {
        self.ctx_mut().values.push(Value { name, value, unit });
        self
    }
    pub fn post_file(mut self, file: impl Into<String>, line: Option<usize>) -> Self {
        self.ctx_mut().post = Some(PostRef {
            file: file.into(),
            line,
        });
        self
    }
    /// Fills in the operation (position and id) when the note does not name one yet: what the pipeline knows about the operation
    /// whose stage produced it.
    pub fn for_op(mut self, k: usize, id: OperationId) -> Self {
        if self.op.is_none() {
            self.op = Some(k);
        }
        if self.op == Some(k) && self.ctx.as_ref().and_then(|c| c.operation).is_none() {
            self.ctx_mut().operation = Some(id);
        }
        self
    }

    /// The context, empty when the note has none.
    pub fn context(&self) -> &Context {
        static EMPTY: std::sync::OnceLock<Context> = std::sync::OnceLock::new();
        self.ctx
            .as_deref()
            .unwrap_or_else(|| EMPTY.get_or_init(Context::default))
    }

    /// What would resolve it: the setting or tool when the note names one, else where its category says.
    pub fn remedy(&self) -> Remedy {
        let c = self.context();
        if let Some(setting) = c.setting {
            return Remedy::Setting {
                op: self.op,
                setting,
            };
        }
        // the stock and the machine are fixed where they are edited, whichever tool met them (a clamp, the travel)
        match self.code.category() {
            Category::Stock => return Remedy::Stock,
            Category::Machine => return Remedy::Machine,
            _ => {}
        }
        if let Some(role) = c.role {
            return Remedy::Tool { op: self.op, role };
        }
        match self.code {
            NoteCode::NoShapes | NoteCode::LinkedShape => Remedy::Shapes { op: self.op },
            // a kind no strategy of this version serves: nothing in the project fixes it
            NoteCode::UnknownKind => Remedy::Report,
            // the machine's own start and end code holds the moves
            NoteCode::UncheckedMachineMoves => Remedy::Machine,
            // a relief or picture card has no shapes row: the model or picture is imported from the File menu
            NoteCode::ReliefNoModel | NoteCode::PhotoNoPicture => Remedy::None,
            _ => match self.code.category() {
                Category::Geometry => Remedy::Shapes { op: self.op },
                // a tool's own value, its role not named: the operation's main tool
                Category::Tool if self.op.is_some() => Remedy::Tool {
                    op: self.op,
                    role: ToolRole::Main,
                },
                // the read-back judges the post's text: the post (or its properties) wrote it
                Category::Post | Category::Verification => Remedy::Post,
                Category::Internal => Remedy::Report,
                Category::Operation if self.op.is_some() => Remedy::Shapes { op: self.op },
                _ => Remedy::None,
            },
        }
    }

    /// A note of operation `k` as the strategies write it (`{pre}…`, `⚠ {pre}…`): they write one sentence per finding and sign a
    /// warning with `⚠ `, so the level is the sign this program's own sentence starts with. The two notes the program acts on are
    /// told apart by building the same sentence.
    pub fn of_op(k: usize, text: String) -> Self {
        let pre = format!("Op {}: ", k + 1);
        let code = if text == no_shapes_note(k) {
            NoteCode::NoShapes
        } else if text == depth_note(&pre) {
            NoteCode::DepthExceedsStock
        } else {
            NoteCode::Other
        };
        Self::signed(text).code(code).op(k)
    }

    /// A note from the post or the read-back checker, which write sentences only: a warning when it carries the `⚠ ` sign.
    pub fn signed(text: String) -> Self {
        if text.starts_with('⚠') {
            Self::warning(text)
        } else {
            Self::info(text)
        }
    }

    /// The text without the `⚠ ` sign and the `Op 3: ` prefix (the GUI names the operation itself).
    pub fn plain(&self) -> &str {
        let t = self.text.strip_prefix("⚠ ").unwrap_or(&self.text);
        match self.op {
            Some(k) => t.strip_prefix(&format!("Op {}: ", k + 1)).unwrap_or(t),
            None => t,
        }
    }

    /// The text as a sentence of its own, naming its operation once: what a list of the whole job says.
    pub fn sentence(&self) -> String {
        let plain = self.plain();
        let Some(k) = self.op else {
            return plain.to_string();
        };
        let named = |rest: &str| tr_f("Operation {n}: {rest}", &[("n", &(k + 1)), ("rest", &rest)]);
        if plain.starts_with(named("").trim_end()) {
            plain.to_string()
        } else {
            named(plain)
        }
    }
}

impl std::ops::Deref for Note {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Value", 3)?;
        st.serialize_field("name", self.name)?;
        st.serialize_field("value", &self.value)?;
        st.serialize_field("unit", self.unit.id())?;
        st.end()
    }
}

/// The serialized form external consumers read: stable ids, never the translated text alone. `setting` is the `opkind::Setting`
/// name, pinned by `tests/diagnostics.rs`.
/// Every field is always written: context fields without a value are `null` (or `[]`); `op` is 1-based like the text, and `text`
/// is the sentence without its `⚠ ` sign and `Op 3: ` prefix ([`Note::plain`]).
impl Serialize for Note {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let c = self.context();
        let mut st = s.serialize_struct("Diagnostic", 16)?;
        st.serialize_field("code", self.code.id())?;
        st.serialize_field("category", self.code.category().id())?;
        st.serialize_field("level", self.level.id())?;
        st.serialize_field("op", &self.op.map(|k| k + 1))?;
        st.serialize_field("operation", &c.operation)?;
        st.serialize_field("setting", &c.setting.map(Setting::name))?;
        st.serialize_field(
            "role",
            &c.role.map(|r| match r {
                ToolRole::Main => "main",
                ToolRole::Second => "second",
                ToolRole::Detail => "detail",
            }),
        )?;
        st.serialize_field("tool", &c.tool)?;
        st.serialize_field("shapes", &c.shapes)?;
        st.serialize_field("at", &c.at)?;
        st.serialize_field("line", &c.line)?;
        st.serialize_field("event", &c.event)?;
        st.serialize_field("values", &c.values)?;
        st.serialize_field("post_file", &c.post.as_ref().map(|p| p.file.as_str()))?;
        st.serialize_field("post_line", &c.post.as_ref().and_then(|p| p.line))?;
        st.serialize_field("text", &crate::unit_text::plain(self.plain()))?;
        st.end()
    }
}

/// The note for an operation without shapes.
pub fn no_shapes_note(k: usize) -> String {
    tr_f("Op {n} has no shapes.", &[("n", &(k + 1))])
}

/// The note for an operation deeper than the stock (`pre` is `Op 3: `).
pub fn depth_note(pre: &str) -> String {
    tr_f("⚠ {pre}depth exceeds stock thickness.", &[("pre", &pre)])
}

#[cfg(test)]
mod tests;

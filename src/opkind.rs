//! Operation kinds, and the settings table the operation cards ask.
//!
//! [`OpKind`] is the type of an operation (`OpParams.kind`). It reads and writes the same strings as the projects always held (JSON key
//! `type`), and refuses an unknown one with a message that names it.
//!
//! [`Setting`] has one variant per row (or field of a row) an operation card shows. The card in `gui/src/panels/project.rs` keeps its
//! hand-written layout, but asks this table whether a row is on the card ([`shows`], [`visible`]), why it is greyed out ([`why_off`]),
//! what its value may be ([`range`]), what it is when not set ([`default`]), whether it hides behind *Advanced options* ([`group`],
//! [`folded`]), which section of the inspector it sits in ([`section`]) and what a change makes follow ([`on_change`]). The GUI holds
//! no rule of its own about which kind shows what:
//! `gui/src/panels/` compares no kind (`tests/opkind_cards.rs` checks both that and the table against `tests/data/op_card_rows.json`,
//! the rows the card drew before the table existed). [`Setting::fields`] and [`WIRE_KEYS`] say which key of the project file a setting
//! holds and who owns each key; [`Setting::spec`] is the setting as a typed field of `crate::settings` (Ext 7a, metadata only).
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::i18n::{n_, tr_dyn};
use crate::model::{CustomFeeds, OpParams, Tool};

pub mod depth;
pub mod edit;
mod fields;
mod section;
pub use fields::{KeyClass, NoSpec, WireKey, WIRE_KEYS};
pub use section::{section, section_on, Section};

/// The type of an operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OpKind {
    /// Profile, cutting outside the shape.
    #[default]
    Outside,
    /// Profile, cutting inside the shape.
    Inside,
    /// Profile, cutting on the line.
    Online,
    Pocket,
    VCarve,
    Drill,
    /// Bores a circle to size with a cutter smaller than the hole: a helix down, then rings out to the wall.
    Bore,
    /// Breaks the edge of a shape with a cone tool: the profile of the edge, offset away from the material and deeper where there
    /// is room (`toolpath::strategy::chamfer`).
    Chamfer,
    /// The pocket of an inlay.
    Inlay,
    /// The plug of an inlay.
    Plug,
    /// 3D relief from a model.
    Relief,
    /// Photo V-carve from a picture.
    Photo,
    /// A pen.
    Draw,
    /// Follows a path at a depth that changes along it, optionally weaving a pattern (`crate::flute`).
    Flute,
}

impl OpKind {
    /// Every kind, in the order of the lists the user sees.
    pub const ALL: [OpKind; 14] = [
        OpKind::Outside,
        OpKind::Inside,
        OpKind::Online,
        OpKind::Pocket,
        OpKind::VCarve,
        OpKind::Flute,
        OpKind::Drill,
        OpKind::Bore,
        OpKind::Chamfer,
        OpKind::Inlay,
        OpKind::Plug,
        OpKind::Relief,
        OpKind::Photo,
        OpKind::Draw,
    ];

    /// The string projects store (`"outside"`, `"vcarve"`, …).
    pub const fn as_str(self) -> &'static str {
        match self {
            OpKind::Outside => "outside",
            OpKind::Inside => "inside",
            OpKind::Online => "online",
            OpKind::Pocket => "pocket",
            OpKind::VCarve => "vcarve",
            OpKind::Drill => "drill",
            OpKind::Bore => "bore",
            OpKind::Chamfer => "chamfer",
            OpKind::Inlay => "inlay",
            OpKind::Plug => "plug",
            OpKind::Relief => "relief",
            OpKind::Photo => "photo",
            OpKind::Draw => "draw",
            OpKind::Flute => "flute",
        }
    }

    /// The kind a stored string names; `None` for a string that names none.
    pub fn parse(s: &str) -> Option<OpKind> {
        OpKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// The untranslated name of the kind (a key for `tr`): "Profile outside", "Pocket", …
    pub const fn name_key(self) -> &'static str {
        match self {
            OpKind::Outside => n_("Profile outside"),
            OpKind::Inside => n_("Profile inside"),
            OpKind::Online => n_("On line"),
            OpKind::Pocket => n_("Pocket"),
            OpKind::VCarve => n_("V-carve"),
            OpKind::Drill => n_("Drill"),
            OpKind::Bore => n_("Bore (helical)"),
            OpKind::Chamfer => n_("Chamfer"),
            OpKind::Inlay => n_("Inlay pocket"),
            OpKind::Plug => n_("Inlay plug"),
            OpKind::Relief => n_("3D relief"),
            OpKind::Photo => n_("Photo V-carve"),
            OpKind::Draw => n_("Draw (pen)"),
            OpKind::Flute => n_("Stroke carving"),
        }
    }

    /// The name of the kind, translated ("Pocket").
    pub fn label(self) -> String {
        tr_dyn(self.name_key())
    }

    /// The short name in the card's Type box, untranslated: a profile shows only its side ("Outside", "Inside", "On").
    pub const fn type_key(self) -> &'static str {
        match self {
            OpKind::Outside => n_("Outside"),
            OpKind::Inside => n_("Inside"),
            OpKind::Online => n_("On"),
            k => k.name_key(),
        }
    }

    /// One of the three profiles (outside, inside, on the line).
    pub const fn is_profile(self) -> bool {
        matches!(self, OpKind::Outside | OpKind::Inside | OpKind::Online)
    }

    /// The kinds the card's Type box offers for this one: the three profiles for a profile, else only itself.
    pub fn choices(self) -> &'static [OpKind] {
        const PROFILES: [OpKind; 3] = [OpKind::Outside, OpKind::Inside, OpKind::Online];
        match self {
            OpKind::Outside | OpKind::Inside | OpKind::Online => &PROFILES,
            k => std::slice::from_ref(match k {
                OpKind::Pocket => &OpKind::Pocket,
                OpKind::VCarve => &OpKind::VCarve,
                OpKind::Drill => &OpKind::Drill,
                OpKind::Bore => &OpKind::Bore,
                OpKind::Chamfer => &OpKind::Chamfer,
                OpKind::Inlay => &OpKind::Inlay,
                OpKind::Plug => &OpKind::Plug,
                OpKind::Relief => &OpKind::Relief,
                OpKind::Photo => &OpKind::Photo,
                OpKind::Flute => &OpKind::Flute,
                _ => &OpKind::Draw,
            }),
        }
    }

    /// Takes an open shape as it is: a profile on the line, a flute and a pen follow the line, and a drill drills its points and
    /// reports any other open shape itself. Every other kind skips open shapes, and the drawing check says so.
    pub const fn takes_open_shapes(self) -> bool {
        matches!(
            self,
            OpKind::Online | OpKind::Drill | OpKind::Flute | OpKind::Draw
        )
    }

    /// Cuts a model or a picture (3D relief, photo V-carve) rather than shapes of the drawing.
    pub const fn cuts_model(self) -> bool {
        matches!(self, OpKind::Relief | OpKind::Photo)
    }

    /// A pen on paper rather than a cutter in the stock.
    pub const fn is_pen(self) -> bool {
        matches!(self, OpKind::Draw)
    }

    /// A photo V-carve.
    pub const fn is_photo(self) -> bool {
        matches!(self, OpKind::Photo)
    }

    /// A 3D relief.
    pub const fn is_relief(self) -> bool {
        matches!(self, OpKind::Relief)
    }

    /// Whether `tool` may be the operation's (main) tool: a pen for Draw and only there; a V-bit, engraving bit or tapered ball nose
    /// for a photo V-carve and a Chamfer (only the flank of a cone cuts the chamfer); a flat or bull nose end mill for Bore.
    pub fn tool_fits(self, tool: &Tool) -> bool {
        match self {
            OpKind::Draw => tool.shape == "pen",
            OpKind::Photo | OpKind::Chamfer => {
                matches!(tool.shape.as_str(), "vbit" | "engrave" | "taper")
            }
            // the hole comes out to size only with a cutter that is its full diameter at the tip
            OpKind::Bore => matches!(tool.shape.as_str(), "flat" | "bull"),
            _ => tool.shape != "pen",
        }
    }

    /// The depth per pass comes from the second tool (the flat end mill that clears and cuts out an inlay, or roughs a relief).
    pub const fn pass_from_tool2(self) -> bool {
        matches!(self, OpKind::Inlay | OpKind::Plug | OpKind::Relief)
    }

    /// What the card counts under the depth row: passes, or a drill's pecks; `None` when it shows no count (a V-carve's passes
    /// depend on the shape).
    pub const fn pass_count(self) -> Option<PassCount> {
        match self {
            OpKind::VCarve => None,
            OpKind::Drill => Some(PassCount::Pecks),
            _ => Some(PassCount::Passes),
        }
    }

    /// A material suggestion also sets the depth per pass (not a drill's peck, an inlay's, which is its second tool's, or a photo's:
    /// it has none).
    pub const fn suggestion_sets_pass(self) -> bool {
        !matches!(
            self,
            OpKind::Drill | OpKind::Inlay | OpKind::Plug | OpKind::Photo
        )
    }

    /// Which body the card draws for this kind.
    pub const fn card(self) -> Card {
        match self {
            OpKind::Photo => Card::Picture,
            OpKind::Relief => Card::Relief,
            OpKind::Flute => Card::Flute,
            _ => Card::Cut,
        }
    }
}

impl fmt::Display for OpKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for OpKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for OpKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        OpKind::parse(&s).ok_or_else(|| serde::de::Error::custom(unknown_type(&s)))
    }
}

/// "unknown type "foo"", the error a stored kind that names nothing gives.
pub fn unknown_type(s: &str) -> String {
    format!("unknown type {s:?}")
}

/// The first operation of a project file whose `type` names no kind: its number (1 = the first) and the string. Read on its own (the
/// rest of the file is skipped), so a project that fails to load can say which operation is at fault.
pub fn first_unknown_type(json: &str) -> Option<(usize, String)> {
    use serde::de::IgnoredAny;
    #[derive(Deserialize)]
    struct File {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        #[serde(default)]
        ops: Vec<Op>,
    }
    #[derive(Deserialize)]
    struct Op {
        #[serde(default)]
        p: Option<P>,
        #[serde(flatten)]
        _rest: std::collections::BTreeMap<String, IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct P {
        #[serde(rename = "type", default)]
        kind: Option<serde_json::Value>,
        #[serde(flatten)]
        _rest: std::collections::BTreeMap<String, IgnoredAny>,
    }
    let f: File = serde_json::from_str(json).ok()?;
    f.data.ops.iter().enumerate().find_map(|(i, o)| {
        let v = o.p.as_ref()?.kind.as_ref()?;
        let s = v.as_str().map_or_else(|| v.to_string(), str::to_string);
        OpKind::parse(&s).is_none().then_some((i + 1, s))
    })
}

/// The 1-based number of the first operation in a project file's text that has no `type`, if any. A missing type is refused like
/// an unknown one: it used to be read as an outside profile, which cuts something the file never asked for.
pub fn first_missing_type(json: &str) -> Option<usize> {
    use serde::de::IgnoredAny;
    #[derive(Deserialize)]
    struct File {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        #[serde(default)]
        ops: Vec<Op>,
    }
    #[derive(Deserialize)]
    struct Op {
        #[serde(default)]
        p: Option<P>,
        #[serde(flatten)]
        _rest: std::collections::BTreeMap<String, IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct P {
        #[serde(rename = "type", default)]
        kind: Option<IgnoredAny>,
        #[serde(flatten)]
        _rest: std::collections::BTreeMap<String, IgnoredAny>,
    }
    let f: File = serde_json::from_str(json).ok()?;
    f.data
        .ops
        .iter()
        .position(|o| o.p.as_ref().is_none_or(|p| p.kind.is_none()))
        .map(|i| i + 1)
}

/// What the depth row counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassCount {
    Passes,
    Pecks,
}

/// The body of an operation card: the picture of a photo V-carve, the two steps of a relief, the depth profile and pattern of a flute,
/// or the rows of a cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    Picture,
    Relief,
    Flute,
    Cut,
}

/// One row of an operation card, or a field within one. Rows are listed in [`Setting::ROWS`]; the rest are fields with a range or a
/// default of their own inside a row (the helix's circle and angle, the tabs' count, width and height, the hatch's angle and spacing).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Setting {
    /// The operation's shapes (count and the *Edit shapes…* menu).
    Shapes,
    /// The layers whose shapes the operation also cuts (`OpParams.layers`); on the card once it has one.
    Layers,
    /// The preset the operation was made from, and whether it still matches.
    Preset,
    /// Cut direction (climb or conventional).
    Dir,
    /// The main tool (the finishing tool of a relief).
    Tool,
    /// Ramp in.
    Ramp,
    /// Rest machining: the smaller flat cutter of a pocket's corners, the detail ball nose of a relief.
    Rest,
    /// Corner relief: round, dogbone or T-bone (`OpParams.corners`).
    Corners,
    /// The finishing pass of a profile or pocket and the stock it leaves on the walls (`w_leave`).
    WallLeave,
    /// How deep each step of the finishing pass goes (`f_pass`).
    FinishPass,
    /// Total depth (*Pen down* for Draw).
    Depth,
    /// Depth per pass (*Peck* for a drill).
    PassDepth,
    /// Bore: the steepest angle of the helix down (`OpParams.helix_a`).
    BoreAngle,
    /// Chamfer: the side of the shape it breaks, outside or inside (`OpParams.side`).
    ChamferSide,
    /// Chamfer: how much deeper the tip goes than the chamfer, or automatic (`OpParams.overrun`).
    Overrun,
    /// Draw: pen up height.
    Lift,
    /// Draw: how many times the drawing is gone over.
    Repeat,
    /// Draw: rest after pen down (s).
    Dwell,
    /// Draw: join gaps under this length.
    Join,
    /// Draw: fill closed shapes with lines.
    Hatch,
    /// Draw: the fill's angle, spacing, cross-hatch and outline.
    HatchLines,
    /// The second tool: an inlay's flat end mill, a V-carve's clearing tool, a relief's roughing tool.
    Tool2,
    /// Inlay plug: the room under it, between its top and the pocket's floor.
    Fit,
    /// Inlay plug: cut from a separate piece.
    Piece,
    /// Inlay plug: the separate piece's size, zero and material.
    PieceStock,
    /// V-carve: the flat floor's depth.
    Flat,
    /// V-carve: the clearing tool's pass depth.
    FlatPass,
    /// V-carve: the wall stock the clearing tool leaves.
    FlatStock,
    /// V-carve: maximum floor cusp height for sharp V-bit floor clearing.
    FlatCusp,
    /// Inlay pocket and plug: the V-bit's pass depth.
    VbitPass,
    /// Holding tabs.
    Tabs,
    /// The tabs' placement, count, width and height.
    TabLayout,
    /// Helical entry.
    Helix,
    /// Pocket clearing: rings, adaptive or trochoidal.
    Clearing,
    /// Adaptive clearing's stepover.
    Adaptive,
    /// Trochoidal clearing's step.
    Trochoidal,
    /// Slow down in tight corners.
    CornerSlow,
    /// Lead-in / out arc.
    Lead,
    /// Air cut.
    Air,
    /// Pause afterwards.
    Pause,
    /// Custom feeds and speeds (of the finishing step of a relief).
    Custom,
    /// Custom feeds and speeds of a relief's roughing step.
    Custom2,
    /// Relief: the roughing step on or off.
    Rough,
    /// Relief: roughing stepover.
    RoughStepover,
    /// Relief: stock left for the finishing step.
    RoughLeave,
    /// Relief: the finishing step on or off.
    Finish,
    /// Relief: finishing stepover; photo V-carve: line spacing.
    FinishStepover,
    /// Relief and photo V-carve: the direction of the lines.
    FinishLines,
    /// Relief: the detail tool's stepover.
    DetailStepover,
    /// Flute: how the depth changes along the path (constant, ramp, taper in and out).
    FluteProfile,
    /// Flute: the pattern woven over the path (rise and sideways waves).
    FlutePattern,
    /// Field of [`Setting::Helix`]: the circle, % of the tool diameter.
    HelixCircle,
    /// Field of [`Setting::Helix`]: the steepest angle, degrees.
    HelixAngle,
    /// Field of [`Setting::TabLayout`]: number of tabs.
    TabCount,
    /// Field of [`Setting::TabLayout`]: tab width.
    TabWidth,
    /// Field of [`Setting::TabLayout`]: tab height.
    TabHeight,
    /// Field of [`Setting::HatchLines`]: angle, degrees.
    HatchAngle,
    /// Field of [`Setting::HatchLines`]: line spacing.
    HatchGap,
    /// Cut all the way through the stock: depth follows stock thickness + optional offset.
    CutThrough,
    /// Field of [`Setting::CutThrough`]: optional offset added to stock thickness (positive cuts deeper, negative leaves an onion skin).
    ThroughOffset,
}

impl Setting {
    /// The rows of a card (every setting but the fields within a row).
    pub const ROWS: [Setting; 52] = [
        Setting::Shapes,
        Setting::Layers,
        Setting::Preset,
        Setting::Dir,
        Setting::Tool,
        Setting::Ramp,
        Setting::Rest,
        Setting::Corners,
        Setting::WallLeave,
        Setting::FinishPass,
        Setting::CutThrough,
        Setting::Depth,
        Setting::PassDepth,
        Setting::BoreAngle,
        Setting::ChamferSide,
        Setting::Overrun,
        Setting::Lift,
        Setting::Repeat,
        Setting::Dwell,
        Setting::Join,
        Setting::Hatch,
        Setting::HatchLines,
        Setting::Tool2,
        Setting::Fit,
        Setting::Piece,
        Setting::PieceStock,
        Setting::Flat,
        Setting::FlatPass,
        Setting::FlatStock,
        Setting::FlatCusp,
        Setting::VbitPass,
        Setting::Tabs,
        Setting::TabLayout,
        Setting::Helix,
        Setting::Clearing,
        Setting::Adaptive,
        Setting::Trochoidal,
        Setting::CornerSlow,
        Setting::Lead,
        Setting::Air,
        Setting::Pause,
        Setting::Custom,
        Setting::Custom2,
        Setting::Rough,
        Setting::RoughStepover,
        Setting::RoughLeave,
        Setting::Finish,
        Setting::FinishStepover,
        Setting::FinishLines,
        Setting::DetailStepover,
        Setting::FluteProfile,
        Setting::FlutePattern,
    ];

    /// The name the rows fixture uses (the variant's name).
    pub fn name(self) -> String {
        format!("{self:?}")
    }

    /// The setting a fixture name names.
    pub fn from_name(s: &str) -> Option<Setting> {
        Setting::ROWS.into_iter().find(|r| r.name() == s)
    }

    /// The row a field sits in (a row is its own).
    pub const fn row(self) -> Setting {
        match self {
            Setting::HelixCircle | Setting::HelixAngle => Setting::Helix,
            Setting::TabCount | Setting::TabWidth | Setting::TabHeight => Setting::TabLayout,
            Setting::HatchAngle | Setting::HatchGap => Setting::HatchLines,
            Setting::ThroughOffset => Setting::CutThrough,
            s => s,
        }
    }
}

/// Where a row sits: always on the card, or behind *Advanced options* (unless it is on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Basic,
    Advanced,
}

use OpKind as K;
use Setting as S;

/// Kinds that leave the walls of their own cut: the profiles beside the line and the pocket.
const fn walls(k: OpKind) -> bool {
    matches!(k, K::Outside | K::Inside | K::Pocket)
}

/// Kinds that can cut all the way through the stock, syncing depth to stock thickness + optional offset.
pub const fn supports_through(k: OpKind) -> bool {
    matches!(
        k,
        K::Outside | K::Inside | K::Online | K::Pocket | K::Drill | K::Bore
    )
}

/// Whether the row is on the card of an operation of `kind` with these settings (the tools aside: see [`visible`]).
pub fn shows(kind: OpKind, s: Setting, p: &OpParams) -> bool {
    match s.row() {
        S::Shapes => !kind.cuts_model(),
        S::Layers => !kind.cuts_model() && !p.layers.is_empty(),
        S::Preset => p.preset.is_some(),
        S::Dir | S::Air | S::Pause => true,
        S::CutThrough => supports_through(kind),
        S::Depth => !supports_through(kind) || !p.through,
        S::Tool => !kind.is_relief() || !p.f_off,
        S::Ramp => matches!(
            kind,
            K::Outside | K::Inside | K::Online | K::Pocket | K::Inlay | K::Plug | K::Chamfer
        ),
        S::Rest => kind == K::Pocket || (kind == K::Relief && !p.f_off),
        S::Corners | S::WallLeave | S::Helix | S::CornerSlow => walls(kind),
        S::FinishPass => walls(kind) && p.w_leave.is_some(),
        S::PassDepth => !matches!(kind, K::Draw | K::Photo) && (kind != K::Relief || !p.r_off),
        S::BoreAngle => kind == K::Bore,
        S::ChamferSide | S::Overrun => kind == K::Chamfer,
        S::Lift | S::Repeat | S::Dwell | S::Join | S::Hatch => kind == K::Draw,
        S::HatchLines => kind == K::Draw && p.hatch.is_some(),
        S::Tool2 => {
            matches!(kind, K::Inlay | K::Plug | K::VCarve) || (kind == K::Relief && !p.r_off)
        }
        S::Fit | S::Piece => kind == K::Plug,
        S::PieceStock => kind == K::Plug && p.piece.is_some(),
        S::Flat => kind == K::VCarve,
        S::FlatPass | S::FlatStock => kind == K::VCarve && p.roles().flat_mill().is_some(),
        S::FlatCusp => kind == K::VCarve && p.flat.is_some_and(|v| v > 1e-6),
        S::VbitPass => matches!(kind, K::Inlay | K::Plug),
        S::Tabs => kind.is_profile(),
        S::TabLayout => kind.is_profile() && p.tabs,
        S::Clearing => kind == K::Pocket,
        S::Adaptive => kind == K::Pocket && p.adaptive,
        S::Trochoidal => kind == K::Pocket && p.troch,
        S::Lead => matches!(kind, K::Outside | K::Inside),
        S::Custom => match kind {
            K::Draw => false,
            K::Relief => !p.f_off,
            _ => true,
        },
        S::Custom2 => kind == K::Relief && !p.r_off,
        S::Rough | S::Finish => kind == K::Relief,
        S::RoughStepover | S::RoughLeave => kind == K::Relief && !p.r_off,
        S::FinishStepover | S::FinishLines => kind == K::Photo || (kind == K::Relief && !p.f_off),
        S::DetailStepover => kind == K::Relief && !p.f_off && p.rest.is_some(),
        S::FluteProfile | S::FlutePattern => kind == K::Flute,
        _ => false,
    }
}

/// What the row needs of the tools besides [`shows`]: rest machining a smaller cutter of the main tool's kind (a flat end mill in a
/// pocket, a ball nose in a relief), a finishing pass a flat or ball main tool, the V-carve clearing rows a flat clearing tool with a
/// pass depth, the detail stepover a detail tool that is in the list.
pub fn tools_allow(kind: OpKind, s: Setting, p: &OpParams, tools: &[Tool]) -> bool {
    let find = |id: &str| tools.iter().find(|t| t.id == id);
    let main_shape = find(&p.tool).map(|t| t.shape.as_str());
    match s.row() {
        S::Rest if kind == K::Relief => main_shape == Some("ball"),
        S::Rest => main_shape == Some("flat"),
        S::WallLeave | S::FinishPass => matches!(main_shape, Some("flat" | "ball")),
        S::FlatPass | S::FlatStock => clearing_tool(p, tools).is_some(),
        S::VbitPass => find(&p.tool).is_some_and(|t| t.pd.is_finite() && t.pd > 0.0),
        S::FlatCusp => find(&p.tool).is_some_and(|t| {
            let g = crate::toolpath::ToolGeo::new(t);
            g.cone && g.rt == 0.0
        }),
        S::DetailStepover => {
            main_shape == Some("ball") && p.rest.as_deref().and_then(find).is_some()
        }
        _ => true,
    }
}

/// Whether the row is on the card: [`shows`] and [`tools_allow`].
pub fn visible(kind: OpKind, s: Setting, p: &OpParams, tools: &[Tool]) -> bool {
    shows(kind, s, p) && tools_allow(kind, s, p, tools)
}

/// The flat end mill that clears a V-carve's floor, when it has a pass depth (the V-carve's clearing rows need it).
pub fn clearing_tool<'a>(p: &OpParams, tools: &'a [Tool]) -> Option<&'a Tool> {
    p.roles()
        .flat_mill()
        .and_then(|id| tools.iter().find(|t| t.id == id))
        .filter(|t| t.shape == "flat" && t.pd.is_finite() && t.pd > 0.0)
}

/// Why the row is greyed out, untranslated (a key for `tr`); `None` when it can be changed.
pub fn why_off(kind: OpKind, s: Setting, p: &OpParams) -> Option<&'static str> {
    match s.row() {
        S::Dir if matches!(kind, K::Drill | K::Relief | K::Photo | K::Draw | K::Flute) => Some(n_("This kind of operation has no cut direction")),
        S::Ramp if p.lead.is_some() && matches!(kind, K::Outside | K::Inside) => {
            Some(n_("A lead-in arc already enters the cut gently: turn off Lead-in / out to ramp instead"))
        }
        S::Helix if p.lead.is_some() && kind != K::Pocket => {
            Some(n_("A lead-in arc already enters the cut gently: turn off Lead-in / out for a helical entry"))
        }
        _ => None,
    }
}

/// Where the row sits. A relief's custom feeds are part of its steps; elsewhere they, the entry and clearing options, the air cut and the
/// pause sit behind *Advanced options*.
pub fn group(kind: OpKind, s: Setting) -> Group {
    match s.row() {
        S::Custom | S::Custom2 if kind == K::Relief => Group::Basic,
        S::Helix
        | S::Clearing
        | S::Adaptive
        | S::Trochoidal
        | S::CornerSlow
        | S::Lead
        | S::Air
        | S::Pause
        | S::Custom
        | S::Custom2
        | S::FlatStock
        | S::FlatCusp
        | S::FlutePattern
        | S::Overrun => Group::Advanced,
        _ => Group::Basic,
    }
}

/// Whether an advanced row's option is on (so it shows with *Advanced options* folded too).
pub fn is_on(s: Setting, p: &OpParams) -> bool {
    match s.row() {
        S::Helix => p.helix,
        S::Clearing => p.adaptive || p.troch,
        S::Adaptive => p.adaptive,
        S::Trochoidal => p.troch,
        S::CornerSlow => p.cslow.is_some(),
        S::Lead => p.lead.is_some(),
        S::Air => p.air,
        S::Overrun => p.overrun.is_some(),
        S::Pause => p.pause.is_some(),
        S::Custom | S::Custom2 => p.custom.is_some() || p.custom2.is_some(),
        S::FlatStock => p.vcarve_wall_stock() > 0.0,
        S::FlatCusp => p.vcarve_floor_cusp().is_some(),
        S::FlutePattern => p
            .flute
            .as_ref()
            .is_some_and(|f| f.rise.is_some() || f.side.is_some()),
        _ => false,
    }
}

/// Whether the row shows with *Advanced options* folded: a basic row, or an advanced one that is on. The V-carve wall stock shows only
/// with the options open, even when set (as the card always did; it still counts in [`advanced_on`]).
pub fn folded(kind: OpKind, s: Setting, p: &OpParams) -> bool {
    match group(kind, s) {
        Group::Basic => true,
        Group::Advanced => !matches!(s.row(), S::FlatStock | S::FlatCusp) && is_on(s, p),
    }
}

/// How many advanced options are on, for the *Advanced options (n on)* toggle. Counted over the settings themselves, whatever the
/// kind shows (as the card always did).
pub fn advanced_on(p: &OpParams, tools: &[Tool]) -> usize {
    [
        p.helix,
        p.adaptive || p.troch,
        p.cslow.is_some(),
        p.lead.is_some(),
        p.air,
        p.pause.is_some(),
        p.custom.is_some() || p.custom2.is_some(),
        clearing_tool(p, tools).is_some() && p.vcarve_wall_stock() > 0.0,
        visible(K::VCarve, S::FlatCusp, p, tools) && p.vcarve_floor_cusp().is_some(),
        p.kind == K::Flute && is_on(S::FlutePattern, p),
        p.kind == K::Chamfer && p.overrun.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count()
}

/// The values a row's field may take, in mm, mm/min, %, degrees, seconds or a count. The V-carve clearing pass and
/// the V-bit pass of an inlay are also capped by their tool's own pass depth.
pub fn range(kind: OpKind, s: Setting) -> (f64, f64) {
    match s {
        S::Depth => match kind {
            K::Photo => (0.05, 50.0),
            // a chamfer's width on the top face
            K::Chamfer => (0.05, 50.0),
            K::Draw => (0.0, 20.0),
            _ => (0.01, 1000.0),
        },
        S::ThroughOffset => (-100.0, 100.0),
        S::PassDepth | S::Flat => (0.01, 1000.0),
        S::FlatPass | S::VbitPass => (0.01, f64::INFINITY),
        S::FlatStock => (0.0, 1000.0),
        S::FlatCusp => (0.005, 1.0),
        S::FinishPass => (0.1, 1000.0),
        S::WallLeave | S::Fit => (0.0, 2.0),
        S::Overrun => (0.0, MAX_OVERRUN),
        S::Lift => (0.1, 50.0),
        S::Repeat => (1.0, 20.0),
        S::Dwell => (0.0, 30.0),
        S::Join | S::HatchGap => (0.05, 20.0),
        S::HatchAngle => (-180.0, 180.0),
        S::TabCount => (1.0, 50.0),
        S::TabWidth => (0.5, 100.0),
        S::TabHeight => (0.2, 100.0),
        S::HelixCircle => (20.0, 400.0),
        S::HelixAngle | S::BoreAngle => (0.5, 45.0),
        S::Adaptive => (2.0, 40.0),
        S::Trochoidal => (3.0, 60.0),
        S::CornerSlow => (10.0, 95.0),
        S::Lead => (0.2, 100.0),
        S::RoughLeave => (0.0, 5.0),
        S::FinishStepover if kind == K::Photo => (20.0, 400.0),
        S::RoughStepover | S::FinishStepover | S::DetailStepover => (1.0, 100.0),
        _ => (0.0, f64::INFINITY),
    }
}

/// The value a field has when it is not set, or gets when it is turned on: `None` when it has none of its own (it follows a tool, or
/// it is not a number).
pub fn default(kind: OpKind, s: Setting) -> Option<f64> {
    Some(match s {
        S::ThroughOffset => 0.0,
        S::Lift => 2.0,
        S::Repeat => 1.0,
        S::Dwell => 0.0,
        S::Join => 0.5,
        S::WallLeave => 0.2,
        S::CornerSlow => 60.0,
        S::HelixCircle => 100.0,
        S::HelixAngle | S::BoreAngle => 3.0,
        S::Overrun => AUTO_OVERRUN,
        S::Adaptive => 12.0,
        S::Trochoidal => 20.0,
        S::TabCount => 4.0,
        S::TabWidth => 5.0,
        S::TabHeight => 2.0,
        S::HatchAngle => 45.0,
        S::Fit => 0.3,
        S::RoughLeave => 0.3,
        // with no tool to follow: the pass depth, and the stepovers of a relief's steps
        S::PassDepth => 1.0,
        S::RoughStepover => 40.0,
        S::FinishStepover => {
            if kind == K::Photo {
                100.0
            } else {
                10.0
            }
        }
        _ => return None,
    })
}

/// How much deeper than its chamfer a Chamfer's tip goes when its overrun is automatic, at most (mm).
pub const AUTO_OVERRUN: f64 = 1.0;
/// The most a Chamfer's overrun may be set to (mm).
pub const MAX_OVERRUN: f64 = 2.0;

/// Whether a Chamfer breaks the inside of its shapes (`OpParams.side` is `"inside"`); any other value is the outside.
pub fn chamfer_inside(p: &OpParams) -> bool {
    p.side.as_deref() == Some("inside")
}

/// The radius a lead-in arc gets when it is turned on: the tool's diameter (3 mm without a tool), at least 1 mm.
pub fn default_lead(tool_dia: Option<f64>) -> f64 {
    tool_dia.unwrap_or(3.0).max(1.0)
}

/// The step depth the finishing pass gets when *In steps of* is picked: twice the depth per pass (the operation's, else the tool's,
/// else 1 mm).
pub fn default_finish_step(p: &OpParams, tool_pd: Option<f64>) -> f64 {
    p.pass_depth.or(tool_pd).unwrap_or(1.0) * 2.0
}

/// The label of a row whose words depend on the kind, untranslated (a key for `tr`); `None` for the others (their label is fixed).
pub fn label(kind: OpKind, s: Setting) -> Option<&'static str> {
    Some(match (s, kind) {
        (S::Tool2, K::Relief) => n_("Rough"),
        (S::Tool2, K::VCarve) => n_("Clear with"),
        (S::Tool2, _) => n_("Flat"),
        (S::PassDepth, K::Drill) => n_("Peck"),
        (S::PassDepth, K::Inlay | K::Plug) => n_("Flat pass"),
        (S::PassDepth, _) => n_("Pass"),
        (S::BoreAngle, _) => n_("Helix angle"),
        (S::Depth, K::Chamfer) => n_("Width"),
        (S::ChamferSide, _) => n_("Side"),
        (S::Overrun, _) => n_("Deeper by"),
        (S::Air, K::Draw) => n_("Air run (pen 10 mm above the paper)"),
        (S::Air, _) => n_("Air cut (run without cutting)"),
        _ => return None,
    })
}

/// The tip of a row whose text depends on the kind, untranslated (a key for `tr`); `None` for the others.
pub fn tip(kind: OpKind, s: Setting) -> Option<&'static str> {
    Some(match (s, kind) {
        (S::CutThrough, _) => n_("Cut all the way through the stock: depth follows stock thickness automatically"),
        (S::ThroughOffset, _) => n_("Extra depth past the bottom of the stock (positive cuts deeper, e.g. 0.2 mm; negative leaves material at the bottom)"),
        (S::Ramp, K::Pocket) => n_("Eases the tool down along each ring of the pocket instead of plunging straight down"),
        (S::Ramp, K::Inlay) => n_("Eases the flat end mill down along each ring that clears the pocket floor instead of plunging"),
        (S::Ramp, K::Plug) => n_("Eases the flat end mill down along the cut-out of the plug instead of plunging"),
        (S::Ramp, _) => n_("Eases the tool down along the first pass (not needed with a lead-in arc)"),
        (S::Tool2, K::VCarve) => n_("Flat end mill that roughs the wider areas before the V-bit. It clears to the flat depth wherever it fits."),
        (S::Tool2, K::Inlay) => n_("Flat end mill that clears the pocket floor"),
        (S::Tool2, K::Relief) => n_("Flat end mill that removes the bulk before the finishing pass (leave empty to finish only)"),
        (S::Tool2, _) => n_("Flat end mill that cuts the plug out of the stock"),
        (S::Depth, K::Chamfer) => n_("How far the chamfer reaches in from the edge on the top face. Its depth follows from the bit's angle (the same as the width for a 90° V-bit)"),
        (S::ChamferSide, _) => n_("Outside breaks the edge of a part; inside breaks the edge of a hole, a cut-out or a pocket"),
        (S::Overrun, _) => n_("The tip goes this much deeper than the chamfer and the same distance further from the material, so the flank of the bit cuts the edge cleanly. Off: as deep as the bit, the stock and the shape allow, up to 1 mm. The cut that clears that side should run before the Chamfer"),
        (S::BoreAngle, _) => n_("How steeply the tool spirals down into the hole. A lower angle is gentler on the cutter and takes more turns; one turn never goes down more than the pass depth"),
        (S::PassDepth, K::Drill) => n_("Depth of one peck: the drill goes this deep, lifts to clear the chips and goes in again until the full depth is reached"),
        (S::PassDepth, K::Inlay | K::Plug) => n_("Maximum depth of a single pass of the flat end mill. The V-bit has its own"),
        (S::VbitPass, _) => n_("Maximum depth of a single pass of the V-bit, up to the pass depth of the bit in the tool list. The flat end mill has its own"),
        (S::PassDepth, _) => n_("Maximum depth of a single pass: the cut goes down in passes of this depth until the full depth is reached"),
        (S::Helix, K::Pocket) => n_("Enters the first ring of the pocket in a spiral down instead of ramping along it or plunging: a smoother entry for an end mill that does not cut at its centre. It takes priority over Ramp in on that ring; Ramp in still applies to the rings inside it, and where the spiral does not fit"),
        (S::Helix, _) => n_("Enters the cut in a spiral down on the waste side, next to the start of the path, instead of ramping along it or plunging. It takes priority over Ramp in (which is used where the spiral does not fit) and leaves a round hole in the waste about two tool diameters wide: lower the Circle size, or untick this and use Ramp in, if that material matters"),
        _ => return None,
    })
}

/// Whether the row's value may be cleared back to nothing with a reset button (a V-carve's clearing tool: the V-bit then cuts the
/// floor too).
pub fn can_clear(kind: OpKind, s: Setting) -> bool {
    matches!((s, kind), (S::Tool2, K::VCarve))
}

/// The two tools of the operation each get custom feeds: an inlay's V-bit and flat end mill, a V-carve's V-bit and floor-clearing
/// end mill.
pub fn two_tools(p: &OpParams) -> bool {
    matches!(p.kind, K::Inlay | K::Plug) || p.roles().flat_mill().is_some()
}

/// The follow-up a change of the row makes, after the card has stored the new value:
/// - `Tool2`: a V-carve given a clearing tool gets its flat floor at half the depth right away (so choosing the tool does something);
/// - `Depth`: a relief's depth was typed in, so it stops following the model's height;
/// - `Custom` (turned on or off): the second tool's custom feeds follow (on for two tools, else off);
/// - `Repeat`, `Dwell`, `FlatStock` and a photo's line spacing: a value equal to the default is stored as not set.
pub fn on_change(kind: OpKind, s: Setting, p: &mut OpParams) {
    match s {
        S::Tool2 => {
            if kind == K::VCarve && p.tool2.is_some() && p.flat.is_none() {
                p.flat = Some(p.depth / 2.0);
            }
        }
        S::Depth => {
            if kind == K::Relief {
                p.d_man = true;
            }
        }
        S::ThroughOffset => {
            if p.through_offset.is_some_and(|v| v.abs() < 1e-9) {
                p.through_offset = None;
            }
        }
        S::Custom => {
            p.custom2 = if p.custom.is_some() && two_tools(p) {
                Some(CustomFeeds::default())
            } else {
                None
            };
        }
        S::Repeat => {
            if p.repeat.is_some_and(|n| n <= 1) {
                p.repeat = None;
            }
        }
        S::Dwell => {
            if p.dwell.is_some_and(|v| v <= 0.0) {
                p.dwell = None;
            }
        }
        S::FlatStock => {
            if p.flat_stock.is_some_and(|v| v <= 0.0) {
                p.flat_stock = None;
            }
        }
        S::FlatCusp => {
            if p.flat_cusp.is_some_and(|v| v <= 0.0) {
                p.flat_cusp = None;
            }
        }
        S::FinishStepover
            if kind == K::Photo && p.f_so.is_some_and(|v| (v - 100.0).abs() < 1e-9) =>
        {
            p.f_so = None
        }
        _ => {}
    }
}

/// The settings of a kind's card that can be on it (for some settings), in table order: what a strategy for the kind reads.
pub fn settings(kind: OpKind) -> Vec<Setting> {
    let mut p = crate::shapes::default_op_params("");
    p.kind = kind;
    // every condition switched on, so a row that can show for this kind does
    p.preset = Some(String::new());
    p.f_off = false;
    p.r_off = false;
    p.w_leave = Some(0.2);
    p.hatch = Some(crate::model::Hatch::default());
    p.piece = Some(crate::pieces::default_piece(
        &crate::shapes::blank_project().data.stock,
    ));
    p.flat = Some(1.0);
    p.tool2 = Some(String::new());
    p.tabs = true;
    p.adaptive = true;
    p.troch = true;
    p.rest = Some(String::new());
    p.layers = vec![crate::ids::LayerId::FIRST];
    Setting::ROWS
        .into_iter()
        .filter(|s| *s != S::Preset && shows(kind, *s, &p))
        .collect()
}

/// Whether the depth of the operation follows the model's height (a relief whose depth was not typed in).
pub fn depth_follows_model(p: &OpParams) -> bool {
    p.kind == K::Relief && !p.d_man
}

#[cfg(test)]
mod tests;

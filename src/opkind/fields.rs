//! The operation settings matrix (model plan R2.3, Ext 7a): which key of the project file each [`Setting`] reads and writes
//! ([`Setting::fields`]), who owns every key of `OpParams` ([`WIRE_KEYS`]) and the typed field each setting would be in the
//! shared settings vocabulary ([`Setting::spec`], `crate::settings`).
//!
//! Metadata only: nothing here decides what the card shows or what a strategy cuts. `tests/arch_settings_keys.rs` checks the
//! table against the serde keys of `OpParams` and pins where `multiop::Field`, the change list's labels (`changes`) and the
//! strategies' fallback values still disagree with it.
use crate::i18n::n_;
use crate::settings::{Choice, DefaultValue, FieldKind, FieldSpec, When};

use super::{default, label, range, tip, OpKind, Setting};

/// Who owns a key of an operation's settings in the project file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyClass {
    /// The operation's kind (`type`): the card's Type box, not a [`Setting`].
    Kind,
    /// A value the operation card edits, through the settings whose [`Setting::fields`] name it.
    Setting,
    /// Belongs to the project the operation is in, not to the operation's recipe: a preset never captures, compares or
    /// overwrites it (`op_presets`). Some of these still have a row on the card (pause, preset, layers, a plug's sheet).
    ProjectOwned,
    /// Written as a consequence of another setting, never edited on its own: `dMan`, set when a relief's depth is typed in.
    Derived,
}

/// One key of `OpParams` in the project file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WireKey {
    /// The serde key (`"passD"`, `"tabN"`, …).
    pub key: &'static str,
    pub class: KeyClass,
}

const fn k(key: &'static str) -> WireKey {
    WireKey {
        key,
        class: KeyClass::Setting,
    }
}

const fn project(key: &'static str) -> WireKey {
    WireKey {
        key,
        class: KeyClass::ProjectOwned,
    }
}

const TYPE: WireKey = WireKey {
    key: "type",
    class: KeyClass::Kind,
};
const DIR: WireKey = k("dir");
const DEPTH: WireKey = k("depth");
const RAMP: WireKey = k("ramp");
const TOOL: WireKey = k("tool");
const TABS: WireKey = k("tabs");
const AIR: WireKey = k("air");
const SURF: WireKey = project("surf");
const REST: WireKey = k("rest");
const PASS_D: WireKey = k("passD");
const LEAD_R: WireKey = k("leadR");
const CORNER_SLOW: WireKey = k("cornerSlow");
const CORNERS: WireKey = k("corners");
const TAB_N: WireKey = k("tabN");
const TAB_W: WireKey = k("tabW");
const TAB_H: WireKey = k("tabH");
const TAB_PTS: WireKey = project("tabPts");
const FLAT: WireKey = k("flat");
const FLAT_PASS: WireKey = k("flatPass");
const FLAT_STOCK: WireKey = k("flatStock");
const FLAT_CUSP: WireKey = k("flatCusp");
const V_PASS: WireKey = k("vPass");
const TOOL2: WireKey = k("tool2");
const FIT: WireKey = k("fit");
const SHEET: WireKey = project("sheet");
const D_MAN: WireKey = WireKey {
    key: "dMan",
    class: KeyClass::Derived,
};
const R_OFF: WireKey = k("rOff");
const F_OFF: WireKey = k("fOff");
const R_LEAVE: WireKey = k("rLeave");
const R_SO: WireKey = k("rSo");
const F_SO: WireKey = k("fSo");
const HELIX: WireKey = k("helix");
const HELIX_D: WireKey = k("helixD");
const HELIX_A: WireKey = k("helixA");
const ADAPTIVE: WireKey = k("adaptive");
const ADAPTIVE_SO: WireKey = k("adaptiveSo");
const TROCH: WireKey = k("troch");
const TROCH_SO: WireKey = k("trochSo");
const W_LEAVE: WireKey = k("wLeave");
const F_PASS: WireKey = k("fPass");
const F_DIR: WireKey = k("fDir");
const D_SO: WireKey = k("dSo");
const PAUSE: WireKey = project("pause");
const CUSTOM: WireKey = k("custom");
const CUSTOM2: WireKey = k("custom2");
const LIFT: WireKey = k("lift");
const HATCH: WireKey = k("hatch");
const JOIN: WireKey = k("join");
const REPEAT: WireKey = k("repeat");
const DWELL: WireKey = k("dwell");
const PRESET: WireKey = project("preset");
const LAYERS: WireKey = project("layers");
const FLUTE: WireKey = k("flute");
const SIDE: WireKey = k("side");
const OVERRUN: WireKey = k("overrun");
const THROUGH: WireKey = k("through");
const THROUGH_OFF: WireKey = k("throughOff");

/// Every key of `OpParams` in the project file, in the order of the struct's fields.
pub const WIRE_KEYS: [WireKey; 57] = [
    TYPE,
    DIR,
    DEPTH,
    RAMP,
    TOOL,
    TABS,
    AIR,
    SURF,
    REST,
    PASS_D,
    LEAD_R,
    CORNER_SLOW,
    CORNERS,
    TAB_N,
    TAB_W,
    TAB_H,
    TAB_PTS,
    FLAT,
    FLAT_PASS,
    FLAT_STOCK,
    FLAT_CUSP,
    V_PASS,
    TOOL2,
    FIT,
    SHEET,
    D_MAN,
    R_OFF,
    F_OFF,
    R_LEAVE,
    R_SO,
    F_SO,
    HELIX,
    HELIX_D,
    HELIX_A,
    ADAPTIVE,
    ADAPTIVE_SO,
    TROCH,
    TROCH_SO,
    W_LEAVE,
    F_PASS,
    F_DIR,
    D_SO,
    PAUSE,
    CUSTOM,
    CUSTOM2,
    LIFT,
    HATCH,
    JOIN,
    REPEAT,
    DWELL,
    PRESET,
    LAYERS,
    FLUTE,
    SIDE,
    OVERRUN,
    THROUGH,
    THROUGH_OFF,
];

/// Why a setting has no [`FieldSpec`] yet: what the shared vocabulary (`crate::settings`) or the setting would need first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoSpec {
    /// The row holds several values or a structure (a list, a sub-form, an on/off with a value): its fields are specced, or it
    /// needs a form of its own.
    Composite,
    /// No constant value to start from: it follows the depth, a tool or the pen (`default` gives none).
    NoConstantDefault,
    /// No upper limit of its own: the card caps it by a tool's value, which a static spec cannot hold.
    Unbounded,
}

impl Setting {
    /// Every setting: the rows of a card ([`Setting::ROWS`]), then the fields within a row.
    pub const ALL: [Setting; 60] = {
        let mut all = [Setting::Shapes; 60];
        let mut i = 0;
        while i < Setting::ROWS.len() {
            all[i] = Setting::ROWS[i];
            i += 1;
        }
        let fields = [
            Setting::HelixCircle,
            Setting::HelixAngle,
            Setting::TabCount,
            Setting::TabWidth,
            Setting::TabHeight,
            Setting::HatchAngle,
            Setting::HatchGap,
            Setting::ThroughOffset,
        ];
        let mut j = 0;
        while j < fields.len() {
            all[i + j] = fields[j];
            j += 1;
        }
        all
    };

    /// The keys of the project file this setting reads and writes. A key can belong to more than one setting (the hatch's
    /// on/off and its fields share `hatch`; a Bore's helix angle and a helical entry's share `helixA`). Follow-ups that
    /// [`super::on_change`] writes to other keys are not listed here.
    pub const fn fields(self) -> &'static [WireKey] {
        use Setting as S;
        match self {
            S::Shapes => &[],
            S::Layers => &[LAYERS],
            S::Preset => &[PRESET],
            S::Dir => &[DIR],
            S::Tool => &[TOOL],
            S::Ramp => &[RAMP],
            S::Rest => &[REST],
            S::Corners => &[CORNERS],
            S::WallLeave => &[W_LEAVE],
            S::FinishPass => &[F_PASS],
            S::CutThrough => &[THROUGH],
            S::ThroughOffset => &[THROUGH_OFF],
            S::Depth => &[DEPTH],
            S::PassDepth => &[PASS_D],
            S::BoreAngle | S::HelixAngle => &[HELIX_A],
            S::ChamferSide => &[SIDE],
            S::Overrun => &[OVERRUN],
            S::Lift => &[LIFT],
            S::Repeat => &[REPEAT],
            S::Dwell => &[DWELL],
            S::Join => &[JOIN],
            S::Hatch | S::HatchLines | S::HatchAngle | S::HatchGap => &[HATCH],
            S::Tool2 => &[TOOL2],
            S::Fit => &[FIT],
            S::Sheet | S::SheetStock => &[SHEET],
            S::Flat => &[FLAT],
            S::FlatPass => &[FLAT_PASS],
            S::FlatStock => &[FLAT_STOCK],
            S::FlatCusp => &[FLAT_CUSP],
            S::VbitPass => &[V_PASS],
            S::Tabs => &[TABS],
            S::TabLayout => &[TAB_PTS],
            S::TabCount => &[TAB_N],
            S::TabWidth => &[TAB_W],
            S::TabHeight => &[TAB_H],
            S::Helix => &[HELIX],
            S::HelixCircle => &[HELIX_D],
            S::Clearing => &[ADAPTIVE, TROCH],
            S::Adaptive => &[ADAPTIVE_SO],
            S::Trochoidal => &[TROCH_SO],
            S::CornerSlow => &[CORNER_SLOW],
            S::Lead => &[LEAD_R],
            S::Air => &[AIR],
            S::Pause => &[PAUSE],
            S::Custom => &[CUSTOM],
            S::Custom2 => &[CUSTOM2],
            S::Rough => &[R_OFF],
            S::RoughStepover => &[R_SO],
            S::RoughLeave => &[R_LEAVE],
            S::Finish => &[F_OFF],
            S::FinishStepover => &[F_SO],
            S::FinishLines => &[F_DIR],
            S::DetailStepover => &[D_SO],
            S::FluteProfile | S::FlutePattern => &[FLUTE],
        }
    }

    /// What kind of value the setting holds for an operation of `kind`, with its limits from [`range`]: the control the card and
    /// the multi-operation card draw for it (`gui/src/fields.rs`) and what its setter checks ([`super::edit::set`]). Unlike
    /// [`Setting::spec`] it needs no value to start from, so a setting that follows the depth or a tool has one. A length drags
    /// in steps of 0.25 mm and shows two decimals, as the card always did.
    pub fn field_kind(self, kind: OpKind) -> Result<FieldKind, NoSpec> {
        use Setting as S;
        let (lo, hi) = range(kind, self);
        Ok(match self {
            S::Shapes
            | S::Layers
            | S::Preset
            | S::TabLayout
            | S::HatchLines
            | S::Clearing
            | S::Sheet
            | S::SheetStock
            | S::Pause
            | S::Custom
            | S::Custom2
            | S::FluteProfile
            | S::FlutePattern => return Err(NoSpec::Composite),
            S::HelixCircle
            | S::Adaptive
            | S::Trochoidal
            | S::CornerSlow
            | S::RoughStepover
            | S::FinishStepover
            | S::DetailStepover => FieldKind::Percent { min: lo, max: hi },
            S::Dwell => FieldKind::Seconds { min: lo, max: hi },
            S::Dir => FieldKind::Choice(&DIRS),
            S::Corners => FieldKind::Choice(&CORNER_RELIEFS),
            S::FinishLines => FieldKind::Choice(&LINE_DIRS),
            S::ChamferSide => FieldKind::Choice(&SIDES),
            S::Ramp
            | S::Rough
            | S::Finish
            | S::Tabs
            | S::Helix
            | S::Air
            | S::Hatch
            | S::CutThrough => FieldKind::Bool,
            S::Tool | S::Tool2 | S::Rest => FieldKind::Tool,
            _ if !hi.is_finite() => return Err(NoSpec::Unbounded),
            S::BoreAngle | S::HelixAngle | S::HatchAngle => FieldKind::Angle { min: lo, max: hi },
            S::Repeat | S::TabCount => FieldKind::Count {
                min: lo as i64,
                max: hi as i64,
            },
            _ => FieldKind::Length {
                min: lo,
                max: hi,
                speed: 0.25,
                decimals: 2,
            },
        })
    }

    /// The setting as a typed field of the shared vocabulary, for an operation of `kind`: its [`Setting::field_kind`], the value
    /// to start from from [`default`], the label from [`label`] where it depends on the kind. `Err` says what is missing.
    ///
    /// Whether the row is on the card stays with [`super::shows`] (`when` is always [`When::Always`]); `Rough` and `Finish` are
    /// on when `rOff`/`fOff` are false.
    pub fn spec(self, kind: OpKind) -> Result<FieldSpec, NoSpec> {
        use Setting as S;
        let kind_of = self.field_kind(kind)?;
        // a constant start; a relief's rough and finish stepovers start from the value without a tool (`default`), as a new
        // operation does, while the cut follows the tool's own until one is typed
        let num = || default(kind, self).ok_or(NoSpec::NoConstantDefault);
        let start = match kind_of {
            FieldKind::Choice(_) => DefaultValue::Choice(match self {
                S::Dir => "climb",
                S::Corners => "round",
                S::ChamferSide => "outside",
                _ => "x",
            }),
            // what a new operation holds (`shapes::default_op_params`, the serde defaults of `OpParams`)
            FieldKind::Bool => DefaultValue::Bool(matches!(self, S::Ramp | S::Rough | S::Finish)),
            FieldKind::Tool => DefaultValue::NoTool,
            FieldKind::Angle { .. } => DefaultValue::Angle(num()?),
            FieldKind::Count { .. } => DefaultValue::Count(num()? as i64),
            FieldKind::Percent { .. } => DefaultValue::Percent(num()?),
            FieldKind::Seconds { .. } => DefaultValue::Seconds(num()?),
            FieldKind::Length { .. } => DefaultValue::Length(num()?),
            FieldKind::Text { .. } => return Err(NoSpec::Composite),
        };
        Ok(FieldSpec {
            key: key(self),
            label: label(kind, self).unwrap_or(fixed_label(self, kind)),
            tip: tip(kind, self),
            kind: kind_of,
            default: start,
            when: When::Always,
        })
    }
}

const DIRS: [Choice; 2] = [
    Choice {
        key: "climb",
        label: n_("Climb"),
        tip: None,
    },
    Choice {
        key: "conv",
        label: n_("Conventional"),
        tip: None,
    },
];

/// `corners`: no value is a round corner.
const CORNER_RELIEFS: [Choice; 4] = [
    Choice {
        key: "round",
        label: n_("Round"),
        tip: None,
    },
    Choice {
        key: "dogbone",
        label: n_("Dogbone"),
        tip: None,
    },
    Choice {
        key: "tbone",
        label: n_("T-bone"),
        tip: None,
    },
    Choice {
        key: "tbone-short",
        label: n_("T-bone, short wall"),
        tip: None,
    },
];

/// `side`: no value is the outside.
const SIDES: [Choice; 2] = [
    Choice {
        key: "outside",
        label: n_("Outside"),
        tip: None,
    },
    Choice {
        key: "inside",
        label: n_("Inside"),
        tip: None,
    },
];

/// `fDir`: no value is along X.
const LINE_DIRS: [Choice; 3] = [
    Choice {
        key: "x",
        label: n_("Along X"),
        tip: None,
    },
    Choice {
        key: "y",
        label: n_("Along Y"),
        tip: None,
    },
    Choice {
        key: "xy",
        label: n_("Along X, then Y"),
        tip: None,
    },
];

/// The form key: lower-case, stable, unique on every card (a Bore's helix angle and a helical entry's never share a card).
const fn key(s: Setting) -> &'static str {
    use Setting as S;
    match s {
        S::Dir => "dir",
        S::Tool => "tool",
        S::Ramp => "ramp",
        S::Rest => "rest",
        S::Corners => "corners",
        S::WallLeave => "wall_leave",
        S::FinishPass => "finish_pass",
        S::CutThrough => "cut_through",
        S::ThroughOffset => "through_offset",
        S::Depth => "depth",
        S::PassDepth => "pass_depth",
        S::BoreAngle => "bore_angle",
        S::ChamferSide => "chamfer_side",
        S::Overrun => "overrun",
        S::Lift => "lift",
        S::Repeat => "repeat",
        S::Join => "join",
        S::Hatch => "hatch",
        S::Tool2 => "tool2",
        S::Fit => "fit",
        S::Flat => "flat",
        S::FlatPass => "flat_pass",
        S::FlatStock => "flat_stock",
        S::FlatCusp => "flat_cusp",
        S::VbitPass => "vbit_pass",
        S::Tabs => "tabs",
        S::Helix => "helix",
        S::Lead => "lead",
        S::Air => "air",
        S::Rough => "rough",
        S::RoughLeave => "rough_leave",
        S::Finish => "finish",
        S::FinishLines => "finish_lines",
        S::HelixAngle => "helix_angle",
        S::TabCount => "tab_count",
        S::TabWidth => "tab_width",
        S::TabHeight => "tab_height",
        S::HatchAngle => "hatch_angle",
        S::HelixCircle => "helix_circle",
        S::Adaptive => "adaptive_stepover",
        S::Trochoidal => "trochoidal_step",
        S::CornerSlow => "corner_slow",
        S::RoughStepover => "rough_stepover",
        S::FinishStepover => "finish_stepover",
        S::DetailStepover => "detail_stepover",
        S::Dwell => "dwell",
        // composite settings have no spec, so no key
        _ => "",
    }
}

/// The label of a setting whose words do not depend on the kind (a translation key the card already uses).
pub(super) const fn fixed_label(s: Setting, kind: OpKind) -> &'static str {
    use Setting as S;
    match s {
        S::CutThrough => n_("Cut through"),
        S::ThroughOffset => n_("Offset"),
        S::Depth if matches!(kind, OpKind::Draw) => n_("Pen down"),
        S::Depth => n_("Depth"),
        S::Dir => n_("Direction"),
        S::Tool => n_("Tool"),
        S::Ramp => n_("Ramp in"),
        S::Rest => n_("Rest"),
        S::Corners => n_("Corners"),
        S::WallLeave | S::RoughLeave => n_("Leave"),
        S::FinishPass => n_("Finishing pass"),
        S::Lift => n_("Pen up"),
        S::Repeat => n_("Repeat"),
        S::Join => n_("Join gaps"),
        S::Hatch => n_("Fill closed shapes with lines"),
        S::Fit => n_("Room under plug"),
        S::Flat => n_("Flat depth"),
        S::FlatPass => n_("Clearing pass"),
        S::FlatStock => n_("Wall stock"),
        S::FlatCusp => n_("Floor cusp"),
        S::VbitPass => n_("V-bit pass"),
        S::Tabs => n_("Holding tabs"),
        S::Helix => n_("Helical entry"),
        S::Lead => n_("Lead-in / out"),
        S::Rough => n_("Rough"),
        S::Finish => n_("Finishing"),
        S::FinishLines => n_("Lines"),
        S::HelixAngle | S::HatchAngle => n_("Angle"),
        S::TabCount => n_("Count"),
        S::TabWidth => n_("Width"),
        S::TabHeight => n_("Height"),
        S::HelixCircle => n_("Circle"),
        S::Trochoidal => n_("Step"),
        S::CornerSlow => n_("Feed"),
        S::FinishStepover if matches!(kind, OpKind::Photo) => n_("Spacing"),
        S::Adaptive | S::RoughStepover | S::FinishStepover | S::DetailStepover => n_("Stepover"),
        S::Dwell => n_("Pause"),
        _ => "",
    }
}

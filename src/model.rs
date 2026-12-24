//! Data model. The structs mirror the JSON of a project file. All lengths are millimetres,
//! feeds are mm/min, and loop points are integers in 1/1000 mm.
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::modes::{CutDir, XyZero, ZZero};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod generated;
pub mod native;
pub use generated::{
    BoxRecord, DrawnShape, FitChoice, FitDepth, FitGroup, FitOverride, FitRecord, FitWidth,
    FittedShape, Generated, PlateRef, ReliefProfile, ReliefRecord, ReliefSource, SavedSettings,
    SavedValue, FIT_VERSION,
};

fn d_true() -> bool {
    true
}
fn d_flat() -> String {
    "flat".into()
}
fn d_two() -> u32 {
    2
}
fn d_60() -> f64 {
    60.0
}
fn d_ll() -> String {
    XyZero::LowerLeft.wire().into()
}
fn d_top() -> String {
    ZZero::Top.wire().into()
}
fn d_wood() -> String {
    "wood".into()
}
fn d_climb() -> String {
    CutDir::Climb.wire().into()
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProjectFile {
    pub app: String,
    #[serde(default)]
    pub v: u32,
    #[serde(default)]
    pub name: String,
    pub data: ProjectData,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ProjectData {
    pub stock: Stock,
    #[serde(default)]
    pub job: Job,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<Machine>,
    #[serde(default)]
    pub ops: Vec<Operation>,
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub loops: Vec<LoopData>,
    /// Imported drawings, listed in the left panel (shapes point to them with `grp`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ShapeGroup>,
    /// Clamps and other things on the table that the tool must keep away from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clamps: Vec<Clamp>,
    /// A picture shown behind the drawing as a reference (never cut, never in the G-code).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<crate::backdrop::Backdrop>,
    /// A 3D model (height map) for relief operations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<Relief>,
    /// Free-form notes about the job.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Active operation id and last-used operation id (browser app bookkeeping).
    #[serde(default, with = "active_operation")]
    pub act: Option<OperationId>,
    #[serde(default)]
    pub oid: i64,
    /// Operations (by id) left out of the 3D preview; the G-code still has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_ops: Vec<OperationId>,
    /// Layers of the drawing. The first layer (id 0) always exists even when it is not in the list; the list holds
    /// it once it has been renamed, hidden, locked or recoloured. A hidden layer is only hidden from the drawing:
    /// operations still cut its shapes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// The layer new shapes go on.
    #[serde(default, skip_serializing_if = "is_first_layer")]
    pub active_layer: LayerId,
    /// Live grid arrays: their originals are the shapes with `arr` set to the array's id; the copies are made from them when needed
    /// (`expand::for_cutting`), never stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrays: Vec<GridArray>,
    /// Linked Parts: reusable designs in local coordinates (`parts`), and their placed copies (`instances`). The shapes a Part cuts
    /// are made from them when needed (`expand::for_cutting`), never stored; ids come from the same counter as shapes (`sid`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<PartInstance>,
    /// Where grouped shapes are cut among the loose ones (`cut_order`), when that is not after them; empty = the default order.
    /// `loops` alone decides the order of the loose shapes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cut_order: Vec<ObjectId>,
    /// The last shape id handed out (`ids::fresh`); it only grows, like `oid` for operations. Undo never lowers it, and ids are
    /// never reused. Never reaches `ids::EXPANDED_ID`, which expansion reserves for synthetic shapes.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub sid: u64,
    /// Only in the group editor's drawing (`parts::edit_session`), never stored: what the drawing is of the project.
    #[serde(skip)]
    pub opened: Option<Box<OpenedGroup>>,
}

/// What the drawing of the group editor is of the project (`ProjectData::opened`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpenedGroup {
    /// The placement the group was opened at.
    pub at: PartInstance,
    /// The definitions that the project also places outside the opened group. They have linked copies, though the drawing shows none.
    pub outside: std::collections::BTreeSet<ObjectId>,
    /// For tabs outside it
    pub tabs: crate::parts::even_tabs::Memo,
}

/// How a grid of copies is laid out (Array and copy → Grid, like LightBurn's Grid Array). Kept in the project as a live array
/// (`ProjectData::arrays`, a "virtual array"): the shapes whose `arr` is `id` are the originals, and the copies follow every change
/// made to them until the array is flattened into shapes of their own (`arrays::flatten`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct GridArray {
    pub id: i64,
    /// Columns (along X) and rows (along Y), the originals included.
    pub cols: u32,
    pub rows: u32,
    /// Spacing along X and Y in mm: the gap between the edges of neighbouring copies, or with `centres` the distance between their centres.
    pub sx: f64,
    pub sy: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub centres: bool,
    /// Every other row is moved this far along X (a brick pattern), and every other column this far along Y, in mm.
    #[serde(default, rename = "rowShift", skip_serializing_if = "is_zero")]
    pub row_shift: f64,
    #[serde(default, rename = "colShift", skip_serializing_if = "is_zero")]
    pub col_shift: f64,
    /// Mirror the copies of every other column (`mir_col_*`) or row (`mir_row_*`), left to right (`*_x`) or top to bottom (`*_y`).
    #[serde(default, rename = "mirColX", skip_serializing_if = "is_false")]
    pub mir_col_x: bool,
    #[serde(default, rename = "mirColY", skip_serializing_if = "is_false")]
    pub mir_col_y: bool,
    #[serde(default, rename = "mirRowX", skip_serializing_if = "is_false")]
    pub mir_row_x: bool,
    #[serde(default, rename = "mirRowY", skip_serializing_if = "is_false")]
    pub mir_row_y: bool,
    /// The grid grows to the left (`rev_x`) or downwards (`rev_y`) from the originals, instead of to the right and upwards.
    #[serde(default, rename = "revX", skip_serializing_if = "is_false")]
    pub rev_x: bool,
    #[serde(default, rename = "revY", skip_serializing_if = "is_false")]
    pub rev_y: bool,
}

impl Default for GridArray {
    fn default() -> Self {
        GridArray {
            id: 0,
            cols: 3,
            rows: 1,
            sx: 5.0,
            sy: 5.0,
            centres: false,
            row_shift: 0.0,
            col_shift: 0.0,
            mir_col_x: false,
            mir_col_y: false,
            mir_row_x: false,
            mir_row_y: false,
            rev_x: false,
            rev_y: false,
        }
    }
}

/// A layer of the drawing: a name, a colour, and whether it is shown and whether its shapes can be changed.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    /// "#rrggbb"; empty = the drawing's usual colours.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
}

impl Layer {
    /// The layer's colour as red, green and blue, if it has a valid one.
    pub fn rgb(&self) -> Option<[u8; 3]> {
        let h = self.color.strip_prefix('#')?;
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }
}

fn is_first_layer(v: &LayerId) -> bool {
    *v == LayerId::FIRST
}

/// Whether group `grp` of `groups` holds the linked plug of inlay pocket `op`.
pub(crate) fn plug_of(groups: &[ShapeGroup], grp: i64, op: OperationId) -> bool {
    groups.iter().any(|g| {
        g.id == grp
            && matches!(
                &g.linked,
                Some(crate::shapes::linked::Feature::InlayPlug { pocket, .. }) if *pocket == op
            )
    })
}

impl ProjectData {
    /// How many things the person sees in these shapes: a placed text or an imported drawing is one, whatever number of outlines it is made of
    /// (the letters of "WOOD" are 7 outlines but one line of text).
    pub fn object_count<'a>(loops: impl IntoIterator<Item = &'a LoopData>) -> usize {
        let mut groups = std::collections::BTreeSet::new();
        let mut single = 0;
        for l in loops {
            if let Some(g) = l.grp {
                groups.insert(g);
            } else {
                single += 1;
            }
        }
        single + groups.len()
    }

    /// Counts selectable object units among `loops`: placed text (`ShapeGroup.text.is_some()`)
    /// counts once, while individual contours of an imported SVG/DXF count individually (matching `objects::rows`).
    pub fn unit_count_of<'a>(&self, loops: impl IntoIterator<Item = &'a LoopData>) -> usize {
        let text_groups: std::collections::HashSet<i64> = self
            .groups
            .iter()
            .filter(|g| g.text.is_some())
            .map(|g| g.id)
            .collect();
        let mut texts = std::collections::BTreeSet::new();
        let mut single = 0;
        for l in loops {
            if let Some(g) = l.grp.filter(|g| text_groups.contains(g)) {
                texts.insert(g);
            } else {
                single += 1;
            }
        }
        single + texts.len()
    }

    /// Every layer, the first one included, in order.
    pub fn all_layers(&self) -> Vec<Layer> {
        let mut v = self.layers.clone();
        if !v.iter().any(|l| l.id == LayerId::FIRST) {
            v.insert(
                0,
                Layer {
                    id: LayerId::FIRST,
                    name: "Layer 1".into(),
                    color: String::new(),
                    hidden: false,
                    locked: false,
                },
            );
        }
        v
    }
    /// The layer a shape is on: a number that is no longer in the list counts as the first layer.
    pub fn layer_of(&self, l: &LoopData) -> LayerId {
        let id = l.lay.unwrap_or(LayerId::FIRST);
        if id == LayerId::FIRST || self.layers.iter().any(|x| x.id == id) {
            id
        } else {
            LayerId::FIRST
        }
    }
    /// Whether operation `o` cuts shape `l`: linked to it, or on one of its layers (`OpParams.layers`).
    pub fn op_cuts(&self, o: &Operation, l: &LoopData) -> bool {
        l.uses_operation(o.id) || self.op_cuts_by_layer(o, l)
    }
    /// Whether operation `o` cuts shape `l` because of the layer it is on. An inlay pocket never takes its own linked plug
    /// this way: the plug is drawn on the pocket's layer by default, and is the other half of the inlay, not more pocket.
    pub fn op_cuts_by_layer(&self, o: &Operation, l: &LoopData) -> bool {
        if o.p.kind == crate::opkind::OpKind::Drill && l.pt.is_none() {
            return false;
        }
        if o.p.layers.is_empty() || !o.p.layers.contains(&self.layer_of(l)) {
            return false;
        }
        let plug = |groups: &[ShapeGroup]| l.grp.is_some_and(|grp| plug_of(groups, grp, o.id));
        let own_plug = o.p.kind == crate::opkind::OpKind::Inlay
            && l.grp.is_some()
            // cheap first: hardly any shape is in a group with the number of a plug's
            && (plug(&self.groups) || self.parts.iter().any(|p| plug(&p.groups)))
            && plug(self.groups_of(l));
        !own_plug
    }
    /// The groups `l.grp` is a number in: those of the Part that holds `l`, or the drawing's.
    pub fn groups_of(&self, l: &LoopData) -> &[ShapeGroup] {
        let part = (self.parts.iter()).find(|p| p.loops.iter().any(|x| x.id == l.id));
        part.map_or(&self.groups, |p| &p.groups)
    }
    /// The operations that cut shape `l` (a top-level or a Part shape), linked or by layer, in the order of the operation list.
    pub fn cut_by(&self, l: &LoopData) -> Vec<OperationId> {
        self.ops
            .iter()
            .filter(|o| self.op_cuts(o, l))
            .map(|o| o.id)
            .collect()
    }
    /// For each shape of `loops` a number that is the same for shapes cut alike: by the same operations, linked or by layer, and copied
    /// by the same live array. Only such shapes may become one ([`crate::cleanup`]): one of them stands for all.
    pub fn cut_alike(&self, loops: &[LoopData]) -> Vec<usize> {
        let mut seen = std::collections::HashMap::new();
        loops
            .iter()
            .map(|l| {
                let next = seen.len();
                *seen.entry((self.cut_by(l), l.arr)).or_insert(next)
            })
            .collect()
    }
    /// The layers operation `id` cuts by (empty when it has none, or is not there).
    pub fn op_layers(&self, id: OperationId) -> &[LayerId] {
        self.ops
            .iter()
            .find(|o| o.id == id)
            .map(|o| o.p.layers.as_slice())
            .unwrap_or(&[])
    }
    pub fn layer_hidden(&self, id: LayerId) -> bool {
        self.layers.iter().any(|l| l.id == id && l.hidden)
    }
    pub fn layer_locked(&self, id: LayerId) -> bool {
        self.layers.iter().any(|l| l.id == id && l.locked)
    }
    /// Hidden by its own eye in the object list or by its layer's.
    pub fn shape_hidden(&self, l: &LoopData) -> bool {
        l.hide || (!self.layers.is_empty() && self.layer_hidden(self.layer_of(l)))
    }
    /// Locked by its own lock in the object list or by its layer's.
    pub fn shape_locked(&self, l: &LoopData) -> bool {
        l.lock || (!self.layers.is_empty() && self.layer_locked(self.layer_of(l)))
    }
    /// The layer to change, put in the list first if it is the first layer and not there yet.
    pub fn layer_mut(&mut self, id: LayerId) -> Option<&mut Layer> {
        if id == LayerId::FIRST && !self.layers.iter().any(|l| l.id == LayerId::FIRST) {
            let first = self.all_layers().remove(0);
            self.layers.insert(0, first);
        }
        self.layers.iter_mut().find(|l| l.id == id)
    }
    /// A new layer called `name`, returned by id.
    pub fn add_layer(&mut self, name: &str) -> LayerId {
        if !self.layers.iter().any(|l| l.id == LayerId::FIRST) {
            let first = self.all_layers().remove(0);
            self.layers.insert(0, first);
        }
        let id = LayerId::from_wire(self.layers.iter().map(|l| l.id.get()).max().unwrap_or(0) + 1);
        self.layers.push(Layer {
            id,
            name: name.to_string(),
            color: String::new(),
            hidden: false,
            locked: false,
        });
        id
    }
    /// Deletes layer `id` (never the first): its shapes, Part shapes included, move to the first layer, and the operations that cut
    /// it stop cutting it (a later layer that gets the same id is not cut by them). True when it was there.
    pub fn remove_layer(&mut self, id: LayerId) -> bool {
        if id == LayerId::FIRST || !self.layers.iter().any(|x| x.id == id) {
            return false;
        }
        for l in self
            .loops
            .iter_mut()
            .chain(self.parts.iter_mut().flat_map(|p| p.loops.iter_mut()))
            .filter(|l| l.lay == Some(id))
        {
            l.lay = None;
        }
        for o in &mut self.ops {
            o.p.layers.retain(|x| *x != id);
        }
        self.layers.retain(|x| x.id != id);
        if self.active_layer == id {
            self.active_layer = LayerId::FIRST;
        }
        true
    }
    /// The operations that cut layer `id` as a whole, in the order of the operation list.
    pub fn ops_cutting_layer(&self, id: LayerId) -> Vec<&Operation> {
        self.ops
            .iter()
            .filter(|o| o.p.layers.contains(&id))
            .collect()
    }
}

/// A rectangle on the table, in mm from the stock's lower-left corner, standing `height` mm above the stock top.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Clamp {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default = "d_clamp_h")]
    pub height: f64,
}
fn d_clamp_h() -> f64 {
    20.0
}

/// A reusable design in local coordinates. The origin is where it was made: often the centre of its shapes' bounding box, but not
/// always (`parts::make_part`), so nothing may rely on that. Its shapes carry operation links (`LoopData.ops`), layers, names, ids and start points like top-level shapes; every placed copy (`PartInstance`)
/// is cut with them.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct PartDef {
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    pub id: ObjectId,
    #[serde(default)]
    pub name: String,
    /// Shapes of this part, in local coordinates (1/1000 mm integers).
    #[serde(default)]
    pub loops: Vec<LoopData>,
    /// Placed texts or imported groups inside this part (its shapes' `grp`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ShapeGroup>,
    /// Manual holding tabs anchored to shapes of this part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<PartTabPt>,
    /// Groups inside this one, placed in its local coordinates (`nesting`). Their `arr` means nothing: only a top-level instance
    /// is an original of a live array.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<PartInstance>,
    /// Made with *Group*, or a group of a PutiaCNC project: a click on one of its shapes selects the whole group in Operations too
    /// (`pick::whole_group`). It changes nothing else. A Part made with *Make Part* and an imported drawing do not have it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
}

/// A manual holding tab on a shape of a `PartDef`: a local position, so it turns and mirrors with every instance exactly (a bounding
/// box `(u, v)` would change shape under a rotation).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct PartTabPt {
    /// The operation the tab belongs to.
    pub op: OperationId,
    /// The shape, by id.
    pub s: ObjectId,
    /// Local position in mm, projected onto the transformed outline when expanded.
    pub x: f64,
    pub y: f64,
}

/// One placed copy of a `PartDef` on the stock.
#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct PartInstance {
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    pub id: ObjectId,
    pub part: ObjectId,
    /// Optional label; empty shows `<PartDef.name> #N` when there are several instances.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Where the Part's local origin goes, in mm.
    pub x: f64,
    pub y: f64,
    /// Counter-clockwise rotation in degrees about the local origin, after the mirror, kept in [0, 360).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rot_deg: f64,
    /// Flip left to right (across the local Y axis) before the rotation. A top-to-bottom flip is `mirror` plus 180° − rotation, so
    /// one placement has one encoding.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror: bool,
    /// The live grid array this instance is an original of (as `LoopData.arr`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arr: Option<i64>,
    /// Hidden from the 2D canvas; operations still cut it (like `LoopData.hide`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub hide: bool,
    /// Not cut: every operation leaves this instance out of the toolpath, the 3D simulation and the G-code, while it stays drawn
    /// (greyed, with a "not cut" mark). Separate from `hide`, so a hidden instance is never skipped by accident and a skipped one is
    /// never invisible.
    #[serde(default, skip_serializing_if = "is_false")]
    pub skip: bool,
    /// Locked against move, rotate, mirror and delete.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lock: bool,
}

/// A file of shapes imported as one unit.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ShapeGroup {
    pub id: i64,
    pub name: String,
    /// Locked: it cannot be moved, resized, rotated or flipped by accident.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Set when the shapes are letters placed with the Text tool: what it takes to set the same text again,
    /// so the text can be edited later (see `text::fit_affine`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextSpec>,
    /// Settings and source references for a group of derived outlines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked: Option<crate::shapes::linked::Feature>,
    /// What generated the group's shapes and with what settings, so they can be made again (`generated`, Ext 5g).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "generated::lenient"
    )]
    pub generated: Option<Generated>,
}

/// The settings a text was set with. The shapes of its group are these settings turned into outlines at the
/// origin, then moved, scaled, turned or flipped like any other shapes.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct TextSpec {
    pub content: String,
    /// The font as the Text tool names it ("DejaVu Sans Bold", "Hack"...).
    pub font: String,
    /// Height of capital letters and extra space between letters, in mm.
    pub size: f64,
    pub spacing: f64,
    /// Extra space after each space character, mm; and whether the font's pair kerning is applied (texts made before it existed have it off).
    #[serde(default)]
    pub word_spacing: f64,
    #[serde(default)]
    pub kerning: bool,
    pub align: crate::text::Align,
    #[serde(default)]
    pub flow: crate::text::Flow,
    #[serde(default)]
    pub radius: f64,
    #[serde(default = "ninety")]
    pub arc_deg: f64,
    #[serde(default)]
    pub arc_in: bool,
    /// Width (mm) the text was fitted to, 0 when its height was set by hand.
    #[serde(default)]
    pub fit_width: f64,
    #[serde(default)]
    pub shadow: [f64; 2],
    /// Flow::Shape: the outline (mm) of the shape the text follows, as it was when the text was set; `radius` is then the
    /// distance from its edge to the letters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f64; 2]>,
    /// Flow::Shape: the text goes round the outside of the shape instead of along the inside of its edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    /// Flow::Shape: the shape the text follows (in the text's own scope), so it can follow that shape when it changes; `path`
    /// stays the outline it was last set along. None: the text keeps its copy only (texts made before Ext 5g, or a source
    /// that is gone).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_src: Option<ObjectId>,
}

/// A 3D model reduced to a height map (seen from above), carved by relief operations.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Relief {
    pub name: String,
    pub nx: usize,
    pub ny: usize,
    /// Size of one height-map cell in mm at scale 1.
    pub res: f64,
    /// Height of the model in mm at scale 1; the highest cell holds 65535.
    pub zmax: f64,
    /// Heights, row by row from the bottom (y up), as little-endian u16 in base64.
    pub hm: std::sync::Arc<str>,
    /// Lower-left corner on the stock, mm.
    pub x: f64,
    pub y: f64,
    /// Scale applied to the model's X and Y size.
    pub scale: f64,
    /// A picture: its tones go on past its border (the surroundings repeat the border's heights), so the border is not a wall.
    /// A model keeps its surroundings at the base, because its empty cells really are empty.
    #[serde(default)]
    pub edge: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Stock {
    pub w: f64,
    pub h: f64,
    pub t: f64,
    #[serde(default = "d_wood")]
    pub mat: String,
    /// What is being cut, for the feeds and speeds suggestion (an id of `feeds::MATERIALS`; empty = not set). Not the look of the stock: that is `mat`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cut: String,
    /// Work zero: ll, lr, ul, ur or c.
    #[serde(default = "d_ll")]
    pub zr: String,
    /// Z zero: "top" or "h" (height above the stock bottom, see `zh`).
    #[serde(default = "d_top")]
    pub zm: String,
    #[serde(default)]
    pub zh: f64,
}

impl Stock {
    /// Work-origin XY offset `(ox, oy)` in stock coordinates (mm), relative to the lower-left corner of the stock.
    /// Uses physical stock dimensions (`self.w`, `self.h`) with no display clamping.
    pub fn work_zero_xy(&self) -> (f64, f64) {
        self.work_zero_xy_for(self.w, self.h)
    }

    /// Work-origin XY offset `(ox, oy)` evaluated against an explicit `(w, h)` bounding box.
    /// Keeps display-clamped diagrams aligned with `self.zr` without coupling physical coordinates to display clamping.
    pub(crate) fn work_zero_xy_for(&self, w: f64, h: f64) -> (f64, f64) {
        self.xy_zero().offset(w, h)
    }

    /// Where X0 Y0 is, as the job uses it: an unknown `zr` is the lower-left corner ([`XyZero::of`]).
    pub fn xy_zero(&self) -> XyZero {
        XyZero::of(&self.zr)
    }

    /// Where Z0 is, as the job uses it: any `zm` but `top`, unknown ones included, is a height above the bottom ([`ZZero::of`]).
    pub fn z_zero(&self) -> ZZero {
        ZZero::of(&self.zm)
    }

    /// Z height of the stock top surface in work coordinates (mm): `0.0` when Z0 is the stock top,
    /// otherwise `t - zh` when Z0 is `zh` above the stock bottom.
    pub fn top_z(&self) -> f64 {
        self.z_zero().top_z(self.t, self.zh)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Job {
    #[serde(default)]
    pub safe: f64,
    /// The work coordinate system the program runs in: 0 = G54 (the default) to 5 = G59, then G59.1 to G59.3 (Mach3 / LinuxCNC only).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub wcs: u8,
    /// The job accuracy (mm, decision CVD3): the largest nominal deviation the computation may make from native curves
    /// (`toolpath::accuracy`). `None` = the default 0.02 mm. A job without native shapes cuts as it always has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acc: Option<f64>,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// The work coordinate systems in the order of `Job::wcs`.
pub const WCS: [&str; 9] = [
    "G54", "G55", "G56", "G57", "G58", "G59", "G59.1", "G59.2", "G59.3",
];

impl ProjectData {
    /// The machine the project is made for: its own copy, or the default machine when it has none.
    pub fn machine_or_default(&self) -> std::borrow::Cow<'_, Machine> {
        match &self.machine {
            Some(m) => std::borrow::Cow::Borrowed(m),
            None => std::borrow::Cow::Owned(Machine::default()),
        }
    }
    /// The capabilities of the machine's post (`post::for_machine`); the built-in GRBL's when the post does not load (an export then
    /// fails with the reason, so this only feeds what the window shows).
    pub fn post_caps(&self) -> crate::post::Caps {
        use crate::post::Post;
        match crate::post::for_machine(&self.machine_or_default()) {
            Ok(p) => p.caps().clone(),
            Err(_) => crate::post::builtin(crate::post::Dialect::Grbl)
                .caps()
                .clone(),
        }
    }
    /// The name of the machine's post, for the G-code tab ("GRBL", "Mach3 / LinuxCNC", a user post's name).
    pub fn post_name(&self) -> String {
        use crate::post::Post;
        match crate::post::for_machine(&self.machine_or_default()) {
            Ok(p) => p.name().to_string(),
            Err(_) => "?".into(),
        }
    }
    /// How many work coordinate systems the controller has (its post's `caps.wcs_count`): GRBL knows G54 to G59, Mach3 / LinuxCNC
    /// three more, Marlin one.
    pub fn wcs_count(&self) -> usize {
        self.post_caps().wcs_count as usize
    }
    /// The G-code word of the chosen system (G54 when the choice is not one this controller has).
    pub fn wcs_name(&self) -> &'static str {
        self.post_caps().wcs_name(self.job.wcs)
    }
    /// Seconds per unit of a dwell's `P` word, as the controller reads it (the post's `caps.dwell`): 0.001 for a controller that reads
    /// milliseconds (Marlin), else 1. A fact about the controller for the 3D replay, which reads the text on its own.
    /// The unit of `G4 P` on this project's controller, named for the independent reader (`Dwell::None` when it cannot dwell).
    pub fn dwell_unit(&self) -> crate::verify::Dwell {
        use crate::post::DwellUnit;
        match self.post_caps().dwell {
            DwellUnit::Seconds => crate::verify::Dwell::Seconds,
            DwellUnit::Milliseconds => crate::verify::Dwell::Milliseconds,
            DwellUnit::None => crate::verify::Dwell::None,
        }
    }
    pub fn dwell_p_seconds(&self) -> f64 {
        if self.post_caps().dwell == crate::post::DwellUnit::Milliseconds {
            0.001
        } else {
            1.0
        }
    }
    /// Whether the program's lines are numbered (the post's `line_numbers` property, from the machine copy).
    pub fn numbered(&self) -> bool {
        let m = self.machine_or_default();
        match crate::post::for_machine(&m) {
            Ok(p) => crate::post::bool_prop(&*p, &m.post_props, crate::post::LINE_NUMBERS),
            Err(_) => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Machine {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub rapid: f64,
    pub tsc: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    #[serde(default)]
    pub notes: String,
    /// The post that writes this machine's G-code: `"builtin:<name>"` (grbl, grblhal, fluidnc, mach, marlin) or `"local"`, the machine's
    /// own package (`post.toml` in its folder, carried in `post_package`). Nothing else is a post: no value, or a dialect name as versions
    /// before 0.8.0 wrote it ("", "mach"), is an error when the machine exports (`post::machine::choice`), and a project whose machine copy
    /// has one asks for its machine to be chosen again (`machines::old_machine_note`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<String>,
    /// The values of the post's properties (its manifest's `[properties]`); a property left out takes the post's default. The built-ins
    /// have `line_numbers`, `arcs`, `start_code` and `end_code`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub post_props: BTreeMap<String, crate::post::PropValue>,
    /// The machine's own post package (with `post = "local"`): its files and their hash. A project's machine copy carries it, so the
    /// project writes the same G-code on any computer and generating reads no file; `machine.json` never holds it (the files are beside
    /// it in the machine's folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_package: Option<PostPackage>,
    /// Safe Z: the height above the stock where the tool travels, in mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe: Option<f64>,
    /// Spindle speed limits in rpm: a tool outside them is held to the limit in the G-code (`None` = no limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm_max: Option<f64>,
    /// Fastest cutting feed and plunge rate the machine can do, in mm/min (`None` = no limit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plunge_max: Option<f64>,
    /// Seconds to wait after the spindle starts or changes speed before the tool touches anything (`None` = 2 s, 0 = no wait).
    #[serde(default, rename = "spinUp", skip_serializing_if = "Option::is_none")]
    pub spin_up: Option<f64>,
    /// Write the G-code in inches (G20) when a project uses this machine (`None` = leave the current choice).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inches: Option<bool>,
    /// Diameter in mm of the tool holder (the collet nut or the spindle nose, whatever hangs lowest). `None` = not known (the holder is not checked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<f64>,
    /// Check and draw the tool holder (switched off by default; the diameter above is kept while it is off).
    #[serde(default, rename = "holderOn", skip_serializing_if = "is_false")]
    pub holder_on: bool,
    /// Acceleration in mm/s² (Grbl's `$120`): when set, the time estimate and the playback let the machine speed up, slow down and take corners
    /// the way it really does (`None` = no acceleration model: time is length / feed times the correction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accel: Option<f64>,
    /// The Y and Z accelerations (Grbl's `$121` and `$122`) where they differ from `accel` (`None` = the same as `accel`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accel_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accel_z: Option<f64>,
    /// The top speed of each axis in mm/min (Grbl's `$110` to `$112`): no move is run faster than the slowest axis in it allows. `None` = no limit; Y and Z
    /// follow X where they are not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_z: Option<f64>,
    /// Junction deviation in mm (Grbl's `$11`; `None` = 0.01): how fast the machine takes corners when an acceleration is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub junction: Option<f64>,
    /// How stiff the machine is, for the feeds and speeds suggestion: "light" (also when empty), "medium" or "heavy" (`feeds::RIGIDITY`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rigid: String,
    /// The machine's tool rack: which tool sits in which slot (`T#`) and its length offset register (`H#`). The slot belongs to the
    /// machine, not the tool: the same cutter can be slot 3 here and slot 7 on another machine. Empty = no rack (`toolnum`).
    #[serde(default, rename = "toolTable", skip_serializing_if = "Vec::is_empty")]
    pub tool_table: Vec<ToolSlot>,
}

/// A machine's own post package as a project carries it (`Machine.post_package`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PostPackage {
    /// Where the package was copied from ("machines/tx35", or the folder given to `patio-gcode --machine`), for messages only.
    #[serde(default)]
    pub folder: String,
    /// The package's files by name: `post.toml` (and later `post.rhai`).
    pub files: BTreeMap<String, String>,
    /// SHA-256 of the files (`post::package_hash`): the copy is the folder's when the hashes agree.
    pub hash: String,
}

impl PostPackage {
    /// The package of these files, with their hash.
    pub fn new(folder: &str, files: BTreeMap<String, String>) -> PostPackage {
        let hash = crate::post::package_hash(&files);
        PostPackage {
            folder: folder.to_string(),
            files,
            hash,
        }
    }
}

/// One slot of a machine's tool rack (`Machine.tool_table`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToolSlot {
    /// The tool's id (`Tool.id`).
    pub tool_id: String,
    /// The slot: the tool number the program writes (`T#`).
    pub number: u16,
    /// The length offset register (`H#`) of this slot; `None` = the slot number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_offset: Option<u16>,
}

impl Machine {
    /// The wait after the spindle starts, in seconds.
    pub fn spin_up_s(&self) -> f64 {
        self.spin_up.unwrap_or(2.0).clamp(0.0, 60.0)
    }
    /// The tool as this machine can run it: spindle speed, feed and plunge held to the machine's limits.
    pub fn hold(&self, t: &Tool) -> Tool {
        self.limits().hold(t)
    }
    /// What `hold` changes, as words ("spindle 11000 rpm (tool: 12000), feed ..."); empty when nothing changes. Feeds are in mm/min.
    pub fn hold_text(&self, t: &Tool) -> String {
        self.limits().hold_text(t)
    }
    /// The machine's feed and speed limits.
    pub fn limits(&self) -> Limits {
        Limits {
            rpm_min: self.rpm_min,
            rpm_max: self.rpm_max,
            feed_max: self.feed_max,
            plunge_max: self.plunge_max,
        }
    }
}

/// A machine's spindle, feed and plunge limits (`None` = no limit): what [`Machine::hold`] holds a tool to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Limits {
    pub rpm_min: Option<f64>,
    pub rpm_max: Option<f64>,
    pub feed_max: Option<f64>,
    pub plunge_max: Option<f64>,
}

impl Limits {
    /// The tool held to these limits.
    pub fn hold(&self, t: &Tool) -> Tool {
        let mut h = t.clone();
        if let Some(m) = self.rpm_max {
            if h.rpm > m {
                h.rpm = m;
            }
        }
        if let Some(m) = self.rpm_min {
            if h.rpm < m {
                h.rpm = m;
            }
        }
        if let Some(m) = self.feed_max {
            if h.feed > m {
                h.feed = m;
            }
        }
        if let Some(m) = self.plunge_max {
            if h.plunge > m {
                h.plunge = m;
            }
        }
        h
    }
    /// What `hold` changes, as words; empty when nothing changes. Feeds are in mm/min.
    pub fn hold_text(&self, t: &Tool) -> String {
        let h = self.hold(t);
        let n = |v: f64| format!("{}", (v * 100.0).round() / 100.0);
        let mut w: Vec<String> = vec![];
        if h.rpm != t.rpm {
            w.push(format!("spindle {} rpm (tool: {})", n(h.rpm), n(t.rpm)));
        }
        if h.feed != t.feed {
            w.push(format!("feed {} mm/min (tool: {})", n(h.feed), n(t.feed)));
        }
        if h.plunge != t.plunge {
            w.push(format!(
                "plunge {} mm/min (tool: {})",
                n(h.plunge),
                n(t.plunge)
            ));
        }
        w.join(", ")
    }
}

impl Default for Machine {
    fn default() -> Self {
        Machine {
            id: String::new(),
            name: "My CNC machine".into(),
            rapid: 2000.0,
            tsc: 1.2,
            x: 300.0,
            y: 200.0,
            z: 60.0,
            notes: String::new(),
            post: Some("builtin:grbl".into()),
            post_props: BTreeMap::new(),
            post_package: None,
            safe: Some(5.0),
            rpm_min: None,
            rpm_max: None,
            feed_max: None,
            plunge_max: None,
            inches: Some(false),
            spin_up: Some(2.0),
            holder: None,
            holder_on: false,
            rigid: String::new(),
            accel: None,
            accel_y: None,
            accel_z: None,
            rate: None,
            rate_y: None,
            rate_z: None,
            junction: None,
            tool_table: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Tool {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sys: String,
    #[serde(default = "d_flat")]
    pub shape: String,
    #[serde(default = "d_60")]
    pub angle: f64,
    #[serde(default = "d_two")]
    pub flutes: u32,
    pub dia: f64,
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
    /// Stepover, percent of the diameter.
    pub so: f64,
    /// Maximum depth per pass.
    pub pd: f64,
    #[serde(default)]
    pub notes: String,
    /// Tip radius in mm of a V-bit, engraving bit or tapered ball nose (0 = sharp tip).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tip: f64,
    /// Arc profile bit: radius in mm of the arc that forms the cutting edge. Convex: below half the diameter leaves a flat bottom (a bull nose); above it is a shallow dome. Concave: never less than half the diameter.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arc: f64,
    /// Arc profile bit: the edge is a concave arc (flared, like a cove) instead of a convex one (rounded, like a ball).
    #[serde(default, skip_serializing_if = "is_false")]
    pub concave: bool,
    /// Cutting length (flute length) in mm: how deep the cutter can go before the shank rubs. 0 = not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub flute: f64,
    /// Shank diameter in mm. 0 = the same as the cutter.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shank: f64,
    /// Stick-out in mm: how far the tool tip is below the bottom of the holder (collet nut). 0 = not known (the holder is not checked).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stick: f64,
    /// Pen: the colour of its ink as "#rrggbb" (shown in the 3D preview and the tool lists); `None` = the usual dark ink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The tool's own default tool number (`T#`), used when the machine's tool table (`Machine.tool_table`) does not list it (`None` =
    /// none: an ATC post that needs one refuses to export, the others number by order of first use). See `toolnum`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u16>,
    /// The tool's own default length offset register (`H#`) for `G43`, with `number` (`None` = the resolved tool number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_offset: Option<u16>,
}

impl Tool {
    /// The ink colour of a pen as red, green and blue, if it has a valid one.
    pub fn ink_rgb(&self) -> Option<[u8; 3]> {
        let h = self.color.as_deref()?.strip_prefix('#')?;
        if h.len() != 6 || !h.is_ascii() {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    }
}

/// "#rrggbb" for a colour.
pub fn hex_rgb(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Operation {
    pub id: OperationId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub p: OpParams,
}

impl OpParams {
    /// Flat-floor maximum stepdown. An explicit setting replaces the shared pass limit,
    /// while older projects keep using the smaller of the operation and tool limits.
    pub fn vcarve_clear_pass(&self, tool: &Tool) -> f64 {
        let positive = |v: &f64| v.is_finite() && *v > 0.0;
        self.flat_pass
            .filter(positive)
            .or_else(|| self.pass_depth.filter(positive))
            .unwrap_or(tool.pd)
            .min(tool.pd)
    }
    /// Horizontal stock at the edge of a V-carve floor for the V-bit to finish.
    pub fn vcarve_wall_stock(&self) -> f64 {
        self.flat_stock
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0)
    }
    /// Requested maximum cusp height (mm) on a sharp V-bit flat floor; `None` uses the default quality.
    pub fn vcarve_floor_cusp(&self) -> Option<f64> {
        self.flat_cusp.filter(|v| v.is_finite() && *v > 0.0)
    }
    /// Every tool id the operation references (`tool`, `tool2`, `rest`), whether or not its kind uses the second or third one now.
    pub fn tool_refs(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.tool.as_str())
            .chain(self.tool2.as_deref())
            .chain(self.rest.as_deref())
    }
    /// Which way the cutter goes round a shape, as the generator cuts it: any `dir` but `conv`, unknown ones included, climbs
    /// ([`CutDir::of`]).
    pub fn cut_dir(&self) -> CutDir {
        CutDir::of(&self.dir)
    }
    /// Which tool fills each of the operation's roles ([`crate::role::ToolRoles`]).
    pub fn roles(&self) -> crate::role::ToolRoles<'_> {
        crate::role::ToolRoles::of(self)
    }
    /// Effective cut depth in mm against a stock of thickness `stock_t`: when `through` is enabled
    /// on a kind that supports cutting through, this is `stock_t + through_offset.unwrap_or(0.0)`
    /// so it stays synced with stock thickness changes; otherwise it is the authored `depth`.
    pub fn effective_depth(&self, stock_t: f64) -> f64 {
        if self.through && crate::opkind::supports_through(self.kind) {
            stock_t + self.through_offset.unwrap_or(0.0)
        } else {
            self.depth
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OpParams {
    /// outside, inside, online, pocket, vcarve, drill, inlay (pocket), plug (inlay plug), relief or draw (a pen).
    #[serde(rename = "type", default)]
    pub kind: crate::opkind::OpKind,
    #[serde(default = "d_climb")]
    pub dir: String,
    pub depth: f64,
    #[serde(default = "d_true")]
    pub ramp: bool,
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub tabs: bool,
    /// Air cut: run this operation above the stock without cutting, lifted by `opsettings::air_lift` (10 mm, more for an
    /// operation deeper than 8 mm, so its lowest move stays 2 mm above the stock).
    #[serde(default, skip_serializing_if = "is_false")]
    pub air: bool,
    /// A surfacing pocket (made by the Surface tool): its rectangle is a cutter radius larger than the stock on purpose, so it is not warned about.
    #[serde(default, skip_serializing_if = "is_false")]
    pub surf: bool,
    /// Rest machining (pockets): a smaller flat cutter (a tool id) that clears the corners and narrow parts the main tool could not reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<String>,
    /// Depth per pass in mm; `None` = the tool's own pass depth.
    #[serde(default, rename = "passD", skip_serializing_if = "Option::is_none")]
    pub pass_depth: Option<f64>,
    /// Radius (mm) of the arc the tool uses to enter and leave a profile cut; `None` = plunge straight onto the line.
    #[serde(default, rename = "leadR", skip_serializing_if = "Option::is_none")]
    pub lead: Option<f64>,
    /// Slow down in tight corners: the feed there as a percentage of the normal one (`None` = off).
    #[serde(
        default,
        rename = "cornerSlow",
        skip_serializing_if = "Option::is_none"
    )]
    pub cslow: Option<f64>,
    /// Corner relief on inside corners of Profile (inside/outside) and Pocket cuts: `"dogbone"` or `"tbone"` (`None` = round, default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<String>,
    #[serde(default, rename = "tabN", skip_serializing_if = "Option::is_none")]
    pub tab_n: Option<f64>,
    #[serde(default, rename = "tabW", skip_serializing_if = "Option::is_none")]
    pub tab_w: Option<f64>,
    #[serde(default, rename = "tabH", skip_serializing_if = "Option::is_none")]
    pub tab_h: Option<f64>,
    /// Manually placed holding tabs. `Some` = manual placement, `None` = evenly spaced tabs (`tabN`).
    /// Each tab is anchored to a shape, so it follows when the shape is moved or resized.
    #[serde(default, rename = "tabPts", skip_serializing_if = "Option::is_none")]
    pub tab_pts: Option<Vec<TabPt>>,
    /// V-carve: the depth of a flat floor. The end mill in `tool2` roughs
    /// wherever it fits, then the V-bit carves the slopes and the rest of the floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat: Option<f64>,
    /// V-carve flat end mill: maximum depth per clearing pass in mm, capped by the tool's limit.
    #[serde(default, rename = "flatPass", skip_serializing_if = "Option::is_none")]
    pub flat_pass: Option<f64>,
    /// V-carve flat end mill: horizontal stock to leave at the floor edge in mm.
    #[serde(default, rename = "flatStock", skip_serializing_if = "Option::is_none")]
    pub flat_stock: Option<f64>,
    /// V-carve sharp V-bit: maximum floor cusp height in mm (`None` = default 0.12 mm full / 0.065 mm residual).
    #[serde(default, rename = "flatCusp", skip_serializing_if = "Option::is_none")]
    pub flat_cusp: Option<f64>,
    /// Second tool of an inlay operation: the flat end mill that clears the pocket floor or cuts the plug out.
    #[serde(default, rename = "tool2", skip_serializing_if = "Option::is_none")]
    pub tool2: Option<String>,
    /// Inlay plug: how much smaller the plug is than the pocket, measured sideways, in mm (the glue gap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<f64>,
    /// Inlay plug: cut from this separate piece of stock instead of the main one (its own G-code file, its own zero).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<PlugPiece>,
    /// 3D relief: the depth was typed in; otherwise it follows the model's height (capped at the stock thickness).
    #[serde(default, rename = "dMan", skip_serializing_if = "is_false")]
    pub d_man: bool,
    /// 3D relief: skip the roughing step.
    #[serde(default, rename = "rOff", skip_serializing_if = "is_false")]
    pub r_off: bool,
    /// 3D relief: skip the finishing step.
    #[serde(default, rename = "fOff", skip_serializing_if = "is_false")]
    pub f_off: bool,
    /// 3D relief roughing: material left on the surface for the finishing pass, in mm (default 0.3).
    #[serde(default, rename = "rLeave", skip_serializing_if = "Option::is_none")]
    pub r_leave: Option<f64>,
    /// 3D relief roughing: stepover in % of the tool diameter; `None` = the roughing tool's own.
    #[serde(default, rename = "rSo", skip_serializing_if = "Option::is_none")]
    pub r_so: Option<f64>,
    /// 3D relief finishing: stepover in % of the tool diameter; `None` = the finishing tool's own.
    #[serde(default, rename = "fSo", skip_serializing_if = "Option::is_none")]
    pub f_so: Option<f64>,
    /// Profile and pocket: leave this much (mm) on the walls in the depth passes and cut them to size in a finishing pass; `None` = no finishing pass.
    /// Enter a pocket's first ring or a profile with a helix (a spiral down the waste side) instead of ramping along the path.
    #[serde(default, skip_serializing_if = "is_false")]
    pub helix: bool,
    /// The helix circle the tool centre follows, as a percentage of the tool diameter (`None` = 100), and the steepest angle of the spiral in degrees (`None` = 3).
    #[serde(default, rename = "helixD", skip_serializing_if = "Option::is_none")]
    pub helix_d: Option<f64>,
    /// The helix angle in degrees: of the helical entry, and of a Bore operation's way down (`None` = the kind's default).
    #[serde(default, rename = "helixA", skip_serializing_if = "Option::is_none")]
    pub helix_a: Option<f64>,
    /// Pocket: adaptive clearing: a light stepover (`adaptive_so` % of the tool, `None` = 12) and the corners of the inner rings rounded, so the tool
    /// meets about the same amount of material all along the path and can cut at full flute depth.
    #[serde(default, skip_serializing_if = "is_false")]
    pub adaptive: bool,
    #[serde(
        default,
        rename = "adaptiveSo",
        skip_serializing_if = "Option::is_none"
    )]
    pub adaptive_so: Option<f64>,
    /// Pocket: trochoidal clearing: the rings are cut as a string of small loops (`troch_so` % of the tool is how far each loop moves on, `None` = 20),
    /// so the tool only ever meets a thin sliver of material.
    #[serde(default, skip_serializing_if = "is_false")]
    pub troch: bool,
    #[serde(default, rename = "trochSo", skip_serializing_if = "Option::is_none")]
    pub troch_so: Option<f64>,
    #[serde(default, rename = "wLeave", skip_serializing_if = "Option::is_none")]
    pub w_leave: Option<f64>,
    /// How deep each step of the finishing pass goes (mm): `None` = by itself (the whole depth at once when the tool's cut length is known
    /// and reaches it, else at the depths of the passes before it); `Some(0)` = the whole depth at once; `Some(v)` = steps of at most `v`.
    /// It only takes the thin layer the depth passes left on the walls, so it can go much deeper than they did.
    #[serde(default, rename = "fPass", skip_serializing_if = "Option::is_none")]
    pub f_pass: Option<f64>,
    /// 3D relief finishing: the direction of the lines, "x" (default), "y", or "xy" (along X, then along Y over the same surface).
    #[serde(default, rename = "fDir", skip_serializing_if = "Option::is_none")]
    pub f_dir: Option<String>,
    /// 3D relief detail tool: stepover in % of the tool diameter; `None` = the detail tool's own.
    #[serde(default, rename = "dSo", skip_serializing_if = "Option::is_none")]
    pub d_so: Option<f64>,
    /// Stop the program after this operation: the tool lifts, the spindle stops, and the program waits (`M0`) with this message until you resume
    /// (flip the stock, move a clamp, clean up chips). `Some("")` = a pause with a standard message; `None` = no pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause: Option<String>,
    /// Custom feeds and speeds for this operation; `None` = the tool's own. Only the values that are set differ from the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomFeeds>,
    /// The same for the second tool (the flat end mill of an inlay); `None` = the tool's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom2: Option<CustomFeeds>,
    /// Draw (pen): how far above the paper the pen travels between strokes, in mm; `None` = 2 mm (never above the safe height).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<f64>,
    /// Draw (pen): fill the closed shapes with lines instead of drawing only their outlines; `None` = outlines only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch: Option<Hatch>,
    /// Draw (pen): when the next stroke starts closer than this (mm) to where the last one ended, the pen stays down and draws a line
    /// across instead of lifting; `None` = always lift. (The lines of a fill are joined on their own.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<f64>,
    /// Draw (pen): how many times the whole drawing is gone over (a darker, more even line); `None` = once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<u32>,
    /// Draw (pen): seconds the pen rests on the paper after going down, before the stroke starts (ink flow, dots, a spring holder settling); `None` = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dwell: Option<f64>,
    /// The operation preset (by name) this operation was made from or saved as; `None` = none. Only a link: the settings are the
    /// operation's own, and `op_presets::status` says whether they still match the preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Layers (ids) whose shapes the operation also cuts, besides the shapes linked to it (`LoopData.ops`): Part shapes on them
    /// included, hidden layers too. `expand::for_cutting` adds the operation to those shapes, each once; empty = none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerId>,
    /// Flute: how the depth changes along the path and the pattern woven over it (`crate::flute`); `None` = the default flute
    /// (a smooth taper in and out). Kept when the kind changes, so switching back restores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flute: Option<crate::flute::Flute>,
    /// Chamfer: which side of the shape is chamfered, `"inside"` (a hole, a cut-out, a pocket's rim); `None` = outside (a part).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    /// Chamfer: how much deeper than the chamfer the tip goes (mm), so the flank cuts the edge and the tip runs in the cleared
    /// side; `None` = automatic (1 mm where the tool, the stock and the shape leave room).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrun: Option<f64>,
    /// Cut all the way through the stock: depth follows stock thickness (`stock.t + through_offset`) instead of `depth`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub through: bool,
    /// Optional offset (mm) added to stock thickness when `through` is set: positive cuts deeper into the spoilboard, negative leaves material at the bottom.
    #[serde(
        default,
        rename = "throughOff",
        skip_serializing_if = "Option::is_none"
    )]
    pub through_offset: Option<f64>,
}

/// How a Draw operation fills closed shapes: parallel lines (and a second set across them when `cross`).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Hatch {
    /// Direction of the lines, degrees counter-clockwise from the X axis.
    #[serde(default = "d_hatch_angle")]
    pub angle: f64,
    /// Distance between the lines in mm; `None` = the pen's line width (the ink just touches).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f64>,
    /// A second set of lines at right angles.
    #[serde(default)]
    pub cross: bool,
    /// Also draw the outline of every shape.
    #[serde(default = "d_true")]
    pub outline: bool,
}

fn d_hatch_angle() -> f64 {
    45.0
}

impl Default for Hatch {
    fn default() -> Self {
        Hatch {
            angle: 45.0,
            gap: None,
            cross: false,
            outline: true,
        }
    }
}

/// Spindle speed (rpm), cutting feed, plunge feed (mm/min) and stepover (% of the diameter) of one operation that differ from its tool's.
/// `None` = follow the tool, so changing the tool's value later still reaches the operation.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct CustomFeeds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plunge: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub so: Option<f64>,
}

impl CustomFeeds {
    /// The tool with this operation's values in place of its own (values that are not positive numbers are ignored).
    pub fn apply(&self, t: &Tool) -> Tool {
        let ok = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > 0.0);
        let mut o = t.clone();
        if let Some(v) = ok(self.rpm) {
            o.rpm = v;
        }
        if let Some(v) = ok(self.feed) {
            o.feed = v;
        }
        if let Some(v) = ok(self.plunge) {
            o.plunge = v;
        }
        if let Some(v) = ok(self.so) {
            o.so = v.min(100.0);
        }
        o
    }
}

/// A separate piece of stock that an inlay plug is cut from (the pocket is cut in the main stock). The piece sits beside
/// the main stock in the drawing: `x`, `y` are the drawing position of its lower-left corner, in mm. The rest is
/// the same as `Stock`; the G-code of the piece uses its own work zero.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PlugPiece {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub t: f64,
    #[serde(default = "d_wood")]
    pub mat: String,
    /// Work zero: ll, lr, ul, ur or c.
    #[serde(default = "d_ll")]
    pub zr: String,
    /// Z zero: "top" or "h" (height above the piece's bottom, see `zh`).
    #[serde(default = "d_top")]
    pub zm: String,
    #[serde(default)]
    pub zh: f64,
    /// The piece takes the main stock's place on the machine (the main stock is swapped for it): it has the main stock's
    /// size and work zero, so the machine needs no new XY zero. Only its thickness and material are its own.
    #[serde(default, skip_serializing_if = "is_false")]
    pub same: bool,
}

impl PlugPiece {
    /// The piece as it is cut: a piece that replaces the main stock has its size and zero.
    pub fn effective(&self, main: &Stock) -> PlugPiece {
        if !self.same {
            return self.clone();
        }
        PlugPiece {
            w: main.w,
            h: main.h,
            zr: main.zr.clone(),
            zm: main.zm.clone(),
            zh: main.zh,
            ..self.clone()
        }
    }

    /// The piece as a stock of its own, with its lower-left corner at (0, 0).
    pub fn stock(&self) -> Stock {
        Stock {
            w: self.w,
            h: self.h,
            t: self.t,
            mat: self.mat.clone(),
            cut: String::new(),
            zr: self.zr.clone(),
            zm: self.zm.clone(),
            zh: self.zh,
        }
    }
}

/// A manually placed holding tab, anchored to a shape: `s` is the shape's id (`LoopData::id`; 0 = not given yet),
/// `u`/`v` the tab's position inside that shape's bounding box (0..1, y up from the bottom).
/// The tab sits on the point of the outline nearest to that position, so moving or resizing the shape
/// moves the tab with it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct TabPt {
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    pub s: ObjectId,
    pub u: f64,
    pub v: f64,
}

/// The fingers cut into a rectangle (`joints::make_fingers`): shapes made by one cut share an `id`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct FingerSpec {
    pub id: i64,
    /// Bottom, right, top, left: 0 flat, 1 tabs, 2 slots.
    pub edges: [u8; 4],
    pub width: f64,
    pub clearance: f64,
    /// The thickness (mm) the fingers were cut for.
    pub depth: f64,
    /// Cutter diameter of the dogbone reliefs, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dog: Option<f64>,
    /// How far (mm) the dogbones stop short of the corners, for a press fit (`joints::reliefs_with_undercut`); none = full reliefs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undercut: Option<f64>,
}

/// Original coordinates and point selection of the last editable fillet on a polygon.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Fillet {
    pub source: Vec<i64>,
    pub radius: f64,
    pub corners: Option<Vec<usize>>,
    /// Whether `source` holds the derived points of a curve shape, whose fillet is as fine as its other edits.
    #[serde(default, skip_serializing_if = "is_false")]
    pub curve: bool,
}

/// A shape. Written and read in [`native`] (CV2a), where its wire fields are: a legacy shape exactly as before, a native one
/// as its contour (`cv`) without points.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(try_from = "native::LoopWire")]
pub struct LoopData {
    /// The shape's stable id, unique in the project (`ids::normalize`); 0 = not given yet, and reserved ids (`0`, `>= ids::EXPANDED_ID`) are never saved.
    pub id: ObjectId,
    /// 1 = closed.
    pub c: u8,
    /// Operations using this one geometry: a single id (0 = none) for a shape used by at most one operation, as PutiaCNC
    /// wrote it too, or an array for an outline that several operations share, in the same `op` field.
    pub ops: Vec<OperationId>,
    pub rc: Option<f64>,
    pub cr: Option<f64>,
    pub el: Option<f64>,
    /// A drill point: a tiny shape that only the Drill operation uses (it drills at its centre).
    pub pt: Option<f64>,
    /// The imported file this shape came from (see `ProjectData::groups`), so it can be sized and moved as one.
    pub grp: Option<i64>,
    /// The layer this shape is on (`ProjectData::layers`); none = the first layer.
    pub lay: Option<LayerId>,
    /// How the fingers of this shape were cut, so they can be cut again when the stock thickness changes.
    pub fj: Option<FingerSpec>,
    /// The fillet these points were made with, so its radius can be changed later.
    pub fillet: Option<Box<Fillet>>,
    /// The name the user gave this shape ("Outer edge"); empty = unnamed, the object list shows its kind instead.
    pub name: String,
    /// Hidden from the drawing by the object list (like a hidden layer: operations still cut it).
    pub hide: bool,
    /// Locked by the object list: it cannot be moved or changed.
    pub lock: bool,
    /// Where a profile of this closed shape starts cutting, as a fraction of the way round its outline from its first point (0 to 1);
    /// none = where the generator chooses. A fraction, not a position, so it stays on the shape when the shape is moved, sized or turned.
    pub start: Option<f64>,
    /// The live grid array (`ProjectData::arrays`, by id) this shape is an original of: its copies are cut and drawn with it.
    pub arr: Option<i64>,
    /// Flat list: X0, Y0, X1, Y1, ... in 1/1000 mm. For a native shape, derived from its contour ([`native`]).
    pub pts: Vec<i64>,
    /// Native geometry (CV2a): authoritative while current. Read it through [`LoopData::native`] and change it only with
    /// [`LoopData::set_native`] or [`LoopData::drop_native`]: the field is public only so that struct literals elsewhere can
    /// end in `..Default::default()`. A value set here directly is checked by nothing; once it is not what the shape says, it
    /// is ignored and never saved.
    pub cv: Option<native::Native>,
}

/// Keep single-operation files byte-compatible while allowing several operation references.
mod operation_ids {
    use crate::ids::OperationId;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Ids {
        One(i64),
        Many(Vec<i64>),
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<OperationId>, D::Error> {
        let ids = match Ids::deserialize(d)? {
            Ids::One(0) => vec![],
            Ids::One(id) => vec![id],
            Ids::Many(ids) => ids,
        };
        let mut ids: Vec<_> = ids.into_iter().filter_map(OperationId::from_wire).collect();
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }
    pub fn serialize<S: Serializer>(ids: &[OperationId], s: S) -> Result<S::Ok, S::Error> {
        match ids {
            [] => 0i64.serialize(s),
            [id] => id.serialize(s),
            _ => ids.serialize(s),
        }
    }
}

mod active_operation {
    use crate::ids::OperationId;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<OperationId>, D::Error> {
        Ok(OperationId::from_wire(i64::deserialize(d)?))
    }

    pub fn serialize<S: Serializer>(id: &Option<OperationId>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(id.map_or(0, OperationId::get))
    }
}

impl LoopData {
    pub fn uses_operation(&self, id: OperationId) -> bool {
        id.get() != 0 && self.ops.contains(&id)
    }
    pub fn first_operation(&self) -> Option<OperationId> {
        self.ops.first().copied()
    }
    /// Add a reference without moving geometry out of any other operation.
    pub fn add_operation(&mut self, id: OperationId) -> bool {
        if id.get() == 0 || self.uses_operation(id) {
            return false;
        }
        self.ops.push(id);
        self.ops.sort_unstable();
        true
    }
    pub fn remove_operation(&mut self, id: OperationId) -> bool {
        let n = self.ops.len();
        self.ops.retain(|&o| o != id);
        n != self.ops.len()
    }
    pub fn set_operation(&mut self, id: Option<OperationId>) {
        self.ops.clear();
        if let Some(id) = id {
            self.add_operation(id);
        }
    }

    pub fn path(&self) -> Vec<[i64; 2]> {
        self.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect()
    }
    pub fn closed(&self) -> bool {
        self.c != 0
    }
}

pub use patio_verify::units::Units;

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

fn ninety() -> f64 {
    90.0
}

#[cfg(test)]
mod stock_origin_tests {
    use super::*;

    fn stock(zr: &str, zm: &str, zh: f64) -> Stock {
        Stock {
            w: 120.0,
            h: 80.0,
            t: 18.0,
            mat: "wood".into(),
            cut: String::new(),
            zr: zr.into(),
            zm: zm.into(),
            zh,
        }
    }

    #[test]
    fn work_zero_xy_matches_all_supported_modes_and_fallback() {
        assert_eq!(stock("ll", "top", 0.0).work_zero_xy(), (0.0, 0.0));
        assert_eq!(stock("lr", "top", 0.0).work_zero_xy(), (120.0, 0.0));
        assert_eq!(stock("ul", "top", 0.0).work_zero_xy(), (0.0, 80.0));
        assert_eq!(stock("ur", "top", 0.0).work_zero_xy(), (120.0, 80.0));
        assert_eq!(stock("c", "top", 0.0).work_zero_xy(), (60.0, 40.0));
        assert_eq!(stock("", "top", 0.0).work_zero_xy(), (0.0, 0.0));
        assert_eq!(stock("unknown", "top", 0.0).work_zero_xy(), (0.0, 0.0));
    }

    #[test]
    fn top_z_matches_top_and_height_above_bottom_modes() {
        assert_eq!(stock("ll", "top", 5.0).top_z(), 0.0);
        assert_eq!(stock("ll", "h", 0.0).top_z(), 18.0);
        assert_eq!(stock("ll", "h", 6.5).top_z(), 11.5);
    }

    #[test]
    fn work_zero_xy_agrees_with_emitter_zero_offsets() {
        for zr in ["ll", "lr", "ul", "ur", "c", "", "unknown"] {
            let st = stock(zr, "top", 0.0);
            assert_eq!(st.work_zero_xy(), crate::toolpath::zero_offsets(&st));
        }
    }

    #[test]
    fn small_stock_physical_work_zero_xy_is_not_clamped() {
        let small = |zr: &str, w: f64, h: f64| Stock {
            w,
            h,
            t: 3.0,
            mat: "wood".into(),
            cut: String::new(),
            zr: zr.into(),
            zm: "top".into(),
            zh: 0.0,
        };
        assert_eq!(small("ll", 0.4, 0.2).work_zero_xy(), (0.0, 0.0));
        assert_eq!(small("lr", 0.4, 0.2).work_zero_xy(), (0.4, 0.0));
        assert_eq!(small("ul", 0.4, 0.2).work_zero_xy(), (0.0, 0.2));
        assert_eq!(small("ur", 0.4, 0.2).work_zero_xy(), (0.4, 0.2));
        assert_eq!(small("c", 0.4, 0.2).work_zero_xy(), (0.2, 0.1));
        assert_eq!(small("fallback", 0.4, 0.2).work_zero_xy(), (0.0, 0.0));
        assert_eq!(small("ur", 0.0, 0.0).work_zero_xy(), (0.0, 0.0));
        for zr in ["ll", "lr", "ul", "ur", "c", "", "fallback"] {
            let st = small(zr, 0.4, 0.2);
            assert_eq!(st.work_zero_xy(), crate::toolpath::zero_offsets(&st));
        }
    }
}

//! What the gallery's projects are drawn with: a project with the starter tools, and the few shapes and operations they share.
//! [`tidy`] keeps only the tools a project uses, under fixed ids, so every run writes the same file.
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::linetext;
use patiocnc_core::model::{
    LoopData, OpParams, Operation, ProjectData, ProjectFile, ShapeGroup, TextSpec,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};
use patiocnc_core::text::{text_loops, Align, TextStyle};
use std::f64::consts::PI;

pub type Pt = [f64; 2];

pub const FLAT_6: &str = "6 mm flat end mill";
pub const FLAT_3: &str = "1/8″ flat end mill";
pub const BALL_6: &str = "6 mm ball nose";
pub const BALL_3: &str = "1/8″ ball nose";
pub const VBIT: &str = "60° V-bit (1/4″)";
pub const ENGRAVER: &str = "30° engraving bit (1/8″)";

/// How long the cutters are that cut deeper than three times their diameter. The notes of those projects say so.
const CUTTING_LENGTH: [(&str, f64); 2] = [(FLAT_6, 22.0), (BALL_3, 20.0)];

/// What every project's notes end with.
pub const BEFORE_CUTTING: &str = "\n\nBefore cutting for real\n\
- Check the machine and the tools in the project, and change them to yours.\n\
- Measure the stock and enter its thickness in Job setup. Z0 is on the bed under it, so every depth counts from that thickness.\n\
- Set X0 Y0 at the lower-left corner and Z0 on the bed, and tick \"Air cut\" in each operation for a first run.";

pub struct Sheet {
    pub d: ProjectData,
}

impl Sheet {
    pub fn new(w: f64, h: f64, t: f64, looks: &str, material: &str) -> Self {
        let mut d = shapes::blank_project().data;
        (d.stock.w, d.stock.h, d.stock.t) = (w, h, t);
        (d.stock.mat, d.stock.cut) = (looks.into(), material.into());
        for t in &mut d.tools {
            if let Some((_, long)) = CUTTING_LENGTH.iter().find(|(name, _)| t.name == *name) {
                t.flute = *long;
            }
        }
        Sheet { d }
    }

    pub fn tool(&self, name: &str) -> String {
        let t = self.d.tools.iter().find(|t| t.name == name);
        t.unwrap_or_else(|| panic!("no tool {name}")).id.clone()
    }

    /// A new operation. One as deep as the stock is a cut through it.
    pub fn op(&mut self, name: &str, kind: OpKind, depth: f64, tool: &str) -> OperationId {
        let mut p = shapes::default_op_params(&self.tool(tool));
        p.kind = kind;
        p.depth = depth;
        p.through = depth >= self.d.stock.t;
        p.tabs = kind == OpKind::Outside;
        let id = self.d.new_operation_id();
        self.d.ops.push(Operation {
            name: name.into(),
            id,
            p,
        });
        id
    }

    pub fn set(&mut self, id: OperationId, f: impl FnOnce(&mut OpParams)) {
        let o = self.d.ops.iter_mut().find(|o| o.id == id);
        f(&mut o.expect("an operation of this project").p);
    }

    /// A chamfer `w` wide along the outside or the inside edge of its shapes.
    pub fn chamfer(&mut self, name: &str, w: f64, side: &str) -> OperationId {
        let id = self.op(name, OpKind::Chamfer, w, VBIT);
        self.set(id, |p| p.side = Some(side.into()));
        id
    }

    pub fn add(&mut self, name: &str, mut l: LoopData, ops: &[OperationId]) -> ObjectId {
        l.id = ids::fresh(&mut self.d);
        l.name = name.into();
        for &o in ops {
            l.add_operation(o);
        }
        let id = l.id;
        self.d.loops.push(l);
        id
    }

    /// An outline that stays `by` mm inside another when that one changes.
    pub fn inset(&mut self, source: ObjectId, by: f64, ops: &[OperationId]) -> ObjectId {
        let offset = LinkedOffset {
            source,
            distance_mm: by,
            side: OffsetSide::Inside,
        };
        let made = linked::put(&mut self.d, None, Feature::Offset { offset }, None);
        let made = made.expect("the outline has room for it");
        for l in self.d.loops.iter_mut().filter(|l| made.contains(&l.id)) {
            for &o in ops {
                l.add_operation(o);
            }
        }
        *made.first().expect("one outline")
    }

    fn text_group(&mut self, letters: Vec<LoopData>, spec: TextSpec) {
        let gid = self.d.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        self.d.groups.push(ShapeGroup {
            id: gid,
            name: format!("Text: {}", spec.content),
            locked: false,
            linked: None,
            generated: None,
            text: Some(spec),
        });
        for mut l in letters {
            l.id = ids::fresh(&mut self.d);
            l.grp = Some(gid);
            self.d.loops.push(l);
        }
    }

    /// Editable words in the bundled Inter SemiBold, `cap` high; `at` is on the baseline.
    pub fn text(&mut self, words: &str, cap: f64, spacing: f64, at: Pt, op: OperationId) {
        let style = TextStyle {
            kerning: true,
            ..TextStyle::plain(cap, spacing, Align::Center)
        };
        let font = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
        let letters = text_loops(font, 0, words, style, at, Some(op)).expect("the bundled font");
        self.text_group(letters, spec(words, "Inter SemiBold", style));
    }

    /// Editable words in one of the program's single-line fonts, ending at `at`.
    pub fn line_text(&mut self, words: &str, font: &str, cap: f64, at: Pt, op: OperationId) {
        let style = TextStyle::plain(cap, 0.0, Align::Right);
        let mut letters = linetext::line_text_loops(font, words, style, [0.0; 2], Some(op))
            .expect("a font of the program");
        let b = shapes::bbox_many(&letters).expect("letters");
        for l in &mut letters {
            shapes::translate(l, at[0] - b[2], at[1]);
        }
        let all = linetext::fonts();
        let label = all.iter().find(|f| f.0 == font).expect("its name").1;
        self.text_group(letters, spec(words, label, style));
    }

    pub fn done(mut self, name: &str, notes: &str) -> ProjectFile {
        ids::normalize(&mut self.d);
        self.d.notes = format!("{notes}{BEFORE_CUTTING}");
        self.d.act = self.d.ops.first().map(|o| o.id);
        let mut f = shapes::blank_project();
        f.name = name.into();
        f.data = self.d;
        f
    }
}

fn spec(words: &str, font: &str, style: TextStyle) -> TextSpec {
    TextSpec {
        content: words.into(),
        font: font.into(),
        size: style.size_mm,
        spacing: style.spacing_mm,
        word_spacing: 0.0,
        kerning: style.kerning,
        align: style.align,
        flow: style.flow,
        radius: 0.0,
        arc_deg: 90.0,
        arc_in: false,
        fit_width: 0.0,
        shadow: [0.0, 0.0],
        path: vec![],
        outside: false,
        path_src: None,
    }
}

pub fn poly(pts: &[Pt]) -> LoopData {
    shapes::new_poly(pts, true, None).expect("a drawn outline has points")
}
pub fn line(a: Pt, b: Pt) -> LoopData {
    shapes::new_poly(&[a, b], false, None).expect("a drawn line has points")
}
pub fn rect(at: Pt, size: Pt, r: f64) -> LoopData {
    shapes::new_rect(at, [at[0] + size[0], at[1] + size[1]], r, None)
}
pub fn circle(c: Pt, r: f64) -> LoopData {
    shapes::new_circle(c, r, None)
}

/// Points on an arc, both ends included.
pub fn arc(c: Pt, r: f64, from: f64, to: f64) -> Vec<Pt> {
    let n = ((to - from).abs() / (PI / 60.0)).ceil().max(1.0) as usize;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

/// A polygon with a radius of its own at each corner (0 keeps it sharp).
pub fn rounded(corners: &[(Pt, f64)]) -> Vec<Pt> {
    let n = corners.len();
    let mut out = vec![];
    for (i, &(p, r)) in corners.iter().enumerate() {
        if r <= 0.0 {
            out.push(p);
            continue;
        }
        let unit = |q: Pt| {
            let (x, y) = (q[0] - p[0], q[1] - p[1]);
            let l = x.hypot(y);
            [x / l, y / l]
        };
        let (a, b) = (
            unit(corners[(i + n - 1) % n].0),
            unit(corners[(i + 1) % n].0),
        );
        let half = (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos() / 2.0;
        let mid = [a[0] + b[0], a[1] + b[1]];
        let to = r / half.sin() / mid[0].hypot(mid[1]);
        let c = [p[0] + mid[0] * to, p[1] + mid[1] * to];
        let start =
            (p[1] + a[1] * r / half.tan() - c[1]).atan2(p[0] + a[0] * r / half.tan() - c[0]);
        let end = (p[1] + b[1] * r / half.tan() - c[1]).atan2(p[0] + b[0] * r / half.tan() - c[0]);
        let turn = (end - start + PI).rem_euclid(2.0 * PI) - PI;
        out.extend(arc(c, r, start, start + turn));
    }
    out
}

/// Standard base64 (the project file keeps height maps in it).
pub fn b64(d: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        s.push(A[(n >> 18) as usize & 63] as char);
        s.push(A[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

/// Keeps the tools the operations use, under ids that are the same on every run.
pub fn tidy(mut f: ProjectFile) -> ProjectFile {
    let used: Vec<String> = f
        .data
        .ops
        .iter()
        .flat_map(|o| [Some(o.p.tool.clone()), o.p.tool2.clone(), o.p.rest.clone()])
        .flatten()
        .collect();
    f.data.tools.retain(|t| used.contains(&t.id));
    for t in &mut f.data.tools {
        let words = t.name.to_lowercase();
        let words = words.split(|c: char| !c.is_ascii_alphanumeric());
        let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
        let id = format!("starter-{}", words.join("-"));
        for o in &mut f.data.ops {
            for slot in [Some(&mut o.p.tool), o.p.tool2.as_mut(), o.p.rest.as_mut()] {
                if let Some(slot) = slot.filter(|s| **s == t.id) {
                    slot.clone_from(&id);
                }
            }
        }
        t.id = id;
    }
    f
}

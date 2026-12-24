//! What a program leaves of a blank: the height of the wood at any point, worked out from the final G-code alone. Nothing is
//! sampled or averaged: a height is the lowest the cutters' edges came over that very point, so a ridge a hair wide is still seen
//! by whoever asks at the right place.
use crate::toolpath_hunt::cutter::Cutter;
use crate::toolpath_hunt::gcode;
use patiocnc_core::model::Tool;
use std::collections::HashMap;

pub type P2 = [f64; 2];

/// Side of the squares the moves are sorted into, mm.
const BIN: f64 = 1.0;

struct Cut {
    a: [f64; 3],
    b: [f64; 3],
    tool: usize,
}

/// A piece of stock after its program. The stock's corner is at 0, 0 and its top at 0 (down is negative), as the program has them.
pub struct Blank {
    cuts: Vec<Cut>,
    cutters: Vec<Cutter>,
    bins: HashMap<(i32, i32), Vec<u32>>,
    pub size: [f64; 2],
    pub thick: f64,
    /// What a controller would trip over, and moves with a tool the project does not have.
    pub faults: Vec<String>,
    /// Every move below the top, for whoever wants to judge the cutting itself: start, end, tool (index into the project's tools)
    /// and the feed in mm/min.
    pub moves: Vec<([f64; 3], [f64; 3], usize, f64)>,
}

/// The name a comment gives a tool: the post writes plain ASCII, so the tests name their tools that way.
fn tool_of(tools: &[Tool], name: &str) -> Option<usize> {
    tools.iter().position(|t| t.name == name)
}

impl Blank {
    /// Reads `lines` as a controller does and keeps every move that goes below the top of a `size` by `thick` blank.
    pub fn replay(lines: &[String], tools: &[Tool], size: [f64; 2], thick: f64) -> Blank {
        let text = gcode::read(lines);
        let mut b = Blank {
            cuts: vec![],
            cutters: tools.iter().map(Cutter::new).collect(),
            bins: HashMap::new(),
            size,
            thick,
            faults: text
                .faults
                .iter()
                .map(|(l, s)| format!("line {l}: {s}"))
                .collect(),
            moves: vec![],
        };
        for st in &text.steps {
            if st.a[2].min(st.b[2]) >= 0.0 {
                continue;
            }
            let Some(tool) = st.tool.and_then(|k| tool_of(tools, &text.tools[k])) else {
                b.faults
                    .push(format!("line {}: a cut with an unknown tool", st.line));
                continue;
            };
            b.moves.push((st.a, st.b, tool, st.feed));
            let reach = b.cutters[tool].half_width(-st.a[2].min(st.b[2]));
            let k = b.cuts.len() as u32;
            let (lo, hi) = (
                bin([st.a[0].min(st.b[0]) - reach, st.a[1].min(st.b[1]) - reach]),
                bin([st.a[0].max(st.b[0]) + reach, st.a[1].max(st.b[1]) + reach]),
            );
            for j in lo.1..=hi.1 {
                for i in lo.0..=hi.0 {
                    let c = [(i as f64 + 0.5) * BIN, (j as f64 + 0.5) * BIN];
                    if seg_dist(c, [st.a[0], st.a[1]], [st.b[0], st.b[1]]) <= reach + 0.75 * BIN {
                        b.bins.entry((i, j)).or_default().push(k);
                    }
                }
            }
            b.cuts.push(Cut {
                a: st.a,
                b: st.b,
                tool,
            });
        }
        b
    }

    /// Is there stock at all here (before any cutting)?
    pub fn on(&self, p: P2) -> bool {
        p[0] > 0.0 && p[0] < self.size[0] && p[1] > 0.0 && p[1] < self.size[1]
    }

    /// The top of the wood at `p`: 0 where nothing was cut, minus the thickness where nothing is left.
    pub fn top(&self, p: P2) -> f64 {
        if !self.on(p) {
            return -self.thick;
        }
        let mut z: f64 = 0.0;
        for &k in self.bins.get(&bin(p)).into_iter().flatten() {
            let c = &self.cuts[k as usize];
            if let Some((e, _)) = self.cutters[c.tool].sweep(c.a, c.b, p) {
                z = z.min(e);
            }
        }
        z.max(-self.thick)
    }

    /// Is any wood left at `p`?
    pub fn stands(&self, p: P2) -> bool {
        self.top(p) > -self.thick + 1e-6
    }
}

fn bin(p: P2) -> (i32, i32) {
    ((p[0] / BIN).floor() as i32, (p[1] / BIN).floor() as i32)
}

/// Distance from `p` to the segment `a`-`b`.
pub fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let l2 = x * x + y * y;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * x + (p[1] - a[1]) * y) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * x).hypot(p[1] - a[1] - t * y)
}

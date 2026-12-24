//! What a program leaves of a blank: the height of the wood at any point, worked out from the final G-code alone. Nothing is
//! sampled or averaged: a height is the lowest the cutters' edges came over that very point, so a ridge a hair wide is still seen
//! by whoever asks at the right place.
use crate::toolpath_hunt::cutter::Cutter;
use crate::toolpath_hunt::field::{Grid, Material};
use crate::toolpath_hunt::gcode::{self, How};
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
    /// Every move below the top, in the program's order, for whoever judges the cutting itself (`load`).
    pub moves: Vec<Move>,
}

/// A move below the top of the blank.
pub struct Move {
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// Index into the project's tools.
    pub tool: usize,
    /// 1-based line of the program.
    pub line: usize,
    /// How far it goes down (0 when level or rising), and the minutes it takes (0 for a rapid move).
    pub drop: f64,
    pub time: f64,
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
            b.moves.push(Move {
                a: st.a,
                b: st.b,
                tool,
                line: st.line,
                // (an arc is read as pieces of one move: each takes its share of the drop and the time)
                drop: (st.a[2] - st.b[2]).max(0.0),
                time: match st.how {
                    How::Rapid => 0.0,
                    How::Feed => {
                        let part = (st.b[0] - st.a[0])
                            .hypot(st.b[1] - st.a[1])
                            .hypot(st.b[2] - st.a[2]);
                        part / st.feed.max(1e-9)
                    }
                },
            });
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
}

/// How hard the cutting is on one tool: the most it takes away at once and the fastest it goes down into wood, each with the
/// program's line.
#[derive(Clone, Copy, Debug, Default)]
pub struct Load {
    /// The greatest height of wood one move takes away over one point, mm.
    pub bite: f64,
    pub bite_line: usize,
    /// The fastest the tool goes down while it takes wood, mm/min, over a descent of at least 0.1 mm: moves that follow
    /// each other down count as one, because a move a few hundredths long is only as steep as its last digits say.
    pub down: f64,
    pub down_line: usize,
}

impl Blank {
    /// The moves once more in the program's order, into wood that remembers what is gone: what each tool is asked to take. A
    /// pass depth is kept when no move takes more than that over any point.
    pub fn load(&self) -> Vec<Load> {
        let mut loads = vec![Load::default(); self.cutters.len()];
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for m in &self.moves {
            let r = self.cutters[m.tool].r;
            for p in [m.a, m.b] {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k] - r);
                    hi[k] = hi[k].max(p[k] + r);
                }
            }
        }
        if self.moves.is_empty() {
            return loads;
        }
        let grid = Grid::new([lo[0], lo[1], hi[0], hi[1]], 400_000, 0.04);
        let mut wood = Material::new(grid, self.size[0], self.size[1], self.thick);
        // the descent under way: tool, drop, minutes, first line
        let mut run: Option<(usize, f64, f64, usize)> = None;
        let close = |run: &mut Option<(usize, f64, f64, usize)>, loads: &mut Vec<Load>| {
            if let Some((tool, drop, time, line)) = run.take() {
                let rate = if time > 0.0 {
                    drop / time
                } else {
                    f64::INFINITY
                };
                if drop >= 0.1 && rate > loads[tool].down {
                    (loads[tool].down, loads[tool].down_line) = (rate, line);
                }
            }
        };
        for m in &self.moves {
            let mut bite = 0.0f64;
            wood.cut(&self.cutters[m.tool], m.a, m.b, |t| {
                bite = bite.max(t.before - t.edge);
            });
            let l = &mut loads[m.tool];
            if bite > l.bite {
                (l.bite, l.bite_line) = (bite, m.line);
            }
            // a hair of wood is the last pass's own ridge, not a plunge
            if bite > 0.02 && m.drop > 0.0 {
                match &mut run {
                    Some((tool, drop, time, _)) if *tool == m.tool => {
                        *drop += m.drop;
                        *time += m.time;
                    }
                    _ => {
                        close(&mut run, &mut loads);
                        run = Some((m.tool, m.drop, m.time, m.line));
                    }
                }
            } else {
                close(&mut run, &mut loads);
            }
        }
        close(&mut run, &mut loads);
        loads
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

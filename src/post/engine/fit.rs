//! Step 1: which runs of short cuts become arcs.
use super::{Fit, Renderer, State};
use crate::arcs::{self, Item};
use crate::i18n::tr;
use crate::post::template::Word;
use crate::post::{ArcCandidate, ArcGuard, ArcSupport, PostError};
use crate::program::Event;

/// Steps of the arc guard's pass between two looks: each fitted arc it meets is proved against the V-carve's geometry, which
/// takes far longer than writing an event.
const GUARD_STOP_EVERY: usize = 256;

impl<'a> Renderer<'a> {
    /// Which runs become arcs (step 1).
    pub(super) fn plan_arcs(
        &mut self,
        arcs_on: bool,
        guard: Option<&mut dyn ArcGuard>,
        notes: &mut Vec<String>,
    ) -> Result<(Vec<Fit>, usize, usize), PostError> {
        let m = &self.prog.meta;
        if !arcs_on && m.troch.is_empty() {
            return Ok((vec![], 0, 0));
        }
        if self.pkg.caps.arcs == ArcSupport::None {
            notes.push(tr("This post writes no arcs (G2/G3): circles and trochoidal loops stay as short straight moves.").to_string());
            return Ok((vec![], 0, 0));
        }
        let n = self.prog.events.len();
        let ranges: Vec<(usize, usize)> = if arcs_on {
            vec![(0, n)]
        } else {
            m.troch.clone()
        };
        let (xf, yf) = (
            self.pkg.words[Word::X.idx()].format,
            self.pkg.words[Word::Y.idx()].format,
        );
        let dec = self.pkg.words[Word::I.idx()]
            .format
            .decimals(self.inch)
            .unwrap_or(12) as usize;
        let sweep = arcs::max_sweep(self.pkg.caps.max_arc_sweep);
        let (inch, k) = (self.inch, self.k);
        let rd = |f: &crate::post::text::Format, v: Option<f64>| v.map(|v| f.value(v, inch, k));
        let mut fits = Vec::new();
        let mut count = 0;
        let mut items: Vec<Item> = Vec::new();
        let mut from: Vec<usize> = Vec::new();
        // the program's own position (work mm) up to the range being planned: where the tool is when the range starts
        let (mut px, mut py, mut walked) = (None, None, 0usize);
        for (a, b) in ranges {
            items.clear();
            from.clear();
            for e in &self.prog.events[walked.min(a)..a] {
                let to = match e {
                    Event::Rapid { to } | Event::Feed { to, .. } => Some(to),
                    Event::Arc(c) => Some(&c.to),
                    Event::ProgramEnd { park: Some(p) } => Some(p),
                    _ => None,
                };
                if let Some(to) = to {
                    px = to.x().or(px);
                    py = to.y().or(py);
                }
            }
            walked = walked.max(a);
            let start = match (rd(&xf, px), rd(&yf, py)) {
                (Some(x), Some(y)) => Some([x, y]),
                _ => None,
            };
            for i in a..b.min(n) {
                self.look(i - a)?;
                match &self.prog.events[i] {
                    Event::Feed { to, write_feed, .. }
                        if to.z().is_none() && (to.x().is_some() || to.y().is_some()) =>
                    {
                        items.push(Item::Cut {
                            x: rd(&xf, to.x()),
                            y: rd(&yf, to.y()),
                            f: *write_feed,
                        });
                        from.push(i);
                    }
                    Event::Feed { to, .. } | Event::Rapid { to } => {
                        items.push(Item::Other {
                            x: rd(&xf, to.x()),
                            y: rd(&yf, to.y()),
                        });
                        from.push(i);
                    }
                    Event::Arc(c) => {
                        items.push(Item::Other {
                            x: rd(&xf, c.to.x()),
                            y: rd(&yf, c.to.y()),
                        });
                        from.push(i);
                    }
                    // any other event: each line it writes breaks a run, but gives no position: the position comes from the program's
                    // moves only, never from X/Y words in a stop message or a tool name; an event that writes no line is not there for
                    // the fitter
                    _ => {
                        let mut s = Renderer {
                            pkg: self.pkg,
                            prog: self.prog,
                            props: self.props,
                            inch,
                            k,
                            st: State::default(),
                            lines: vec![],
                            source: vec![],
                            planning: true,
                            tools: self.tools,
                            tool_k: self.tools.partition_point(|&t| t < i),
                            scratch: String::new(),
                            script: None,
                            script_notes: vec![],
                            script_bytes: 0,
                            dropped_dwells: 0,
                            stop: self.stop,
                        };
                        s.event(i)?;
                        for _ in &s.lines {
                            items.push(Item::Other { x: None, y: None });
                            from.push(i);
                        }
                    }
                }
            }
            let fitted = arcs::fit_items_until(&items, start, dec, k, sweep, self.stop);
            let Some(fitted) = fitted else {
                return Err(self.stopped());
            };
            for f in fitted {
                fits.push(Fit {
                    first: from[f.first],
                    last: from[f.last],
                    end: f.end,
                    ij: f.ij,
                    cw: f.cw,
                });
                count += 1;
            }
        }
        fits.sort_by_key(|f| f.first);
        if let Some(g) = guard {
            if !fits.is_empty() {
                let zf = self.pkg.words[Word::Z.idx()].format;
                let mut kept: Vec<Fit> = Vec::with_capacity(fits.len());
                let mut fi = 0usize;
                let mut i = 0usize;
                let mut cur_op: Option<usize> = None;
                let mut cur_tool = String::new();
                let mut pos = [0.0_f64; 3];
                let mut has_pos = [false; 3];
                let ev = &self.prog.events;
                let mut steps = 0usize;
                while i < n {
                    if steps.is_multiple_of(GUARD_STOP_EVERY) && (self.stop)() {
                        return Err(self.stopped());
                    }
                    steps += 1;
                    if let Some(f) = fits.get(fi).filter(|f| f.first == i) {
                        let accepted = if has_pos[0] && has_pos[1] && has_pos[2] {
                            let start_mm = [pos[0], pos[1]];
                            let end_mm = [f.end[0] * k, f.end[1] * k];
                            let center_mm = [pos[0] + f.ij[0] * k, pos[1] + f.ij[1] * k];
                            let rad =
                                (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                            let mut max_sag = 0.0_f64;
                            let mut p_cur = start_mm;
                            for e_sub in &ev[f.first..=f.last] {
                                if let Event::Feed { to, .. } = e_sub {
                                    let nx = rd(&xf, to.x()).map_or(p_cur[0], |v| v * k);
                                    let ny = rd(&yf, to.y()).map_or(p_cur[1], |v| v * k);
                                    let mid = [0.5 * (p_cur[0] + nx), 0.5 * (p_cur[1] + ny)];
                                    let dm = (mid[0] - center_mm[0]).hypot(mid[1] - center_mm[1]);
                                    max_sag = max_sag.max((rad - dm).abs());
                                    p_cur = [nx, ny];
                                }
                            }
                            let cand = ArcCandidate {
                                op: cur_op,
                                tool_id: &cur_tool,
                                start_work_mm: start_mm,
                                end_work_mm: end_mm,
                                center_work_mm: center_mm,
                                z_work_mm: pos[2],
                                cw: f.cw,
                                max_chord_sagitta_mm: max_sag,
                            };
                            g.accept_arc(&cand)
                        } else {
                            true
                        };
                        fi += 1;
                        if accepted {
                            kept.push(*f);
                            pos[0] = f.end[0] * k;
                            pos[1] = f.end[1] * k;
                            i = f.last + 1;
                            continue;
                        }
                        // Rejected locally: fall through and process events f.first..=f.last as linear moves.
                    }
                    match &ev[i] {
                        Event::OperationStart { index, .. } => cur_op = Some(*index),
                        Event::OperationEnd { .. } => cur_op = None,
                        Event::ToolChange { tool } => cur_tool = tool.id.clone(),
                        Event::Rapid { to } => {
                            if let Some(x) = rd(&xf, to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        Event::Feed { to, .. } => {
                            let prev = pos;
                            let prev_ok = has_pos[0] && has_pos[1] && has_pos[2];
                            if let Some(x) = rd(&xf, to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                            if prev_ok && has_pos[0] && has_pos[1] && has_pos[2] {
                                g.observe_linear(cur_op, &cur_tool, prev, pos);
                            }
                        }
                        Event::Arc(c) => {
                            if let Some(x) = rd(&xf, c.to.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, c.to.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, c.to.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        Event::ProgramEnd { park: Some(p) } => {
                            if let Some(x) = rd(&xf, p.x()) {
                                pos[0] = x * k;
                                has_pos[0] = true;
                            }
                            if let Some(y) = rd(&yf, p.y()) {
                                pos[1] = y * k;
                                has_pos[1] = true;
                            }
                            if let Some(z) = rd(&zf, p.z()) {
                                pos[2] = z * k;
                                has_pos[2] = true;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                count = kept.len();
                fits = kept;
            }
        }
        Ok(if arcs_on {
            (fits, 0, count)
        } else {
            (fits, count, 0)
        })
    }
}

//! One template line: its literal text, words by their modes, and values.
use super::{Ev, Renderer};
use crate::post::manifest::Mode;
use crate::post::template::{Filter, Line, Part, Var, Word};
use crate::post::{text, CommentStyle};
use std::borrow::Cow;

const MOTION: [&str; 4] = ["G0", "G1", "G2", "G3"];

impl<'a> Renderer<'a> {
    /// One template line, or `None` when it is left out (its placeholders have no value).
    pub(super) fn line(&mut self, line: &Line, ev: &Ev, style: CommentStyle) -> Option<String> {
        let (mut seen, mut any) = (0, false);
        let mut out = String::with_capacity(40);
        if line.comment {
            let mut inner = String::new();
            self.parts(&line.parts, ev, &mut inner, &mut seen, &mut any);
            if seen > 0 && !any {
                return None;
            }
            return text::comment_line(style, &inner);
        }
        self.parts(&line.parts, ev, &mut out, &mut seen, &mut any);
        if let Some((gap, inside)) = &line.inline {
            if style != CommentStyle::None {
                let mut inner = String::new();
                self.parts(inside, ev, &mut inner, &mut seen, &mut any);
                out.push_str(gap);
                match style {
                    CommentStyle::Paren => {
                        out.push('(');
                        out.push_str(&inner);
                        out.push(')');
                    }
                    _ => {
                        out.push_str("; ");
                        out.push_str(inner.trim());
                    }
                }
            }
        }
        if seen > 0 && !any {
            return None;
        }
        Some(out)
    }

    fn parts(
        &mut self,
        parts: &[Part],
        ev: &Ev,
        out: &mut String,
        seen: &mut usize,
        any: &mut bool,
    ) {
        for p in parts {
            match p {
                Part::Lit(s) => out.push_str(s),
                Part::G { lead } => {
                    *seen += 1;
                    let c = ev.motion;
                    if self.pkg.always[c] || self.st.motion != Some(c) {
                        if !out.is_empty() {
                            out.push_str(lead);
                        }
                        out.push_str(MOTION[c]);
                        self.st.motion = Some(c);
                        *any = true;
                    }
                }
                Part::Word { w, park, lead } => {
                    *seen += 1;
                    if self.word(*w, *park, ev, lead, out) {
                        *any = true;
                    }
                }
                Part::Var { v, filter, lead } => {
                    *seen += 1;
                    if let Some(t) = self.var(*v, ev) {
                        if !out.is_empty() {
                            out.push_str(lead);
                        }
                        match filter {
                            Filter::None => out.push_str(&t),
                            Filter::Comment => out.push_str(&text::comment_text(&t)),
                            Filter::Plain => out.push_str(&text::plain_text(&t)),
                        }
                        *any = true;
                    }
                }
            }
        }
    }

    /// A word: written (with the whitespace before it) or not, by its mode.
    fn word(&mut self, w: Word, park: bool, ev: &Ev, lead: &str, out: &mut String) -> bool {
        let def = self.pkg.words[w.idx()];
        // the value, whether the event gives it, and whether it is already in the output units
        let (v, given, in_units) = match w {
            Word::X | Word::Y | Word::Z => {
                let a = w.idx();
                if park {
                    match ev.park.and_then(|p| p.get(a)) {
                        Some(v) => (v, true, false),
                        None => match self.st.pos[a] {
                            Some(v) => (v, false, false),
                            None => return false,
                        },
                    }
                } else if let (Some(e), true) = (ev.end_units, a < 2) {
                    (e[a], true, true)
                } else {
                    match ev.target[a] {
                        Some(v) => (v, ev.given & (1 << a) != 0, false),
                        None => return false,
                    }
                }
            }
            Word::I | Word::J => match ev.ij {
                Some((ij, u)) => (ij[w.idx() - 3], true, u),
                None => return false,
            },
            Word::F => match ev.feed {
                Some((f, g)) => (f, g, false),
                None => return false,
            },
            Word::S => match ev.rpm {
                Some(r) => (r, true, false),
                None => return false,
            },
            Word::P => match ev.dwell {
                Some(d) => (d, true, false),
                None => return false,
            },
        };
        if def.mode == Mode::AsGiven && !given {
            return false;
        }
        // a modal axis forgotten at a reset is written again on the next move along it only: X and Y with a move across, Z with a move up
        // or down, so that a reset never adds an axis to a move (the park's words are the park)
        if def.mode == Mode::Modal && !park && self.st.last[w.idx()].is_none() {
            let along = match w {
                Word::X | Word::Y => ev.given & 0b011 != 0,
                Word::Z => ev.given & 0b100 != 0,
                _ => true,
            };
            if !along {
                return false;
            }
        }
        let start = out.len();
        if !out.is_empty() {
            out.push_str(lead);
        }
        let word_at = out.len();
        out.push(w.letter());
        def.format.write(out, v, self.inch, self.k, in_units);
        if def.mode == Mode::Modal {
            let last = &mut self.st.last[w.idx()];
            if last.as_deref() == Some(&out[word_at..]) {
                out.truncate(start);
                return false;
            }
            match last {
                Some(s) => {
                    s.clear();
                    s.push_str(&out[word_at..]);
                }
                None => *last = Some(out[word_at..].to_string()),
            }
        }
        true
    }

    fn var<'b>(&'b mut self, v: Var, ev: &'b Ev) -> Option<Cow<'b, str>> {
        let num = |n: usize| -> Cow<str> { Cow::Owned(n.to_string()) };
        Some(match v {
            Var::Units => Cow::Borrowed(if self.inch { "G20" } else { "G21" }),
            Var::Wcs => Cow::Borrowed(self.prog.meta.wcs),
            Var::Text => Cow::Borrowed(ev.text?),
            Var::Message => Cow::Borrowed(ev.message?),
            Var::SectionNumber => num(ev.section?.0 + 1),
            Var::SectionName => Cow::Borrowed(ev.section?.1),
            Var::ToolNumber => num(ev.tool?.number as usize),
            Var::ToolOffset => {
                let t = ev.tool?;
                num(t.length_offset.unwrap_or(t.number) as usize)
            }
            Var::ToolName => Cow::Borrowed(&ev.tool?.name),
            Var::NextToolNumber => num(ev.next_tool?.number as usize),
            Var::NextToolOffset => {
                let t = ev.next_tool?;
                num(t.length_offset.unwrap_or(t.number) as usize)
            }
            Var::NextToolName => Cow::Borrowed(&ev.next_tool?.name),
            Var::Prop(p) => {
                self.scratch.clear();
                use std::fmt::Write;
                let _ = write!(self.scratch, "{}", self.props[p]);
                Cow::Borrowed(&self.scratch)
            }
        })
    }
}

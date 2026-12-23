//! Step 2: each event of the program, and each fitted arc, to its handler.
use super::{Ev, Fit, Renderer, State};
use crate::post::manifest::Mode;
use crate::post::template::{Flag, Handler, Word};
use crate::post::{DwellUnit, PostError, SpindleCtl};
use crate::program::{CommentKind, DwellWhy, Event, Xyz};

impl<'a> Renderer<'a> {
    /// A fitted arc through `on_circular`, from the event of its first cut.
    pub(super) fn arc(&mut self, f: &Fit) -> Result<(), PostError> {
        let Event::Feed {
            feed, write_feed, ..
        } = &self.prog.events[f.first]
        else {
            return Err(self.err("an arc must start at a cut".into()));
        };
        let ev = Ev {
            target: [None, None, self.st.pos[2]],
            given: 0b011,
            end_units: Some(f.end),
            ij: Some((f.ij, true)),
            motion: if f.cw { 2 } else { 3 },
            feed: Some((*feed, *write_feed)),
            ..Ev::default()
        };
        self.handler(Handler::Circular, &ev, f.first)
    }

    /// Event `i` through its handler (step 2).
    pub(super) fn event(&mut self, i: usize) -> Result<(), PostError> {
        let (prog, pkg) = (self.prog, self.pkg);
        let caps = &pkg.caps;
        let target = |st: &State, to: &Xyz| {
            let mut t = st.pos;
            for (a, v) in t.iter_mut().enumerate() {
                if let Some(x) = to.get(a) {
                    *v = Some(x);
                }
            }
            t
        };
        let given =
            |to: &Xyz| (0..3).fold(0u8, |m, a| if to.get(a).is_some() { m | 1 << a } else { m });
        match &prog.events[i] {
            Event::Comment { text, kind } => {
                let f = match kind {
                    CommentKind::Info => Flag::Info,
                    CommentKind::Operation => Flag::Operation,
                    CommentKind::Pass => Flag::Pass,
                    CommentKind::Warning => Flag::Warning,
                };
                self.handler(
                    Handler::Comment,
                    &Ev {
                        flags: f.bit(),
                        text: Some(text),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::Setup => self.handler(Handler::Open, &Ev::default(), i),
            Event::OperationStart { index, name } => {
                // a section start changes nothing on the machine: the modal words go on (VCarve's form)
                self.st.section = (*index, name.clone());
                self.handler(
                    Handler::Section,
                    &Ev {
                        section: Some((*index, name)),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::OperationEnd { index } => {
                let name = if self.st.section.0 == *index {
                    std::mem::take(&mut self.st.section.1)
                } else {
                    String::new()
                };
                self.handler(
                    Handler::SectionEnd,
                    &Ev {
                        section: Some((*index, &name)),
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::ToolChange { tool } => {
                self.st.forget();
                let k = self.tool_k;
                self.tool_k += 1;
                let next = self.tools.get(k + 1).and_then(|&j| match &prog.events[j] {
                    Event::ToolChange { tool } => Some(&**tool),
                    _ => None,
                });
                // the speed this tool starts at: the spindle start that follows, before the next move
                let rpm = prog.events[i + 1..]
                    .iter()
                    .take_while(|e| {
                        !matches!(
                            e,
                            Event::Rapid { .. }
                                | Event::Feed { .. }
                                | Event::Arc(_)
                                | Event::ToolChange { .. }
                                | Event::ProgramEnd { .. }
                        )
                    })
                    .find_map(|e| match e {
                        Event::SpindleOn { rpm } => Some(*rpm),
                        _ => None,
                    });
                let flags = if k == 0 { Flag::First.bit() } else { 0 }
                    | if next.is_some() {
                        Flag::HasNext.bit()
                    } else {
                        0
                    };
                let ev = Ev {
                    flags,
                    tool: Some(tool),
                    next_tool: next,
                    rpm,
                    ..Ev::default()
                };
                // with a manual change the stop before it tells the operator; a tool changer must be told
                if caps.tool_change_halts() {
                    self.must_write(
                        Handler::SectionTool,
                        &ev,
                        i,
                        "changes the tool",
                        "on_section_tool",
                    )
                } else {
                    self.handler(Handler::SectionTool, &ev, i)
                }
            }
            Event::SpindleOn { rpm } => {
                if caps.spindle == SpindleCtl::Manual {
                    return Err(self.err("the program starts the spindle, but this post's spindle is run by hand (caps.spindle = \"manual\"): the generator must ask the operator with a stop".into()));
                }
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: Flag::SpindleOn.bit(),
                        rpm: Some(*rpm),
                        ..Ev::default()
                    },
                    i,
                    "starts the spindle",
                    "on_command ?spindle_on",
                )
            }
            Event::SpindleOff => {
                if caps.spindle == SpindleCtl::Manual {
                    return Err(self.err("the program stops the spindle, but this post's spindle is run by hand (caps.spindle = \"manual\")".into()));
                }
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: Flag::SpindleOff.bit(),
                        ..Ev::default()
                    },
                    i,
                    "stops the spindle",
                    "on_command ?spindle_off",
                )
            }
            Event::Dwell { seconds, why } => {
                let dwell = match caps.dwell {
                    DwellUnit::Seconds => Some(*seconds),
                    DwellUnit::Milliseconds => Some(seconds * 1000.0),
                    DwellUnit::None => None,
                };
                let flags = match why {
                    DwellWhy::SpinUp => Flag::SpinUp,
                    DwellWhy::Requested => Flag::Requested,
                }
                .bit();
                // the scratch renderers of the arc plan do not count
                if dwell.is_none() && *why == DwellWhy::Requested && !self.planning {
                    self.dropped_dwells += 1;
                }
                self.handler(
                    Handler::Dwell,
                    &Ev {
                        flags,
                        dwell,
                        ..Ev::default()
                    },
                    i,
                )
            }
            Event::Rapid { to } => {
                let ev = Ev {
                    target: target(&self.st, to),
                    given: given(to),
                    motion: 0,
                    ..Ev::default()
                };
                self.handler(Handler::Rapid, &ev, i)?;
                self.st.moved(to);
                Ok(())
            }
            Event::Feed {
                to,
                feed,
                write_feed,
            } => {
                // a cut that moves no axis only sets the feed: with a modal F the next cut writes it (as VCarve does), so no line of its own
                if to.is_empty() && pkg.words[Word::F.idx()].mode == Mode::Modal {
                    return Ok(());
                }
                let ev = Ev {
                    target: target(&self.st, to),
                    given: given(to),
                    motion: 1,
                    feed: Some((*feed, *write_feed)),
                    ..Ev::default()
                };
                self.handler(Handler::Linear, &ev, i)?;
                self.st.moved(to);
                Ok(())
            }
            Event::Arc(a) => {
                let (Some(x0), Some(y0)) = (self.st.pos[0], self.st.pos[1]) else {
                    return Err(self.err(
                        "an arc before the program has given X and Y: its start is unknown".into(),
                    ));
                };
                let ev = Ev {
                    target: target(&self.st, &a.to),
                    given: given(&a.to),
                    motion: if a.cw { 2 } else { 3 },
                    ij: Some(([a.center[0] - x0, a.center[1] - y0], false)),
                    feed: Some((a.feed, a.write_feed)),
                    ..Ev::default()
                };
                self.handler(Handler::Circular, &ev, i)?;
                self.st.moved(&a.to);
                Ok(())
            }
            Event::Stop { message, optional } => {
                self.st.forget();
                let (f, key) = if *optional {
                    (Flag::OptionalStop, "on_command ?optional_stop")
                } else {
                    (Flag::Stop, "on_command ?stop")
                };
                self.must_write(
                    Handler::Command,
                    &Ev {
                        flags: f.bit(),
                        message: Some(message),
                        ..Ev::default()
                    },
                    i,
                    "stops for the operator",
                    key,
                )
            }
            Event::ProgramEnd { park } => {
                self.handler(
                    Handler::Close,
                    &Ev {
                        park: park.as_ref(),
                        ..Ev::default()
                    },
                    i,
                )?;
                if let Some(p) = park {
                    self.st.moved(p);
                }
                Ok(())
            }
        }
    }

    /// `handler` for an event the machine must not miss (a spindle start or stop, a stop for the operator, a tool change the controller
    /// makes): a handler must emit a line for it.
    fn must_write(
        &mut self,
        h: Handler,
        ev: &Ev,
        src: usize,
        what: &str,
        key: &str,
    ) -> Result<(), PostError> {
        let n = self.lines.len();
        self.handler(h, ev, src)?;
        if let Some(script) = &self.pkg.script {
            if let Some(line) = script.handlers[h.idx()] {
                if !self.planning
                    && self.lines[n..]
                        .iter()
                        .all(|l| l.trim_start().starts_with(['(', ';']))
                {
                    return Err(PostError { file: script.file.clone(), line: Some(line),
                        message: format!("the program {what} (event {src}), but {key} writes no command for it: add a block for it") });
                }
            }
        }
        if self.lines.len() == n {
            return Err(self.err(format!("the program {what} (event {src}), but {key} writes nothing for it: add a line for it")));
        }
        Ok(())
    }
}

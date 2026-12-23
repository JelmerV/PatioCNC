//! One event through its handler: the script's function when it has one, else the template's lines.
use super::{Ev, Renderer};
use crate::post::script::{self, Effect, Script};
use crate::post::template::{Cond, Handler, Line, Part, Var};
use crate::post::{text, CommentStyle, PostError, PropValue};
use crate::program::ToolRef;
use rhai::{Dynamic, Map};

impl Ev<'_> {
    fn script_data(&self, h: Handler, unit_factor: f64) -> Result<Map, &'static str> {
        let text_bytes = self.text.map_or(0, str::len)
            + self.message.map_or(0, str::len)
            + self.section.map_or(0, |(_, name)| name.len())
            + self.tool.map_or(0, |t| t.name.len())
            + self.next_tool.map_or(0, |t| t.name.len());
        if text_bytes > script::STRING_BYTES {
            return Err("event text exceeds the script data limit");
        }

        let tool = |t: &ToolRef| {
            script::map([
                ("number", i64::from(t.number).into()),
                ("offset", i64::from(t.offset()).into()),
                ("name", t.name.as_str().into()),
            ])
        };
        let flags: Map = h
            .flags()
            .map(|(name, flag)| (name.into(), (self.flags & flag.bit() != 0).into()))
            .collect();
        let mut map = script::map([("flags", flags.into())]);
        match h {
            Handler::Open => {}
            Handler::Section | Handler::SectionEnd => {
                if let Some((index, name)) = self.section {
                    map.insert(
                        "section".into(),
                        script::map([
                            ("number", ((index + 1) as i64).into()),
                            ("name", name.into()),
                        ])
                        .into(),
                    );
                }
            }
            Handler::SectionTool => {
                map.insert(
                    "tool".into(),
                    self.tool.map_or(Dynamic::UNIT, |t| tool(t).into()),
                );
                map.insert(
                    "next_tool".into(),
                    self.next_tool.map_or(Dynamic::UNIT, |t| tool(t).into()),
                );
                map.insert("rpm".into(), script::number(self.rpm));
            }
            Handler::Rapid | Handler::Linear | Handler::Circular => {
                let mut target = self.target;
                if let Some([x, y]) = self.end_units {
                    target[0] = Some(x * unit_factor);
                    target[1] = Some(y * unit_factor);
                }
                for (i, (axis, given)) in [("x", "x_given"), ("y", "y_given"), ("z", "z_given")]
                    .into_iter()
                    .enumerate()
                {
                    map.insert(axis.into(), script::number(target[i]));
                    map.insert(given.into(), (self.given & (1 << i) != 0).into());
                }
                if h != Handler::Rapid {
                    map.insert("feed".into(), script::number(self.feed.map(|(f, _)| f)));
                    map.insert(
                        "write_feed".into(),
                        self.feed.is_some_and(|(_, g)| g).into(),
                    );
                }
                if let Some(([i, j], fitted)) = self.ij {
                    let k = if fitted { unit_factor } else { 1.0 };
                    map.insert("i".into(), (i * k).into());
                    map.insert("j".into(), (j * k).into());
                    map.insert("clockwise".into(), (self.motion == 2).into());
                }
            }
            Handler::Dwell => {
                map.insert("dwell".into(), script::number(self.dwell));
            }
            Handler::Command => {
                map.insert("rpm".into(), script::number(self.rpm));
                map.insert(
                    "message".into(),
                    self.message.map_or(Dynamic::UNIT, Into::into),
                );
            }
            Handler::Comment => {
                map.insert("text".into(), self.text.map_or(Dynamic::UNIT, Into::into));
            }
            Handler::Close => {
                let park = |i| script::number(self.park.and_then(|p| p.get(i)));
                map.insert(
                    "park".into(),
                    script::map([("x", park(0)), ("y", park(1)), ("z", park(2))]).into(),
                );
            }
        }
        Ok(map)
    }
}

impl<'a> Renderer<'a> {
    /// The first choice is a named script function. Templates remain the fallback for the other handlers.
    pub(super) fn handler(&mut self, h: Handler, ev: &Ev, src: usize) -> Result<(), PostError> {
        let pkg = self.pkg;
        if let Some(script) = &pkg.script {
            if let Some(line) = script.handlers[h.idx()] {
                if self.planning {
                    // A scripted non-motion event is an arc boundary. Never execute it while planning.
                    self.lines.push(String::new());
                    self.source.push(Some(src));
                } else {
                    self.script_handler(script, h, ev, src, line)?;
                }
                return Ok(());
            }
        }
        for line in &pkg.templates[h.idx()].lines {
            if let Some(l) = self.template_line(line, ev) {
                self.lines.push(l);
                self.source.push(Some(src));
            }
        }
        Ok(())
    }

    fn template_line(&mut self, line: &Line, ev: &Ev) -> Option<String> {
        if let Some((c, neg)) = line.cond {
            let on = match c {
                Cond::Prop(p) => matches!(self.props[p], PropValue::Bool(true)),
                Cond::Flag(f) => ev.flags & f.bit() != 0,
            };
            if on == neg {
                return None;
            }
        }
        let style = self.pkg.caps.comments;
        if line.comment && style == CommentStyle::None {
            return None;
        }
        self.line(line, ev, style)
    }

    fn script_handler(
        &mut self,
        script: &Script,
        h: Handler,
        ev: &Ev,
        src: usize,
        handler_line: usize,
    ) -> Result<(), PostError> {
        let fail = |line: Option<usize>, message| PostError {
            file: script.file.clone(),
            line: line.or(Some(handler_line)),
            message: format!("{} (event {src}): {message}", h.key()),
        };
        let event = ev
            .script_data(h, self.k)
            .map_err(|e| fail(None, e.into()))?;
        let runtime = self
            .script
            .as_ref()
            .ok_or_else(|| fail(None, "script runtime is unavailable".into()))?;
        let requests = runtime
            .run(script, h, event)
            .map_err(|e| fail(script::error_line(&e), script::error_message(&e)))?;
        for request in requests {
            let fail = |msg| fail(request.line, msg);
            let line = match request.effect {
                Effect::Block => {
                    let origin = crate::post::template::Origin {
                        file: &script.file,
                        line: request.line,
                    };
                    let block =
                        crate::post::template::parse(&request.text, h, &self.pkg.props, &origin)
                            .map_err(|e| fail(e.message))?;
                    let Some(line) = block.lines.first() else {
                        continue;
                    };
                    for p in line
                        .parts
                        .iter()
                        .chain(line.inline.iter().flat_map(|(_, parts)| parts))
                    {
                        if let Part::Var {
                            v: Var::Prop(i), ..
                        } = p
                        {
                            let prop = &self.pkg.props[*i];
                            crate::post::props::check(prop, true, &self.props[*i]).map_err(
                                |e| fail(format!("property {}: {}", prop.key, e.message())),
                            )?;
                        }
                    }
                    self.template_line(line, ev)
                }
                Effect::Comment => {
                    text::comment_line(self.pkg.caps.comments, &text::comment_text(&request.text))
                }
                Effect::Warning => {
                    script::count_written(&mut self.script_bytes, &request.text)
                        .map_err(|e| fail(e.into()))?;
                    self.script_notes.push(request.text.to_string());
                    continue;
                }
            };
            if let Some(l) = line.filter(|l| !l.trim().is_empty()) {
                script::count_written(&mut self.script_bytes, &l).map_err(|e| fail(e.into()))?;
                self.lines.push(l);
                self.source.push(Some(src));
            }
        }
        Ok(())
    }
}

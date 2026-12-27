//! What a machine's spindle speed and feeds hold a tool to, and in what words.
use super::{Tool, Units};
use crate::i18n::tr_f;
use serde::Serialize;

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
    /// What [`Limits::hold`] changes of `t`, the feeds in `units` a minute.
    pub fn held(&self, t: &Tool, units: Units) -> Held {
        let h = self.hold(t);
        let (per, un) = (units.factor(), units.name());
        let dec = if units == Units::Imperial { 4 } else { 2 };
        let n = |v: f64| crate::toolpath::num(crate::toolpath::to_fixed(v, dec));
        let mut w: Vec<String> = vec![];
        if h.rpm != t.rpm {
            let args: [(&str, &dyn std::fmt::Display); 2] = [("v", &n(h.rpm)), ("tool", &n(t.rpm))];
            w.push(tr_f("spindle {v} rpm (tool: {tool})", &args));
        }
        if h.feed != t.feed {
            let args: [(&str, &dyn std::fmt::Display); 3] = [
                ("v", &n(h.feed / per)),
                ("un", &un),
                ("tool", &n(t.feed / per)),
            ];
            w.push(tr_f("feed {v} {un}/min (tool: {tool})", &args));
        }
        if h.plunge != t.plunge {
            let args: [(&str, &dyn std::fmt::Display); 3] = [
                ("v", &n(h.plunge / per)),
                ("un", &un),
                ("tool", &n(t.plunge / per)),
            ];
            w.push(tr_f("plunge {v} {un}/min (tool: {tool})", &args));
        }
        let strain = if h.rpm > t.rpm {
            Some(Strain::Faster(h.rpm))
        } else if h.rpm < t.rpm && h.feed * t.rpm > t.feed * h.rpm * (1.0 + 1e-9) {
            Some(Strain::ThickerChips(h.rpm))
        } else {
            None
        };
        Held {
            what: w.join(", "),
            strain,
        }
    }
}

/// What a machine's limits held of a tool's speed and feeds.
/// Serialized as its words, which hold every value that makes a strain.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Held {
    /// In words ("spindle 11000 rpm (tool: 12000), feed ..."); empty when nothing was held.
    pub what: String,
    /// How that is hard on the tool. Slower feeds alone are not.
    #[serde(skip)]
    pub strain: Option<Strain>,
}

/// How a machine's spindle is hard on a tool, with the speed it gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Strain {
    /// The machine's slowest speed is more than the tool asks for.
    Faster(f64),
    /// The spindle turns slower for the feed: each tooth takes more.
    ThickerChips(f64),
}

impl Strain {
    /// What to do about it. A speed that the machine has is no longer held to its limits, so the advice does not come back.
    pub fn advice(self) -> String {
        let (Strain::Faster(rpm) | Strain::ThickerChips(rpm)) = self;
        let rpm = crate::toolpath::num(crate::toolpath::to_fixed(rpm, 0));
        let args: [(&str, &dyn std::fmt::Display); 1] = [("rpm", &rpm)];
        match self {
            Strain::Faster(_) => tr_f(
                "If the tool may turn that fast, set the spindle to {rpm} rpm.",
                &args,
            ),
            Strain::ThickerChips(_) => tr_f(
                "Each tooth now cuts more: set the spindle to {rpm} rpm, with a feed to match.",
                &args,
            ),
        }
    }
}

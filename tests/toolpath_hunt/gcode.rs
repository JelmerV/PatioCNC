//! The final text, read the way a controller reads it: one line at a time, with its own state for units, position, feed, spindle and
//! tool. It shares nothing with the generator, the posts or `patio-verify`: a mistake there must not hide here.
//!
//! Two things a controller does not know come from the comments, because the person at the machine reads them there too: which
//! operation is running and which tool the person was asked to put in.

/// Longest distance (mm) between an arc and the straight pieces it is replayed as.
const ARC_SAGITTA: f64 = 0.002;
/// GRBL's own rule (gc_execute_line, error 33): the end point's radius may differ by this much, mm...
const GRBL_ARC_ABS: f64 = 0.5;
/// ...and above this difference (mm) by no more than a thousandth of the radius.
const GRBL_ARC_ALWAYS: f64 = 0.005;
const GRBL_ARC_REL: f64 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Rapid,
    Feed,
}

/// A straight piece of motion in work coordinates, mm.
#[derive(Clone, Debug)]
pub struct Step {
    /// 1-based line of the text.
    pub line: usize,
    pub how: How,
    pub a: [f64; 3],
    pub b: [f64; 3],
    /// mm/min in force (0 when none was ever given).
    pub feed: f64,
    /// Index of the operation the comments name (`None` before the first).
    pub op: Option<usize>,
    /// Index into [`Text::tools`].
    pub tool: Option<usize>,
    /// Spindle speed, 0 when it stands still.
    pub rpm: f64,
    /// The operation's comment said "finishing pass" for the lines this step is in.
    pub finishing: bool,
    /// Length and drop of the whole move the step is a piece of (an arc is one move).
    pub whole: [f64; 2],
}

#[derive(Debug, Default)]
pub struct Text {
    pub steps: Vec<Step>,
    /// Tool names in order of first use.
    pub tools: Vec<String>,
    /// What a controller or the person at the machine would trip over: line and sentence.
    pub faults: Vec<(usize, String)>,
    pub inch: bool,
    pub ended: bool,
}

#[derive(Clone, Copy, Default)]
struct Words {
    v: [Option<f64>; 26],
}
impl Words {
    fn get(&self, c: char) -> Option<f64> {
        self.v[(c as u8 - b'A') as usize]
    }
}

/// Splits a line into code and comment text. `(…)` and everything after `;` are comments; Marlin's `M0 text` is a message.
fn split(line: &str) -> (String, Vec<String>) {
    let (mut code, mut notes) = (String::new(), vec![]);
    let mut it = line.chars();
    while let Some(c) = it.next() {
        match c {
            '(' => notes.push(it.by_ref().take_while(|c| *c != ')').collect::<String>()),
            ';' => {
                notes.push(it.by_ref().collect::<String>());
            }
            c => code.push(c.to_ascii_uppercase()),
        }
    }
    let t = code.trim_start();
    for stop in ["M0 ", "M1 "] {
        if let Some(rest) = t.strip_prefix(stop) {
            notes.push(rest.to_string());
            return (stop.trim().to_string(), notes);
        }
    }
    (code, notes)
}

/// The words of a line, G and M codes apart (as tenths: G59.1 is 591).
fn words(code: &str) -> Result<(Vec<i64>, Vec<i64>, Words), String> {
    let (mut g, mut m, mut w) = (vec![], vec![], Words::default());
    let b: Vec<char> = code.chars().filter(|c| !c.is_whitespace()).collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !c.is_ascii_uppercase() {
            return Err(format!("cannot read {c:?}"));
        }
        let mut j = i + 1;
        while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], '.' | '-' | '+')) {
            j += 1;
        }
        let s: String = b[i + 1..j].iter().collect();
        let v: f64 = s.parse().map_err(|_| format!("{c} without a number"))?;
        if !v.is_finite() {
            return Err(format!("{c} is not a number"));
        }
        match c {
            'G' => g.push((v * 10.0).round() as i64),
            'M' => m.push((v * 10.0).round() as i64),
            _ => {
                let slot = &mut w.v[(c as u8 - b'A') as usize];
                if slot.is_some() {
                    return Err(format!("two {c} words"));
                }
                *slot = Some(v);
            }
        }
        i = j;
    }
    Ok((g, m, w))
}

struct Reader {
    out: Text,
    unit: Option<f64>,
    absolute: bool,
    motion: Option<i64>,
    /// `None` until the program says where the axis is: the person zeroes X and Y, so those start at 0.
    pos: [Option<f64>; 3],
    feed: f64,
    rpm: f64,
    /// Marlin: the person was asked to start or stop the spindle.
    speed: f64,
    op: Option<usize>,
    tool: Option<usize>,
    pending: Option<f64>,
    finishing: bool,
    /// A person had the machine in hand at a stop, and the program has not said since where X, Y and Z are. Whoever changes a tool
    /// or touches it off jogs the machine.
    lost: [bool; 3],
    /// The stop asked for a touch-off: the tool stands on the stock.
    touched_off: bool,
    /// The program stood still for a person, or changed the tool itself, since the last move.
    stopped: bool,
    /// The work zero in use (G54 is 540), once a line named one.
    zero: Option<i64>,
}

/// The number after `key` in `s`.
fn number_after(s: &str, key: &str) -> Option<f64> {
    let r = s[s.find(key)? + key.len()..].trim_start();
    let n: String = r
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    n.trim_end_matches('.').parse().ok()
}

impl Reader {
    fn fault(&mut self, line: usize, s: impl Into<String>) {
        self.out.faults.push((line, s.into()));
    }

    fn name_tool(&mut self, line: usize, name: &str) {
        let name = name.trim().to_string();
        let k = self
            .out
            .tools
            .iter()
            .position(|t| *t == name)
            .unwrap_or_else(|| {
                self.out.tools.push(name);
                self.out.tools.len() - 1
            });
        if self.tool.is_some_and(|t| t != k) && !self.stopped {
            self.fault(line, "another tool without a stop or an M6 to change it");
        }
        self.tool = Some(k);
    }

    /// The operation and tool a comment names, and what an M0 message asks of the person.
    fn comment(&mut self, line: usize, note: &str, stop: bool) {
        let n = note.trim();
        if let Some(r) = n.strip_prefix("Tool: ") {
            self.name_tool(line, r);
        } else if let Some(r) = n.strip_prefix("Tool ") {
            if let Some((num, name)) = r.split_once(": ") {
                if num.trim().parse::<u32>().is_ok() {
                    self.name_tool(line, name);
                }
            }
        }
        if !stop {
            if let Some(v) = n
                .strip_prefix("Operation ")
                .and_then(|_| number_after(n, "Operation "))
            {
                self.op = Some((v as usize).saturating_sub(1));
                self.finishing = n.contains("finishing pass");
            }
            return;
        }
        let low = n.to_ascii_lowercase();
        if low.contains("start the spindle") {
            self.rpm = number_after(&low, " at ").unwrap_or(1.0);
        } else if low.contains("stop the spindle") {
            self.rpm = 0.0;
        }
        if low.contains("change tool") && self.rpm > 0.0 {
            self.fault(line, "a person changes the tool with the spindle running");
        }
        if self.out.steps.is_empty() {
            return;
        }
        if !low.contains("the spindle") || low.contains("touch off z") {
            self.lost = [true; 3];
            self.touched_off = low.contains("touch off z");
        }
    }

    fn line(&mut self, no: usize, line: &str) {
        let (code, notes) = split(line);
        let (mut g, m, w) = match words(&code) {
            Ok(x) => x,
            Err(e) => return self.fault(no, format!("{e}: {line}")),
        };
        if let Some(t) = w.get('T') {
            self.pending = Some(t);
        }
        for c in &m {
            match c {
                0 | 10 => {}
                40 => self.fault(no, "the spindle turns backwards"),
                30 => {
                    if self.speed <= 0.0 && w.get('S').is_none() {
                        self.fault(no, "the spindle starts without a speed");
                    }
                    self.speed = w.get('S').unwrap_or(self.speed);
                    self.rpm = self.speed;
                }
                50 => self.rpm = 0.0,
                60 => {
                    if self.rpm > 0.0 {
                        self.fault(no, "tool change with the spindle running");
                    }
                    if self.pending.is_none() {
                        self.fault(no, "M6 without a tool number");
                    }
                }
                20 | 300 => {
                    self.out.ended = true;
                    if self.rpm > 0.0 {
                        self.fault(no, "the program ends with the spindle running");
                    }
                }
                70 | 80 | 90 => {}
                c => self.fault(no, format!("unknown M{}", *c as f64 / 10.0)),
            }
        }
        let stop = m.iter().any(|c| matches!(c, 0 | 10));
        self.stopped |= stop || m.contains(&60);
        for n in &notes {
            self.comment(no, n, stop);
        }
        for c in g.iter().filter(|c| (540..=599).contains(*c)) {
            if self.zero.is_some_and(|z| z != *c) && !self.out.steps.is_empty() {
                self.fault(no, "another work zero in the middle of the program");
            }
            self.zero = Some(*c);
        }
        if g.contains(&430) && w.get('H').is_none() {
            self.fault(no, "a length offset without its number");
        }
        g.retain(|c| match c {
            200 | 210 => {
                self.unit = Some(if *c == 200 { 25.4 } else { 1.0 });
                self.out.inch = *c == 200;
                false
            }
            900 => {
                self.absolute = true;
                false
            }
            910 => {
                self.absolute = false;
                false
            }
            // plane XY, feed per minute, cancel compensation, offsets and cycles, work zero, length offset, path modes
            170 | 940 | 400 | 490 | 800 | 430 | 540..=599 | 610 | 640 => false,
            _ => true,
        });
        let dwell = g.contains(&40);
        if let Some(f) = w.get('F') {
            match self.unit {
                Some(u) => self.feed = f * u,
                None => self.fault(no, "a feed before the units"),
            }
        }
        for c in &g {
            match c {
                0 | 10 | 20 | 30 => self.motion = Some(c / 10),
                40 => {}
                c => self.fault(no, format!("unknown G{}", *c as f64 / 10.0)),
            }
        }
        let axes = [w.get('X'), w.get('Y'), w.get('Z')];
        if dwell || axes.iter().all(Option::is_none) && w.get('I').is_none() && w.get('J').is_none()
        {
            return;
        }
        let (Some(u), Some(mo)) = (self.unit, self.motion) else {
            return self.fault(no, "a move before the units or without a G code");
        };
        if !self.absolute {
            self.fault(no, "a move in relative distances");
        }
        if self.out.ended {
            self.fault(no, "a move after the end of the program");
        }
        let from = self.pos;
        let mut to = from;
        for k in 0..3 {
            if let Some(v) = axes[k] {
                to[k] = Some(v * u);
            }
        }
        if self.lost != [false; 3] {
            let hand = if self.touched_off {
                "a tool change"
            } else {
                "a pause"
            };
            let sideways = axes[0].is_some() || axes[1].is_some();
            for (lost, given) in self.lost.iter_mut().zip(&axes) {
                *lost &= given.is_none();
            }
            if sideways && self.lost[2] {
                self.fault(no, format!("sideways after {hand}: Z was not lifted first"));
                self.lost[2] = false;
            }
            if mo != 0 && (self.lost[0] || self.lost[1]) {
                self.fault(
                    no,
                    format!("cuts after {hand} without saying where in X and Y"),
                );
                self.lost = [false; 3];
            }
        }
        self.stopped &= axes[0].is_none() && axes[1].is_none();
        self.pos = to;
        let (Some(x), Some(y), Some(z)) = (to[0], to[1], to[2]) else {
            return self.fault(no, "sideways while the program never said where Z is");
        };
        let b = [x, y, z];
        // the very first Z move: from an unknown height, straight up or down
        let a = [
            from[0].unwrap_or(x),
            from[1].unwrap_or(y),
            from[2].unwrap_or(z),
        ];
        match mo {
            0 => self.push(no, How::Rapid, a, b, None),
            1 => self.push(no, How::Feed, a, b, None),
            _ => {
                let (i, j) = (w.get('I').unwrap_or(0.0) * u, w.get('J').unwrap_or(0.0) * u);
                self.arc(no, a, b, [a[0] + i, a[1] + j], mo == 2);
            }
        }
    }

    fn arc(&mut self, no: usize, a: [f64; 3], b: [f64; 3], c: [f64; 2], cw: bool) {
        let r = (a[0] - c[0]).hypot(a[1] - c[1]);
        let re = (b[0] - c[0]).hypot(b[1] - c[1]);
        let off = (r - re).abs();
        if r <= 0.0 || off > GRBL_ARC_ALWAYS && (off > GRBL_ARC_ABS || off > GRBL_ARC_REL * r) {
            self.fault(
                no,
                format!("arc radius {r:.4} at its start and {re:.4} at its end: a controller refuses it"),
            );
        }
        let (a0, a1) = (
            (a[1] - c[1]).atan2(a[0] - c[0]),
            (b[1] - c[1]).atan2(b[0] - c[0]),
        );
        let mut sweep = if cw { a0 - a1 } else { a1 - a0 };
        // GRBL: an end within 5e-7 rad of the start is a full circle
        while sweep <= 5e-7 {
            sweep += std::f64::consts::TAU;
        }
        let step = 2.0 * (1.0 - (ARC_SAGITTA / r.max(ARC_SAGITTA)).min(1.0)).acos();
        let n = ((sweep / step.max(1e-3)).ceil() as usize).clamp(1, 20_000);
        let len = (sweep * r).hypot(b[2] - a[2]);
        let whole = [len, (a[2] - b[2]).max(0.0)];
        let mut p = a;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let q = if k == n {
                b
            } else {
                let ang = if cw { a0 - sweep * t } else { a0 + sweep * t };
                let rr = r + (re - r) * t;
                [
                    c[0] + rr * ang.cos(),
                    c[1] + rr * ang.sin(),
                    a[2] + (b[2] - a[2]) * t,
                ]
            };
            self.push(no, How::Feed, p, q, Some(whole));
            p = q;
        }
    }

    fn push(&mut self, line: usize, how: How, a: [f64; 3], b: [f64; 3], whole: Option<[f64; 2]>) {
        if how == How::Feed && self.feed <= 0.0 {
            self.fault(line, "a cutting move without a feed");
        }
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        self.out.steps.push(Step {
            line,
            how,
            a,
            b,
            feed: self.feed,
            op: self.op,
            tool: self.tool,
            rpm: self.rpm,
            finishing: self.finishing,
            whole: whole.unwrap_or([len, (a[2] - b[2]).max(0.0)]),
        });
    }
}

/// Reads a whole program.
pub fn read(lines: &[String]) -> Text {
    let mut r = Reader {
        out: Text::default(),
        unit: None,
        absolute: false,
        motion: None,
        pos: [Some(0.0), Some(0.0), None],
        feed: 0.0,
        rpm: 0.0,
        speed: 0.0,
        op: None,
        tool: None,
        pending: None,
        finishing: false,
        lost: [false; 3],
        touched_off: false,
        stopped: false,
        zero: None,
    };
    for (i, l) in lines.iter().enumerate() {
        // a line number is not a word of the block
        let t = l.trim_start();
        let body = t
            .strip_prefix('N')
            .map(|r| r.trim_start_matches(|c: char| c.is_ascii_digit()))
            .filter(|r| r.starts_with(' '))
            .unwrap_or(t);
        r.line(i + 1, body);
    }
    if !r.out.ended && r.rpm > 0.0 {
        let n = lines.len();
        r.fault(n, "the text stops with the spindle running");
    }
    r.out
}

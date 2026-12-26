//! Every text of the catalogue that has a length in it says all of its lengths in one unit, in every language.
use patiocnc_core::i18n::{self, tr_f};
use patiocnc_core::model::Tool;
use patiocnc_core::toollib::new_tool_from;
use patiocnc_core::unit_text::{in_units, tool_names};
use patiocnc_core::Units;
use std::collections::HashMap;
use std::fmt::Display;

/// Values that are no lengths: counts, percentages, times, references.
const NO_LENGTH: [(&str, &str); 11] = [
    ("clamps", "2, 5"),
    ("n", "3"),
    ("all", "4"),
    ("dogs", "12"),
    ("pct", "80"),
    ("nz", "9000"),
    ("ops", "2, 5"),
    ("time", "8 min 5 s"),
    ("pre", "Op 3: "),
    ("way", ""),
    ("j", "7"),
];
/// Lengths that share the unit of a later number, as in "{w} × {h} mm": beside it a value that is none would be converted too, and
/// this test would expect that. So every such placeholder is named, here or above.
const SHARED: [&str; 11] = ["a", "h", "min", "mw", "v", "v2", "w", "w0", "w1", "x", "y"];
/// Names: of a cutter, and other ones, such as that of the field a value was typed in.
const TOOL_KEYS: [&str; 4] = ["tool", "tools", "corners", "fits"];
const NAME_KEYS: [&str; 6] = ["op", "op2", "other", "name", "shape", "field"];
/// Names of cutters with a length in them, some with a number at their end.
const CUTTERS: [&str; 3] = ["6 mm flat end mill", "Ball 6mm 2", "Fräser 6-mm 3"];

/// Texts that stay in millimetres as a whole: they say the unit once for numbers elsewhere, have a point without its unit, or a
/// length that would be 0 in. By how they start in English.
const LEFT_ALONE: [&str; 9] = [
    "the arc does not follow the program's cuts: its point",
    "⚠ {pre}the V-bit's rounded tip cannot cut the corners",
    "Op {n}: {part} would hit clamp",
    "The G-code ends before the program's move",
    "the text goes to {got}",
    "The plug of a linked inlay is made as the mirror image",
    "{name} is made again from its settings, which does not come out",
    "How closely the path may cut a corner off (Grbl's $11",
    "SAMPLE OVAL SIGN",
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// How the test expects a number of millimetres to be said, worked out apart from the code: with a comma where it had one.
fn inches(mm: &str, speed: bool) -> String {
    let v: f64 = mm.replace(',', ".").parse().unwrap();
    let text = if speed {
        format!("{:.1}", v / 25.4)
    } else {
        format!("{:.3}", v / 25.4)
    };
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match mm.contains(',') {
        true => text.replace('.', ","),
        false => text.into(),
    }
}

/// A text of the catalogue with its placeholders filled in, and how it must be said in inches.
struct Filled {
    mm: String,
    inches: String,
    /// The placeholders taken for a length that have no unit of their own and are not known to share one.
    unknown: Vec<&'static str>,
}

/// "feed {v} {un}/min (tool: {tool})": the placeholder is the value of the tool table, in the unit of the speed.
fn is_value(text: &str, key: &str) -> bool {
    text.contains("/min (") && text.ends_with(&format!(": {{{key}}})"))
}

/// Fills `text` as the code does. Every placeholder that is not known here takes a length, so a new one that is something else fails the
/// test until it is added to a list above.
fn fill(text: &'static str, length: impl Fn(usize) -> String, cutter: &str) -> Filled {
    let speed = text.contains("mm/min") || text.contains("{un}/min");
    let mut args: Vec<(&str, String)> = vec![];
    let mut lengths: HashMap<&str, String> = HashMap::new();
    let mut unknown = vec![];
    let mut want = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let before = text[..text.len() - rest.len()].chars().next_back();
        let part = if c == '{' {
            &rest[..rest.find('}').unwrap() + 1]
        } else if c.is_ascii_digit() {
            let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',');
            rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ','])
        } else if rest.starts_with("mm") {
            "mm"
        } else {
            &rest[..c.len_utf8()]
        };
        rest = &rest[part.len()..];
        let word = before.is_some_and(is_word) || rest.starts_with(is_word);
        if let Some(key) = part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
            let no_length = NO_LENGTH.iter().find(|(k, _)| *k == key);
            let earlier = args.iter().find(|(k, _)| *k == key);
            let (mm, inch) = if let Some((_, mm)) = earlier.filter(|_| lengths.contains_key(key)) {
                (mm.clone(), lengths[key].clone())
            } else if ["un", "un2", "un3"].contains(&key) {
                ("mm".into(), "in".into())
            } else if let Some((_, v)) = no_length {
                (v.to_string(), v.to_string())
            } else if key == "want" && !rest.starts_with(" {un") {
                ("X30 Y20.5".into(), "X30 Y20.5".into())
            } else if key == "why" {
                let why = |t: &str| format!("the stock is {t} thick");
                (why("12.7 mm"), why("0.5 in"))
            } else if TOOL_KEYS.contains(&key) && !is_value(text, key) {
                (cutter.into(), cutter.into())
            } else if NAME_KEYS.contains(&key) {
                ("Pocket 2".into(), "Pocket 2".into())
            } else {
                let unit = rest.trim_start_matches([' ', '\u{a0}', '-']);
                let own = unit.starts_with("mm") || unit.starts_with("{un") || is_value(text, key);
                if !own && !SHARED.contains(&key) {
                    unknown.push(key);
                }
                let mm = length(args.len());
                let inch = inches(&mm, speed);
                lengths.insert(key, inch.clone());
                (mm, inch)
            };
            want += &inch;
            args.push((key, mm));
        } else if part == "mm" && !word {
            want += "in";
        } else if c.is_ascii_digit() && !word && !matches!(before, Some('$' | '\n')) {
            want += &inches(part, speed);
        } else {
            want += part;
        }
    }
    let args: Vec<(&str, &dyn Display)> = args.iter().map(|(k, v)| (*k, v as _)).collect();
    Filled {
        mm: tr_f(text, &args),
        inches: want,
        unknown,
    }
}

/// Whether a length in millimetres stands in the text: a number or a placeholder with the unit after it.
fn has_length(text: &str) -> bool {
    let unit = |i: usize| {
        let head = text[..i].trim_end_matches([' ', '-']);
        let word = text[..i].ends_with(is_word) || text[i + 2..].starts_with(is_word);
        !word && head.ends_with(|c: char| c.is_ascii_digit() || c == '}')
    };
    text.contains("{un}") || text.match_indices("mm").any(|(i, _)| unit(i))
}

/// Every text with a length, in English and as each language has it: (language, the English text, the text).
fn texts() -> Vec<(&'static str, String, &'static str)> {
    let mut all = vec![];
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/locales/template.json");
    let english: HashMap<String, String> =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    all.extend(english.into_keys().map(|k| ("en", k.clone(), k)));
    for (code, _, json) in i18n::LANGUAGES.iter().skip(1) {
        let own: HashMap<String, String> = serde_json::from_str(json).unwrap();
        for (key, text) in own {
            let forms = if key.contains('|') {
                vec![text.clone()]
            } else {
                text.split('|').map(String::from).collect()
            };
            all.extend(forms.into_iter().map(|t| (*code, key.clone(), t)));
        }
    }
    all.retain(|(_, _, t)| has_length(t));
    all.sort();
    let leaked = |t: String| -> &'static str { Box::leak(t.into_boxed_str()) };
    all.into_iter().map(|(c, k, t)| (c, k, leaked(t))).collect()
}

fn named(cutter: &str) -> Vec<String> {
    tool_names(&[Tool {
        name: cutter.into(),
        ..new_tool_from(None, false, "mm")
    }])
}

#[test]
fn every_text_says_all_its_lengths_in_one_unit() {
    let whole = |i: usize| (20 + 10 * i).to_string();
    let decimal = |i: usize| format!("{:.1}", 2.6 + 12.4 * i as f64);
    let mut wrong = vec![];
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for (code, key, text) in texts() {
        *seen.entry(code).or_default() += 1;
        let alone = LEFT_ALONE.iter().any(|t| key.starts_with(t));
        for cutter in CUTTERS {
            for f in [fill(text, whole, cutter), fill(text, decimal, cutter)] {
                if !(alone || f.unknown.is_empty()) {
                    wrong.push(format!("{code}: is {:?} a length? {text}", f.unknown));
                }
                let want = if alone { &f.mm } else { &f.inches };
                let said = in_units(&f.mm, Units::Imperial, &named(cutter));
                if said != *want {
                    wrong.push(format!("{code}: {said}\n   want {want}"));
                }
            }
        }
        // a cutter whose name is only a length leaves the text in millimetres
        let f = fill(text, decimal, "8 mm");
        let said = in_units(&f.mm, Units::Imperial, &named("8 mm"));
        let has = TOOL_KEYS
            .iter()
            .any(|k| text.contains(&format!("{{{k}}}")) && !is_value(text, k));
        if said != f.mm && (has || alone || said != f.inches) {
            wrong.push(format!("{code}: {said}\n   want {}", f.mm));
        }
    }
    wrong.dedup();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        seen.len() == i18n::LANGUAGES.len() && seen.values().all(|n| *n > 50),
        "{seen:?}"
    );
}

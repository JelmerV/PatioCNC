//! The values of a post's properties (`Machine.post_props`) as the machine manager's form edits them and the export reads them: one
//! check for both ([`Package::check_prop`], which the engine's `prop_values` uses), the text of a field read as a value
//! ([`parse_input`]), and the values kept when a machine's post changes ([`carry_over`]).
//!
//! A value equal to the post's default is not stored (`machines::set_prop`): the machine keeps only what differs, so a setting switched on
//! and off again gives back the same `machine.json`, and a machine follows its post's default when the post changes it.
use super::{Package, Post, PropDef, PropKind, PropValue, PARK_Z};
use crate::i18n::{tr, tr_f};
use std::collections::BTreeMap;

/// What is wrong with a property value.
#[derive(Debug, Clone, PartialEq)]
pub enum PropProblem {
    /// The post has no property of this name.
    Unknown,
    /// The value is not of the kind the property wants (`expected`: `PropKind::expected`).
    WrongKind { given: PropValue, expected: String },
    /// A text a template writes within one line (`{prop.key}`) has a line break: it would be a line the source map, the numbering and
    /// the checks do not know.
    NotOneLine,
    /// A number that is not a number (NaN, infinite).
    NotFinite,
}

impl PropProblem {
    /// What is wrong, short, for the field in the machine manager (the export says the same with the machine's and the post's names).
    pub fn message(&self) -> String {
        match self {
            PropProblem::Unknown => tr("The post has no such setting.").into(),
            PropProblem::WrongKind { expected, .. } => {
                tr_f("Must be {what}.", &[("what", expected)])
            }
            PropProblem::NotOneLine => {
                tr("Must be one line: the post writes it within a line.").into()
            }
            PropProblem::NotFinite => tr("Must be a number.").into(),
        }
    }
}

/// The value as a post with this property reads it, or what is wrong with it. A whole number is fine for a `number` property (it becomes a
/// number); `one_line`: a template writes the value within one line.
pub fn check(def: &PropDef, one_line: bool, v: &PropValue) -> Result<PropValue, PropProblem> {
    let ok = match (&def.kind, v) {
        (PropKind::Bool, PropValue::Bool(_))
        | (PropKind::Int, PropValue::Int(_))
        | (PropKind::Text, PropValue::Text(_)) => v.clone(),
        (PropKind::Number, PropValue::Number(n)) if !n.is_finite() => {
            return Err(PropProblem::NotFinite)
        }
        (PropKind::Number, PropValue::Number(_)) => v.clone(),
        (PropKind::Number, PropValue::Int(i)) => PropValue::Number(*i as f64),
        (PropKind::Enum(o), PropValue::Text(t)) if o.contains(t) => v.clone(),
        _ => {
            return Err(PropProblem::WrongKind {
                given: v.clone(),
                expected: def.kind.expected(),
            })
        }
    };
    if let (PropValue::Text(t), true) = (&ok, one_line) {
        if t.contains(['\n', '\r']) {
            return Err(PropProblem::NotOneLine);
        }
    }
    Ok(ok)
}

impl Package {
    /// The value of property `key` as this post reads it, or what is wrong with it: the check the export makes on every value (and on
    /// the defaults), and the one the machine manager's form makes before it saves a value.
    pub fn check_prop(&self, key: &str, v: &PropValue) -> Result<PropValue, PropProblem> {
        let i = self
            .props
            .iter()
            .position(|p| p.key == key)
            .ok_or(PropProblem::Unknown)?;
        check(&self.props[i], self.prop_in_line[i], v)
    }

    /// The properties in the order the manifest writes them (`properties()` is by name): the order of the machine manager's form.
    pub fn properties_in_file_order(&self) -> Vec<&PropDef> {
        let mut v: Vec<(usize, &PropDef)> = self
            .prop_at
            .iter()
            .copied()
            .zip(self.props.iter())
            .collect();
        v.sort_by_key(|(at, _)| *at);
        v.into_iter().map(|(_, p)| p).collect()
    }

    /// A template writes this property's value within one line (`{prop.key}`): a text must have no line break (the form gives it a one-line
    /// field). The machine's start and end code are put in by the engine, line by line.
    pub fn prop_one_line(&self, key: &str) -> bool {
        self.props
            .iter()
            .position(|p| p.key == key)
            .is_some_and(|i| self.prop_in_line[i])
    }
}

/// The property is a length in millimetres (shown and typed in the app's length units): the well-known `park_z` (work Z). A post's other
/// numbers have no unit PatioCNC knows, and are shown as they are.
pub fn is_length(key: &str) -> bool {
    key == PARK_Z
}

/// The text of a form field read as a value of the property: a whole number, a number (with a decimal point or comma; `mm_per_unit` turns
/// a length typed in inches into millimetres), one of an enum's choices, or the text as it is. The value still goes through
/// [`Package::check_prop`] before it is saved.
pub fn parse_input(def: &PropDef, text: &str, mm_per_unit: f64) -> Result<PropValue, PropProblem> {
    let t = text.trim();
    let wrong = || PropProblem::WrongKind {
        given: PropValue::Text(text.to_string()),
        expected: def.kind.expected(),
    };
    match &def.kind {
        PropKind::Bool => match t {
            "true" => Ok(PropValue::Bool(true)),
            "false" => Ok(PropValue::Bool(false)),
            _ => Err(wrong()),
        },
        PropKind::Int => t.parse::<i64>().map(PropValue::Int).map_err(|_| wrong()),
        PropKind::Number => {
            let n = t.replace(',', ".").parse::<f64>().map_err(|_| wrong())?;
            if !n.is_finite() {
                return Err(PropProblem::NotFinite);
            }
            let mm = n * mm_per_unit;
            // a value typed in mm is kept as typed; one typed in inches is rounded to a micrometre, finer than any machine moves
            Ok(PropValue::Number(if mm_per_unit == 1.0 {
                n
            } else {
                (mm * 1000.0).round() / 1000.0
            }))
        }
        PropKind::Enum(o) => {
            if o.iter().any(|x| x == t) {
                Ok(PropValue::Text(t.to_string()))
            } else {
                Err(wrong())
            }
        }
        PropKind::Text => Ok(PropValue::Text(text.to_string())),
    }
}

/// The text a form field shows for a value (`mm_per_unit` as in [`parse_input`]).
pub fn input_text(v: &PropValue, mm_per_unit: f64) -> String {
    match v {
        PropValue::Number(n) if mm_per_unit != 1.0 => {
            crate::toolpath::num(crate::toolpath::to_fixed(n / mm_per_unit, 4))
        }
        _ => v.to_string(),
    }
}

/// The machine's values for another post, when the machine's post changes: a value the new post has a property for, of a kind it
/// accepts, is kept (unless it equals the new post's default, which is not stored); the others are dropped. Returns the values kept and
/// the names dropped (a value left for a property the post does not have would stop every export).
pub fn carry_over(
    props: &BTreeMap<String, PropValue>,
    to: &Package,
) -> (BTreeMap<String, PropValue>, Vec<String>) {
    let mut kept = BTreeMap::new();
    let mut dropped = vec![];
    for (k, v) in props {
        match to.check_prop(k, v) {
            Ok(v) => {
                let default = to
                    .properties()
                    .iter()
                    .find(|p| &p.key == k)
                    .map(|p| &p.default);
                if default != Some(&v) {
                    kept.insert(k.clone(), v);
                }
            }
            Err(_) => dropped.push(k.clone()),
        }
    }
    (kept, dropped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post::{
        builtin, Dialect, ARCS, LINE_NUMBERS, START_CODE, STOP_SPINDLE_BEFORE_TOOL_CHANGE,
    };

    fn tx35() -> Package {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/machines/tx35/post.toml"),
        )
        .unwrap();
        Package::load("tx35/post.toml", &src).unwrap()
    }

    fn with_text_in_line() -> Package {
        let src = Dialect::Grbl.source().replace("[properties]", "[properties]\nlabel = { type = \"text\", default = \"\", title = \"Label\" }\nmode = { type = \"enum\", options = [\"a\", \"b\"], default = \"a\", title = \"Mode\" }\nn = { type = \"int\", default = 3, title = \"N\" }")
            .replace("on_comment = \"({text})\"", "on_comment = \"({text} {prop.label})\"");
        Package::load("p.toml", &src).unwrap()
    }

    #[test]
    fn the_form_checks_a_value_as_the_export_does() {
        let p = tx35();
        assert_eq!(
            p.check_prop("park_z", &PropValue::Number(40.0)),
            Ok(PropValue::Number(40.0))
        );
        assert_eq!(
            p.check_prop("park_z", &PropValue::Int(40)),
            Ok(PropValue::Number(40.0)),
            "a whole number is a number"
        );
        assert!(matches!(
            p.check_prop("park_z", &PropValue::Text("high".into())),
            Err(PropProblem::WrongKind { .. })
        ));
        assert_eq!(
            p.check_prop("park_z", &PropValue::Number(f64::NAN)),
            Err(PropProblem::NotFinite)
        );
        assert_eq!(
            p.check_prop("line_numbers", &PropValue::Bool(true)),
            Err(PropProblem::Unknown)
        );
        assert!(matches!(
            p.check_prop(STOP_SPINDLE_BEFORE_TOOL_CHANGE, &PropValue::Int(1)),
            Err(PropProblem::WrongKind { .. })
        ));
        let q = with_text_in_line();
        assert!(q.prop_one_line("label") && !q.prop_one_line(START_CODE));
        assert_eq!(
            q.check_prop("label", &PropValue::Text("a\nb".into())),
            Err(PropProblem::NotOneLine)
        );
        assert!(
            q.check_prop(START_CODE, &PropValue::Text("M8\nM7".into()))
                .is_ok(),
            "the start code is lines"
        );
        assert!(
            q.check_prop("mode", &PropValue::Text("b".into())).is_ok()
                && q.check_prop("mode", &PropValue::Text("c".into())).is_err()
        );
        assert!(q.check_prop("n", &PropValue::Number(2.5)).is_err());
        // the export refuses exactly what the form refuses, with the machine's and the post's names
        let m = crate::model::Machine {
            name: "Shop".into(),
            post_props: [("label".to_string(), PropValue::Text("a\nb".into()))].into(),
            ..Default::default()
        };
        let e = q
            .prop_values(&crate::post::PostCtx {
                machine: &m,
                props: &m.post_props,
                safe_z: 5.0,
            })
            .unwrap_err();
        assert!(
            e.message.contains("machine \"Shop\"") && e.message.contains("more than one line"),
            "{e}"
        );
        let m = crate::model::Machine {
            name: "Shop".into(),
            post_props: [("mode".to_string(), PropValue::Text("c".into()))].into(),
            ..Default::default()
        };
        let e = q
            .prop_values(&crate::post::PostCtx {
                machine: &m,
                props: &m.post_props,
                safe_z: 5.0,
            })
            .unwrap_err();
        assert!(e.message.contains("one of \"a\", \"b\""), "{e}");
        // the field's message
        assert_eq!(
            PropProblem::WrongKind {
                given: PropValue::Text("x".into()),
                expected: "a number".into()
            }
            .message(),
            "Must be a number."
        );
    }

    #[test]
    fn the_form_lists_the_settings_in_the_order_of_the_file() {
        let keys = |p: &Package| {
            p.properties_in_file_order()
                .iter()
                .map(|d| d.key.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(builtin(Dialect::Grbl)),
            ["line_numbers", "arcs", "start_code", "end_code"]
        );
        assert_eq!(
            keys(&tx35()),
            [
                "stop_spindle_before_tool_change",
                "preselect_next_tool",
                "arcs",
                "park_z",
                "start_feed",
                "start_code",
                "end_code"
            ]
        );
        assert_eq!(
            builtin(Dialect::Grbl).properties()[0].key,
            "arcs",
            "properties() stays by name"
        );
    }

    #[test]
    fn a_field_is_read_in_the_apps_units() {
        let p = tx35();
        let park = p.properties().iter().find(|d| d.key == "park_z").unwrap();
        assert!(is_length("park_z") && !is_length("preselect_next_tool"));
        assert_eq!(
            parse_input(park, " 31.5 ", 1.0),
            Ok(PropValue::Number(31.5))
        );
        assert_eq!(parse_input(park, "31,5", 1.0), Ok(PropValue::Number(31.5)));
        assert_eq!(
            parse_input(park, "1.25", 25.4),
            Ok(PropValue::Number(31.75)),
            "inches to mm"
        );
        assert!(parse_input(park, "abc", 1.0).is_err() && parse_input(park, "", 1.0).is_err());
        assert_eq!(parse_input(park, "inf", 1.0), Err(PropProblem::NotFinite));
        assert_eq!(input_text(&PropValue::Number(31.75), 25.4), "1.25");
        assert_eq!(input_text(&PropValue::Number(29.52), 1.0), "29.52");
        let q = with_text_in_line();
        let n = q.properties().iter().find(|d| d.key == "n").unwrap();
        assert_eq!(parse_input(n, "7", 1.0), Ok(PropValue::Int(7)));
        assert!(parse_input(n, "7.5", 1.0).is_err());
        let mode = q.properties().iter().find(|d| d.key == "mode").unwrap();
        assert_eq!(parse_input(mode, "b", 1.0), Ok(PropValue::Text("b".into())));
        assert!(parse_input(mode, "z", 1.0).is_err());
    }

    #[test]
    fn switching_the_post_keeps_the_shared_values_and_drops_the_others() {
        // GRBL's arcs and line numbers on, then the TX-35: arcs is shared (and on is its default, so not stored), so is the start code;
        // line numbers it has not
        let grbl: BTreeMap<String, PropValue> = [
            (ARCS.to_string(), PropValue::Bool(true)),
            (LINE_NUMBERS.to_string(), PropValue::Bool(true)),
            (START_CODE.to_string(), PropValue::Text("M8".into())),
        ]
        .into();
        let (kept, dropped) = carry_over(&grbl, &tx35());
        assert_eq!(
            kept,
            [(START_CODE.to_string(), PropValue::Text("M8".into()))].into()
        );
        assert_eq!(dropped, vec![LINE_NUMBERS.to_string()]);
        // the TX-35's values to Mach3: arcs on is kept (Mach3's default is off), its own switches and the park height are dropped
        let tx: BTreeMap<String, PropValue> = [
            (ARCS.to_string(), PropValue::Bool(true)),
            ("park_z".to_string(), PropValue::Number(40.0)),
            (
                STOP_SPINDLE_BEFORE_TOOL_CHANGE.to_string(),
                PropValue::Bool(false),
            ),
        ]
        .into();
        let (kept, dropped) = carry_over(&tx, builtin(Dialect::Mach));
        assert_eq!(kept, [(ARCS.to_string(), PropValue::Bool(true))].into());
        assert_eq!(
            dropped,
            vec![
                "park_z".to_string(),
                STOP_SPINDLE_BEFORE_TOOL_CHANGE.to_string()
            ]
        );
        // between two built-ins everything is kept, and a value of the wrong kind is dropped
        let odd: BTreeMap<String, PropValue> = [
            (LINE_NUMBERS.to_string(), PropValue::Bool(true)),
            (ARCS.to_string(), PropValue::Text("yes".into())),
        ]
        .into();
        let (kept, dropped) = carry_over(&odd, builtin(Dialect::Marlin));
        assert_eq!(
            (kept, dropped),
            (
                [(LINE_NUMBERS.to_string(), PropValue::Bool(true))].into(),
                vec![ARCS.to_string()]
            )
        );
    }
}

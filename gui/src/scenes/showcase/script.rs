//! The steps a showcase script may hold. The words are a file format: docs/screenshots.md lists them.
use eframe::egui::{Key, Modifiers};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Script {
    pub steps: Vec<Step>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub(super) enum Step {
    /// A caption, until the next one.
    Say(String),
    /// Nothing happens for this many seconds.
    Hold(f64),
    Click(Target),
    Hover(Target),
    /// A click on the drawing, in mm.
    ClickMm([f64; 2]),
    /// A drag on the drawing, from and to in mm.
    DragMm([f64; 2], [f64; 2]),
    /// A drag in the window, from and to as fractions of its width and height (to turn the 3D view).
    Drag([f32; 2], [f32; 2]),
    Type(String),
    /// A key with its modifiers, like `Enter` or `Ctrl+A`.
    Key(String),
    /// Holds these modifier keys (`Shift`, `Ctrl+Alt`) down for the steps after it; an empty name lets go.
    Modifiers(String),
    /// Waits for the end of the replay in the 3D preview.
    UntilStopped,
    /// Writes a picture of the window under this name.
    Shot(String),
}

/// A control, by the text on it (or an icon button's tip).
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub(super) enum Target {
    Name(String),
    /// The `nth` of several with one name, from the top left, starting at 1.
    Nth {
        name: String,
        nth: usize,
    },
}

impl Script {
    pub fn parse(text: &str) -> Result<Self, String> {
        let script: Script = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for step in &script.steps {
            match step {
                Step::Key(keys) if key(keys).is_none() => return Err(format!("no key {keys}")),
                Step::Modifiers(keys) if modifiers(keys).is_none() => {
                    return Err(format!("no modifiers {keys}"))
                }
                Step::Click(Target::Nth { nth: 0, name }) => {
                    return Err(format!("{name}: nth starts at 1"))
                }
                Step::Hold(s) if !(0.0..=60.0).contains(s) => {
                    return Err(format!("a hold of {s} s"))
                }
                _ => {}
            }
        }
        Ok(script)
    }
}

/// The modifiers and the key of `Ctrl+Shift+P`.
pub(super) fn key(keys: &str) -> Option<(Modifiers, Key)> {
    let (mods, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    Some((modifiers(mods)?, Key::from_name(key)?))
}

/// The modifiers `Ctrl+Shift` names; none for an empty name.
pub(super) fn modifiers(names: &str) -> Option<Modifiers> {
    names
        .split('+')
        .filter(|n| !n.is_empty())
        .try_fold(Modifiers::NONE, |mods, name| {
            Some(mods.plus(match name {
                "Ctrl" => Modifiers::CTRL.plus(Modifiers::COMMAND),
                "Shift" => Modifiers::SHIFT,
                "Alt" => Modifiers::ALT,
                _ => return None,
            }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scripts of the project page, so a step that is renamed here cannot leave one behind.
    #[test]
    fn the_scripts_of_the_project_page_can_be_read() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/captures");
        let mut n = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let file = file.unwrap().path();
            if file.to_string_lossy().ends_with(".steps.json") {
                let text = std::fs::read_to_string(&file).unwrap();
                if let Err(e) = Script::parse(&text) {
                    panic!("{}: {e}", file.display());
                }
                n += 1;
            }
        }
        assert!(n >= 2, "only {n} scripts found");
    }

    #[test]
    fn a_step_that_means_nothing_is_refused() {
        for bad in [
            r#"{"steps": [{"clik": "OK"}]}"#,
            r#"{"steps": [{"key": "Ctrl+Nope"}]}"#,
            r#"{"steps": [{"click": {"name": "OK", "nth": 0}}]}"#,
            r#"{"steps": [{"hold": -1}]}"#,
            r#"{"steps": [{"modifiers": "Shfit"}]}"#,
            r#"{"steps": [], "speed": 2}"#,
        ] {
            assert!(Script::parse(bad).is_err(), "{bad}");
        }
        assert!(Script::parse(r#"{"steps": ["until_stopped", {"key": "Ctrl+A"}]}"#).is_ok());
    }
}

//! What is on screen and what it is called: the accessible names of the controls, and the text painted in the window (for what
//! the app paints itself, such as the step tabs).
use super::script::Target;
use eframe::egui::{FullOutput, Pos2, Rect, Shape};

#[derive(Default)]
pub(super) struct Names {
    controls: Vec<(String, Rect)>,
    painted: Vec<(String, Rect)>,
}

impl Names {
    pub fn read(output: &FullOutput) -> Self {
        let mut names = Names::default();
        if let Some(tree) = &output.platform_output.accesskit_update {
            for (_, node) in &tree.nodes {
                if let (Some(label), Some(b)) = (node.label(), node.bounds()) {
                    let rect = Rect::from_min_max(
                        Pos2::new(b.x0 as f32, b.y0 as f32),
                        Pos2::new(b.x1 as f32, b.y1 as f32),
                    );
                    if !label.trim().is_empty() {
                        names.controls.push((label.trim().to_string(), rect));
                    }
                }
            }
        }
        for clipped in &output.shapes {
            texts(&clipped.shape, clipped.clip_rect, &mut names.painted);
        }
        names
    }

    /// The one control `target` names. A control's own name goes before painted text, and the whole of it before its start
    /// ("Rectangle" finds "Rectangle (R)").
    pub fn find(&self, target: &Target, screen: Rect) -> Result<Rect, String> {
        let (name, nth) = match target {
            Target::Name(name) => (name, None),
            Target::Nth { name, nth } => (name, Some(*nth)),
        };
        let whole = |s: &str| s == name;
        let start = |s: &str| {
            s.strip_prefix(name.as_str())
                .is_some_and(|rest| rest.starts_with(|c: char| !c.is_alphanumeric()))
        };
        let on_screen = |list: &[(String, Rect)], fits: &dyn Fn(&str) -> bool| {
            let mut found: Vec<Rect> = Vec::new();
            for (s, rect) in list {
                let at = rect.center();
                if fits(s) && screen.contains(at) && !found.iter().any(|r| r.contains(at)) {
                    found.push(*rect);
                }
            }
            found.sort_by(|a, b| {
                (a.min.y, a.min.x)
                    .partial_cmp(&(b.min.y, b.min.x))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            found
        };
        let found = [
            on_screen(&self.controls, &whole),
            on_screen(&self.painted, &whole),
            on_screen(&self.controls, &start),
            on_screen(&self.painted, &start),
        ]
        .into_iter()
        .find(|f| !f.is_empty())
        .unwrap_or_default();
        match (found.as_slice(), nth) {
            ([one], None) => Ok(*one),
            (many, Some(n)) if n <= many.len() => Ok(many[n - 1]),
            ([], _) => Err(format!(
                "\"{name}\" is not on screen. What is: {}",
                self.all(screen).join(" | ")
            )),
            (many, _) => Err(format!(
                "\"{name}\" is on screen {} times, at {:?}: pick one with nth",
                many.len(),
                many.iter().map(|r| r.center()).collect::<Vec<_>>()
            )),
        }
    }

    fn all(&self, screen: Rect) -> Vec<&str> {
        let mut all: Vec<&str> = self
            .controls
            .iter()
            .chain(&self.painted)
            .filter(|(_, r)| screen.contains(r.center()))
            .filter_map(|(s, _)| s.lines().next())
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }
}

fn texts(shape: &Shape, clip: Rect, to: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, clip, to)),
        Shape::Text(t) => {
            let rect = t.visual_bounding_rect();
            let text = t.galley.text().trim();
            if !text.is_empty() && clip.contains(rect.center()) {
                to.push((text.to_string(), rect));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Rect {
        Rect::from_center_size(Pos2::new(x, y), eframe::egui::vec2(20.0, 10.0))
    }

    #[test]
    fn a_name_finds_one_control_or_says_why_not() {
        let screen = Rect::from_min_max(Pos2::ZERO, Pos2::new(400.0, 300.0));
        let n = Names {
            controls: vec![
                ("Export G-code…".into(), at(300.0, 20.0)),
                ("Rectangle (R)".into(), at(20.0, 60.0)),
                ("Hide".into(), at(50.0, 200.0)),
                ("Hide".into(), at(50.0, 100.0)),
                ("Off".into(), at(900.0, 100.0)),
            ],
            painted: vec![
                ("Export".into(), at(200.0, 20.0)),
                ("Rectangle 1".into(), at(80.0, 150.0)),
            ],
        };
        let find = |name: &str| n.find(&Target::Name(name.into()), screen);
        assert_eq!(find("Export"), Ok(at(200.0, 20.0)), "the whole name first");
        assert_eq!(
            find("Rectangle"),
            Ok(at(20.0, 60.0)),
            "a control before text"
        );
        assert!(find("Rect").unwrap_err().contains("not on screen"));
        assert!(find("Off").is_err(), "outside the window");
        assert!(find("Hide").unwrap_err().contains("2 times"));
        let second = Target::Nth {
            name: "Hide".into(),
            nth: 2,
        };
        assert_eq!(n.find(&second, screen), Ok(at(50.0, 200.0)));
    }
}

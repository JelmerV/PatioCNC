//! The shared renderer draws every field kind, changes nothing on its own and shows lengths in the display units.
use super::*;
use eframe::egui::{Pos2, Rect};
use patiocnc_core::i18n::n_;
use patiocnc_core::settings::{Choice, DefaultValue};

const THREE: &[Choice] = &[
    Choice {
        key: "a",
        label: n_("Outward"),
        tip: None,
    },
    Choice {
        key: "b",
        label: n_("Inward"),
        tip: None,
    },
    Choice {
        key: "c",
        label: n_("Direction"),
        tip: None,
    },
];
const TWO: &[Choice] = &[THREE[0], THREE[1]];

const EVERY_KIND: &[FieldSpec] = &[
    FieldSpec {
        key: "len",
        label: n_("Distance"),
        tip: Some(n_("Grow the shapes")),
        kind: FieldKind::Length {
            min: 0.01,
            max: 500.0,
            speed: 0.05,
            decimals: 2,
        },
        default: DefaultValue::Length(12.7),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "ang",
        label: n_("Angle"),
        tip: None,
        kind: FieldKind::Angle {
            min: 0.0,
            max: 90.0,
        },
        default: DefaultValue::Angle(45.0),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "n",
        label: n_("Copies"),
        tip: None,
        kind: FieldKind::Count { min: 1, max: 9 },
        default: DefaultValue::Count(3),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "two",
        label: n_("Direction"),
        tip: None,
        kind: FieldKind::Choice(TWO),
        default: DefaultValue::Choice("b"),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "three",
        label: n_("Direction"),
        tip: None,
        kind: FieldKind::Choice(THREE),
        default: DefaultValue::Choice("c"),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "tool",
        label: n_("Tool"),
        tip: None,
        kind: FieldKind::Tool,
        default: DefaultValue::NoTool,
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "text",
        label: n_("Name"),
        tip: None,
        kind: FieldKind::Text { max_chars: 20 },
        default: DefaultValue::Text("plate"),
        when: patiocnc_core::settings::When::Always,
    },
    FieldSpec {
        key: "flag",
        label: n_("Keep the original shapes"),
        tip: None,
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: patiocnc_core::settings::When::Always,
    },
];

/// Draws the form a few frames; returns whether any frame changed a value and the length fields' (inches, at) records.
fn draw(values: &mut Values, inches: bool) -> (bool, Vec<bool>) {
    let ctx = egui::Context::default();
    crate::widgets::set_inches(&ctx, inches);
    let tools = patiocnc_core::shapes::blank_project().data.tools;
    let fctx = FieldContext { tools: &tools };
    let mut changed = false;
    let mut log = vec![];
    for i in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| {
            changed |= form(ui, "every_kind", values, &fctx);
        });
        log = crate::widgets::number::drawn::take(&ctx);
    }
    let inches = |t: crate::widgets::number::drawn::Text| t.made.unit_mm.is_some_and(|k| k > 25.0);
    (changed, log.into_iter().map(inches).collect())
}

#[test]
fn every_kind_draws_and_changes_nothing_by_itself() {
    patiocnc_core::settings::check_form(EVERY_KIND).unwrap();
    let mut v = Values::defaults(EVERY_KIND);
    let before = v.clone();
    let (changed, nums) = draw(&mut v, false);
    assert!(!changed);
    assert_eq!(v, before);
    // length, angle and count are number fields
    assert_eq!(nums.len(), 3, "{nums:?}");
}

#[test]
fn lengths_follow_the_display_units_and_stay_in_mm() {
    let mut v = Values::defaults(EVERY_KIND);
    let (_, metric) = draw(&mut v, false);
    let (changed, imperial) = draw(&mut v, true);
    assert!(!changed, "showing inches changes no value");
    // the length field is the first number field: in inches when the display units are, the angle and count never
    assert!(!metric[0]);
    assert!(imperial[0]);
    assert!(!imperial[1] && !imperial[2]);
    assert_eq!(v.length("len"), Some(12.7));
}

/// The ticks stand below the values, but a tick that a value belongs to stands above it in a form of such values alone.
#[test]
fn a_tick_stands_above_the_value_that_belongs_to_it() {
    use patiocnc_core::tools::{offset, to_curve};
    let labels = |fields: &'static [FieldSpec], ticked: &[&str]| -> Vec<String> {
        let ctx = egui::Context::default();
        let mut v = Values::defaults(fields);
        for key in ticked {
            v.set(key, FieldValue::Bool(true), &FieldContext::default())
                .unwrap();
        }
        let known: Vec<&str> = fields.iter().map(|f| f.label).collect();
        let out = crate::headless::run_ui(&ctx, Default::default(), |ui| {
            form(ui, "order", &mut v, &FieldContext::default());
        });
        let texts = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.pos.y as i32, t.galley.text().to_string())),
            _ => None,
        });
        let mut texts: Vec<_> = texts.filter(|(_, t)| known.contains(&t.as_str())).collect();
        texts.sort();
        texts.into_iter().map(|(_, t)| t).collect()
    };
    let convert = labels(to_curve::DESCRIPTOR.fields, &[to_curve::RECOGNISE]);
    assert_eq!(convert, ["Recognise arcs and curves", "Curves within"]);
    // a form with a value of its own keeps its ticks below
    let shown = labels(offset::DESCRIPTOR.fields, &[]);
    let tick = |l: &String| {
        (offset::DESCRIPTOR.fields.iter()).any(|f| f.label == l && f.kind == FieldKind::Bool)
    };
    let first = shown.iter().position(tick).expect("a tick");
    assert!(first > 0 && shown[first..].iter().all(tick), "{shown:?}");
}

#[test]
fn a_field_whose_condition_does_not_hold_is_not_drawn() {
    const FORM: &[FieldSpec] = &[
        EVERY_KIND[7],
        FieldSpec {
            key: "depth",
            when: patiocnc_core::settings::When::Flag {
                key: EVERY_KIND[7].key,
                is: false,
            },
            ..EVERY_KIND[0]
        },
    ];
    patiocnc_core::settings::check_form(FORM).unwrap();
    let mut v = Values::defaults(FORM);
    let (_, nums) = draw(&mut v, false);
    assert!(nums.is_empty(), "the length is hidden while the flag is on");
    v.set(
        EVERY_KIND[7].key,
        FieldValue::Bool(false),
        &FieldContext::default(),
    )
    .unwrap();
    let (_, nums) = draw(&mut v, false);
    assert_eq!(nums.len(), 1);
}

/// Every setting the panels draw with [`super::row::Section::setting`] has a numeric field of its own on every kind whose card
/// shows it: `setting` draws nothing for any other (the card would record the row and show no control), and a length's limits
/// come from its own field. The calls are read from the panels' source, so a new one is covered.
#[test]
fn every_setting_a_card_draws_has_a_numeric_field() {
    use patiocnc_core::opkind::{self, OpKind, Setting};
    fn sources(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let mut files = vec![];
    sources(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut drawn = std::collections::BTreeSet::new();
    for f in &files {
        for (at, _) in f.match_indices(".setting(") {
            let call: String = f[at..].chars().take(120).collect();
            let call = call.split_once(')').map_or(call.as_str(), |c| c.0);
            if let Some((_, rest)) = call.split_once("Setting::") {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
                drawn.insert(name);
            }
        }
    }
    assert!(drawn.len() >= 20, "the calls were found: {drawn:?}");
    let named = |n: &str| Setting::ALL.into_iter().find(|s| format!("{s:?}") == n);
    for n in &drawn {
        let s = named(n).unwrap_or_else(|| panic!("Setting::{n} is a setting"));
        for kind in OpKind::ALL {
            if opkind::settings(kind).contains(&s.row()) {
                assert!(
                    matches!(
                        s.field_kind(kind),
                        Ok(FieldKind::Length { .. }
                            | FieldKind::Angle { .. }
                            | FieldKind::Count { .. }
                            | FieldKind::Percent { .. }
                            | FieldKind::Seconds { .. })
                    ),
                    "{kind:?} {s:?}: {:?}",
                    s.field_kind(kind)
                );
            }
        }
    }
}

/// A choice of two or three options is a switch while it fits the width it is given, else a drop-down no wider than that
/// width (the pseudo-locale's long words widened the operation card past the inspector): the control's width either way.
#[test]
fn a_switch_that_does_not_fit_becomes_a_drop_down_within_its_width() {
    let ctx = egui::Context::default();
    let labels = ["Outward", "Inward", "Direction"];
    let mut seen = vec![];
    for w in [60.0_f32, 120.0, 400.0] {
        let mut drawn = (0.0, 0.0);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 200.0))),
            ..Default::default()
        };
        let _ = crate::headless::run_ui(&ctx, input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let need = row::seg_width(ui, &labels);
                let (_, r) = choice(ui, ("choice", w as i32), w, &labels, &[], 1);
                drawn = (r.rect.width(), need);
            });
        });
        let (got, need) = drawn;
        if need <= w {
            assert!(
                got >= need - 1.0,
                "{w}: the switch, {got} wide ({need} needed)"
            );
        } else {
            assert!(
                got <= w + 0.5,
                "{w}: a drop-down within its width, {got} wide"
            );
        }
        seen.push(need <= w);
    }
    assert_eq!(seen, [false, false, true], "both forms are drawn");
}

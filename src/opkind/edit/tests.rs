use super::*;
use crate::model::Tool;
use crate::opkind::{self, OpKind};
use crate::settings::FieldKind;
use crate::shapes;

fn tools() -> Vec<Tool> {
    shapes::blank_project().data.tools
}

/// An operation of `kind` on the first cutter, with every setting that can be off turned on.
fn op(kind: OpKind, tools: &[Tool]) -> OpParams {
    let mut p = shapes::default_op_params(&tools[0].id);
    p.kind = kind;
    (p.w_leave, p.join, p.flat) = (Some(0.2), Some(0.5), Some(1.0));
    p
}

/// Another value of the same field: the other end of its limits, the other state, the other choice or tool.
fn other(kind: FieldKind, v: &FieldValue, tools: &[Tool]) -> FieldValue {
    match (kind, v) {
        (FieldKind::Length { min, max, .. }, FieldValue::Length(x)) => {
            FieldValue::Length(if (*x - max).abs() < 1e-9 { min } else { max })
        }
        (FieldKind::Angle { min, max }, FieldValue::Angle(x)) => {
            FieldValue::Angle(if (*x - max).abs() < 1e-9 { min } else { max })
        }
        (FieldKind::Percent { min, max }, FieldValue::Percent(x)) => {
            FieldValue::Percent(if (*x - max).abs() < 1e-9 { min } else { max })
        }
        (FieldKind::Seconds { min, max }, FieldValue::Seconds(x)) => {
            FieldValue::Seconds(if (*x - max).abs() < 1e-9 { min } else { max })
        }
        (FieldKind::Count { max, .. }, FieldValue::Count(n)) => {
            FieldValue::Count(if *n == max { max - 1 } else { max })
        }
        (FieldKind::Bool, FieldValue::Bool(b)) => FieldValue::Bool(!b),
        (FieldKind::Choice(opts), FieldValue::Choice(c)) => {
            FieldValue::Choice(opts.iter().find(|o| o.key != *c).unwrap().key)
        }
        (FieldKind::Tool, FieldValue::Tool(id)) => FieldValue::Tool(
            tools
                .iter()
                .map(|t| Some(t.id.clone()))
                .find(|t| t != id)
                .unwrap(),
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_settable_setting_reads_back_what_was_set_and_writes_only_its_own_keys() {
    let tools = tools();
    let ctx = FieldContext { tools: &tools };
    let mut checked = 0;
    for kind in OpKind::ALL {
        for s in SETTABLE {
            if !opkind::settings(kind).contains(&s.row()) {
                continue;
            }
            let mut p = op(kind, &tools);
            let field = s.field_kind(kind).unwrap();
            let now = get(&p, s, &ctx).unwrap_or_else(|| panic!("{kind:?} {s:?}"));
            let v = other(field, &now, &tools);
            let change = set(&mut p, s, v.clone(), &ctx).unwrap();
            assert_eq!(get(&p, s, &ctx), Some(v.clone()), "{kind:?} {s:?}");
            let own: Vec<&str> = s.fields().iter().map(|w| w.key).collect();
            assert!(
                change.keys.iter().any(|k| own.contains(&k.as_str())),
                "{kind:?} {s:?}: {change:?}"
            );
            // anything else it wrote is a follow-up the card makes too (`on_change`)
            assert!(
                change
                    .keys
                    .iter()
                    .all(|k| own.contains(&k.as_str()) || ["dMan", "flat"].contains(&k.as_str())),
                "{kind:?} {s:?}: {change:?}"
            );
            // the same value again changes nothing
            let after = p.clone();
            assert_eq!(
                set(&mut p, s, v, &ctx),
                Ok(Change::default()),
                "{kind:?} {s:?}"
            );
            assert_eq!(p, after);
            checked += 1;
        }
    }
    assert!(checked > 60, "{checked}");
}

#[test]
fn a_value_the_field_does_not_take_is_refused_and_changes_nothing() {
    let tools = tools();
    let ctx = FieldContext { tools: &tools };
    let mut p = op(OpKind::Pocket, &tools);
    let before = p.clone();
    let refused = [
        (Setting::Depth, FieldValue::Length(0.0)),
        (Setting::Depth, FieldValue::Length(f64::NAN)),
        (Setting::Depth, FieldValue::Bool(true)),
        (Setting::TabCount, FieldValue::Count(0)),
        (Setting::Dir, FieldValue::Choice("sideways")),
        (Setting::Tool, FieldValue::Tool(Some("no such tool".into()))),
        // not one value of the shared vocabulary
        (Setting::Custom, FieldValue::Bool(true)),
        (Setting::Clearing, FieldValue::Bool(true)),
    ];
    for (s, v) in refused {
        assert!(set(&mut p, s, v.clone(), &ctx).is_err(), "{s:?} {v:?}");
        assert_eq!(p, before, "{s:?} {v:?}");
    }
}

#[test]
fn a_set_makes_the_cards_follow_up_changes() {
    let tools = tools();
    let ctx = FieldContext { tools: &tools };
    // a relief's typed depth stops following the model; a pocket has no model to follow
    let mut relief = op(OpKind::Relief, &tools);
    relief.d_man = false;
    let c = set(&mut relief, Setting::Depth, FieldValue::Length(4.0), &ctx).unwrap();
    assert_eq!(c.keys, ["dMan", "depth"]);
    let mut pocket = op(OpKind::Pocket, &tools);
    pocket.d_man = false;
    let c = set(&mut pocket, Setting::Depth, FieldValue::Length(4.0), &ctx).unwrap();
    assert_eq!(c.keys, ["depth"]);
    assert!(!pocket.d_man);
    // going over a drawing once is no repeat at all
    let mut draw = op(OpKind::Draw, &tools);
    set(&mut draw, Setting::Repeat, FieldValue::Count(3), &ctx).unwrap();
    set(&mut draw, Setting::Repeat, FieldValue::Count(1), &ctx).unwrap();
    assert_eq!(draw.repeat, None);
}

#[test]
fn a_value_of_a_mode_that_is_off_reads_and_writes_without_switching_the_mode() {
    let tools = tools();
    let ctx = FieldContext { tools: &tools };
    let mut p = op(OpKind::Pocket, &tools);
    (p.helix, p.tabs, p.adaptive, p.troch) = (false, false, false, false);
    for (s, v) in [
        (Setting::HelixCircle, FieldValue::Percent(60.0)),
        (Setting::Adaptive, FieldValue::Percent(15.0)),
        (Setting::Trochoidal, FieldValue::Percent(25.0)),
    ] {
        assert!(
            get(&p, s, &ctx).is_some(),
            "{s:?} reads while its mode is off"
        );
        set(&mut p, s, v.clone(), &ctx).unwrap();
        assert_eq!(get(&p, s, &ctx), Some(v), "{s:?}");
    }
    assert!(
        !p.helix && !p.tabs && !p.adaptive && !p.troch,
        "no mode was switched on"
    );
    let mut profile = op(OpKind::Outside, &tools);
    profile.tabs = false;
    set(&mut profile, Setting::TabCount, FieldValue::Count(6), &ctx).unwrap();
    assert_eq!(
        get(&profile, Setting::TabCount, &ctx),
        Some(FieldValue::Count(6))
    );
    assert!(!profile.tabs);
}

#[test]
fn an_unset_value_reads_as_the_one_the_cut_uses() {
    let tools = tools();
    let ctx = FieldContext { tools: &tools };
    let mut p = op(OpKind::Pocket, &tools);
    (p.pass_depth, p.tab_n, p.w_leave) = (None, None, None);
    assert_eq!(
        get(&p, Setting::PassDepth, &ctx),
        Some(FieldValue::Length(tools[0].pd)),
        "the cutter's own pass depth"
    );
    assert_eq!(get(&p, Setting::TabCount, &ctx), Some(FieldValue::Count(4)));
    assert_eq!(get(&p, Setting::WallLeave, &ctx), None, "no finishing pass");
    assert_eq!(get(&p, Setting::Custom, &ctx), None);
}

#[test]
fn an_unset_pass_depth_follows_the_tool_that_cuts_in_passes() {
    let mut tools = tools();
    let (main, second) = (tools[0].id.clone(), tools[1].id.clone());
    (tools[0].pd, tools[1].pd) = (1.5, 0.7);
    let ctx = FieldContext { tools: &tools };
    let pass = |kind: OpKind, tool2: Option<&str>| {
        let mut p = op(kind, &tools);
        (p.tool, p.tool2, p.pass_depth) = (main.clone(), tool2.map(str::to_string), None);
        get(&p, Setting::PassDepth, &ctx)
    };
    let len = |v: f64| Some(FieldValue::Length(v));
    assert_eq!(
        pass(OpKind::Pocket, Some(&second)),
        len(1.5),
        "its own tool"
    );
    // an inlay clears and cuts out with its second tool, else its own; a relief roughs with its second tool only
    assert_eq!(pass(OpKind::Inlay, Some(&second)), len(0.7));
    assert_eq!(pass(OpKind::Inlay, None), len(1.5));
    assert_eq!(pass(OpKind::Relief, Some(&second)), len(0.7));
    assert_eq!(
        pass(OpKind::Relief, None),
        len(1.0),
        "the default, not the finishing tool's"
    );
}

#[test]
fn a_pass_depth_equal_to_the_followed_tools_is_stored_as_not_set() {
    let mut tools = tools();
    let (main, second) = (tools[0].id.clone(), tools[1].id.clone());
    (tools[0].pd, tools[1].pd) = (1.5, 0.7);
    let ctx = FieldContext { tools: &tools };
    let stored = |kind: OpKind, tool2: Option<&str>, v: f64| {
        let mut p = op(kind, &tools);
        (p.tool, p.tool2, p.pass_depth) = (main.clone(), tool2.map(str::to_string), Some(0.3));
        set(&mut p, Setting::PassDepth, FieldValue::Length(v), &ctx).unwrap();
        assert_eq!(
            get(&p, Setting::PassDepth, &ctx),
            Some(FieldValue::Length(v)),
            "{kind:?}"
        );
        p.pass_depth
    };
    // the operation goes on following its tool, as after the same value typed on its card
    assert_eq!(stored(OpKind::Pocket, None, 1.5), None);
    assert_eq!(stored(OpKind::Pocket, Some(&second), 1.5), None);
    assert_eq!(stored(OpKind::Pocket, Some(&second), 0.7), Some(0.7));
    assert_eq!(stored(OpKind::Pocket, None, 2.0), Some(2.0));
    // an inlay follows its second tool, else its own
    assert_eq!(stored(OpKind::Inlay, Some(&second), 0.7), None);
    assert_eq!(stored(OpKind::Inlay, Some(&second), 1.5), Some(1.5));
    assert_eq!(stored(OpKind::Inlay, None, 1.5), None);
    // a relief's card always keeps the typed value
    assert_eq!(stored(OpKind::Relief, Some(&second), 0.7), Some(0.7));
    assert_eq!(stored(OpKind::Relief, None, 1.5), Some(1.5));
}

use super::*;
use crate::i18n::n_;

const CHOICES: &[Choice] = &[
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
];

/// One field of every kind.
const FORM: &[FieldSpec] = &[
    FieldSpec {
        key: "len",
        label: n_("Distance"),
        tip: None,
        kind: FieldKind::Length {
            min: 0.5,
            max: 10.0,
            speed: 0.1,
            decimals: 2,
        },
        default: DefaultValue::Length(1.0),
        when: When::Always,
    },
    FieldSpec {
        key: "ang",
        label: n_("Angle"),
        tip: None,
        kind: FieldKind::Angle {
            min: -90.0,
            max: 90.0,
        },
        default: DefaultValue::Angle(0.0),
        when: When::Always,
    },
    FieldSpec {
        key: "count",
        label: n_("Copies"),
        tip: None,
        kind: FieldKind::Count { min: 1, max: 5 },
        default: DefaultValue::Count(2),
        when: When::Always,
    },
    FieldSpec {
        key: "flag",
        label: n_("Keep the original shapes"),
        tip: None,
        kind: FieldKind::Bool,
        default: DefaultValue::Bool(true),
        when: When::Always,
    },
    FieldSpec {
        key: "pick",
        label: n_("Direction"),
        tip: None,
        kind: FieldKind::Choice(CHOICES),
        default: DefaultValue::Choice("a"),
        when: When::Always,
    },
    FieldSpec {
        key: "cutter",
        label: n_("Tool"),
        tip: None,
        kind: FieldKind::Tool,
        default: DefaultValue::NoTool,
        when: When::Always,
    },
    FieldSpec {
        key: "name",
        label: n_("Name"),
        tip: None,
        kind: FieldKind::Text { max_chars: 4 },
        default: DefaultValue::Text("ab"),
        when: When::Always,
    },
];

fn ctx_tools() -> Vec<Tool> {
    crate::shapes::blank_project().data.tools
}

#[test]
fn a_form_starts_at_its_defaults_in_its_order() {
    check_form(FORM).unwrap();
    let v = Values::defaults(FORM);
    let keys: Vec<&str> = v.iter().map(|(f, _)| f.key).collect();
    assert_eq!(
        keys,
        ["len", "ang", "count", "flag", "pick", "cutter", "name"]
    );
    assert_eq!(v.length("len"), Some(1.0));
    assert_eq!(v.get("ang"), Some(&FieldValue::Angle(0.0)));
    assert_eq!(v.get("count"), Some(&FieldValue::Count(2)));
    assert_eq!(v.flag("flag"), Some(true));
    assert_eq!(v.choice("pick"), Some("a"));
    assert_eq!(v.get("cutter"), Some(&FieldValue::Tool(None)));
    assert_eq!(v.get("name"), Some(&FieldValue::Text("ab".into())));
    // a typed getter of another kind finds nothing
    assert_eq!(v.length("flag"), None);
    assert_eq!(v.get("nope"), None);
}

#[test]
fn values_are_finite_in_range_and_of_their_kind() {
    let tools = ctx_tools();
    let ctx = FieldContext { tools: &tools };
    let mut v = Values::defaults(FORM);
    let before = v.clone();
    let refused = [
        ("len", FieldValue::Length(f64::NAN)),
        ("len", FieldValue::Length(f64::INFINITY)),
        ("len", FieldValue::Length(0.49)),
        ("len", FieldValue::Length(10.01)),
        ("len", FieldValue::Angle(1.0)),
        ("ang", FieldValue::Angle(-90.5)),
        ("count", FieldValue::Count(0)),
        ("count", FieldValue::Count(6)),
        ("flag", FieldValue::Count(1)),
        ("pick", FieldValue::Choice("c")),
        ("cutter", FieldValue::Tool(Some("no such tool".into()))),
        ("name", FieldValue::Text("abcde".into())),
        ("nope", FieldValue::Bool(true)),
    ];
    for (k, x) in refused {
        let e = v.set(k, x.clone(), &ctx).unwrap_err();
        assert!(!e.message().is_empty(), "{k} {x:?}");
        assert_eq!(v, before, "a refused value changes nothing ({k} {x:?})");
    }
    // the limits themselves are in range; nothing is clamped
    v.set("len", FieldValue::Length(0.5), &ctx).unwrap();
    v.set("len", FieldValue::Length(10.0), &ctx).unwrap();
    v.set("ang", FieldValue::Angle(-90.0), &ctx).unwrap();
    v.set("count", FieldValue::Count(5), &ctx).unwrap();
    v.set("pick", FieldValue::Choice("b"), &ctx).unwrap();
    v.set("cutter", FieldValue::Tool(Some(tools[0].id.clone())), &ctx)
        .unwrap();
    v.set("name", FieldValue::Text("äöüß".into()), &ctx)
        .unwrap();
    assert_eq!(v.length("len"), Some(10.0));
    assert_eq!(v.choice("pick"), Some("b"));
    assert_ne!(v.fingerprint(), before.fingerprint());
}

#[test]
fn errors_name_the_field_and_the_limits() {
    let e = validate(&FORM[0], FieldValue::Length(20.0), &FieldContext::default()).unwrap_err();
    assert_eq!(
        e,
        FieldError::OutOfRange {
            field: "Distance",
            min: 0.5,
            max: 10.0
        }
    );
    assert_eq!(e.message(), "“Distance” must be between 0.5 and 10.");
}

#[test]
fn the_fingerprint_follows_the_values() {
    let ctx = FieldContext::default();
    let (mut a, b) = (Values::defaults(FORM), Values::defaults(FORM));
    assert_eq!(a.fingerprint(), b.fingerprint());
    a.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    assert_ne!(a.fingerprint(), b.fingerprint());
    a.set("flag", FieldValue::Bool(true), &ctx).unwrap();
    assert_eq!(a.fingerprint(), b.fingerprint());
}

#[test]
fn malformed_forms_are_caught() {
    let mut dup = FORM.to_vec();
    dup[1].key = "len";
    let dup: &'static [FieldSpec] = Box::leak(dup.into_boxed_slice());
    assert_eq!(check_form(dup), Err(FormError::DuplicateKey("len")));
    let mut bad = FORM.to_vec();
    bad[0].key = "Len";
    assert_eq!(check_form(&bad), Err(FormError::BadKey("Len")));
    let mut bad = FORM.to_vec();
    bad[0].default = DefaultValue::Length(0.0);
    assert!(matches!(
        check_form(&bad),
        Err(FormError::BadDefault("len", FieldError::OutOfRange { .. }))
    ));
    let mut bad = FORM.to_vec();
    bad[0].default = DefaultValue::Bool(true);
    assert!(matches!(
        check_form(&bad),
        Err(FormError::BadDefault("len", FieldError::WrongKind { .. }))
    ));
    let mut bad = FORM.to_vec();
    bad[2].kind = FieldKind::Count { min: 3, max: 1 };
    assert_eq!(check_form(&bad), Err(FormError::BadLimits("count")));
    let mut bad = FORM.to_vec();
    bad[4].kind = FieldKind::Choice(&[]);
    assert_eq!(check_form(&bad), Err(FormError::BadLimits("pick")));
}

#[test]
fn a_field_applies_while_its_condition_holds() {
    const SHOWN: &[FieldSpec] = &[
        FORM[3],
        FORM[4],
        FieldSpec {
            key: "when_flag",
            when: When::Flag {
                key: "flag",
                is: false,
            },
            ..FORM[0]
        },
        FieldSpec {
            key: "when_pick",
            when: When::Choice {
                key: "pick",
                any: &["b"],
            },
            ..FORM[0]
        },
    ];
    check_form(SHOWN).unwrap();
    let mut v = Values::defaults(SHOWN);
    let ctx = FieldContext::default();
    assert!(v.shown("flag") && !v.shown("when_flag") && !v.shown("when_pick"));
    assert!(!v.shown("nope"));
    v.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    v.set("pick", FieldValue::Choice("b"), &ctx).unwrap();
    assert!(v.shown("when_flag") && v.shown("when_pick"));
    // an inactive field keeps its value
    assert_eq!(v.length("when_flag"), Some(1.0));
    // a field under a hidden field is hidden with it, whatever that field still holds
    const NESTED: &[FieldSpec] = &[
        SHOWN[0],
        SHOWN[1],
        SHOWN[3],
        FieldSpec {
            key: "under_pick",
            kind: FieldKind::Bool,
            default: DefaultValue::Bool(true),
            when: When::Flag {
                key: "flag",
                is: false,
            },
            ..FORM[0]
        },
        FieldSpec {
            key: "deepest",
            when: When::Flag {
                key: "under_pick",
                is: true,
            },
            ..FORM[0]
        },
    ];
    check_form(NESTED).unwrap();
    let mut n = Values::defaults(NESTED);
    assert!(!n.shown("under_pick") && !n.shown("deepest"));
    n.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    assert!(n.shown("under_pick") && n.shown("deepest"));
    // a condition must name an earlier field of the right kind, and choices that field has
    let mut bad = SHOWN.to_vec();
    bad[2].when = When::Flag {
        key: "pick",
        is: true,
    };
    assert_eq!(check_form(&bad), Err(FormError::BadCondition("when_flag")));
    let mut bad = SHOWN.to_vec();
    bad[3].when = When::Choice {
        key: "pick",
        any: &["zz"],
    };
    assert_eq!(check_form(&bad), Err(FormError::BadCondition("when_pick")));
    let mut bad = SHOWN.to_vec();
    bad.swap(0, 2);
    assert_eq!(check_form(&bad), Err(FormError::BadCondition("when_flag")));
}

#[test]
fn a_field_under_a_hidden_field_is_hidden() {
    // as Fillet and chamfer's form: the cutter applies to dogbones only, the tool only when the cutter is a tool
    const CHAIN: &[FieldSpec] = &[
        FORM[3],
        FieldSpec {
            key: "middle",
            when: When::Flag {
                key: "flag",
                is: true,
            },
            ..FORM[4]
        },
        FieldSpec {
            key: "last",
            when: When::Choice {
                key: "middle",
                any: &["b"],
            },
            ..FORM[0]
        },
    ];
    check_form(CHAIN).unwrap();
    let mut v = Values::defaults(CHAIN);
    let ctx = FieldContext::default();
    v.set("flag", FieldValue::Bool(true), &ctx).unwrap();
    v.set("middle", FieldValue::Choice("b"), &ctx).unwrap();
    assert!(v.shown("middle") && v.shown("last"));
    v.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    assert!(!v.shown("middle") && !v.shown("last"));
    // the value under it is kept
    assert_eq!(v.choice("middle"), Some("b"));
}

#[test]
fn a_tool_that_left_the_project_is_refused_and_refreshed_to_none() {
    let tools = ctx_tools();
    let ctx = FieldContext { tools: &tools };
    let mut v = Values::defaults(FORM);
    v.set("cutter", FieldValue::Tool(Some(tools[0].id.clone())), &ctx)
        .unwrap();
    assert_eq!(v.check(&ctx), Ok(()));
    // another project: the id names nothing
    let other = FieldContext::default();
    assert!(matches!(
        v.check(&other),
        Err(FieldError::UnknownTool { .. })
    ));
    assert!(v.refresh(&other));
    assert_eq!(v.get("cutter"), Some(&FieldValue::Tool(None)));
    assert!(!v.refresh(&other), "nothing left to refresh");
    assert_eq!(v.check(&other), Ok(()));
    // a field that does not apply is not checked: the tool ignores it
    const HIDDEN: &[FieldSpec] = &[
        FORM[3],
        FieldSpec {
            when: When::Flag {
                key: "flag",
                is: false,
            },
            ..FORM[5]
        },
    ];
    check_form(HIDDEN).unwrap();
    let mut h = Values::defaults(HIDDEN);
    h.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    h.set("cutter", FieldValue::Tool(Some(tools[0].id.clone())), &ctx)
        .unwrap();
    assert!(h.check(&other).is_err());
    h.set("flag", FieldValue::Bool(true), &ctx).unwrap();
    assert_eq!(h.check(&other), Ok(()));
}

/// Ext 5g: a form's values saved with a generated set come back as they were; a value the form no longer takes (out of
/// range, an unknown choice, a cutter that is gone, the wrong kind) and a field the record lacks take the default.
#[test]
fn saved_settings_come_back_and_bad_ones_take_the_default() {
    let tools = ctx_tools();
    let ctx = FieldContext { tools: &tools };
    let mut v = Values::defaults(FORM);
    v.set("len", FieldValue::Length(3.5), &ctx).unwrap();
    v.set("count", FieldValue::Count(4), &ctx).unwrap();
    v.set("flag", FieldValue::Bool(false), &ctx).unwrap();
    v.set("pick", FieldValue::Choice("b"), &ctx).unwrap();
    v.set("cutter", FieldValue::Tool(Some(tools[0].id.clone())), &ctx)
        .unwrap();
    v.set("name", FieldValue::Text("xy".into()), &ctx).unwrap();
    let saved = v.saved();
    let json = serde_json::to_string(&saved).unwrap();
    let back: crate::model::SavedSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(Values::from_saved(FORM, &back, &ctx), v);
    let mut bad = saved.clone();
    use crate::model::SavedValue as S;
    bad.insert("len".into(), S::Number(1e9));
    bad.insert("pick".into(), S::Text("zz".into()));
    bad.insert("cutter".into(), S::Text("gone".into()));
    bad.insert("flag".into(), S::Number(1.0));
    bad.insert("count".into(), S::Number(2.5));
    bad.remove("name");
    bad.insert("later".into(), S::Bool(true));
    let d = Values::defaults(FORM);
    let got = Values::from_saved(FORM, &bad, &ctx);
    for key in ["len", "pick", "cutter", "flag", "count", "name"] {
        assert_eq!(got.get(key), d.get(key), "{key}");
    }
    assert_eq!(got.get("ang"), v.get("ang"));
}

#[test]
fn percentages_and_seconds_are_checked_like_numbers_and_come_back_from_saved_settings() {
    const TIMED: &[FieldSpec] = &[
        FieldSpec {
            key: "so",
            label: n_("Stepover"),
            tip: None,
            kind: FieldKind::Percent {
                min: 2.0,
                max: 40.0,
            },
            default: DefaultValue::Percent(12.0),
            when: When::Always,
        },
        FieldSpec {
            key: "rest",
            label: n_("Rest"),
            tip: None,
            kind: FieldKind::Seconds {
                min: 0.0,
                max: 30.0,
            },
            default: DefaultValue::Seconds(0.0),
            when: When::Always,
        },
    ];
    assert_eq!(check_form(TIMED), Ok(()));
    let ctx = FieldContext::default();
    let mut v = Values::defaults(TIMED);
    assert_eq!(v.get("so"), Some(&FieldValue::Percent(12.0)));
    assert!(matches!(
        v.set("so", FieldValue::Percent(41.0), &ctx),
        Err(FieldError::OutOfRange { .. })
    ));
    assert!(matches!(
        v.set("rest", FieldValue::Seconds(f64::NAN), &ctx),
        Err(FieldError::NotFinite { .. })
    ));
    // a percentage is not a duration, nor a length
    assert!(matches!(
        v.set("rest", FieldValue::Percent(5.0), &ctx),
        Err(FieldError::WrongKind { .. })
    ));
    assert!(matches!(
        v.set("so", FieldValue::Length(5.0), &ctx),
        Err(FieldError::WrongKind { .. })
    ));
    v.set("so", FieldValue::Percent(25.0), &ctx).unwrap();
    v.set("rest", FieldValue::Seconds(1.5), &ctx).unwrap();
    let back = Values::from_saved(TIMED, &v.saved(), &ctx);
    assert_eq!(back, v);
    assert_ne!(back.fingerprint(), Values::defaults(TIMED).fingerprint());
}

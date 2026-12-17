use super::*;
use crate::fit_joints::Override;

#[test]
fn overrides_survive_the_features_text_and_unreadable_entries_are_left_out() {
    let mut m = BTreeMap::new();
    m.insert(
        0xdead_beef_u64,
        Override {
            off: true,
            ..Override::default()
        },
    );
    m.insert(
        7,
        Override {
            fit: Some(Fit::Custom(0.25)),
            width_anchor: Some(WidthAnchor::Left),
            depth_anchor: Some(DepthAnchor::KeepInside),
            ..Override::default()
        },
    );
    m.insert(
        9,
        Override {
            fit: Some(Fit::Slip),
            ..Override::default()
        },
    );
    m.insert(11, Override::default());
    let s = encode(&m);
    assert_eq!(s, "7:fit=0.25,w=l,d=i 9:fit=slip deadbeef:off");
    m.remove(&11);
    assert_eq!(decode(&s), m);
    assert_eq!(decode("zz:off 5 6:nonsense 8:off,fit=nan"), {
        let mut x = BTreeMap::new();
        x.insert(
            8,
            Override {
                off: true,
                ..Override::default()
            },
        );
        x
    });
}

#[test]
fn the_form_gives_the_settings_back_that_a_set_keeps() {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        3,
        Override {
            off: true,
            ..Override::default()
        },
    );
    for (design_mm, target, fit) in [
        (None, Target::Stock, Fit::Snug),
        (Some(6.0), Target::Fixed(4.5), Fit::Custom(0.15)),
        (Some(3.0), Target::Stock, Fit::Press),
    ] {
        let each = SetGroup {
            target,
            fit,
            width_anchor: WidthAnchor::Right,
            depth_anchor: DepthAnchor::KeepInside,
            depth_offset_mm: 0.5,
        };
        let p = FitParams {
            design_mm,
            groups: vec![each.clone(); 2],
            overrides: overrides.clone(),
        };
        let v = values_of(&p);
        let back = params(&v).unwrap();
        assert_eq!(back.fit_params(2), p);
        assert_eq!(back.each, each);
    }
    // a key switched on again with the set's fit leaves no override
    let v = values_of(&FitParams {
        overrides,
        ..FitParams::default()
    });
    assert_eq!(with_feature(&v, 3, true, None), "");
    assert_eq!(
        with_feature(&v, 3, false, Some(Fit::Loose)),
        "3:off,fit=loose"
    );
}

#[test]
fn lengths_read_with_one_or_two_decimals() {
    assert_eq!(found::mm(3.0), "3.0");
    assert_eq!(found::mm(3.176), "3.18");
    assert_eq!(found::mm(6.35), "6.35");
    assert_eq!(found::mm(4.1), "4.1");
}

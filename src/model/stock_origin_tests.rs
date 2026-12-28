use super::*;

fn stock(zr: &str, zm: &str, zh: f64) -> Stock {
    Stock {
        w: 120.0,
        h: 80.0,
        t: 18.0,
        mat: "wood".into(),
        cut: String::new(),
        zr: zr.into(),
        zm: zm.into(),
        zh,
        name: String::new(),
        nest_lock: false,
    }
}

#[test]
fn work_zero_xy_matches_all_supported_modes_and_fallback() {
    assert_eq!(stock("ll", "top", 0.0).work_zero_xy(), (0.0, 0.0));
    assert_eq!(stock("lr", "top", 0.0).work_zero_xy(), (120.0, 0.0));
    assert_eq!(stock("ul", "top", 0.0).work_zero_xy(), (0.0, 80.0));
    assert_eq!(stock("ur", "top", 0.0).work_zero_xy(), (120.0, 80.0));
    assert_eq!(stock("c", "top", 0.0).work_zero_xy(), (60.0, 40.0));
    assert_eq!(stock("", "top", 0.0).work_zero_xy(), (0.0, 0.0));
    assert_eq!(stock("unknown", "top", 0.0).work_zero_xy(), (0.0, 0.0));
}

#[test]
fn top_z_matches_top_and_height_above_bottom_modes() {
    assert_eq!(stock("ll", "top", 5.0).top_z(), 0.0);
    assert_eq!(stock("ll", "h", 0.0).top_z(), 18.0);
    assert_eq!(stock("ll", "h", 6.5).top_z(), 11.5);
}

#[test]
fn work_zero_xy_agrees_with_emitter_zero_offsets() {
    for zr in ["ll", "lr", "ul", "ur", "c", "", "unknown"] {
        let st = stock(zr, "top", 0.0);
        assert_eq!(st.work_zero_xy(), crate::toolpath::zero_offsets(&st));
    }
}

#[test]
fn small_stock_physical_work_zero_xy_is_not_clamped() {
    let small = |zr: &str, w: f64, h: f64| Stock {
        w,
        h,
        t: 3.0,
        mat: "wood".into(),
        cut: String::new(),
        zr: zr.into(),
        zm: "top".into(),
        zh: 0.0,
        name: String::new(),
        nest_lock: false,
    };
    assert_eq!(small("ll", 0.4, 0.2).work_zero_xy(), (0.0, 0.0));
    assert_eq!(small("lr", 0.4, 0.2).work_zero_xy(), (0.4, 0.0));
    assert_eq!(small("ul", 0.4, 0.2).work_zero_xy(), (0.0, 0.2));
    assert_eq!(small("ur", 0.4, 0.2).work_zero_xy(), (0.4, 0.2));
    assert_eq!(small("c", 0.4, 0.2).work_zero_xy(), (0.2, 0.1));
    assert_eq!(small("fallback", 0.4, 0.2).work_zero_xy(), (0.0, 0.0));
    assert_eq!(small("ur", 0.0, 0.0).work_zero_xy(), (0.0, 0.0));
    for zr in ["ll", "lr", "ul", "ur", "c", "", "fallback"] {
        let st = small(zr, 0.4, 0.2);
        assert_eq!(st.work_zero_xy(), crate::toolpath::zero_offsets(&st));
    }
}

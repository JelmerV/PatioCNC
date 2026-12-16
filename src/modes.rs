//! The closed vocabularies of the project file's string modes: where the work zero is on the stock in XY ([`XyZero`], `zr`) and in Z
//! ([`ZZero`], `zm`), and which way a cutter goes round a shape ([`CutDir`], an operation's `dir`).
//!
//! The project keeps the strings as they were written: a value this version does not know is saved again unchanged (M6 in the model
//! plan). Code that decides something reads it through these types: `parse` knows only the exact wire strings, and `of` applies the
//! documented policy for any other value, the same in the generator, the setup sheet, the summary and the GUI. The independent reader
//! (`replay`) keeps its own copy of the stock-zero rules, read from the text's stock.

/// Where X0 Y0 is on the stock (`Stock::zr`, `PlugPiece::zr`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum XyZero {
    /// `ll`, and any value this version does not know.
    #[default]
    LowerLeft,
    /// `lr`
    LowerRight,
    /// `ul`
    UpperLeft,
    /// `ur`
    UpperRight,
    /// `c`
    Center,
}

impl XyZero {
    /// Every XY zero, in the order of the stock card's picker.
    pub const ALL: [XyZero; 5] = [
        XyZero::LowerLeft,
        XyZero::LowerRight,
        XyZero::UpperLeft,
        XyZero::UpperRight,
        XyZero::Center,
    ];

    /// The value as the project file writes it.
    pub const fn wire(self) -> &'static str {
        match self {
            XyZero::LowerLeft => "ll",
            XyZero::LowerRight => "lr",
            XyZero::UpperLeft => "ul",
            XyZero::UpperRight => "ur",
            XyZero::Center => "c",
        }
    }

    /// The XY zero a wire string names exactly; `None` for any other string.
    pub fn parse(wire: &str) -> Option<XyZero> {
        XyZero::ALL.into_iter().find(|z| z.wire() == wire)
    }

    /// The XY zero the job uses for a stored value: an unknown value is the lower-left corner, as it always was.
    pub fn of(wire: &str) -> XyZero {
        XyZero::parse(wire).unwrap_or_default()
    }

    /// The zero's offset from the lower-left corner of a `w` by `h` stock, mm.
    pub fn offset(self, w: f64, h: f64) -> (f64, f64) {
        match self {
            XyZero::LowerLeft => (0.0, 0.0),
            XyZero::LowerRight => (w, 0.0),
            XyZero::UpperLeft => (0.0, h),
            XyZero::UpperRight => (w, h),
            XyZero::Center => (w / 2.0, h / 2.0),
        }
    }

    /// The corner or centre in English words, as the G-code's stock comment says it ("lower-left corner").
    pub const fn words(self) -> &'static str {
        match self {
            XyZero::LowerLeft => "lower-left corner",
            XyZero::LowerRight => "lower-right corner",
            XyZero::UpperLeft => "upper-left corner",
            XyZero::UpperRight => "upper-right corner",
            XyZero::Center => "center",
        }
    }
}

/// Where Z0 is (`Stock::zm`, `PlugPiece::zm`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ZZero {
    /// `top`: the top surface of the stock.
    #[default]
    Top,
    /// `h`, and any value this version does not know: `zh` above the bottom of the stock.
    Height,
}

impl ZZero {
    /// Every Z zero, in the order of the stock card's list.
    pub const ALL: [ZZero; 2] = [ZZero::Top, ZZero::Height];

    /// The value as the project file writes it.
    pub const fn wire(self) -> &'static str {
        match self {
            ZZero::Top => "top",
            ZZero::Height => "h",
        }
    }

    /// The Z zero a wire string names exactly; `None` for any other string.
    pub fn parse(wire: &str) -> Option<ZZero> {
        ZZero::ALL.into_iter().find(|z| z.wire() == wire)
    }

    /// The Z zero the job uses for a stored value: only `top` is the top surface; any other value, unknown ones included, is a
    /// height above the bottom (the policy `Stock::top_z` and the setup sheet share since #99).
    pub fn of(wire: &str) -> ZZero {
        ZZero::parse(wire).unwrap_or(ZZero::Height)
    }

    /// The Z of the top of a stock `t` thick in work coordinates, mm, with Z0 `zh` above its bottom when it is not the top.
    pub fn top_z(self, t: f64, zh: f64) -> f64 {
        match self {
            ZZero::Top => 0.0,
            ZZero::Height => t - zh,
        }
    }
}

/// Which way a cutter goes round a shape (`OpParams::dir`). Serialized only into a cache key (the project keeps the wire string).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
pub enum CutDir {
    /// `climb`, and any value this version does not know.
    #[default]
    Climb,
    /// `conv`: conventional milling.
    Conventional,
}

impl CutDir {
    /// Both directions.
    pub const ALL: [CutDir; 2] = [CutDir::Climb, CutDir::Conventional];

    /// The value as the project file writes it.
    pub const fn wire(self) -> &'static str {
        match self {
            CutDir::Climb => "climb",
            CutDir::Conventional => "conv",
        }
    }

    /// The direction a wire string names exactly; `None` for any other string.
    pub fn parse(wire: &str) -> Option<CutDir> {
        CutDir::ALL.into_iter().find(|d| d.wire() == wire)
    }

    /// The direction the generator cuts for a stored value: only `conv` is conventional, any other value climbs (the strategies
    /// test for `conv`).
    pub fn of(wire: &str) -> CutDir {
        CutDir::parse(wire).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{generate, load_project, sample, save_project, shapes, Units};

    #[test]
    fn every_mode_comes_back_from_its_exact_wire_string() {
        for z in XyZero::ALL {
            assert_eq!(XyZero::parse(z.wire()), Some(z));
            assert_eq!(XyZero::of(z.wire()), z);
        }
        for z in ZZero::ALL {
            assert_eq!(ZZero::parse(z.wire()), Some(z));
            assert_eq!(ZZero::of(z.wire()), z);
        }
        for d in CutDir::ALL {
            assert_eq!(CutDir::parse(d.wire()), Some(d));
            assert_eq!(CutDir::of(d.wire()), d);
        }
        // the wire strings, exactly as project files write them
        assert_eq!(XyZero::ALL.map(XyZero::wire), ["ll", "lr", "ul", "ur", "c"]);
        assert_eq!(ZZero::ALL.map(ZZero::wire), ["top", "h"]);
        assert_eq!(CutDir::ALL.map(CutDir::wire), ["climb", "conv"]);
    }

    #[test]
    fn an_unknown_value_follows_the_documented_policy() {
        for wire in ["", "LL", "Top", "conventional", " c", "bottom", "x"] {
            assert_eq!(XyZero::parse(wire), None, "{wire:?}");
            assert_eq!(ZZero::parse(wire), None, "{wire:?}");
            assert_eq!(CutDir::parse(wire), None, "{wire:?}");
            assert_eq!(XyZero::of(wire), XyZero::LowerLeft, "{wire:?}");
            assert_eq!(ZZero::of(wire), ZZero::Height, "{wire:?}");
            assert_eq!(CutDir::of(wire), CutDir::Climb, "{wire:?}");
        }
    }

    #[test]
    fn every_zero_places_the_origin_and_the_stock_top() {
        let (w, h) = (120.0, 80.0);
        let want = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h), (w / 2.0, h / 2.0)];
        for (z, at) in XyZero::ALL.into_iter().zip(want) {
            assert_eq!(z.offset(w, h), at, "{z:?}");
        }
        assert_eq!(ZZero::Top.top_z(18.0, 5.0), 0.0);
        assert_eq!(ZZero::Height.top_z(18.0, 5.0), 13.0);
        assert_eq!(ZZero::Height.top_z(18.0, 0.0), 18.0);
        let mut st = shapes::blank_project().data.stock;
        (st.t, st.zh) = (18.0, 5.0);
        for (zm, top) in [("top", 0.0), ("h", 13.0), ("bottom", 13.0), ("", 13.0)] {
            st.zm = zm.into();
            assert_eq!(st.top_z(), top, "{zm:?}");
        }
    }

    /// M6: a mode this version does not know is saved again exactly as it was read.
    #[test]
    fn an_unknown_mode_string_is_saved_again_verbatim() {
        let mut f = shapes::blank_project();
        sample::fill_kind(&mut f.data, false, sample::Kind::NamePlate).unwrap();
        f.data.stock.zr = "middle".into();
        f.data.stock.zm = "bottom".into();
        f.data.ops[0].p.dir = "zigzag".into();
        let text = save_project(&f).unwrap();
        let back = load_project(&text).unwrap();
        assert_eq!(back.data.stock.zr, "middle");
        assert_eq!(back.data.stock.zm, "bottom");
        assert_eq!(back.data.ops[0].p.dir, "zigzag");
        assert_eq!(save_project(&back).unwrap(), text);
    }

    /// The generator cuts an unknown value as its policy says: the program is the one of the mode it falls back to.
    #[test]
    fn the_program_for_an_unknown_mode_is_the_program_of_its_fallback() {
        let mut f = shapes::blank_project();
        sample::fill_kind(&mut f.data, false, sample::Kind::NamePlate).unwrap();
        f.data.stock.zh = 4.0;
        let gcode = |d: &crate::model::ProjectData| generate(d, Units::Metric).unwrap().gcode();
        let with = |edit: &dyn Fn(&mut crate::model::ProjectData)| {
            let mut d = f.data.clone();
            edit(&mut d);
            gcode(&d)
        };
        let set_dir = |dir: &'static str| {
            move |d: &mut crate::model::ProjectData| {
                for o in &mut d.ops {
                    o.p.dir = dir.into();
                }
            }
        };
        let climb = with(&set_dir("climb"));
        assert_ne!(
            climb,
            with(&set_dir("conv")),
            "the direction changes the cut"
        );
        assert_eq!(with(&set_dir("zigzag")), climb);

        let zr = |v: &'static str| with(&move |d| d.stock.zr = v.into());
        assert_ne!(zr("ll"), zr("c"), "the XY zero moves the program");
        assert_eq!(zr("middle"), zr("ll"));

        let zm = |v: &'static str| with(&move |d| d.stock.zm = v.into());
        assert_ne!(zm("top"), zm("h"), "the Z zero moves the program");
        // the stock comment says "stock bottom + 4 mm" for both
        assert_eq!(zm("bottom"), zm("h"));
    }
}

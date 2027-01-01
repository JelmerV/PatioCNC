//! The tabs and starts on the letters of a text that is set again: with other words, in another font, in a drawing or in a file.
use super::*;
use crate::commands::generate::place_text;
use crate::commands::run;
use crate::document::Document;
use crate::history::Scope;
use crate::ids::OperationId;
use crate::model::{Operation, TabPt, TextSpec};
use crate::shapes::{self, places};
use crate::text::{relay_group, text_loops, Align, Flow, RelayFont, TextStyle};

type P = [f64; 2];

const SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

#[derive(Clone, Copy)]
enum Font {
    Outline(&'static [u8]),
    Line,
}

impl Font {
    fn relay(self) -> RelayFont<'static> {
        match self {
            Font::Outline(data) => RelayFont::Outline {
                data,
                index: 0,
                label: "Inter",
            },
            Font::Line => RelayFont::Line { id: "futural" },
        }
    }
}

fn set(font: Font, words: &str, style: TextStyle, at: P) -> (Vec<LoopData>, TextSpec) {
    let loops = match font {
        Font::Outline(data) => text_loops(data, 0, words, style, at, None),
        Font::Line => crate::linetext::line_text_loops("futural", words, style, at, None),
    };
    let spec = serde_json::json!({
        "content": words, "font": "Inter", "size": style.size_mm, "spacing": style.spacing_mm,
        "align": Align::Left, "flow": Flow::Straight, "shadow": style.shadow,
    });
    (
        loops.expect("letters"),
        serde_json::from_value(spec).expect("a text"),
    )
}

fn plain() -> TextStyle {
    TextStyle::plain(20.0, 0.0, Align::Left)
}

/// The words on a drawing, with two tabs and a start on every closed outline.
fn text(font: Font, words: &str, style: TextStyle) -> (Document, i64) {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    let op = OperationId::from_wire(1).expect("an id");
    f.data.ops.push(Operation {
        id: op,
        p: shapes::default_op_params(&tool),
        name: String::new(),
    });
    crate::ids::normalize(&mut f.data);
    let mut doc = Document::new(f, String::new());
    let (loops, spec) = set(font, words, style, [10.0, 10.0]);
    place_text(&mut doc, loops, spec, "Text".into(), None, None).expect("a text");
    let gid = doc.data().groups[0].id;
    run(&mut doc, None, |d| {
        let mut tabs = vec![];
        for l in d.loops.iter_mut().filter(|l| l.closed()) {
            let own = [0.1, 0.62].map(|s| TabPt {
                s: l.id,
                place: at_share(l, s),
            });
            tabs.extend(own);
            l.add_operation(op);
            l.start = Some(at_share(l, 0.35));
        }
        d.ops[0].p.tab_pts = Some(tabs);
    })
    .expect("tabs");
    doc.take_follow_note();
    (doc, gid)
}

/// The place this share of the way round from the first node the font made, the way it made them.
fn at_share(l: &LoopData, share: f64) -> crate::model::Place {
    let p = Made::of(l).points(l);
    let far = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
    let long: f64 = (0..p.len()).map(|k| far(p[k], p[(k + 1) % p.len()])).sum();
    let mut left = share * long;
    for k in 0..p.len() {
        let (a, b) = (p[k], p[(k + 1) % p.len()]);
        let len = far(a, b);
        if left <= len {
            let t = left / len;
            let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            return places::nearest(l, at).expect("a place");
        }
        left -= len;
    }
    unreachable!("a share is less than one")
}

impl Made {
    fn points(&self, l: &LoopData) -> Vec<P> {
        let at = |&k: &usize| {
            [
                l.pts[2 * k] as f64 / 1000.0,
                l.pts[2 * k + 1] as f64 / 1000.0,
            ]
        };
        self.order.iter().map(at).collect()
    }
}

/// Every closed outline of `d` that has tabs has them and its start at the shares [`text`] gave them; returns how many have.
fn all_at_their_share(d: &ProjectData) -> usize {
    let near = |l: &LoopData, a: &crate::model::Place, share: f64| {
        let at = |p| places::point_at(l, p).expect("on its shape").0;
        let (p, q) = (at(a), at(&at_share(l, share)));
        let off = (p[0] - q[0]).hypot(p[1] - q[1]);
        assert!(off < 0.02, "{:?} at {share}: {off} mm off", l.letter);
    };
    let tabs = |l: &LoopData| -> Vec<_> {
        let all = d.ops[0].p.tab_pts.iter().flatten();
        all.filter(|t| t.s == l.id).map(|t| t.place).collect()
    };
    let mut n = 0;
    for l in &d.loops {
        let own = tabs(l);
        if own.is_empty() {
            assert_eq!(l.start, None, "{:?}", l.letter);
            continue;
        }
        n += 1;
        assert_eq!(own.len(), 2, "{:?}", l.letter);
        near(l, &own[0], 0.1);
        near(l, &own[1], 0.62);
        near(l, &l.start.expect("a start"), 0.35);
    }
    n
}

fn edit(doc: &mut Document, gid: i64, font: Font, words: &str, style: TextStyle) {
    let (loops, spec) = set(font, words, style, [10.0, 10.0]);
    place_text(doc, loops, spec, "Text".into(), Some(gid), None).expect("set again");
}

/// The letters of the outlines that have tabs.
fn having(d: &ProjectData) -> Vec<u32> {
    let has = |l: &&LoopData| d.ops[0].p.tab_pts.iter().flatten().any(|t| t.s == l.id);
    let own = d.loops.iter().filter(has);
    let mut at: Vec<u32> = own.map(|l| l.letter.expect("a letter").at).collect();
    at.sort_unstable();
    at.dedup();
    at
}

/// Where each letter of some words is in the others: matched from the front as far as it goes, and the rest from the back.
#[test]
fn letters_are_matched_from_the_front_and_then_from_the_back() {
    let of = |old: &str, new: &str| -> Vec<Option<u32>> {
        let n = old.chars().filter(|c| !c.is_whitespace()).count() as u32;
        (0..n).map(stays(old, new)).collect()
    };
    // one in the middle went, or came
    assert_eq!(
        of("BOARD", "BARD"),
        [Some(0), None, Some(1), Some(2), Some(3)]
    );
    assert_eq!(of("BARD", "BOARD"), [Some(0), Some(2), Some(3), Some(4)]);
    // one put before them all
    assert_eq!(of("OAK", "SOAK"), [Some(1), Some(2), Some(3)]);
    // another one in the middle, and a space that is no letter
    assert_eq!(
        of("MY OAK", "MY ELK"),
        [Some(0), Some(1), None, None, Some(4)]
    );
    // none is matched twice
    assert_eq!(of("AAA", "AA"), [Some(0), Some(1), None]);
    assert_eq!(of("AA", "AAA"), [Some(0), Some(1)]);
}

#[test]
fn a_letter_that_stays_keeps_its_tabs_and_start_with_other_words_and_the_others_say_so() {
    // (an A, a b, an o and a B have a hole)
    for (words, stay, gone) in [
        ("Abxo", vec![0, 1, 3], true),
        ("Abo", vec![0, 1, 2], false),
        ("A bo", vec![0, 1, 2], false),
        ("xAbo", vec![1, 2, 3], false),
        ("Ab\no", vec![0, 1, 2], false),
        ("Ao", vec![0, 1], true),
        ("b", vec![], true),
        ("ooo", vec![2], true),
    ] {
        let first = if words == "Abxo" { "AbBo" } else { "Abo" };
        let (mut doc, gid) = text(Font::Outline(SEMIBOLD), first, plain());
        let before = doc.data().clone();
        edit(&mut doc, gid, Font::Outline(SEMIBOLD), words, plain());
        all_at_their_share(doc.data());
        assert_eq!(having(doc.data()), stay, "{words}");
        let note = doc.take_follow_note();
        assert_eq!(note.is_some(), gone, "{words}: {note:?}");
        assert_eq!(doc.take_follow_note(), None);
        let after = doc.data().clone();
        if words != "Abo" {
            doc.undo(Scope::Drawing);
            let sid = doc.data().sid;
            assert_eq!(doc.data(), &ProjectData { sid, ..before }, "{words}");
            doc.redo(Scope::Drawing);
            assert_eq!(doc.data(), &after, "{words}");
        }
    }
}

#[test]
fn another_font_size_and_way_of_setting_the_words_keep_every_tab_at_its_share() {
    let wide = TextStyle::plain(31.0, 4.0, Align::Left);
    let (mut doc, gid) = text(Font::Outline(SEMIBOLD), "Aboe&8", plain());
    let n = all_at_their_share(doc.data());
    assert_eq!(n, doc.data().loops.len());
    let ids: Vec<_> = doc.data().loops.iter().map(|l| l.id).collect();
    for (font, style) in [(REGULAR, plain()), (REGULAR, wide), (SEMIBOLD, wide)] {
        edit(&mut doc, gid, Font::Outline(font), "Aboe&8", style);
        assert_eq!(all_at_their_share(doc.data()), n);
        let now: Vec<_> = doc.data().loops.iter().map(|l| l.id).collect();
        assert_eq!(now, ids);
        assert_eq!(doc.take_follow_note(), None);
    }
}

#[test]
fn a_single_line_font_keeps_the_tabs_of_its_closed_strokes() {
    let (mut doc, gid) = text(Font::Line, "OxO", plain());
    assert_eq!(having(doc.data()), [0, 2]);
    edit(&mut doc, gid, Font::Line, "OxxO", plain());
    assert_eq!(having(doc.data()), [0, 3]);
    all_at_their_share(doc.data());
    assert_eq!(doc.take_follow_note(), None);
    edit(&mut doc, gid, Font::Line, "xO", plain());
    assert_eq!(having(doc.data()), [1]);
    assert!(doc.take_follow_note().is_some());
}

#[test]
fn a_shadow_and_letters_that_touch_are_outlines_of_their_own() {
    let shadow = TextStyle {
        shadow: [1.0, -1.0],
        ..plain()
    };
    let (mut doc, gid) = text(Font::Outline(SEMIBOLD), "Abo", shadow);
    let n = doc.data().loops.len();
    edit(&mut doc, gid, Font::Outline(REGULAR), "Abo", shadow);
    assert_eq!(all_at_their_share(doc.data()), n);
    // without the shadow its tabs go, and those of the letters stay
    edit(&mut doc, gid, Font::Outline(REGULAR), "Abo", plain());
    assert_eq!(all_at_their_share(doc.data()), n / 2);
    assert!(doc.take_follow_note().is_some());
    let tight = TextStyle {
        spacing_mm: -5.0,
        ..plain()
    };
    let (mut doc, gid) = text(Font::Outline(SEMIBOLD), "vwvo", tight);
    let of = |d: &ProjectData| {
        let more = |l: &LoopData| l.letter.expect("a letter").more;
        d.loops.iter().map(more).max()
    };
    assert_eq!(of(doc.data()), Some(3), "all touch");
    let n = all_at_their_share(doc.data());
    edit(&mut doc, gid, Font::Outline(SEMIBOLD), "a vwvo", tight);
    assert_eq!(all_at_their_share(doc.data()), n);
    // with one letter less that is another outline; the hole of the o stays
    edit(&mut doc, gid, Font::Outline(SEMIBOLD), "a vwo", tight);
    assert_eq!(all_at_their_share(doc.data()), n - 1);
    assert_eq!(having(doc.data()), [3]);
    assert!(doc.take_follow_note().is_some());
}

#[test]
fn a_mirrored_text_keeps_them_when_it_is_set_again_there_and_back() {
    let (mut doc, gid) = text(Font::Outline(SEMIBOLD), "Abo", plain());
    let n = all_at_their_share(doc.data());
    let ids = doc.data().loops.iter().map(|l| l.id).collect();
    let mirror = |doc: &mut Document| {
        crate::commands::modify::mirror(doc, &ids, false).expect("mirrored");
        assert_eq!(all_at_their_share(doc.data()), n);
    };
    let again = |doc: &mut Document, words: &str, n| {
        run(doc, None, |d| {
            let font = Font::Outline(SEMIBOLD).relay();
            relay_group(d, gid, font, words, Some(font)).expect("set again");
        })
        .expect("an edit");
        assert_eq!(all_at_their_share(doc.data()), n);
        assert_eq!(doc.take_follow_note(), None);
    };
    mirror(&mut doc);
    again(&mut doc, "Abo", n);
    again(&mut doc, "Abxo", n);
    mirror(&mut doc);
    again(&mut doc, "Abo", n);
}

#[test]
fn a_file_keeps_which_letter_is_which_and_an_older_one_has_them_in_order() {
    let (doc, gid) = text(Font::Outline(SEMIBOLD), "Abo", plain());
    let n = all_at_their_share(doc.data());
    let file = serde_json::to_string(doc.file()).expect("a file");
    let open = || -> Document {
        let f = serde_json::from_str(&file).expect("opens");
        Document::new(f, String::new())
    };
    let mut one = open();
    assert_eq!(one.data(), doc.data());
    edit(&mut one, gid, Font::Outline(REGULAR), "xAbo", plain());
    assert_eq!(all_at_their_share(one.data()), n);
    assert_eq!(one.take_follow_note(), None);
    // a file of PutiaCNC does not have the letters
    let mut f = open().file().clone();
    f.data.loops.iter_mut().for_each(|l| l.letter = None);
    let mut older = Document::new(f.clone(), String::new());
    edit(&mut older, gid, Font::Outline(REGULAR), "Abo", plain());
    assert_eq!(all_at_their_share(older.data()), n);
    assert_eq!(older.take_follow_note(), None);
    // with other outlines nothing says which is which, and that is told
    let mut other = Document::new(f, String::new());
    edit(&mut other, gid, Font::Outline(REGULAR), "xAbo", plain());
    assert_eq!(all_at_their_share(other.data()), 0);
    assert!(other.take_follow_note().is_some());
}

#[test]
fn a_text_that_is_set_again_outside_a_document_keeps_them() {
    let (doc, gid) = text(Font::Outline(SEMIBOLD), "Abo", plain());
    let mut d = doc.data().clone();
    let n = all_at_their_share(&d);
    relay_group(&mut d, gid, Font::Outline(REGULAR).relay(), "xAbo", None).expect("set again");
    assert_eq!(all_at_their_share(&d), n);
    relay_group(&mut d, gid, Font::Outline(REGULAR).relay(), "xAb", None).expect("set again");
    assert_eq!(having(&d), [1, 2]);
}

/// A corner of a letter that a Linked Fillet rounds is the same corner after the words are moved to where a point between two others in
/// line is left out, and gone when the letter is made by another font.
#[test]
fn a_corner_of_a_letter_is_the_same_one_wherever_it_is_set() {
    let old = set(Font::Outline(SEMIBOLD), "Rb", plain(), [10.0, 10.0]).0;
    let sharp = |l: &LoopData| -> Vec<usize> {
        let p = l.nodes();
        let n = p.len();
        let way = |a: [i64; 2], b: [i64; 2]| ((b[1] - a[1]) as f64).atan2((b[0] - a[0]) as f64);
        let turn = |k: &usize| {
            let (a, b, c) = (p[(k + n - 1) % n], p[*k], p[(k + 1) % n]);
            let t = (way(b, c) - way(a, b)).abs();
            t.min(std::f64::consts::TAU - t) > 0.8
        };
        (0..n).filter(turn).collect()
    };
    let mut other = 0;
    for step in 0..60 {
        let by = [step as f64 * 0.3337, step as f64 * 0.1713];
        let new = set(
            Font::Outline(SEMIBOLD),
            "Rb",
            plain(),
            [10.0 + by[0], 10.0 + by[1]],
        )
        .0;
        for (a, b) in old.iter().zip(&new) {
            other += usize::from(a.pts.len() != b.pts.len());
            let mut now = b.clone();
            now.pts = points(a, b);
            for k in sharp(a) {
                let there = places::points_of(&now, [a.numbers().at(k)]);
                let (p, q) = (a.nodes()[k], now.nodes()[*there.first().expect("a corner")]);
                for i in 0..2 {
                    let off = (q[i] - p[i]) as f64 / 1000.0;
                    assert!((off - by[i]).abs() < 0.003, "{step}: {off} {by:?}");
                }
            }
        }
    }
    assert!(other > 0, "some have another number of points");
}

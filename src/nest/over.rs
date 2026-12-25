//! Parts over several sheets: the part of it that only counts. What goes on one sheet is up to the caller's packer.
use std::collections::BTreeSet;

/// Where parts go: for each sheet that gets some, in the order they were filled, its place in the list (those after the end are added
/// ones) with what the packer put there.
#[derive(Debug, Clone, PartialEq)]
pub struct Spread<P> {
    pub filled: Vec<(usize, Vec<P>)>,
    /// The parts that go on no sheet, in order.
    pub left_out: Vec<usize>,
}

/// Puts `parts` on `sheets` existing sheets and, when these are full, on at most `more` added ones that are all the same.
///
/// `pack(sheet, parts)` gives what of `parts` goes on the sheet (`None`: on an added one), each with the number of its part; `None` ends
/// it all. `may(sheet, parts)` says whether there is any point in trying to put all of them there.
///
/// When one sheet takes all parts that are left, the first such sheet gets them. Otherwise the first sheet is filled, and so on. So parts
/// that fit on one sheet use one, a part keeps no sheet from the ones after it, and an added sheet always holds something.
pub fn spread<P>(
    parts: Vec<usize>,
    sheets: usize,
    more: usize,
    may: impl Fn(Option<usize>, &[usize]) -> bool,
    mut pack: impl FnMut(Option<usize>, &[usize]) -> Option<Vec<(usize, P)>>,
) -> Option<Spread<P>> {
    let mut left = parts;
    let mut open: Vec<usize> = (0..sheets).collect();
    let mut out = Spread {
        filled: vec![],
        left_out: vec![],
    };
    let mut added = 0;
    while !left.is_empty() {
        let mut first = None;
        let mut all = None;
        for (n, &sheet) in open.iter().enumerate() {
            if n > 0 && !may(Some(sheet), &left) {
                continue;
            }
            let on = pack(Some(sheet), &left)?;
            if on.len() == left.len() {
                all = Some((sheet, on));
                break;
            }
            if n == 0 {
                first = Some((sheet, on));
            }
        }
        let (sheet, on) = match (all.or(first), added < more) {
            (Some(found), _) => found,
            (None, true) => (sheets + added, pack(None, &left)?),
            (None, false) => break,
        };
        if sheet < sheets {
            open.retain(|s| *s != sheet);
        } else if on.is_empty() {
            break;
        } else {
            added += 1;
        }
        if on.is_empty() {
            continue;
        }
        let gone: BTreeSet<usize> = on.iter().map(|(part, _)| *part).collect();
        left.retain(|part| !gone.contains(part));
        let on = on.into_iter().map(|(_, put)| put).collect();
        out.filled.push((sheet, on));
    }
    out.left_out = left;
    Some(out)
}

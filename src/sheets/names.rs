//! What a sheet is called: in the app, in the names of its files and in its program.
use super::{all, several};
use crate::i18n::tr_f;
use crate::model::ProjectData;

/// Sheet `k` (its place in [`all`]) for the person: its name, or "Sheet 2". With its number too when another sheet has the same name.
pub fn label(d: &ProjectData, k: usize) -> String {
    let sheets = all(d);
    let named = |name: &str| {
        sheets
            .iter()
            .filter(|s| s.stock.name.trim() == name)
            .count()
    };
    match sheets.get(k).map(|s| s.stock.name.trim()) {
        Some(name) if !name.is_empty() && named(name) > 1 => numbered(d, k),
        Some(name) if !name.is_empty() => name.to_string(),
        _ => tr_f("Sheet {n}", &[("n", &(k + 1))]),
    }
}

/// Sheet `k` with its number, for where the sheets are listed or told apart: "Sheet 2", or "Sheet 2: Shelves".
pub fn numbered(d: &ProjectData, k: usize) -> String {
    with_number(k, all(d).get(k).map_or("", |s| &s.stock.name))
}

/// [`numbered`] of a sheet by its name.
pub(super) fn with_number(k: usize, name: &str) -> String {
    let number = tr_f("Sheet {n}", &[("n", &(k + 1))]);
    match name.trim() {
        "" => number,
        name => format!("{number}: {name}"),
    }
}

/// Sheet `k` in a list or above the sheet in the drawing: "2 Shelves", or "Sheet 2" without a name.
pub fn listed(d: &ProjectData, k: usize) -> String {
    match all(d).get(k).map(|s| s.stock.name.trim()) {
        Some(name) if !name.is_empty() => format!("{} {name}", k + 1),
        _ => numbered(d, k),
    }
}

/// What the files of sheet `k` have between the project's name and the extension: "-sheet-2-shelves", or nothing in a project with one
/// sheet. The number keeps the files of two sheets with one name apart.
pub fn file_suffix(d: &ProjectData, k: usize) -> String {
    if !several(d) {
        return String::new();
    }
    let name = all(d).get(k).map_or("", |s| s.stock.name.as_str());
    let name = crate::split::slug(&plain(name));
    let dash = if name.is_empty() { "" } else { "-" };
    format!("-sheet-{}{dash}{name}", k + 1)
}

/// A sheet's name as a program or a file name can hold it: plain letters, digits, spaces, `-` and `_`, and not too long.
fn plain(name: &str) -> String {
    let text = crate::toolpath::tool_label(&name.replace(['(', ')'], " "));
    let kept = text
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => c,
            _ => ' ',
        })
        .collect::<String>();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .take(40)
        .collect::<String>()
        .trim_end()
        .into()
}

/// Makes the stock comment of a program ("Stock 200 x 150 x 12 mm; XY0 = …") name the sheet it is for: "Sheet 2 Shelves: 200 x …".
/// The line stays the same line of the same event.
pub(crate) fn name_program(lines: &mut [String], k: usize, name: &str) {
    let found = lines
        .iter_mut()
        .find_map(|l| crate::summary::stock_comment_at(l).map(|i| (l, i)));
    let Some((l, i)) = found else { return };
    let name = plain(name);
    let space = if name.is_empty() { "" } else { " " };
    let text = l[i..].replacen("of stock", "of the sheet", 1).replacen(
        "Stock ",
        &format!("Sheet {}{space}{name}: ", k + 1),
        1,
    );
    l.replace_range(i.., &text);
}

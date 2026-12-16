//! The loader's rules for older shapes of a project file: each reads something only historical files have and turns it into the
//! current format, once, at import ([compatibility policy](../../docs/legacy.md)). Nothing after the loader sees the old shape, and
//! nothing writes it.

use crate::i18n::tr_f;
use crate::model::ProjectData;
use serde::Deserialize;

/// The operations of a project file's text whose manual tabs were anchored by shape index (`tabPts[].l` without `s`), as versions
/// before stable shape ids wrote them, as `(index, label)`. Empty when none did (or the text is not a project).
pub fn old_tab_ops(json: &str) -> Vec<(usize, String)> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        #[serde(default)]
        ops: Vec<Op>,
    }
    #[derive(Deserialize)]
    struct Op {
        #[serde(default)]
        name: String,
        #[serde(default)]
        p: Params,
    }
    #[derive(Deserialize, Default)]
    struct Params {
        /// The operation's kind, as files keep it (`p.type`): an unnamed operation is called by its kind and number.
        #[serde(default, rename = "type")]
        kind: String,
        #[serde(default, rename = "tabPts")]
        tab_pts: Option<Vec<serde_json::Map<String, serde_json::Value>>>,
    }
    let Some(d) = serde_json::from_str::<File>(json).ok().and_then(|f| f.data) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, o) in d.ops.iter().enumerate() {
        let Some(pts) = &o.p.tab_pts else { continue };
        if !pts
            .iter()
            .any(|t| t.contains_key("l") && !t.contains_key("s"))
        {
            continue;
        }
        let label = if o.name.trim().is_empty() {
            format!("{} {}", crate::objects::op_kind_label(&o.p.kind), i + 1)
        } else {
            o.name.trim().to_string()
        };
        out.push((i, label));
    }
    out
}

/// Manual tabs anchored by shape index (before stable shape ids) cannot be read, and `repair_refs` drops them. An operation of
/// `old` ([`old_tab_ops`]) left with an empty manual list would cut its part free although it asks for tabs, and the note saying so
/// would be gone after one save, so it gets evenly spaced tabs instead (the load report tells the person to check them). Runs after
/// `repair_refs`.
pub(crate) fn even_tabs_for_lost_anchors(d: &mut ProjectData, old: &[(usize, String)]) {
    for (i, _) in old {
        if let Some(o) = d
            .ops
            .get_mut(*i)
            .filter(|o| o.p.tab_pts.as_ref().is_some_and(Vec::is_empty))
        {
            o.p.tab_pts = None;
        }
    }
}

/// What to tell the person about a project whose manual tabs were anchored by shape index (see [`old_tab_ops`]). Those anchors cannot
/// be read: the loader drops them, and an operation left with no manual tab gets evenly spaced tabs instead, so the part is still
/// held. Names every operation that had such tabs; `None` when none did (or the text is not a project). The same text as the load
/// report's [`Note::OldTabs`](super::Note::OldTabs).
pub fn old_tab_note(json: &str) -> Option<String> {
    let names: Vec<String> = old_tab_ops(json).into_iter().map(|(_, n)| n).collect();
    (!names.is_empty()).then(|| old_tab_text(&names))
}

/// The text of the old-tabs note for the operations `names` (not empty).
pub(crate) fn old_tab_text(names: &[String]) -> String {
    let list = match names.len() {
        0 | 1 => names.first().cloned().unwrap_or_default(),
        2 => format!("{} and {}", names[0], names[1]),
        n => format!("{}, and {}", names[..n - 1].join(", "), names[n - 1]),
    };
    tr_f(
        "Manual tabs of {ops} were placed by an older version and could not be kept: evenly spaced tabs hold the part instead. Check them, or place them again.",
        &[("ops", &list)],
    )
}

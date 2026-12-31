//! What a step says about the linked features it changed.
use super::Memo;
use crate::ids::ObjectId;
use crate::model::ProjectData;

impl Memo {
    /// What to say about the features unlinked, and the fillets that lost a corner, since the last call that are so in `d`: an edit
    /// refused or taken back leaves nothing.
    pub(crate) fn unlinked_note(&mut self, d: &ProjectData) -> Option<String> {
        let group = |(part, id): (ObjectId, i64)| {
            let groups = match part.is_real() {
                true => &d.parts.iter().find(|p| p.id == part)?.groups,
                false => &d.groups,
            };
            groups.iter().find(|g| g.id == id)
        };
        let find = |list: &mut Vec<_>, linked: bool| {
            let mut all: Vec<_> = std::mem::take(list);
            all.sort_unstable();
            all.dedup();
            let all = all.into_iter().filter_map(group);
            all.filter(|g| g.linked.is_some() == linked)
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
        };
        let mut fewer = self.fewer.clone();
        let (fewer, none) = (find(&mut self.fewer, true), find(&mut fewer, false));
        let unlinked = find(&mut self.unlinked, false);
        let out: Vec<String> = [
            (!unlinked.is_empty()).then(|| unlinked_text(&unlinked)),
            (!fewer.is_empty()).then(|| {
                crate::i18n::tr_nf(
                    fewer.len() as u64,
                    "A corner that {names} rounded is gone: it goes on with the others.",
                    "Corners that {names} rounded are gone: they go on with the others.",
                    &[("names", &fewer.join(", "))],
                )
            }),
            (!none.is_empty()).then(|| {
                crate::i18n::tr_nf(
                    none.len() as u64,
                    "The corners that {names} rounded are gone: it is a plain outline now.",
                    "The corners that {names} rounded are gone: they are plain outlines now.",
                    &[("names", &none.join(", "))],
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!out.is_empty()).then(|| out.join(" "))
    }
}

/// What a step says about the linked features `names` that it unlinked.
pub(crate) fn unlinked_text(names: &[&str]) -> String {
    crate::i18n::tr_nf(
        names.len() as u64,
        "{names} no longer follows its source: drawn again, it would not come out exactly as it was. Undo links it again.",
        "{names} no longer follow their sources: drawn again, they would not come out exactly as they were. Undo links them again.",
        &[("names", &names.join(", "))],
    )
}

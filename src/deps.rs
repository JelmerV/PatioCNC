//! What deleting shapes does to the operations that cut them, so the window can say so before it happens: "Pocket loses 2 of its 3
//! shapes", "Profile outside loses its only shape". Detaching the shapes from one operation instead keeps them for the others.
use crate::ids::{ObjectId, OperationId};
use crate::model::{PartDef, ProjectData};
use crate::selection::Selection;

/// One operation that uses some of the shapes about to be deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Impact {
    pub op: OperationId,
    /// Its name as the Operations panel shows it.
    pub name: String,
    /// How many of its objects (a placed text or a group counts once) are among the shapes, and how many it has in all.
    pub losing: usize,
    pub total: usize,
    /// In the group editor: it also cuts something outside the opened group, which is not counted.
    pub outside: bool,
}

impl Impact {
    /// It would be left with nothing to cut.
    pub fn emptied(&self) -> bool {
        self.losing >= self.total && !self.outside
    }
    /// The sentence the question shows.
    pub fn text(&self) -> String {
        use crate::i18n::{tr_f, tr_nf};
        if self.emptied() {
            if self.total == 1 {
                tr_f(
                    "{op} loses its only shape and will have nothing to cut",
                    &[("op", &self.name)],
                )
            } else {
                tr_f(
                    "{op} loses all {n} of its shapes and will have nothing to cut",
                    &[("op", &self.name), ("n", &self.total)],
                )
            }
        } else if self.outside {
            tr_nf(
                self.losing as u64,
                "{op} loses {n} shape in this group",
                "{op} loses {n} shapes in this group",
                &[("op", &self.name)],
            )
        } else {
            tr_nf(
                self.total as u64,
                "{op} loses {k} of its {n} shape",
                "{op} loses {k} of its {n} shapes",
                &[("op", &self.name), ("k", &self.losing), ("n", &self.total)],
            )
        }
    }
}

/// The operations that would lose shapes if `sel` were deleted, in the order of the operation list. The shapes of the groups that stay
/// count too, once each.
pub fn impact(d: &ProjectData, sel: &Selection) -> Vec<Impact> {
    let left = crate::nesting::placed_counts(d, |i| !sel.contains(&i.id));
    let grouped = |o| {
        let stay = d
            .parts
            .iter()
            .filter(|p| left.get(&p.id).is_some_and(|&n| n > 0));
        stay.map(|p| d.unit_count_of(p.loops.iter().filter(|l| d.op_cuts(o, l))))
            .sum::<usize>()
    };
    d.ops
        .iter()
        .filter_map(|o| {
            let total = d.unit_count_of(d.loops.iter().filter(|l| d.op_cuts(o, l)));
            let losing = d.unit_count_of(
                d.loops
                    .iter()
                    .filter(|l| sel.contains(&l.id))
                    .filter(|l| d.op_cuts(o, l)),
            );
            (losing > 0).then(|| Impact {
                op: o.id,
                name: crate::objects::operation_name(o),
                losing,
                total: total + grouped(o),
                outside: d.opened.as_ref().is_some_and(|g| g.ops.contains(&o.id)),
            })
        })
        .collect()
}

/// An operation that cuts a group about to be deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupImpact {
    pub op: OperationId,
    /// The sentence the question shows.
    pub text: String,
    /// The group has linked copies that stay: taking it out of the operation would take those out too.
    pub linked: bool,
}

/// What deleting the groups `insts` takes from the operations, one sentence per operation and definition it cuts: "Pocket loses 1 group
/// (2 remain)", or, for the last copies, that the operation loses the group (which goes with them).
pub fn instance_impact(d: &ProjectData, insts: &Selection) -> Vec<GroupImpact> {
    use crate::i18n::{tr_f, tr_nf};
    let mut out = Vec::new();
    // each place a Part is nested in counts
    let all = crate::nesting::placed_counts(d, |_| true);
    let left = crate::nesting::placed_counts(d, |i| !insts.contains(&i.id));
    let elsewhere = crate::nesting::elsewhere(d);
    let count = |of: &std::collections::HashMap<ObjectId, usize>, p: &PartDef| {
        of.get(&p.id).copied().unwrap_or(0)
    };
    for o in &d.ops {
        for p in d
            .parts
            .iter()
            .filter(|p| p.loops.iter().any(|l| d.op_cuts(o, l)))
        {
            let total = count(&all, p);
            let losing = total.saturating_sub(count(&left, p));
            if losing == 0 {
                continue;
            }
            let op = crate::objects::operation_name(o);
            let outside = elsewhere.contains(&p.id);
            let text = if losing >= total && outside {
                tr_f(
                    "{op} loses the group {part} here; its copies outside this group stay",
                    &[("op", &op), ("part", &p.name)],
                )
            } else if losing >= total {
                tr_f(
                    "{op} loses the group {part}",
                    &[("op", &op), ("part", &p.name)],
                )
            } else {
                tr_nf(
                    losing as u64,
                    "{op} loses {n} group ({k} remain)",
                    "{op} loses {n} groups ({k} remain)",
                    &[("op", &op), ("k", &(total - losing))],
                )
            };
            out.push(GroupImpact {
                op: o.id,
                text,
                linked: losing < total || outside,
            });
        }
    }
    out
}

/// The shapes and groups of `sel` that *Detach* may take out of an operation: a group with linked copies that stay is not one, because
/// they would be taken out too.
pub fn detachable(d: &ProjectData, sel: &Selection) -> Selection {
    let left = crate::nesting::placed_counts(d, |i| !sel.contains(&i.id));
    let elsewhere = crate::nesting::elsewhere(d);
    let shared = |i: &crate::model::PartInstance| {
        let held = crate::nesting::reachable_from(d, [i.part]);
        (held.iter()).any(|p| left.get(p).is_some_and(|&n| n > 0) || elsewhere.contains(p))
    };
    let groups = d.instances.iter().filter(|i| !shared(i)).map(|i| i.id);
    (d.loops.iter().map(|l| l.id).chain(groups))
        .filter(|id| sel.contains(id))
        .collect()
}

/// Takes the shapes of `sel` out of operation `op` only: the shapes stay, and so do the other operations' links to them. True when
/// something changed.
pub fn detach(d: &mut ProjectData, sel: &Selection, op: OperationId) -> bool {
    crate::shapes::edit_operation_shapes(d, sel, op, crate::shapes::Membership::Remove)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    #[test]
    fn deleting_names_the_operations_that_lose_shapes_and_detaching_spares_the_rest() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [100.0, 60.0], 0.0, None),
            shapes::new_point([10.0, 10.0], None),
            shapes::new_point([90.0, 10.0], None),
        ];
        crate::ids::normalize(&mut d);
        let ids: Vec<crate::ids::ObjectId> = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(
            &mut d,
            &[ids[0]].into_iter().collect(),
            crate::opkind::OpKind::Outside,
        );
        let profile = d.act.unwrap();
        shapes::add_operation(
            &mut d,
            &[ids[1], ids[2]].into_iter().collect(),
            crate::opkind::OpKind::Drill,
        );
        let drill = d.act.unwrap();
        // the first point is shared with the profile too
        shapes::edit_operation_shapes(
            &mut d,
            &[ids[1]].into_iter().collect(),
            profile,
            shapes::Membership::Add,
        );
        let sel: Selection = [ids[1]].into_iter().collect();
        let im = impact(&d, &sel);
        assert_eq!(
            im.iter()
                .map(|i| (i.op, i.losing, i.total))
                .collect::<Vec<_>>(),
            vec![(profile, 1, 2), (drill, 1, 2)]
        );
        assert_eq!(im[1].text(), "Drill loses 1 of its 2 shapes");
        assert!(impact(&d, &[ids[0], ids[1]].into_iter().collect())[0].emptied());
        assert_eq!(
            impact(&d, &[ids[0], ids[1]].into_iter().collect())[0].text(),
            "Profile outside loses all 2 of its shapes and will have nothing to cut"
        );
        // detach from the profile only: the point stays, still drilled
        assert!(detach(&mut d, &sel, profile));
        assert_eq!(d.loops.len(), 3);
        assert!(d.loops[1].uses_operation(drill) && !d.loops[1].uses_operation(profile));
        assert_eq!(impact(&d, &sel).len(), 1);
        assert!(impact(&d, &[ids[0]].into_iter().collect())[0]
            .text()
            .contains("its only shape"));
        assert!(impact(&d, &Selection::new()).is_empty());
    }

    /// An operation that also cuts a group has something left.
    #[test]
    fn a_group_that_stays_is_something_to_cut() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [20.0, 20.0], 0.0, None),
            shapes::new_rect([30.0, 0.0], [50.0, 20.0], 0.0, None),
        ];
        crate::ids::normalize(&mut d);
        let [a, b] = [d.loops[0].id, d.loops[1].id];
        shapes::add_operation(&mut d, &[a, b].into(), crate::opkind::OpKind::Outside);
        let group = crate::parts::make_part(&mut d, &[b].into(), "G").unwrap();
        let im = impact(&d, &[a].into());
        assert!(!im[0].emptied() && im[0].text().contains("loses 1 of its 2 shapes"));
        assert!(impact(&d, &[a, group].into())[0].emptied(), "it goes too");
    }

    /// The group editor's drawing holds one group: an operation that also cuts something outside it is not left without shapes.
    #[test]
    fn in_the_group_editor_an_operation_keeps_what_it_cuts_outside() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [20.0, 20.0], 0.0, None),
            shapes::new_rect([30.0, 0.0], [50.0, 20.0], 0.0, None),
        ];
        crate::ids::normalize(&mut d);
        let [a, b] = [d.loops[0].id, d.loops[1].id];
        shapes::add_operation(
            &mut d,
            &[a, b].into_iter().collect(),
            crate::opkind::OpKind::Outside,
        );
        shapes::add_operation(
            &mut d,
            &[b].into_iter().collect(),
            crate::opkind::OpKind::Online,
        );
        let group = crate::parts::make_part(&mut d, &[b].into_iter().collect(), "G").unwrap();
        let s = crate::parts::edit_session(&d, group).unwrap();
        let im = impact(&s, &s.loops.iter().map(|l| l.id).collect());
        assert_eq!(
            im.iter().map(Impact::emptied).collect::<Vec<_>>(),
            [false, true]
        );
        assert!(im[0].text().contains("in this group"), "{}", im[0].text());
    }

    /// Detach leaves a placed group in the drawing, without this one operation. Not one with linked copies, which would lose it too.
    #[test]
    fn a_group_is_detached_unless_it_has_linked_copies() {
        let mut d = shapes::blank_project().data;
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [20.0, 20.0], 0.0, None),
            shapes::new_rect([30.0, 0.0], [50.0, 20.0], 0.0, None),
        ];
        crate::ids::normalize(&mut d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(&mut d, &all, crate::opkind::OpKind::Outside);
        let first = d.act.unwrap();
        shapes::add_operation(&mut d, &all, crate::opkind::OpKind::Online);
        let group = crate::parts::make_part(&mut d, &all, "G").unwrap();
        let sel = Selection::from([group]);
        assert_eq!(detachable(&d, &sel), sel);
        assert!(instance_impact(&d, &sel).iter().all(|i| !i.linked));
        let mut linked = d.clone();
        crate::parts::duplicate_instance(&mut linked, group, 0.0, 40.0).unwrap();
        assert!(detachable(&linked, &sel).is_empty());
        assert!(instance_impact(&linked, &sel).iter().all(|i| i.linked));

        assert!(detach(&mut d, &sel, first));
        let cut = crate::expand::cutting(&d);
        assert_eq!(cut.loops.len(), 2);
        let kept = d.ops[1].id;
        assert!(cut.loops.iter().all(|l| l.ops == [kept]));
    }
}

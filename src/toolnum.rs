//! Tool numbers (`T#`) and length offsets (`H#`) of the tools a program uses (`docs/architecture/cam.md`).
//!
//! The slot belongs to the machine, not the tool: the same cutter can be slot 3 on one machine and slot 7 on another. A tool's number
//! is resolved at generate time, first match wins:
//!
//! 1. the machine's tool table (`Machine.tool_table`) entry for the tool's id (the generator reads the project's copy of the machine,
//!    `ProjectData.machine`);
//! 2. the tool's own number (`Tool.number`);
//! 3. the order of first use in the program, only when the post says `tool_numbers = "first_use"`. These numbers skip every number
//!    already taken by a tool resolved in steps 1 and 2 *in this program*, so a numbered tool used later never shares its number.
//!
//! With `tool_numbers = "required"` a used tool that resolves to step 3 is an error naming each such tool. Two different used tools
//! on one number are an error with every post. The length offset is the table entry's own (when the number came from the table), else
//! the tool's (`Tool.length_offset`), else the resolved number (`H5` for `T5`, the Fanuc / Mach convention).
use crate::i18n::{tr, tr_f};
use crate::model::{Machine, Tool, ToolSlot};
use crate::post::ToolNumbers;
use crate::program::NumberFrom;

/// A tool's resolved number, length offset and where the number came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub number: u16,
    pub offset: u16,
    pub from: NumberFrom,
}

fn label(t: &Tool) -> &str {
    if t.name.trim().is_empty() {
        &t.id
    } else {
        &t.name
    }
}

/// The numbers of `used` (the tools of one program, in order of first use, each once) on `machine`, for a post whose
/// `caps.tool_numbers` is `mode`. The error is a sentence for the export notes.
pub fn resolve(
    used: &[&Tool],
    machine: &Machine,
    mode: ToolNumbers,
) -> Result<Vec<Resolved>, String> {
    let empty = machine.tool_table.iter().filter(|s| s.is_empty());
    let empty: std::collections::BTreeSet<u16> = empty.map(|s| s.number).collect();
    // steps 1 and 2
    let fixed: Vec<Option<Resolved>> = used
        .iter()
        .map(|t| {
            if let Some(s) = machine.tool_table.iter().find(|s| s.tool_id == t.id) {
                return Some(Resolved {
                    number: s.number,
                    offset: s.length_offset.unwrap_or(s.number),
                    from: NumberFrom::Rack,
                });
            }
            // its own number, unless the rack says that slot is empty: a tool changer would fetch nothing there
            t.number.filter(|n| !empty.contains(n)).map(|n| Resolved {
                number: n,
                offset: t.length_offset.unwrap_or(n),
                from: NumberFrom::Tool,
            })
        })
        .collect();
    if mode == ToolNumbers::Required {
        let missing: Vec<&str> = used
            .iter()
            .zip(&fixed)
            .filter(|(_, r)| r.is_none())
            .map(|(t, _)| label(t))
            .collect();
        if !missing.is_empty() {
            return Err(tr_f("This post changes tools itself, so every tool needs its rack slot, and these have none: {tools}. Put them in the machine's tool rack (or give the tool a number in the tool manager).",
                            &[("tools", &missing.join(", "))]));
        }
    }
    // step 3: order of first use, skipping the numbers taken above and the empty slots
    let taken: std::collections::BTreeSet<u16> = fixed
        .iter()
        .flatten()
        .map(|r| r.number)
        .chain(empty)
        .collect();
    let mut next: u16 = 1;
    let out: Vec<Resolved> = used
        .iter()
        .zip(fixed)
        .map(|(t, r)| {
            r.unwrap_or_else(|| {
                while next < u16::MAX && taken.contains(&next) {
                    next = next.saturating_add(1);
                }
                let n = next;
                next = next.saturating_add(1);
                Resolved {
                    number: n,
                    offset: t.length_offset.unwrap_or(n),
                    from: NumberFrom::FirstUse,
                }
            })
        })
        .collect();
    // two different tools on one number: the wrong cutter would be loaded (the rule the tool rack tab shows at its rows: `rack_problems`)
    let numbers: Vec<u16> = out.iter().map(|r| r.number).collect();
    let clash: Vec<String> = same(&numbers)
        .iter()
        .map(|g| {
            format!(
                "T{} ({})",
                numbers[g[0]],
                g.iter()
                    .map(|&i| label(used[i]))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect();
    if !clash.is_empty() {
        return Err(tr_f("Two tools have the same tool number, so the machine would load the wrong one: {clash}. Give each tool its own slot in the machine's tool rack.", &[("clash", &clash.join("; "))]));
    }
    Ok(out)
}

/// The positions in `keys` that share a key with another one: a group per key that occurs more than once, each in order, the groups in the
/// order of their first position. Two tools of one program on one number (`resolve`), and two rows of a tool rack on one slot or with one
/// tool (`rack_problems`).
pub fn same<K: PartialEq>(keys: &[K]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![];
    for (i, k) in keys.iter().enumerate() {
        if keys[..i].contains(k) {
            continue;
        }
        let g: Vec<usize> = (i..keys.len()).filter(|&j| keys[j] == *k).collect();
        if g.len() > 1 {
            out.push(g);
        }
    }
    out
}

/// What is wrong with a row of a machine's tool rack (`Machine.tool_table`), for the tool rack tab to show at the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RackProblem {
    /// Other rows (by index) have the same slot: two tools on one number, so the machine would load the wrong one (`resolve` refuses a
    /// program that uses both).
    SlotTaken { others: Vec<usize> },
    /// The same tool is in other rows (by index) too: `resolve` takes the first row, the others mean nothing.
    ToolTwice { others: Vec<usize> },
    /// Slot 0: most controllers read `T0` as "no tool".
    SlotZero,
    /// The rack names a tool the tool library does not have (deleted, or from another library).
    UnknownTool,
}

impl RackProblem {
    /// What is wrong, for the row; `slot` gives the slot number of a row (the other rows are named by their slot, never by a tool id).
    pub fn message(&self, slot: impl Fn(usize) -> u16) -> String {
        let list = |o: &[usize]| {
            o.iter()
                .map(|&i| format!("T{}", slot(i)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match self {
            RackProblem::SlotTaken { others } => tr_f("Another row has slot {slot} too: the machine would load the wrong tool. Give each tool its own slot.", &[("slot", &slot(others[0]))]),
            RackProblem::ToolTwice { others } => tr_f("This tool is in another slot too ({slots}): the program uses the first one listed.", &[("slots", &list(others))]),
            RackProblem::SlotZero => tr("Slot 0 means \"no tool\" on most controllers: use 1 or more.").into(),
            RackProblem::UnknownTool => tr("This tool is not in the tool library: pick one.").into(),
        }
    }
}

/// The problems of each row of a tool rack (an empty list for a good row): two rows on one slot, one tool in two rows, slot 0, a tool
/// `tools` (the library) does not have. An empty slot is a good row, also when there are several.
pub fn rack_problems(table: &[ToolSlot], tools: &[Tool]) -> Vec<Vec<RackProblem>> {
    let mut out: Vec<Vec<RackProblem>> = table
        .iter()
        .map(|s| {
            let mut v = vec![];
            if s.number == 0 {
                v.push(RackProblem::SlotZero);
            }
            if !s.is_empty() && !tools.iter().any(|t| t.id == s.tool_id) {
                v.push(RackProblem::UnknownTool);
            }
            v
        })
        .collect();
    let numbers: Vec<u16> = table.iter().map(|s| s.number).collect();
    for g in same(&numbers) {
        for &i in &g {
            out[i].push(RackProblem::SlotTaken {
                others: g.iter().copied().filter(|&j| j != i).collect(),
            });
        }
    }
    let ids: Vec<&str> = table.iter().map(|s| s.tool_id.as_str()).collect();
    // empty slots share the empty id, which is no tool
    for g in same(&ids).into_iter().filter(|g| !ids[g[0]].is_empty()) {
        for &i in &g {
            out[i].push(RackProblem::ToolTwice {
                others: g.iter().copied().filter(|&j| j != i).collect(),
            });
        }
    }
    out
}

/// The rack slot of a tool on a machine: the first row that lists it, as `resolve` reads it.
pub fn slot_of<'a>(m: &'a Machine, tool_id: &str) -> Option<&'a ToolSlot> {
    m.tool_table.iter().find(|s| s.tool_id == tool_id)
}

/// The lowest slot number from 1 up that no row has: the slot of a new row.
pub fn free_slot(table: &[ToolSlot]) -> u16 {
    (1..=u16::MAX)
        .find(|n| !table.iter().any(|s| s.number == *n))
        .unwrap_or(u16::MAX)
}

/// The rack sorted by slot (rows with one slot keep their order).
pub fn sorted(table: &[ToolSlot]) -> Vec<ToolSlot> {
    let mut t = table.to_vec();
    t.sort_by_key(|s| s.number);
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Tool, ToolSlot};

    fn tool(id: &str, number: Option<u16>, off: Option<u16>) -> Tool {
        let mut t = crate::setup::starter_tools(Default::default()).remove(0);
        t.id = id.into();
        t.name = format!("tool {id}");
        t.number = number;
        t.length_offset = off;
        t
    }
    fn rack(slots: &[(&str, u16, Option<u16>)]) -> Machine {
        Machine {
            tool_table: slots
                .iter()
                .map(|&(id, n, h)| ToolSlot {
                    tool_id: id.into(),
                    number: n,
                    length_offset: h,
                    note: String::new(),
                })
                .collect(),
            ..Machine::default()
        }
    }
    fn nums(r: &[Resolved]) -> Vec<(u16, u16, NumberFrom)> {
        r.iter().map(|r| (r.number, r.offset, r.from)).collect()
    }
    use NumberFrom::*;

    #[test]
    fn the_table_wins_over_the_tool_which_wins_over_first_use() {
        let (a, b, c) = (
            tool("a", Some(3), None),
            tool("b", Some(4), None),
            tool("c", None, None),
        );
        let m = rack(&[("a", 7, None), ("zz", 9, None)]);
        let r = resolve(&[&a, &b, &c], &m, ToolNumbers::FirstUse).unwrap();
        assert_eq!(nums(&r), vec![(7, 7, Rack), (4, 4, Tool), (1, 1, FirstUse)]);
        // the first matching slot of the table is the one
        let m2 = rack(&[("a", 5, None), ("a", 6, None)]);
        assert_eq!(
            resolve(&[&a], &m2, ToolNumbers::Required).unwrap()[0].number,
            5
        );
    }

    #[test]
    fn without_any_number_it_is_the_order_of_first_use() {
        let (a, b, c) = (
            tool("a", None, None),
            tool("b", None, None),
            tool("c", None, None),
        );
        let r = resolve(&[&b, &a, &c], &Machine::default(), ToolNumbers::FirstUse).unwrap();
        assert_eq!(
            nums(&r),
            vec![(1, 1, FirstUse), (2, 2, FirstUse), (3, 3, FirstUse)]
        );
    }

    #[test]
    fn first_use_numbers_skip_the_numbers_taken_in_this_program() {
        // b (used second) has number 1, so a (used first) gets 2 and c 3; d's slot 4 is skipped too
        let (a, b, c, d, e) = (
            tool("a", None, None),
            tool("b", Some(1), None),
            tool("c", None, None),
            tool("d", None, None),
            tool("e", None, None),
        );
        let m = rack(&[("d", 4, None), ("unused", 2, None)]);
        let r = resolve(&[&a, &b, &c, &d, &e], &m, ToolNumbers::FirstUse).unwrap();
        assert_eq!(
            r.iter().map(|r| r.number).collect::<Vec<_>>(),
            vec![2, 1, 3, 4, 5]
        );
        // a slot of a tool this program does not use is not taken
        let r = resolve(&[&a], &m, ToolNumbers::FirstUse).unwrap();
        assert_eq!(r[0].number, 1);
    }

    #[test]
    fn the_length_offset_defaults_to_the_number_and_can_be_set() {
        let (a, b, c, d) = (
            tool("a", None, Some(21)),
            tool("b", Some(8), Some(18)),
            tool("c", Some(9), Some(19)),
            tool("d", None, None),
        );
        // a's slot has no offset of its own: the slot number, not the tool's 21 (that goes with the tool's own number)
        let m = rack(&[("a", 5, None), ("c", 6, Some(16))]);
        let r = resolve(&[&a, &b, &c, &d], &m, ToolNumbers::FirstUse).unwrap();
        assert_eq!(
            nums(&r),
            vec![(5, 5, Rack), (8, 18, Tool), (6, 16, Rack), (1, 1, FirstUse)]
        );
        // a first-use tool keeps its own offset
        let r = resolve(
            &[&tool("e", None, Some(30))],
            &Machine::default(),
            ToolNumbers::FirstUse,
        )
        .unwrap();
        assert_eq!(nums(&r), vec![(1, 30, FirstUse)]);
    }

    #[test]
    fn required_numbers_name_every_tool_without_one() {
        let (a, b, c) = (
            tool("a", None, None),
            tool("b", Some(2), None),
            tool("c", None, None),
        );
        let e = resolve(
            &[&a, &b, &c],
            &rack(&[("x", 1, None)]),
            ToolNumbers::Required,
        )
        .unwrap_err();
        assert!(e.contains("tool a, tool c") && !e.contains("tool b"), "{e}");
        assert!(resolve(&[&b], &Machine::default(), ToolNumbers::Required).is_ok());
    }

    #[test]
    fn two_tools_on_one_number_is_an_error_with_every_post() {
        let (a, b, c) = (
            tool("a", None, None),
            tool("b", Some(5), None),
            tool("c", None, None),
        );
        let m = rack(&[("a", 5, None), ("c", 7, None)]);
        for mode in [ToolNumbers::FirstUse, ToolNumbers::Required] {
            let e = resolve(&[&a, &b, &c], &m, mode).unwrap_err();
            assert!(
                e.contains("T5 (tool a, tool b)") && !e.contains("T7"),
                "{e}"
            );
        }
        // the same tool used again is not a clash (each tool comes once), and two slots of unused tools never clash
        assert!(resolve(
            &[&a, &c],
            &rack(&[("a", 5, None), ("c", 7, None), ("x", 7, None)]),
            ToolNumbers::Required
        )
        .is_ok());
    }

    #[test]
    fn the_rack_tab_shows_each_rows_problems() {
        let lib = vec![
            tool("a", None, None),
            tool("b", None, None),
            tool("c", None, None),
        ];
        let slot = |id: &str, n: u16| ToolSlot {
            tool_id: id.into(),
            number: n,
            length_offset: None,
            note: String::new(),
        };
        // a good rack
        let good = vec![slot("a", 11), slot("b", 10)];
        assert!(rack_problems(&good, &lib).iter().all(|p| p.is_empty()));
        // two tools in slot 5, tool a in two slots, slot 0 and a tool the library does not have
        let bad = vec![
            slot("a", 5),
            slot("b", 5),
            slot("a", 7),
            slot("c", 0),
            slot("gone", 9),
        ];
        let p = rack_problems(&bad, &lib);
        assert_eq!(
            p[0],
            vec![
                RackProblem::SlotTaken { others: vec![1] },
                RackProblem::ToolTwice { others: vec![2] }
            ]
        );
        assert_eq!(p[1], vec![RackProblem::SlotTaken { others: vec![0] }]);
        assert_eq!(p[2], vec![RackProblem::ToolTwice { others: vec![0] }]);
        assert_eq!(p[3], vec![RackProblem::SlotZero]);
        assert_eq!(p[4], vec![RackProblem::UnknownTool]);
        let n = |i: usize| bad[i].number;
        assert!(p[1][0].message(n).contains("slot 5"));
        assert!(p[2][0].message(n).contains("(T5)"));
        // empty slots are good rows, however many: they share an id that is no tool. Their number still counts
        let gaps = vec![slot("a", 1), slot("", 3), slot("", 4), slot("", 1)];
        let p = rack_problems(&gaps, &lib);
        assert!(p[1].is_empty() && p[2].is_empty(), "{p:?}");
        assert_eq!(p[3], vec![RackProblem::SlotTaken { others: vec![0] }]);
        assert_eq!(free_slot(&gaps), 2);
        // a tool without a slot does not get the number of an empty one
        let empty = Machine {
            tool_table: vec![slot("", 1), slot("zz", 2)],
            ..Machine::default()
        };
        let r = resolve(&[&lib[0]], &empty, ToolNumbers::FirstUse).unwrap();
        assert_eq!(r[0].number, 2);
        // nor when it is the tool's own number: a post that needs a slot says there is none
        let mut own = lib[0].clone();
        own.number = Some(1);
        let r = resolve(&[&own], &empty, ToolNumbers::FirstUse).unwrap();
        assert_eq!(r[0].number, 2);
        assert!(resolve(&[&own], &empty, ToolNumbers::Required).is_err());
        // the rule `resolve` refuses a program by: the two tools of slot 5 used together
        let (a, b) = (&lib[0], &lib[1]);
        let m = Machine {
            tool_table: bad.clone(),
            ..Machine::default()
        };
        assert!(resolve(&[a, b], &m, ToolNumbers::Required)
            .unwrap_err()
            .contains("T5 (tool a, tool b)"));
        assert_eq!(same(&[5, 5, 7]), vec![vec![0, 1]]);
        assert!(same::<u16>(&[]).is_empty());
        // a tool's slot is the first row, a new row takes the lowest free slot, sorting keeps rows of one slot in order
        assert_eq!(slot_of(&m, "a").map(|s| s.number), Some(5));
        assert_eq!(slot_of(&m, "zz"), None);
        assert_eq!(free_slot(&bad), 1);
        assert_eq!(free_slot(&[slot("a", 1), slot("b", 2)]), 3);
        assert_eq!(
            sorted(&bad)
                .iter()
                .map(|s| (s.tool_id.as_str(), s.number))
                .collect::<Vec<_>>(),
            vec![("c", 0), ("a", 5), ("b", 5), ("a", 7), ("gone", 9)]
        );
    }
}

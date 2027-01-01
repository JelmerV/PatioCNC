//! What a finding leads to: the setting, the tool, the shapes, the stock or the machine that would resolve it. The window follows
//! it (*Go to operation*, *Job setup*, *Machines*) and decides nothing of its own.
use super::{Finding, Kind};
use crate::model::OpParams;
use crate::opkind::{shows, OpKind, Setting};
use crate::role::ToolRole;
use crate::toolpath::note::Remedy;

impl Finding {
    /// What would resolve it: what the check or the generator's note named for this one, else what its kind needs.
    pub fn leads_to(&self) -> Remedy {
        self.remedy
            .clone()
            .unwrap_or_else(|| self.kind.remedy(self.op))
    }
}

impl Remedy {
    /// The setting on the card of an operation with settings `p` that this names, as a row that is there now: a depth that follows
    /// the stock is changed by its offset, and what belongs to an option that is off by turning the option on. `None` when what
    /// helps is not on the card.
    pub fn setting(&self, p: &OpParams) -> Option<Setting> {
        let named = match self {
            Remedy::Setting { setting, .. } => *setting,
            Remedy::Tool { role, .. } => match role {
                ToolRole::Main => Setting::Tool,
                // the second cutter of a pocket is the one that clears its corners
                ToolRole::Second if p.kind == OpKind::Pocket => Setting::Rest,
                ToolRole::Second => Setting::Tool2,
                ToolRole::Detail => Setting::Rest,
            },
            Remedy::Shapes { .. } => Setting::Shapes,
            Remedy::Stock | Remedy::Machine | Remedy::Post | Remedy::Report | Remedy::None => {
                return None
            }
        };
        let instead = match named.row() {
            Setting::Depth => Setting::ThroughOffset,
            Setting::TabLayout => Setting::Tabs,
            Setting::FinishPass => Setting::WallLeave,
            Setting::SheetStock => Setting::Sheet,
            _ => named,
        };
        [named, instead].into_iter().find(|s| shows(p.kind, *s, p))
    }
}

impl Kind {
    /// What a finding of this kind about operation `op` needs, as its sentence says it.
    fn remedy(self, op: Option<usize>) -> Remedy {
        let set = |setting| Remedy::Setting { op, setting };
        let tool = |role| Remedy::Tool { op, role };
        match self {
            Kind::TooDeep | Kind::Spoilboard | Kind::DeeperThanStock | Kind::PlugMismatch => {
                set(Setting::Depth)
            }
            Kind::Shank
            | Kind::HolderStock
            | Kind::TooSmall
            | Kind::Overcut
            | Kind::NoToolpath
            | Kind::ToolLoad
            | Kind::ToolNotUsed => tool(ToolRole::Main),
            // the clamps are part of the job setup, with the stock they hold
            Kind::Clamp | Kind::Holder | Kind::StockExceedsMachine | Kind::ZeroMismatch => {
                Remedy::Stock
            }
            // the work area, the Z travel, the safe height and the tool rack are the machine's
            Kind::OutOfArea
            | Kind::ZTravel
            | Kind::RapidCut
            | Kind::SafeHeight
            | Kind::ToolNumbers => Remedy::Machine,
            Kind::CutLoose | Kind::TabsLeftOut => set(Setting::Tabs),
            Kind::TabCut => set(Setting::TabLayout),
            Kind::ChamferReach => set(Setting::Overrun),
            Kind::PlugReach => set(Setting::Sheet),
            Kind::TooClose
            | Kind::NotCut
            | Kind::NotAsDrawn
            | Kind::OutsideStock
            | Kind::BesideSheets
            | Kind::OnTwoSheets
            | Kind::NoOperation
            | Kind::OpenContour
            | Kind::EmptyOperation => Remedy::Shapes { op },
            // the order of the operations, a skipped group, or a setting only the finding itself can name
            Kind::LooseOrder
            | Kind::ChamferOrder
            | Kind::AllSkipped
            | Kind::Setting
            | Kind::Post
            | Kind::Program
            | Kind::Unchecked => Remedy::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opkind::OpKind;
    use crate::toolpath::note::{Note, NoteCode};

    fn finding(kind: Kind, op: Option<usize>) -> Finding {
        Finding {
            sheet: None,
            remedy: None,
            kind,
            op,
            mv: None,
            at: [0.0; 3],
            count: 1,
            msg: String::new(),
            clamps: vec![],
        }
    }

    /// Every kind with where it leads, one by one: a new kind does not compile without a remedy, and a changed one is seen here.
    #[test]
    fn every_kind_leads_where_its_sentence_says() {
        let op = Some(1);
        let set = |setting| Remedy::Setting { op, setting };
        let tool = Remedy::Tool {
            op,
            role: ToolRole::Main,
        };
        let shapes = Remedy::Shapes { op };
        let table = [
            (Kind::TooDeep, set(Setting::Depth)),
            (Kind::Spoilboard, set(Setting::Depth)),
            (Kind::OutOfArea, Remedy::Machine),
            (Kind::ZTravel, Remedy::Machine),
            (Kind::RapidCut, Remedy::Machine),
            (Kind::Shank, tool.clone()),
            (Kind::Clamp, Remedy::Stock),
            (Kind::Holder, Remedy::Stock),
            (Kind::HolderStock, tool.clone()),
            (Kind::TooSmall, tool.clone()),
            (Kind::Overcut, tool.clone()),
            (Kind::Program, Remedy::None),
            (Kind::Unchecked, Remedy::None),
            (Kind::Setting, Remedy::None),
            (Kind::Post, Remedy::None),
            (Kind::SafeHeight, Remedy::Machine),
            (Kind::ToolNumbers, Remedy::Machine),
            (Kind::DeeperThanStock, set(Setting::Depth)),
            (Kind::TabsLeftOut, set(Setting::Tabs)),
            (Kind::NotCut, shapes.clone()),
            (Kind::NotAsDrawn, shapes.clone()),
            (Kind::ToolLoad, tool.clone()),
            (Kind::ToolNotUsed, tool.clone()),
            (Kind::NoToolpath, tool),
            (Kind::CutLoose, set(Setting::Tabs)),
            (Kind::LooseOrder, Remedy::None),
            (Kind::ChamferOrder, Remedy::None),
            (Kind::ChamferReach, set(Setting::Overrun)),
            (Kind::TooClose, shapes.clone()),
            (Kind::TabCut, set(Setting::TabLayout)),
            (Kind::ZeroMismatch, Remedy::Stock),
            (Kind::PlugReach, set(Setting::Sheet)),
            (Kind::PlugMismatch, set(Setting::Depth)),
            (Kind::OutsideStock, shapes.clone()),
            (Kind::BesideSheets, shapes.clone()),
            (Kind::OnTwoSheets, shapes.clone()),
            (Kind::StockExceedsMachine, Remedy::Stock),
            (Kind::NoOperation, shapes.clone()),
            (Kind::OpenContour, shapes.clone()),
            (Kind::EmptyOperation, shapes),
            (Kind::AllSkipped, Remedy::None),
        ];
        for (kind, leads) in table {
            assert_eq!(finding(kind, op).leads_to(), leads, "{kind:?}");
        }
    }

    /// A finding names a setting that the operations it is said about have on their card.
    #[test]
    fn the_named_setting_is_on_the_card() {
        let mut p = crate::shapes::default_op_params("1");
        p.tabs = true;
        p.sheet = Some(crate::ids::ObjectId::NONE);
        for (kind, on) in [
            (Kind::TooDeep, OpKind::Pocket),
            (Kind::CutLoose, OpKind::Outside),
            (Kind::TabCut, OpKind::Online),
            (Kind::ChamferReach, OpKind::Chamfer),
            (Kind::PlugReach, OpKind::Plug),
            (Kind::PlugMismatch, OpKind::Plug),
        ] {
            let Remedy::Setting { setting, .. } = finding(kind, Some(0)).leads_to() else {
                panic!("{kind:?} names no setting");
            };
            assert!(
                crate::opkind::shows(on, setting, &p),
                "{kind:?}: {setting:?}"
            );
        }
    }

    #[test]
    fn a_remedy_names_a_row_that_is_on_the_card() {
        let mut p = crate::shapes::default_op_params("1");
        p.kind = OpKind::Outside;
        let set = |setting| Remedy::Setting {
            op: Some(0),
            setting,
        };
        let tool = |role| Remedy::Tool { op: Some(0), role };
        (p.through, p.tabs) = (false, true);
        assert_eq!(set(Setting::Depth).setting(&p), Some(Setting::Depth));
        assert_eq!(
            set(Setting::TabHeight).setting(&p),
            Some(Setting::TabHeight)
        );
        (p.through, p.tabs) = (true, false);
        assert_eq!(
            set(Setting::Depth).setting(&p),
            Some(Setting::ThroughOffset)
        );
        assert_eq!(set(Setting::TabHeight).setting(&p), Some(Setting::Tabs));
        assert_eq!(set(Setting::Hatch).setting(&p), None);
        assert_eq!(tool(ToolRole::Main).setting(&p), Some(Setting::Tool));
        assert_eq!(Remedy::Stock.setting(&p), None);
        p.kind = OpKind::Pocket;
        assert_eq!(tool(ToolRole::Second).setting(&p), Some(Setting::Rest));
        p.kind = OpKind::VCarve;
        assert_eq!(tool(ToolRole::Second).setting(&p), Some(Setting::Tool2));
    }

    #[test]
    fn a_finding_from_a_note_keeps_the_notes_own_remedy() {
        let note = Note::warning("x")
            .code(NoteCode::Other)
            .op(2)
            .setting(Setting::Lead);
        let found = Finding {
            remedy: Some(note.remedy()),
            ..finding(Kind::Setting, Some(2))
        };
        assert_eq!(
            found.leads_to(),
            Remedy::Setting {
                op: Some(2),
                setting: Setting::Lead
            }
        );
    }
}

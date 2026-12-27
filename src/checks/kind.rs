//! What the checks find, and its title in the warnings list.
use super::Finding;
use crate::i18n::{tr, tr_f, tr_nf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    TooDeep,
    Spoilboard,
    OutOfArea,
    ZTravel,
    RapidCut,
    Shank,
    Clamp,
    Holder,
    HolderStock,
    TooSmall,
    Overcut,
    /// The tool does not lift clear of the stock.
    SafeHeight,
    // the order of the operations and what a Chamfer's tip runs in (`sequence`)
    CutLoose,
    LooseOrder,
    ChamferOrder,
    ChamferReach,
    // what stays joined and what no longer holds (`separation`)
    TooClose,
    TabCut,
    // the files of the job are not zeroed the same way (`zeros`)
    ZeroMismatch,
    // the two halves of an inlay (`inlay`)
    PlugReach,
    PlugMismatch,
    // what only the finished job tells (`job`)
    DeeperThanStock,
    ToolLoad,
    ToolNotUsed,
    TabsLeftOut,
    NotCut,
    NotAsDrawn,
    ToolNumbers,
    /// What the machine's post warns of.
    Post,
    /// Any other warning of the generator.
    Setting,
    Program,
    NoToolpath,
    Unchecked,
    // properties of the drawing, found without a toolpath (`drawing`, shown in Design)
    OutsideStock,
    BesideSheets,
    OnTwoSheets,
    StockExceedsMachine,
    NoOperation,
    OpenContour,
    EmptyOperation,
    AllSkipped,
}

impl Kind {
    /// The findings that name clamps (`Finding::clamps`): the cutter or the holder runs into one.
    pub fn about_clamps(self) -> bool {
        matches!(self, Kind::Clamp | Kind::Holder)
    }
    /// The findings that count moves (`Finding::count`): the others count shapes, pieces or tabs, and say how many.
    pub fn counts_moves(self) -> bool {
        matches!(
            self,
            Kind::Clamp
                | Kind::Holder
                | Kind::RapidCut
                | Kind::Shank
                | Kind::OutOfArea
                | Kind::PlugReach
        )
    }
    /// An error rather than a warning, wherever it is shown or counted: a collision with a clamp. No finding stops an export.
    pub fn is_error(self) -> bool {
        self.about_clamps()
    }
    /// Said for information, not as a warning: something is not cut, which may be what the person wants.
    pub fn is_info(self) -> bool {
        matches!(self, Kind::NoOperation | Kind::EmptyOperation)
    }
    /// How serious a finding is, the most serious first: the order in which findings are said where not all of them fit.
    pub fn rank(self) -> u8 {
        match self {
            k if k.is_error() => 0,
            // the machine, the tool or the work can be hurt, or nobody looked
            Kind::Unchecked
            | Kind::Program
            | Kind::RapidCut
            | Kind::HolderStock
            | Kind::Shank
            | Kind::Spoilboard
            | Kind::OutOfArea
            | Kind::ZTravel
            | Kind::SafeHeight
            | Kind::DeeperThanStock
            | Kind::ToolNumbers
            | Kind::TabsLeftOut
            | Kind::CutLoose
            | Kind::LooseOrder => 1,
            k if k.is_info() => 3,
            _ => 2,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Kind::TooDeep => tr("Deeper than the cutting length"),
            Kind::Spoilboard => tr("Cuts into the table"),
            Kind::OutOfArea => tr("Outside the machine"),
            Kind::ZTravel => tr("Not enough Z travel"),
            Kind::RapidCut => tr("Rapid move through material"),
            Kind::Shank => tr("Shank rubbing the walls"),
            Kind::Clamp => tr("Tool hits a clamp"),
            Kind::Holder => tr("Tool holder hits a clamp"),
            Kind::HolderStock => tr("Tool holder hits the stock"),
            Kind::TooSmall => tr("Shape smaller than the tool"),
            Kind::Overcut => tr("Tool cuts past the design"),
            Kind::Setting => tr("Check the settings"),
            Kind::SafeHeight => tr("Safe height too low"),
            Kind::DeeperThanStock => tr("Deeper than the stock"),
            Kind::ToolLoad => tr("Hard on the tool"),
            Kind::ToolNotUsed => tr("Chosen tool not used"),
            Kind::TabsLeftOut => tr("Holding tabs left out"),
            Kind::NotCut => tr("Shapes left out"),
            Kind::NotAsDrawn => tr("Not cut as drawn"),
            Kind::ToolNumbers => tr("Tool numbers differ between files"),
            Kind::Post => tr("Left out by the post processor"),
            Kind::CutLoose => tr("Part cut loose"),
            Kind::LooseOrder => tr("Cut in a loose part"),
            Kind::ChamferOrder => tr("Chamfer out of order"),
            Kind::ChamferReach => tr("Chamfer cuts past the cleared side"),
            Kind::TooClose => tr("Parts too close together"),
            Kind::TabCut => tr("Holding tab cut through"),
            Kind::ZeroMismatch => tr("Different Z zeros"),
            Kind::PlugReach => tr("Plug too close to its pocket"),
            Kind::PlugMismatch => tr("Plug does not fit its pocket"),
            Kind::Program => tr("Problem in the program"),
            Kind::NoToolpath => tr("Nothing is cut"),
            Kind::Unchecked => tr("Checks did not run"),
            Kind::OutsideStock => tr("Shapes outside the stock"),
            Kind::BesideSheets => tr("Shapes beside the sheets"),
            Kind::OnTwoSheets => tr("Shapes on two sheets"),
            Kind::StockExceedsMachine => tr("Stock larger than the machine"),
            Kind::NoOperation => tr("Shapes without an operation"),
            Kind::OpenContour => tr("Open shapes in an operation"),
            Kind::EmptyOperation => tr("Operations without shapes"),
            Kind::AllSkipped => tr("Groups that are not cut"),
        }
    }
}

/// Clamps or operations by their numbers, which count from 1: "1", "1 and 2", "1, 2 and 3".
pub fn numbers(places: &[usize]) -> String {
    let named: Vec<String> = places.iter().map(|i| (i + 1).to_string()).collect();
    match named.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => tr_f(
            "{list} and {last}",
            &[("list", &rest.join(", ")), ("last", last)],
        ),
    }
}

impl Finding {
    /// Whether it is a warning or an error: it is then counted, listed and asked about before an export. One that is only for
    /// information is said where the drawing is made.
    pub fn counts(&self) -> bool {
        !self.kind.is_info()
    }

    /// Its title, with every clamp it is about by number, as the drawing and the job setup number them.
    pub fn title(&self) -> String {
        let mut clamps = self.clamps.clone();
        clamps.sort_unstable();
        let (n, list) = (clamps.len() as u64, numbers(&clamps));
        let clamps = [("clamps", &list as &dyn std::fmt::Display)];
        match self.kind {
            _ if n == 0 => self.kind.title().to_string(),
            Kind::Clamp => tr_nf(
                n,
                "Tool hits clamp {clamps}",
                "Tool hits clamps {clamps}",
                &clamps,
            ),
            Kind::Holder => tr_nf(
                n,
                "Tool holder hits clamp {clamps}",
                "Tool holder hits clamps {clamps}",
                &clamps,
            ),
            _ => self.kind.title().to_string(),
        }
    }
}

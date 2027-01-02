//! What an edit of the random test did to the outlines, as the edit itself says it for [`super::judge`].
use super::beside::Beside;
use super::cut::Cut;
use super::seen::{Line, Seen, P};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The shapes go on under their ids.
    Same,
    /// Groups change: a shape is found again by where it lies.
    Found,
    /// The same, and there may be fewer or more of them, each new one a copy of one that was there.
    Copies,
}

/// The new outline of a shape, the way round the old one runs, and how far along the old one and along that each place is that both have.
pub type Shared = (Line, Vec<(f64, f64)>, f64);
/// What the old outline and the new one have in common: each answer that is right.
pub type Again = Box<dyn Fn(&Seen, &Line) -> Vec<Shared>>;

/// Where a place of a shape goes.
pub type To = Box<dyn Fn(&Seen, P) -> P>;

/// What an edit did to the outlines.
pub struct Did {
    pub how: How,
    /// Where it put a node of a shape.
    pub to: To,
    /// The shapes and groups it took away, which is what was asked for.
    pub gone: Selection,
    /// It took those away for another shape, which has their tabs and start now.
    pub taken_over: bool,
    /// The shapes `gone` ran into each other, and the new ones are what came of them ([`joined`]).
    pub joined: bool,
    /// The new shapes are pieces of this one, which may be one of them.
    pub pieces: Option<ObjectId>,
    /// A click of Trim made them.
    pub cut: Option<Cut>,
    /// It put offsets in the place of these.
    pub beside: Option<Beside>,
    /// The outlines were opened and closed again: a tab waited, and the start is automatic again.
    pub opened: bool,
    /// It made linked outlines again from other settings.
    pub remade: bool,
    /// How many places the user set or took away with it.
    pub set: usize,
    /// It made the outlines of these again from other settings: between what both have a place keeps its share.
    pub again: Option<(Selection, Again)>,
    /// All that was on these is on another part of the outline then, which has to be said.
    pub moves: bool,
    /// Some shapes can be gone after it, which has to be said when they had something.
    pub fewer: bool,
    /// It gave drawn shapes another size or round corners along their own axes.
    pub sized: bool,
    /// It cut the corners of outlines anew.
    pub recut: bool,
    /// It said something.
    pub said: bool,
    /// Its faults count under this name when it is not the command's.
    pub name: Option<&'static str>,
}

impl Did {
    fn new(how: How) -> Self {
        Self {
            how,
            to: Box::new(|_, p| p),
            gone: Selection::new(),
            taken_over: false,
            joined: false,
            pieces: None,
            cut: None,
            beside: None,
            opened: false,
            remade: false,
            set: 0,
            again: None,
            moves: false,
            fewer: false,
            sized: false,
            recut: false,
            said: false,
            name: None,
        }
    }
    /// It changed outlines, or nothing.
    pub fn edit() -> Self {
        Self::new(How::Same)
    }
    /// It changed groups, and moved nothing.
    pub fn regrouped() -> Self {
        Self::new(How::Found)
    }
    pub fn copied() -> Self {
        Self::new(How::Copies)
    }
    /// The nodes of the shapes `of` accepts went to `to`.
    pub fn moved(of: impl Fn(&Seen) -> bool + 'static, to: impl Fn(P) -> P + 'static) -> Self {
        Self {
            to: Box::new(move |s, p| if of(s) { to(p) } else { p }),
            ..Self::edit()
        }
    }
    pub fn gone(self, gone: Selection) -> Self {
        Self { gone, ..self }
    }
    /// It joined the shapes `gone` to others, or they were drawn twice.
    pub fn taken_over(self, gone: Selection) -> Self {
        Self {
            taken_over: true,
            ..self.gone(gone)
        }
    }
    pub fn joined(self, gone: Selection) -> Self {
        Self {
            joined: true,
            ..self.gone(gone)
        }
    }
    pub fn pieces_of(id: ObjectId) -> Self {
        Self {
            pieces: Some(id),
            ..Self::edit()
        }
    }
    pub fn beside(self, of: Selection, by: f64) -> Self {
        Self {
            beside: Some(Beside { of, by }),
            ..self
        }
    }
    pub fn opened(self) -> Self {
        Self {
            opened: true,
            ..self
        }
    }
    pub fn remade(self) -> Self {
        Self {
            remade: true,
            ..self
        }
    }
    pub fn again(self, of: Selection, how: impl Fn(&Seen, &Line) -> Vec<Shared> + 'static) -> Self {
        let again = Some((of, Box::new(how) as Again));
        Self { again, ..self }
    }
    pub fn moves(self) -> Self {
        Self {
            moves: true,
            ..self
        }
    }
    pub fn fewer(self) -> Self {
        Self {
            fewer: true,
            ..self
        }
    }
    pub fn sized(self) -> Self {
        Self {
            sized: true,
            ..self
        }
    }
    pub fn recut(self) -> Self {
        Self {
            recut: true,
            ..self
        }
    }
    pub fn sets(self, set: usize) -> Self {
        Self { set, ..self }
    }
    pub fn named(self, name: &'static str) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }
}

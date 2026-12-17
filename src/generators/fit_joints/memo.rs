//! The last few detections and fits, kept so that the same design with the same settings is worked out once: a fitted set
//! is located by making the shapes of its last fit again, so each frame of a stock-thickness drag would otherwise fit it
//! twice (once at the thickness it has, once at the new one), and the Fit joints window and the joints overlay ask for the
//! same fit as the plan they show.
//!
//! Detection and fitting are deterministic, so a kept result is the one a new run would give, bit for bit. An entry is
//! found by comparing everything the run read (every shape of the design whole, the settings, the thickness), never by a
//! hash alone. The memo is per thread (commands run on the thread that owns the document) and holds [`KEPT`] entries of
//! each kind, the least recently used one going first.
use std::cell::RefCell;
use std::rc::Rc;

use super::FitParams;
use crate::fit_joints::{self, Detection, Fitted, Settings};
use crate::model::LoopData;

/// How many detections and how many fits are kept.
const KEPT: usize = 8;

/// A design fitted: what detection found in it and the shapes after fitting.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub detection: Rc<Detection>,
    pub fitted: Fitted,
}

type Detected = (Vec<LoopData>, Settings, Rc<Detection>);
type Fit = (Vec<LoopData>, FitParams, u64, Rc<Done>);

thread_local! {
    static DETECTED: RefCell<Vec<Detected>> = const { RefCell::new(Vec::new()) };
    static FITS: RefCell<Vec<Fit>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// Detections and fits worked out on this thread (not taken from the memo), for "a move fits nothing again".
    pub(crate) static DETECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static ADJUSTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Forgets everything kept on this thread.
#[cfg(test)]
pub(crate) fn clear() {
    DETECTED.with(|m| m.borrow_mut().clear());
    FITS.with(|m| m.borrow_mut().clear());
}

/// The entry `same` finds in `m`, moved to the end (the most recently used).
fn take<T: Clone, E>(
    m: &mut Vec<E>,
    same: impl Fn(&E) -> bool,
    value: impl Fn(&E) -> T,
) -> Option<T> {
    let i = m.iter().position(same)?;
    let e = m.remove(i);
    let v = value(&e);
    m.push(e);
    Some(v)
}

fn keep<E>(m: &mut Vec<E>, e: E) {
    if m.len() >= KEPT {
        m.remove(0);
    }
    m.push(e);
}

/// What detection finds in `design` with the settings `s` (`fit_joints::detect`).
pub fn detected(design: &[LoopData], s: &Settings) -> Rc<Detection> {
    let hit = DETECTED.with(|m| {
        take(
            &mut m.borrow_mut(),
            |(d, x, _)| x == s && d.as_slice() == design,
            |e| Rc::clone(&e.2),
        )
    });
    if let Some(d) = hit {
        return d;
    }
    #[cfg(test)]
    DETECTIONS.with(|n| n.set(n.get() + 1));
    let d = Rc::new(fit_joints::detect(design, s));
    DETECTED.with(|m| {
        keep(
            &mut m.borrow_mut(),
            (design.to_vec(), s.clone(), Rc::clone(&d)),
        )
    });
    d
}

/// The design `design` detected with `p`'s settings and fitted with them for a stock `stock_t` mm thick ([`super::fit`]).
pub fn fitted(design: &[LoopData], p: &FitParams, stock_t: f64) -> Rc<Done> {
    let t = stock_t.to_bits();
    let hit = FITS.with(|m| {
        take(
            &mut m.borrow_mut(),
            |(d, x, at, _)| *at == t && x == p && d.as_slice() == design,
            |e| Rc::clone(&e.3),
        )
    });
    if let Some(d) = hit {
        return d;
    }
    let s = p.settings();
    let detection = detected(design, &s);
    let groups = detection.analysis.thickness.groups.len();
    #[cfg(test)]
    ADJUSTS.with(|n| n.set(n.get() + 1));
    let fitted = fit_joints::adjust(design, &detection, &p.fitting(groups, stock_t), &s);
    let done = Rc::new(Done { detection, fitted });
    FITS.with(|m| {
        keep(
            &mut m.borrow_mut(),
            (design.to_vec(), p.clone(), t, Rc::clone(&done)),
        )
    });
    done
}

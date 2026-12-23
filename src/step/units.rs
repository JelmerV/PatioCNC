//! The units of a representation context: what one unit of length is in millimetres, and one of angle in radians.
use super::part21::{Entity, Record};
use super::MAX_DEPTH;
use std::collections::HashMap;

/// The most units of one context; real ones have three or four.
const MAX_UNITS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Units {
    /// Millimetres in one unit of length.
    pub mm: f64,
    /// Radians in one unit of angle. A file without cones may leave it out.
    pub rad: Option<f64>,
}

/// The most values of a unit or a context; real ones have at most four.
const MAX_VALUES: usize = 16;

/// The place of the last value. A file may list one unit a million times, so finding its values has to stay cheap.
fn last(r: &Record) -> Result<usize, String> {
    match r.len() {
        n @ 1..=MAX_VALUES => Ok(n - 1),
        n => Err(r.error(format!("has {n} values, which no unit has"))),
    }
}

/// The units read so far. Many representations share a context and many contexts a unit, so each is read once.
#[derive(Default)]
pub(super) struct Known {
    contexts: HashMap<usize, Units>,
    /// How many of the SI unit one of each unit is.
    units: HashMap<usize, f64>,
}

impl Known {
    /// The units of a context (`context_of_items` of a representation).
    pub fn of(&mut self, context: Entity) -> Result<Units, String> {
        if let Some(u) = self.contexts.get(&context.place()) {
            return Ok(*u);
        }
        let u = self.read(context)?;
        self.contexts.insert(context.place(), u);
        Ok(u)
    }

    fn read(&mut self, context: Entity) -> Result<Units, String> {
        let r = context
            .record("GLOBAL_UNIT_ASSIGNED_CONTEXT")
            .ok_or_else(|| {
                format!(
                    "{}: the file does not say in which unit its lengths are",
                    context.label()
                )
            })?;
        let (mut mm, mut rad) = (None, None);
        // the units are its last value, whether it stands alone or in a complex entity
        let list = last(&r)?;
        if r.list(list)?.len() > MAX_UNITS {
            return Err(r.error("has too many units"));
        }
        for u in r.entities(list)? {
            let (slot, base, scale) = if u.is("LENGTH_UNIT") {
                (&mut mm, "METRE", 1000.0)
            } else if u.is("PLANE_ANGLE_UNIT") {
                (&mut rad, "RADIAN", 1.0)
            } else {
                continue;
            };
            let v = match self.units.get(&u.place()) {
                Some(v) => *v,
                None => {
                    let v = in_si(u, base)?;
                    self.units.insert(u.place(), v);
                    v
                }
            } * scale;
            if !(1e-9..=1e9).contains(&v) {
                return Err(format!("{}: not a usable unit", u.label()));
            }
            if slot.is_some_and(|w: f64| (w - v).abs() > 1e-9 * v) {
                return Err(r.error("it names two different units for one quantity"));
            }
            *slot = Some(v);
        }
        let mm =
            mm.ok_or_else(|| r.error("the file does not say in which unit its lengths are"))?;
        Ok(Units { mm, rad })
    }
}

/// How many of the SI unit `base` one `unit` is.
fn in_si(mut unit: Entity, base: &str) -> Result<f64, String> {
    let mut factor = 1.0;
    for _ in 0..MAX_DEPTH {
        if let Some(r) = unit.record("SI_UNIT") {
            let name = last(&r)?;
            if r.word(name)? != base {
                return Err(r.error(format!("should be in {base}")));
            }
            let prefix = name.saturating_sub(1);
            if !r.is_omitted(prefix)? {
                let p = r.word(prefix)?;
                factor *= prefix_of(p).ok_or_else(|| r.error(format!("unknown prefix {p}")))?;
            }
            return Ok(factor);
        }
        // so many of another unit: 1 inch is 25.4 mm
        let Some(r) = unit.record("CONVERSION_BASED_UNIT") else {
            return Err(format!("{}: this unit is not supported", unit.label()));
        };
        let m = r.entity(last(&r)?)?;
        let m = m
            .records()
            .find(|m| m.name().ends_with("MEASURE_WITH_UNIT") && !m.is_empty())
            .ok_or_else(|| format!("{}: should be a measure with its unit", m.label()))?;
        factor *= match m.record(0) {
            Ok(v) => v.number(0)?,
            Err(_) => m.number(0)?,
        };
        unit = m.entity(1)?;
    }
    Err(format!(
        "{}: refers to other units without end",
        unit.label()
    ))
}

fn prefix_of(p: &str) -> Option<f64> {
    Some(match p {
        "KILO" => 1e3,
        "HECTO" => 1e2,
        "DECA" => 1e1,
        "DECI" => 1e-1,
        "CENTI" => 1e-2,
        "MILLI" => 1e-3,
        "MICRO" => 1e-6,
        "NANO" => 1e-9,
        _ => return None,
    })
}

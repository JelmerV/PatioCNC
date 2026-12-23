//! What the solids of a file are called, how often each occurs and in which units it is written: products, their shape
//! representations and the assembly structure.
//!
//! A program may say the same thing in several ways, so everything that describes one part is first put together: a product, its
//! representation, and the representations declared to be the same shape. Occurrences then lead from part to part
//! (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`, or a `MAPPED_ITEM` where there is none), and a part occurs as often as there are ways to
//! it from the top. Where a part stands in the assembly is not read: each solid is analysed in its own coordinates.
use super::part21::{Entity, Record, Table};
use super::units::Units;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most solids a file may hold.
const MAX_SOLIDS: usize = 100_000;
/// The most a part may occur. More is a damaged file, or one made to overflow the count.
const MAX_COUNT: u64 = 1_000_000;

/// The representations whose items are the shape of a part.
const REPRESENTATIONS: [&str; 8] = [
    "SHAPE_REPRESENTATION",
    "ADVANCED_BREP_SHAPE_REPRESENTATION",
    "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
    "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION",
    "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION",
    "FACETED_BREP_SHAPE_REPRESENTATION",
    "CSG_SHAPE_REPRESENTATION",
    "TESSELLATED_SHAPE_REPRESENTATION",
];
/// The solids that are read.
const SOLIDS: [&str; 2] = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS"];
/// Shapes that are not. A part that has nothing else is listed with its reason.
const UNSUPPORTED: [&str; 7] = [
    "FACETED_BREP",
    "CSG_SOLID",
    "EXTRUDED_AREA_SOLID",
    "REVOLVED_AREA_SOLID",
    "SHELL_BASED_SURFACE_MODEL",
    "TESSELLATED_SOLID",
    "TESSELLATED_SHELL",
];

/// A solid of the file, not yet read.
pub(super) struct Found<'a> {
    pub solid: Entity<'a>,
    pub name: String,
    pub count: u32,
    /// Its units, or why it cannot be read.
    pub units: Result<Units, String>,
}

pub(super) struct Assembly<'a> {
    /// In the order of the file.
    pub found: Vec<Found<'a>>,
    pub warnings: Vec<String>,
}

/// Which entities describe one part: each points at another of its part, one at itself. The one that stands first in the file
/// stands for the part.
struct Parts(Vec<u32>);

impl Parts {
    fn of(&mut self, e: Entity) -> usize {
        let mut i = e.place();
        while self.0[i] as usize != i {
            let up = self.0[i] as usize;
            self.0[i] = self.0[up];
            i = self.0[i] as usize;
        }
        i
    }

    fn join(&mut self, a: Entity, b: Entity) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b)] = a.min(b) as u32;
    }
}

/// A representation: its name, items and context.
fn representation<'a>(e: &Entity<'a>) -> Option<Record<'a>> {
    if !REPRESENTATIONS.iter().any(|n| e.is(n)) {
        return None;
    }
    e.simple().or_else(|| e.record("REPRESENTATION"))
}

/// The attributes `name` has as a simple entity, which a complex one keeps in the record of the general type `general`.
fn attributes<'a>(e: &Entity<'a>, name: &str, general: &str) -> Option<Record<'a>> {
    if !e.is(name) {
        return None;
    }
    e.simple().or_else(|| e.record(general))
}

/// What the file says about its structure.
struct Structure<'a> {
    parts: Parts,
    representations: Vec<(Entity<'a>, Record<'a>)>,
    definitions: Vec<Entity<'a>>,
    /// Assembly and component, by their product definitions.
    used: Vec<(Entity<'a>, Entity<'a>)>,
    warnings: Vec<String>,
}

fn structure<'a>(t: &'a Table<'a>) -> Result<Structure<'a>, String> {
    let mut s = Structure {
        parts: Parts((0..t.len() as u32).collect()),
        representations: vec![],
        definitions: vec![],
        used: vec![],
        warnings: vec![],
    };
    let (mut scaled, mut quantified) = (false, false);
    for e in t.entities() {
        if let Some(r) = representation(&e) {
            s.representations.push((e, r));
        } else if e.is("SHAPE_DEFINITION_REPRESENTATION") {
            // the shape of a product; that of an occurrence or of a detail of a shape names no part
            let r = e.expect("SHAPE_DEFINITION_REPRESENTATION")?;
            if let Some(shape) = r.entity(0)?.record("PRODUCT_DEFINITION_SHAPE") {
                let of = shape.entity(2)?;
                if is_definition(&of) {
                    s.parts.join(of, r.entity(1)?);
                }
            }
        } else if let Some(r) = attributes(
            &e,
            "SHAPE_REPRESENTATION_RELATIONSHIP",
            "REPRESENTATION_RELATIONSHIP",
        ) {
            // with a transformation it places a part in an assembly; without, both are the same shape
            if !e.is("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                s.parts.join(r.entity(2)?, r.entity(3)?);
            }
        } else if let Some(r) = attributes(
            &e,
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE",
            "PRODUCT_DEFINITION_RELATIONSHIP",
        ) {
            s.used.push((r.entity(3)?, r.entity(4)?));
            quantified |= e.is("QUANTIFIED_ASSEMBLY_COMPONENT_USAGE");
        } else if is_definition(&e) {
            s.definitions.push(e);
        } else if e.is("CARTESIAN_TRANSFORMATION_OPERATOR_3D") {
            scaled = true;
        }
    }
    if scaled {
        s.warnings.push("parts are placed in the assembly by a transformation that can scale or mirror them; every part is read as it was drawn".into());
    }
    if quantified {
        s.warnings.push(
            "the assembly gives quantities of a part that are not read; its count may be too low"
                .into(),
        );
    }
    Ok(s)
}

/// The representations a shape is in, each with the context that gives its units, or none for a shape that is not read.
type Holders<'a> = Vec<(Entity<'a>, Option<Entity<'a>>)>;

/// Finds the solids. An error refuses the file: its structure cannot be followed, or a length in it has no unit.
pub(super) fn read<'a>(t: &'a Table<'a>) -> Result<Assembly<'a>, String> {
    let Structure {
        mut parts,
        representations,
        definitions,
        used,
        mut warnings,
    } = structure(t)?;

    // what holds which solid, and which part is placed in which
    let mut held: BTreeMap<usize, Holders> = BTreeMap::new();
    let mut left_out = vec![];
    let mut placed = vec![];
    for (e, r) in &representations {
        for item in r.entities(1)? {
            if SOLIDS.iter().any(|n| item.is(n)) {
                let of = held.entry(item.place()).or_default();
                // a file may name one solid a million times
                if of.last().is_none_or(|(rep, _)| rep.place() != e.place()) {
                    of.push((*e, Some(r.entity(2)?)));
                }
            } else if UNSUPPORTED.iter().any(|n| item.is(n)) {
                left_out.push((item, *e));
            } else if let Some(m) = item.record("MAPPED_ITEM") {
                let map = m.entity(1)?;
                placed.push((*e, map.expect("REPRESENTATION_MAP")?.entity(1)?));
            }
            if left_out.len() > MAX_SOLIDS {
                return Err(too_many_solids());
            }
            if placed.len() as u64 > MAX_COUNT {
                return Err(too_many_times());
            }
        }
    }
    let mut links: Vec<(usize, usize)> = used
        .iter()
        .map(|&(a, b)| (parts.of(a), parts.of(b)))
        .collect();
    let known: BTreeSet<(usize, usize)> = links.iter().copied().collect();
    links.extend(
        placed
            .iter()
            .map(|&(a, b)| (parts.of(a), parts.of(b)))
            // a mapped item beside an occurrence of the same part places that occurrence
            .filter(|l| !known.contains(l)),
    );
    let counts = count(t, &links)?;
    let names = names(&mut parts, &definitions, &representations)?;

    // a part with exact solids needs nothing else; one without is listed with what it has
    let with_solids: BTreeSet<usize> = held
        .values()
        .flatten()
        .map(|&(rep, _)| parts.of(rep))
        .collect();
    let mut told = BTreeSet::new();
    for (item, rep) in left_out {
        let part = parts.of(rep);
        let kind = item.type_name();
        if !with_solids.contains(&part) {
            held.entry(item.place()).or_default().push((rep, None));
        } else if told.insert((part, kind.clone())) {
            warnings.push(format!("{}: {kind} is not read", name_of(&names, part)));
        }
    }

    let mut found = vec![];
    let mut known = HashMap::new();
    for e in t.entities() {
        let holders = held.get(&e.place());
        if holders.is_none() && !SOLIDS.iter().any(|n| e.is(n)) {
            continue;
        }
        if found.len() == MAX_SOLIDS {
            return Err(too_many_solids());
        }
        let holders = holders.map_or(&[][..], |h| h);
        let of: BTreeSet<usize> = holders.iter().map(|&(rep, _)| parts.of(rep)).collect();
        let n: u64 = of.iter().map(|p| counts.get(p).copied().unwrap_or(1)).sum();
        found.push(Found {
            solid: e,
            name: of
                .first()
                .map_or_else(|| UNNAMED.to_string(), |&p| name_of(&names, p)),
            count: n.clamp(1, MAX_COUNT) as u32,
            units: units(&e, holders, &mut known)?,
        });
    }
    tell_apart(&mut found);
    Ok(Assembly { found, warnings })
}

fn too_many_solids() -> String {
    format!("the file has more than {MAX_SOLIDS} solids")
}

fn too_many_times() -> String {
    format!("a part occurs more than {MAX_COUNT} times")
}

/// The units of a solid, or why it cannot be read. A length without a unit refuses the whole file. `known`: the contexts seen
/// before.
fn units(
    e: &Entity,
    holders: &[(Entity, Option<Entity>)],
    known: &mut HashMap<usize, Units>,
) -> Result<Result<Units, String>, String> {
    let mut units = None;
    for (_, context) in holders {
        let Some(context) = context else {
            return Ok(Err(format!(
                "{} is not supported (#{})",
                e.type_name(),
                e.id()
            )));
        };
        let u = match known.get(&context.place()) {
            Some(&u) => u,
            None => {
                let u = Units::of(*context)?;
                known.insert(context.place(), u);
                u
            }
        };
        if units.is_some_and(|w| w != u) {
            return Ok(Err(format!(
                "{}: is given in two different units",
                e.label()
            )));
        }
        units = Some(u);
    }
    Ok(units.ok_or_else(|| format!("{}: belongs to no part of the file", e.label())))
}

const UNNAMED: &str = "unnamed part";

fn is_definition(e: &Entity) -> bool {
    e.simple().is_some_and(|r| {
        matches!(
            r.name(),
            "PRODUCT_DEFINITION" | "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS"
        )
    })
}

/// How often each part occurs: parts that are used nowhere once, every other as often as the parts it is used in, together. A
/// part that is missing here is neither used nor uses any: it occurs once.
fn count(t: &Table, links: &[(usize, usize)]) -> Result<HashMap<usize, u64>, String> {
    let mut of: HashMap<usize, u64> = HashMap::new();
    let mut waiting: HashMap<usize, usize> = HashMap::new();
    let mut uses: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(a, b) in links {
        waiting.entry(a).or_insert(0);
        *waiting.entry(b).or_insert(0) += 1;
        uses.entry(a).or_default().push(b);
    }
    let mut ready: Vec<usize> = waiting
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(p, _)| *p)
        .collect();
    of.extend(ready.iter().map(|p| (*p, 1)));
    while let Some(a) = ready.pop() {
        let n = of.get(&a).copied().unwrap_or(1);
        waiting.remove(&a);
        for b in uses.get(&a).into_iter().flatten() {
            let m = of.entry(*b).or_insert(0);
            *m += n;
            if *m > MAX_COUNT {
                return Err(too_many_times());
            }
            if let Some(w) = waiting.get_mut(b) {
                *w -= 1;
                if *w == 0 {
                    ready.push(*b);
                }
            }
        }
    }
    // what still waits is in a ring, or used by one
    match waiting.keys().min().and_then(|p| t.entities().nth(*p)) {
        Some(e) => Err(format!("{}: an assembly contains itself", e.label())),
        None => Ok(of),
    }
}

/// The name of each part: that of its product, or else of its representation.
fn names(
    parts: &mut Parts,
    definitions: &[Entity],
    representations: &[(Entity, Record)],
) -> Result<HashMap<usize, String>, String> {
    let mut names = HashMap::new();
    for d in definitions {
        let part = parts.of(*d);
        if names.contains_key(&part) {
            continue;
        }
        let Some(r) = d.simple() else {
            continue;
        };
        // definition → version → product
        let version = r.entity(2)?;
        let Some(v) = version.simple() else {
            continue;
        };
        let product = v.entity(2)?.expect("PRODUCT")?;
        let name = [product.text(1)?, product.text(0)?]
            .into_iter()
            .find(|n| !n.trim().is_empty());
        if let Some(n) = name {
            names.insert(part, n.trim().to_string());
        }
    }
    for (e, r) in representations {
        // a name is a help here, not a need: a program may leave it out
        let name = r.text(0).unwrap_or_default();
        if !name.trim().is_empty() {
            names
                .entry(parts.of(*e))
                .or_insert_with(|| name.trim().to_string());
        }
    }
    Ok(names)
}

fn name_of(names: &HashMap<usize, String>, part: usize) -> String {
    names.get(&part).map_or(UNNAMED, |n| n).to_string()
}

/// Solids of one name (the bodies of one part) also get the name of their body, or their number.
fn tell_apart(found: &mut [Found]) {
    let mut total: HashMap<String, usize> = HashMap::new();
    for f in found.iter() {
        *total.entry(f.name.clone()).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for f in found {
        if total.get(&f.name).is_some_and(|n| *n > 1) {
            let n = seen.entry(f.name.clone()).or_default();
            *n += 1;
            let body = f
                .solid
                .simple()
                .and_then(|r| r.text(0).ok())
                .filter(|b| !b.trim().is_empty());
            f.name = match body {
                Some(b) => format!("{} – {}", f.name, b.trim()),
                None => format!("{} – {n}", f.name),
            };
        }
    }
}

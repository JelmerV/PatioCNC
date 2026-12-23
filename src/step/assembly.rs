//! What the solids of a file are called, how often each occurs and in which units it is written: products, their shape
//! representations and the assembly structure.
//!
//! A program may say the same thing in several ways, so everything that describes one part is first put together: a product, its
//! representation, and the representations declared to be the same shape. Occurrences then lead from part to part
//! (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`, or a `MAPPED_ITEM` where there is none), and a part occurs as often as there are ways to
//! it from the top. Where a part stands in the assembly is not read: each solid is analysed in its own coordinates.
use super::part21::{Entity, Record, Table};
use super::units::{Known, Units};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most solids a file may hold.
const MAX_SOLIDS: usize = 100_000;
/// The most a part may occur. More is a damaged file, or one made to overflow the count.
const MAX_COUNT: u64 = 1_000_000;

/// The most warnings about shapes that are left out.
const MAX_WARNINGS: usize = 100;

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

/// What an entity is as an item of a representation.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Solid,
    Unsupported,
    Mapped,
    Other,
}

fn kind(e: &Entity) -> Kind {
    if SOLIDS.iter().any(|n| e.is(n)) {
        Kind::Solid
    } else if UNSUPPORTED.iter().any(|n| e.is(n)) {
        Kind::Unsupported
    } else if e.is("MAPPED_ITEM") {
        Kind::Mapped
    } else {
        Kind::Other
    }
}

/// What the file says about its structure.
struct Structure<'a> {
    /// Of each entity, by its place: asked once, because a file may name one entity a million times.
    kinds: Vec<Kind>,
    parts: Parts,
    representations: Vec<(Entity<'a>, Record<'a>)>,
    definitions: Vec<Entity<'a>>,
    /// Representations, each with what else than a product it shows, says or checks.
    details: Vec<(Entity<'a>, Entity<'a>)>,
    /// Assembly and component, by their product definitions.
    used: Vec<(Entity<'a>, Entity<'a>)>,
    /// Two representations of which one is placed in the other by a transformation.
    moved: Vec<(Entity<'a>, Entity<'a>)>,
    warnings: Vec<String>,
}

fn structure<'a>(t: &'a Table<'a>) -> Result<Structure<'a>, String> {
    let mut s = Structure {
        kinds: t.entities().map(|e| kind(&e)).collect(),
        parts: Parts((0..t.len() as u32).collect()),
        representations: vec![],
        definitions: vec![],
        details: vec![],
        used: vec![],
        moved: vec![],
        warnings: vec![],
    };
    let (mut scaled, mut quantified) = (false, false);
    for e in t.entities() {
        if let Some(r) = representation(&e) {
            s.representations.push((e, r));
        } else if let Some(r) = attributes(
            &e,
            "SHAPE_DEFINITION_REPRESENTATION",
            "PROPERTY_DEFINITION_REPRESENTATION",
        ) {
            // the shape of a product; that of an occurrence or of a detail of a shape names no part
            let shape = r.entity(0)?;
            if let Some(shape) =
                attributes(&shape, "PRODUCT_DEFINITION_SHAPE", "PROPERTY_DEFINITION")
            {
                let (of, by) = (shape.entity(2)?, r.entity(1)?);
                if definition(&of).is_some() {
                    s.parts.join(of, by);
                } else {
                    s.details.push((by, of));
                }
            }
        } else if let Some(r) = e.record("PROPERTY_DEFINITION_REPRESENTATION") {
            // what a check value or a remark is about; it has no say in what a part is
            let about = |r: &Record<'a>| {
                let d = r.entity(0).ok()?;
                let d = d.simple().or_else(|| d.record("PROPERTY_DEFINITION"))?;
                Some((r.entity(1).ok()?, d.entity(2).ok()?))
            };
            s.details.extend(about(&r));
        } else if let Some(r) = attributes(
            &e,
            "SHAPE_REPRESENTATION_RELATIONSHIP",
            "REPRESENTATION_RELATIONSHIP",
        ) {
            // with a transformation it places a part in an assembly; without, both are the same shape
            if e.is("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                s.moved.push((r.entity(2)?, r.entity(3)?));
            } else {
                s.parts.join(r.entity(2)?, r.entity(3)?);
            }
        } else if let Some(r) = attributes(
            &e,
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE",
            "PRODUCT_DEFINITION_RELATIONSHIP",
        ) {
            s.used.push((r.entity(3)?, r.entity(4)?));
            quantified |= e.is("QUANTIFIED_ASSEMBLY_COMPONENT_USAGE");
        } else if definition(&e).is_some() {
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
        kinds,
        mut parts,
        representations,
        definitions,
        details,
        used,
        moved,
        mut warnings,
    } = structure(t)?;

    // what holds which solid, and which part is placed in which
    let mut held: BTreeMap<usize, Holders> = BTreeMap::new();
    let mut left_out = vec![];
    let mut placed = vec![];
    for (e, r) in &representations {
        for item in r.entities(1)? {
            let kind = kinds[item.place()];
            if kind == Kind::Solid {
                let of = held.entry(item.place()).or_default();
                // a file may name one solid a million times
                if of.last().is_none_or(|(rep, _)| rep.place() != e.place()) {
                    of.push((*e, Some(r.entity(2)?)));
                }
            } else if kind == Kind::Unsupported {
                left_out.push((item, *e));
            } else if let (Kind::Mapped, Some(m)) = (kind, item.record("MAPPED_ITEM")) {
                // the name stands before it, which a complex entity keeps in another record
                let map = m.entity(usize::from(item.simple().is_some()))?;
                placed.push((*e, map.must_be("REPRESENTATION_MAP")?.entity(1)?));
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
    let mut placed: Vec<(usize, usize)> = placed
        .iter()
        .map(|&(a, b)| (parts.of(a), parts.of(b)))
        .collect();
    let products: BTreeSet<usize> = definitions.iter().map(|d| parts.of(*d)).collect();
    // What places parts, and is no product and part of none, may be an assembly without a name, or show again what is there.
    // The file has to say so for the second.
    let within: BTreeSet<usize> = placed.iter().map(|l| l.1).collect();
    let loose: BTreeSet<usize> = placed
        .iter()
        .map(|l| l.0)
        .filter(|p| !products.contains(p) && !within.contains(p))
        .collect();
    let mut shown = BTreeSet::new();
    let mut seen: HashMap<usize, bool> = HashMap::new();
    for (by, of) in details {
        let by = parts.of(by);
        if loose.contains(&by) && *seen.entry(of.place()).or_insert_with(|| is_detail(&of)) {
            shown.insert(by);
        }
    }
    // (a mapped item without any occurrence of its part is counted itself)
    let beside: Vec<(usize, usize)> = placed
        .iter()
        .copied()
        .filter(|l| known.contains(l))
        .collect();
    let moved: Vec<(usize, usize)> = moved
        .iter()
        .map(|&(a, b)| (parts.of(a), parts.of(b)))
        .collect();
    if used.is_empty() && !moved.is_empty()
        || places_more(&links, &moved, &products)
        || places_more(&links, &beside, &products)
    {
        warnings.push(
            "the file places parts without naming their occurrences; the counts may be too low"
                .into(),
        );
    }
    // a mapped item beside an occurrence of the same part places that occurrence
    placed.retain(|l| !known.contains(l));
    if !products.is_empty()
        && placed
            .iter()
            .any(|(a, b)| loose.contains(a) && !(shown.contains(a) && products.contains(b)))
    {
        warnings.push(
            "the file places parts outside its named assemblies; the counts may be wrong".into(),
        );
    }
    links.extend(placed.iter().filter(|l| !shown.contains(&l.0)));
    let counts = count(t, &links)?;
    let (names, doubled) = names(&mut parts, &definitions, &representations);
    if let Some((n, first)) = doubled {
        warnings.push(format!(
            "products that have the shape of another one and are not listed: {n}, the first is {first}"
        ));
    }
    let shaped: BTreeSet<usize> = representations
        .iter()
        .map(|(e, _)| parts.of(*e))
        .chain(links.iter().map(|l| l.0))
        .collect();
    let bare: BTreeSet<usize> = used
        .iter()
        .map(|(_, b)| parts.of(*b))
        .filter(|p| !shaped.contains(p))
        .collect();
    if let Some(&p) = bare.first() {
        warnings.push(format!(
            "{} of the assembly's parts have no shape in this file, the first is {}",
            bare.len(),
            name_of(&names, p)
        ));
    }

    // a part with exact solids needs nothing else; one without is listed with what it has
    let with_solids: BTreeSet<usize> = held
        .values()
        .flatten()
        .map(|&(rep, _)| parts.of(rep))
        .collect();
    let mut told = BTreeSet::new();
    let mut untold = 0;
    for (item, rep) in left_out {
        let part = parts.of(rep);
        let kind = item.type_name();
        if !with_solids.contains(&part) {
            held.entry(item.place()).or_default().push((rep, None));
        } else if told.insert((part, kind.clone())) {
            if told.len() <= MAX_WARNINGS {
                warnings.push(format!("{}: {kind} is not read", name_of(&names, part)));
            } else {
                untold += 1;
            }
        }
    }
    if untold > 0 {
        warnings.push(format!("{untold} more shapes are not read"));
    }

    // a part that is there but of which nothing can be listed
    let listed: BTreeSet<usize> = held
        .values()
        .flatten()
        .map(|&(rep, _)| parts.of(rep))
        .collect();
    let whole: BTreeSet<usize> = links.iter().map(|l| l.0).collect();
    let empty: BTreeSet<usize> = products
        .iter()
        .copied()
        .filter(|p| shaped.contains(p) && !listed.contains(p) && !whole.contains(p))
        .collect();
    if let Some(&p) = empty.first() {
        warnings.push(format!(
            "parts without a solid that is read: {}, the first is {}",
            empty.len(),
            name_of(&names, p)
        ));
    }

    let mut found = vec![];
    // solids of no part that the file names or places
    let mut unclaimed = vec![];
    let mut known = Known::default();
    for e in t.entities() {
        let holders = held.get(&e.place());
        if holders.is_none() && kinds[e.place()] != Kind::Solid {
            continue;
        }
        if found.len() == MAX_SOLIDS {
            return Err(too_many_solids());
        }
        let holders = holders.map_or(&[][..], |h| h);
        let mut of: BTreeSet<usize> = holders.iter().map(|&(rep, _)| parts.of(rep)).collect();
        // A representation that is no product's and is used nowhere shows a detail of a part (a face with a tolerance, a check
        // value of one body). It may hold the solid again, and is not one more of it.
        let is_part = |p: &usize| products.contains(p) || counts.contains_key(p);
        if of.iter().any(is_part) {
            of.retain(is_part);
        } else if !of.is_empty() && !products.is_empty() {
            unclaimed.push(e.id());
        }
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
    if let Some(first) = unclaimed.first() {
        warnings.push(format!(
            "solids that belong to no part the file names: {}, the first is #{first}; their counts may be too low",
            unclaimed.len()
        ));
    }
    tell_apart(&mut found);
    Ok(Assembly { found, warnings })
}

/// Whether `placed` puts one of the parts `of` into another more often than the occurrences `named` say. Which of the two is the
/// assembly is not looked at: programs write a placement either way round.
fn places_more(named: &[(usize, usize)], placed: &[(usize, usize)], of: &BTreeSet<usize>) -> bool {
    let pair = |&(a, b): &(usize, usize)| (a.min(b), a.max(b));
    let mut left: HashMap<(usize, usize), usize> = HashMap::new();
    for l in named {
        *left.entry(pair(l)).or_default() += 1;
    }
    placed
        .iter()
        .filter(|(a, b)| a != b && of.contains(a) && of.contains(b))
        .any(|l| match left.get_mut(&pair(l)) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
}

fn too_many_solids() -> String {
    format!("the file has more than {MAX_SOLIDS} solids")
}

fn too_many_times() -> String {
    format!("a part occurs more than {MAX_COUNT} times")
}

/// The units of a solid, or why it cannot be read. A length without a unit refuses the whole file, unless the solid is shown
/// elsewhere with one. `known`: the contexts seen before.
fn units(
    e: &Entity,
    holders: &[(Entity, Option<Entity>)],
    known: &mut Known,
) -> Result<Result<Units, String>, String> {
    let mut units = None;
    let mut missing = None;
    for (_, context) in holders {
        let Some(context) = context else {
            return Ok(Err(format!(
                "{} is not supported (#{})",
                e.type_name(),
                e.id()
            )));
        };
        let u = match known.of(*context) {
            Err(e) if !context.is("GLOBAL_UNIT_ASSIGNED_CONTEXT") => {
                missing.get_or_insert(e);
                continue;
            }
            u => u?,
        };
        // one of them may leave out the unit of angle
        let w: Units = units.unwrap_or(u);
        let rad = w.rad.or(u.rad);
        if w.mm != u.mm || rad != u.rad.or(w.rad) {
            return Ok(Err(format!(
                "{}: is given in two different units",
                e.label()
            )));
        }
        units = Some(Units { mm: u.mm, rad });
    }
    match (units, missing) {
        (None, Some(e)) => Err(e),
        (u, _) => Ok(u.ok_or_else(|| format!("{}: belongs to no part of the file", e.label()))),
    }
}

const UNNAMED: &str = "unnamed part";

/// The attributes of the definition of a product.
fn definition<'a>(e: &Entity<'a>) -> Option<Record<'a>> {
    e.record("PRODUCT_DEFINITION").or_else(|| {
        e.simple()
            .filter(|r| r.name() == "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS")
    })
}

/// An occurrence of a part or a detail of its shape: what is shown of it is there already.
fn is_detail(e: &Entity) -> bool {
    e.records().any(|r| {
        let n = r.name();
        n.contains("SHAPE_ASPECT")
            || n.starts_with("DATUM")
            || n.ends_with("USAGE_OCCURRENCE")
            || n == "PRODUCT_DEFINITION_RELATIONSHIP"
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
        Some(e) => Err(format!(
            "{}: an assembly contains itself, or has the shape of a part in it",
            e.label()
        )),
        None => Ok(of),
    }
}

/// Where the name of each part stands: a record and the place of the text in it. It is copied only for the solids, because a
/// file may give a million parts one long name.
type Names<'a> = HashMap<usize, (Record<'a>, usize)>;

/// The text at `i`, when there is something in it. A name is a help here, not a need: a program may leave it out.
fn text(r: &Record, i: usize) -> Option<String> {
    let t = r.text(i).ok()?;
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The name of each part: that of its product, or else of its representation. And how many products have the
/// shape of another product, with the name of one: they are one part here, which has the name of the first.
fn names<'a>(
    parts: &mut Parts,
    definitions: &[Entity<'a>],
    representations: &[(Entity<'a>, Record<'a>)],
) -> (Names<'a>, Option<(usize, String)>) {
    let mut names = Names::new();
    let mut products: HashMap<usize, usize> = HashMap::new();
    // a million definitions may be of one product with a long name
    let mut texts: HashMap<usize, Option<usize>> = HashMap::new();
    let mut doubled: Option<(usize, String)> = None;
    for d in definitions {
        let part = parts.of(*d);
        // definition → version → product, which has a number and a name
        let Some(entity) = definition(d)
            .and_then(|d| d.entity(2).ok()?.simple())
            .and_then(|version| version.entity(2).ok())
        else {
            continue;
        };
        let Some(product) = entity.simple().filter(|r| r.name() == "PRODUCT") else {
            continue;
        };
        let i = *texts
            .entry(entity.place())
            .or_insert_with(|| [1, 0].into_iter().find(|&i| text(&product, i).is_some()));
        // (one product may have several definitions)
        if *products.entry(part).or_insert(entity.place()) != entity.place() {
            let name = || i.and_then(|i| text(&product, i));
            let name = || name().unwrap_or_else(|| UNNAMED.to_string());
            doubled.get_or_insert_with(|| (0, name())).0 += 1;
        } else if let Some(i) = i {
            names.entry(part).or_insert((product, i));
        }
    }
    for (e, r) in representations {
        if text(r, 0).is_some() {
            names.entry(parts.of(*e)).or_insert((*r, 0));
        }
    }
    (names, doubled)
}

fn name_of(names: &Names, part: usize) -> String {
    names
        .get(&part)
        .and_then(|(r, i)| text(r, *i))
        .unwrap_or_else(|| UNNAMED.to_string())
}

/// Solids of one name (the bodies of one part) also get the name of their body, and a number where that is not enough.
fn tell_apart(found: &mut [Found]) {
    number(found, |f| f.solid.simple().and_then(|r| text(&r, 0)));
    number(found, |_| None);
}

/// Adds to each name that occurs more than once what `more` gives, or else its number.
fn number(found: &mut [Found], more: impl Fn(&Found) -> Option<String>) {
    let mut total: HashMap<String, usize> = HashMap::new();
    for f in found.iter() {
        *total.entry(f.name.clone()).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for f in found {
        if total.get(&f.name).is_some_and(|n| *n > 1) {
            let n = seen.entry(f.name.clone()).or_default();
            *n += 1;
            f.name = match more(f) {
                Some(b) => format!("{} – {b}", f.name),
                None => format!("{} – {n}", f.name),
            };
        }
    }
}

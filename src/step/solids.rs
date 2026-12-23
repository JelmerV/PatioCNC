//! The solids of a STEP file, typed: names, counts, faces with what they lie on, and their edges flattened, all in millimetres
//! and with every direction flag of the file applied. A solid that cannot be read keeps its name and count and says why.
use super::curves::{flatten, Edge, Ends};
use super::geometry::{add, cross, distance, dot, point, sub, times, Surface, P3};
use super::part21::{Depths, Entity, Table};
use super::units::Units;
use super::{assembly, Budget, Fault, TOL_MM};
use std::collections::HashMap;

/// What a file holds.
#[derive(Debug)]
pub struct Solids {
    /// In the order of the file.
    pub solids: Vec<Solid>,
    pub warnings: Vec<String>,
}

/// One solid, in its own coordinates: where it stands in an assembly is not read.
#[derive(Debug)]
pub struct Solid {
    /// The name of its product, with that of the body when the product has several.
    pub name: String,
    /// How often it occurs in the whole assembly.
    pub count: u32,
    /// Its boundary, or why it was not read.
    pub body: Result<Body, String>,
}

/// The boundary of a solid: closed, each edge between two faces (or twice in one, where a face meets itself).
#[derive(Debug, Default)]
pub struct Body {
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
}

#[derive(Debug)]
pub struct Face {
    pub surface: Surface,
    /// Its closed boundaries, outer and inner in the order of the file: which is the outer one is not told. Seen from outside
    /// the material the face lies to the left of them. A boundary that is one point (the tip of a cone) is left out.
    pub bounds: Vec<Bound>,
}

/// A closed row of edges: each its place in [`Body::edges`] and whether it runs forwards.
#[derive(Debug)]
pub struct Bound(pub Vec<(usize, bool)>);

impl Body {
    /// The points along a boundary. The last is joined to the first again, which is not repeated.
    pub fn points(&self, b: &Bound) -> Vec<P3> {
        let mut out = vec![];
        for &(e, forwards) in &b.0 {
            let p = &self.edges[e].points;
            // each edge without its last point, which is the first of the next
            let n = p.len() - 1;
            if forwards {
                out.extend_from_slice(&p[..n]);
            } else {
                out.extend(p[1..].iter().rev());
            }
        }
        out
    }
}

/// Reads every solid of a file. An error refuses the whole file: a limit, a structure that cannot be followed, or lengths without
/// a unit.
pub fn read(t: &Table) -> Result<Solids, String> {
    let found = assembly::read(t)?;
    let mut depths = Depths::new(t);
    let mut budget = Budget::new();
    let mut solids = Vec::with_capacity(found.found.len());
    for f in found.found {
        let body = f
            .units
            .and_then(|u| depths.check(f.solid).map(|()| u))
            .map_err(Fault::Solid)
            .and_then(|u| body(f.solid, u, &mut budget));
        let body = match body {
            Ok(b) => Ok(b),
            Err(Fault::Solid(why)) => Err(why),
            Err(Fault::File(why)) => return Err(why),
        };
        solids.push(Solid {
            name: f.name,
            count: f.count,
            body,
        });
    }
    Ok(Solids {
        solids,
        warnings: found.warnings,
    })
}

struct Reader<'b> {
    units: Units,
    budget: &'b mut Budget,
    body: Body,
    /// The number of each edge of the body in the file, for messages.
    ids: Vec<u64>,
    /// The edges read so far, by their place in the file.
    known: HashMap<usize, usize>,
}

fn body(solid: Entity, units: Units, budget: &mut Budget) -> Result<Body, Fault> {
    let mut r = Reader {
        units,
        budget,
        body: Body::default(),
        ids: vec![],
        known: HashMap::new(),
    };
    let s = solid
        .simple()
        .ok_or_else(|| format!("{} is not supported", solid.label()))?;
    r.shell(s.entity(1)?)?;
    if s.name() == "BREP_WITH_VOIDS" {
        r.budget.work(s.list(2)?.len())?;
        for hollow in s.entities(2)? {
            r.shell(hollow)?;
        }
    }
    Ok(r.body)
}

/// How often a shell passes each of its edges, forwards and backwards.
#[derive(Default)]
struct Uses {
    of: Vec<(usize, [u32; 2])>,
    /// Places in `of`, by edge.
    place: HashMap<usize, usize>,
}

impl Uses {
    fn count(&mut self, edge: usize, forwards: bool) {
        let of = &mut self.of;
        let at = *self.place.entry(edge).or_insert_with(|| {
            of.push((edge, [0; 2]));
            of.len() - 1
        });
        of[at].1[usize::from(!forwards)] += 1;
    }
}

impl Reader<'_> {
    fn shell(&mut self, e: Entity) -> Result<(), Fault> {
        let mut shell = e;
        // turned inside out: the inside of a hollow
        let mut outward = true;
        if let Some(r) = e.record("ORIENTED_CLOSED_SHELL") {
            outward = r.flag(3)?;
            shell = r.entity(2)?;
        }
        let r = shell.must_be("CLOSED_SHELL").map_err(|_| {
            format!(
                "shell {} is not supported (#{})",
                shell.type_name(),
                shell.id()
            )
        })?;
        // each list is paid for before it is read: many solids may share one
        self.budget.work(r.list(1)?.len())?;
        let faces = r.entities(1)?;
        if faces.is_empty() {
            return Err(r.error("has no faces").into());
        }
        let mut uses = Uses::default();
        for f in faces {
            self.face(f, outward, &mut uses)?;
        }
        // a closed boundary passes each edge once each way
        for &(edge, ways) in &uses.of {
            let id = self.ids[edge];
            if ways[0] + ways[1] != 2 {
                return Err(r
                    .error(format!(
                        "not a closed solid: edge #{id} belongs to {} faces instead of 2",
                        ways[0] + ways[1]
                    ))
                    .into());
            }
            if ways[0] != 1 {
                return Err(r
                    .error(format!("the faces on edge #{id} do not face the same way"))
                    .into());
            }
        }
        Ok(())
    }

    fn face(&mut self, e: Entity, outward: bool, uses: &mut Uses) -> Result<(), Fault> {
        self.budget.store(8)?;
        let r = e
            .simple()
            .filter(|r| matches!(r.name(), "ADVANCED_FACE" | "FACE_SURFACE"))
            .ok_or_else(|| format!("face {} is not supported (#{})", e.type_name(), e.id()))?;
        // the surface's normal points out of the face or into it, and the face's out of the shell or into it
        let surface = Surface::read(r.entity(2)?, r.flag(3)? == outward, &self.units)?;
        self.budget.work(r.list(1)?.len())?;
        let list = r.entities(1)?;
        if list.is_empty() {
            return Err(r.error("has no bounds").into());
        }
        let mut bounds = vec![];
        // of a flat face: twice its area as its bounds go round it, and their length
        let (mut area, mut length) = ([0.0; 3], 0.0);
        for b in list {
            let Some(bound) = self.bound(b, outward)? else {
                continue;
            };
            for &(edge, forwards) in &bound.0 {
                let points = &self.body.edges[edge].points;
                self.budget.work(points.len())?;
                if let Some(by) = points.iter().find_map(|p| surface.off(*p)) {
                    return Err(r
                        .error(format!("an edge lies {by:.3} mm off its surface"))
                        .into());
                }
                uses.count(edge, forwards);
                if let Surface::Plane { origin, .. } = surface {
                    for w in points.windows(2) {
                        let c = cross(sub(w[0], origin), sub(w[1], origin));
                        area = add(area, times(c, if forwards { 1.0 } else { -1.0 }));
                        length += distance(w[0], w[1]);
                    }
                }
            }
            bounds.push(bound);
        }
        // A face lies to the left of its bounds. One flag wrong in the file would turn a floor upside down. (A sliver may come
        // out on either side of nothing.)
        if let Surface::Plane { normal, .. } = surface {
            if dot(area, normal) / 2.0 < -TOL_MM * length {
                return Err(r.error("its bounds go round it the wrong way").into());
            }
        }
        self.body.faces.push(Face { surface, bounds });
        Ok(())
    }

    /// `None` for a bound that is one point.
    fn bound(&mut self, e: Entity, outward: bool) -> Result<Option<Bound>, Fault> {
        let r = e
            .simple()
            .filter(|r| matches!(r.name(), "FACE_BOUND" | "FACE_OUTER_BOUND"))
            .ok_or_else(|| format!("bound {} is not supported (#{})", e.type_name(), e.id()))?;
        let along = r.flag(2)? == outward;
        let l = r.entity(1)?;
        if l.is("VERTEX_LOOP") {
            return Ok(None);
        }
        let l = l
            .simple()
            .filter(|r| r.name() == "EDGE_LOOP")
            .ok_or_else(|| format!("loop {} is not supported (#{})", l.type_name(), l.id()))?;
        self.budget.store(2)?;
        self.budget.work(l.list(1)?.len())?;
        let mut edges = vec![];
        for o in l.entities(1)? {
            let o = o.must_be("ORIENTED_EDGE")?;
            edges.push((self.edge(o.entity(3)?)?, o.flag(4)? == along));
        }
        if edges.is_empty() {
            return Err(l.error("has no edges").into());
        }
        if !along {
            edges.reverse();
        }
        let ends = |&(e, forwards): &(usize, bool)| {
            let p = &self.body.edges[e].points;
            let (a, b) = (p[0], p[p.len() - 1]);
            if forwards {
                (a, b)
            } else {
                (b, a)
            }
        };
        for (i, e) in edges.iter().enumerate() {
            let next = &edges[(i + 1) % edges.len()];
            let gap = distance(ends(e).1, ends(next).0);
            if gap > TOL_MM / 2.0 {
                return Err(l
                    .error(format!("its edges do not join: a gap of {gap:.3} mm"))
                    .into());
            }
        }
        Ok(Some(Bound(edges)))
    }

    /// The place in the body of an `EDGE_CURVE`, read at its first use.
    fn edge(&mut self, e: Entity) -> Result<usize, Fault> {
        self.budget.store(1)?;
        if let Some(&k) = self.known.get(&e.place()) {
            return Ok(k);
        }
        let r = e.must_be("EDGE_CURVE")?;
        let (a, b) = (r.entity(1)?, r.entity(2)?);
        let at = |v: Entity| point(v.must_be("VERTEX_POINT")?.entity(1)?, &self.units);
        let ends = Ends {
            from: at(a)?,
            to: at(b)?,
            closed: a.id() == b.id(),
            same_sense: r.flag(4)?,
        };
        let edge = flatten(r.entity(3)?, ends, &self.units, self.budget)?;
        let k = self.body.edges.len();
        self.body.edges.push(edge);
        self.ids.push(e.id());
        self.known.insert(e.place(), k);
        Ok(k)
    }
}

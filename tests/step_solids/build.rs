//! Writes STEP files with solids of 5 mm thick on a profile, for `by_hand.rs` and `structure.rs`: every entity is written here and
//! nothing comes from another program.
use std::fmt::Write;

pub(super) type P2 = [f64; 2];

/// One edge of a profile, from its point to the next: its curve at a height, as entities of which the first is numbered `$0`, the
/// next `$1` and so on, with `$z` for the height.
pub(super) struct Side {
    pub from: P2,
    pub curve: String,
    /// The curve runs from the point to the next.
    pub along: bool,
    /// The `EDGE_CURVE` runs from the point to the next.
    pub forwards: bool,
}

pub(super) fn side(from: P2, curve: &str, along: bool, forwards: bool) -> Side {
    Side {
        from,
        curve: curve.into(),
        along,
        forwards,
    }
}

pub(super) fn straight(from: P2, to: P2) -> Side {
    let line = format!(
        "$0=LINE('',$1,$2);$1=CARTESIAN_POINT('',({:?},{:?},$z));$2=VECTOR('',$3,1.);$3=DIRECTION('',({:?},{:?},0.));",
        from[0],
        from[1],
        to[0] - from[0],
        to[1] - from[1]
    );
    side(from, &line, true, true)
}

/// `$1` and on: a placement at `c` with x along `x` and z up or down.
pub(super) fn placement(c: P2, x: P2, up: bool) -> String {
    format!(
        "$1=AXIS2_PLACEMENT_3D('',$2,$3,$4);$2=CARTESIAN_POINT('',({:?},{:?},$z));$3=DIRECTION('',(0.,0.,{}));$4=DIRECTION('',({:?},{:?},0.));",
        c[0],
        c[1],
        if up { "1." } else { "-1." },
        x[0],
        x[1]
    )
}

pub(super) fn circle(c: P2, r: f64, up: bool) -> String {
    format!("$0=CIRCLE('',$1,{r:?});{}", placement(c, [1.0, 0.0], up))
}

/// A solid of 5 mm on a closed profile, counter-clockwise from above.
pub(super) struct Prism(pub Vec<Side>);

pub(super) const T: f64 = 5.0;

impl Prism {
    /// Its entities from `#{base}` on, the solid itself first.
    pub(super) fn write(&self, base: usize) -> String {
        let n = self.0.len();
        let b = base;
        // solid, shell, the two flat faces with their planes, then 100 numbers for each side
        let mut s = format!(
            "#{b}=MANIFOLD_SOLID_BREP('',#{});\n#{}=CLOSED_SHELL('',(#{},#{}",
            b + 1,
            b + 1,
            b + 2,
            b + 3
        );
        let at = |i: usize, k: usize| b + 100 * (i % n + 1) + k;
        for i in 0..n {
            write!(s, ",#{}", at(i, 90)).unwrap();
        }
        s += "));\n";
        for (k, z, up) in [(0, 0.0, false), (1, T, true)] {
            let flag = if up { ".T." } else { ".F." };
            // counter-clockwise seen from outside: the bottom runs the other way
            let mut order: Vec<usize> = (0..n).collect();
            if !up {
                order.reverse();
            }
            let edges: Vec<String> = order
                .iter()
                .map(|i| format!("#{}", at(*i, 80 + k)))
                .collect();
            let q = b + 10 * (k + 1);
            writeln!(
                s,
                "#{f}=ADVANCED_FACE('',(#{q}),#{p},{flag});#{q}=FACE_OUTER_BOUND('',#{l},.T.);#{l}=EDGE_LOOP('',({e}));\
                 #{p}=PLANE('',#{a});#{a}=AXIS2_PLACEMENT_3D('',#{o},$,$);#{o}=CARTESIAN_POINT('',(0.,0.,{z:?}));",
                f = b + 2 + k,
                l = q + 1,
                p = q + 2,
                a = q + 3,
                o = q + 4,
                e = edges.join(",")
            )
            .unwrap();
        }
        for (i, e) in self.0.iter().enumerate() {
            let flag = |b: bool| if b { ".T." } else { ".F." };
            for (k, z) in [(0, 0.0), (1, T)] {
                let (v, w) = (at(i, k), at(i + 1, k));
                let (v, w) = if e.forwards { (v, w) } else { (w, v) };
                let curve = at(i, 10 + 20 * k);
                let mut text = e.curve.replace("$z", &format!("{z:?}"));
                for d in (0..20).rev() {
                    text = text.replace(&format!("${d}"), &format!("#{}", curve + d));
                }
                write!(
                    s,
                    "#{p}=VERTEX_POINT('',#{c});#{c}=CARTESIAN_POINT('',({x:?},{y:?},{z:?}));{text}\
                     #{ec}=EDGE_CURVE('',#{v},#{w},#{curve},{same});#{o}=ORIENTED_EDGE('',*,*,#{ec},{way});",
                    p = at(i, k),
                    c = at(i, 2 + k),
                    x = e.from[0],
                    y = e.from[1],
                    ec = at(i, 60 + k),
                    same = flag(e.along == e.forwards),
                    o = at(i, 80 + k),
                    way = flag((k == 1) == e.forwards),
                )
                .unwrap();
            }
            // the upright edge at its point, and the face: bottom, up, back along the top, down
            writeln!(
                s,
                "#{u}=EDGE_CURVE('',#{v},#{w},#{l},.T.);#{l}=LINE('',#{c},#{ve});#{ve}=VECTOR('',#{d},1.);#{d}=DIRECTION('',(0.,0.,1.));\
                 #{f}=ADVANCED_FACE('',(#{q}),#{x},.T.);#{q}=FACE_BOUND('',#{r},.T.);#{r}=EDGE_LOOP('',(#{o0},#{o1},#{o2},#{o3}));\
                 #{o0}=ORIENTED_EDGE('',*,*,#{e0},{bottom});#{o1}=ORIENTED_EDGE('',*,*,#{next},.T.);\
                 #{o2}=ORIENTED_EDGE('',*,*,#{e1},{top});#{o3}=ORIENTED_EDGE('',*,*,#{u},.F.);\
                 #{x}=SURFACE_OF_LINEAR_EXTRUSION('',#{curve},#{ve});",
                u = at(i, 62),
                v = at(i, 0),
                w = at(i, 1),
                l = at(i, 63),
                c = at(i, 2),
                ve = at(i, 64),
                d = at(i, 65),
                f = at(i, 90),
                q = at(i, 91),
                r = at(i, 92),
                o0 = at(i, 93),
                o1 = at(i, 94),
                o2 = at(i, 95),
                o3 = at(i, 96),
                e0 = at(i, 60),
                bottom = flag(e.forwards),
                next = at(i + 1, 62),
                e1 = at(i, 61),
                top = flag(!e.forwards),
                x = at(i, 97),
                curve = at(i, 10),
            )
            .unwrap();
        }
        s
    }
}

pub(super) const MM: &str = "#1=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#2,#3))REPRESENTATION_CONTEXT('',''));\
                  #2=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#3=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));";

pub(super) fn file(data: &str) -> String {
    format!("ISO-10303-21;HEADER;ENDSEC;DATA;\n{data}\nENDSEC;END-ISO-10303-21;")
}

/// A product with number `id` whose shape is the representation `#{shape}`: its definition is `#{id}`.
pub(super) fn product(id: usize, name: &str, shape: usize) -> String {
    format!(
        "#{id}=PRODUCT_DEFINITION('design','',#{},$);#{}=PRODUCT_DEFINITION_FORMATION('','',#{});#{}=PRODUCT('id {name}','{name}','',());\
         #{}=PRODUCT_DEFINITION_SHAPE('','',#{id});#{}=SHAPE_DEFINITION_REPRESENTATION(#{},#{shape});\n",
        id + 1, id + 1, id + 2, id + 2, id + 3, id + 4, id + 3
    )
}

pub(super) fn shape(id: usize, items: &str) -> String {
    format!("#{id}=ADVANCED_BREP_SHAPE_REPRESENTATION('',({items}),#1);\n")
}

/// A file with each prism as a part of its own, called A, B and so on. Part i has numbers from 10000·(i + 1).
pub(super) fn parts(prisms: &[Prism]) -> String {
    let mut s = MM.to_string();
    for (i, p) in prisms.iter().enumerate() {
        let base = 10_000 * (i + 1);
        let name = char::from(b'A' + i as u8).to_string();
        s += &(p.write(base + 100) + shape(base, &format!("#{}", base + 100)).as_str());
        s += &product(base + 1, &name, base);
    }
    file(&s)
}

pub(super) fn square() -> Prism {
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    Prism((0..4).map(|i| straight(c[i], c[(i + 1) % 4])).collect())
}

/// Every way to write one and the same half disc of radius 20 above the X axis.
pub(super) fn half_disc(curve: &dyn Fn(bool) -> String) -> Vec<Prism> {
    let mut out = vec![];
    for along in [true, false] {
        for forwards in [true, false] {
            out.push(Prism(vec![
                side([20.0, 0.0], &curve(along), along, forwards),
                straight([-20.0, 0.0], [20.0, 0.0]),
            ]));
        }
    }
    out
}

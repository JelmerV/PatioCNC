//! Taking a contour apart and putting ends together: delete a segment, break at a node, join two ends (curves everywhere
//! AC1b). The geometry of every segment stays as it was, but for the ends that a join brings to their middle; what an edit did
//! to the segments is returned ([`Moves`]), so that a start and tabs can go along at their place on the outline.
use super::super::{dist, Contour, CurveError, Pt, Seg, MIN_LEN_MM};
use super::{add, scale, NodeType, MIN_AREA_MM2};

/// How two ends are joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinEnds {
    /// They become one node, at the point halfway between them; the handles there move along.
    Middle,
    /// A straight line runs from one to the other. Two ends at one place become one node, as with [`JoinEnds::Middle`].
    Line,
}

/// Where the nodes and segments of a contour went: `(piece, node)` and `(piece, segment)`, `None` for what is gone. Every
/// segment goes whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moves {
    pub nodes: Vec<Option<(usize, usize)>>,
    pub segs: Vec<Option<(usize, usize)>>,
    /// The contour runs the other way now, and so does each of its segments.
    pub reversed: bool,
}

impl Moves {
    /// Where the point at `t` of segment `seg` is now: piece, segment and parameter.
    pub fn place(&self, seg: usize, t: f64) -> Option<(usize, usize, f64)> {
        let (piece, new) = (*self.segs.get(seg)?)?;
        Some((piece, new, if self.reversed { 1.0 - t } else { t }))
    }
}

/// What an edit made of one contour: its pieces, one or two.
#[derive(Clone, Debug, PartialEq)]
pub struct Edited {
    pub pieces: Vec<Contour>,
    pub moves: Moves,
}

/// Two contours joined into one, and where the parts of each went.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    pub contour: Contour,
    pub first: Moves,
    pub second: Moves,
}

impl Contour {
    /// The contour without its segment `i`. A closed contour opens there: it starts at the end of the segment and ends at its
    /// start. An open one becomes the two contours beside it, or one when it is the first or last. Refused when nothing is left.
    pub fn without_seg(&self, i: usize) -> Result<Edited, CurveError> {
        let count = self.segs.len();
        if i >= count {
            return Err(CurveError::NoSuchSeg);
        }
        if count < 2 {
            return Err(CurveError::TooFewNodes);
        }
        self.without_segs(i, 1)
    }

    /// The contour without the `n` segments from `i` on, which on a closed one can go past its end: the pieces beside them in order, as
    /// [`Contour::without_seg`] gives them, and none when nothing is left.
    pub fn without_segs(&self, i: usize, n: usize) -> Result<Edited, CurveError> {
        let count = self.segs.len();
        let order = self.run(i, n)?;
        if self.closed {
            let rest: Vec<usize> = (n..count).map(|k| (i + k) % count).collect();
            return self.taken(
                &[rest]
                    .into_iter()
                    .filter(|r| !r.is_empty())
                    .collect::<Vec<_>>(),
            );
        }
        let runs = [
            (0..i).collect::<Vec<_>>(),
            (i + order.len()..count).collect(),
        ];
        let runs: Vec<_> = runs.into_iter().filter(|r| !r.is_empty()).collect();
        self.taken(&runs)
    }

    /// The `n` segments from `i` on as an open contour; on a closed one they can go past its end.
    pub fn part(&self, i: usize, n: usize) -> Result<Contour, CurveError> {
        let mut edited = self.taken(&[self.run(i, n)?])?;
        edited.pieces.pop().ok_or(CurveError::Empty)
    }

    /// The `n` segments from `i` on, at least one and each once.
    fn run(&self, i: usize, n: usize) -> Result<Vec<usize>, CurveError> {
        let count = self.segs.len();
        if i >= count || n == 0 || n > if self.closed { count } else { count - i } {
            return Err(CurveError::NoSuchSeg);
        }
        Ok((i..i + n).map(|k| k % count).collect())
    }

    /// The contour broken at node `n`, which becomes two ends at one place. A closed contour opens there and starts at the node;
    /// an open one becomes two. Refused at an end of an open contour ([`CurveError::AlreadyEnd`]).
    pub fn broken_at(&self, n: usize) -> Result<Edited, CurveError> {
        let count = self.segs.len();
        if n >= self.node_count() {
            return Err(CurveError::NoSuchSeg);
        }
        if self.closed {
            let order: Vec<usize> = (0..count).map(|k| (n + k) % count).collect();
            return self.taken(&[order]);
        }
        if n == 0 || n == count {
            return Err(CurveError::AlreadyEnd);
        }
        self.taken(&[(0..n).collect(), (n..count).collect()])
    }

    /// Open contours of these runs of segments, each in the order they follow one another here. A node that ends one run and
    /// starts another is said to be in the first.
    fn taken(&self, runs: &[Vec<usize>]) -> Result<Edited, CurveError> {
        let mut moves = Moves {
            nodes: vec![None; self.node_count()],
            segs: vec![None; self.segs.len()],
            reversed: false,
        };
        let mut pieces = Vec::with_capacity(runs.len());
        for (piece, run) in runs.iter().enumerate() {
            let segs: Vec<Seg> = run.iter().map(|&i| self.segs[i]).collect();
            let mut c = Contour::of(self.seg_from(run[0]), segs, false);
            let mut inner = vec![];
            for (k, &i) in run.iter().enumerate() {
                moves.segs[i] = Some((piece, k));
                moves.nodes[i].get_or_insert((piece, k));
                if k > 0 {
                    inner.push((i, k));
                }
            }
            let end = self.node_after(run[run.len() - 1]);
            moves.nodes[end].get_or_insert((piece, run.len()));
            let nodes = run.iter().enumerate().map(|(k, &i)| (i, k));
            self.carry_numbers(&mut c, nodes.chain([(end, run.len())]));
            self.carry_types(&mut c, inner);
            c.validate()?;
            pieces.push(c);
        }
        Ok(Edited { pieces, moves })
    }

    /// The open contour closed: its two ends joined as `how` says. Refused for a closed contour ([`CurveError::NotAnEnd`]), when
    /// fewer than two nodes would be left, or without an area.
    pub fn with_ends_joined(&self, how: JoinEnds) -> Result<Edited, CurveError> {
        if self.closed {
            return Err(CurveError::NotAnEnd);
        }
        let count = self.segs.len();
        let mut c = self.clone();
        if how == JoinEnds::Line && dist(self.start, self.end()) >= MIN_LEN_MM {
            c.segs.push(Seg::Line { to: self.start });
        } else {
            let mid = middle(self.start, self.end());
            c = c.with_ends_at(&[(0, mid), (count, mid)]);
        }
        c.closed = true;
        if c.segs.len() < 2 {
            return Err(CurveError::TooFewNodes);
        }
        let last = c.segs.len();
        let types = std::mem::take(&mut c.types);
        if !types.is_empty() {
            c.fill_types(&inner_types(self, |n| n));
        }
        self.carry_numbers(&mut c, (0..last).map(|k| (k, k)));
        c.validate()?;
        if c.signed_area().abs() < MIN_AREA_MM2 {
            return Err(CurveError::NoArea);
        }
        Ok(Edited {
            pieces: vec![c],
            moves: Moves {
                nodes: (0..=count).map(|n| Some((0, n % last))).collect(),
                segs: (0..count).map(|i| Some((0, i))).collect(),
                reversed: false,
            },
        })
    }

    /// This open contour and `other` as one, the end at node `n` here and the one at node `m` there joined as `how` says. It
    /// runs the way this one runs; `other` is turned round when it must be. Refused when either node is not an end of an open
    /// contour ([`CurveError::NotAnEnd`]).
    pub fn joined_to(
        &self,
        n: usize,
        other: &Contour,
        m: usize,
        how: JoinEnds,
    ) -> Result<Joined, CurveError> {
        let end = |c: &Contour, n: usize| !c.closed && (n == 0 || n == c.segs.len());
        if self.segs.is_empty() || other.segs.is_empty() || !end(self, n) || !end(other, m) {
            return Err(CurveError::NotAnEnd);
        }
        // `other` goes after this contour when its end is joined, before it when its start is
        let after = n != 0;
        let reversed = after == (m != 0);
        let (a, b) = (
            self,
            if reversed {
                other.reversed().0
            } else {
                other.clone()
            },
        );
        let (na, nb) = (a.segs.len(), b.segs.len());
        let (join_a, join_b) = if after { (na, 0) } else { (0, nb) };
        let ends = [a.node(join_a), b.node(join_b)].map(|p| p.unwrap_or(self.start));
        let line = how == JoinEnds::Line && dist(ends[0], ends[1]) >= MIN_LEN_MM;
        let (a2, b2) = if line {
            (a.clone(), b.clone())
        } else {
            let mid = middle(ends[0], ends[1]);
            (
                a.with_ends_at(&[(join_a, mid)]),
                b.with_ends_at(&[(join_b, mid)]),
            )
        };
        let (head, tail) = if after { (a2, b2) } else { (b2, a2) };
        let gap = usize::from(line);
        let shift = head.segs.len() + gap;
        let (at_a, at_b) = if after { (0, shift) } else { (shift, 0) };
        let mut c = Contour::of(head.start, head.segs, false);
        if line {
            c.segs.push(Seg::Line { to: tail.start });
        }
        c.segs.extend(tail.segs);
        if !(a.types.is_empty() && b.types.is_empty()) {
            let mut chosen = inner_types(a, |k| k + at_a);
            chosen.extend(inner_types(&b, |k| k + at_b));
            c.fill_types(&chosen);
        }
        // the numbers of the second start above those of the first
        self.carry_numbers(&mut c, (0..=na).map(|k| (k, at_a + k)));
        c.validate()?;
        let moves = |count: usize, at: usize, reversed: bool| {
            let from = |k: usize, last: usize| if reversed { last - k } else { k };
            Moves {
                nodes: (0..=count)
                    .map(|k| Some((0, at + from(k, count))))
                    .collect(),
                segs: (0..count)
                    .map(|k| Some((0, at + from(k, count - 1))))
                    .collect(),
                reversed,
            }
        };
        Ok(Joined {
            contour: c,
            first: moves(na, at_a, false),
            second: moves(nb, at_b, reversed),
        })
    }

    /// The contour with ends moved, each with its handle; the handle of a neighbour stored smooth follows a line or an arc that
    /// turned. Not checked.
    fn with_ends_at(&self, ends: &[(usize, Pt)]) -> Contour {
        let mut c = self.clone();
        for &(n, p) in ends {
            c.move_node_unchecked(n, p);
        }
        c.follow_tangents(self);
        c
    }
}

/// The stored types of the nodes of `c` with a choice, by the number `to` gives them.
fn inner_types(c: &Contour, to: impl Fn(usize) -> usize) -> Vec<(usize, NodeType)> {
    (0..c.node_count())
        .filter_map(|n| Some((to(n), c.chosen_type(n)?)))
        .collect()
}

/// The point halfway between two, and exactly that point when they are one.
fn middle(a: Pt, b: Pt) -> Pt {
    if a == b {
        a
    } else {
        scale(add(a, b), 0.5)
    }
}

//! Repeats closed master geometry on a lattice and fits it to the drawing region.
//! All points and lattice vectors use the drawing grid of 1/1000 mm.

use std::collections::HashSet;

use crate::clip::{self, BoolKind, Path, Pt};

mod pattern;
pub use pattern::{Pattern, Preset, ResolveError, TileFill};

const MAX_COORD: i64 = 1_000_000_000;
const MAX_CELLS: i128 = 20_000;
const MAX_VERTICES: i128 = 500_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Position in the drawing corresponding to the master's local origin.
    pub origin: Pt,
    /// Two independent translation vectors, in any orientation.
    pub steps: [Pt; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeTreatment {
    Trim { min_area_mm2: f64 },
    WholeShapes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillError {
    InvalidGrid,
    InvalidBoundary,
    InvalidKeepOut,
    InvalidMaster,
    InvalidMinimumArea,
    TooManyRepeats,
}

/// Fill a closed boundary minus the union of closed keep-outs. Master rings describe a
/// region using even-odd fill. They can overhang the master cell in either direction.
/// Repeats translate complete contours before clipping, so cell seams leave no cuts.
/// The result has counterclockwise outer boundaries and clockwise holes.
pub fn fill(
    boundary: &Path,
    keep_outs: &[Path],
    master: &[Path],
    grid: Grid,
    edges: EdgeTreatment,
) -> Result<Vec<Path>, FillError> {
    let [u, v] = grid.steps;
    let det = cross(u, v);
    if det == 0 || ![u, v, grid.origin].into_iter().all(valid_point) {
        return Err(FillError::InvalidGrid);
    }
    if let EdgeTreatment::Trim { min_area_mm2 } = edges {
        if !min_area_mm2.is_finite() || min_area_mm2 < 0.0 {
            return Err(FillError::InvalidMinimumArea);
        }
    }

    let mut field = normalize(std::slice::from_ref(boundary), FillError::InvalidBoundary)?;
    let mut excluded = Vec::new();
    for outline in keep_outs {
        excluded.extend(normalize(
            std::slice::from_ref(outline),
            FillError::InvalidKeepOut,
        )?);
    }
    let master = normalize(master, FillError::InvalidMaster)?;
    field = clip::boolean(BoolKind::Difference, &field, &excluded);
    if field.is_empty() {
        return Ok(Vec::new());
    }

    // Work in lattice coordinates with a common denominator. Integer bounds avoid a
    // rounding error that could otherwise omit a repeat on an exact cell boundary.
    let project = |p: Pt| {
        let sign = det.signum();
        [cross(p, v) * sign, cross(u, p) * sign]
    };
    let field_bounds = bounds(
        field
            .iter()
            .flatten()
            .map(|p| project([p[0] - grid.origin[0], p[1] - grid.origin[1]])),
    );
    let master_bounds = bounds(master.iter().flatten().copied().map(project));
    let det = det.abs();
    let starts = std::array::from_fn::<_, 2, _>(|axis| {
        let bound = field_bounds[0][axis] - master_bounds[1][axis];
        -(-bound).div_euclid(det)
    });
    let ends = std::array::from_fn::<_, 2, _>(|axis| {
        (field_bounds[1][axis] - master_bounds[0][axis]).div_euclid(det)
    });
    let count = (ends[0] - starts[0] + 1).max(0) * (ends[1] - starts[1] + 1).max(0);
    if count == 0 {
        return Ok(Vec::new());
    }
    let vertices = master.iter().map(|path| path.len() as i128).sum::<i128>();
    if count > MAX_CELLS || count * vertices > MAX_VERTICES {
        return Err(FillError::TooManyRepeats);
    }

    let field_bounds = bounds(field.iter().flatten().map(|p| p.map(i128::from)));
    let master_bounds = bounds(master.iter().flatten().map(|p| p.map(i128::from)));
    let whole = matches!(edges, EdgeTreatment::WholeShapes)
        .then(|| clip::boolean_regions(BoolKind::Union, &master, &[]));
    let mut repeats = Vec::new();
    for row in starts[1]..=ends[1] {
        for col in starts[0]..=ends[0] {
            let shift: [i128; 2] = std::array::from_fn(|axis| {
                i128::from(grid.origin[axis])
                    + col * i128::from(u[axis])
                    + row * i128::from(v[axis])
            });
            if (0..2).any(|axis| {
                master_bounds[0][axis] + shift[axis] > field_bounds[1][axis]
                    || master_bounds[1][axis] + shift[axis] < field_bounds[0][axis]
            }) {
                continue;
            }
            // Overlapping bounding boxes limit the shift to within two drawing extents.
            let translate = |path: &Path| -> Path {
                path.iter()
                    .map(|p| std::array::from_fn(|a| p[a] + shift[a] as i64))
                    .collect()
            };
            if let Some(regions) = &whole {
                for region in regions {
                    let placed: Vec<_> = region.iter().map(translate).collect();
                    if clip::boolean(BoolKind::Difference, &placed, &field).is_empty() {
                        repeats.extend(placed);
                    }
                }
            } else {
                repeats.extend(master.iter().map(translate));
            }
        }
    }

    match edges {
        EdgeTreatment::WholeShapes => Ok(clip::boolean(BoolKind::Union, &repeats, &[])),
        EdgeTreatment::Trim { min_area_mm2 } => {
            let min_area = min_area_mm2 * super::S.powi(2);
            let mut original = None;
            Ok(clip::boolean_regions(BoolKind::Intersect, &repeats, &field)
                .into_iter()
                .filter(|region| {
                    if region.iter().map(|ring| clip::area(ring)).sum::<f64>() >= min_area {
                        return true;
                    }
                    // The size floor applies only to pieces clipped by the boundary or a
                    // keep-out. Small, intact details drawn in the master stay in the fill.
                    original
                        .get_or_insert_with(|| {
                            clip::boolean_regions(BoolKind::Union, &repeats, &[])
                                .into_iter()
                                .map(canonical_region)
                                .collect::<HashSet<_>>()
                        })
                        .contains(&canonical_region(region.clone()))
                })
                .flatten()
                .collect())
        }
    }
}

fn canonical_region(mut rings: Vec<Path>) -> Vec<Path> {
    if let Some((_, holes)) = rings.split_first_mut() {
        holes.sort_unstable();
    }
    rings
}

fn normalize(paths: &[Path], error: FillError) -> Result<Vec<Path>, FillError> {
    if paths
        .iter()
        .any(|p| p.len() < 3 || !p.iter().copied().all(valid_point))
    {
        return Err(error);
    }
    let region = clip::simplify_even_odd(paths);
    if region.is_empty() {
        return Err(error);
    }
    Ok(region)
}

fn valid_point(p: Pt) -> bool {
    p.into_iter().all(|v| (-MAX_COORD..=MAX_COORD).contains(&v))
}

fn cross(a: Pt, b: Pt) -> i128 {
    i128::from(a[0]) * i128::from(b[1]) - i128::from(a[1]) * i128::from(b[0])
}

fn bounds(points: impl Iterator<Item = [i128; 2]>) -> [[i128; 2]; 2] {
    points.fold([[i128::MAX; 2], [i128::MIN; 2]], |[low, high], p| {
        [
            [low[0].min(p[0]), low[1].min(p[1])],
            [high[0].max(p[0]), high[1].max(p[1])],
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i64, bottom: i64, right: i64, top: i64) -> Path {
        vec![[left, bottom], [right, bottom], [right, top], [left, top]]
    }

    const GRID: Grid = Grid {
        origin: [0, 0],
        steps: [[10000, 0], [0, 10000]],
    };
    const TRIM: EdgeTreatment = EdgeTreatment::Trim { min_area_mm2: 0.0 };

    #[test]
    fn corner_overhang_stays_one_contour_and_origin_survives_a_boundary_edit() {
        let diamond = vec![[2000, 0], [0, 2000], [-2000, 0], [0, -2000]];
        let master = std::slice::from_ref(&diamond);
        let first = fill(&rect(-4000, -4000, 4000, 4000), &[], master, GRID, TRIM).unwrap();
        let second = fill(&rect(-3000, -4000, 12000, 4000), &[], master, GRID, TRIM).unwrap();
        assert_eq!(
            first,
            vec![vec![[0, -2000], [2000, 0], [0, 2000], [-2000, 0]]]
        );
        assert_eq!(second.len(), 2);
        assert!(second.contains(&first[0]));
    }

    #[test]
    fn trim_respects_keep_outs_and_uses_net_fragment_area() {
        let boundary = rect(-3000, -3000, 3000, 3000);
        let master = &[rect(-2500, -2500, 2500, 2500)];
        let keep_outs = &[rect(-1000, -1000, 1000, 1000), rect(0, -1000, 2000, 1000)];
        let rings = fill(&boundary, keep_outs, master, GRID, TRIM).unwrap();
        assert_eq!(rings.len(), 2);
        assert_eq!(
            rings.iter().map(|r| clip::area(r)).sum::<f64>(),
            19_000_000.
        );
        let edges = EdgeTreatment::Trim { min_area_mm2: 20.0 };
        assert!(fill(&boundary, keep_outs, master, GRID, edges)
            .unwrap()
            .is_empty());
        assert!(fill(
            &boundary,
            keep_outs,
            master,
            GRID,
            EdgeTreatment::WholeShapes
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn minimum_fragment_area_keeps_an_intact_small_detail() {
        let boundary = rect(-3000, -3000, 10000, 3000);
        let master = &[rect(-500, -500, 500, 500)];
        let edges = EdgeTreatment::Trim { min_area_mm2: 2.0 };
        let contours = fill(&boundary, &[], master, GRID, edges).unwrap();
        assert_eq!(contours.len(), 1);
        assert_eq!(clip::area(&contours[0]), 1_000_000.0);
    }

    #[test]
    fn whole_shapes_keeps_only_complete_regions_and_supports_a_rotated_grid() {
        let grid = Grid {
            origin: [0, 0],
            steps: [[0, 10000], [-10000, 0]],
        };
        let master = &[rect(-2000, -2000, 2000, 2000)];
        let boundary = rect(-3000, -3000, 3000, 11000);
        let whole = fill(&boundary, &[], master, grid, EdgeTreatment::WholeShapes).unwrap();
        assert_eq!(whole.len(), 1);
        assert_eq!(clip::area(&whole[0]), 16_000_000.);
        assert_eq!(fill(&boundary, &[], master, grid, TRIM).unwrap().len(), 2);
    }

    #[test]
    fn rejects_invalid_and_unbounded_requests() {
        let boundary = rect(0, 0, 1_000_000, 1_000_000);
        let master = &[rect(0, 0, 500, 500)];
        let dense = Grid {
            steps: [[1, 0], [0, 1]],
            ..GRID
        };
        assert_eq!(
            fill(&boundary, &[], master, dense, TRIM),
            Err(FillError::TooManyRepeats)
        );
        let singular = Grid {
            steps: [[0, 1], [0, 2]],
            ..GRID
        };
        assert_eq!(
            fill(&boundary, &[], master, singular, TRIM),
            Err(FillError::InvalidGrid)
        );
    }
}

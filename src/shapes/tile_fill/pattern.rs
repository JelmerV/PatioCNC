//! Geometry and stable drawing references for configuring a tile fill.

use crate::clip::{Path, Pt};
use crate::ids::ObjectId;
use crate::model::ProjectData;

use super::{fill, EdgeTreatment, FillError, Grid, MAX_COORD};
use crate::shapes::S;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Square,
    #[default]
    Diamond,
    Triangle,
    Hexagon,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Preset {
        shape: Preset,
        size_mm: f64,
        coverage: f64,
    },
    Custom {
        shapes: Vec<ObjectId>,
        origin_mm: [f64; 2],
        size_mm: [f64; 2],
    },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TileFill {
    pub boundary: ObjectId,
    pub keep_outs: Vec<ObjectId>,
    pub pattern: Pattern,
    /// Where the pattern sits in its boundary: the lattice's origin, measured from the centre of the boundary's box. The
    /// pattern is anchored to the boundary, so it goes along when the boundary moves, and `[0, 0]` centres it.
    pub offset_mm: [f64; 2],
    pub rotation_deg: f64,
    pub edges: EdgeTreatment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveError {
    MissingOutline(ObjectId),
    AmbiguousOutline(ObjectId),
    InvalidOutline(ObjectId),
    Fill(FillError),
}

impl TileFill {
    /// Resolve against the supplied drawing. The boundary, keep-outs and custom master
    /// outlines are read by stable ID each time, so reordering or editing them is safe.
    pub fn resolve(&self, project: &ProjectData) -> Result<Vec<Path>, ResolveError> {
        let boundary = outline(project, self.boundary)?;
        let keep_outs = self
            .keep_outs
            .iter()
            .map(|&id| outline(project, id))
            .collect::<Result<Vec<_>, _>>()?;
        let (master, grid) = self.master(project, box_centre(&boundary))?;
        fill(&boundary, &keep_outs, &master, grid, self.edges).map_err(ResolveError::Fill)
    }

    fn master(
        &self,
        project: &ProjectData,
        centre_mm: [f64; 2],
    ) -> Result<(Vec<Path>, Grid), ResolveError> {
        use ResolveError::Fill;
        if !self.rotation_deg.is_finite() {
            return Err(Fill(FillError::InvalidGrid));
        }
        let (sin, cos) = self.rotation_deg.rem_euclid(360.0).to_radians().sin_cos();
        let rotate = |[x, y]: [f64; 2]| [x * cos - y * sin, x * sin + y * cos];
        let (steps, contours) = match &self.pattern {
            Pattern::Preset {
                shape,
                size_mm,
                coverage,
            } => {
                if !valid_size(*size_mm) || !(0.01..=1.0).contains(coverage) {
                    return Err(Fill(FillError::InvalidGrid));
                }
                preset(*shape, *size_mm, *coverage)
            }
            Pattern::Custom {
                shapes,
                origin_mm,
                size_mm: [width, height],
            } => {
                if !valid_size(*width) || !valid_size(*height) || to_grid(*origin_mm).is_none() {
                    return Err(Fill(FillError::InvalidGrid));
                }
                let contours = shapes
                    .iter()
                    .map(|&id| {
                        let path = outline(project, id)?;
                        Ok(path
                            .into_iter()
                            .map(|[x, y]| {
                                [x as f64 / S - origin_mm[0], y as f64 / S - origin_mm[1]]
                            })
                            .collect())
                    })
                    .collect::<Result<Vec<_>, ResolveError>>()?;
                ([[*width, 0.0], [0.0, *height]], contours)
            }
        };
        let [a, b] = steps.map(|p| to_grid(rotate(p)));
        let grid = Grid {
            origin: to_grid([
                centre_mm[0] + self.offset_mm[0],
                centre_mm[1] + self.offset_mm[1],
            ])
            .ok_or(Fill(FillError::InvalidGrid))?,
            steps: [
                a.ok_or(Fill(FillError::InvalidGrid))?,
                b.ok_or(Fill(FillError::InvalidGrid))?,
            ],
        };
        let master = contours
            .into_iter()
            .map(|path| {
                path.into_iter()
                    .map(|p| to_grid(rotate(p)).ok_or(Fill(FillError::InvalidMaster)))
                    .collect()
            })
            .collect::<Result<_, _>>()?;
        Ok((master, grid))
    }
}

/// The centre of the box around an outline, mm.
fn box_centre(path: &Path) -> [f64; 2] {
    let (mut lo, mut hi) = ([i64::MAX; 2], [i64::MIN; 2]);
    for p in path {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if path.is_empty() {
        return [0.0; 2];
    }
    [
        (lo[0] as f64 + hi[0] as f64) / 2.0 / S,
        (lo[1] as f64 + hi[1] as f64) / 2.0 / S,
    ]
}

fn outline(project: &ProjectData, id: ObjectId) -> Result<Path, ResolveError> {
    use ResolveError::*;
    if !id.is_real() {
        return Err(MissingOutline(id));
    }
    let mut matches = project.loops.iter().filter(|l| l.id == id);
    let shape = matches.next().ok_or(MissingOutline(id))?;
    if matches.next().is_some() {
        return Err(AmbiguousOutline(id));
    }
    if !shape.closed()
        || shape.pt.is_some()
        || !shape.pts.len().is_multiple_of(2)
        || shape.pts.len() < 6
    {
        return Err(InvalidOutline(id));
    }
    Ok(shape.path())
}

fn valid_size(mm: f64) -> bool {
    (1.0 / S..=MAX_COORD as f64 / S).contains(&mm)
}

fn to_grid(p: [f64; 2]) -> Option<Pt> {
    let point = p.map(|mm| (mm * S).round());
    point
        .iter()
        .all(|v| (-(MAX_COORD as f64)..=MAX_COORD as f64).contains(v))
        .then(|| point.map(|um| um as i64))
}

/// The presets use seamless cells. Scale each outline around its centroid to leave
/// stock between adjoining cuts while keeping the cell pitch and the origin fixed.
fn preset(shape: Preset, size: f64, coverage: f64) -> ([[f64; 2]; 2], Vec<Vec<[f64; 2]>>) {
    let half = size / 2.0;
    let h = 3.0_f64.sqrt() * half;
    let (steps, mut cells) = match shape {
        Preset::Square => (
            [[size, 0.0], [0.0, size]],
            vec![vec![
                [-half, -half],
                [half, -half],
                [half, half],
                [-half, half],
            ]],
        ),
        Preset::Diamond => (
            [[half, half], [-half, half]],
            vec![vec![[half, 0.0], [0.0, half], [-half, 0.0], [0.0, -half]]],
        ),
        Preset::Triangle => (
            [[size, 0.0], [half, h]],
            vec![
                vec![[0.0, 0.0], [size, 0.0], [half, h]],
                vec![[size, 0.0], [size + half, h], [half, h]],
            ],
        ),
        Preset::Hexagon => (
            [[1.5 * half, h / 2.0], [0.0, h]],
            vec![vec![
                [half, 0.0],
                [half / 2.0, h / 2.0],
                [-half / 2.0, h / 2.0],
                [-half, 0.0],
                [-half / 2.0, -h / 2.0],
                [half / 2.0, -h / 2.0],
            ]],
        ),
    };
    for cell in &mut cells {
        let count = cell.len() as f64;
        let center = [
            cell.iter().map(|p| p[0]).sum::<f64>() / count,
            cell.iter().map(|p| p[1]).sum::<f64>() / count,
        ];
        for point in cell {
            for axis in 0..2 {
                point[axis] = center[axis] + (point[axis] - center[axis]) * coverage;
            }
        }
    }
    (steps, cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{blank_project, new_rect};

    #[test]
    fn resolves_presets_and_keeps_custom_sources_live_across_edits() {
        let mut project = blank_project().data;
        let mut boundary = new_rect([-20., -20.], [20., 20.], 0.0, None);
        boundary.id = ObjectId::from_wire(2);
        let mut master = new_rect([-2., -2.], [2., 2.], 0.0, None);
        master.id = ObjectId::from_wire(3);
        let mut feature = TileFill {
            boundary: boundary.id,
            keep_outs: vec![],
            pattern: Pattern::Custom {
                shapes: vec![master.id],
                origin_mm: [0.; 2],
                size_mm: [12.; 2],
            },
            offset_mm: [0.; 2],
            rotation_deg: 30.0,
            edges: EdgeTreatment::WholeShapes,
        };
        project.loops.extend([boundary, master]);
        let before = feature.resolve(&project).unwrap();
        assert!(!before.is_empty());
        project.loops.swap(0, 1);
        assert_eq!(feature.resolve(&project).unwrap(), before);
        crate::shapes::translate(&mut project.loops[0], 1.0, 0.0);
        assert_ne!(feature.resolve(&project).unwrap(), before);
        project.loops.remove(0);
        assert_eq!(
            feature.resolve(&project),
            Err(ResolveError::MissingOutline(ObjectId::from_wire(3)))
        );

        for shape in [
            Preset::Square,
            Preset::Diamond,
            Preset::Triangle,
            Preset::Hexagon,
        ] {
            feature.pattern = Pattern::Preset {
                shape,
                size_mm: 12.0,
                coverage: 0.8,
            };
            assert!(!feature.resolve(&project).unwrap().is_empty());
        }
    }
}

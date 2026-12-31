//! Read-only resolution of an offset from the current drawing.

use crate::clip::{self, Path};
use crate::ids::ObjectId;
use crate::model::ProjectData;

use super::{OFFSET_ARC_TOLERANCE, S};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetSide {
    Inside,
    Outside,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LinkedOffset {
    /// The stable ID of a closed outline in the project's drawing.
    pub source: ObjectId,
    /// Positive distance in millimetres. It must round to at least one drawing unit.
    pub distance_mm: f64,
    pub side: OffsetSide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkedOffsetError {
    InvalidDistance,
    MissingSource,
    AmbiguousSource,
    InvalidOutline,
    EmptyResult,
}

impl LinkedOffset {
    /// Resolve against the supplied snapshot. Contours use project coordinates in 1/1000 mm,
    /// with counterclockwise outer boundaries and clockwise holes. An inset or a `Both` offset
    /// may return multiple contours. The caller owns result identity and operation membership.
    pub fn resolve(&self, project: &ProjectData) -> Result<Vec<Path>, LinkedOffsetError> {
        use LinkedOffsetError::*;

        let distance = self.distance_mm * S;
        if !clip::valid_offset_delta(distance) || distance.round() < 1.0 {
            return Err(InvalidDistance);
        }
        if !self.source.is_real() {
            return Err(MissingSource);
        }
        let mut sources = project.loops.iter().filter(|shape| shape.id == self.source);
        let source = sources.next().ok_or(MissingSource)?;
        if sources.next().is_some() {
            return Err(AmbiguousSource);
        }
        if !source.closed() || source.pt.is_some() || !source.pts.len().is_multiple_of(2) {
            return Err(InvalidOutline);
        }
        let region = clip::simplify_even_odd(&[source.path()]);
        if region.is_empty() {
            return Err(InvalidOutline);
        }

        // a curved source's offset is as fine as its other edits (native curves CV4a)
        let join = if source.is_native() {
            S * super::CURVE_EDIT_TOL_MM
        } else {
            OFFSET_ARC_TOLERANCE
        };
        let result = match self.side {
            OffsetSide::Inside => clip::offset(&region, -distance, join),
            OffsetSide::Outside => clip::offset(&region, distance, join),
            OffsetSide::Both => {
                let mut out = clip::offset(&region, distance, join);
                out.extend(clip::offset(&region, -distance, join));
                out
            }
        };
        if result.is_empty() {
            return Err(EmptyResult);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{OperationId, EXPANDED_ID};
    use crate::shapes::{blank_project, new_poly, new_rect};

    fn rectangle(a: [f64; 2], b: [f64; 2], id: ObjectId) -> crate::model::LoopData {
        let mut outline = new_rect(a, b, 0.0, OperationId::from_wire(2));
        outline.id = id;
        outline
    }

    fn fixture() -> (ProjectData, LinkedOffset) {
        let offset = LinkedOffset {
            source: ObjectId::from_wire(7),
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        };
        let mut project = blank_project().data;
        project
            .loops
            .push(rectangle([0.0, 0.0], [20.0, 10.0], offset.source));
        (project, offset)
    }

    fn bounds(paths: &[Path]) -> [i64; 4] {
        let points = paths.iter().flatten();
        [
            points.clone().map(|p| p[0]).min().unwrap(),
            points.clone().map(|p| p[1]).min().unwrap(),
            points.clone().map(|p| p[0]).max().unwrap(),
            points.map(|p| p[1]).max().unwrap(),
        ]
    }

    #[test]
    fn resolves_the_edited_outline_by_id_and_applies_current_settings() {
        let (mut project, mut offset) = fixture();
        assert_eq!(
            bounds(&offset.resolve(&project).unwrap()),
            [2000, 2000, 18000, 8000]
        );
        project.loops[0] = rectangle([10.0, 5.0], [40.0, 25.0], offset.source);
        project
            .loops
            .insert(0, rectangle([0.0, 0.0], [5.0, 5.0], ObjectId::from_wire(8)));
        let before = project.loops.clone();
        assert_eq!(
            bounds(&offset.resolve(&project).unwrap()),
            [12000, 7000, 38000, 23000]
        );
        offset.distance_mm = 1.0;
        offset.side = OffsetSide::Outside;
        assert_eq!(
            bounds(&offset.resolve(&project).unwrap()),
            [9000, 4000, 41000, 26000]
        );
        assert_eq!(project.loops, before);
    }

    #[test]
    fn rejects_missing_or_ambiguous_source() {
        let (mut project, mut offset) = fixture();
        project.loops.push(project.loops[0].clone());
        assert_eq!(
            offset.resolve(&project),
            Err(LinkedOffsetError::AmbiguousSource)
        );
        project.loops.clear();
        assert_eq!(
            offset.resolve(&project),
            Err(LinkedOffsetError::MissingSource)
        );
        for id in [ObjectId::NONE, ObjectId::from_wire(EXPANDED_ID)] {
            offset.source = id;
            project.loops = vec![rectangle([0.0, 0.0], [20.0, 10.0], id)];
            assert_eq!(
                offset.resolve(&project),
                Err(LinkedOffsetError::MissingSource)
            );
        }
    }

    #[test]
    fn rejects_invalid_distance_and_empty_inset() {
        let (project, mut offset) = fixture();
        for distance in [0.0, -1.0, 0.0001, f64::NAN, f64::INFINITY, f64::MAX, 1e16] {
            offset.distance_mm = distance;
            assert_eq!(
                offset.resolve(&project),
                Err(LinkedOffsetError::InvalidDistance)
            );
        }
        offset.distance_mm = 6.0;
        assert_eq!(
            offset.resolve(&project),
            Err(LinkedOffsetError::EmptyResult)
        );
    }

    #[test]
    fn rejects_open_and_degenerate_outlines() {
        let (mut project, offset) = fixture();
        project.loops[0].c = 0;
        assert_eq!(
            offset.resolve(&project),
            Err(LinkedOffsetError::InvalidOutline)
        );
        project.loops[0].c = 1;
        project.loops[0].pts = crate::model::Points::new(vec![0, 0, 1000, 0, 2000, 0]);
        assert_eq!(
            offset.resolve(&project),
            Err(LinkedOffsetError::InvalidOutline)
        );
    }

    #[test]
    fn returns_all_disconnected_inset_contours() {
        let (mut project, offset) = fixture();
        let mut outline = new_poly(
            &[
                [0., 0.],
                [10., 0.],
                [10., 4.],
                [20., 4.],
                [20., 0.],
                [30., 0.],
                [30., 10.],
                [20., 10.],
                [20., 6.],
                [10., 6.],
                [10., 10.],
                [0., 10.],
            ],
            true,
            None,
        )
        .unwrap();
        outline.id = offset.source;
        project.loops[0] = outline;
        let result = offset.resolve(&project).unwrap();
        assert_eq!(result.len(), 2);
        assert!(result.iter().all(|path| clip::area(path) > 0.0));
    }

    #[test]
    fn resolves_both_outward_and_inward_contours_and_round_trips() {
        let (project, mut offset) = fixture();
        offset.side = OffsetSide::Both;
        let result = offset.resolve(&project).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(bounds(&result[0..1]), [-2000, -2000, 22000, 12000]);
        assert_eq!(bounds(&result[1..2]), [2000, 2000, 18000, 8000]);

        // When the inward offset vanishes, the outward contour still resolves.
        offset.distance_mm = 6.0;
        let result = offset.resolve(&project).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(bounds(&result), [-6000, -6000, 26000, 16000]);

        let json = serde_json::to_string(&offset).unwrap();
        assert!(json.contains("\"both\""), "{json}");
        let back: LinkedOffset = serde_json::from_str(&json).unwrap();
        assert_eq!(back, offset);
    }
}

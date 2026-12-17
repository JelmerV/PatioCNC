//! Read-only inspections. An offer names a preview, never a document command.
use crate::{
    fit_joints::{self, Status},
    svg::Imported,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    Clean,
    FitJoints,
}

#[derive(Debug, PartialEq)]
pub enum Finding {
    OpenContours(usize),
    Joints {
        thickness_mm: Vec<f64>,
        min_confidence: f64,
    },
}
#[derive(Debug, PartialEq)]
pub struct Report {
    pub finding: Finding,
    pub offer: Option<Preview>,
}

pub struct Pass {
    pub id: &'static str,
    pub inspect: fn(&Imported) -> Option<Report>,
}
pub static PASSES: &[Pass] = &[
    Pass {
        id: "open-contours",
        inspect: |d| {
            let n = crate::cleanup::open_count(&d.loops);
            (n > 0).then_some(Report {
                finding: Finding::OpenContours(n),
                offer: Some(Preview::Clean),
            })
        },
    },
    Pass {
        id: "fit-joints",
        inspect: joints,
    },
];

pub fn inspect(passes: &[Pass], drawing: &Imported) -> Vec<Report> {
    passes.iter().filter_map(|p| (p.inspect)(drawing)).collect()
}

/// Joints that Fit joints could adjust. Detection uses the default settings, not the tool's saved form: the offer says
/// the tool is worth opening, and the tool, with the person's settings, decides what it changes.
fn joints(d: &Imported) -> Option<Report> {
    // The J1 segment reader already excludes open paths and drill points.
    let detection = fit_joints::detect(&d.loops, &Default::default());
    let groups = &detection.analysis.thickness.groups;
    let mut thickness_mm = Vec::new();
    let mut min_confidence = 1.0_f64;
    for f in detection
        .features
        .iter()
        .filter(|f| f.enabled && matches!(f.status, Status::Ok))
    {
        // a feature whose group is missing says nothing about the thickness: skip it, not the whole pass
        let Some(t) = groups.get(f.group).map(|g| g.design) else {
            continue;
        };
        if !thickness_mm.contains(&t) {
            thickness_mm.push(t);
        }
        min_confidence = min_confidence.min(f.confidence);
    }
    (!thickness_mm.is_empty()).then_some(Report {
        finding: Finding::Joints {
            thickness_mm,
            min_confidence,
        },
        offer: Some(Preview::FitJoints),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_read_only_inspections() {
        let mut d = crate::svg::import(include_bytes!(
            "../../tests/fixtures/fit_joints/box-3mm.svg"
        ))
        .unwrap();
        // This fixture deliberately contains gaps. The original gets cleanup only.
        assert_eq!(
            inspect(PASSES, &d)
                .iter()
                .map(|r| r.offer)
                .collect::<Vec<_>>(),
            [Some(Preview::Clean)]
        );
        let options = crate::cleanup::Options {
            join: true,
            duplicates: true,
            tiny: true,
            tol: 0.05,
        };
        d.loops = crate::cleanup::clean(&d.loops, None, options).0;
        let passes = [
            Pass {
                id: "fixture",
                inspect: |d| {
                    Some(Report {
                        finding: Finding::OpenContours(crate::cleanup::open_count(&d.loops)),
                        offer: None,
                    })
                },
            },
            Pass {
                id: "fit-joints",
                inspect: joints,
            },
        ];
        let result = inspect(&passes, &d);
        assert_eq!(result[0].offer, None);
        assert_eq!(result[1].offer, Some(Preview::FitJoints));
        assert!(
            matches!(&result[1].finding,Finding::Joints{thickness_mm,min_confidence} if (thickness_mm[0]-3.).abs()<0.1 && *min_confidence>=0.5)
        );
        assert_eq!(result, inspect(&passes, &d));
        assert_eq!(
            PASSES.iter().map(|p| p.id).collect::<Vec<_>>(),
            ["open-contours", "fit-joints"]
        );
    }
}

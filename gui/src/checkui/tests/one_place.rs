//! A finding is said in words in one place, the list; everything else counts or leads there.
use super::agree::load;
use super::list::{found, Rig};
use crate::app::Step;
use patiocnc_core::checks::{Finding, Kind};
use patiocnc_core::i18n::tr;

const DEEP: &str = "Operation 2 cuts 4 mm deeper than its cutter is long.";
const CLAMP: &str = "Operation 1 runs into clamp 1 on its way in.";
const AREA: &str = "The job is 12 mm wider than the machine.";

/// A warning with a place, a clamp collision and a warning about the job as a whole, all of the program on hand.
fn with_findings() -> Rig {
    let mut rig = Rig::with(load("two_ops_toolchange.project.json"));
    rig.plant(vec![
        Finding {
            op: Some(1),
            ..found(Kind::TooDeep, DEEP)
        },
        Finding {
            clamps: vec![0],
            ..found(Kind::Clamp, CLAMP)
        },
        Finding {
            op: None,
            mv: None,
            ..found(Kind::OutOfArea, AREA)
        },
    ]);
    rig
}

#[test]
fn a_finding_is_said_once_and_only_in_the_list() {
    let mut rig = with_findings();
    for step in [Step::Design, Step::Operations, Step::Export] {
        rig.app.ui.step = step;
        rig.settle();
        for msg in [DEEP, CLAMP, AREA] {
            assert_eq!(rig.texts(msg).len(), 0, "{step:?}: closed list, {msg}");
        }
        rig.open();
        for msg in [DEEP, CLAMP, AREA] {
            assert_eq!(rig.texts(msg).len(), 1, "{step:?}: open list, {msg}");
        }
        rig.click(rig.header().checks.center());
        assert_eq!(rig.texts(DEEP).len(), 0, "{step:?}: the button closes it");
    }
}

/// The export review counts the findings first and leads to the list.
#[test]
fn the_export_review_counts_the_findings_and_leads_to_the_list() {
    let mut rig = with_findings();
    rig.app.ui.win.export = true;
    rig.settle();
    for msg in [DEEP, CLAMP, AREA] {
        assert_eq!(rig.texts(msg).len(), 0, "{msg}");
    }
    let link = rig.button(tr("Review warnings…")).unwrap();
    let job = rig.button(tr("Review job")).unwrap();
    assert!(link.bottom() <= job.top(), "{link:?} above {job:?}");
    rig.click(link.center());
    assert!(!rig.app.ui.win.export, "the review gives way to the list");
    assert_eq!(rig.texts(DEEP).len(), 1);
}

/// A finding leads to its operation: the operation becomes the inspector's subject and the list does not cover it.
#[test]
fn a_finding_opens_its_operation_beside_the_list() {
    let mut rig = with_findings();
    rig.app.ui.step = Step::Export;
    rig.settle();
    let second = rig.app.doc.data().ops[1].id;
    rig.open();
    let row = rig.text(DEEP).unwrap();
    let go = rig
        .texts(tr("Go to operation"))
        .into_iter()
        .map(|t| t.0)
        .filter(|r| r.top() >= row.top())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the finding leads to its operation");
    rig.click(go.center());
    assert_eq!(rig.app.ui.step, Step::Operations);
    assert_eq!(rig.app.doc.data().act, Some(second));
    assert_eq!(rig.texts(DEEP).len(), 1, "the list stays while it is fixed");
    let inspector = crate::canvas::central_rect(&rig.ctx).right();
    assert!(rig.text(DEEP).unwrap().right() <= inspector);
}

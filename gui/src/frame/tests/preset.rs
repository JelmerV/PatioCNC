use super::*;

#[test]
fn saved_preset_creates_an_operation_only_on_the_selected_object() {
    for gallery in [false, true] {
        let mut rig = Rig::new(1354., 1.);
        let d = rig.app.doc.data();
        let source = &d.ops[0];
        let preset =
            patiocnc_core::op_presets::Preset::capture("My pocket".into(), source, d).unwrap();
        let target = d
            .loops
            .iter()
            .find(|l| !l.ops.contains(&source.id))
            .unwrap()
            .id;
        rig.app.save_operation_preset(source.id, preset);
        rig.app.doc.set_selection([target].into_iter().collect());
        if gallery {
            rig.app.request_gallery(&rig.ctx);
        } else {
            rig.app.ui.step = Step::Design;
        }
        rig.settle();
        if !gallery {
            rig.click(rig.label("Apply preset").unwrap());
        }
        rig.click(rig.label("My pocket").unwrap());
        let d = rig.app.doc.data();
        assert_eq!(d.ops.len(), 3);
        assert_eq!(d.ops[2].p.preset.as_deref(), Some("My pocket"));
        for l in &d.loops {
            assert_eq!(l.ops.contains(&d.ops[2].id), l.id == target);
        }
    }
}

#!/bin/bash
# applies the prototype to a worktree
set -e
W=$1; P=$(dirname "$0")
cp $P/probe.rs $W/tests/toolpath_hunt/probe.rs
cd $W
grep -q '^mod probe;' tests/toolpath_hunt/mod.rs || sed -i 's/^mod judge;/mod judge;\nmod probe;/' tests/toolpath_hunt/mod.rs
sed -i 's/^fn uses(d: &ProjectData, p: &OpParams)/pub fn uses(d: \&ProjectData, p: \&OpParams)/' tests/toolpath_hunt/goal.rs
sed -i 's/^mod matrix {/pub(crate) mod matrix {/' tests/golden.rs
grep -q 'fn probe_projects' tests/golden.rs || python3 - <<'PY'
import re
p='tests/golden.rs'; s=open(p).read()
add='''
    /// PROTOTYPE: every project of the matrix, metric, on GRBL without arcs.
    pub(crate) fn probe_projects() -> Vec<(String, ProjectData)> {
        let mut v = vec![];
        for k in [Kind::NamePlate, Kind::Box, Kind::Relief, Kind::ShapedRelief, Kind::Oval, Kind::DiamondSign, Kind::FlutedColumn] {
            v.push((sample_slug(k).to_string(), sample(k, Units::Metric)));
        }
        for (slug, path) in example_projects() {
            let d = load_project(&fs::read_to_string(&path).unwrap()).unwrap().data;
            v.push((slug, on_machine(&d, Dialect::Grbl, Units::Metric, false, &PLAIN)));
        }
        for c in cases() {
            let d = (c.make)(Units::Metric);
            v.push((c.slug.to_string(), on_machine(&d, Dialect::Grbl, Units::Metric, false, &c.opts)));
        }
        v
    }

    #[test]
    fn golden_examples() {'''
s=s.replace('''
    #[test]
    fn golden_examples() {''',add,1)
open(p,'w').write(s)
PY

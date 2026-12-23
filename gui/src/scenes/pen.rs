//! `PATIOCNC_PATH=x1,y1,hx1,hy1,x2,y2,...`: the Path tool mid-drawing, for screenshots. A node per four numbers in mm, its point
//! and its outgoing handle (a handle on its point is a corner); the last node's handle is shown as being dragged. Anything
//! else (no group, a count not a multiple of four, a value that is not a finite number) sets nothing. `…;mx,my` after the
//! nodes: the next segment is an arc (O) whose through-point is placed at (mx, my), and no handle is being dragged (with
//! `PATIOCNC_POINTER_MM` at its end, the arc shows mid-drawing).
use crate::app::{App, Mode, PenDrag};
use patiocnc_core::curve::pen::Node;

/// The nodes `v` names, if it names some.
fn nodes(v: &str) -> Option<Vec<Node>> {
    let n: Vec<f64> = v
        .split(',')
        .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    (!n.is_empty() && n.len().is_multiple_of(4)).then(|| {
        n.chunks_exact(4)
            .map(|c| Node::smooth([c[0], c[1]], [c[2], c[3]]))
            .collect()
    })
}

/// The arc's through-point after `;`, if `v` names one (two finite numbers).
fn via(v: &str) -> Option<Option<[f64; 2]>> {
    let Some((_, m)) = v.split_once(';') else {
        return Some(None);
    };
    let n: Vec<f64> = m
        .split(',')
        .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()?;
    (n.len() == 2).then(|| Some([n[0], n[1]]))
}

impl App {
    /// Sets the Path tool up with the nodes `v` names.
    pub(super) fn apply_path_scene(&mut self, v: &str) {
        let (Some(nodes), Some(via)) = (nodes(v.split(';').next().unwrap_or(v)), via(v)) else {
            return;
        };
        self.choose_tool(Mode::Path);
        self.canvas.pen.drag = via.is_none().then_some(PenDrag {
            node: nodes.len() - 1,
            close: false,
            was: None,
        });
        self.canvas.pen.arc = via.is_some();
        self.canvas.pen.via = via;
        self.canvas.pen.nodes = nodes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_scene_reads_groups_of_four_finite_numbers() {
        let n = nodes("0,0,0,0, 10,5,15,5").expect("two nodes");
        assert_eq!(
            n,
            vec![
                Node::corner([0.0, 0.0]),
                Node::smooth([10.0, 5.0], [15.0, 5.0])
            ]
        );
        for bad in ["", "1,2,3", "1,2,3,x", "1,2,3,inf"] {
            assert_eq!(nodes(bad), None, "{bad}");
        }
        assert_eq!(via("0,0,0,0"), Some(None));
        assert_eq!(via("0,0,0,0;5,6"), Some(Some([5.0, 6.0])));
        for bad in ["0,0,0,0;5", "0,0,0,0;5,x", "0,0,0,0;1,2,3"] {
            assert_eq!(via(bad), None, "{bad}");
        }
    }
}

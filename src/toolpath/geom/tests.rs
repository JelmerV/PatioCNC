use super::*;

mod kernel_eval;
mod reference;

/// A 40 mm square, counter-clockwise, in µm.
fn square() -> Vec<Path> {
    vec![vec![[0, 0], [40_000, 0], [40_000, 40_000], [0, 40_000]]]
}

/// Distance (mm) from a point in µm to the square's boundary, outside the square.
fn to_square(p: [f64; 2]) -> f64 {
    let dx = (-p[0]).max(p[0] - 40_000.0).max(0.0);
    let dy = (-p[1]).max(p[1] - 40_000.0).max(0.0);
    dx.hypot(dy) / S
}

/// The largest distance (mm) of an outside offset by `d` mm from the true one: vertices and chord midpoints.
fn worst(k: Kernel, d: f64) -> f64 {
    let o = k.off(&square(), d * S);
    assert_eq!(o.len(), 1, "one ring");
    let r = &o[0];
    let mut w = 0.0_f64;
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        for f in [0.0, 0.5] {
            let q = [
                a[0] as f64 + (b[0] - a[0]) as f64 * f,
                a[1] as f64 + (b[1] - a[1]) as f64 * f,
            ];
            w = w.max((to_square(q) - d).abs());
        }
    }
    w
}

#[test]
fn legacy_kernel_is_the_old_offset() {
    let k = Kernel::of(None);
    assert_eq!(
        k,
        Kernel {
            join: S * 0.01,
            thin: S * 0.02
        }
    );
    assert_eq!(
        k.off(&square(), 3.0 * S),
        clean_paths(&off_raw(&square(), 3.0 * S))
    );
    assert_eq!(k.off_raw(&square(), -3.0 * S), off_raw(&square(), -3.0 * S));
    assert_eq!(
        k.clean(&off_raw(&square(), 3.0 * S)),
        clean_paths(&off_raw(&square(), 3.0 * S))
    );
}

#[test]
fn native_kernel_stays_within_its_share() {
    // The kernel share of the default job accuracy (0.02 mm in four shares).
    let share = 0.005;
    let w = worst(Kernel::of(Some(share)), 3.0);
    assert!(w <= share, "native offset off by {w:.6} mm, share {share}");
    // The legacy kernel misses that share on the same rounded corners: the test discriminates.
    let legacy = worst(Kernel::of(None), 3.0);
    assert!(legacy > share, "legacy offset off by only {legacy:.6} mm");
}

#[test]
fn native_kernel_is_never_finer_than_the_lean_tolerance() {
    let k = Kernel::of(Some(0.0));
    assert_eq!(
        k,
        Kernel {
            join: LEAN_TOL,
            thin: LEAN_TOL
        }
    );
    let k = Kernel::of(Some(0.005));
    let half = S * (0.005 - crate::curve::QUANT_ERR_MM) / 2.0;
    assert!((k.join - half).abs() < 1e-9 && (k.thin - half).abs() < 1e-9);
}

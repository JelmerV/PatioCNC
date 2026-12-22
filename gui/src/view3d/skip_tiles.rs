//! The highest surface in every tile of the height grid, so a ray over a pocket crosses the open space above its floor a tile at a
//! time instead of half a cell at a time. Close up a cell covers many pixels and the shader cannot take longer steps by itself:
//! without the tiles the preview gets slower the further one zooms in.
use patiocnc_core::sim::Sim;

/// Grid cells along a side of a tile (`TILE` in the shader is made from it).
pub(super) const TILE: usize = 16;

/// How many tiles a grid of `n` points has.
pub(super) fn count(n: (usize, usize)) -> (usize, usize) {
    (n.0.div_ceil(TILE), n.1.div_ceil(TILE))
}

/// The tiles (`[tx0, ty0, tx1, ty1]`, inclusive) whose height depends on the grid points in `rect`, and the highest surface in each,
/// row by row. A tile's surface is interpolated between its points and the first row and column of the next tiles, so those count
/// for it too.
pub(super) fn heights(sim: &Sim, rect: [usize; 4]) -> ([usize; 4], Vec<f32>) {
    let first = |i: usize| i.saturating_sub(1) / TILE;
    let tiles = [
        first(rect[0]),
        first(rect[1]),
        rect[2] / TILE,
        rect[3] / TILE,
    ];
    let mut out = Vec::with_capacity((tiles[2] + 1 - tiles[0]) * (tiles[3] + 1 - tiles[1]));
    for ty in tiles[1]..=tiles[3] {
        let rows = ty * TILE..=((ty + 1) * TILE).min(sim.ny - 1);
        for tx in tiles[0]..=tiles[2] {
            let (x0, x1) = (tx * TILE, ((tx + 1) * TILE).min(sim.nx - 1));
            out.push(
                rows.clone()
                    .flat_map(|iy| &sim.z[iy * sim.nx + x0..=iy * sim.nx + x1])
                    .fold(f32::NEG_INFINITY, |m, &z| m.max(z)),
            );
        }
    }
    (tiles, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim() -> Sim {
        let mut data = crate::perf::busy_project(1).doc.data().clone();
        (data.stock.w, data.stock.h) = (60.0, 40.0);
        let mut sim = Sim::new(&data, 4_000);
        // heights that differ everywhere, with a place that is higher than all around it on a tile's first row and column
        for (i, z) in sim.z.iter_mut().enumerate() {
            *z = -1.0 - ((i * 7919) % 1000) as f32 / 1000.0;
        }
        let n = sim.nx;
        sim.z[TILE * n + TILE] = -0.5;
        sim
    }

    /// Nowhere on a tile does the interpolated surface stand above the tile's height: a ray above that hits nothing there.
    #[test]
    fn a_tile_is_as_high_as_every_point_its_surface_is_made_from() {
        let s = sim();
        let n = count((s.nx, s.ny));
        assert!(n.0 > 2 && n.1 > 2, "a grid of several tiles: {n:?}");
        let (r, z) = heights(&s, [0, 0, s.nx - 1, s.ny - 1]);
        assert_eq!((r, z.len()), ([0, 0, n.0 - 1, n.1 - 1], n.0 * n.1));
        for iy in 0..s.ny - 1 {
            for ix in 0..s.nx - 1 {
                let top = z[iy / TILE * n.0 + ix / TILE];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    assert!(s.at(ix + dx, iy + dy) <= top, "cell {ix}, {iy}");
                }
            }
        }
        for t in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            assert_eq!(z[t.1 * n.0 + t.0], -0.5, "the high corner is in tile {t:?}");
        }
    }

    /// After a change, the tiles made for the changed points alone bring the old tiles up to date with the whole grid.
    #[test]
    fn a_changed_part_updates_every_tile_it_reaches() {
        let mut s = sim();
        let n = count((s.nx, s.ny));
        let whole = [0, 0, s.nx - 1, s.ny - 1];
        for rect in [
            [TILE, TILE, TILE, TILE],
            [TILE - 1, 3, TILE + 1, 2 * TILE],
            [s.nx - 1, s.ny - 1, s.nx - 1, s.ny - 1],
        ] {
            let (_, mut kept) = heights(&s, whole);
            for iy in rect[1]..=rect[3] {
                for ix in rect[0]..=rect[2] {
                    s.z[iy * s.nx + ix] = -5.0;
                }
            }
            let (r, part) = heights(&s, rect);
            let mut part = part.into_iter();
            for ty in r[1]..=r[3] {
                for tx in r[0]..=r[2] {
                    kept[ty * n.0 + tx] = part.next().unwrap();
                }
            }
            assert_eq!(kept, heights(&s, whole).1, "after {rect:?}");
        }
    }
}

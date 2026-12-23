// The clamp rack generator of the website (website/gallery/clamp-rack/). Run: node --test tests/clamp-rack.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { clampBoxes, frames, place } from '../website/gallery/clamp-rack/assembly.mjs';
import { files, sheets } from '../website/gallery/clamp-rack/files.mjs';
import { STEPS } from '../website/gallery/clamp-rack/project.mjs';
import { cuts, DEFAULTS, HOW, lay, plays, rack, WEDGE } from '../website/gallery/clamp-rack/rack.mjs';

const example = new URL('../website/gallery/clamp-rack/example/', import.meta.url);
const near = (a, b, what, by = 0.01) => assert.ok(Math.abs(a - b) <= by, `${what}: ${a}, not ${b}`);
const c = (count, type, length, at) => ({ count, type, length, place: at });

test('the published example is what the generator writes', () => {
  const made = files(rack()).filter(([name]) => name.endsWith('.patio'));
  assert.deepEqual(readdirSync(example).sort(), made.map(([name]) => name));
  for (const [name, text] of made) assert.equal(text, readFileSync(new URL(name, example), 'utf8'), name);
});

test('the page lists the assembly steps of the example', () => {
  const page = readFileSync(new URL('../website/gallery/clamp-rack.html', import.meta.url), 'utf8');
  for (const step of STEPS(rack())) assert.ok(page.includes(`<li>${step}</li>`), step);
});

const RACKS = {
  example: {},
  small: { width: 500, clamps: [c(6, 'f', 300, 'front 1')], casters: 0 },
  'one-handed only, three rows a side': { width: 700, clamps: ['front 1', 'front 2', 'front 3', 'back 1', 'back 2', 'back 3'].map(p => c(8, 'hand', 150, p)) },
  'thin sheet, small cutter': { thick: 15, cutter: 4, width: 800, clamps: [c(10, 'light', 400, 'front 1'), c(8, 'light', 250, 'front 2'), c(9, 'hand', 300, 'back 1')] },
  'thick sheet, big cutter, no play': { thick: 21, cutter: 8, play: 0, width: 900, clamps: [c(9, 'parallel', 800, 'front 1'), c(9, 'parallel', 600, 'back 1')] },
  'own sizes': { width: 1200, sheetL: 2440, sheetW: 1220, casters: 125, types: { f: { barW: 30, barT: 8, space: 70 }, hand: { behind: 60, tail: 230 } }, clamps: [c(12, 'f', 1000, 'back 1'), c(8, 'hand', 300, 'front 1'), c(8, 'f', 200, 'front 2'), c(3, 'light', 120, 'front 2')] },
  'one clamp': { clamps: [c(1, 'light', 200, 'back 3')] },
};
const each = f => { for (const [what, given] of Object.entries(RACKS)) f(rack(given), what); };

const bounds = pts => pts[0].map((_, i) => [Math.min(...pts.map(p => p[i])), Math.max(...pts.map(p => p[i]))]);
/** Boxes [[x1, x2], [y1, y2], [z1, z2]] share space, more than touching. */
const hit = (a, b, by = 0.05) => a.every(([lo, hi], i) => lo < b[i][1] - by && b[i][0] < hi - by);
const inside = (pts, [x, y]) => { let odd = false; pts.forEach(([x1, y1], i) => { const [x2, y2] = pts.at(i - 1); if ((y1 > y) !== (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1) odd = !odd; }); return odd; };

test('every tenon goes through an opening of the ends that is its size and the play', () => {
  each((b, what) => {
    const F = frames(b), t = b.t, p = b.o.play, W = b.o.width;
    for (const id of ['end-left', 'end-right']) {
      const end = b.parts.find(q => q.id === id), x = id === 'end-left' ? -t / 2 : W + t / 2, used = new Set();
      const holes = end.mortises.slice(0, -1).map(l => bounds(l.map(([a, z]) => place(F[id], a, z, 0))));
      for (const part of b.parts.filter(q => /^(comb|rail|floor)/.test(q.id))) {
        // the outline where it crosses the middle of the end, as intervals along the other side of the part
        const f = F[part.id], a = (x - f.o[0]) / f.u[0], ys = [];
        part.outline.forEach(([x1, y1], i) => { const [x2, y2] = part.outline.at(i - 1); if ((x1 > a) !== (x2 > a)) ys.push(y1 + (y2 - y1) * (a - x1) / (x2 - x1)); });
        ys.sort((m, n) => m - n);
        assert.ok(ys.length >= 2 && ys.length % 2 === 0, `${what}: ${part.name} reaches ${id}`);
        for (let i = 0; i < ys.length; i += 2) {
          const [, y, z] = bounds([place(f, a, ys[i], 0), place(f, a, ys[i + 1], 1)]);
          // a dogbone makes the opening a little larger at its corners, so compare the straight walls: the middle of the hole and its clear size
          const k = holes.findIndex(h => Math.abs((h[1][0] + h[1][1] - y[0] - y[1]) / 2) < 0.02 && Math.abs((h[2][0] + h[2][1] - z[0] - z[1]) / 2) < 0.02);
          assert.ok(k >= 0 && !used.has(k), `${what}: no opening in ${id} for ${part.name} at ${y}, ${z}`);
          used.add(k);
          const loop = end.mortises[k], back = q => { const g = F[id]; return [(q[0] - g.o[1]) / g.u[1], q[1] - g.o[2]]; };
          const c0 = [(y[0] + y[1]) / 2, (z[0] + z[1]) / 2], hy = (y[1] - y[0] + p) / 2, hz = (z[1] - z[0] + p) / 2;
          for (const [dy, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, 1], [1, -1], [-1, -1]]) {
            assert.ok(inside(loop, back([c0[0] + dy * (hy - 0.02), c0[1] + dz * (hz - 0.02)])), `${what}: the opening for ${part.name} is too small`);
            if (!dy || !dz) assert.ok(!inside(loop, back([c0[0] + dy * (hy + 0.02), c0[1] + dz * (hz + 0.02)])), `${what}: the opening for ${part.name} is too large`);
          }
        }
      }
      assert.equal(used.size, holes.length, `${what}: openings of ${id} without a tenon`);
    }
  });
});

test('the tabs of a rail meet the openings of its comb', () => {
  each((b, what) => {
    const F = frames(b), p = b.o.play;
    for (const r of b.rows) {
      const id = r.place.replace(' ', '-'), rail = b.parts.find(q => q.id === `rail-${id}`), comb = b.parts.find(q => q.id === `comb-${id}`), xs = rail.outline.map(([x]) => x);
      assert.equal(comb.mortises.length, r.tabs.length);
      near(Math.max(...rail.outline.map(q => q[1])), HOW.RAIL + b.t, `${what}: the tabs end level with the comb`);
      r.tabs.forEach((x, i) => {
        assert.ok(xs.some(v => Math.abs(v - (x - HOW.TAB / 2)) < 0.01) && xs.some(v => Math.abs(v - (x + HOW.TAB / 2)) < 0.01), what);
        const [w, , ] = bounds(comb.mortises[i]), a = place(F[`rail-${id}`], x, HOW.RAIL, 0.5), m = place(F[`comb-${id}`], (w[0] + w[1]) / 2, r.rail + b.t / 2, 1);
        for (const k of [0, 1, 2]) near(a[k], m[k], `${what}: tab ${i} of ${r.place}`);
        for (const s of comb.slots) assert.ok(Math.max(...s.map(q => q[1])) < r.rail - p / 2 - 15, `${what}: wood between the slots and the rail`);
      });
    }
  });
});

test('wedges pull: they press on the end and on the far side of their hole', () => {
  each((b, what) => {
    const F = frames(b), W = b.o.width, holes = b.parts.flatMap(q => /^(rail|floor)/.test(q.id) ? q.mortises.map(l => bounds(l.map(([x, y]) => place(F[q.id], x, y, 0)))) : []);
    const wedges = b.parts.filter(q => q.id.startsWith('wedge') && F[q.id]);
    assert.equal(wedges.length, holes.length);
    for (const q of wedges) {
      const f = F[q.id], at = place(f, WEDGE.thin + WEDGE.slope * WEDGE.at, WEDGE.at, 0.5), flat = place(f, 0, WEDGE.at, 0.5), out = f.u[0];
      near(flat[0], out > 0 ? W + b.t : -b.t, `${what}: its straight side on the end`);
      const hole = holes.find(h => (h[0][0] + h[0][1] > W) === (out > 0) && [1, 2].every(k => h[k][1] - h[k][0] < 0.01 ? Math.abs(h[k][0] - at[k]) < 0.01 : h[k][0] < at[k] && at[k] < h[k][1]));
      assert.ok(hole, `${what}: ${q.id} has no hole`);
      const [inner, outer] = out > 0 ? hole[0] : [-hole[0][1], -hole[0][0]], edge = out > 0 ? W + b.t : b.t, k = b.o.cutter * 0.16 + 0.02;
      assert.ok(inner < edge - 2 && outer - (Math.abs(at[0]) - 0) < k && outer > Math.abs(at[0]) - 0.01, `${what}: ${q.id}`);
    }
    // two wedges point at each other in the middle of the rack: they stay apart, even driven 15 mm deeper
    const mid = wedges.map(q => bounds(q.outline.flatMap(([x, y]) => [place(F[q.id], x, y, 0), place(F[q.id], x, y, 1)])));
    mid.forEach((m, i) => mid.slice(i + 1).forEach(n => assert.ok(!hit(m, [n[0], [n[1][0] - 15, n[1][1] + 15], n[2]]), `${what}: two wedges meet`)));
  });
});

test('no clamp touches the wood, another clamp or the floor board', () => {
  each((b, what) => {
    const F = frames(b), t = b.t, W = b.o.width, wood = [{ name: 'floor', at: [[0, W], [-b.deckHalf, b.deckHalf], [b.floor, b.deck + 20]] }], all = [];
    for (const r of b.rows) {
      wood.push({ name: `rail ${r.place}`, at: bounds([place(F[`rail-${r.place.replace(' ', '-')}`], 0, 0, 0), place(F[`rail-${r.place.replace(' ', '-')}`], W, HOW.RAIL, 1)]) });
      wood.push({ name: `comb ${r.place}`, row: r, at: bounds([[0, r.side * r.front, r.z - t], [W, r.side * (r.front - r.depth), r.z]]) });
      r.slots.forEach((s, i) => clampBoxes(b, s).forEach(([x1, x2, d1, d2, z1, z2, kind]) => {
        const x = r.side < 0 ? [x1, x2] : [W - x2, W - x1], y = [r.side * (r.front - d1), r.side * (r.front - d2)].sort((m, n) => m - n);
        all.push({ name: `${s.type.name} ${i + 1} in ${r.place}`, row: r, bar: z1 < 0 && z2 > 0, kind, at: [x, y, [r.z + z1, r.z + z2]] });
      }));
      for (const s of r.slots) { // the bar has play in its slot, and the jaw rests on both fingers
        assert.ok(s.w >= s.type.barT + 3 && s.d >= s.type.barW + 4 && s.w >= b.o.cutter * 1.25, what);
      }
    }
    for (const q of all) {
      assert.ok(q.at[0][0] > 3 && q.at[0][1] < W - 3, `${what}: ${q.name} touches an end`);
      for (const w of wood) if (!(q.bar && w.row === q.row)) assert.ok(!hit(q.at, w.at), `${what}: ${q.name} (${q.kind}) touches ${w.name}`);
    }
    all.forEach((p, i) => { for (const q of all.slice(i + 1)) if (p.name !== q.name) assert.ok(!hit(p.at, q.at), `${what}: ${p.name} (${p.kind}) touches ${q.name} (${q.kind})`); });
  });
});

test('a clamp can be lifted out under the row above, and the longest ends above the floor board', () => {
  each((b, what) => {
    for (const side of [-1, 1]) b.rows.filter(r => r.side === side).forEach((r, i, all) => {
      const low = Math.min(...r.slots.map(s => r.z - s.length - s.type.tail)), next = all[i + 1];
      assert.ok(low >= (next ? next.z + Math.max(...next.slots.map(s => s.type.head)) + 30 : b.deck + 29.9), `${what}: under ${r.place}`);
    });
  });
});

test('one side full and the other empty, it still leans 10 degrees before it tips', () => {
  each((b, what) => {
    const foot = b.casterAt ? b.casterAt[1] - 30 : b.base / 2 - 10;
    for (const side of [-1, 1]) {
      // its own sum: the wood without its true shape, low estimates for what helps
      let m = b.kg.wood * 0.95, my = 0, mz = m * b.high * 0.4;
      for (const r of b.rows.filter(r => r.side === side)) for (const s of r.slots) { m += s.kg; my += s.kg * (r.front - HOW.FRONT); mz += s.kg * (r.z - s.drop * 0.25); }
      const lean = Math.atan2(foot - my / m, mz / m) * 180 / Math.PI;
      assert.ok(lean > 9, `${what}: ${lean} degrees on side ${side}`);
    }
    assert.ok(b.tilt >= 10, what);
  });
});

test('with the clamps at one end of the rows it leans 10 degrees too, or it is refused', () => {
  each((b, what) => {
    const foot = b.casterAt ? b.o.width / 2 - b.casterAt[0] - 30 : b.o.width / 2;
    for (const end of [-1, 1]) {
      let m = b.kg.wood * 0.95, mx = 0, mz = m * b.high * 0.4;
      for (const r of b.rows) for (const s of r.slots) {
        const x = end * ((r.side < 0 ? s.x : b.o.width - s.x) - b.o.width / 2);
        if (x >= 0) { m += s.kg; mx += s.kg * x; mz += s.kg * (r.z - s.drop * 0.25); }
      }
      const lean = Math.atan2(foot - mx / m, mz / m) * 180 / Math.PI;
      assert.ok(lean > 9, `${what}: ${lean} degrees at end ${end}`);
    }
    assert.ok(b.lean >= 10, what);
  });
  // narrow and high: the casters stand too close together, the feet of the ends do not
  const high = { width: 500, clamps: [c(7, 'parallel', 1000, 'front 1'), c(7, 'parallel', 1000, 'back 1')] };
  assert.throws(() => rack(high), /tip over sideways.*make it wider, or leave out the casters/);
  assert.ok(rack({ ...high, casters: 0 }).lean >= 10);
  assert.ok(rack({ ...high, width: 900 }).lean >= 10);
});

test('every part lies on a sheet once, clear of the edge and of its neighbours', () => {
  each((b, what) => {
    const placed = b.sheets.flatMap(s => s.placed.map(q => q.part.id));
    assert.deepEqual([...placed].sort(), b.parts.map(p => p.id).sort(), what);
    for (const s of sheets(b)) {
      const loops = s.placed.map(q => ({ name: q.part.id, pts: lay(q, q.part.outline) })), far = 3 * b.o.cutter;
      for (const { name, pts } of loops) for (const [x, y] of pts) assert.ok(x > 14 && y > 14 && x < s.w - 14 && y < s.h - 14, `${what}: ${name} on ${s.name}`);
      loops.forEach((p, i) => { for (const q of loops.slice(i + 1)) {
        const [a, c2] = [bounds(p.pts), bounds(q.pts)];
        if (!hit([[a[0][0] - far, a[0][1] + far], [a[1][0] - far, a[1][1] + far]], c2, 0)) continue;
        // their rectangles meet (the two ends, head to tail): measure from corner to side
        const dist = (o, l) => Math.min(...o.pts.flatMap(([x, y]) => l.pts.map(([x1, y1], k) => { const [x2, y2] = l.pts.at(k - 1), dx = x2 - x1, dy = y2 - y1, u = Math.min(1, Math.max(0, ((x - x1) * dx + (y - y1) * dy) / (dx * dx + dy * dy || 1))); return Math.hypot(x1 + u * dx - x, y1 + u * dy - y); })));
        assert.ok(!inside(q.pts, p.pts[0]) && !inside(p.pts, q.pts[0]) && Math.min(dist(p, q), dist(q, p)) > far, `${what}: ${p.name} and ${q.name} on ${s.name}`);
      } });
      const last = cuts(s).at(-1);
      assert.ok(last.type === 'outside' && last.tabs && last.loops.every(l => l.hold.length >= 2), `${what}: the parts come loose last, held by tabs`);
    }
  });
});

test('the openings of the ends stay clear of the joints and the edges', () => {
  const apart = (l, m) => Math.min(...l.flatMap(p => m.map(q => Math.hypot(p[0] - q[0], p[1] - q[1]))));
  each((b, what) => {
    for (const e of b.parts.slice(0, 2)) e.mortises.forEach((m, i) => { for (const l of e.mortises.slice(i + 1)) assert.ok(apart(m, l) > 10, `${what}: two joints in the ${e.name}`); });
    for (const e of b.parts.slice(0, 2)) for (const [i, w] of e.windows.entries()) {
      const others = [...e.mortises, ...e.windows.filter((_, k) => k !== i)];
      for (const p of w) { for (const l of others) assert.ok(Math.min(...l.map(q => Math.hypot(q[0] - p[0], q[1] - p[1]))) > 12, `${what}: ${e.name}`); assert.ok(inside(e.outline, p), what); }
    }
  });
});

test('the fit test tries what the rack uses', () => {
  for (const play of [0, 0.1, 0.3, 0.65, 0.8]) {
    assert.ok(plays(play).includes(play), String(play));
    for (const p of plays(play)) assert.equal(rack({ play: p }).o.play, p);
  }
  each((b, what) => { assert.equal(b.fit.placed[0].part.mortises.length, 3, what); assert.deepEqual(b.fit.used.map(k => k.id), Object.keys(b.o.types).filter(k => b.o.clamps.some(q => q.type === k)), what); });
});

test('nonsense is refused with a reason', () => {
  assert.throws(() => rack({ clamps: [] }), /at least one/);
  assert.throws(() => rack({ clamps: [c(30, 'parallel', 600, 'front 1')] }), /Front 1 needs 1820 mm/);
  assert.throws(() => rack({ clamps: [c(4, 'f', 1500, 'front 1'), c(4, 'f', 400, 'front 2')] }), /too high/);
  assert.throws(() => rack({ clamps: [c(4, 'pipe', 600, 'front 1')] }), /no kind of clamp/);
  assert.throws(() => rack({ clamps: [c(4, 'f', 600, 'top')] }), /no row/);
  assert.throws(() => rack({ clamps: [c(2.5, 'f', 600, 'front 1')] }), /1 to 40/);
  assert.throws(() => rack({ sheetL: 1300, sheetW: 900 }), /do not fit/);
  assert.throws(() => rack({ casters: 40 }), /casters/);
  assert.throws(() => rack({ types: { hand: { space: 28, barT: 15 } }, clamps: [c(34, 'hand', 300, 'front 1')] }), /fingers/);
  // what the page gets for an emptied field: never a rack of the example's size
  for (const k of Object.keys(DEFAULTS)) assert.throws(() => rack({ [k]: '' }), /between/, k);
  assert.throws(() => rack({ clamps: [c('', 'f', 600, 'front 1')] }), /1 to 40/);
  assert.equal(rack({ thick: '17,6' }).o.thick, 17.6);
});

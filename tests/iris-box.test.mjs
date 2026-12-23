// The iris box generator of the website (website/gallery/iris-box/). Run: node --test tests/iris-box.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { box, DEFAULTS, plays, turn } from '../website/gallery/iris-box/box.mjs';
import { files } from '../website/gallery/iris-box/files.mjs';
import { STEPS } from '../website/gallery/iris-box/project.mjs';
import { zip } from '../website/gallery/iris-box/zip.mjs';

const example = new URL('../website/gallery/iris-box/example/', import.meta.url);

test('the published example is what the generator writes', () => {
  const made = files(box()).filter(([name]) => name.endsWith('.patio'));
  assert.deepEqual(readdirSync(example).sort(), made.map(([name]) => name));
  for (const [name, text] of made) assert.equal(text, readFileSync(new URL(name, example), 'utf8'), name);
});

test('the page lists the assembly steps of the example', () => {
  const page = readFileSync(new URL('../website/gallery/iris-box.html', import.meta.url), 'utf8');
  for (const step of STEPS(box())) assert.ok(page.includes(`<li>${step}</li>`), step);
});

/** The gap between two convex outlines (below zero: they overlap), as the best separating line along one of their sides sees it. */
function gap(a, b) {
  let best = -Infinity;
  for (const [p, q] of [[a, b], [b, a]]) {
    p.forEach(([x1, y1], i) => {
      const [x2, y2] = p[(i + 1) % p.length], len = Math.hypot(x2 - x1, y2 - y1);
      if (len < 1e-6) return;
      const nx = (y2 - y1) / len, ny = (x1 - x2) / len, side = (x, y) => (x - x1) * nx + (y - y1) * ny;
      const own = p.map(([x, y]) => side(x, y)), other = q.map(([x, y]) => side(x, y));
      best = Math.max(best, Math.min(...other) - Math.max(...own), Math.min(...own) - Math.max(...other));
    });
  }
  return best;
}

const SIZES = [50, 64, 80, 110, 160].flatMap(opening => [6, 8, 10].flatMap(blades => [3.5, 4, 6].map(pin => ({ opening, blades, pin }))));

test('nothing collides from closed to open, and every pin and runner stays guided', () => {
  for (const o of SIZES) {
    const b = box(o), what = JSON.stringify(o), far = pts => Math.max(...pts.map(([x, y]) => Math.hypot(x, y)));
    for (let k = 0; k <= 10; k++) {
      const s = b.travel * k / 10, blade = turn(b.blade, 0, s), runner = b.runnerAt(s);
      for (let i = 1; i < b.n; i++) {
        const a = 2 * Math.PI * i / b.n;
        const seam = gap(blade, turn(blade, a));
        assert.ok(seam > 0.19, `${what} at ${k}: blades 0 and ${i} are ${seam} apart`);
        assert.ok(gap(runner, turn(runner, a)) > 1, `${what} at ${k}: runners 0 and ${i}`);
      }
      assert.ok(far(blade) < b.cavity - 0.5, `${what} at ${k}: a blade reaches the wall`);
      assert.ok(gap(runner, turn(b.blade, 0, s)) < -b.runner.w, `${what}: the runner is under its blade`);
      // the groove is as wide as the runner and its play, all along the way
      const xs = b.groove.map(p => p[0]), rx = runner.map(p => p[0]);
      assert.ok(Math.min(...rx) > Math.min(...xs) && Math.max(...rx) < Math.max(...xs), `${what} at ${k}: the runner leaves its groove`);
      // the pin, seen from the turned ring, stays on the middle line of its slot
      const [[px, py]] = turn([[b.x0 + s, b.y0]], b.angle(s) - Math.atan2(b.y0, b.x0));
      const [r1, r2] = [Math.min, Math.max].map(f => f(...turn(b.pinSlot, -Math.atan2(b.y0, b.x0)).map(p => p[0])));
      assert.ok(Math.abs(py) < 1e-9 && px - b.options.pin / 2 > r1 && px + b.options.pin / 2 < r2, `${what} at ${k}: the pin leaves its slot`);
    }
  }
});

test('closed the blades cover the opening, open they leave it free', () => {
  for (const o of SIZES) {
    const b = box(o), what = JSON.stringify(o), inside = (pts, x, y) => {
      let hit = false;
      pts.forEach(([x1, y1], i) => { const [x2, y2] = pts.at(i - 1); if ((y1 > y) !== (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1) hit = !hit; });
      return hit;
    };
    // in the middle of every wedge, out to beyond the edge of the opening, and close to its two sides
    for (const [at, r] of [[0, 1], [0, b.ro + 2], [0.93, b.ro + 2], [-0.93, b.ro + 2]]) {
      const a = Math.PI / 2 + at * b.half;
      assert.ok(inside(b.blade, r * Math.cos(a), r * Math.sin(a)), `${what}: a hole in the closed lid`);
    }
    const free = Math.min(...turn(b.blade, 0, b.travel).map(([x, y], i, all) => {
      const [x2, y2] = all[(i + 1) % all.length], dx = x2 - x, dy = y2 - y, t = Math.min(1, Math.max(0, -(x * dx + y * dy) / (dx * dx + dy * dy || 1)));
      return Math.hypot(x + t * dx, y + t * dy);
    }));
    assert.ok(free >= b.inner, `${what}: open, a blade still shows (${free})`);
  }
});

test('the parts stack: heights and depths agree', () => {
  for (const o of [{}, { thin: 5.7, thick: 17.6 }, { thin: 4, ring: 10, thick: 15 }, { thin: 7, thick: 20 }]) {
    const b = box(o), { z, options } = b;
    assert.ok(Math.abs(z.recess - options.thin - z.float - z.lip) < 1e-9);
    assert.ok(z.groove > z.hang && z.floor >= 3);
    assert.ok(options.ring - z.lip - z.float > options.thin, 'the ring stands out above the cover');
    assert.ok(b.pinL < z.hang + options.thin + z.float + options.ring, 'the pins end below the top of the ring');
  }
});

test('every outline stays on its sheet and is a real loop', () => {
  for (const o of SIZES) {
    for (const p of box(o).parts) {
      for (const c of p.cuts.filter(c => !c.points && c.type !== 'pocket')) {
        for (const [x, y] of c.loops.flat()) assert.ok(x > 6 && y > 6 && x < p.w - 6 && y < p.h - 6, `${JSON.stringify(o)}: ${p.name}, ${c.name}`);
      }
    }
  }
});

test('the fit test tries what the box uses', () => {
  const size = (l, k) => Math.max(...l.map(p => p[k])) - Math.min(...l.map(p => p[k])), near = (a, b, what) => assert.ok(Math.abs(a - b) < 0.002, `${what}: ${a}, not ${b}`);
  for (const o of [...SIZES, { play: 0.1 }, { play: 0.8, thin: 4 }]) {
    const b = box(o), what = JSON.stringify(o), cut = name => b.fit.cuts.find(c => c.name === name);
    const { pin, play } = b.options, tries = plays(play);
    assert.ok(tries.length === 3 && tries[0] < tries[1] && tries[1] < tries[2] && tries.includes(play), what);
    // one groove is that of the box, and every groove and slot has its own play
    near(size(cut('Grooves').loops[tries.indexOf(play)], 1), size(b.groove, 1), what);
    assert.equal(cut('Grooves').depth, b.z.groove, what);
    tries.forEach((p, i) => {
      near(size(cut('Grooves').loops[i], 1), b.runner.w + p, what);
      near(size(cut('Pin slots').loops[i], 1), pin + p, what);
    });
    const seat = p => p.cuts.find(c => c.name.startsWith('Seat')), real = seat(b.parts.find(p => p.id === 'blades'));
    near(size(seat(b.fit).loops[0], 0), size(real.loops[0], 1), what); // the blades lie turned on their sheet
    assert.equal(seat(b.fit).depth, real.depth, what);
    const all = ['Grooves', 'Pin slots', 'Cut out the runners', 'Seat for a runner'].flatMap(n => cut(n).loops);
    all.forEach((a, i) => all.slice(i + 1).forEach(c => assert.ok(gap(a, c) > 7, `${what}: two shapes ${gap(a, c)} apart`)));
    for (const [x, y] of all.flat()) assert.ok(x > 6 && y > 6 && x < b.fit.w - 6 && y < b.fit.h - 6, what);
    assert.ok(b.fit.w <= 300 && b.fit.h <= 200, what);
  }
});

test('the box accepts every play the fit test can recommend', () => {
  assert.deepEqual(plays(0.3), [0.15, 0.3, 0.45]);
  assert.deepEqual(plays(0.1), [0.1, 0.25, 0.4]);
  assert.deepEqual(plays(0.8), [0.5, 0.65, 0.8]);
  for (let i = 10; i <= 80; i++) {
    const tries = plays(i / 100);
    assert.ok(tries.includes(i / 100), `${i / 100}: ${tries}`);
    for (const play of tries) assert.equal(box({ play }).options.play, play);
  }
});

test('nonsense is refused with a reason', () => {
  assert.throws(() => box({ opening: 20 }), /between 50 and 160/);
  assert.throws(() => box({ opening: 'x' }), /between/);
  assert.throws(() => box({ blades: 7 }), /6, 8 or 10/);
  // what the page gets for an emptied field, or for "5,8" typed where the browser wants a point: never a box of the example's size
  for (const k of Object.keys(DEFAULTS)) assert.throws(() => box({ [k]: '' }), /between|Choose/, k);
  assert.throws(() => box({ thick: 15, thin: 8 }), /under the grooves/);
  assert.equal(box({ thin: '5,8' }).options.thin, 5.8);
});

test('the ZIP holds the files', () => {
  const data = zip([['a.txt', 'hé'], ['b/c.txt', '']]), v = new DataView(data.buffer), end = data.length - 22;
  assert.equal(v.getUint32(end, true), 0x06054b50);
  assert.equal(v.getUint16(end + 10, true), 2);
  assert.equal(v.getUint32(v.getUint32(end + 16, true), true), 0x02014b50);
  assert.equal(v.getUint32(14, true), 0xf658dc4b); // CRC-32 of "hé" in UTF-8
});

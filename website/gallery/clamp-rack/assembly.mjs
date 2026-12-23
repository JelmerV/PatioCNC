// The rack put together: where every flat part goes, and what the clamps in it look like. The drawings and the renders use both.
import { HOW, WEDGE } from './rack.mjs';

/** Per part id: a point (a, b) of the flat part at depth c (0 on the face you see on the sheet, 1 on the other) is at o + a*u + b*v + c*n. */
export function frames(b) {
  const { o, t, rows, bottom, floor, deck, base } = b, W = o.width, f = {}, up = [0, 0, 1], wedges = [];
  f['end-left'] = { o: [-t, base / 2, bottom], u: [0, -1, 0], v: up, n: [t, 0, 0] };
  f['end-right'] = { o: [W + t, -base / 2, bottom], u: [0, 1, 0], v: up, n: [-t, 0, 0] };
  f.floor = { o: [0, 0, deck], u: [1, 0, 0], v: [0, 1, 0], n: [0, 0, -t] };
  const both = put => { wedges.push(put(W + t, 1), put(-t, -1)); };
  for (const r of rows) {
    const s = r.side, x = s < 0 ? 0 : W, id = r.place.replace(' ', '-'), face = s * (r.front - r.rail);
    f[`comb-${id}`] = { o: [x, s * r.front, r.z], u: [-s, 0, 0], v: [0, -s, 0], n: [0, 0, -t] };
    f[`rail-${id}`] = { o: [x, face, r.zRail], u: [-s, 0, 0], v: up, n: [0, -s * t, 0] };
    both((x, d) => ({ o: [x, face - s * WEDGE.at, r.zRail + HOW.RAIL / 2 - t / 2], u: [d, 0, 0], v: [0, s, 0], n: [0, 0, t] }));
  }
  for (const y of [-b.deckTenon, b.deckTenon]) both((x, d) => ({ o: [x, y - t / 2, deck - WEDGE.at], u: [d, 0, 0], v: up, n: [0, t, 0] }));
  wedges.forEach((w, i) => { f[`wedge-${i + 1}`] = w; });
  return f;
}

/** A clamp in its slot as boxes [x1, x2, d1, d2, z1, z2, material]: x along the row, d inwards from the front edge of the comb, z up from its
 *  top. Shapes are simplified and only the bar, the throat and the lengths are measures; the rest is for the picture. */
export function clampBoxes(b, s) {
  const { type: k } = s, t = b.t, back = HOW.FRONT + s.d, bar = back - k.barW, tip = bar - k.throat, w = Math.min(k.space * 0.52, 32) / 2, x = s.x;
  const box = (hw, d1, d2, z1, z2, m) => [x - hw, x + hw, d1, d2, z1, z2, m];
  const boxes = [box(k.barT / 2, bar, back, -s.drop, k.head * 0.9, 'steel')], z = -t - 10;
  if (k.id === 'parallel') return [...boxes, box(w, tip, back + 6, 1, k.head, 'black'), box(w, tip, back + 12, z - 48, z, 'black'), box(w * 0.85, bar - 30, bar - 1, z - 165, z - 50, 'red')];
  if (k.id === 'hand') { const y = -t - HOW.RAIL - 12; return [...boxes, box(w, tip, back + 5, 1, k.head, 'green'), box(w, tip, back + 24, y - 34, y, 'green'), box(w * 0.7, back + 24, back + k.behind, y - 60, y - 26, 'black')]; }
  return [...boxes, box(w * 0.7, tip, back + 5, 1, k.head * 0.75, 'iron'), box(w * 0.7, tip, back + 12, z - 24, z, 'iron'),
    box(5, tip + 8, tip + 18, z - 90, z - 24, 'steel'), box(w * 0.85, tip + 13 - w * 0.85, tip + 13 + w * 0.85, z - 90 - k.throat * 0.8, z - 90, 'handle')];
}
export const place = (f, a, b, c) => [0, 1, 2].map(i => f.o[i] + a * f.u[i] + b * f.v[i] + c * f.n[i]);

/** The outline of a comb with its slots: what is left of it after cutting. */
export function combOutline(part) {
  const near = part.slots.map(l => l.filter(p => p[1] > 0.01).reverse()), i = part.outline.findIndex((p, k) => p[1] === 0 && part.outline[(k + 1) % part.outline.length][1] === 0);
  return [...part.outline.slice(0, i + 1), ...near.flatMap(l => [[l[0][0], 0], ...l, [l.at(-1)[0], 0]]), ...part.outline.slice(i + 1)];
}

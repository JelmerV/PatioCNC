// Puts the parts on as few sheets as it can. Every part takes the rectangle around it, except the two ends: they are wedge-shaped, so
// they may also lie side by side, one of them upside down.
import { lay } from './rack.mjs';

const box = pts => { const xs = pts.map(p => p[0]), ys = pts.map(p => p[1]); return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)]; };
/** A block of placed parts, moved so that its lower left corner is at 0, 0. */
function block(placed) {
  const [x1, y1, x2, y2] = box(placed.flatMap(q => lay(q, q.part.outline)));
  return { w: x2 - x1, h: y2 - y1, placed: placed.map(q => ({ ...q, x: q.x - x1, y: q.y - y1 })) };
}
const single = (part, rot) => block([{ part, rot, x: 0, y: 0 }]);
const turned = b => block(b.placed.map(q => { const [[x, y]] = lay({ rot: 1, x: 0, y: 0 }, [[q.x, q.y]]); return { part: q.part, rot: (q.rot + 1) % 4, x, y }; }));

function pair(a, b, gap) {
  const [, , w, h] = box(a.outline), at = z => { // half the width at height z, seen along the straight part of the sloping edge
    const right = a.outline.filter(p => p[0] > w / 2), low = right.reduce((m, p) => p[0] > m[0] ? p : m), up = right.filter(p => p[1] > h * 0.5).reduce((m, p) => p[0] > m[0] ? p : m);
    return low[0] + (up[0] - low[0]) * (z - low[1]) / (up[1] - low[1]) - w / 2;
  };
  const slope = (at(0) - at(h)) / h;
  return block([{ part: a, rot: 0, x: 0, y: 0 }, { part: b, rot: 2, x: at(0) + at(h) + gap * Math.hypot(1, slope) + w, y: h }]);
}

/** One try: every block (a list of its possible ways to lie) goes where it fits tightest; a new sheet when nothing has room. */
function pack(blocks, W, H, gap, sheets) {
  for (const ways of blocks) {
    let best = null;
    const look = (free, i) => { for (const f of free) for (const b of ways) if (b.w <= f[2] - f[0] + 1e-6 && b.h <= f[3] - f[1] + 1e-6) {
      const score = [i, Math.min(f[2] - f[0] - b.w, f[3] - f[1] - b.h), f[0] + f[1]];
      if (!best || score[0] < best.score[0] || (score[0] === best.score[0] && (score[1] < best.score[1] - 1e-6 || (Math.abs(score[1] - best.score[1]) < 1e-6 && score[2] < best.score[2])))) best = { score, b, x: f[0], y: f[1], i };
    } };
    sheets.forEach((s, i) => look(s.free, i));
    if (!best) { sheets.push({ free: [[0, 0, W, H]], placed: [] }); look(sheets.at(-1).free, sheets.length - 1); }
    if (!best) return null;
    const s = sheets[best.i], { b, x, y } = best;
    s.placed.push(...b.placed.map(q => ({ ...q, x: q.x + x, y: q.y + y })));
    const [x2, y2] = [x + b.w + gap, y + b.h + gap], next = [];
    for (const f of s.free) {
      if (x >= f[2] || x2 <= f[0] || y >= f[3] || y2 <= f[1]) { next.push(f); continue; }
      if (x > f[0]) next.push([f[0], f[1], x - gap, f[3]]);
      if (x2 < f[2]) next.push([x2, f[1], f[2], f[3]]);
      if (y > f[1]) next.push([f[0], f[1], f[2], y - gap]);
      if (y2 < f[3]) next.push([f[0], y2, f[2], f[3]]);
    }
    const inside = (a, b) => a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3];
    s.free = next.filter((f, i) => f[2] - f[0] > 5 && f[3] - f[1] > 5 && !next.some((g, j) => i !== j && inside(f, g) && (!inside(g, f) || j < i)));
  }
  return sheets;
}

export function nest(parts, { w, h, margin, gap }) {
  const W = w - 2 * margin, H = h - 2 * margin, [a, b, ...rest] = parts, both = pair(a, b, gap);
  const ways = p => { const one = single(p, 0); return [one, turned(one)]; };
  const small = rest.map(ways), size = { long: x => Math.max(x[0].w, x[0].h), area: x => x[0].w * x[0].h, short: x => Math.min(x[0].w, x[0].h) };
  let best = null;
  for (const big of [[[both, turned(both)]], [ways(a), ways(b)]]) for (const key of Object.values(size)) {
    const got = pack([...big, ...[...small].sort((x, y) => key(y) - key(x))], W, H, gap, []);
    if (!got) continue;
    // fewest sheets, then the largest piece left over on the last one
    const [, , x2, y2] = box(got.at(-1).placed.flatMap(q => lay(q, q.part.outline))), used = Math.min(x2 / W, y2 / H), score = got.length + used;
    if (!best || score < best.score - 1e-9) best = { score, got };
  }
  if (!best) throw new Error(`Some parts do not fit on a sheet of ${w} × ${h} mm: make the rack narrower or use a larger sheet.`);
  return best.got.map(s => s.placed.map(q => ({ ...q, x: Math.round((q.x + margin) * 1000) / 1000, y: Math.round((q.y + margin) * 1000) / 1000 })));
}

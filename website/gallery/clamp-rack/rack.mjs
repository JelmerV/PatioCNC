// The clamp rack: two A-shaped ends with rows of clamps between them, on both sides. All lengths in mm, masses in kg.
//
// A row is a comb (a flat shelf with a slot for every clamp) glued on a rail that stands on edge. The bar of a clamp goes into a slot
// from the front, its fixed jaw rests on the fingers and the rest hangs straight down between the ends, so the sloping legs are never
// in its way. Rails and floor go through the ends and are locked with wedges: no screws, and it comes apart again.
//
// The rack stands in X (along the rows, 0 to `width` between the ends), Y (depth, 0 in the middle, the front at -Y) and Z (up from
// the floor). Parts are drawn flat, as seen from their outer or upper face.
import { nest } from './nest.mjs';

/** What is typical of each kind of clamp. bar: width and thickness of the bar. throat: bar to the end of the jaw. space: from one clamp
 *  to the next. head: how far the fixed jaw stands above the comb. behind: what sticks out at the back of the bar. tail: how much longer
 *  than its capacity a clamp hangs down. kg: mass of a clamp without its bar, and of a metre of bar. */
export const TYPES = {
  parallel: { name: 'Parallel clamp', bar: [29, 9], throat: 95, space: 60, head: 45, behind: 20, tail: 190, kg: [1.55, 2.05] },
  f: { name: 'Heavy F-clamp', bar: [35, 11], throat: 120, space: 52, head: 35, behind: 18, tail: 130, kg: [1.6, 2.2] },
  light: { name: 'Light F-clamp', bar: [20, 5], throat: 60, space: 42, head: 25, behind: 14, tail: 110, kg: [0.4, 0.8] },
  hand: { name: 'One-handed clamp', bar: [19, 6], throat: 80, space: 55, head: 30, behind: 100, tail: 190, kg: [0.6, 0.75] },
};
const TYPE_LIMITS = { barW: [8, 45], barT: [3, 20], space: [28, 120], head: [15, 90], behind: [5, 130], tail: [50, 300] };
const SIZE_NAMES = { barW: 'width of the bar', barT: 'thickness of the bar', space: 'spacing', head: 'fixed jaw', behind: 'part behind the bar', tail: 'extra length' };
/** A name in the middle of a sentence. */
export const lower = s => s[0].toLowerCase() + s.slice(1);
export const PLACES = ['front 1', 'front 2', 'front 3', 'back 1', 'back 2', 'back 3'];

export const DEFAULTS = { width: 1000, thick: 18, sheetL: 2400, sheetW: 1200, casters: 100, cutter: 6, play: 0.3 };
const LIMITS = { width: [500, 1400], thick: [15, 21], sheetL: [1200, 3100], sheetW: [600, 2100], cutter: [4, 8], play: [0, 0.8] };
const NAMES = { width: 'The width', thick: 'The sheet thickness', sheetL: 'The sheet length', sheetW: 'The sheet width', cutter: 'The cutter', play: 'The play' };
export const CLAMPS = [
  { type: 'parallel', length: 1000, count: 8, place: 'front 1' }, { type: 'f', length: 1000, count: 8, place: 'front 1' },
  { type: 'f', length: 500, count: 10, place: 'back 1' }, { type: 'parallel', length: 600, count: 6, place: 'back 1' },
  { type: 'hand', length: 300, count: 10, place: 'back 2' }, { type: 'hand', length: 150, count: 6, place: 'back 2' },
];

// the construction
const FRONT = 40, LAND = 22, BACK = 14; // comb: finger in front of the bar, wood between bar and rail, wood behind the rail
const RAIL = 100, TENON = 60, STUB = 50, OUT = 40; // rail height, its tenon, the comb's tenon, how far a tenon sticks out
const EDGE = 25, RAIL_IN = 48; // comb to the sloping edge of an end; rail to the middle of the rack (room for two wedges)
const LIFT = 35, UNDER = 30, TOP = 105; // room above a jaw to lift it out, under the bars, and from the top comb to the top of an end
export const WEDGE = { l: 90, thin: 12.5, slope: 0.1, at: 35, w: 16 }; // `w` wide at `at` from its thin end, where the tenon presses on it
const MARGIN = 15, SAFE_TILT = 10, HIGHEST = 1750, PLY = 6.5e-7; // PLY: kg per mm3

const r3 = v => Math.round(v * 1000) / 1000;
export const num = (v, d) => v === undefined ? d : v === '' ? NaN : Number(String(v).replace(',', '.'));
const between = (v, [lo, hi], what) => { if (!(v >= lo && v <= hi)) throw new Error(`${what} must be between ${lo} and ${hi} mm.`); return v; };

/** A closed outline from corners [x, y, radius]. Without a radius a corner stays sharp; a negative one makes a dogbone: a round relief
 *  through the corner, on the side that is cut away, so that a square corner of another part fits. */
export function rounded(corners) {
  const n = corners.length, out = [];
  corners.forEach(([x, y, r = 0], i) => {
    if (!r) { out.push([r3(x), r3(y)]); return; }
    if (r < 0) {
      const q = -r / Math.SQRT2, to = ([a, b]) => { const l = Math.hypot(a - x, b - y); return [(a - x) / l, (b - y) / l]; };
      const e = to(corners[(i + n - 1) % n]), f = to(corners[(i + 1) % n]), c = [x + (e[0] + f[0]) * q, y + (e[1] + f[1]) * q];
      const a = Math.atan2(e[1] - f[1], e[0] - f[0]), way = e[0] * f[1] - e[1] * f[0] > 0 ? -1 : 1; // half a circle, from one edge through the corner to the other
      for (let j = 0; j <= 16; j++) out.push([r3(c[0] - r * Math.cos(a + way * Math.PI * j / 16)), r3(c[1] - r * Math.sin(a + way * Math.PI * j / 16))]);
      return;
    }
    const [px, py] = corners[(i + n - 1) % n], [qx, qy] = corners[(i + 1) % n];
    const a = Math.atan2(py - y, px - x), b = Math.atan2(qy - y, qx - x);
    let open = b - a; while (open <= -Math.PI) open += 2 * Math.PI; while (open > Math.PI) open -= 2 * Math.PI;
    const half = Math.abs(open) / 2, d = r / Math.tan(half), mid = a + open / 2, c = r / Math.sin(half);
    const cx = x + c * Math.cos(mid), cy = y + c * Math.sin(mid), sx = x + d * Math.cos(a), sy = y + d * Math.sin(a), ex = x + d * Math.cos(b), ey = y + d * Math.sin(b);
    const s = Math.atan2(sy - cy, sx - cx); let sweep = Math.atan2(ey - cy, ex - cx) - s;
    while (sweep <= -Math.PI) sweep += 2 * Math.PI; while (sweep > Math.PI) sweep -= 2 * Math.PI;
    const k = Math.max(2, Math.ceil(Math.abs(sweep) / 0.13));
    for (let j = 0; j <= k; j++) out.push([r3(cx + r * Math.cos(s + sweep * j / k)), r3(cy + r * Math.sin(s + sweep * j / k))]);
  });
  return out;
}
export const rect = (x1, y1, x2, y2, r = 0) => rounded([[x1, y1, r], [x2, y1, r], [x2, y2, r], [x1, y2, r]]);

export function options(given = {}) {
  const o = {};
  for (const [k, d] of Object.entries(DEFAULTS)) {
    o[k] = num(given[k], d);
    if (LIMITS[k]) between(o[k], LIMITS[k], NAMES[k]);
  }
  if (o.casters !== 0) between(o.casters, [75, 160], 'The height of the casters');
  if (o.sheetW > o.sheetL) [o.sheetL, o.sheetW] = [o.sheetW, o.sheetL];
  o.types = {};
  for (const [id, t] of Object.entries(TYPES)) {
    const own = given.types?.[id] ?? {}, m = { barW: t.bar[0], barT: t.bar[1], space: t.space, head: t.head, behind: t.behind, tail: t.tail };
    for (const k of Object.keys(m)) m[k] = between(num(own[k], m[k]), TYPE_LIMITS[k], `${t.name}: the ${SIZE_NAMES[k]}`);
    o.types[id] = { ...t, ...m, id };
  }
  o.clamps = (given.clamps ?? CLAMPS).map(c => {
    const type = o.types[c.type];
    if (!type) throw new Error(`There is no kind of clamp called “${c.type}”: use ${Object.keys(TYPES).join(', ')}.`);
    if (!PLACES.includes(c.place)) throw new Error(`There is no row called “${c.place}”: use ${PLACES.join(', ')}.`);
    const length = between(num(c.length), [120, 1500], `${type.name}: the capacity`), count = num(c.count);
    if (!(Number.isInteger(count) && count >= 1 && count <= 40)) throw new Error(`${type.name}: choose 1 to 40 clamps.`);
    return { type: c.type, length, count, place: c.place };
  });
  if (!o.clamps.length) throw new Error('Add at least one clamp.');
  return o;
}

/** The rows with their slots, from the top down on each side. Slots are at `x` from the left as you stand in front of that side. */
function makeRows(o) {
  const rows = [];
  for (const place of PLACES) {
    const groups = o.clamps.filter(c => c.place === place);
    if (!groups.length) continue;
    const label = place[0].toUpperCase() + place.slice(1), side = place.startsWith('front') ? -1 : 1;
    const need = groups.reduce((s, g) => s + g.count * o.types[g.type].space, 0), room = o.width - 20;
    if (need > room) throw new Error(`${label} needs ${Math.ceil(need + 20)} mm for its clamps, and the rack is ${o.width} mm wide: move some to another row or make it wider.`);
    const spread = Math.min(1.5, room / need);
    let x = (o.width - need * spread) / 2;
    const slots = groups.flatMap(g => Array.from({ length: g.count }, () => {
      const t = o.types[g.type], at = x + t.space * spread / 2;
      x += t.space * spread;
      const w = Math.max(t.barT + 3, o.cutter * 1.25);
      if (t.space * spread - w < 22) throw new Error(`${t.name}: the fingers between the slots would be only ${Math.floor(t.space * spread - w)} mm wide. Use a larger spacing.`);
      return { x: r3(at), w, d: t.barW + 4, type: t, length: g.length, drop: g.length + t.tail, kg: t.kg[0] + t.kg[1] * g.length / 1000 };
    }));
    const deep = Math.max(...slots.map(s => s.d)), rail = FRONT + deep + LAND; // from the front edge of the comb to the front of the rail
    rows.push({
      n: rows.length + 1, place, label, side, slots, rail, depth: rail + o.thick + BACK, drop: Math.max(...slots.map(s => s.drop)),
      head: Math.max(...slots.map(s => s.type.head)), kg: slots.reduce((s, c) => s + c.kg, 0),
      // how far from the middle of the rack its front edge must be: two rails with their wedges back to back, and room behind the bars
      reach: Math.max(rail + o.thick / 2 + RAIL_IN, ...slots.map(s => FRONT + s.d + s.type.behind + 5)),
    });
  }
  return rows;
}

export function rack(given) {
  const o = options(given), t = o.thick, rows = makeRows(o);
  for (const r of rows) r.sag = sag(o, r);
  const soft = rows.find(r => r.sag > o.width / 400);
  if (soft) throw new Error(`${soft.label} would sag ${soft.sag.toFixed(1)} mm under ${Math.round(soft.kg)} kg of clamps: make the rack narrower or spread them over more rows.`);

  // heights: the side that needs most sets the top; the top rows of both sides are level
  const floor = o.casters || 90, bottom = o.casters ? 25 : 0, deck = floor + t; // under the floor board, under the ends, top of the board
  const stack = side => rows.filter(r => r.side === side).reduce((s, r, i) => s + r.drop + (i ? r.head + LIFT : 0), 0);
  const top = r3(deck + UNDER + Math.max(stack(-1), stack(1)));
  if (top > HIGHEST) throw new Error(`The top row would be ${Math.round(top)} mm high, too high to lift a clamp out: move some rows to the other side, or use shorter clamps there.`);
  for (const side of [-1, 1]) {
    let z = top;
    for (const [i, r] of rows.filter(r => r.side === side).entries()) { if (i) z -= r.head + LIFT; r.z = r3(z); z -= r.drop; }
  }
  const high = r3(top + TOP);
  if (high - bottom > o.sheetL - 2 * MARGIN) throw new Error(`The ends are ${Math.round(high - bottom)} mm high and do not fit on a sheet of ${o.sheetL} mm.`);

  // the base: as narrow as is still safe with one side full and the other one empty
  let b;
  for (let base = 520; ; base += 10) {
    if (base > Math.min(1100, o.sheetW - 2 * MARGIN)) throw new Error('This rack would tip over with one side empty: put the heavy clamps lower, or divide them over both sides.');
    b = shape({ o, t, rows, floor, bottom, deck, top, high, base });
    if (b && b.tilt >= SAFE_TILT) break;
  }
  if (b.lean < SAFE_TILT) throw new Error(`This rack would tip over sideways with the clamps at one end: make it wider${o.casters ? ', or leave out the casters' : ''}.`);
  b.parts = parts(b);
  b.sheets = nest(b.parts, { w: o.sheetL, h: o.sheetW, margin: MARGIN, gap: 4 * o.cutter }).map((placed, i, all) => ({
    id: 'sheet', name: all.length > 1 ? `Sheet ${i + 1} of ${all.length}` : 'Sheet', w: o.sheetL, h: o.sheetW, t, placed,
  }));
  b.fit = fitSheet(b);
  return b;
}

/** How far the middle of a full row bends: the rail with the uncut strip of its comb as one beam, 6000 N/mm2 for plywood. */
function sag(o, r) {
  const t = o.thick, a1 = t * RAIL, a2 = (r.depth - FRONT - Math.max(...r.slots.map(s => s.d))) * t, y = (a1 * RAIL / 2 + a2 * (RAIL + t / 2)) / (a1 + a2);
  const I = a1 * RAIL ** 2 / 12 + a1 * (y - RAIL / 2) ** 2 + a2 * t ** 2 / 12 + a2 * (RAIL + t / 2 - y) ** 2;
  return 5 * (r.kg * 9.81 / o.width) * o.width ** 4 / (384 * 6000 * I);
}

/** The rack for one width of the base, or null when the rows do not fit in it. */
function shape(b) {
  const { o, t, rows, base, high, bottom } = b, H = high - bottom;
  // the sloping edge must pass outside every row; the top is as wide as the most demanding row asks for
  let half = 130;
  for (const r of rows) { const up = (r.z - bottom) / H; half = Math.max(half, (r.reach + EDGE - base / 2 * (1 - up)) / up); }
  half = Math.ceil(half);
  if (half > base / 2 - 40) return null;
  const slope = (base / 2 - half) / H, edge = z => half + (high - z) * slope;
  for (const r of rows) { r.front = r3(edge(r.z) - EDGE); r.y = r3(r.side * (r.front - r.rail - t / 2)); r.zRail = r3(r.z - t - RAIL); } // y: the middle of the rail
  const leg = Math.max(...rows.map(r => edge(r.z) - Math.abs(r.y))) + 40;
  const deckHalf = r3(edge(b.deck) - 15);
  Object.assign(b, { half, slope, edge, leg, deckHalf, deckTenon: r3(deckHalf - 100), casterAt: o.casters ? [70, r3(deckHalf - 60)] : null });
  // tipping: one side full, the other one empty; a caster that has turned inwards carries 30 mm closer to the middle
  const foot = o.casters ? b.casterAt[1] - 30 : base / 2 - 10;
  const wood = { kg: PLY * t * (2 * H * (half + base / 2) * 0.72 + 2 * deckHalf * o.width), z: bottom + H * 0.36 };
  for (const r of rows) wood.kg += PLY * t * o.width * (r.depth + RAIL);
  b.kg = { wood: wood.kg, clamps: rows.reduce((s, r) => s + r.kg, 0) };
  b.tilt = Math.min(...[-1, 1].map(side => {
    let m = wood.kg, my = 0, mz = wood.kg * wood.z;
    for (const r of rows.filter(r => r.side === side)) for (const s of r.slots) {
      m += s.kg; my += s.kg * (r.front - FRONT - s.d / 2 + s.type.throat * 0.3); mz += s.kg * (r.z - 0.25 * s.drop);
    }
    return Math.atan2(foot - my / m, mz / m) * 180 / Math.PI;
  }));
  // the same along the rows: the clamps of both sides hang at one end, the other end is empty
  const reach = o.casters ? o.width / 2 - b.casterAt[0] - 30 : o.width / 2 + t;
  b.lean = Math.min(...[-1, 1].map(end => {
    let m = wood.kg, mx = 0, mz = wood.kg * wood.z;
    for (const r of rows) for (const s of r.slots) {
      const x = end * -r.side * (s.x - o.width / 2); // towards that end
      if (x >= 0) { m += s.kg; mx += s.kg * x; mz += s.kg * (r.z - 0.25 * s.drop); }
    }
    return Math.atan2(reach - mx / m, mz / m) * 180 / Math.PI;
  }));
  b.size = { x: r3(o.width + 2 * (t + OUT)), y: base, z: high };
  return b;
}

/** Tabs that hold the comb on its rail: behind the fingers, about every 230 mm. */
function combTabs(o, r) {
  const mids = [30, ...r.slots.slice(1).map((s, i) => (s.x + r.slots[i].x) / 2), o.width - 30], n = Math.max(3, Math.round(o.width / 230) + 1);
  const want = Array.from({ length: n }, (_, i) => 30 + (o.width - 60) * i / (n - 1));
  return [...new Set(want.map(x => mids.reduce((a, b) => Math.abs(b - x) < Math.abs(a - x) ? b : a)))].sort((a, b) => a - b).map(r3);
}

const TAB = 40; // width of such a tab
const relief = o => -(o.cutter / 2 + 0.05); // a dogbone the cutter just fits in
/** The parts, flat: `outline` is cut around the outside; `slots`, `mortises` and `windows` are holes; `dots` say which row it is. */
function parts(b) {
  const { o, t, rows } = b, W = o.width, p = o.play, k = relief(o), out = [];
  const part = (id, name, outline, extra = {}) => { out.push({ id, name, outline, slots: [], mortises: [], windows: [], dots: [], ...extra }); };
  const holeAt = x => [x + t - 3, x + t + WEDGE.w]; // the wedge hole of a tenon, from the shoulder: it starts inside the end, so the wedge can pull
  const dots = (n, x, y) => Array.from({ length: n }, (_, i) => [x + 2 * o.cutter * i, y]);
  const wide = t + p + 0.3; // a wedge has some room sideways

  ends(b).forEach((e, i) => part(i ? 'end-right' : 'end-left', i ? 'Right end' : 'Left end', e.outline, e));
  for (const r of rows) {
    const tabs = combTabs(o, r), s1 = 12, s2 = s1 + STUB, id = r.place.replace(' ', '-');
    r.tabs = tabs;
    // the comb from above, its front edge at the bottom; a slot starts outside the edge and has a wide mouth
    part(`comb-${id}`, `Comb ${r.place}`, rounded([[0, 0], [W, 0], [W, s1, k], [W + t, s1], [W + t, s2], [W, s2, k], [W, r.depth], [0, r.depth], [0, s2, k], [-t, s2], [-t, s1], [0, s1, k]]), {
      row: r, slots: r.slots.map(s => slot(s, o.cutter)), dots: dots(r.n, 14, r.depth - BACK / 2),
      mortises: tabs.map(x => rect(x - (TAB + p) / 2, r.rail - p / 2, x + (TAB + p) / 2, r.rail + t + p / 2, k)),
      hold: [[0, r.depth * 0.8], [W, r.depth * 0.8], ...[0.2, 0.5, 0.8].map(q => [W * q, r.depth]), ...[0.25, 0.75].map(q => [finger(r, W * q), 0])],
    });
    const z1 = (RAIL - TENON) / 2, z2 = z1 + TENON, end = W + t + OUT, h = holeAt(0);
    part(`rail-${id}`, `Rail ${r.place}`, rounded([[0, 0], [W, 0], [W, z1, k], [end, z1, 8], [end, z2, 8], [W, z2, k], [W, RAIL],
      ...[...tabs].reverse().flatMap(x => [[x + TAB / 2, RAIL, k], [x + TAB / 2, RAIL + t, 3], [x - TAB / 2, RAIL + t, 3], [x - TAB / 2, RAIL, k]]), [0, RAIL], [0, z2, k], [W - end, z2, 8], [W - end, z1, 8], [0, z1, k]]), {
      row: r, dots: dots(r.n, 14, 14), mortises: [rect(W + h[0], RAIL / 2 - wide / 2, W + h[1], RAIL / 2 + wide / 2, k), rect(-h[1], RAIL / 2 - wide / 2, -h[0], RAIL / 2 + wide / 2, k)],
      hold: [[W * 0.15, 0], [W * 0.5, 0], [W * 0.85, 0], [end, RAIL / 2], [W - end, RAIL / 2], ...[0, 1].map(i => [(tabs[i ? tabs.length - 2 : 0] + tabs[i ? tabs.length - 1 : 1]) / 2, RAIL])],
    });
  }
  const d = b.deckHalf, y = b.deckTenon, h = holeAt(0), end = W + t + OUT, a = STUB * 0.7;
  const side = (x, e, c) => [[x, -d, c], [x, -y - a, k], [e, -y - a, 8], [e, -y + a, 8], [x, -y + a, k], [x, y - a, k], [e, y - a, 8], [e, y + a, 8], [x, y + a, k], [x, d, c]];
  part('floor', 'Floor board', rounded([...side(W, end, 0), ...side(0, W - end, 0).reverse()]), {
    mortises: [-y, y].flatMap(c => [[W + h[0], W + h[1]], [-h[1], -h[0]]].map(([x1, x2]) => rect(x1, c - wide / 2, x2, c + wide / 2, k))),
    hold: [...[0.2, 0.5, 0.8].flatMap(q => [[W * q, -d], [W * q, d]]), [0, 0], [W, 0]],
  });
  const wedges = 2 * rows.length + 4 + 2;
  for (let i = 0; i < wedges; i++) part(`wedge-${i + 1}`, 'Wedge', wedge(), { hold: [[0, WEDGE.l * 0.35], [WEDGE.thin + WEDGE.slope * WEDGE.l * 0.7, WEDGE.l * 0.7]] });
  return out;
}
const wedge = () => { const w = WEDGE.thin + WEDGE.slope * WEDGE.l; return rounded([[0, 0, 2], [WEDGE.thin, 0, 2], [w, WEDGE.l, 4], [0, WEDGE.l, 4]]); };
/** The middle of the finger nearest to x. */
const finger = (r, x) => r.slots.slice(1).map((s, i) => (s.x + r.slots[i].x) / 2).reduce((a, b) => Math.abs(b - x) < Math.abs(a - x) ? b : a, r.slots.length > 1 ? Infinity : r.slots[0].x / 2);

function slot(s, cutter) {
  const w = s.w / 2, end = FRONT + s.d, r = Math.min(w - 0.01, cutter / 2 + 0.6), out = -cutter - 1;
  return rounded([[s.x - w - 5, out], [s.x + w + 5, out], [s.x + w + 5, 0, 4], [s.x + w, 9, 6], [s.x + w, end, r], [s.x - w, end, r], [s.x - w, 9, 6], [s.x - w - 5, 0, 4]]);
}

/** Both ends as seen from outside, so the good side of the sheet is outside on both. Drawn from their lower left corner. */
function ends(b) {
  const { o, t, rows, bottom, high, half, base, edge, leg } = b, p = o.play / 2, B = base / 2, H = high - bottom;
  const inner = z => edge(z) - leg, foot = 120, arch = Math.min(45, b.floor - bottom - 35);
  const outline = [[-B, 0, 12], [-B + foot, 0, 12], [-B + foot + arch * 0.6, arch, 12], [B - foot - arch * 0.6, arch, 12], [B - foot, 0, 12], [B, 0, 12], [half, H, 45], [-half, H, 45]];
  // the opening of the A, with a cross bar when it is high
  const lo = b.deck + 75; let up = high - 150;
  if (inner(up) < 45) up = high - (45 - half + leg) / b.slope;
  const windows = [], pane = (z1, z2) => windows.push([[-inner(z1), z1 - bottom, 28], [inner(z1), z1 - bottom, 28], [inner(z2), z2 - bottom, 28], [-inner(z2), z2 - bottom, 28]]);
  if (up - lo > 750) { const m = lo + (up - lo) * 0.42; pane(lo, m - 45); pane(m + 45, up); } else if (up - lo > 120) pane(lo, up);
  return [-1, 1].map(s => {
    const box = (y1, y2, z1, z2, r) => rect(B + Math.min(s * y1, s * y2) - (r ? 0 : p), z1 - bottom - (r ? 0 : p), B + Math.max(s * y1, s * y2) + (r ? 0 : p), z2 - bottom + (r ? 0 : p), r ?? relief(o));
    const mortises = rows.flatMap(r => [
      box(r.y - t / 2, r.y + t / 2, r.zRail + (RAIL - TENON) / 2, r.zRail + (RAIL + TENON) / 2),
      box(r.side * (r.front - 12), r.side * (r.front - 12 - STUB), r.z - t, r.z),
    ]);
    for (const y of [-b.deckTenon, b.deckTenon]) mortises.push(box(y - STUB * 0.7, y + STUB * 0.7, b.floor, b.deck));
    mortises.push(box(-60, 60, high - 70, high - 36, 16.9)); // the handle
    return {
      seen: s, outline: rounded(outline.map(([x, z, r]) => [x + B, z, r])), mortises, windows: windows.map(w => rounded(w.map(([x, z, r]) => [x + B, z, r]))),
      hold: [[30, 0], [base - 30, 0], [B, H], ...[0.2, 0.5, 0.8].flatMap(k => [[B - edge(bottom + H * k), H * k], [B + edge(bottom + H * k), H * k]])],
    };
  });
}

/** The plays of the fit test, from tight to loose: the one asked for, with one tighter and one looser, all within what the rack accepts. */
export const plays = play => { const first = play < 0.15 ? 0 : play > 0.65 ? -2 : -1; return [0, 1, 2].map(i => r3(play + (first + i) * 0.15)); };

/** A scrap to cut first: a board with three mortises (one, two and three dots) and a slot for each kind of clamp, a tenon and a wedge. */
function fitSheet(b) {
  const { o, t } = b, used = Object.values(o.types).filter(k => o.clamps.some(c => c.type === k.id)), gap = 4 * o.cutter, m = MARGIN;
  const w = Math.max(3 * 95 + 10, used.reduce((s, k) => s + k.space, 0) + 20), deep = Math.max(...used.map(k => k.barW + 4)), y = FRONT + deep + 18, h = y + t + 32, wide = t + o.play + 0.3;
  const tries = plays(o.play), none = { slots: [], mortises: [], windows: [], dots: [] }, xs = [0, 1, 2].map(i => w * (i + 0.5) / 3);
  let x = (w - used.reduce((s, k) => s + k.space, 0)) / 2;
  const board = {
    ...none, id: 'fit-board', name: 'Test board', outline: rect(0, 0, w, h, 6), dots: tries.flatMap((_, i) => Array.from({ length: i + 1 }, (_, k) => [xs[i] + 2 * o.cutter * (k - i / 2), h - 14])),
    slots: used.map(k => { x += k.space; return slot({ x: x - k.space / 2, w: Math.max(k.barT + 3, o.cutter * 1.25), d: k.barW + 4 }, o.cutter); }),
    mortises: tries.map((q, i) => rect(xs[i] - (TENON + q) / 2, y - q / 2, xs[i] + (TENON + q) / 2, y + t + q / 2, relief(o))), hold: [[0, h * 0.8], [w, h * 0.8], [w * 0.3, h], [w * 0.7, h]],
  };
  const L = 70, end = L + t + OUT, key = {
    ...none, id: 'fit-tenon', name: 'Test tenon', outline: rounded([[0, 0, 6], [L, 0], [L, 15, relief(o)], [end, 15, 8], [end, 15 + TENON, 8], [L, 15 + TENON, relief(o)], [L, TENON + 30], [0, TENON + 30, 6]]),
    mortises: [rect(L + t - 3, 15 + TENON / 2 - wide / 2, L + t + WEDGE.w, 15 + TENON / 2 + wide / 2, relief(o))], hold: [[L / 2, 0], [L / 2, TENON + 30], [end, 15 + TENON / 2]],
  };
  const pin = { ...none, id: 'fit-wedge', name: 'Wedge', outline: wedge(), hold: [[0, WEDGE.l * 0.35], [WEDGE.thin + WEDGE.slope * WEDGE.l * 0.7, WEDGE.l * 0.7]] };
  const up = m + h + gap;
  return {
    id: 'fit-test', name: 'Fit test', w: Math.ceil(w + 2 * m), h: Math.ceil(up + TENON + 30 + m), t, tries, used,
    placed: [{ part: board, rot: 0, x: m, y: m }, { part: key, rot: 0, x: m, y: up }, { part: pin, rot: 0, x: m + end + gap, y: up }],
  };
}

/** Moves points of a part to where it lies on its sheet: turned by `rot` quarter turns, then shifted. */
export const lay = ({ rot, x, y }, pts) => pts.map(([a, b]) => rot === 1 ? [r3(x - b), r3(y + a)] : rot === 2 ? [r3(x - a), r3(y - b)] : rot === 3 ? [r3(x + b), r3(y - a)] : [r3(x + a), r3(y + b)]);

/** What to cut on a sheet, in cutting order: holes first, outlines last. */
export function cuts(sheet) {
  const of = key => sheet.placed.flatMap(q => q.part[key].map(l => ({ name: q.part.name, pts: key === 'dots' ? lay(q, [l])[0] : lay(q, l) })));
  return [
    { name: 'Dots that number the rows', type: 'drill', depth: 1.5, points: true, loops: of('dots') },
    { name: 'Slots for the clamps', type: 'pocket', loops: of('slots') },
    { name: 'Mortises, wedge holes and handles', type: 'pocket', loops: of('mortises') },
    { name: 'Openings of the ends', type: 'inside', tabs: true, loops: of('windows') },
    { name: 'Cut out the parts', type: 'outside', tabs: true, loops: sheet.placed.map(q => ({ name: q.part.name, pts: lay(q, q.part.outline), hold: lay(q, q.part.hold) })) },
  ].filter(c => c.loops.length);
}
export const HOW = { FRONT, LAND, BACK, RAIL, TENON, STUB, OUT, EDGE, TAB, UNDER, LIFT };

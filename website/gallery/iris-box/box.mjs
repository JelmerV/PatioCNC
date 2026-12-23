// The iris box: a round box whose lid is a ring you twist to open and close wooden blades. All lengths in mm.
//
// The blades lie in one plane, side by side, and never overlap. Around a regular polygon, extend every side in the same turning
// direction: the lines cut the plane into equal wedges. Each blade is such a wedge. When all of them slide the same distance `s`,
// each towards its own corner of the polygon, the opening grows from nothing and every blade keeps sliding along its neighbour's edge.
//
// In the frame of one blade its tip is at the origin when closed, its middle line points along +y and it slides along +x. Blade i
// is that frame turned by i * 360 / n degrees. A runner under the blade slides in a straight groove in the track plate; a pin on
// top of the runner goes up through the blade into a radial slot of the ring, so turning the ring slides the blades.

export const DEFAULTS = { opening: 80, blades: 8, walls: 2, thick: 18, ring: 12, thin: 6, pin: 4, play: 0.3 };
const LIMITS = { opening: [50, 160], thick: [15, 24], ring: [10, 15], thin: [4, 8], pin: [3.5, 6], play: [0.1, 0.8] };
const NAMES = { opening: 'The opening', thick: 'The body wood', ring: 'The ring wood', thin: 'The thin wood', pin: 'The pin', play: 'The play' };
export const TOOL = { small: 3, big: 6 };
const WALL = 9, MARGIN = 10, GAP = 9;

const TAU = 2 * Math.PI, r3 = v => Math.round(v * 1000) / 1000;
export const turn = (pts, a, dx = 0, dy = 0) => pts.map(([x, y]) => [x * Math.cos(a) - y * Math.sin(a) + dx, x * Math.sin(a) + y * Math.cos(a) + dy]);
export const circle = (r, x = 0, y = 0) => {
  const n = Math.max(32, Math.ceil(TAU * r / 0.5));
  return Object.assign(Array.from({ length: n }, (_, i) => [x + r * Math.cos(TAU * i / n), y + r * Math.sin(TAU * i / n)]), { round: true });
};
/** A slot with round ends along x, from centre x1 to centre x2, at height y. */
const slot = (x1, x2, y, r, n = 24) => [
  ...Array.from({ length: n + 1 }, (_, i) => [x2 + r * Math.sin(Math.PI * i / n), y - r * Math.cos(Math.PI * i / n)]),
  ...Array.from({ length: n + 1 }, (_, i) => [x1 - r * Math.sin(Math.PI * i / n), y + r * Math.cos(Math.PI * i / n)]),
];

export function options(given = {}) {
  const o = {};
  for (const [k, d] of Object.entries(DEFAULTS)) {
    // an empty field is refused below, not filled in: a browser hands over '' for a number it cannot read
    o[k] = given[k] === undefined ? d : Number(String(given[k]).replace(',', '.'));
    const lim = LIMITS[k];
    if (lim && !(o[k] >= lim[0] && o[k] <= lim[1])) throw new Error(`${NAMES[k]} must be between ${lim[0]} and ${lim[1]} mm.`);
  }
  if (![6, 8, 10].includes(o.blades)) throw new Error('Choose 6, 8 or 10 blades.');
  if (![1, 2, 3, 4].includes(o.walls)) throw new Error('Choose 1 to 4 wall rings.');
  return o;
}

export function box(given) {
  const o = options(given), n = o.blades, half = Math.PI / n, ro = o.opening / 2;
  const runner = { w: o.pin + 5, l: 2 * o.pin + 12 }, seam = 0.2;
  const travel = (ro + 1) / Math.cos(half);
  const reach = (runner.l - runner.w) / 2; // pin to the centre of the runner's round end
  // the runner stays clear of the opening, and far enough out for its blade to cover all of it
  const side = (runner.w / 2 + 1.5) / Math.cos(half);
  const y0 = Math.max(ro + 4 + runner.w / 2 + o.play, (reach + side) / Math.tan(half));
  const x0 = side - y0 * Math.tan(half) + reach, x1 = x0 + travel;
  const pinR = [Math.min(...[x0, x1, x0 < 0 ? 0 : x0].map(x => Math.hypot(x, y0))), Math.max(Math.hypot(x0, y0), Math.hypot(x1, y0))];
  const angle = s => Math.atan2(y0, x0) - Math.atan2(y0, x0 + s); // how far the ring has turned (clockwise) when the blades are at s

  // outwards: pin slots, the collar you hold, the lip under the cover, the wall
  const slotEnd = pinR[1] + o.pin / 2 + o.play;
  const cover = 3, blade0 = [[-(ro + cover) * Math.sin(half), (ro + cover) * Math.cos(half)], [(ro + cover) * Math.sin(half), (ro + cover) * Math.cos(half)]];
  const bladeOut = Math.max(...blade0.map(([x, y]) => Math.max(Math.hypot(x, y), Math.hypot(x + travel, y))), Math.hypot(x1 + reach, y0) + runner.w / 2 + 1);
  const collar = Math.max(slotEnd + 3.5, bladeOut - 5.5);
  const cavity = Math.ceil(2 * Math.max(collar + 5.5, bladeOut + 0.6)) / 2, outer = cavity + WALL;
  const bladeR = cavity - 0.6;

  // heights
  const lip = 4, float = 0.5, sink = r3(o.thin / 2), hang = o.thin - sink; // the runner sits half in its blade
  const recess = r3(o.thin + float + lip), groove = r3(hang + 0.4);
  const floor = r3(o.thick - recess - groove);
  if (floor < 3) throw new Error(`Only ${floor.toFixed(1)} mm would be left under the grooves: use thicker body wood or thinner blades.`);
  if (o.ring < lip + o.thin + 1) throw new Error('The ring wood must be at least 5 mm thicker than the thin wood, or the ring ends below the cover.');
  const pinL = Math.floor(o.thin + hang + float + o.ring - 1.5);

  // one blade: its wedge, cut back by the round cavity at both ends of the slide
  const inset = seam / 2, tip = [0, inset / Math.sin(half)];
  const edge = (side, c) => { // from the tip along one edge until the circle of radius bladeR around (c, 0)
    const d = [side * Math.sin(half), Math.cos(half)], px = tip[0] - c, py = tip[1];
    const b = px * d[0] + py * d[1], q = px * px + py * py - bladeR * bladeR, k = -b + Math.sqrt(b * b - q);
    return [tip[0] + k * d[0], tip[1] + k * d[1]];
  };
  const right = edge(1, -travel), left = edge(-1, 0), arc = [];
  const a1 = Math.atan2(right[1], right[0] + travel), meet = Math.acos(-travel / 2 / bladeR), a2 = Math.atan2(left[1], left[0]);
  const outline = [tip, right];
  // the outer edge follows the circle around the open position, then the one around the closed position
  const mid = Math.PI - meet, steps = 40;
  const go = (from, to, c) => { for (let i = 1; i <= steps; i++) arc.push([c + bladeR * Math.cos(from + (to - from) * i / steps), bladeR * Math.sin(from + (to - from) * i / steps)]); };
  const crossing = [-travel / 2, Math.sqrt(bladeR ** 2 - travel ** 2 / 4)];
  if (crossing[0] > left[0] && inWedge(crossing, half)) { go(a1, mid, -travel); go(meet, a2, 0); } else {
    const l = edge(-1, -travel);
    go(a1, Math.atan2(l[1], l[0] + travel), -travel);
  }
  outline.push(...arc);

  const runnerAt = (s, grow = 0) => slot(x0 + s - reach, x0 + s + reach, y0, runner.w / 2 + grow);
  const grooveAt = slot(x0 - reach - 0.3, x1 + reach + 0.5, y0, (runner.w + o.play) / 2);
  const pinSlot = turn(slot(pinR[0] - 0.4, pinR[1] + 0.4, 0, (o.pin + o.play) / 2), Math.atan2(y0, x0));
  const grips = collarOutline(collar, n, Math.atan2(y0, x0) + half, slotEnd);
  const screws = [0, 1, 2, 3].map(i => [(cavity + WALL / 2) * Math.cos(TAU * (i + 0.5) / 4), (cavity + WALL / 2) * Math.sin(TAU * (i + 0.5) / 4)]);
  const each = f => Array.from({ length: n }, (_, i) => f(TAU * i / n, i));
  const height = r3(o.thin + (o.walls + 1) * o.thick + o.ring - lip - float);

  const b = {
    options: o, n, half, ro, travel, x0, x1, y0, pinR, slotEnd, angle, runner, reach, collar, cavity, outer, bladeR, inner: ro + 1,
    z: { lip, float, sink, hang, recess, groove, floor }, pinL, screws, height,
    blade: outline, runnerAt, groove: grooveAt, pinSlot, grips, turnBy: angle(travel), each,
  };
  b.parts = parts(b);
  b.fit = fitSheet(b);
  return b;
}
const inWedge = ([x, y], half) => Math.abs(x) <= y * Math.tan(half);

/** The collar with a finger dimple between every two pin slots. */
function collarOutline(r, n, first, keep) {
  const deep = Math.min(4.5, r - keep + 1), R = 11, c = r - deep + R, pts = [];
  const half = Math.acos((r * r + c * c - R * R) / (2 * r * c)); // where a dimple meets the collar
  for (let i = 0; i < n; i++) {
    const a = first + TAU * i / n, m = Math.acos((c - r * Math.cos(half)) / R);
    for (let k = 0; k <= 24; k++) { const q = a + Math.PI + m - 2 * m * k / 24; pts.push([c * Math.cos(a) + R * Math.cos(q), c * Math.sin(a) + R * Math.sin(q)]); }
    const from = a + half, to = a + TAU / n - half;
    for (let k = 1; k < 24; k++) pts.push([r * Math.cos(from + (to - from) * k / 24), r * Math.sin(from + (to - from) * k / 24)]);
  }
  return pts;
}

/** What to cut: one sheet per project file. Every part is cut from one side. Coordinates are on the sheet. */
function parts(b) {
  const { options: o, z, outer, cavity } = b, side = Math.ceil(2 * outer + 2 * MARGIN), c = side / 2;
  const at = pts => Object.assign(turn(pts, 0, c, c), { round: pts.round });
  const round = r => circle(r, c, c);
  const sheet = (id, name, count, t, wood, cuts, extra = {}) => ({ id, name, count, w: side, h: side, t, wood, cuts, ...extra });
  const cut = (name, type, depth, tool, loops, extra = {}) => ({ name, type, depth, tool, loops, ...extra });
  const out = (t, r) => cut('Cut out', 'outside', t, 'big', [round(r)], { tabs: 4 });
  const ringSide = Math.ceil(2 * (cavity + MARGIN)), rc = ringSide / 2, atRing = pts => turn(pts, 0, rc, rc);
  const lipR = cavity - 0.3;

  const base = sheet('base', 'Base', 1, o.thin, 'light', [out(o.thin, outer)]);
  const wall = sheet('wall', 'Wall ring', o.walls, o.thick, 'dark', [cut('Inside of the wall', 'inside', o.thick, 'big', [round(cavity)], { tabs: 4 }), out(o.thick, outer)]);
  const grooves = b.each(a => at(turn(b.groove, a)));
  const track = sheet('track', 'Track plate', 1, o.thick, 'dark', [
    cut('Recess for the blades and the ring', 'pocket', z.recess, 'big', [round(cavity)]),
    // neighbouring grooves cross, so they take turns: crossing outlines in one pocket would leave the crossing standing
    cut('Grooves 1, 3, 5…', 'pocket', z.recess + z.groove, 'big', grooves.filter((_, i) => i % 2 === 0)),
    cut('Grooves 2, 4, 6…', 'pocket', z.recess + z.groove, 'big', grooves.filter((_, i) => i % 2)),
    cut('Opening', 'inside', o.thick, 'big', [round(b.ro)], { tabs: 3 }), out(o.thick, outer),
  ]);
  const ring = {
    ...sheet('ring', 'Twist ring', 1, o.ring, 'dark', [
      cut('Pin slots', 'pocket', o.ring, 'small', b.each(a => atRing(turn(b.pinSlot, a)))),
      cut('Lip around the collar', 'pocket', o.ring - z.lip, 'big', [circle(lipR + 4, rc, rc), atRing(b.grips)]),
      cut('Opening', 'inside', o.ring, 'big', [circle(b.inner, rc, rc)], { tabs: 3 }),
      cut('Cut out', 'outside', o.ring, 'big', [circle(lipR, rc, rc)], { tabs: 4 }),
    ]), w: ringSide, h: ringSide,
  };
  const cover = sheet('cover', 'Cover ring', 1, o.thin, 'light', [
    cut('Screw holes', 'drill', o.thin, 'small', at(b.screws), { points: true }),
    cut('Inside of the cover', 'inside', o.thin, 'big', [round(b.collar + 0.5)], { tabs: 4 }), out(o.thin, outer),
  ]);
  return [base, wall, track, ring, cover, bladeSheet(b, cut)];
}

/** The plays of the fit test, from tight to loose: the one asked for, with one tighter and one looser. Near a limit of the play both
 *  others lie on the same side, because the box must accept every play the test can recommend. */
export const plays = play => {
  const step = 0.15, [lo, hi] = LIMITS.play, first = play - step < lo ? 0 : play + step > hi ? -2 : -1;
  return [0, 1, 2].map(i => r3(play + (first + i) * step));
};

/** A scrap to try before the good wood: a groove and a pin slot for each play, marked with one, two and three dots, a seat with its
 *  pin hole, and two runners. The cutters and the depths are those of the real parts. */
function fitSheet(b) {
  const { options: o, z, runner, reach } = b, r = o.pin / 2, small = TOOL.small, slide = 30;
  const row = runner.w + 1 + GAP, y = i => MARGIN + runner.w / 2 + row * i, tries = plays(o.play);
  const gx = MARGIN + 3 * (small + 2) + runner.l / 2, px = gx + slide + runner.l / 2 + GAP + r;
  const loose = [0, 1].map(i => [gx + runner.l + GAP + (runner.l + GAP) * i, y(3)]);
  const cut = (name, type, depth, tool, loops, extra = {}) => ({ name, type, depth, tool, loops, ...extra });
  return {
    id: 'fit-test', name: 'Fit test', count: 1, t: o.thin, wood: 'light', h: Math.ceil(y(3) + runner.w / 2 + MARGIN),
    w: Math.ceil(Math.max(px + 10 + r, loose[1][0] + runner.l / 2) + MARGIN),
    cuts: [
      cut('Dots that number the plays', 'drill', 1, 'small', tries.flatMap((_, i) => Array.from({ length: i + 1 }, (_, k) => [MARGIN + small / 2 + k * (small + 2), y(i)])), { points: true }),
      cut('Pin slots', 'pocket', o.thin, 'small', tries.map((p, i) => slot(px, px + 10, y(i), r + p / 2))),
      cut('Pin holes', 'bore', o.thin, 'small', [[gx, y(3)], ...loose].map(p => circle(r, ...p))),
      cut('Cut out the runners', 'outside', o.thin, 'small', loose.map(([x, h]) => slot(x - reach, x + reach, h, runner.w / 2)), { tabs: 2 }),
      cut('Grooves', 'pocket', z.groove, 'big', tries.map((p, i) => slot(gx - reach, gx + reach + slide, y(i), (runner.w + p) / 2))),
      cut('Seat for a runner', 'pocket', z.sink, 'big', [slot(gx - reach, gx + reach, y(3), runner.w / 2 + 0.05)]),
    ],
  };
}

/** Blades and runners, face down: mirrored, with the grain along each blade. */
function bladeSheet(b, cut) {
  const { options: o, z, n, runner } = b;
  const lay = pts => pts.map(([x, y]) => [y, x]); // swapping x and y mirrors the blade and points its tip to the left
  const one = lay(b.blade), xs = one.map(p => p[0]), ys = one.map(p => p[1]);
  const lo = [Math.min(...xs), Math.min(...ys)], bw = Math.max(...xs) - lo[0] + GAP, bh = Math.max(...ys) - lo[1] + GAP;
  const cols = Math.max(2, Math.floor((300 - 2 * MARGIN + GAP) / bw)), rows = Math.ceil(n / cols);
  const spots = Array.from({ length: n }, (_, i) => [MARGIN + bw * (i % cols) - lo[0], MARGIN + bh * Math.floor(i / cols) - lo[1]]);
  const move = (pts, [x, y]) => turn(pts, 0, x, y);
  const width = 2 * MARGIN + bw * Math.min(n, cols) - GAP, top = MARGIN + bh * rows;
  const pocket = lay(b.runnerAt(0, 0.05)), hole = lay([[b.x0, b.y0]])[0];
  const rw = runner.l + GAP, rh = runner.w + GAP, rcols = Math.floor((width - 2 * MARGIN + GAP) / rw), rrows = Math.ceil(n / rcols);
  const bar = slot(-b.reach, b.reach, 0, runner.w / 2);
  const bars = Array.from({ length: n }, (_, i) => [MARGIN + runner.l / 2 + rw * (i % rcols), top + runner.w / 2 + rh * Math.floor(i / rcols)]);
  return {
    id: 'blades', name: 'Blades and runners', count: 1, w: Math.ceil(width), h: Math.ceil(top + rh * rrows - GAP + MARGIN), t: o.thin, wood: 'light', spots, bars,
    cuts: [
      cut('Pin holes', 'bore', o.thin, 'small', [...spots.map(s => circle(o.pin / 2, hole[0] + s[0], hole[1] + s[1])), ...bars.map(s => circle(o.pin / 2, ...s))]),
      cut('Cut out the runners', 'outside', o.thin, 'small', bars.map(s => move(bar, s)), { tabs: 2 }),
      cut('Seats for the runners', 'pocket', z.sink, 'big', spots.map(s => move(pocket, s))),
      cut('Cut out the blades', 'outside', o.thin, 'big', spots.map(s => move(one, s)), { tabs: 3 }),
    ],
  };
}

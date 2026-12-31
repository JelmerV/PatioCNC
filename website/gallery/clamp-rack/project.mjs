// The sheets of the rack as PatioCNC projects (.patio), one per sheet, with the tool and the operations in cutting order.
import { cuts, lower } from './rack.mjs';

const um = v => Math.round(v * 1000), r3 = v => Math.round(v * 1000) / 1000;
const cutter = b => ({ id: `rack-${b.o.cutter}mm`, name: `${b.o.cutter} mm flat end mill`, sys: 'mm', shape: 'flat', angle: 60, flutes: 2, dia: b.o.cutter, flute: 25, rpm: 18000, feed: 2400, plunge: 600, so: 45, pd: r3(b.o.cutter * 0.75) });

/** The place on the closed outline `l` nearest to `p`: the number of the point its edge leaves from, and how far along that edge. */
function edge(l, [x, y]) {
  let best = { far: Infinity };
  l.forEach(([ax, ay], k) => {
    const [bx, by] = l[(k + 1) % l.length], dx = bx - ax, dy = by - ay, long = dx * dx + dy * dy;
    const at = long ? Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / long)) : 0;
    const far = Math.hypot(ax + at * dx - x, ay + at * dy - y);
    if (far < best.far - 1e-9) best = { far, n: k + 1, at };
  });
  return { n: best.n, at: r3(best.at) };
}

/** The project of one of `rack.sheets`, or of `rack.fit`. No machine is named: PatioCNC uses the one the person has set up. */
export function project(b, sheet) {
  const loops = [], list = cuts(sheet), tool = cutter(b);
  const ops = list.map((c, i) => {
    const tabPts = [];
    for (const { name, pts: l, hold } of c.loops) {
      const id = loops.length + 1;
      const pts = c.points ? Array.from({ length: 8 }, (_, k) => [l[0] + 0.2 * Math.cos(k * Math.PI / 4), l[1] + 0.2 * Math.sin(k * Math.PI / 4)]) : l;
      loops.push({ id, c: 1, op: i + 1, lay: i + 1, name, ...(c.points ? { pt: 1 } : {}), pts: pts.flatMap(([x, y]) => [um(x), um(y)]) });
      if (!hold) continue;
      for (const at of hold) tabPts.push({ s: id, ...edge(l, at) });
    }
    const p = { type: c.type, dir: 'climb', depth: c.depth ?? sheet.t, ramp: true, tool: tool.id, tabs: !!c.tabs, tabN: 6, tabW: 8, tabH: 3 };
    if (!c.depth) p.through = true;
    if (tabPts.length) p.tabPts = tabPts;
    return { id: i + 1, name: c.name, p };
  });
  return {
    app: 'patio-cnc', v: 7, name: `Clamp rack: ${sheet.name}`,
    data: {
      stock: { w: sheet.w, h: sheet.h, t: sheet.t, mat: 'plywood', zr: 'll', zm: 'h', zh: 0 }, job: { safe: 8 },
      ops, tools: [tool], loops, groups: [], gcode: '', notes: notes(b, sheet), act: 1, oid: ops.length, sid: loops.length, layers: list.map((c, i) => ({ id: i + 1, name: c.name })),
    },
  };
}

const total = b => b.kg.wood + b.kg.clamps;
/** What to have ready, for the notes and the page. */
export function shopping(b) {
  const { o } = b, n = b.sheets.length;
  return [
    `${n} ${n === 1 ? 'sheet' : 'sheets'} of ${o.thick} mm plywood, ${o.sheetL} × ${o.sheetW} mm, and a scrap of ${b.fit.w} × ${b.fit.h} mm for the fit test`,
    `a ${o.cutter} mm flat end mill that cuts at least ${Math.ceil(o.thick + 1)} mm deep`,
    ...(o.casters ? [`4 swivel casters with brakes, ${o.casters} mm high in all, for ${Math.ceil(total(b) / 3 / 5) * 5} kg or more each, with 16 bolts, washers and nuts`] : []),
    'wood glue',
  ];
}

/** One line for each row: what hangs there. */
export const rowText = b => b.rows.map(r => {
  const groups = b.o.clamps.filter(c => c.place === r.place).map(c => `${c.count} × ${lower(b.o.types[c.type].name)} ${c.length} mm`);
  return `${r.label}: ${groups.join(', ')} (${r.slots.length} slots, about ${Math.round(r.kg)} kg, top of the comb ${Math.round(r.z)} mm up)`;
});

export const STEPS = b => [
  'Cut the fit test first, from a scrap of the same sheet. Push the test tenon through the three mortises and drive the wedge in. Take the tightest one that goes through by hand, and make the sheets with that play. Try your clamps in the open slots too.',
  'Cut the sheets, saw through the tabs and sand the edges. Round the fingers of the combs a little by hand.',
  `Glue each comb on its rail: the tabs of the rail come up through the comb, and the slots point away from the rail. The dots tell which belong together: ${b.rows.map(r => `${r.n} for ${r.place}`).join(', ')}. Check that they are square, and let the glue dry.`,
  'Lay one end on the floor with its outside down, on battens at least 45 mm high, because the tenons go through. Put the floor board and all the rows in, dots of the front rows at the left end and of the back rows at the right end, fingers outwards.',
  'Lower the other end over the tenons. Tap a wedge into every tenon, thin end first and its straight side against the end. No glue here, so the rack can come apart again.',
  b.o.casters ? 'Bolt the casters under the corners of the floor board, close to the ends. Stand the rack up with two people.' : 'Stand the rack up with two people.',
  'Hang the heaviest clamps first and fill both sides evenly. Tap the wedges again after a few weeks.',
];

function notes(b, s) {
  const { o } = b, fit = s === b.fit;
  const what = fit ? [
    'CLAMP RACK: FIT TEST (cut this first)', `A scrap of ${s.w} x ${s.h} x ${s.t} mm that shows which play suits your sheet and your cutter.`,
    '', 'What is on it', `- Three mortises for the test tenon. One dot: ${s.tries[0]} mm play. Two dots: ${s.tries[1]} mm. Three dots: ${s.tries[2]} mm.`,
    `- Open slots for the bars, from left to right: ${s.used.map(k => lower(k.name)).join(', ')}. The bar should drop in easily, and the fixed jaw should rest on both fingers.`,
    '- A tenon with its wedge hole, and a wedge. The wedge should stop with about 25 mm sticking out below the tenon.',
  ] : [
    `CLAMP RACK: ${s.name.toUpperCase()}`, `A free-standing rack of ${Math.round(b.size.x)} x ${Math.round(b.size.y)} x ${Math.round(b.size.z)} mm for ${b.rows.reduce((n, r) => n + r.slots.length, 0)} clamps. Made with the clamp rack generator of the PatioCNC gallery.`,
    '', 'On this sheet', ...[...new Set(s.placed.map(q => q.part.name))].map(n => { const k = s.placed.filter(q => q.part.name === n).length; return `- ${n}${k > 1 ? `, ${k} times` : ''}`; }),
    '', 'The rows', ...rowText(b).map(l => `- ${l}`),
  ];
  return [
    ...what, '', 'What you need for the whole rack', ...shopping(b).map(l => `- ${l}`), '', 'Putting it together', ...STEPS(b).map((l, i) => `${i + 1}. ${l}`),
    '', 'Before cutting for real',
    `- Measure the sheet at several places. The joints are made for ${s.t} mm: with another thickness make the files again, do not only change the stock.`,
    `- PatioCNC uses your own machine for this project. It needs at least ${s.w} x ${s.h} mm of travel (File > Machines). The speeds, feeds and passes are a careful start for a stiff router: check them against your cutter and machine.`,
    `- Hold the sheet down with vacuum or with screws in the waste, away from the paths. Set X0 Y0 at the lower-left corner and Z0 on the bed under the sheet, and tick "Air cut" in each operation for a first run.`,
    `- Calculated, not tested: with one side full and the other empty the rack can lean ${Math.floor(b.tilt)} degrees before it tips. The masses of the clamps are estimates. Do not let children climb on it.`,
  ].join('\n');
}

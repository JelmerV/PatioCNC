// The board as a PatioCNC project (.patio): shapes on named layers, text that stays editable, tools and operations in cutting order.
import { DIMPLES, dimpleDepth } from './chart.mjs';
import { FONT } from './font.mjs';

const um = v => Math.round(v * 1000);
// PatioCNC's own starter tools
const TOOLS = {
  pin3: { id: 'starmap-3mm', name: '3 mm flat end mill', sys: 'mm', shape: 'flat', angle: 60, flutes: 2, dia: 3, rpm: 12000, feed: 700, plunge: 200, so: 40, pd: 1 },
  pin8: { id: 'starmap-eighth', name: '1/8″ flat end mill', sys: 'in', shape: 'flat', angle: 60, flutes: 2, dia: 3.175, rpm: 12000, feed: 800, plunge: 250, so: 40, pd: 1 },
  vbit: { id: 'starmap-v60', name: '60° V-bit (1/4″)', sys: 'in', shape: 'vbit', angle: 60, flutes: 2, dia: 6.35, rpm: 12000, feed: 800, plunge: 250, so: 40, pd: 2 },
  flat: { id: 'starmap-6mm', name: '6 mm flat end mill', sys: 'mm', shape: 'flat', angle: 60, flutes: 2, dia: 6, rpm: 10000, feed: 1000, plunge: 300, so: 40, pd: 2 },
};
const LAYERS = ['Board', 'Stars', 'Constellations', 'Lettering', 'Moon'];
const PIN_DEPTH = 8, MOON_DEPTH = 3, PLUG_STOCK = 6;

export function project(b) {
  const o = b.options, small = o.pinDia > 3 || !o.pinDia ? TOOLS.pin8 : TOOLS.pin3;
  const ops = [], loops = [], groups = [], sheets = [];
  const op = (name, type, depth, tool, extra = {}) => {
    ops.push({ id: ops.length + 1, name, p: { type, dir: 'climb', depth: Math.round(depth * 1000) / 1000, ramp: true, tool: tool.id, tabs: false, tabN: 4, tabW: 5, tabH: 2, ...extra } });
    return ops.length;
  };
  const add = (op, layer, closed, pts, extra = {}) => {
    loops.push({ id: loops.length + 1, c: closed ? 1 : 0, op, ...(layer ? { lay: layer + 1 } : {}), ...extra, pts: pts.flatMap(([x, y]) => [um(x), um(y)]) });
    return loops.length;
  };
  const point = (op, d) => add(op, 1, true, Array.from({ length: 8 }, (_, i) => [d.x + 0.2 * Math.cos(i * Math.PI / 4), d.y + 0.2 * Math.sin(i * Math.PI / 4)]), { pt: 1 });
  const round = (op, layer, x, y, r) => {
    const n = Math.max(48, Math.ceil(2 * Math.PI * r / 0.4));
    return add(op, layer, true, Array.from({ length: n }, (_, i) => [x + r * Math.cos(2 * Math.PI * i / n), y + r * Math.sin(2 * Math.PI * i / n)]), { cr: 1, el: 1 });
  };

  // the Moon goes first: its plug is glued in and sanded flush before anything fine is cut
  if (b.moon?.inlay) {
    const xs = b.moon.shape.map(p => p[0]), ys = b.moon.shape.map(p => p[1]);
    const mid = [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2];
    const side = Math.ceil((2 * b.moon.r + 36) / 10) * 10, at = [b.stock + 10 + side / 2, side / 2];
    const cut = { tool2: small.id };
    const pocket = op('Moon inlay pocket', 'inlay', MOON_DEPTH, TOOLS.vbit, { ...cut, pause: 'Glue in the moon and sand it flush, or export one file per operation' });
    const plug = op('Moon plug (light wood)', 'plug', MOON_DEPTH, TOOLS.vbit, {
      ...cut, fit: 0.3,
    });
    sheets.push({ x: b.stock + 10, y: 0, stock: { w: side, h: side, t: PLUG_STOCK, mat: 'wood', zr: 'll', zm: 'h', zh: 0, name: 'Moon' } });
    add(pocket, 4, true, b.moon.shape);
    add(plug, 4, true, b.moon.shape.map(([x, y]) => [at[0] - (x - mid[0]), at[1] + y - mid[1]]));
  }
  if (o.pinDia && b.pins.length) {
    const id = op(`Holes for ${o.pinDia === 3 ? '3 mm' : '1/8″'} brass pins`, 'drill', PIN_DEPTH, small);
    b.pins.forEach(p => point(id, p));
  } else if (b.pins.length) {
    const id = op('Brightest stars', 'drill', dimpleDepth(2 * b.pinR), TOOLS.vbit);
    b.pins.forEach(p => point(id, p));
  }
  DIMPLES.forEach((d, i) => {
    const mine = b.stars.filter(s => s.cls === i);
    if (!mine.length) return;
    const id = op(`Stars, ${d.dia} mm`, 'drill', dimpleDepth(d.dia), TOOLS.vbit);
    mine.forEach(s => point(id, s));
  });
  if (b.lines.length) {
    const id = op('Constellation lines', 'online', 0.45, TOOLS.vbit, { ramp: false });
    b.lines.forEach(l => add(id, 2, false, l));
  }
  const id = op('Horizon and compass', 'online', 0.6, TOOLS.vbit, { ramp: false });
  b.rings.forEach(r => round(id, 0, b.centre, b.centre, r));
  b.ticks.forEach(t => add(id, 0, false, t));
  b.planets.forEach(p => round(id, 1, p.x, p.y, b.planetR));
  if (b.moon?.dark) add(id, 4, false, b.moon.dark);
  const letters = op('Lettering', 'vcarve', 2, TOOLS.vbit);
  for (const t of b.texts) {
    const gid = groups.length + 1;
    groups.push({
      id: gid, name: `Text: ${[...t.content].slice(0, 24).join('')}`,
      text: {
        content: t.content, font: FONT.name, size: t.size, spacing: t.spacing, word_spacing: 0, kerning: false, align: 'Center',
        flow: 'Arc', radius: t.radius, arc_deg: t.deg, arc_in: t.inside, fit_width: 0, shadow: [0, 0],
      },
    });
    t.loops.forEach(l => add(letters, 3, true, l, { grp: gid }));
  }
  if (b.moon && !b.moon.inlay) add(letters, 4, true, b.moon.shape);
  const out = op('Cut out the board', 'outside', o.thickness, TOOLS.flat, { tabs: true, tabH: 3, tabW: 8 });
  round(out, 0, b.centre, b.centre, b.size / 2);

  // sheets have their ids in the row of the shapes'
  let sid = loops.length;
  sheets.forEach(s => { s.id = ++sid; });
  if (sheets.length) ops.find(x => x.p.type === 'plug').p.sheet = sheets[0].id;

  // no machine: PatioCNC then uses the one the person has set up, and refuses a board beyond its travel
  const used = new Set(ops.flatMap(x => [x.p.tool, x.p.tool2]));
  return {
    app: 'patio-cnc', v: 6, name: `Star map ${o.place} ${o.date}`.replace(/\s+/g, ' '),
    data: {
      stock: { w: b.stock, h: b.stock, t: o.thickness, mat: 'darkwood', zr: 'll', zm: 'h', zh: 0 },
      job: { safe: 5 },
      ops, tools: Object.values(TOOLS).filter(t => used.has(t.id)), loops, groups, gcode: '', notes: notes(b, ops, sheets),
      act: ops[0].id, oid: ops.length, sid, ...(sheets.length ? { sheets } : {}), layers: LAYERS.map((name, i) => ({ id: i + 1, name })),
    },
  };
}

function notes(b, ops, sheets) {
  const o = b.options, inlay = b.moon?.inlay;
  return [
    'STAR MAP',
    `The sky over ${o.place || 'your place'} (${o.lat}, ${o.lon}) on ${o.date} at ${o.time} (${o.zone}), looking straight up: north at the top, east on the left, the horizon at the ring. Made with the star map generator of the PatioCNC gallery.`,
    ...b.notes,
    '',
    'What you need',
    `- A dark board of ${b.stock} x ${b.stock} x ${o.thickness} mm; the finished board is ${b.size} mm across.`,
    ...(inlay ? [`- A piece of light wood ${sheets[0].stock.w} x ${sheets[0].stock.h} x ${PLUG_STOCK} mm for the Moon.`] : []),
    ...(o.pinDia ? [`- ${b.pins.length} pins of ${o.pinDia === 3 ? '3 mm' : '1/8 inch (3.175 mm)'} brass rod, ${PIN_DEPTH + 1} mm long.`] : []),
    `- ${b.planets.length ? `Planets have a ring around them: ${b.planets.map(p => p.name).join(', ')}.` : 'None of the four bright planets is on the board.'}`,
    '',
    'Operations',
    ...ops.map(x => `${x.id}. ${x.name}`),
    '',
    'Order of work',
    ...(inlay ? ['- Export one file per operation. Cut the Moon pocket and its plug, glue the plug in, let it dry and sand it flush. Leave the board clamped, or put it back on the same X0 Y0, measure how thick it is now, enter that in Job setup and export the other operations again: the small stars are under 1 mm deep. Z0 stays on the bed.'] : []),
    '- Test the pin holes on scrap: rod and cutters vary, and the pins should press in. Finish the wood, tap the pins in with a drop of glue, then file or sand them flush.',
    '- Pale wax or filler in the small stars makes them show from across the room.',
    '',
    'Before cutting for real',
    `- PatioCNC uses your own machine for this project. It needs at least ${b.stock} x ${b.stock} mm of travel (File > Machines). Check the tools, feeds and depths too.`,
    '- Measure the stock and enter its thickness in Job setup. Z0 is on the bed under it, so every depth counts from that thickness.',
    '- Set X0 Y0 at the lower-left corner and Z0 on the bed, and tick "Air cut" in each operation for a first run.',
  ].join('\n');
}

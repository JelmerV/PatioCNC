// The sheets of the box as PatioCNC projects (.patio), one per sheet, with the tools and the operations in cutting order.
const um = v => Math.round(v * 1000);
const TOOLS = {
  small: { id: 'iris-3mm', name: '3 mm flat end mill', sys: 'mm', shape: 'flat', angle: 60, flutes: 2, dia: 3, flute: 15, rpm: 12000, feed: 700, plunge: 200, so: 40, pd: 1 },
  big: { id: 'iris-6mm', name: '6 mm flat end mill', sys: 'mm', shape: 'flat', angle: 60, flutes: 2, dia: 6, flute: 25, rpm: 10000, feed: 1000, plunge: 300, so: 45, pd: 3 },
};

/** The project of one of `box.parts`. No machine is named: PatioCNC uses the one the person has set up. */
export function project(box, part) {
  const loops = [];
  const ops = part.cuts.map((c, i) => {
    const thin = part.t < 9;
    for (const l of c.loops) {
      const pts = c.points ? Array.from({ length: 8 }, (_, k) => [l[0] + 0.2 * Math.cos(k * Math.PI / 4), l[1] + 0.2 * Math.sin(k * Math.PI / 4)]) : l;
      loops.push({ id: loops.length + 1, c: 1, op: i + 1, lay: i + 1, ...(c.points ? { pt: 1 } : l.round ? { cr: 1, el: 1 } : {}), pts: pts.flatMap(([x, y]) => [um(x), um(y)]) });
    }
    return { id: i + 1, name: c.name, p: { type: c.type, dir: 'climb', depth: Math.round(c.depth * 1000) / 1000, ramp: true, tool: TOOLS[c.tool].id, tabs: !!c.tabs, tabN: c.tabs || 4, tabW: thin ? 4 : 7, tabH: thin ? 1.2 : 3 } };
  });
  const used = new Set(part.cuts.map(c => c.tool));
  return {
    app: 'patio-cnc', v: 2, name: `Iris box: ${part.name}`,
    data: {
      stock: { w: part.w, h: part.h, t: part.t, mat: part.wood === 'dark' ? 'darkwood' : 'wood', zr: 'll', zm: 'top', zh: 0 },
      job: { safe: 5, air: false },
      ops, tools: Object.keys(TOOLS).filter(k => used.has(k)).map(k => TOOLS[k]), loops, groups: [], gcode: '', notes: notes(box, part),
      act: 1, oid: ops.length, sid: loops.length, layers: part.cuts.map((c, i) => ({ id: i + 1, name: c.name })),
    },
  };
}

/** What to have ready, for the notes and the page. */
export function shopping(b) {
  const o = b.options, rod = b.n * (b.pinL + 3);
  return [
    ...b.parts.map(p => `${p.count} × ${p.name.toLowerCase()}: ${p.wood} wood, ${p.w} × ${p.h} × ${p.t} mm`),
    `${b.n} pins of ${o.pin} mm brass rod, ${b.pinL} mm long (${Math.ceil(rod / 10)} cm of rod with the saw cuts)`,
    '4 small dome-head screws, about 2.5 × 16 mm; wood glue; paste wax',
  ];
}

export const STEPS = b => [
  'Try one pin and one runner on scrap first: the pin should press into the runner and its blade, the runner should slide freely in its groove. Change the pin size or the play if not.',
  'Cut all the sheets. The blades are cut face down, so the seats for the runners are on top. Sand off the tabs, but leave the straight edges of the blades straight.',
  `Glue the base, the ${b.options.walls === 1 ? 'wall ring' : `${b.options.walls} wall rings`} and the track plate (grooves up) on top of each other. Line up the insides, then sand the outside flush.`,
  'Glue a runner into the seat of every blade, with the pin through both to line them up. The pin ends flush with the bottom of the runner. Wipe off every drop of glue around the runner.',
  'Wax the grooves, the runners, the edges and both faces of the blades. Lay the blades in with their runners in the grooves and push them to the middle: they close to a star.',
  'Lower the twist ring over the pins. It must turn by hand now; if not, find the tight blade and take a little off its edges.',
  `Put the cover ring on, drill ${b.options.thin >= 6 ? '1.8' : '1.5'} mm pilot holes through its four holes and screw it down. Do not glue it: that way the lid can come apart again.`,
];

function notes(b, part) {
  const deg = Math.round(b.turnBy * 180 / Math.PI), extra = {
    base: 'The floor of the box, a plain disc.',
    wall: `Cut this file ${b.options.walls} ${b.options.walls === 1 ? 'time' : 'times'}.`,
    track: `The recess is ${b.z.recess} mm deep and the grooves ${b.z.groove} mm deeper; ${b.z.floor} mm stays under them. The depths assume wood of exactly ${part.t} mm: measure yours. The first passes of the grooves run through the empty recess.`,
    ring: 'The slots go through the full thickness with the 3 mm end mill: its cutting edge must be at least that long.',
    cover: 'Holes of 3 mm for the screws.',
    blades: 'Cut face down: the good side goes on the spoilboard. The grain should run along X, so that it runs along every blade to its tip.',
  };
  return [
    `IRIS BOX: ${part.name.toUpperCase()} (sheet ${b.parts.indexOf(part) + 1} of ${b.parts.length})`,
    `A round box of ${2 * b.outer} x ${b.height} mm. Twist the ring on top ${deg} degrees and ${b.n} wooden blades open to a hole of ${b.options.opening} mm. Made with the iris box generator of the PatioCNC gallery.`,
    '', 'This sheet', `- ${part.w} x ${part.h} x ${part.t} mm, ${part.wood} wood. ${extra[part.id]}`, ...part.cuts.map((c, i) => `${i + 1}. ${c.name}`),
    '', 'What you need for the whole box', ...shopping(b).map(l => `- ${l}`),
    '', 'Putting it together', ...STEPS(b).map((l, i) => `${i + 1}. ${l}`),
    '', 'Before cutting for real',
    `- PatioCNC uses your own machine for this project. It needs at least ${part.w} x ${part.h} mm of travel (File > Machines). Check the tools, feeds and depths too.`,
    '- Set X0 Y0 at the lower-left corner and Z0 on the top of the stock, and tick "Air cut" in each operation for a first run.',
  ].join('\n');
}

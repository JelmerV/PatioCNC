#!/usr/bin/env node
// Writes the sheets of a clamp rack for your own clamps. Run with --help for the options.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { files } from './files.mjs';
import { rowText, shopping } from './project.mjs';
import { CLAMPS, DEFAULTS as D, PLACES, rack, TYPES } from './rack.mjs';

const list = CLAMPS.map(c => `${c.count}x ${c.type} ${c.length} @ ${c.place}`).join(', ');
const HELP = `Usage: node clamp-rack.mjs [options]

  --clamps LIST  what hangs where, as "COUNTx KIND CAPACITY @ ROW", with commas between
                 kinds: ${Object.keys(TYPES).join(', ')}
                 rows: ${PLACES.join(', ')} (1 is the top row)
                 (${list})
  --sizes LIST   your own measures, such as "parallel.space=65, f.barW=30"
                 measures: barW, barT (bar), space, head, behind, tail; rack.mjs says what they are
  --width MM     between the ends (${D.width})
  --thick MM     the plywood, measured (${D.thick})
  --sheetL MM, --sheetW MM   the size of a sheet (${D.sheetL}, ${D.sheetW})
  --casters MM   height of the casters, 0 for none (${D.casters})
  --cutter MM    the end mill (${D.cutter})
  --play MM      how much wider a mortise is than its tenon (${D.play})
  --out FOLDER   where to write the files (clamp-rack)

Example: node clamp-rack.mjs --width 800 --clamps "10x f 600 @ front 1, 10x hand 300 @ back 1" --out small-rack
`;
const items = s => s.split(',').map(l => l.trim()).filter(Boolean);
function clamps(s) {
  return items(s).map(l => {
    const m = /^(\d+)\s*x\s*(\w+)\s+([\d.]+)\s*@\s*(front|back)\s*(\d)$/i.exec(l);
    if (!m) throw new Error(`Cannot read “${l}”: write it like “8x f 600 @ front 1”.`);
    return { count: m[1], type: m[2].toLowerCase(), length: m[3], place: `${m[4].toLowerCase()} ${m[5]}` };
  });
}
function sizes(s) {
  const types = {};
  for (const l of items(s)) {
    const m = /^(\w+)\.(barW|barT|space|head|behind|tail)\s*=\s*([\d.]+)$/.exec(l);
    if (!m || !TYPES[m[1]]) throw new Error(`Cannot read “${l}”: write it like “parallel.space=65”.`);
    (types[m[1]] ??= {})[m[2]] = m[3];
  }
  return types;
}
const text = { type: 'string' };
try {
  const { values: v } = parseArgs({ options: { ...Object.fromEntries([...Object.keys(D), 'clamps', 'sizes', 'out'].map(k => [k, text])), help: { type: 'boolean', short: 'h' } } });
  if (v.help) { console.log(HELP); process.exit(0); }
  const b = rack({ ...v, clamps: v.clamps === undefined ? undefined : clamps(v.clamps), types: v.sizes ? sizes(v.sizes) : undefined }), out = v.out ?? 'clamp-rack';
  mkdirSync(join(out, 'svg'), { recursive: true });
  for (const [name, body] of files(b)) writeFileSync(join(out, name), body);
  console.log(`${out}: a rack of ${Math.round(b.size.x)} x ${Math.round(b.size.y)} x ${Math.round(b.size.z)} mm.\n${[...rowText(b), ...shopping(b)].map(l => `- ${l}`).join('\n')}`);
} catch (e) {
  console.error(`${e.message}\nSee --help.`);
  process.exit(1);
}

#!/usr/bin/env node
// Makes an iris box to size: a PatioCNC project and an SVG for every sheet. Needs Node 18.3 or newer and nothing else.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseArgs } from 'node:util';
import { box, DEFAULTS as D } from './box.mjs';
import { files } from './files.mjs';
import { shopping } from './project.mjs';

const HELP = `Usage: node iris-box.mjs [options]     (all sizes in mm)

  --opening MM   the hole when it is open, 50 to 160 (${D.opening})
  --blades N     6, 8 or 10 (${D.blades})
  --walls N      wall rings between the base and the lid, 1 to 4 (${D.walls})
  --thick MM     wood of the walls and the track plate: measure it (${D.thick})
  --ring MM      wood of the twist ring (${D.ring})
  --thin MM      wood of the base, the blades, the runners and the cover (${D.thin})
  --pin MM       brass rod for the pins (${D.pin})
  --play MM      how much wider the grooves and slots are than what slides in them (${D.play})
  --out FOLDER   where to write the files (iris-box)

Example: node iris-box.mjs --opening 60 --blades 10 --thin 5.8 --out small-box
`;
const text = { type: 'string' };
try {
  const { values: v } = parseArgs({ options: { ...Object.fromEntries([...Object.keys(D), 'out'].map(k => [k, text])), help: { type: 'boolean', short: 'h' } } });
  if (v.help) { console.log(HELP); process.exit(0); }
  const b = box(v), out = v.out ?? 'iris-box';
  mkdirSync(join(out, 'svg'), { recursive: true });
  for (const [name, body] of files(b)) writeFileSync(join(out, name), body);
  console.log(`${out}: a box of ${2 * b.outer} x ${b.height} mm that opens to ${b.options.opening} mm.\n${shopping(b).map(l => `- ${l}`).join('\n')}`);
} catch (e) {
  console.error(`${e.message}\nSee --help.`);
  process.exit(1);
}

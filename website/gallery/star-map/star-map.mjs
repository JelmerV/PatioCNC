#!/usr/bin/env node
// Makes a star map for a place and a time: an SVG and a PatioCNC project. Needs Node 18 or newer and nothing else.
import { writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { chart, DEFAULTS } from './chart.mjs';
import { project } from './project.mjs';
import { svg } from './svg.mjs';

const HELP = `Usage: node star-map.mjs [options]

  --lat, --lon DEGREES   the place, north and east positive (${DEFAULTS.lat}, ${DEFAULTS.lon})
  --date, --time         local date and time there (${DEFAULTS.date} ${DEFAULTS.time})
  --zone ZONE            its time zone: Europe/London, or +01:00 (${DEFAULTS.zone})
  --place NAME           its name, for the caption (${DEFAULTS.place})
  --title TEXT           the words along the top (${DEFAULTS.title})
  --caption TEXT         the words along the bottom (place, date and time)
  --size MM              diameter of the board (${DEFAULTS.size})
  --thickness MM         of the stock (${DEFAULTS.thickness})
  --faintest MAG         faintest star, 3 to 5.5 (${DEFAULTS.faintest})
  --pins 3|1/8|none      brass rod for the brightest stars: 3 mm, 1/8 inch, or carved like the others (${DEFAULTS.pins})
  --no-lines, --no-moon  leave out the constellation lines, the Moon
  --out NAME             writes NAME.patio, NAME.svg and NAME-finished.svg (star-map)

Example: node star-map.mjs --lat=-33.8688 --lon=151.2093 --zone Australia/Sydney --place Sydney --date 2026-06-20 --time 20:30
`;

const text = { type: 'string' }, flag = { type: 'boolean' };
try {
  const { values: v } = parseArgs({
    options: {
      lat: text, lon: text, date: text, time: text, zone: text, place: text, title: text, caption: text, size: text, thickness: text, faintest: text,
      pins: text, out: text, 'no-lines': flag, 'no-moon': flag, help: { ...flag, short: 'h' },
    },
  });
  if (v.help) { console.log(HELP); process.exit(0); }
  if ((v.lat || v.lon) && !(v.lat && v.lon && v.zone)) throw new Error('Give --lat, --lon and --zone together.');
  const board = chart({ ...v, place: v.place ?? (v.lat ? '' : undefined), lines: !v['no-lines'], moon: !v['no-moon'] });
  const out = (v.out ?? 'star-map').replace(/\.(patio|svg)$/, '');
  writeFileSync(`${out}.patio`, JSON.stringify(project(board)));
  writeFileSync(`${out}.svg`, svg(board));
  writeFileSync(`${out}-finished.svg`, svg(board, 'finished'));
  console.log(`${out}.patio, ${out}.svg and ${out}-finished.svg: ${board.stars.length + board.pins.length} stars and planets, ${board.lines.length} lines.`);
  board.notes.forEach(n => console.log(n));
} catch (e) {
  console.error(`${e.message}\nSee --help.`);
  process.exit(1);
}

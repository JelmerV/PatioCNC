// The star map generator (website/gallery/star-map/): node --test tests/star-map.test.mjs
// tests/star_map.rs checks that PatioCNC opens and cuts what it writes.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { chart, DIMPLES } from '../website/gallery/star-map/chart.mjs';
import { project } from '../website/gallery/star-map/project.mjs';
import { svg } from '../website/gallery/star-map/svg.mjs';
import { skyAt, instant } from '../website/gallery/star-map/sky.mjs';
import { CITIES } from '../website/gallery/star-map/cities.mjs';
import { STARS } from '../website/gallery/star-map/stars.mjs';

const published = name => readFileSync(new URL(`../website/gallery/${name}`, import.meta.url), 'utf8');
const apart = (a, b) => Math.acos(Math.min(1, a.reduce((s, v, i) => s + v * b[i], 0))) * 180 / Math.PI;
const toward = (alt, az) => [Math.cos(alt) * Math.sin(az), Math.cos(alt) * Math.cos(az), Math.sin(alt)];

test('the published example is what the generator writes', () => {
  const b = chart();
  assert.equal(JSON.stringify(project(b)), published('star-map.project.json'));
  assert.equal(svg(b), published('star-map.svg'));
});

test('the sky agrees with an ephemeris', () => {
  // altitude and azimuth in radians without refraction, and the lit part of the Moon, from PyEphem
  const cases = JSON.parse(readFileSync(new URL('fixtures/star-map-sky.json', import.meta.url)));
  for (const c of cases) {
    const sky = skyAt(new Date(c.time), c.lat, c.lon);
    const near = (dir, [alt, az], most, what) => assert.ok(apart(dir, toward(alt, az)) < most, `${what} at ${c.time}: ${apart(dir, toward(alt, az))} degrees off`);
    near(sky.stars[0].dir, c.Sirius, 0.02, 'Sirius');
    near(sky.sun, c.Sun, 0.05, 'the Sun');
    near(sky.moon.dir, c.Moon, 0.4, 'the Moon');
    assert.ok(Math.abs(sky.moon.lit - c.lit) < 0.02);
    for (const p of sky.planets) near(p.dir, c[p.name], 0.3, p.name);
  }
});

test('local times follow the clock changes', () => {
  assert.equal(instant('2026-01-26', '21:00', 'Europe/London').toISOString(), '2026-01-26T21:00:00.000Z');
  assert.equal(instant('2026-07-01', '00:30', 'Europe/London').toISOString(), '2026-06-30T23:30:00.000Z');
  assert.equal(instant('2026-03-29', '03:30', 'Europe/Amsterdam').toISOString(), '2026-03-29T01:30:00.000Z');
  assert.equal(instant('2026-01-26', '21:00', '-03:30').toISOString(), '2026-01-27T00:30:00.000Z');
});

test('stars never touch and stay inside the horizon, wherever and whenever', () => {
  for (const [i, [place, lat, lon, zone]] of CITIES.entries()) {
    const b = chart({ place, lat, lon, zone, date: `20${10 + i % 40}-0${1 + i % 9}-1${i % 10}`, time: `${i % 24}:15`, size: [240, 360, 600][i % 3], pins: ['3', '1/8', 'none'][i % 3] });
    const ringed = new Set(b.planets), all = [...b.pins.map(p => ({ ...p, r: ringed.has(p) ? b.planetR : b.pinR })), ...b.stars];
    assert.ok(all.length > 150, place);
    all.forEach((p, k) => {
      assert.ok(Math.hypot(p.x - b.centre, p.y - b.centre) + p.r < b.field, place);
      for (const q of all.slice(k + 1)) assert.ok(Math.hypot(p.x - q.x, p.y - q.y) > p.r + q.r + 0.39, place);
      if (b.moon) assert.ok(Math.hypot(p.x - b.moon.x, p.y - b.moon.y) > p.r + b.moon.r, place);
    });
    for (const t of b.texts) for (const p of t.loops.flat()) {
      const r = Math.hypot(p[0] - b.centre, p[1] - b.centre);
      assert.ok(r < b.size / 2 - 3 && r > b.rings[1], `${place}: ${t.content}`);
    }
  }
});

test('north is up and east is on the left; Orion keeps three stars in his belt', () => {
  const b = chart({ moon: false }), up = i => b.sky.stars[i].dir;
  const find = (ra, dec) => { for (let i = 0; i < STARS.length; i += 3) if (Math.hypot(STARS[i] / 100 - ra, STARS[i + 1] / 100 - dec) < 0.05) return i / 3; };
  const belt = [[83.00, -0.30], [84.05, -1.20], [85.19, -1.94]].map(p => up(find(...p)));
  const at = d => [b.centre - d[0] * b.field / (1 + d[2]), b.centre + d[1] * b.field / (1 + d[2])];
  for (const d of belt) assert.ok(b.stars.some(s => Math.hypot(s.x - at(d)[0], s.y - at(d)[1]) < 0.01));
  const [polarX, polarY] = at(up(find(37.95, 89.26)));
  assert.ok(Math.abs(polarX - b.centre) < 3 && polarY > b.centre);
  const east = b.sky.stars.find(s => s.dir[0] > 0.9 && s.dir[2] > 0);
  assert.ok(at(east.dir)[0] < b.centre);
});

test('a crescent is carved, a fuller Moon inlaid, and wrong input is explained', () => {
  const crescent = chart({ date: '2026-01-21', time: '18:00' }), names = project(crescent).data.ops.map(o => o.name);
  assert.ok(crescent.moon && !crescent.moon.inlay && !names.some(n => n.startsWith('Moon')));
  assert.equal(chart({ title: '', caption: 'A & B <3' }).texts.length, 5);
  assert.match(svg(chart({ caption: 'A & B <3' })), /A &amp; B &lt;3/);
  assert.equal(new Set(project(chart({ pins: 'none' })).data.tools.map(t => t.id)).size, 3);
  for (const [bad, message] of [[{ lat: 91 }, /Latitude/], [{ lon: '' }, /Longitude/], [{ zone: 'Mars/Base' }, /time zone/], [{ date: '2026-02-30' }, /There is no/],
    [{ date: '1492-10-12' }, /1900/], [{ zone: '+99:00' }, /time zone/], [{ time: '21:00xyz' }, /Give the date/], [{ pins: 'toString' }, /Pins/], [{ size: 50 }, /Diameter/], [{ pins: '7' }, /Pins/]]) assert.throws(() => chart(bad), message);
  assert.ok(DIMPLES.every((d, i) => !i || d.dia < DIMPLES[i - 1].dia));
});

test('what is left off the board is said', () => {
  // the great conjunction: Saturn stood a tenth of a degree from Jupiter
  const b = chart({ date: '2020-12-21', time: '17:30' });
  assert.ok(b.planets.some(p => p.name === 'Jupiter') && !b.planets.some(p => p.name === 'Saturn'));
  assert.ok(b.notes.some(n => /No room for Saturn/.test(n)), b.notes.join(' '));
  assert.match(project(b).data.notes, /No room for Saturn/);
  assert.ok(!chart().notes.some(n => /No room/.test(n)));
  // letters the font does not have: named, and no empty text in the project
  const kanji = chart({ title: '星空 TOKYO', caption: '東京' });
  assert.ok(kanji.notes.some(n => /no 星 空 東 京,/.test(n)), kanji.notes.join(' '));
  assert.deepEqual(kanji.texts.slice(4).map(t => t.content.trim()), ['TOKYO']);
  assert.ok(kanji.texts.every(t => t.loops.length));
  // an accent typed as a character of its own is the same letter
  assert.equal(chart({ title: 'Cafe\u0301' }).texts[4].content, 'CAFÉ');
});

test('the last evening the form allows works in every zone', () => {
  assert.equal(chart({ date: '2050-12-31', time: '23:00', zone: 'America/New_York' }).options.when.getUTCFullYear(), 2051);
  assert.throws(() => chart({ date: '2051-01-01', time: '01:00', zone: 'Asia/Tokyo' }), /1900/);
});

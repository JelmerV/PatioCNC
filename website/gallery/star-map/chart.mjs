// Turns the sky into a board: holes, dimples, lines, lettering and the Moon, in mm with the origin at the stock's lower left corner.
import { FIGURES } from './stars.mjs';
import { FONT } from './font.mjs';
import { skyAt, instant } from './sky.mjs';

const { PI, sin, cos, tan, acos, atan2, sqrt, hypot, ceil, min, max } = Math;

export const DEFAULTS = {
  place: 'Greenwich', lat: 51.4779, lon: 0, zone: 'Europe/London', date: '2026-01-26', time: '21:00',
  title: 'Under the same stars', caption: '', size: 360, thickness: 18, faintest: 4.8, pins: '3', lines: true, moon: true,
};

/** Dimples pressed by a 60 degree V-bit: the width at the surface, and the faintest magnitude that gets it. */
export const DIMPLES = [{ dia: 2.6, mag: 2 }, { dia: 2, mag: 3 }, { dia: 1.5, mag: 4 }, { dia: 1, mag: 9 }];
/** Stars this bright, and the planets, get a pin. */
const PIN_MAG = 1.5;
/** The brightest stars when there are no pins. */
const BRIGHT = { dia: 3.4 };
/** Uncut wood kept between two stars, and between a star and a line, mm. */
const WEB = 0.4, GAP = 0.9;
const MARGIN = 10;
/** A planet has a ring this far outside its pin. */
const RING = 1.3;

const PIN_SIZES = { 3: 3, 3.175: 3.175, '1/8': 3.175, none: 0 };

/** Checks and completes the options; throws an Error that says what is wrong. */
export function options(given = {}) {
  const o = { ...DEFAULTS, ...Object.fromEntries(Object.entries(given).filter(([, v]) => v !== undefined)) };
  const range = (k, lo, hi, what) => {
    o[k] = o[k] === '' ? NaN : Number(o[k]);
    if (!(o[k] >= lo && o[k] <= hi)) throw new Error(`${what} must be between ${lo} and ${hi}.`);
  };
  range('lat', -90, 90, 'Latitude');
  range('lon', -180, 180, 'Longitude');
  range('size', 240, 900, 'Diameter (mm)');
  range('thickness', 12, 40, 'Thickness (mm)');
  range('faintest', 3, 5.5, 'Faintest star');
  if (!Object.hasOwn(PIN_SIZES, o.pins)) throw new Error('Pins must be 3, 1/8 or none.');
  o.pinDia = PIN_SIZES[o.pins];
  try { o.when = instant(o.date, o.time, o.zone); } catch (e) {
    throw e instanceof RangeError ? new Error(`Unknown time zone "${o.zone}": use a name such as Europe/London, or +01:00.`) : e;
  }
  const year = Number(o.date.slice(0, 4)); // the local one: New Year's Eve of 2050 is 2051 in UTC west of Greenwich
  if (year < 1900 || year > 2050) throw new Error('The date must be between 1900 and 2050.');
  if (!o.caption) {
    const [y, m, d] = o.date.split('-').map(Number);
    const month = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'][m - 1];
    o.caption = [o.place, `${d} ${month} ${y}`, o.time].filter(Boolean).join('  ·  ');
  }
  return o;
}

/** An outline in whole micrometres as PatioCNC's union leaves it: turned round, no point in line with its neighbours, the lowest (then rightmost) first. */
function tidy(loop) {
  let p = [...loop].reverse(), n;
  do {
    n = p.length;
    p = p.filter((b, i) => { const a = p.at(i - 1); return a[0] !== b[0] || a[1] !== b[1]; });
    p = p.filter((b, i) => { const a = p.at(i - 1), c = p[(i + 1) % p.length]; return (b[0] - a[0]) * (c[1] - b[1]) !== (b[1] - a[1]) * (c[0] - b[0]); });
  } while (p.length !== n && p.length > 2);
  let first = 0;
  p.forEach((q, i) => { if (q[1] < p[first][1] || (q[1] === p[first][1] && q[0] > p[first][0])) first = i; });
  return [...p.slice(first), ...p.slice(0, first)];
}

/** `text` on a circle, exactly as PatioCNC's own text tool sets it, so "Edit text" in the program finds it in its place. */
export function arcText(text, size, spacing, centre, r, deg, inside) {
  const scale = size / FONT.cap;
  const letters = [...text].filter(ch => FONT.glyphs[ch]);
  const advance = ch => FONT.glyphs[ch][0] * scale + spacing;
  const width = letters.reduce((s, ch) => s + advance(ch), -spacing);
  const phi = deg * PI / 180, loops = [];
  let x = -width / 2;
  for (const ch of letters) {
    const c = FONT.glyphs[ch][1].split(' ').filter(Boolean);
    let cur = [];
    const at = i => [x + Number(c[i]) * scale, Number(c[i + 1]) * scale];
    const curve = (n, f) => { for (let i = 1; i <= n; i++) cur.push(f(i / n)); };
    const steps = (...p) => min(40, max(3, ceil(p.slice(1).reduce((s, q, i) => s + hypot(q[0] - p[i][0], q[1] - p[i][1]), 0) / 0.12)));
    const flush = () => { const l = tidy(cur.map(p => p.map(v => Math.round(v * 1000)))); if (l.length > 2) loops.push(l); cur = []; };
    for (let i = 0; i < c.length;) {
      const a = cur.at(-1), k = c[i++];
      if (k === 'M') { flush(); cur.push(at(i)); i += 2; }
      else if (k === 'L') { cur.push(at(i)); i += 2; }
      else if (k === 'Q') {
        const p = at(i), b = at(i + 2); i += 4;
        curve(steps(a, p, b), t => [0, 1].map(j => (1 - t) ** 2 * a[j] + 2 * (1 - t) * t * p[j] + t * t * b[j]));
      } else {
        const p = at(i), q = at(i + 2), b = at(i + 4); i += 6;
        curve(steps(a, p, q, b), t => [0, 1].map(j => (1 - t) ** 3 * a[j] + 3 * (1 - t) ** 2 * t * p[j] + 3 * (1 - t) * t * t * q[j] + t ** 3 * b[j]));
      }
    }
    flush();
    x += advance(ch);
  }
  const left = l => l.reduce((m, p) => min(m, p[0]), Infinity);
  loops.sort((a, b) => left(a) - left(b));
  const bent = loops.map(um => {
    const out = [], loop = um.map(p => p.map(v => v / 1000));
    loop.forEach((a, i) => {
      const b = loop[(i + 1) % loop.length], n = max(1, ceil(hypot(b[0] - a[0], b[1] - a[1]) / 0.3));
      for (let k = 0; k < n; k++) {
        const s = a[0] + (b[0] - a[0]) * k / n, h = a[1] + (b[1] - a[1]) * k / n;
        const th = inside ? phi + s / r : phi - s / r, rad = inside ? r - h : r + h;
        out.push([centre[0] + rad * cos(th), centre[1] + rad * sin(th)]);
      }
    });
    return out;
  });
  return { content: letters.join(''), flat: loops, size, spacing, radius: r, deg, inside, width, loops: bent };
}

/** The text as large as it can be, at most `size`, within `most` mm of the circle. */
function fitted(text, size, most, ...rest) {
  const t = arcText(text, size, size * 0.14, ...rest);
  if (t.width <= most) return t;
  const s = size * most / t.width;
  return arcText(text, s, s * 0.14, ...rest);
}

/** The stretches of the segment a-b outside all `discs` ({x, y, r}) and inside the circle `inside`. */
function visible(a, b, discs, inside) {
  const len = hypot(b[0] - a[0], b[1] - a[1]), u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
  const hit = d => {
    const s = (d.x - a[0]) * u[0] + (d.y - a[1]) * u[1], off = hypot(a[0] + s * u[0] - d.x, a[1] + s * u[1] - d.y);
    if (off >= d.r) return null;
    const h = sqrt(d.r * d.r - off * off);
    return [s - h, s + h];
  };
  const keep = hit(inside);
  if (!keep) return [];
  let parts = [[max(0, keep[0]), min(len, keep[1])]];
  for (const d of discs) {
    const h = hit(d);
    if (h) parts = parts.flatMap(([s, e]) => [[s, min(e, h[0])], [max(s, h[1]), e]].filter(p => p[1] > p[0]));
  }
  return parts.filter(([s, e]) => e - s > 1.2).map(p => p.map(s => [a[0] + s * u[0], a[1] + s * u[1]]));
}

const circle = (x, y, r, n = max(48, ceil(2 * PI * r / 0.4))) => Array.from({ length: n }, (_, i) => [x + r * cos(2 * PI * i / n), y + r * sin(2 * PI * i / n)]);

/** The board for these options. See `project.mjs` for how each part is cut. */
export function chart(given) {
  const o = options(given), sky = skyAt(o.when, o.lat, o.lon);
  const R = o.size / 2, k = o.size / 360, c = R + MARGIN;
  const field = R - 40 * k;
  // looking up, with north at the top: east is on the left. Stereographic, so constellations keep their shapes.
  const place = d => { const q = field / (1 + d[2]); return [c - d[0] * q, c + d[1] * q]; };
  const inField = (p, r) => hypot(p[0] - c, p[1] - c) + r < field - 0.8;
  const discs = [];
  const notes = [];

  // the Moon, where it stood and lit as it was; ten times its size in the sky, or nobody would see its shape
  let moon = null;
  const up = sky.moon.dir[2] > 0;
  if (o.moon && up && sky.moon.lit > 0.03) {
    const r = 12 * k;
    let [x, y] = place(sky.moon.dir);
    const out = hypot(x - c, y - c), most = field - r - 2;
    if (out > most) { x = c + (x - c) * most / out; y = c + (y - c) * most / out; }
    const at = place(sky.moon.dir), to = place(sky.moon.dir.map((v, i) => v + 0.01 * sky.moon.towardsSun[i]));
    const face = atan2(to[1] - at[1], to[0] - at[0]), lit = sky.moon.lit;
    const put = (u, v) => [x + u * cos(face) - v * sin(face), y + u * sin(face) + v * cos(face)];
    const n = 90, limb = [], shade = [], dark = [];
    for (let i = 0; i <= n; i++) {
      const t = -PI / 2 + PI * i / n;
      limb.push(put(r * cos(t), r * sin(t)));
      dark.push(put(-r * cos(t), r * sin(t)));
      if (i && i < n) shade.unshift(put(r * (1 - 2 * lit) * cos(t), r * sin(t)));
    }
    // a crescent is too thin to inlay: the V-bit carves it instead
    const inlay = lit >= 0.3;
    moon = { x, y, r, lit, inlay, shape: lit > 0.985 ? circle(x, y, r) : [...limb, ...shade], dark: lit > 0.97 ? null : dark };
    discs.push({ x, y, r: r + 1 });
  } else if (o.moon) notes.push(up ? 'The Moon was new, so there is none on the board.' : 'The Moon was below the horizon, so there is none on the board.');

  // brightest first: a star too close to a brighter one gets a smaller dimple, or none
  const pins = [], stars = [];
  const fits = (p, r) => inField(p, r) && discs.every(d => hypot(d.x - p[0], d.y - p[1]) >= d.r + r + WEB);
  const pinR = o.pinDia ? o.pinDia / 2 : BRIGHT.dia / 2;
  const pin = (dir, name) => {
    const p = dir[2] > 0 && place(dir), r = pinR + (name ? RING : 0);
    if (!p || !fits(p, r)) return false;
    pins.push({ x: p[0], y: p[1], name });
    discs.push({ x: p[0], y: p[1], r });
    return true;
  };
  const crowded = sky.planets.filter(pl => pl.dir[2] > 0 && !pin(pl.dir, pl.name)).map(pl => pl.name);
  if (crowded.length) notes.push(`No room for ${crowded.join(' and ')}: too close to the horizon, the Moon or another planet.`);
  // bright neighbours share the room between them, so Orion's belt stays three stars
  const bright = sky.stars.filter(s => s.dir[2] > 0 && s.mag <= 3.5).map(s => ({ s, p: place(s.dir) }));
  const room = (s, p) => s.mag > 3.5 ? Infinity : min(...bright.map(b => b.s === s ? Infinity : (hypot(b.p[0] - p[0], b.p[1] - p[1]) - WEB) / 2));
  const inFigure = new Set(o.lines ? FIGURES.flatMap(([, lines]) => lines.flat()) : []);
  sky.stars.forEach((s, i) => {
    if (s.dir[2] <= 0 || (s.mag > o.faintest && !inFigure.has(i))) return;
    if (s.mag <= PIN_MAG && pin(s.dir, '')) return;
    const p = place(s.dir), most = room(s, p);
    for (let cls = DIMPLES.findIndex(d => s.mag <= d.mag); cls < DIMPLES.length; cls++) {
      const r = DIMPLES[cls].dia / 2;
      if ((r <= most || cls === DIMPLES.length - 1) && fits(p, r)) { const d = { x: p[0], y: p[1], r, cls }; stars.push(d); discs.push(d); return; }
    }
  });
  const planets = pins.filter(p => p.name);

  const lines = [];
  if (o.lines) {
    const clear = discs.map(d => ({ ...d, r: d.r + (d === discs[0] && moon ? 0.4 : GAP) }));
    const inside = { x: c, y: c, r: field - 0.8 }, seen = new Set();
    for (const [, figure] of FIGURES) for (const line of figure) for (let i = 1; i < line.length; i++) {
      const [a, b] = [line[i - 1], line[i]], key = a < b ? `${a} ${b}` : `${b} ${a}`;
      const [da, db] = [sky.stars[a].dir, sky.stars[b].dir];
      if (seen.has(key) || a === b || max(da[2], db[2]) <= 0 || min(da[2], db[2]) < -0.7) continue;
      seen.add(key);
      lines.push(...visible(place(da), place(db), clear, inside));
    }
  }

  const ring = [field + 1.5 * k, field + 6 * k];
  const ticks = [];
  for (let a = 0; a < 360; a += 5) {
    const t = a * PI / 180, r1 = a % 30 ? ring[0] + (a % 10 ? 1.6 : 2.8) * k : ring[1];
    ticks.push([[c + ring[0] * cos(t), c + ring[0] * sin(t)], [c + r1 * cos(t), c + r1 * sin(t)]]);
  }
  const small = 5 * k, band = ring[1] + 3 * k;
  const points = [['N', 90], ['E', 180], ['S', 270], ['W', 0]].map(([t, deg]) => arcText(t, small, 0, [c, c], deg === 270 ? band + small : band, deg, deg === 270));
  const big = 8 * k, base = R - 10 * k - big;
  const texts = [...points];
  // composed: an accent typed as a character of its own is not in the font
  const words = s => s.trim().normalize('NFC').toUpperCase();
  const title = words(o.title), caption = words(o.caption);
  const lost = [...new Set(title + caption)].filter(ch => ch.trim() && !FONT.glyphs[ch]);
  if (lost.length) notes.push(`The lettering has no ${lost.join(' ')}, so the board leaves ${lost.length > 1 ? 'them' : 'it'} out.`);
  const legible = s => [...s].some(ch => ch.trim() && FONT.glyphs[ch]);
  if (legible(title)) texts.push(fitted(title, big, base * 2.5, [c, c], base, 90, false));
  if (legible(caption)) texts.push(fitted(caption, big * 0.7, base * 2.5, [c, c], base + big * 0.85, 270, true));

  const sunUp = sky.altitude(sky.sun);
  if (sunUp > -6) notes.push(sunUp > 0 ? 'The Sun was up: these stars were overhead, but hidden by daylight.' : 'It was still twilight: only the brightest of these stars could be seen.');
  return {
    options: o, sky, notes, size: o.size, stock: o.size + 2 * MARGIN, centre: c, field, moon, pins, pinR, planets, planetR: pinR + RING, stars, lines, rings: ring, ticks, texts,
    outline: circle(c, c, R),
  };
}

/** What a 60 degree V-bit must go down to leave a dimple `dia` wide. */
export const dimpleDepth = dia => dia / 2 / tan(PI / 6);

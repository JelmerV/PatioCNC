// Where the stars, the Moon and the bright planets stand above a place at a moment.
// Good to a few tenths of a degree between 1900 and 2050 (less than a millimetre on the board); not for navigation.
// Left out: refraction, and the stars' own motion since 2000 (under 0.1 degree for all but a few faint ones).
import { STARS } from './stars.mjs';

const RAD = Math.PI / 180;
const { sin, cos, atan2, asin, acos, sqrt, hypot } = Math;
const sind = d => sin(d * RAD), cosd = d => cos(d * RAD);
const unit = (lon, lat) => [cosd(lat) * cosd(lon), cosd(lat) * sind(lon), sind(lat)];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const minus = (a, b) => a.map((v, i) => v - b[i]);
const norm = a => { const l = hypot(...a); return a.map(v => v / l); };
const rotX = ([x, y, z], d) => [x, y * cosd(d) - z * sind(d), y * sind(d) + z * cosd(d)];
const rotZ = ([x, y, z], d) => [x * cosd(d) - y * sind(d), x * sind(d) + y * cosd(d), z];

/** Minutes a time zone is ahead of UTC at an instant. `zone` is a name (Europe/London) or an offset (+02:00). */
export function offsetMinutes(zone, ms) {
  const m = /^(?:UTC|GMT)?([+-])(\d{1,2}):?(\d{2})?$/i.exec(zone.trim());
  if (m) {
    const ahead = Number(m[2]) * 60 + Number(m[3] || 0);
    if (ahead > 14 * 60 || Number(m[3] || 0) > 59) throw new RangeError(`no zone is ${zone} from UTC`);
    return m[1] === '-' ? -ahead : ahead;
  }
  const f = new Intl.DateTimeFormat('en-US', {
    timeZone: zone.trim(), hourCycle: 'h23', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric',
  });
  const p = Object.fromEntries(f.formatToParts(ms).map(x => [x.type, Number(x.value)]));
  return Math.round((Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second) - ms) / 60000);
}

/** The instant of a local date (2026-01-26) and time (21:00) in a zone. */
export function instant(date, time, zone) {
  const d = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date), t = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(time);
  if (!d || !t) throw new Error('Give the date as 2026-01-26 and the time as 21:00.');
  const wall = Date.UTC(+d[1], d[2] - 1, +d[3], +t[1], +t[2]);
  if (new Date(wall).toISOString().slice(0, 10) !== date || +t[1] > 23 || +t[2] > 59) throw new Error(`There is no ${date} ${time}.`);
  // the offset at the wall time read as UTC can be the one of the other side of a clock change: ask again at the answer
  let ms = wall - offsetMinutes(zone, wall) * 60000;
  ms = wall - offsetMinutes(zone, ms) * 60000;
  return new Date(ms);
}

// Mean elements of the planets (E. M. Standish, JPL, 1800 to 2050): a, e, i, L, longitude of perihelion, node, and their change per century.
const EARTH = [1.00000261, 0.01671123, -0.00001531, 100.46457166, 102.93768193, 0, 0.00000562, -0.00004392, -0.01294668, 35999.37244981, 0.32327364, 0];
const PLANETS = [
  ['Venus', [0.72333566, 0.00677672, 3.39467605, 181.9790995, 131.60246718, 76.67984255, 0.0000039, -0.00004107, -0.0007889, 58517.81538729, 0.00268329, -0.27769418]],
  ['Mars', [1.52371034, 0.0933941, 1.84969142, -4.55343205, -23.94362959, 49.55953891, 0.00001847, 0.00007882, -0.00813131, 19140.30268499, 0.44441088, -0.29257343]],
  ['Jupiter', [5.202887, 0.04838624, 1.30439695, 34.39644051, 14.72847983, 100.47390909, -0.00011607, -0.00013253, -0.00183714, 3034.74612775, 0.21252668, 0.20469106]],
  ['Saturn', [9.53667594, 0.05386179, 2.48599187, 49.95424423, 92.59887831, 113.66242448, -0.0012506, -0.00050991, 0.00193609, 1222.49362201, -0.41897216, -0.28867794]],
];

/** Heliocentric position in AU, ecliptic of J2000. */
function orbit(el, T) {
  const [a, e, i, L, W, N] = el.slice(0, 6).map((v, k) => v + el[k + 6] * T);
  const M = (L - W) % 360 * RAD;
  let E = M + e * sin(M);
  for (let k = 0; k < 8; k++) E -= (E - e * sin(E) - M) / (1 - e * cos(E));
  return rotZ(rotX(rotZ([a * (cos(E) - e), a * sqrt(1 - e * e) * sin(E), 0], W - N), i), N);
}

/** The Moon's ecliptic longitude, latitude (of date) and parallax, degrees (the low-precision series of the Astronomical Almanac). */
function moonEcliptic(T) {
  const lon = 218.32 + 481267.881 * T + 6.29 * sind(135 + 477198.87 * T) - 1.27 * sind(259.3 - 413335.36 * T) + 0.66 * sind(235.7 + 890534.22 * T)
    + 0.21 * sind(269.9 + 954397.74 * T) - 0.19 * sind(357.5 + 35999.05 * T) - 0.11 * sind(186.5 + 966404.03 * T);
  const lat = 5.13 * sind(93.3 + 483202.02 * T) + 0.28 * sind(228.2 + 960400.89 * T) - 0.28 * sind(318.3 + 6003.15 * T) - 0.17 * sind(217.6 - 407332.21 * T);
  const parallax = 0.9508 + 0.0518 * cosd(135 + 477198.87 * T) + 0.0095 * cosd(259.3 - 413335.36 * T) + 0.0078 * cosd(235.7 + 890534.22 * T) + 0.0028 * cosd(269.9 + 954397.74 * T);
  return [lon, lat, parallax];
}

/**
 * The sky over `lat`, `lon` (degrees, north and east positive) at a Date. Directions are unit vectors [east, north, up].
 * `stars` holds every star of the catalogue in its order, below the horizon too: the constellation figures refer to them by number.
 */
export function skyAt(date, lat, lon) {
  const days = date.getTime() / 86400000 + 2440587.5 - 2451545, T = days / 36525;
  const eps = 23.439291 - 0.0130042 * T;
  const lst = 280.46061837 + 360.98564736629 * days + 0.000387933 * T * T + lon;
  // equatorial of date to [east, north, up]
  const horizon = v => {
    const [x, y, z] = rotZ(v, -lst);
    return [y, z * cosd(lat) - x * sind(lat), z * sind(lat) + x * cosd(lat)];
  };
  const precess = v => {
    const [zeta, z, theta] = [(2306.2181 * T + 0.30188 * T * T) / 3600, (2306.2181 * T + 1.09468 * T * T) / 3600, (2004.3109 * T - 0.42665 * T * T) / 3600];
    const [a, b, c] = rotZ(v, zeta);
    return rotZ([a * cosd(theta) - c * sind(theta), b, a * sind(theta) + c * cosd(theta)], z);
  };
  const stars = [];
  for (let i = 0; i < STARS.length; i += 3) {
    stars.push({ dir: horizon(precess(unit(STARS[i] / 100, STARS[i + 1] / 100))), mag: STARS[i + 2] / 100 });
  }
  const earth = orbit(EARTH, T);
  const planets = PLANETS.map(([name, el]) => ({ name, dir: horizon(precess(rotX(norm(minus(orbit(el, T), earth)), 23.4392911))) }));
  const sun = horizon(precess(rotX(norm(earth.map(v => -v)), 23.4392911)));

  const [mlon, mlat, parallax] = moonEcliptic(T);
  const centre = horizon(rotX(unit(mlon, mlat), eps)); // from the centre of the Earth; from its surface the Moon stands up to a degree lower
  const dir = norm(minus(centre, [0, 0, sind(parallax)]));
  const elongation = acos(Math.min(1, Math.max(-1, dot(dir, sun))));
  const moon = { dir, lit: (1 - cos(elongation)) / 2, towardsSun: norm(minus(sun, dir.map(v => v * dot(sun, dir)))), waxing: sind(mlon - 180 - lonOf(earth)) > 0 };
  return { stars, planets, moon, sun, altitude: d => asin(d[2]) / RAD, azimuth: d => (atan2(d[0], d[1]) / RAD + 360) % 360 };
}
const lonOf = v => atan2(v[1], v[0]) / RAD;

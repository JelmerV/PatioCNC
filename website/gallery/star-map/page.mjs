// The form on ../star-map.html. Everything is worked out in the browser; nothing is sent anywhere.
import { chart, DEFAULTS } from './chart.mjs';
import { project } from './project.mjs';
import { svg } from './svg.mjs';
import { CITIES } from './cities.mjs';

const $ = id => document.getElementById(id);
const form = $('make'), f = form.elements;
let board = null;

CITIES.forEach(([name], i) => f.city.add(new Option(name, i)));
f.city.add(new Option('Somewhere else', ''));
const pick = i => { const [name, lat, lon, zone] = CITIES[i]; f.place.value = name; f.lat.value = lat; f.lon.value = lon; f.zone.value = zone; };
f.city.value = CITIES.findIndex(c => c[0] === DEFAULTS.place);
pick(f.city.value);
for (const k of ['date', 'time', 'title', 'size', 'thickness', 'faintest', 'pins']) f[k].value = DEFAULTS[k];

function draw() {
  try {
    const v = Object.fromEntries(['place', 'lat', 'lon', 'zone', 'date', 'time', 'title', 'caption', 'size', 'thickness', 'faintest', 'pins'].map(k => [k, f[k].value.trim()]));
    board = chart({ ...v, lines: f.lines.checked, moon: f.moon.checked });
    $('preview').innerHTML = svg(board, 'finished');
    const planets = board.planets.map(p => p.name).join(', ');
    $('facts').textContent = [
      `${board.stars.length + board.pins.length} stars and planets on a board of ${board.stock} × ${board.stock} × ${board.options.thickness} mm.`,
      planets && `Planets up: ${planets}.`, board.moon && `The Moon was ${Math.round(board.moon.lit * 100)}% lit.`, ...board.notes,
    ].filter(Boolean).join(' ');
    $('problem').textContent = '';
  } catch (e) {
    board = null;
    $('problem').textContent = e.message;
  }
  $('preview').classList.toggle('stale', !board);
  $('get-project').disabled = $('get-svg').disabled = !board;
}

function save(name, type, text) {
  const a = Object.assign(document.createElement('a'), { href: URL.createObjectURL(new Blob([text], { type })), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}
const fileName = () => `star-map-${board.options.place}-${board.options.date}`.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-');

let timer;
form.addEventListener('input', e => {
  if (e.target === f.city && f.city.value) pick(f.city.value);
  if (['lat', 'lon', 'zone'].includes(e.target.name)) f.city.value = '';
  clearTimeout(timer);
  timer = setTimeout(draw, 150);
});
form.addEventListener('submit', e => e.preventDefault());
$('get-project').addEventListener('click', () => { draw(); if (board) save(`${fileName()}.patio`, 'application/json', JSON.stringify(project(board))); });
$('get-svg').addEventListener('click', () => { draw(); if (board) save(`${fileName()}.svg`, 'image/svg+xml', svg(board)); });
$('here').addEventListener('click', () => navigator.geolocation?.getCurrentPosition(({ coords }) => {
  f.city.value = '';
  f.place.value = '';
  f.lat.value = coords.latitude.toFixed(2);
  f.lon.value = coords.longitude.toFixed(2);
  f.zone.value = Intl.DateTimeFormat().resolvedOptions().timeZone;
  draw();
}, () => { $('problem').textContent = 'Your browser did not give a location: type the latitude and longitude.'; }));

$('generator').hidden = false;
$('no-generator').hidden = true;
draw();

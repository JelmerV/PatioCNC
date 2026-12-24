// The form and the drawings on ../clamp-rack.html. Everything is worked out in the browser; nothing is sent anywhere.
import { zip } from '../iris-box/zip.mjs';
import { files } from './files.mjs';
import { project, rowText, shopping } from './project.mjs';
import { CLAMPS, DEFAULTS, PLACES, rack, TYPES } from './rack.mjs';
import { plan, view } from './svg.mjs';

const $ = id => document.getElementById(id), make = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const form = $('make'), f = form.elements, slider = $('yaw'), KEYS = Object.keys(DEFAULTS), MEASURES = ['barW', 'barT', 'space', 'head', 'behind', 'tail'];
let current = null, frame = 0;
KEYS.forEach(k => { f[k].value = DEFAULTS[k]; });

const label = (text, field, cls = '') => make('label', { className: cls }, text, field);
const pick = (options, value) => { const s = make('select'); s.append(...options.map(([v, t]) => make('option', { value: v, textContent: t }))); s.value = value; return s; };
function addRow({ type, length, count, place }) {
  const n = make('input', { type: 'number', min: 1, max: 40, value: count }), k = pick(Object.entries(TYPES).map(([id, t]) => [id, t.name]), type);
  const l = make('input', { type: 'number', min: 120, max: 1500, step: 10, value: length }), p = pick(PLACES.map(v => [v, `${v[0].toUpperCase()}${v.slice(1, -2)}, row ${v.at(-1)}${v.endsWith('1') ? ' (top)' : ''}`]), place);
  const li = make('li', {}, label('Number', n), label('Clamp', k), label('Up to, mm', l), label('Where', p, 'where'), make('button', { type: 'button', className: 'link', textContent: 'Remove', onclick: () => { li.remove(); draw(); $('add').focus(); } }));
  li.read = () => ({ count: n.value, type: k.value, length: l.value, place: p.value });
  $('clamps').append(li);
  return n;
}
CLAMPS.forEach(addRow);
for (const [id, t] of Object.entries(TYPES)) {
  const start = { barW: t.bar[0], barT: t.bar[1], ...t };
  $('sizes').append(make('tr', {}, make('th', { scope: 'row', textContent: t.name }), ...MEASURES.map((m, i) => {
    const field = make('input', { type: 'number', step: 'any', name: `${id}.${m}`, value: start[m] });
    field.setAttribute('aria-label', `${t.name}: ${$('sizes').rows[0].cells[i + 1].textContent}`);
    return make('td', {}, field);
  })));
}
const given = () => ({
  ...Object.fromEntries(KEYS.map(k => [k, f[k].value.trim()])), clamps: [...$('clamps').children].map(li => li.read()),
  types: Object.fromEntries(Object.keys(TYPES).map(id => [id, Object.fromEntries(MEASURES.map(m => [m, f[`${id}.${m}`].value.trim()]))])),
});

const show = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(() => { if (current) $('preview').innerHTML = view(current, { yaw: +slider.value, clamps: $('full').checked }); }); };
function draw() {
  try {
    const b = rack(given()), all = b.rows.reduce((n, r) => n + r.slots.length, 0);
    current = b;
    show();
    $('plans').innerHTML = b.sheets.map(plan).join('');
    $('facts').textContent = `${Math.round(b.size.x)} mm wide, ${Math.round(b.size.y)} mm deep and ${Math.round(b.size.z)} mm high, for ${all} ${all === 1 ? 'clamp' : 'clamps'} of about ${Math.round(b.kg.clamps)} kg together. With one side full and the other empty it can lean ${Math.floor(b.tilt)}° before it tips.`;
    const lines = (id, texts) => $(id).replaceChildren(...texts.map(textContent => make('li', { textContent })));
    lines('list', shopping(b)); lines('rows', rowText(b));
    $('problem').textContent = '';
  } catch (e) {
    current = null;
    $('problem').textContent = e.message;
  }
  for (const id of ['preview', 'plans']) $(id).classList.toggle('stale', !current);
  $('get-all').disabled = $('get-fit').disabled = !current;
}

let timer;
form.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(draw, 150); });
form.addEventListener('submit', e => e.preventDefault());
$('add').addEventListener('click', () => { // a few light clamps, in the first row that has room for them
  const g = given(), extra = place => ({ type: 'light', length: 200, count: 2, place });
  const fits = PLACES.find(p => { try { return rack({ ...g, clamps: [...g.clamps, extra(p)] }); } catch { return false; } });
  addRow(extra(fits ?? PLACES[0])).focus();
  draw();
});
slider.addEventListener('input', show);
$('full').addEventListener('change', show);
const box = $('preview');
box.addEventListener('pointerdown', e => {
  const x = e.clientX, from = +slider.value;
  box.setPointerCapture(e.pointerId);
  const move = m => { slider.value = ((from - (m.clientX - x) * 0.4 + 180) % 360 + 360) % 360 - 180; show(); };
  const stop = () => { box.removeEventListener('pointermove', move); box.removeEventListener('pointerup', stop); box.removeEventListener('pointercancel', stop); };
  box.addEventListener('pointermove', move); box.addEventListener('pointerup', stop); box.addEventListener('pointercancel', stop);
});
function save(name, type, body) {
  const a = Object.assign(document.createElement('a'), { href: URL.createObjectURL(new Blob([body], { type })), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}
$('get-all').addEventListener('click', () => { draw(); if (current) save('clamp-rack.zip', 'application/zip', zip(files(current))); });
$('get-fit').addEventListener('click', () => { draw(); if (current) save('clamp-rack-fit-test.patio', 'application/json', JSON.stringify(project(current, current.fit))); });

$('generator').hidden = false;
$('no-generator').hidden = true;
draw();

// The form and the moving lid on ../iris-box.html. Everything is worked out in the browser; nothing is sent anywhere.
import { box, DEFAULTS } from './box.mjs';
import { files } from './files.mjs';
import { project, shopping } from './project.mjs';
import { pose, view } from './svg.mjs';
import { zip } from './zip.mjs';

const $ = id => document.getElementById(id);
const form = $('make'), f = form.elements, slider = $('open'), KEYS = Object.keys(DEFAULTS);
let current = null, playing = 0;
KEYS.forEach(k => { f[k].value = DEFAULTS[k]; });

const show = () => { const s = $('preview').querySelector('svg'); if (s && current) pose(s, current, slider.value / 1000); };

function draw() {
  try {
    const b = box(Object.fromEntries(KEYS.map(k => [k, f[k].value.trim()])));
    current = b;
    $('preview').innerHTML = view(b, slider.value / 1000);
    $('facts').textContent = `The box is ${2 * b.outer} mm across and ${b.height} mm high. A turn of ${Math.round(b.turnBy * 180 / Math.PI)}° opens it all the way. The biggest sheet is ${Math.max(...b.parts.map(p => Math.max(p.w, p.h)))} mm long.`;
    $('list').replaceChildren(...shopping(b).map(t => Object.assign(document.createElement('li'), { textContent: t })));
    $('problem').textContent = '';
  } catch (e) {
    current = null;
    $('problem').textContent = e.message;
  }
  $('preview').classList.toggle('stale', !current);
  $('get-all').disabled = $('get-fit').disabled = !current;
}

function stop() { cancelAnimationFrame(playing); playing = 0; }
/** Opens the lid when it is mostly closed, closes it when it is mostly open. */
function twist() {
  stop();
  const from = +slider.value, to = from < 500 ? 1000 : 0, start = performance.now(), time = 1800 * Math.abs(to - from) / 1000;
  const step = now => {
    const k = Math.min(1, Math.max(0, now - start) / time);
    slider.value = from + (to - from) * (k * k * (3 - 2 * k));
    show();
    playing = k < 1 ? requestAnimationFrame(step) : 0;
  };
  playing = requestAnimationFrame(step);
}

let timer;
form.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(draw, 150); });
form.addEventListener('submit', e => e.preventDefault());
slider.addEventListener('input', () => { stop(); show(); });
$('twist').addEventListener('click', twist);
$('preview').addEventListener('click', twist);
$('inside').addEventListener('change', e => $('preview').classList.toggle('inside', e.target.checked));
function save(name, type, body) {
  const a = Object.assign(document.createElement('a'), { href: URL.createObjectURL(new Blob([body], { type })), download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}
$('get-all').addEventListener('click', () => { draw(); if (current) save(`iris-box-${current.options.opening}mm.zip`, 'application/zip', zip(files(current))); });
$('get-fit').addEventListener('click', () => { draw(); if (current) save('iris-box-fit-test.patio', 'application/json', JSON.stringify(project(current, current.fit))); });

$('generator').hidden = false;
$('no-generator').hidden = true;
draw();
if (!matchMedia('(prefers-reduced-motion: reduce)').matches) new IntersectionObserver((seen, me) => { if (seen.some(s => s.isIntersecting)) { me.disconnect(); twist(); } }, { threshold: 0.6 }).observe($('preview'));

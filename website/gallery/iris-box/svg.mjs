// Pictures of the box: `sheet` is one sheet in real millimetres with a group per operation, for any CAM program;
// `view` is the finished lid from above and `pose` opens and closes it.
const n = v => String(Math.round(v * 1000) / 1000);
const path = loops => loops.map(l => `M${l.map(([x, y]) => `${n(x)} ${n(y)}`).join('L')}Z`).join('');

export function sheet(part) {
  const flip = l => l.map(([x, y]) => [x, part.h - y]);
  const body = part.cuts.map((c, i) => `<g id="${i + 1}-${c.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/-$/, '')}-${n(c.depth)}mm" fill="none" stroke="#000" stroke-width="0.1">\n${c.points
    ? c.loops.map(([x, y]) => `<circle cx="${n(x)}" cy="${n(part.h - y)}" r="1.5"/>`).join('\n') : `<path d="${path(c.loops.map(flip))}"/>`}\n</g>\n`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${part.w}mm" height="${part.h}mm" viewBox="0 0 ${part.w} ${part.h}">\n<title>Iris box: ${part.name}</title>\n${body}</svg>\n`;
}

const RING = r => `M${n(r)} 0A${n(r)} ${n(r)} 0 1 1 ${n(-r)} 0A${n(r)} ${n(r)} 0 1 1 ${n(r)} 0Z`;
const deg = a => a * 180 / Math.PI;
// how the parts stand when the lid is open from 0 (closed) to 1
const bladePose = (b, i, t) => `rotate(${n(360 * i / b.n)}) translate(${n(b.travel * t)} 0)`;
const ringPose = (b, t) => `rotate(${n(-deg(b.angle(b.travel * t)))})`;

/** Grain: a few long wavy lines that repeat. */
const grain = (id, base, line, turn = 0) => `<pattern id="${id}" width="90" height="26" patternUnits="userSpaceOnUse" patternTransform="rotate(${turn})"><rect width="90" height="26" fill="${base}"/><g fill="none" stroke="${line}" stroke-width="0.7">${
  [[3, 1.5, 0.5], [8, -1, 0.3], [11, 2, 0.7], [16, 1, 0.35], [19.5, -1.6, 0.55], [24, 1, 0.3]].map(([y, d, o]) => `<path opacity="${o}" d="M0 ${y}C20 ${y + d} 30 ${y - d} 45 ${y}S70 ${y + d} 90 ${y}"/>`).join('')}</g></pattern>`;

export function view(b, t = 0) {
  const R = b.outer + 3, all = f => b.each((_, i) => f(i)).join('');
  const blade = path([b.blade]), pin = `<circle cx="${n(b.x0)}" cy="${n(b.y0)}" r="${n(b.options.pin / 2)}"/>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${n(-R)} ${n(-R)} ${n(2 * R)} ${n(2 * R)}">
<title>Iris box from above</title>
<defs>${grain('wood-dark', '#5b3825', '#2c170c')}${grain('wood-light', '#e3bf86', '#a87a43')}${grain('wood-blade', '#dfb77c', '#9c6c36', 90)}
<radialGradient id="deep"><stop offset="0.3" stop-color="#1a0f09"/><stop offset="1" stop-color="#3a2417"/></radialGradient></defs>
<g transform="scale(1 -1)">
<path d="${RING(b.outer)}" fill="url(#wood-dark)"/><path d="${RING(b.cavity)}" fill="#46291a"/><path d="${RING(b.ro)}" fill="url(#deep)"/>
<g class="grooves" fill="#2e1a10">${b.each(a => `<path transform="rotate(${n(deg(a))})" d="${path([b.groove])}"/>`).join('')}</g>
<g class="blades" fill="url(#wood-blade)" stroke="#5f3f1d" stroke-width="0.35">${all(i => `<path class="move" transform="${bladePose(b, i, t)}" d="${blade}"/>`)}</g>
<g class="runners" fill="none" stroke="#7a4a1c" stroke-width="0.6" stroke-dasharray="2 1.4">${all(i => `<path class="move" transform="${bladePose(b, i, t)}" d="${path([b.runnerAt(0)])}"/>`)}</g>
<g class="top"><path d="${RING(b.cavity + 0.4)}${RING(b.inner)}" fill="#3a2115" fill-rule="evenodd"/>
<g class="ring" transform="${ringPose(b, t)}"><path fill="url(#wood-dark)" stroke="#2a160b" stroke-width="0.5" fill-rule="evenodd" d="${path([b.grips, ...b.each(a => turned(b.pinSlot, a))])}${RING(b.inner)}"/></g>
<path fill="url(#wood-light)" stroke="#6d4a22" stroke-width="0.4" fill-rule="evenodd" d="${RING(b.outer)}${RING(b.collar + 0.5)}"/>
<g fill="#c99a3c" stroke="#7b5a1c" stroke-width="0.3">${b.screws.map(([x, y]) => `<circle cx="${n(x)}" cy="${n(y)}" r="2.6"/><path d="M${n(x - 1.6)} ${n(y - 0.6)}l3.2 1.2"/>`).join('')}</g></g>
<g class="pins" fill="#e2b04a" stroke="#7b5a1c" stroke-width="0.3">${all(i => `<g class="move" transform="${bladePose(b, i, t)}">${pin}</g>`)}</g>
</g></svg>
`;
}
const turned = (pts, a) => pts.map(([x, y]) => [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a)]);

/** Moves the parts of a `view` that is in the page. */
export function pose(el, b, t) {
  for (const g of el.querySelectorAll('.blades, .runners, .pins')) [...g.children].forEach((c, i) => c.setAttribute('transform', bladePose(b, i, t)));
  el.querySelector('.ring').setAttribute('transform', ringPose(b, t));
}

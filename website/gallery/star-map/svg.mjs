// The board as an SVG in real millimetres: `cut` is plain geometry with one group per operation, for any CAM program;
// `finished` colours it like the made piece, for a picture.
import { DIMPLES } from './chart.mjs';

const n = v => String(Math.round(v * 1000) / 1000);
const esc = s => s.replace(/[&<>"]/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[ch]);

export function svg(b, look = 'cut') {
  const H = b.stock, pt = ([x, y]) => `${n(x)} ${n(H - y)}`; // y down
  const path = (loops, closed = true) => `<path d="${loops.map(l => `M${l.map(pt).join('L')}${closed ? 'Z' : ''}`).join('')}"/>`;
  const dot = d => `<circle cx="${n(d.x)}" cy="${n(H - d.y)}" r="${n(d.r)}"/>`;
  const ring = r => `<circle cx="${n(b.centre)}" cy="${n(H - b.centre)}" r="${n(r)}"/>`;
  const made = look === 'finished';
  const line = (w, dark = '#1c0f08') => made ? `fill="none" stroke="${dark}" stroke-width="${w}" stroke-linecap="round"` : 'fill="none" stroke="#000" stroke-width="0.1"';
  const fill = colour => made ? `fill="${colour}"` : 'fill="none" stroke="#000" stroke-width="0.1"';
  const group = (id, style, body) => body.length ? `<g id="${id}" ${style}>\n${body.join('\n')}\n</g>\n` : '';
  const pinned = b.options.pinDia > 0, pins = b.pins.map(p => ({ ...p, r: b.pinR }));
  const title = `Star map: ${b.options.caption}`;
  let s = `<svg xmlns="http://www.w3.org/2000/svg" width="${n(H)}mm" height="${n(H)}mm" viewBox="0 0 ${n(H)} ${n(H)}">\n<title>${esc(title)}</title>\n`;
  if (made) {
    s += '<defs><radialGradient id="board" cx="0.35" cy="0.3" r="0.9"><stop offset="0" stop-color="#6d4630"/><stop offset="1" stop-color="#4a2c1c"/></radialGradient></defs>\n';
    s += group('board-face', 'fill="url(#board)"', [ring(b.size / 2)]);
  }
  s += group('lines', line(0.5, '#23130a'), b.lines.length ? [path(b.lines, false)] : []);
  s += group('rings', line(0.6), [...b.rings.map(ring), path(b.ticks, false), ...b.planets.map(p => dot({ ...p, r: b.planetR }))]);
  DIMPLES.forEach((d, i) => { s += group(`stars-${n(d.dia)}mm`, fill('#f3e6cf'), b.stars.filter(p => p.cls === i).map(dot)); });
  s += group(pinned ? 'pins' : 'stars-3.4mm', fill(pinned ? '#e3b34c' : '#f3e6cf'), pins.map(dot));
  s += group('lettering', `fill-rule="evenodd" ${fill('#1c0f08')}`, b.texts.map(t => path(t.loops)));
  if (b.moon) {
    s += group(b.moon.inlay ? 'moon-inlay' : 'moon-vcarve', fill('#ecd3a2'), [path([b.moon.shape])]);
    if (b.moon.dark) s += group('moon-dark-edge', line(0.6), [path([b.moon.dark], false)]);
  }
  if (!made) s += group('cutout', 'fill="none" stroke="#000" stroke-width="0.1"', [ring(b.size / 2)]);
  return `${s}</svg>\n`;
}

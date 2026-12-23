// Drawings: `sheet` is one sheet in real millimetres with a group per operation, for any CAM program; `view` is the rack from any side.
import { clampBoxes, combOutline, frames, place } from './assembly.mjs';
import { cuts, HOW, lay } from './rack.mjs';

const n = v => String(Math.round(v * 1000) / 1000), n1 = v => String(Math.round(v * 10) / 10);
const path = (loops, f = n) => loops.map(l => `M${l.map(([x, y]) => `${f(x)} ${f(y)}`).join('L')}Z`).join('');
const flip = (s, pts) => pts.map(([x, y]) => [x, s.h - y]);

export function sheet(s) {
  const body = cuts(s).map((c, i) => `<g id="${i + 1}-${c.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}-${n(c.depth ?? s.t)}mm" fill="none" stroke="#000" stroke-width="0.1">\n${
    c.points ? flip(s, c.loops.map(l => l.pts)).map(([x, y]) => `<circle cx="${n(x)}" cy="${n(y)}" r="1.5"/>`).join('\n') : `<path d="${path(c.loops.map(l => flip(s, l.pts)))}"/>`}\n</g>\n`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${s.w}mm" height="${s.h}mm" viewBox="0 0 ${s.w} ${s.h}">\n<title>Clamp rack: ${s.name}</title>\n${body}</svg>\n`;
}

/** A small picture of a sheet: what lies where. */
export function plan(s) {
  const mid = q => { const pts = lay(q, q.part.outline), xs = pts.map(p => p[0]), ys = pts.map(p => p[1]); return [(Math.min(...xs) + Math.max(...xs)) / 2, s.h - (Math.min(...ys) + Math.max(...ys)) / 2, Math.max(...ys) - Math.min(...ys) > Math.max(...xs) - Math.min(...xs)]; };
  const parts = s.placed.map(q => {
    const [x, y, up] = mid(q), small = q.part.id.startsWith('wedge');
    return `<path d="${path([q.part.slots.length ? combOutline(q.part) : q.part.outline, ...q.part.mortises, ...q.part.windows].map(l => flip(s, lay(q, l))), n1)}"/>${small ? '' : `<text transform="translate(${n1(x)} ${n1(y)})${up ? ' rotate(-90)' : ''}">${q.part.name}</text>`}`;
  }).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-4 -4 ${s.w + 8} ${s.h + 8}"><title>${s.name}</title><rect width="${s.w}" height="${s.h}" fill="#ead9b8" stroke="#a8864f" stroke-width="${n1(s.w / 600)}"/><g fill="#d2ab6c" fill-rule="evenodd" stroke="#6d4a22" stroke-width="${n1(s.w / 800)}">${parts.replaceAll('<text', '<text fill="#3c2814" stroke="none" font-family="system-ui,sans-serif" font-size="${n1(Math.min(50, s.w / 26))}" text-anchor="middle" dominant-baseline="middle"')}</g></svg>\n`;
}

const COLOURS = { ply: [222, 184, 128], edge: [196, 152, 98], wedge: [122, 74, 42], steel: [176, 184, 190], iron: [84, 92, 98], black: [52, 56, 58], red: [178, 52, 40], green: [38, 112, 95], handle: [190, 128, 66], wheel: [70, 74, 76] };
const LIGHT = [-0.42, -0.62, 0.66];

/** The rack as an SVG, seen from `yaw` degrees around (0 in front, 90 from the right) and `pitch` degrees above. `clamps`: true for a full rack.
 *  Nearer things cover farther ones because they are drawn later, in an order that is right for every direction from above. */
export function view(b, { yaw = 30, pitch = 18, clamps = true } = {}) {
  const A = yaw * Math.PI / 180, P = pitch * Math.PI / 180, ca = Math.cos(A), sa = Math.sin(A), cp = Math.cos(P), sp = Math.sin(P);
  const cx = b.o.width / 2, cz = b.high / 2, eye = [sa * cp, -ca * cp, sp]; // towards the viewer
  const flat = ([x, y, z]) => { const a = x - cx, c = z - cz; return [a * ca + y * sa, -(c * cp + (a * sa - y * ca) * -sp)]; };
  const dot = (p, q) => p[0] * q[0] + p[1] * q[1] + p[2] * q[2], out = [];
  const shade = (m, normal) => { const k = 0.62 + 0.42 * Math.max(0, dot(normal, LIGHT)); return `rgb(${COLOURS[m].map(v => Math.round(Math.min(255, v * k))).join()})`; };
  const draw = (loops, m, normal) => out.push(`<path d="${path(loops.map(l => l.map(flat)), n1)}" fill="${shade(m, normal)}"/>`);
  const unit = v => { const l = Math.hypot(...v); return v.map(x => x / l); };
  /** A flat part: the walls that face the viewer, far ones first, then the face. */
  const prism = (f, loops, m) => {
    const walls = [];
    loops.forEach((l, k) => {
      const area = l.reduce((s, [x, y], i) => { const [x2, y2] = l[(i + 1) % l.length]; return s + x * y2 - x2 * y; }, 0), way = (area > 0 ? 1 : -1) * (k ? -1 : 1);
      l.forEach(([x, y], i) => {
        const [x2, y2] = l[(i + 1) % l.length], len = Math.hypot(x2 - x, y2 - y);
        if (len < 0.01) return;
        const na = way * (y2 - y) / len, nb = -way * (x2 - x) / len, normal = [0, 1, 2].map(j => na * f.u[j] + nb * f.v[j]);
        if (dot(normal, eye) > 1e-6) { const q = [place(f, x, y, 0), place(f, x2, y2, 0), place(f, x2, y2, 1), place(f, x, y, 1)]; walls.push({ q, normal, at: dot(q[0], eye) + dot(q[2], eye) }); }
      });
    });
    walls.sort((p, q) => p.at - q.at).forEach(w => draw([w.q], m === 'ply' ? 'edge' : m, w.normal));
    const face = unit(f.n), c = dot(face, eye) > 0 ? 1 : 0;
    if (Math.abs(dot(face, eye)) > 1e-6) draw(loops.map(l => l.map(([x, y]) => place(f, x, y, c))), m, face.map(v => c ? v : -v));
  };
  const block = (x1, x2, y1, y2, z1, z2, m) => prism({ o: [x1, y1, z1], u: [1, 0, 0], v: [0, 1, 0], n: [0, 0, z2 - z1] }, [[[0, 0], [x2 - x1, 0], [x2 - x1, y2 - y1], [0, y2 - y1]]], m);

  const { t } = b, W = b.o.width, F = frames(b), part = id => b.parts.find(p => p.id === id), { RAIL, TENON, OUT, TAB } = HOW, right = sa >= 0;
  const stubs = side => { // what sticks out of an end: tenons and their wedges
    const x1 = side > 0 ? W + t : -t - OUT, x2 = side > 0 ? W + t + OUT : -t, list = [];
    const wedge = i => prism(F[`wedge-${i}`], [part(`wedge-${i}`).outline], 'wedge'), k = side > 0 ? 1 : 2;
    b.rows.forEach((r, i) => list.push({ z: r.z, y: r.y, go: () => { block(x1, x2, r.y - t / 2, r.y + t / 2, r.zRail + (RAIL - TENON) / 2, r.zRail + (RAIL + TENON) / 2, 'edge'); wedge(2 * i + k); } }));
    [-1, 1].forEach((s, i) => list.push({ z: b.deck, y: s * b.deckTenon, go: () => { block(x1, x2, s * b.deckTenon - 35, s * b.deckTenon + 35, b.floor, b.deck, 'edge'); wedge(2 * b.rows.length + 2 * i + k); } }));
    list.sort((p, q) => p.z - q.z || (q.y - p.y) * ca).forEach(s => s.go());
  };
  const end = id => prism(F[id], [part(id).outline, ...part(id).windows, part(id).mortises.at(-1)], 'ply');
  const wheels = near => { if (b.casterAt) for (const x of right ? [0, 1] : [1, 0]) { const s = near === (ca >= 0) ? -1 : 1, px = x ? W - b.casterAt[0] : b.casterAt[0], py = s * b.casterAt[1], R = (b.floor - 22) / 2; const ring = Array.from({ length: 20 }, (_, i) => [R * Math.cos(i * Math.PI / 10), R * Math.sin(i * Math.PI / 10)]); prism({ o: [px, py - 12, R], u: [1, 0, 0], v: [0, 0, 1], n: [0, 24, 0] }, [ring], 'wheel'); block(px - 25, px + 25, py - 25, py + 25, b.floor - 20, b.floor, 'steel'); } };
  const row = r => {
    const id = r.place.replace(' ', '-'), comb = F[`comb-${id}`], towards = r.side * -ca > 0, s = r.side, at = x => s < 0 ? x : W - x;
    const boxes = clamps ? r.slots.map(c => clampBoxes(b, c)) : [], order = (right === s < 0) ? boxes : [...boxes].reverse();
    const show = q => { const xs = [at(q[0]), at(q[1])], ys = [s * (r.front - q[2]), s * (r.front - q[3])]; block(Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys), r.z + q[4], r.z + q[5], q[6]); };
    const depth = q => { const y = s * (r.front - (q[2] + q[3]) / 2); return y * eye[1] + (q[4] + q[5]) / 2 * 0.02; };
    const under = () => order.forEach(c => c.map(q => q[5] > 0 && q[4] < 0 ? [...q.slice(0, 5), -t, q[6]] : q).filter(q => q[5] <= 0).sort((p, q) => depth(p) - depth(q)).forEach(show));
    const rail = () => prism(F[`rail-${id}`], [[[0, 0], [W, 0], [W, RAIL], [0, RAIL]]], 'ply');
    if (towards) { rail(); under(); } else { under(); rail(); }
    prism(comb, [combOutline(part(`comb-${id}`)).filter(p => p[0] >= 0 && p[0] <= W)], 'ply');
    for (const x of r.tabs) draw([[[x - TAB / 2, r.rail], [x + TAB / 2, r.rail], [x + TAB / 2, r.rail + t], [x - TAB / 2, r.rail + t]].map(([a, c]) => place(comb, a, c, 0))], 'edge', [0, 0, 1]);
    order.forEach(c => c.filter(q => q[5] > 0).map(q => q[4] < 0 ? [...q.slice(0, 4), 0, ...q.slice(5)] : q).sort((p, q) => depth(p) - depth(q)).forEach(show));
  };
  const near = ca >= 0 ? -1 : 1, up = side => b.rows.filter(r => r.side === side).sort((p, q) => p.z - q.z).forEach(row);
  stubs(right ? -1 : 1); end(right ? 'end-left' : 'end-right');
  wheels(false); wheels(true);
  prism(F.floor, [[[0, -b.deckHalf], [W, -b.deckHalf], [W, b.deckHalf], [0, b.deckHalf]]], 'ply');
  up(-near); up(near);
  end(right ? 'end-right' : 'end-left'); stubs(right ? 1 : -1);
  const rx = Math.hypot(b.size.x, b.size.y) / 2 + 130, ry = (b.high * cp + Math.hypot(b.size.x, b.size.y) * sp) / 2 + 40;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${n1(-rx)} ${n1(-ry)} ${n1(2 * rx)} ${n1(2 * ry)}"><title>The clamp rack put together</title><g fill-rule="evenodd" stroke="#33241533" stroke-width="1" stroke-linejoin="round">${out.join('')}</g></svg>\n`;
}

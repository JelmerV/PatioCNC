// Everything that is handed out for one box, as [name, text] pairs.
import { project } from './project.mjs';
import { sheet, view } from './svg.mjs';

export const files = b => [
  ...b.parts.map((p, i) => [`${i + 1}-${p.id}.patio`, JSON.stringify(project(b, p))]),
  ...b.parts.map((p, i) => [`svg/${i + 1}-${p.id}.svg`, sheet(p)]),
  ['svg/lid-closed.svg', view(b, 0)], ['svg/lid-open.svg', view(b, 1)],
];

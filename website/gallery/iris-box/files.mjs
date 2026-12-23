// Everything that is handed out for one box, as [name, text] pairs.
import { project } from './project.mjs';
import { sheet, view } from './svg.mjs';

const sheets = b => [b.fit, ...b.parts]; // the test comes first, as number 0

export const files = b => [
  ...sheets(b).map((p, i) => [`${i}-${p.id}.patio`, JSON.stringify(project(b, p))]),
  ...sheets(b).map((p, i) => [`svg/${i}-${p.id}.svg`, sheet(p)]),
  ['svg/lid-closed.svg', view(b, 0)], ['svg/lid-open.svg', view(b, 1)],
];

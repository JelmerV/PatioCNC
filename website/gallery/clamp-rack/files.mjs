// Everything that is handed out for one rack, as [name, text] pairs.
import { project } from './project.mjs';
import { sheet, view } from './svg.mjs';

export const sheets = b => [b.fit, ...b.sheets]; // the test comes first, as number 0
export const files = b => [
  ...sheets(b).map((s, i) => [`${i}-${s.id}.patio`, JSON.stringify(project(b, s))]),
  ...sheets(b).map((s, i) => [`svg/${i}-${s.id}.svg`, sheet(s)]),
  ['svg/rack-front.svg', view(b, { yaw: 0, pitch: 0 })], ['svg/rack-side.svg', view(b, { yaw: 90, pitch: 0 })],
  ['svg/rack.svg', view(b)], ['svg/rack-back.svg', view(b, { yaw: 150 })], ['svg/rack-empty.svg', view(b, { clamps: false })],
];

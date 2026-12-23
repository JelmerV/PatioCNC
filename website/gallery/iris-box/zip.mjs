// A plain ZIP file (stored, not compressed) of text files, so that the sheets download as one file.
const TABLE = Uint32Array.from({ length: 256 }, (_, i) => { for (let k = 0; k < 8; k++) i = i & 1 ? 0xEDB88320 ^ (i >>> 1) : i >>> 1; return i; });
const crc = b => { let c = ~0; for (const v of b) c = TABLE[(c ^ v) & 255] ^ (c >>> 8); return ~c >>> 0; };

/** `files`: [name, text] pairs. Every file is dated 1 January 1980, so equal files give an equal ZIP. */
export function zip(files) {
  const enc = new TextEncoder(), out = [], list = [];
  let at = 0;
  const push = (to, b) => { to.push(b); return b.length; };
  const head = (sig, fields) => { const b = new Uint8Array(4 + fields.reduce((s, [, w]) => s + w, 0)), v = new DataView(b.buffer); v.setUint32(0, sig, true); let p = 4; for (const [x, w] of fields) { w === 2 ? v.setUint16(p, x, true) : v.setUint32(p, x, true); p += w; } return b; };
  for (const [name, text] of files) {
    const nm = enc.encode(name), data = enc.encode(text);
    const common = [[20, 2], [0x0800, 2], [0, 2], [0, 2], [33, 2], [crc(data), 4], [data.length, 4], [data.length, 4], [nm.length, 2], [0, 2]];
    list.push(head(0x02014b50, [[20, 2], ...common, [0, 2], [0, 2], [0, 2], [0, 4], [at, 4]]), nm);
    at += push(out, head(0x04034b50, common)) + push(out, nm) + push(out, data);
  }
  const size = list.reduce((s, b) => s + b.length, 0);
  const all = [...out, ...list, head(0x06054b50, [[0, 2], [0, 2], [files.length, 2], [files.length, 2], [size, 4], [at, 4], [0, 2]])];
  const res = new Uint8Array(all.reduce((s, b) => s + b.length, 0));
  let p = 0;
  for (const b of all) { res.set(b, p); p += b.length; }
  return res;
}

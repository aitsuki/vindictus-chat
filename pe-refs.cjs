// Locate x64 RIP-relative LEA/MOV references and their PE unwind ranges.
const fs = require('node:fs');
const [file, ...terms] = process.argv.slice(2);
const b = fs.readFileSync(file);
const pe = b.readUInt32LE(0x3c), opt = pe + 24;
if (b.readUInt16LE(opt) !== 0x20b) throw new Error('PE32+ required');
const base = b.readBigUInt64LE(opt + 24), sections = [];
for (let i = 0; i < b.readUInt16LE(pe + 6); i++) {
  const p = opt + b.readUInt16LE(pe + 20) + i * 40;
  sections.push({rva: b.readUInt32LE(p + 12), len: b.readUInt32LE(p + 16), off: b.readUInt32LE(p + 20), flags: b.readUInt32LE(p + 36)});
}
const maps = (rva) => {
  const s = sections.find(x => rva >= x.rva && rva < x.rva + x.len);
  return s === undefined ? -1 : s.off + rva - s.rva;
};
const unwind = maps(b.readUInt32LE(opt + 112 + 3 * 8));
const n = Math.floor(b.readUInt32LE(opt + 116 + 3 * 8) / 12);
const ranges = [];
if (unwind >= 0) for (let i = unwind; i < unwind + 12 * n; i += 12) ranges.push([b.readUInt32LE(i), b.readUInt32LE(i + 4)]);
const addresses = new Map();
const va = rva => '0x' + (BigInt(rva) + base).toString(16);
for (const term of terms) {
  if (/^@0x[\da-f]+$/i.test(term)) {
    addresses.set(Number(BigInt(term.slice(1)) - base), term);
    continue;
  }
  const needle = Buffer.from(term + '\0');
  for (let i = b.indexOf(needle); i >= 0; i = b.indexOf(needle, i + 1)) {
    const s = sections.find(x => i >= x.off && i < x.off + x.len);
    if (s) addresses.set(i - s.off + s.rva, term);
  }
}
for (const [addr, term] of addresses) console.log(`data ${va(addr)} ${term}`);
for (const s of sections.filter(x => x.flags & 0x20000000)) {
  for (let i = s.off; i + 7 <= s.off + s.len; i++) {
    if (b[i] < 0x40 || b[i] > 0x4f || ![0x8d, 0x8b, 0x89].includes(b[i+1]) || (b[i+2] & 0xc7) !== 5) continue;
    const rva = s.rva + i - s.off;
    const dst = rva + 7 + b.readInt32LE(i+3);
    if (!addresses.has(dst)) continue;
    const fn = ranges.find(([start, end]) => rva >= start && rva < end);
    console.log(`${({0x8d:'lea',0x8b:'load',0x89:'store'})[b[i+1]]} ${va(rva)} ${fn ? `fn ${va(fn[0])} .. ${va(fn[1])}` : '(no unwind range)'} ${addresses.get(dst)}`);
  }
}

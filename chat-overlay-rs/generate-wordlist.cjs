const fs = require('node:fs');
const { isIP } = require('node:net');
const path = require('node:path');

// Match the ASCII case folding and ignored characters in src/filter.rs.
const ignored = new Set('`~!@#$%^&*()-_=+\\|[{]};:\'",<.>/? ');
const suffixes = new Set([
  'com', 'net', 'cn', 'org', 'info', 'biz', 'edu', 'gov', 'cc', 'co', 'me', 'tv', 'tk', 'io',
  'tw', 'hk', 'jp', 'kr', 'uk', 'top', 'xyz', 'vip', 'site', 'ru', 'us', 'pro', 'mobi',
  'shop', 'online', 'app', 'club',
]);
const normalize = (word) => word.split('').filter((unit) => !ignored.has(unit)).join('')
  .replace(/[A-Z]/g, (letter) => letter.toLowerCase());

function isNoise(word) {
  const lower = word.toLowerCase();
  // Short numeric rules belong to the source filter, not to the account/phone-number bucket.
  if (/^[0-9０-９\s+\-–—()（）.．_－/]+$/u.test(lower)
    && (lower.match(/[0-9０-９]/gu)?.length ?? 0) >= 7) return true;
  const domain = lower.replace(/[。．]/g, '.');
  return Boolean(isIP(domain.trim())) || domain.includes('://') || domain.startsWith('www.')
    || domain.split(/[^a-z0-9.-]+/).some((part) => {
      const dot = part.lastIndexOf('.');
      return dot !== -1 && suffixes.has(part.slice(dot + 1));
    });
}

function node() {
  return { children: new Map(), terminal: false };
}

function containsRule(trie, key) {
  for (let start = 0; start < key.length; start++) {
    let cursor = trie;
    for (let end = start; end < key.length; end++) {
      cursor = cursor.children.get(key[end]);
      if (!cursor) break;
      if (cursor.terminal) return true;
    }
  }
  return false;
}

function addRule(trie, key) {
  let cursor = trie;
  for (let i = 0; i < key.length; i++) {
    const unit = key[i];
    if (!cursor.children.has(unit)) cursor.children.set(unit, node());
    cursor = cursor.children.get(unit);
  }
  cursor.terminal = true;
}

const sourcePath = path.join(__dirname, '..', 'data', 'words-zh-cn.js');
const outputPath = path.join(__dirname, 'assets', 'words-zh-cn-reduced.json');
const source = fs.readFileSync(sourcePath, 'utf8').trimEnd();
const assignment = 'window.HEROES_WORDS_ZH_CN = ';
const start = source.indexOf(assignment);
if (start < 0 || !source.endsWith('];')) throw new Error('Unexpected source wordlist format');
const words = JSON.parse(source.slice(start + assignment.length, -1));
const keys = new Set();
for (const word of words) {
  if (isNoise(word)) continue;
  const key = normalize(word);
  if (key) keys.add(key);
}

// Visit shortest rules first. If a rule was already dropped, its retained
// substring also covers every longer rule that would have contained it.
const trie = node();
const reduced = [];
for (const key of [...keys].sort((a, b) => a.length - b.length)) {
  if (containsRule(trie, key)) continue;
  addRule(trie, key);
  // Store the actual matching form, not a punctuated spelling from the raw table.
  reduced.push(key);
}

fs.writeFileSync(outputPath, JSON.stringify(reduced.sort()) + '\n', 'utf8');
console.log(`Source: ${words.length}, normalized after removing noise: ${keys.size}, reduced: ${reduced.length}`);

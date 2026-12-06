const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const ignored = new Set("`~!@#$%^&*()-_=+\\|[{]};:'\",<.>/? ");
const normalize = message => {
  const offsets = [];
  let text = '';
  for (let i = 0; i < message.length; i++) {
    const c = message[i];
    if (ignored.has(c)) continue;
    text += c >= 'A' && c <= 'Z' ? c.toLowerCase() : c;
    offsets.push(i);
  }
  return {text, offsets};
};

function createRewriter(words, aliases) {
  const root = new Map();
  for (const word of words) {
    const key = normalize(word).text;
    if (!key) continue;
    let node = root;
    for (let i = 0; i < key.length; i++) {
      if (!node.has(key[i])) node.set(key[i], new Map());
      node = node.get(key[i]);
    }
    node.set(null, key);
  }
  const replacements = new Map(Object.entries(aliases).map(([key, value]) => [normalize(key).text, value]));

  function rewritePass(message, useAliases) {
    const {text, offsets} = normalize(message);
    const changes = [];
    for (let start = 0; start < text.length; start++) {
      let node = root, best;
      for (let i = start; i < text.length; i++) {
        node = node.get(text[i]);
        if (!node) break;
        if (node.has(null)) best = [i, node.get(null)];
      }
      if (!best) continue;
      const [end, key] = best;
      const alias = useAliases ? replacements.get(key) : undefined;
      changes.push([offsets[start], offsets[end] + 1, typeof alias === 'string' && alias.length > 0 ? alias : '*']);
      start = end;
    }
    let next = '', cursor = 0;
    for (const [start, end, replacement] of changes) {
      next += message.slice(cursor, start) + replacement;
      cursor = end;
    }
    return next + message.slice(cursor);
  }

  return message => {
    let next = rewritePass(message, true);
    // Aliases may create a new match or join fragments across ignored punctuation.
    // Subsequent passes only mask, strictly reducing the number of matchable characters.
    while (true) {
      const checked = rewritePass(next, false);
      if (checked === next) return next;
      next = checked;
    }
  };
}

function loadRewriter() {
  const box = {window: {}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, 'data', 'words-zh-cn.js'), 'utf8'), box);
  const aliases = JSON.parse(fs.readFileSync(path.join(__dirname, 'replacements.json'), 'utf8').replace(/^\uFEFF/, ''));
  return createRewriter(box.window.HEROES_WORDS_ZH_CN, aliases);
}

if (require.main === module) {
  const message = fs.readFileSync(0, 'utf8');
  if (message.length > 32768) throw new Error('Clipboard exceeds 32,768 UTF-16 code units.');
  process.stdout.write(loadRewriter()(message));
}
module.exports = {createRewriter, loadRewriter};

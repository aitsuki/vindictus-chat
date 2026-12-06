// Produces local FFDec import staging, never an install-directory artifact.
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const here = __dirname;
const fixture = process.argv[2] !== '--full';
const input = path.join(here, '.tools/gfx-v2/scripts/frame_1/DoAction.as');
const outputDir = path.join(here, '.tools', fixture ? 'offline-chat-fixture' : 'offline-chat-full');
const output = path.join(outputDir, 'frame_1', 'DoAction.as');
let source = fs.readFileSync(input, 'utf8').replace(/\r\n/g, '\n');
const start = source.indexOf('function sendChatMessage()\n');
const end = source.indexOf('\nfunction setMegaphoneScroll(', start);
if (start < 0 || end < 0) throw new Error('Unexpected GFX source layout');
let submit = source.slice(start, end);
const clause = '         switch(_loc4_)\n';
if (submit.split(clause).length !== 2) throw new Error('Could not identify unique message dispatch');
submit = submit.replace(clause, `         if(_loc4_ == TALKTARGET_WHISPER || _loc4_ == TALKTARGET_MEGAPHONE)
         {
            _loc1_ = _loc2_ + " " + offlineRewriteBody(_loc5_);
         }
         else
         {
            _loc1_ = offlineRewriteBody(_loc1_);
         }
${clause}`);
let words = ['草','w.','习','妈','奶子','ｗ.'];
if (!fixture) {
  const box = {window: {}};
  vm.runInNewContext(fs.readFileSync(path.join(here, 'data', 'words-zh-cn.js'), 'utf8'), box);
  words = box.window.HEROES_WORDS_ZH_CN;
}
const aliases = JSON.parse(fs.readFileSync(path.join(here, 'replacements.json'), 'utf8'));
const literals = x => JSON.stringify(x).replaceAll('\u2028','\\u2028').replaceAll('\u2029','\\u2029');
const aliasStatements = Object.entries(aliases).map(([k, v]) => `offlineAliases[${literals('k:' + k)}] = ${literals(v)};`);
// Separate blocks to keep individual literals and AVM1 push batches small.
const chunks = [];
for (let i = 0; i < words.length; i += 128) chunks.push('offlineWords = offlineWords.concat(' + literals(words.slice(i, i + 128)) + ');');
const setup = ['var offlineWords = [];', ...chunks, 'var offlineAliases = {};', ...aliasStatements].join('\n');
const logic = setup + '\n' + fs.readFileSync(path.join(here, 'offline-chat-rewrite.as'), 'utf8');
fs.mkdirSync(path.dirname(output), {recursive: true});
fs.writeFileSync(output, source.slice(0, start) + logic + '\n' + submit + source.slice(end));
fs.writeFileSync(path.join(outputDir, 'offline-submit-test.js'), logic + '\n' + submit);
console.log(output + ' (' + words.length + ' entries)');

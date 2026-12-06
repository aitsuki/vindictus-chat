const fs = require('node:fs');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const full = process.argv.includes('--full');
const roundtrip = process.argv.includes('--roundtrip');
const profile = roundtrip ? (full ? 'offline-roundtrip-full' : 'offline-roundtrip') : (full ? 'offline-chat-full' : 'offline-chat-fixture');
let script = fs.readFileSync(`.tools/${profile}/${roundtrip ? 'scripts/frame_1/DoAction.as' : 'offline-submit-test.js'}`, 'utf8');
if (roundtrip) {
  const start = script.indexOf('var offlineWords =');
  const end = script.indexOf('function setMegaphoneScroll(', start);
  assert(start >= 0 && end > start, 'generated source anchors');
  script = script.slice(start, end);
}
const channels = ['CHANNEL','PARTY','GUILD','WHISPER','MEGAPHONE','AFREECATV','GROUPTALK','CHARACTER'];
const setup = {
  inputText: {text:''}, calls: [], formats: [],
  replace: (s,a,b) => s.split(a).join(b), eraseHeroesMLTag: s => s,
  feature_isEnable: key => key === 'zhCN', indexOfSpace: s => s.indexOf(' '),
  ChatPanelEmoticons: false, isHelpTxt: s => s === 'help', HELP: 0,
  addMessage() {}, updateAll() {}, panel: {Tooltip_ChatMode: {t_Str:{text:''}}},
  talkTargetEnabled: Array(channels.length).fill(true), tabDataList: [{no: 42}],
  selectedTalkTargetTabIndex: 0, g_currentCharacterChatRoomID: 9,
  fscommand(panel, msg) { setup.calls.push([panel,msg]); },
  clearChatInput() { setup.inputText.text = ''; },
  setFormatWhisper(name) { setup.formats.push(name); }, setFormatMegaphone() {}
};
for (const [i,name] of channels.entries()) setup['TALKTARGET_'+name] = i;
vm.createContext(setup);
vm.runInContext(script, setup);
if (full) {
  const words = {window: {}};
  vm.runInNewContext(fs.readFileSync('data/words-zh-cn.js', 'utf8'), words);
  assert.deepEqual(Array.from(setup.offlineWords), Array.from(words.window.HEROES_WORDS_ZH_CN));
}
function send(channel, message, expected) {
  setup.selectedTalkTarget = setup['TALKTARGET_'+channel];
  setup.inputText.text = message;
  setup.calls.length = 0;
  vm.runInContext('sendChatMessage()', setup, {timeout: 5000});
  assert.deepEqual(setup.calls, expected == null ? [] : [['ChatPanel_V2',expected]], message);
}
send('CHANNEL','草w，奶妈','TownSay.愺vv，奶*');
send('PARTY','奶子','PartySay.**');
send('PARTY','奶.子','PartySay.**');
send('GUILD','   ','GuildSay.   ');
send('GROUPTALK','习惯','GroupTalkSay.42.*惯');
send('WHISPER','/w 草w 草','WhisperSay.草w 愺');
assert.deepEqual(setup.formats, ['草w']);
send('MEGAPHONE','/m 草w w','MegaphoneSay.草w vv');
send('CHARACTER','奶','CharacterChatSay.奶');
send('CHANNEL','/w 草','TownSay./w 草');
send('CHANNEL','/help',null);
send('CHANNEL','',null); // no new submission when no input was typed
assert.equal(setup.offlineRewriteBody(''), '');
console.log(`${profile}: rewrite, route metadata, slash commands, all-star and whitespace submissions passed`);

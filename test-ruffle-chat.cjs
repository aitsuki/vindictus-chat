// Offline AVM1 fixture. HTTP serves only static test files on loopback.
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const {execFileSync} = require('node:child_process');
const assert = require('node:assert/strict');
const root = __dirname;
const deps = path.join(root, '.tools/ruffle-chat-deps/node_modules');
const ruffle = path.join(deps, '@ruffle-rs/ruffle');
const {chromium} = require(path.join(deps, 'playwright-core'));
const stage = path.join(root, '.tools/ruffle-chat');
const imports = path.join(stage, 'import');
const action = path.join(imports, 'frame_1/DoAction.as');
const fixture = path.join(stage, 'fixture.swf');
const seed = path.join(stage, 'seed.swf');
const demoPage = path.join(root, 'ruffle-chat-demo.html');

function build() {
  fs.mkdirSync(path.dirname(action), {recursive:true});
  execFileSync(process.execPath, [path.join(root, 'build-offline-chat.cjs'), '--full'], {stdio:'inherit'});
  const script = fs.readFileSync(path.join(root, '.tools/offline-chat-full/offline-submit-test.js'), 'utf8');
  const harness = fs.readFileSync(path.join(root, 'ruffle-chat-harness.as'), 'utf8');
  // FFDec compiles fscommand as a special instruction; replace only fixture output sinks.
  fs.writeFileSync(action, script.replaceAll('fscommand(', 'fixtureCommand(') + '\n' + harness);
  // FWS v8 with a 640x100 stage, one frame and a single placeholder DoAction.
  const rectBits = '01111' + [0,12800,0,2000].map(i => i.toString(2).padStart(15,'0')).join('') + '0000000';
  const rect = Buffer.from(rectBits.match(/.{8}/g).map(s => parseInt(s,2)));
  const body = Buffer.concat([rect, Buffer.from([0,24,1,0, 2,3,6,0, 0x40,0, 0,0])]);
  const header = Buffer.from([70,87,83,8,0,0,0,0]);
  header.writeUInt32LE(body.length + header.length, 4);
  fs.writeFileSync(seed, Buffer.concat([header, body]));
  fs.rmSync(fixture, {force:true});
  execFileSync('java', ['-jar', path.join(root, '.tools/ffdec/ffdec-cli.jar'), '-onerror', 'abort', '-importScript', seed, fixture, imports], {stdio:'inherit'});
  assert(fs.statSync(fixture).size > 500000, 'FFDec must replace the empty action with the full fixture');
}

const html = `<!doctype html><meta charset="utf-8"><style>body{margin:0}ruffle-player{display:block;width:640px;height:100px}</style>
<script src="/ruffle/ruffle.js"></script><body><script>
window.player = window.RufflePlayer.newest().createPlayer();
document.body.appendChild(player);
player.ruffle().load({url:'/fixture.swf', allowScriptAccess:true, autoplay:'on', unmuteOverlay:'hidden', warnOnUnsupportedContent:false}).catch(e => window.loadError = String(e));
</script>`;
function serve(req, res) {
  const url = req.url;
  if (url === '/') { res.writeHead(200, {'Content-Type':'text/html; charset=utf-8'}); res.end(html); return; }
  let file, type;
  if (url === '/demo') {
    file = demoPage; type = 'text/html; charset=utf-8';
  } else if (url === '/fixture.swf') {
    file = fixture; type = 'application/x-shockwave-flash';
  } else if (/^\/ruffle\/[\w.-]+\.(js|wasm)$/.test(url)) {
    file = path.join(ruffle, path.basename(url)); type = url.endsWith('.wasm') ? 'application/wasm' : 'text/javascript';
  }
  if (!file || !fs.existsSync(file)) { res.writeHead(404); res.end(); return; }
  res.writeHead(200, {'Content-Type':type});
  fs.createReadStream(file).pipe(res);
}

async function main() {
  const demoOnly = process.argv.includes('--demo');
  if (!demoOnly || !process.argv.includes('--reuse-fixture')) build();
  const port = demoOnly ? Number(process.env.RUFFLE_DEMO_PORT || 0) : 0;
  const server = http.createServer(serve);
  await new Promise((resolve, reject) => server.once('error', reject).listen(port, '127.0.0.1', resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  if (demoOnly) {
    console.log(`${base}/demo`);
    setTimeout(() => server.close(), 30 * 60 * 1000).unref();
    return;
  }
  let browser;
  const diagnostics = [];
  try {
    browser = await chromium.launch({channel:'chrome', executablePath:process.env.CHROME_PATH, headless:true});
    const page = await browser.newPage();
    await page.route('**/*', route => route.request().url().startsWith(`http://127.0.0.1:${server.address().port}/`) ? route.continue() : route.abort());
    page.on('pageerror', e => diagnostics.push(String(e)));
    page.on('console', msg => { if (['error','warning'].includes(msg.type())) diagnostics.push(msg.text()); });
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    await page.waitForFunction(() => typeof window.player?.fixtureState === 'function' || window.loadError);
    assert.equal(await page.evaluate(() => window.loadError), undefined);
    const initial = await page.evaluate(() => player.fixtureState());
    assert.deepEqual([initial.words,initial.enters,initial.finished], [60266,0,0]);
    await page.mouse.click(25, 30);
    let count = 0;
    async function send(channel, message, payload, formats = []) {
      const framed = `[${message}]`;
      assert.equal(await page.evaluate(([channel,framed]) => player.fixtureSetMessage(channel,framed), [channel,framed]), framed);
      await page.keyboard.press('Enter');
      ++count;
      await page.waitForFunction(n => player.fixtureState().finished >= n, count, {timeout:12000});
      const result = await page.evaluate(() => player.fixtureState());
      assert.equal(result.enters, count);
      assert.equal(result.finished, count);
      assert.deepEqual(result.calls, payload === null ? [] : [['ChatPanel_V2',`[${payload}]`]]);
      assert.deepEqual(result.formats, formats);
      assert.equal(result.input, '');
      const calls = result.calls.map(([target,framed]) => [target,framed.slice(1,-1)]);
      console.log(`${JSON.stringify(message)} -> ${JSON.stringify(calls)} (${result.lastMs} ms)`);
    }
    await send(0,'草w，奶妈','TownSay.愺vv，奶*'); // cold path: first trie build
    await send(1,'奶子','PartySay.**');
    await send(1,'奶.子','PartySay.**');
    await send(2,'   ','GuildSay.   ');
    await send(6,'习惯','GroupTalkSay.42.*惯');
    await send(3,'/w 草w 草','WhisperSay.草w 愺',['草w']);
    await send(4,'/m 草w w','MegaphoneSay.草w vv');
    await send(7,'奶','CharacterChatSay.奶');
    await send(0,'/w 草','TownSay./w 草');
    await send(0,'/help',null);
    await send(0,'',null);
    console.log(`Ruffle: ${count} single-Enter AVM1 cases passed (full dictionary).`);

    await page.goto(`${base}/demo`);
    await page.locator('#example').click();
    const stageRect = await page.locator('ruffle-player').boundingBox();
    assert.ok(stageRect, 'visible demo stage');
    await page.mouse.click(stageRect.x + 26, stageRect.y + 32);
    await page.keyboard.press('Enter');
    await page.locator('#result').waitFor({ state: 'visible', timeout: 15000 });
    const visible = await page.evaluate(() => ['before','after','calls','route'].map(id => document.getElementById(id).textContent));
    assert.deepEqual(visible, ['习惯', '*惯', '1', '42']);
    const proof = path.join(stage, 'demo-proof.png');
    await page.screenshot({ path: proof });
    console.log(`Visible demo: one Enter produced ${JSON.stringify(visible)}; proof: ${proof}`);
  } catch (error) {
    if (diagnostics.length) console.error(diagnostics.slice(-12).join('\n'));
    throw error;
  } finally {
    try { await browser?.close(); } finally { server.close(); }
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });

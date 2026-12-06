'use strict';

const assert = require('node:assert/strict');
const { spawn, execFileSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { once } = require('node:events');
const test = require('node:test');
const { rewriteDraft } = require('./clipboard-draft.cjs');

const csc = path.join(process.env.WINDIR || 'C:\\Windows', 'Microsoft.NET', 'Framework64', 'v4.0.30319', 'csc.exe');
const decode = value => Buffer.from(value, 'base64').toString('utf8');
const desktop = process.env.NOBAN_TEST_DESKTOP_CLIPBOARD === '1';

test(`real Windows clipboard round-trip (${desktop ? 'opt-in desktop clipboard' : 'isolated window station'})`, {
  skip: process.platform !== 'win32' || !fs.existsSync(csc),
  timeout: 15000,
}, async context => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'clipboard-draft-host-'));
  let child;
  let closed;
  let timer;
  try {
    const exe = path.join(temp, 'ClipboardDraftLocalHost.exe');
    execFileSync(csc, ['/nologo', '/target:exe', '/platform:x64', '/reference:System.Windows.Forms.dll',
      `/out:${exe}`, ...['ClipboardDraftLocalHost.cs', 'ClipboardDraftDesktopLease.cs'].map(file => path.join(__dirname, file))],
    { windowsHide: true, timeout: 5000 });
    child = spawn(exe, desktop ? ['--desktop-clipboard'] : [], { windowsHide: true });
    closed = once(child, 'close');
    child.stdin.on('error', () => {});
    // In desktop mode EOF gives the child a chance to restore its backup; never kill it.
    timer = setTimeout(() => desktop ? child.stdin.end() : child.kill(), 8000);
    let stderr = '';
    child.stderr.setEncoding('utf8').on('data', chunk => { stderr += chunk; });
    const lines = readline.createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    const next = async () => {
      const line = await lines.next();
      if (line.done) {
        await closed;
        throw new Error(`Private clipboard test host exited: ${stderr.trim()}`);
      }
      return line.value;
    };
    const trace = [];
    const command = async value => {
      child.stdin.write(`${value}\n`);
      const reply = await next();
      trace.push(`${value.split(' ')[0]}:${reply.split(' ').slice(0, 2).join(' ').replace(/^draft .*/, 'draft')}`);
      return reply;
    };
    let first;
    try {
      first = await next();
    } catch (error) {
      if (desktop || stderr.trim() !== 'CreateWindowStation failed (Win32 5).') throw error;
      context.skip('Windows denied creation of an isolated clipboard; desktop clipboard was not used');
      return;
    }
    const ready = /^ready (\d+)$/.exec(first);
    assert.ok(ready, 'private clipboard did not initialize');
    let sequence = Number(ready[1]);
    const io = {
      focusToken: () => 'private-test-textbox',
      clipboardSequence: () => sequence,
      async copyDraft(target, previous) {
        assert.equal(target, 'private-test-textbox');
        const reply = /^copied (\d+) (\S*)$/.exec(await command(`copy ${previous}`));
        if (!reply) return null;
        sequence = Number(reply[1]);
        return { sequence, text: decode(reply[2]) };
      },
      async pasteDraft(target, previous, text) {
        assert.equal(target, 'private-test-textbox');
        const encoded = Buffer.from(text, 'utf8').toString('base64');
        const reply = /^pasted (\d+)$/.exec(await command(`paste ${previous} ${encoded}`));
        if (!reply) return null;
        sequence = Number(reply[1]);
        return { sequence };
      },
    };
    const status = await rewriteDraft(io, text => text.replace('ABC', '***'));
    const draft = decode((await command('draft')).slice(6));
    child.stdin.end('quit\n');
    if (desktop) assert.equal(await next(), 'cleanup restored');
    assert.deepEqual(await closed, [0, null], stderr);
    assert.equal(status, 'verified', trace.join(', '));
    assert.equal(draft, 'test *** 123');
  } finally {
    clearTimeout(timer);
    if (child && child.exitCode == null && child.signalCode == null) {
      if (desktop) child.stdin.end();
      else child.kill();
    }
    if (closed) await closed.catch(() => {});
    fs.rmSync(temp, { recursive: true, force: true });
  }
});

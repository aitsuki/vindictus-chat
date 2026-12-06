'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { rewriteDraft } = require('./clipboard-draft.cjs');

function harness() {
  const io = {
    target: 'game-chat-1',
    sequence: 7,
    draft: 'test ABC 123',
    clipboard: 'unrelated',
    pastes: 0,
    focusToken() { return this.target; },
    clipboardSequence() { return this.sequence; },
    async copyDraft(target, previous) {
      if (this.target !== target || this.sequence !== previous) return null;
      this.clipboard = this.draft;
      return { sequence: ++this.sequence, text: this.clipboard };
    },
    async pasteDraft(target, previous, text) {
      if (this.target !== target || this.sequence !== previous) return null;
      ++this.pastes;
      this.clipboard = text;
      if (!this.discardPaste) this.draft = text;
      return { sequence: ++this.sequence };
    },
  };
  return io;
}

const redact = text => text.replace('ABC', '***');

test('verifies a fresh copy of the actual replacement', async () => {
  const io = harness();
  assert.equal(await rewriteDraft(io, redact), 'verified');
  assert.equal(io.draft, 'test *** 123');
  assert.equal(io.sequence, 10);
});

test('does not paste when the initial copy left stale clipboard content', async () => {
  const io = harness();
  io.copyDraft = async () => ({ sequence: io.sequence, text: io.clipboard });
  assert.equal(await rewriteDraft(io, redact), 'copy-not-confirmed');
  assert.equal(io.pastes, 0);
});

test('does not paste after focus changes mid-rewrite', async () => {
  const io = harness();
  assert.equal(await rewriteDraft(io, text => {
    io.target = 'different-input';
    return redact(text);
  }), 'focus-changed');
  assert.equal(io.pastes, 0);
});

test('does not paste after the clipboard changes mid-rewrite', async () => {
  const io = harness();
  assert.equal(await rewriteDraft(io, text => {
    ++io.sequence;
    return redact(text);
  }), 'clipboard-changed');
  assert.equal(io.pastes, 0);
});

test('does not mistake a paste request for actual write-back', async () => {
  const io = harness();
  io.discardPaste = true;
  assert.equal(await rewriteDraft(io, redact), 'paste-not-confirmed');
  assert.equal(io.draft, 'test ABC 123');
});

test('rejects stale readback even when the clipboard already contains the expected text', async () => {
  const io = harness();
  const copy = io.copyDraft.bind(io);
  io.copyDraft = async (target, previous) => io.pastes
    ? { sequence: io.sequence, text: io.clipboard }
    : copy(target, previous);
  assert.equal(await rewriteDraft(io, redact), 'paste-not-confirmed');
});

test('does not rewrite slash commands', async () => {
  const io = harness();
  io.draft = '  /command ABC';
  assert.equal(await rewriteDraft(io, redact), 'unsupported-draft');
  assert.equal(io.pastes, 0);
});

test('allows valid redaction that only leaves stars and spaces', async () => {
  const io = harness();
  io.draft = ' ABC ';
  assert.equal(await rewriteDraft(io, redact), 'verified');
  assert.equal(io.draft, ' *** ');
});

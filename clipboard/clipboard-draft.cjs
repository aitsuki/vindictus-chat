'use strict';

// Offline controller. An eventual adapter must implement the guarded clipboard
// operations against a known draft target. This module neither binds nor sends keys.
async function rewriteDraft(io, rewrite) {
  const target = io.focusToken();
  if (target == null) return 'no-draft-focus';

  const previous = io.clipboardSequence();
  const original = await io.copyDraft(target, previous);
  if (io.focusToken() !== target) return 'focus-changed';
  if (!freshCopy(original, previous, io)) return 'copy-not-confirmed';
  if (!original.text || original.text.length > 32768 ||
      /^[ \t]*\//u.test(original.text) || /[\r\n\u0000]/u.test(original.text)) {
    return 'unsupported-draft';
  }

  const replacement = await rewrite(original.text);
  if (replacement === original.text) return 'unchanged';
  if (typeof replacement !== 'string' || !replacement || replacement.length > 32768 ||
      /^[ \t]*\//u.test(replacement) || /[\r\n\u0000]/u.test(replacement)) {
    return 'unsupported-replacement';
  }
  if (io.focusToken() !== target) return 'focus-changed';
  if (io.clipboardSequence() !== original.sequence) return 'clipboard-changed';

  // The adapter must recheck both guards immediately before acting. A
  // successful paste request only means the request was issued, not applied.
  const paste = await io.pasteDraft(target, original.sequence, replacement);
  if (io.focusToken() !== target) return 'focus-changed';
  if (!paste || paste.sequence === original.sequence ||
      paste.sequence !== io.clipboardSequence()) {
    return 'paste-not-confirmed';
  }

  // Read the draft back via a *new* copy. Reading the clipboard used by the
  // paste would always see the replacement even when the draft never changed.
  const observed = await io.copyDraft(target, paste.sequence);
  if (io.focusToken() !== target) return 'focus-changed';
  if (!freshCopy(observed, paste.sequence, io) || observed.text !== replacement) {
    return 'paste-not-confirmed';
  }
  return 'verified';
}

function freshCopy(copy, previous, io) {
  return copy != null && copy.sequence !== previous &&
    copy.sequence === io.clipboardSequence() && typeof copy.text === 'string';
}

module.exports = { rewriteDraft };

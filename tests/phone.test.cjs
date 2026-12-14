// The phone page's own rules, checked without a browser: `node --test tests/phone.test.cjs`.
const {test} = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const vm = require('node:vm');

// Without a `document` the script only defines its helpers.
const page = {};
vm.runInNewContext(
  readFileSync('assets/phone/app.js', 'utf8') + '\nObject.assign(out, {applyMarks, clashes, sortMarks, clock, wavBytes, REASONS});',
  {out: page, DataView, ArrayBuffer, Object, Math, String},
);

test('the final text is the draft with the marks applied, as on the computer', () => {
  // The same case as src/freebench.rs (final_text_is_the_draft_with_the_marks_applied).
  const words = 'איך בין געגאנגען אין שול היינט'.split(' ');
  const marks = [
    {start: 6, end: 6, right: 'אינדערפרי', reason: 'dropped'},
    {start: 5, end: 6, right: null, reason: 'fluency'},
    {start: 2, end: 3, right: 'געפארן', reason: 'wrong'},
    {start: 3, end: 4, right: '', reason: 'weird'},
    {start: 0, end: 0, right: 'נעכטן', reason: 'dropped'},
  ];
  assert.equal(page.applyMarks(words, marks), 'נעכטן איך בין געפארן שול היינט אינדערפרי');
  assert.equal(page.applyMarks(words, []), words.join(' '));
  assert.equal(page.applyMarks(words, [{start: 1, end: 3, right: 'איינס  צוויי דריי', reason: 'wrong'}]), 'איך איינס צוויי דריי אין שול היינט');
});

test('marks may touch but never overlap', () => {
  const marks = [{start: 1, end: 3}, {start: 4, end: 4}];
  assert.equal(page.clashes(marks, 0, 1, -1), false);
  assert.equal(page.clashes(marks, 3, 4, -1), false);
  assert.equal(page.clashes(marks, 0, 2, -1), true);
  assert.equal(page.clashes(marks, 2, 5, -1), true);
  assert.equal(page.clashes(marks, 3, 5, -1), true, 'a span over a place between words');
  assert.equal(page.clashes(marks, 1, 1, -1), false, 'a place right before a span');
  assert.equal(page.clashes(marks, 3, 3, -1), false, 'a place right after a span');
  assert.equal(page.clashes(marks, 2, 2, -1), true, 'a place inside a span');
  assert.equal(page.clashes(marks, 4, 4, -1), true, 'the same place twice');
  assert.equal(page.clashes(marks, 1, 3, 0), false, 'the mark being edited does not clash with itself');
});

test('reasons match the ones the computer accepts', () => {
  const rust = readFileSync('src/freebench/review.rs', 'utf8');
  const list = rust.slice(rust.indexOf('pub const REASONS'), rust.indexOf('];', rust.indexOf('pub const REASONS')));
  const accepted = [...list.matchAll(/"([a-z-]+)"/g)].map(m => m[1]);
  assert.deepEqual([...page.REASONS.map(r => r[0]), 'dropped'].sort(), accepted.sort());
});

test('a recording is written as a plain 16-bit mono WAV', () => {
  const bytes = new DataView(page.wavBytes([0, 1, -1, 0.5], 48000));
  const text = at => String.fromCharCode(...[0, 1, 2, 3].map(i => bytes.getUint8(at + i)));
  assert.deepEqual([text(0), text(8), text(36)], ['RIFF', 'WAVE', 'data']);
  assert.equal(bytes.getUint16(22, true), 1);
  assert.equal(bytes.getUint32(24, true), 48000);
  assert.equal(bytes.getUint16(34, true), 16);
  assert.equal(bytes.getUint32(40, true), 8);
  assert.deepEqual([44, 46, 48, 50].map(at => bytes.getInt16(at, true)), [0, 32767, -32768, 16383]);
  assert.equal(page.clock(65.4), '1:05');
});

test('the page uses nothing a strict content policy blocks', () => {
  const html = readFileSync('assets/phone/index.html', 'utf8');
  assert.ok(!/ style=|<style|onclick=|<script(?![^>]* src=)/.test(html));
  assert.ok(!/src="\/|href="\//.test(html), 'addresses stay under the pairing code');
});

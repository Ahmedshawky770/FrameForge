import { test } from 'node:test';
import assert from 'node:assert/strict';
import { STRINGS, isRTL, translate } from './i18n.js';

test('translate resolves keys in the requested locale', () => {
  assert.equal(translate('en', 'btn.open'), 'Open File');
  assert.equal(translate('ar', 'btn.open'), 'فتح ملف');
});

test('translate falls back to English, then to the key itself', () => {
  // A key that exists in en but was removed from ar falls back to en.
  const enOnly = Object.keys(STRINGS.en).find((k) => !(k in STRINGS.ar));
  if (enOnly) {
    assert.equal(translate('ar', enOnly), STRINGS.en[enOnly]);
  }
  assert.equal(translate('en', 'no.such.key'), 'no.such.key');
});

test('translate substitutes {param} placeholders', () => {
  const key = Object.keys(STRINGS.en).find((k) => STRINGS.en[k].includes('{'));
  assert.ok(key, 'expected at least one parametrized en string');
  const param = STRINGS.en[key].match(/\{(\w+)\}/)[1];
  const out = translate('en', key, { [param]: 'X' });
  assert.ok(out.includes('X'), `placeholder not substituted in: ${out}`);
  assert.ok(!out.includes(`{${param}}`));
});

test('translate treats unknown locales as English', () => {
  assert.equal(translate('xx', 'btn.open'), 'Open File');
  assert.equal(translate(undefined, 'btn.open'), 'Open File');
});

test('en and ar tables cover the same keys', () => {
  assert.deepEqual(Object.keys(STRINGS.ar).sort(), Object.keys(STRINGS.en).sort());
});

test('isRTL is true only for Arabic', () => {
  assert.equal(isRTL('ar'), true);
  assert.equal(isRTL('en'), false);
});

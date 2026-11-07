import {test} from 'node:test';
import assert from 'node:assert/strict';
import {messageUses} from '../scripts/i18n-keys.ts';
import {en} from '../src/i18n-en.ts';
import {language, messageKey, parseLanguage, setLanguage, startupLanguage, t} from '../src/i18n.ts';
import {parseConfig} from '../src/store.ts';
import {actions} from '../src/actions.ts';

const vietnamese = /[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ]/iu;
const placeholders = (text: string) => [...text.matchAll(/\{(\d+)\}/g)].map(match => match[0]).sort();
function inEnglish<T>(action: () => T): T {
  const previous = language(); setLanguage('en');
  try { return action(); } finally { setLanguage(previous); }
}

test('every Vietnamese message in src has an English translation with the same placeholders', () => {
  const uses = messageUses(), keys = new Set(uses.map(use => use.key));
  const missing = uses.filter(use => vietnamese.test(use.key) && !(use.key in en)).map(use => `${use.file}:${use.line} ${use.key}`);
  assert.deepEqual(missing, []);
  for (const [key, value] of Object.entries(en)) {
    assert(keys.has(key), `Unused translation: ${key}`);
    assert.deepEqual(placeholders(value), placeholders(key), key);
    assert(!vietnamese.test(value) || value.includes('/'), `Untranslated: ${key}`);
    // Leading/trailing spaces and line breaks are layout; translations keep them.
    assert.equal(/^\s/.test(value), /^\s/.test(key), key); assert.equal(/\s$/.test(value), /\s$/.test(key), key);
  }
});

test('t keeps Vietnamese, translates English, reorders placeholders and falls back to the source', () => {
  const count = 3, name = 'api';
  assert.equal(t`Đã thêm repo: ${name}`, 'Đã thêm repo: api');
  assert.equal(messageKey(['Đã push ', '/', ' repo.']), 'Đã push {0}/{1} repo.');
  inEnglish(() => {
    assert.equal(t('Sẵn sàng nhận tác vụ'), 'Ready for tasks');
    assert.equal(t`Đã thêm repo: ${name}`, 'Repo added: api');
    assert.equal(t`Fetch all hoàn tất: ${count} repo`, 'Fetch all finished: 3 repos');
    assert.equal(t('Chuỗi chưa có bản dịch'), 'Chuỗi chưa có bản dịch');
    assert.equal(t`Chưa dịch ${name}`, 'Chưa dịch api');
    // Labels are read when shown, so a running TUI switches without restarting.
    assert.equal(actions.find(action => action.id === 'repo.add')!.label, 'Add repo');
  });
  assert.equal(actions.find(action => action.id === 'repo.add')!.label, 'Thêm repo');
});

test('language comes from --lang, then KAPYGIT_LANG, and the configuration only accepts vi or en', () => {
  assert.equal(startupLanguage(['node', 'cli', '--lang', 'en'], {KAPYGIT_LANG: 'vi'}), 'en');
  assert.equal(startupLanguage(['node', 'cli'], {KAPYGIT_LANG: 'en_US.UTF-8'}), 'en');
  assert.equal(startupLanguage(['node', 'cli'], {}), undefined);
  assert.equal(parseLanguage('VI'), 'vi'); assert.equal(parseLanguage('fr'), undefined);
  assert.equal(parseConfig({version: 1, repos: [], target: 'dev', language: 'en'}).language, 'en');
  assert.throws(() => parseConfig({version: 1, repos: [], target: 'dev', language: 'fr'}), /vi hoặc en/);
});

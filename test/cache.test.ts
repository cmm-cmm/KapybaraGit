import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {cachePath, loadStatusCache, saveStatusCache} from '../src/cache.ts';

test('status cache restores only configured repositories and expires after a day', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-cache-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const config = path.join(root, 'config.json');
  const snapshot = {path: '/api', branch: 'dev', dirty: 0, operation: '', branches: [{name: 'dev', sha: 'a'.repeat(40), upstream: '', current: true, ahead: 0, behind: 0}], remotes: []};
  await saveStatusCache(config, new Map([['/api', snapshot]]), ['/api']);
  assert.deepEqual((await loadStatusCache(config, ['/api'])).get('/api'), snapshot);
  assert.equal((await loadStatusCache(config, ['/other'])).size, 0);
  assert.equal((await loadStatusCache(config, ['/api'], Date.now() + 25 * 60 * 60 * 1000)).size, 0);
  assert.equal((await loadStatusCache(path.join(root, 'other.json'), ['/api'])).size, 0);
});

test('missing, corrupt, future and malformed caches never prevent startup', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-cache-invalid-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const config = path.join(root, 'config.json');
  assert.equal((await loadStatusCache(config, ['/api'])).size, 0);
  for (const data of ['{invalid', JSON.stringify({version: 9}), JSON.stringify({version: 1, repos: {'/api': {savedAt: new Date().toISOString(), status: {path: '/api', branches: 'bad'}}}}),
    JSON.stringify({version: 1, repos: {'/api': {savedAt: '2100-01-01', status: {path: '/api'}}}})]) {
    await writeFile(cachePath(config), data);
    assert.equal((await loadStatusCache(config, ['/api'])).size, 0);
  }
});

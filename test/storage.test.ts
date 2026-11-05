import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, readdir, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {Journal, journalPath} from '../src/journal.ts';
import {loadConfig, mergeTarget, saveConfig, updateRepoInfo} from '../src/store.ts';
import type {Config} from '../src/store.ts';

test('application settings and every repository context survive reload independently', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-context-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'config.json');
  let config: Config = {version: 1, repos: ['/api', '/web'], target: 'dev', workerCount: 4, cacheEnabled: false, mouseEnabled: false, askPushAfterMergeAll: true, autoSelectNewBranches: true, importRemoteBranches: false, activeRepo: '/web'};
  config = updateRepoInfo(config, '/api', {target: 'release/api', context: {checked: false, selected: [], known: ['dev', 'feature/a']}});
  config = updateRepoInfo(config, '/web', {context: {checked: true, selected: ['feature/b'], known: ['dev', 'feature/b']}});
  await saveConfig(config, file);
  const restored = await loadConfig(file);
  assert.deepEqual(restored, config);
  assert.equal(restored.mouseEnabled, false);
  assert.equal(restored.askPushAfterMergeAll, true);
  await saveConfig({...restored, askPushAfterMergeAll: false}, file);
  assert.equal((await loadConfig(file)).askPushAfterMergeAll, false);
  assert.equal(mergeTarget(restored, '/api'), 'release/api');
  assert.equal(mergeTarget(restored, '/web'), 'dev');
  assert.equal(mergeTarget({...restored, target: 'integration'}, '/api'), 'release/api');
  assert.equal(mergeTarget({...restored, target: 'integration'}, '/web'), 'integration');
  assert.equal(mergeTarget(updateRepoInfo(restored, '/api', {target: undefined}), '/api'), 'dev');
  await saveConfig({...restored, protectedBranches: ['release', 'MAIN']}, file);
  assert.deepEqual((await loadConfig(file)).protectedBranches, ['main', 'master', 'release']);
});

test('configuration rejects invalid worker limits and malformed repository contexts', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-invalid-config-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'config.json'), base: Config = {version: 1, repos: ['/api'], target: 'dev'};
  for (const workerCount of [0, 5, 1.5, '2', null]) {
    await writeFile(file, JSON.stringify({...base, workerCount}));
    await assert.rejects(loadConfig(file), /worker/);
  }
  for (const workerCount of [1, 2, 3, 4]) { await saveConfig({...base, workerCount}, file); assert.equal((await loadConfig(file)).workerCount, workerCount); }
  for (const mouseEnabled of [null, 'true', 0]) {
    await writeFile(file, JSON.stringify({...base, mouseEnabled}));
    await assert.rejects(loadConfig(file), /chuột/);
  }
  for (const askPushAfterMergeAll of [null, 'true', 0]) {
    await writeFile(file, JSON.stringify({...base, askPushAfterMergeAll}));
    await assert.rejects(loadConfig(file), /hỏi push/);
  }
  for (const value of [null, 'true', 0]) {
    await writeFile(file, JSON.stringify({...base, autoSelectNewBranches: value}));
    await assert.rejects(loadConfig(file), /tự chọn nhánh mới/);
    await writeFile(file, JSON.stringify({...base, importRemoteBranches: value}));
    await assert.rejects(loadConfig(file), /import nhánh remote/);
  }
  for (const protectedBranches of [null, 'main,master', [1], ['']]) {
    await writeFile(file, JSON.stringify({...base, protectedBranches}));
    await assert.rejects(loadConfig(file), /nhánh bảo vệ/);
  }
  await saveConfig({...base, protectedBranches: []}, file);
  assert.deepEqual((await loadConfig(file)).protectedBranches, ['main', 'master']);
  const config = updateRepoInfo(base, '/api', {context: {checked: true, selected: [], known: []}});
  await writeFile(file, JSON.stringify({...config, metadata: {'/api': {...config.metadata!['/api'], context: {checked: true, selected: null, known: []}}}}));
  await assert.rejects(loadConfig(file), /Ngữ cảnh/);
});

test('repo metadata survives reload and old path-only configurations remain supported', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-storage-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'workspace.json');
  const old: Config = {version: 1, repos: ['/repos/api'], target: 'dev'};
  await saveConfig(old, file);
  assert.deepEqual(await loadConfig(file), old);
  const addedAt = '2026-11-03T10:00:00.000Z';
  let current = updateRepoInfo(old, '/repos/api', {name: 'API chính', notes: 'Backend thanh toán', addedAt});
  current = updateRepoInfo(current, '/repos/api', {lastSyncAt: addedAt, connection: {checkedAt: addedAt, remotes: [{name: 'origin', online: true, latencyMs: 12}]}});
  await saveConfig(current, file);
  assert.deepEqual(await loadConfig(file), current);
  assert.equal(current.metadata?.['/repos/api']?.notes, 'Backend thanh toán');
  assert.throws(() => updateRepoInfo(current, '/not-managed', {}), /chưa được thêm/);
  await writeFile(file, JSON.stringify({...current, metadata: {'/repos/api': {name: 4}}}));
  await assert.rejects(loadConfig(file), /không hợp lệ/);
});

test('persistent logs retain ordering, repo/level/search filters and session identity', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-journal-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = journalPath(path.join(root, 'workspace.json'));
  const journal = new Journal(file);
  await journal.load();
  journal.append('Đã thêm API', {repo: '/api', action: 'repo.add', level: 'success'});
  journal.append('fetch thành công', {repo: '/web', action: 'sync'});
  journal.append('Lỗi origin', {repo: '/api', action: 'connection', level: 'error'});
  journal.append('\x1b[31mhttps://user:secret@example.test/repo\x1b[0m', {repo: '/api'});
  await journal.flush(); assert.equal(journal.error, '');
  const next = new Journal(file); await next.load();
  assert.deepEqual(next.entries, journal.entries);
  assert.notEqual(next.session, journal.session);
  assert.equal(next.filter({repo: '/api', errorsOnly: true}).length, 1);
  assert.equal(next.filter({query: 'FETCH'}).length, 1);
  assert(!JSON.stringify(next.entries).includes('secret'));
  assert(!JSON.stringify(next.entries).includes('\x1b'));
  assert.deepEqual(next.entries.map(e => e.action), ['repo.add', 'sync', 'connection', 'app']);
});

test('log rotation bounds disk files and memory and recovers a partially written tail', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-rotation-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'activity.jsonl');
  const journal = new Journal(file, {maxBytes: 1000, maxEntries: 4});
  for (let i = 0; i < 20; i++) journal.append(`record ${i} ${'x'.repeat(40)}`);
  await journal.flush();
  assert.equal(journal.entries.length, 4);
  assert.equal((await readdir(root)).length, 3);
  const saved = await readFile(file, 'utf8');
  await writeFile(file, saved + '{"partial":');
  const reload = new Journal(file, {maxBytes: 1000, maxEntries: 10}); await reload.load();
  reload.append('after restart'); await reload.flush();
  const final = new Journal(file, {maxBytes: 1000, maxEntries: 20}); await final.load();
  assert.equal(final.entries.at(-1)?.message, 'after restart');
  assert.equal(final.error, '');
});

test('log write failures are visible and do not reject unobserved promises', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-log-error-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const blocker = path.join(root, 'file'); await writeFile(blocker, 'not a directory');
  const journal = new Journal(path.join(blocker, 'activity.jsonl'));
  journal.append('visible in memory'); await journal.flush();
  assert.match(journal.error, /Không lưu được log/);
  assert.equal(journal.entries.length, 1);
});

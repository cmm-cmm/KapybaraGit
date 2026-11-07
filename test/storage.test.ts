import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, readdir, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {Journal, journalPath} from '../src/journal.ts';
import {configStamp, loadConfig, mergeTarget, parseConfig, saveConfig, updateConfigFile, updateRepoInfo, updateRepoInfos, updateWorkspaceContext} from '../src/store.ts';
import type {Config} from '../src/store.ts';

test('saving applies the change to the newest file so another session\'s repos and context survive', async t => {
  const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-config-'));
  t.after(() => rm(directory, {recursive: true, force: true}));
  const file = path.join(directory, 'config.json');
  const start: Config = {version: 1, repos: ['/api'], target: 'dev'};
  await saveConfig(start, file);
  // Both sessions read the same file; the second one adds a repo unchecked and saves first.
  const first = {config: await loadConfig(file), stamp: await configStamp(file)};
  const second = await updateConfigFile(file, await loadConfig(file), await configStamp(file), current => updateRepoInfos({...current, repos: [...current.repos, '/web']}, [{root: '/web', changes: {context: {checked: false, selected: [], known: []}}}]));
  assert.deepEqual(second.config.repos, ['/api', '/web']);
  const saved = await updateConfigFile(file, first.config, first.stamp, current => ({...current, repoFilter: 'changes'}));
  assert.deepEqual(saved.config.repos, ['/api', '/web']); assert.equal(saved.config.repoFilter, 'changes');
  // The first session only writes context for repos it tracks: the other session's unchecked repo stays unchecked.
  const context = await updateConfigFile(file, saved.config, saved.stamp, current => updateWorkspaceContext(current, {checked: new Set(['/api']), selected: new Map(), known: new Map(), roots: new Set(['/api'])}));
  assert.equal(context.config.metadata!['/web']!.context!.checked, false); assert.equal(context.config.metadata!['/api']!.context!.checked, true);
  assert.deepEqual(await loadConfig(file), context.config);
  // An unchanged file is not read again, and a no-op update does not write.
  const before = await readFile(file, 'utf8');
  const same = await updateConfigFile(file, context.config, context.stamp, current => current);
  assert.strictEqual(same.config, context.config); assert.equal(await readFile(file, 'utf8'), before);
});

test('bulk metadata and context updates preserve unrelated settings and skip equivalent selections', () => {
  let config: Config = {version: 1, repos: ['/api', '/web'], target: 'dev', activeRepo: '/api', workerCount: 3};
  config = updateRepoInfos(config, [{root: '/api', changes: {name: 'API', target: 'release/api', context: {checked: true, selected: ['feature/b', 'feature/a'], known: ['dev', 'feature/a', 'feature/b']}}}, {root: '/web', changes: {name: 'Web'}}]);
  const original = structuredClone(config), web = config.metadata!['/web'];
  const state = {checked: new Set(['/api']), selected: new Map([['/api', new Set(['feature/a', 'feature/b'])]]), known: new Map([['/api', new Set(['feature/b', 'dev', 'feature/a'])]]), activeRepo: '/api'};
  const initialized = updateWorkspaceContext(config, state);
  assert.strictEqual(updateWorkspaceContext(initialized, state), initialized);
  assert.deepEqual(initialized.metadata!['/api'], config.metadata!['/api']);
  const next = updateRepoInfos(config, [{root: '/api', changes: {name: 'Changed'}}, {root: '/api', changes: {notes: 'Retained name'}}]);
  assert.equal(next.metadata!['/api']!.name, 'Changed'); assert.equal(next.metadata!['/api']!.target, 'release/api');
  assert.strictEqual(next.metadata!['/web'], web); assert.deepEqual(config, original);
  state.selected.get('/api')!.delete('feature/a'); state.activeRepo = '/web';
  const changed = updateWorkspaceContext(initialized, state);
  assert.equal(changed.activeRepo, '/web'); assert.deepEqual(changed.metadata!['/api']!.context!.selected, ['feature/b']);
  assert.equal(changed.workerCount, 3); assert.equal(changed.metadata!['/api']!.target, 'release/api');
  assert.throws(() => updateRepoInfos(config, [{root: '/missing', changes: {name: 'Invalid'}}]), /chưa được thêm/);
  assert.strictEqual(updateRepoInfos(config, []), config);
});

test('batched journal preserves ordering, partial tails and entries added during flush while bounding memory', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-journal-batch-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'activity.jsonl'); await writeFile(file, '{"partial":');
  let changes = 0;
  const journal = new Journal(file, {maxEntries: 20, onChange: () => { if (++changes === 1) journal.append('late entry'); }});
  await journal.load();
  for (let index = 0; index < 300; index++) journal.append(`Record ${index} 界`);
  await journal.flush(); assert.equal(journal.error, ''); assert.equal(journal.entries.length, 20);
  assert(changes > 1 && changes < 300);
  const loaded = new Journal(file, {maxEntries: 500}); await loaded.load();
  assert.deepEqual(loaded.entries.map(entry => entry.message), [...Array.from({length: 300}, (_, index) => `Record ${index} 界`), 'late entry']);
});

test('journal batches rotate on UTF-8 record boundaries and recover after a failed write', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-journal-recovery-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const blocker = path.join(root, 'blocked'); await writeFile(blocker, 'not a directory');
  const journal = new Journal(path.join(blocker, 'activity.jsonl'), {maxBytes: 650, maxEntries: 50});
  journal.append('failed'); await journal.flush(); assert.match(journal.error, /Không lưu được log/);
  await rm(blocker);
  for (let index = 0; index < 25; index++) journal.append(`Record ${index} ` + '界'.repeat(30));
  await journal.flush(); assert.equal(journal.error, '');
  const files = await readdir(blocker); assert.equal(files.length, 3);
  const records: string[] = [];
  for (const suffix of ['.2', '.1', '']) {
    const data = await readFile(journal.file + suffix, 'utf8'); assert(Buffer.byteLength(data) <= 650);
    records.push(...data.split('\n').filter(Boolean).map(line => JSON.parse(line).message));
  }
  const loaded = new Journal(journal.file, {maxBytes: 650, maxEntries: 50}); await loaded.load();
  assert.deepEqual(loaded.entries.map(entry => entry.message), records); assert.match(records.at(-1)!, /^Record 24 /);
});

test('journal loads only the history needed for its recent window in chronological order', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-journal-window-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'activity.jsonl');
  const record = (id: number) => JSON.stringify({id: String(id), session: 'test', timestamp: '2026-11-05T00:00:00Z', level: 'info', action: 'test', message: `Entry ${id}`});
  await writeFile(file + '.2', 'x'.repeat(70_000));
  await writeFile(file + '.1', [record(0), record(1), record(2)].join('\n') + '\n');
  await writeFile(file, record(3) + '\n{"partial":');
  const journal = new Journal(file, {maxBytes: 1000, maxEntries: 3}); await journal.load();
  assert.deepEqual(journal.entries.map(entry => entry.message), ['Entry 1', 'Entry 2', 'Entry 3']);
});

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

test('recent palette commands keep known action IDs only, without duplicates, up to five', () => {
  const ids = ['repo.info', 'nope', 'repo.info', 'repo.add', 'repo.merge', 'repo.sync', 'repo.pull', 'repo.push'];
  assert.deepEqual(parseConfig({version: 1, repos: [], target: 'dev', recentCommands: ids}).recentCommands, ['repo.info', 'repo.add', 'repo.merge', 'repo.sync', 'repo.pull']);
  assert.throws(() => parseConfig({version: 1, repos: [], target: 'dev', recentCommands: 'repo.info'}), /recentCommands/);
});

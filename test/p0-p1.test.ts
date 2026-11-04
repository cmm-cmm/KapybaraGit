import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {contextActions, disabledReason, validateBindings} from '../src/actions.ts';
import {ActivityGate, Navigation} from '../src/navigation.ts';
import {parseConfig} from '../src/store.ts';
import {bundle, exportWorkspace, importWorkspace, listPresets, readBundle, savePreset} from '../src/profiles.ts';
import {Journal} from '../src/journal.ts';
import {WorkerPool} from '../src/pool.ts';
import {git} from '../src/git.ts';

test('action registry filters by context, explains disabled writes and rejects conflicting/fixed bindings', () => {
  assert(contextActions('graph', 'branch local').some(action => action.id === 'branch.create'));
  assert(!contextActions('logs').some(action => action.id === 'branch.create'));
  const action = contextActions('graph').find(action => action.id === 'branch.delete')!;
  assert.match(disabledReason(action, {context: 'graph', hasRepo: true, localBranch: true, protected: true}), /bảo vệ/);
  assert.match(disabledReason(action, {context: 'graph', hasRepo: true, localBranch: true, currentBranch: true}), /checkout/);
  assert.deepEqual(validateBindings({'branch.create': '!'}), {'branch.create': '!'});
  assert.throws(() => validateBindings({'branch.create': 'x'}), /Trùng phím/);
  assert.throws(() => validateBindings({'page.graph': '!'}), /cố định/);
  assert.throws(() => validateBindings({'not.an.action': 'z'}));
});

test('navigation retains actual screen state and task idle includes asynchronous result application', async () => {
  const navigation = new Navigation<{name: string; cursor: number}>();
  const graph = {name: 'graph', cursor: 7}; navigation.push(graph);
  const revision = navigation.revision; navigation.push({name: 'commit', cursor: 3});
  assert(!navigation.accepts(revision)); assert.equal(navigation.back(), graph); assert.equal(navigation.current?.cursor, 7);
  const gate = new ActivityGate(); let finish!: () => void, applied = false;
  const task = gate.run(async () => { await new Promise<void>(resolve => { finish = resolve; }); applied = true; });
  assert(gate.busy); const idle = gate.whenIdle().then(() => assert(applied)); finish(); await Promise.all([task, idle]); assert(!gate.busy);
});

test('workspace bundles and named presets preserve app/repo context but exclude connection secrets', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-presets-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5}));
  const file = path.join(root, 'settings.json');
  const config = parseConfig({version: 1, repos: ['/repo'], target: 'dev', workerCount: 3, keybindings: {'branch.create': '!'}, refreshSeconds: 10, autoFetchSeconds: 0,
    metadata: {'/repo': {name: 'Repo', notes: 'Context', addedAt: new Date().toISOString(), target: 'release', context: {checked: true, selected: ['feature/a'], known: ['dev', 'feature/a']}, connection: {checkedAt: new Date().toISOString(), remotes: [{name: 'origin', online: false, latencyMs: 1, error: 'https://token:secret@github.com/repo'}]}}}});
  await exportWorkspace(file, config);
  assert(!(await readFile(file, 'utf8')).includes('secret'));
  const imported = await importWorkspace(file); assert.equal(imported.workerCount, 3); assert.equal(imported.metadata?.['/repo']?.context?.selected[0], 'feature/a');
  await Promise.all([savePreset(file, 'Work', imported), savePreset(file, 'Test', {...imported, workerCount: 1})]);
  const presets = await listPresets(file); assert.equal(readBundle(presets.Work).workerCount, 3); assert.equal(readBundle(presets.Test).workerCount, 1);
  assert.deepEqual(bundle(config).config, imported);
  for (const value of [-1, 1, 301, 1.5]) assert.throws(() => parseConfig({...config, refreshSeconds: value}));
  assert.throws(() => readBundle({format: 'other', version: 1, config}));
  await writeFile(file, 'invalid'); await assert.rejects(importWorkspace(file));
});

test('journal redacts URL userinfo, query tokens and Authorization headers', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-redact-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5}));
  const journal = new Journal(path.join(root, 'activity.jsonl'));
  journal.append('https://user:password@host/repo?token=private&access_token=secret Authorization: Bearer hidden'); await journal.flush();
  const contents = await readFile(journal.file, 'utf8');
  for (const secret of ['password', 'private', 'secret', 'hidden']) assert(!contents.includes(secret));
});

test('read jobs deduplicate within a mutation epoch, serialize after writes and expose metrics/idle', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-dedupe-')); const pool = new WorkerPool({size: 2});
  t.after(async () => { await pool.close(); await rm(root, {recursive: true, force: true, maxRetries: 5}); });
  await git(root, ['init', '--initial-branch=dev']); await git(root, ['config', 'user.name', 'Test']); await git(root, ['config', 'user.email', 'test@example.test']);
  await git(root, ['-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'base']);
  const first = pool.submit('graph', {root}), duplicate = pool.submit('graph', {root}); assert.equal(first.id, duplicate.id);
  const create = pool.submit('branchCreate', {root, name: 'feature/new', sha: await git(root, ['rev-parse', 'HEAD'])});
  const fresh = pool.submit('graph', {root}); assert.notEqual(fresh.id, first.id);
  await Promise.all([first.promise, duplicate.promise, create.promise]); assert((await fresh.promise).branches.some(branch => branch.name === 'feature/new'));
  await pool.whenIdle(); assert(!pool.hasWork); assert(pool.jobs.find(job => job.id === fresh.id)?.commands! > 0);
});

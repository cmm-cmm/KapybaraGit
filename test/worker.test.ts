import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {git} from '../src/git.ts';
import {WorkerPool} from '../src/pool.ts';
import type {RepoInfo} from '../src/store.ts';
import {setTimeout as delay} from 'node:timers/promises';

async function waitFor(check: () => boolean) {
  const deadline = Date.now() + 5000;
  while (!check()) { if (Date.now() > deadline) throw new Error('Worker state timeout'); await delay(10); }
}

test('queued priorities can advance another repo while preserving read/write order within each repo', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-priority-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const first = path.join(root, 'first'), second = path.join(root, 'second'), third = path.join(root, 'third');
  await git(root, ['init', '--initial-branch=dev', first]);
  await git(first, ['-c', 'user.name=Test', '-c', 'user.email=test@example.test', '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'Base']);
  await git(root, ['clone', first, second]); await git(root, ['clone', first, third]);
  const sha = await git(first, ['rev-parse', 'HEAD']), started: string[] = [];
  const pool = new WorkerPool({size: 1, onChange: () => {
    for (const job of pool.jobs) if (job.status === 'running' && !started.includes(job.id)) started.push(job.id);
  }});
  t.after(() => pool.close());
  const read = pool.submit('status', {root: first});
  const write = pool.submit('branchCreate', {root: first, name: 'feature/queued', sha}, 100);
  const other = pool.submit('status', {root: second}, 10);
  const background = pool.submit('status', {root: third}, -1);
  const after = pool.submit('status', {root: first}, 200);
  await Promise.all([read.promise, write.promise, other.promise, background.promise, after.promise]);
  assert.deepEqual(started, [other.id, read.id, write.id, after.id, background.id]);
  assert(!(await read.promise).branches.some(branch => branch.name === 'feature/queued'));
  assert((await after.promise).branches.some(branch => branch.name === 'feature/queued'));
  assert(pool.jobs.every(job => job.status === 'success'));
});

test('worker limits resize live without interrupting running jobs or dropping queued jobs', async t => {
  const pool = new WorkerPool({size: 4}); t.after(() => pool.close());
  await waitFor(() => pool.workers.every(worker => worker.status === 'idle'));
  const tasks = Array.from({length: 8}, () => pool.submit('check', {roots: []}));
  assert.equal(pool.workers.filter(worker => worker.status === 'busy').length, 4);
  pool.resize(1);
  assert.equal(pool.size, 1);
  assert.equal(pool.workers.filter(worker => worker.retiring).length, 3);
  await Promise.all(tasks.map(task => task.promise));
  await waitFor(() => pool.workers.length === 1);
  assert(pool.jobs.every(job => job.status === 'success'));
  assert(pool.jobs.slice(4).every(job => job.worker === 1));
  pool.resize(4); await waitFor(() => pool.workers.length === 4 && pool.workers.every(worker => worker.status === 'idle'));
  pool.resize(2); assert.equal(pool.workers.length, 2);
  for (const size of [0, 5, 1.5, NaN]) assert.throws(() => pool.resize(size), /1 đến 4/);
  assert.equal(pool.size, 2);
  await pool.close(); assert.throws(() => pool.resize(1), /đang đóng/);
});

test('default worker count is two and invalid initial sizes are rejected', async () => {
  const pool = new WorkerPool();
  assert.equal(pool.size, 2); assert.equal(pool.workers.length, 2); await pool.close();
  for (const size of [0, 5, 1.5]) assert.throws(() => new WorkerPool({size}), /1 đến 4/);
});

test('batch preparation uses each repository target and revalidates fresh Git before merging', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-targets-'));
  const pool = new WorkerPool({size: 2});
  t.after(async () => { await pool.close(); await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); });
  const repos = [path.join(root, 'api'), path.join(root, 'web')];
  for (const [index, repo] of repos.entries()) {
    await git(root, ['init', '--initial-branch=dev', repo]);
    for (const [key, value] of [['user.name', 'Test'], ['user.email', 'test@example.test'], ['commit.gpgsign', 'false']]) await git(repo, ['config', key!, value!]);
    await git(repo, ['commit', '--allow-empty', '-m', 'base']);
    if (index === 0) await git(repo, ['branch', 'release/api']);
    await git(repo, ['switch', '-c', 'feature/test']);
    await writeFile(path.join(repo, 'feature.txt'), 'feature');
    await git(repo, ['add', '.']); await git(repo, ['commit', '-m', 'feature']);
  }
  const plans = await pool.submit('prepare', {roots: repos, target: 'dev', targets: {[repos[0]!]: 'release/api'},
    selected: Object.fromEntries(repos.map(repo => [repo, ['feature/test']])), known: Object.fromEntries(repos.map(repo => [repo, ['dev', 'release/api', 'feature/test']]))}).promise;
  assert.deepEqual(plans.map(plan => plan.target), ['release/api', 'dev']);
  assert(plans.every(plan => plan.sources.length === 1 && plan.sources[0]!.name === 'feature/test'));
  await writeFile(path.join(repos[1]!, 'untracked.txt'), 'changed after preview');
  await assert.rejects(pool.submit('merge', {plans}).promise, /working tree/);
  assert.equal(await git(repos[0]!, ['branch', '--show-current']), 'feature/test');
  await rm(path.join(repos[1]!, 'untracked.txt'));
  await pool.submit('merge', {plans}).promise;
  assert.equal(await git(repos[0]!, ['branch', '--show-current']), 'release/api');
  assert.equal(await git(repos[1]!, ['branch', '--show-current']), 'dev');
});

test('jobs on linked worktrees of one repository queue behind each other once status reports the shared Git directory', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-worktrees-'));
  const pool = new WorkerPool({size: 2});
  t.after(async () => { await pool.close(); await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); });
  const main = path.join(root, 'main'), linked = path.join(root, 'linked'), other = path.join(root, 'other');
  for (const repo of [main, other]) {
    await git(root, ['init', '--initial-branch=dev', repo]);
    for (const [name, value] of [['user.name', 'Worker Test'], ['user.email', 'worker@example.test'], ['commit.gpgsign', 'false']]) await git(repo, ['config', name!, value!]);
    await git(repo, ['commit', '--allow-empty', '-m', 'base']);
  }
  await git(main, ['worktree', 'add', '-b', 'feature/linked', linked]);
  const [first, second, unrelated] = await Promise.all([main, linked, other].map(repo => pool.submit('status', {root: repo}).promise));
  assert.equal(first.commonDir, second.commonDir);
  assert.notEqual(first.commonDir, unrelated.commonDir);
  for (const state of [first, second, unrelated]) pool.shareRepository(state.path, state.commonDir);
  const jobs = [pool.submit('check', {roots: [main]}), pool.submit('check', {roots: [linked]}), pool.submit('check', {roots: [other]})];
  await Promise.all(jobs.map(job => job.promise));
  const [a, b, c] = jobs.map(job => pool.jobs.find(item => item.id === job.id)!);
  assert(b!.startedAt! >= a!.endedAt!, 'the linked worktree waited for the main worktree');
  assert(c!.startedAt! < b!.startedAt! || c!.startedAt! < a!.endedAt!, 'an unrelated repository was not held back');
});

test('session workers check connections, queue same-repo jobs, prepare/merge and graph without blocking the UI thread', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-workers-'));
  const metadata: {root: string; patch: Partial<RepoInfo>}[] = [];
  const messages: string[] = [];
  const pool = new WorkerPool({size: 2, onLog: text => messages.push(text), onMetadata: (root, patch) => metadata.push({root, patch})});
  t.after(async () => { await pool.close(); await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); });
  const remote = path.join(root, 'remote.git'), seed = path.join(root, 'seed'), local = path.join(root, 'local');
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['init', '--initial-branch=dev', seed]);
  for (const [name, value] of [['user.name', 'Worker Test'], ['user.email', 'worker@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(seed, ['config', name!, value!]);
  await writeFile(path.join(seed, 'base.txt'), 'base\n');
  await git(seed, ['add', '.']); await git(seed, ['commit', '-m', 'base']);
  await git(seed, ['remote', 'add', 'origin', remote]); await git(seed, ['push', '-u', 'origin', 'dev']);
  await git(root, ['clone', '-c', 'core.autocrlf=false', remote, local]);
  for (const [name, value] of [['user.name', 'Worker Test'], ['user.email', 'worker@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(local, ['config', name!, value!]);
  await git(seed, ['switch', '-c', 'feature/worker']);
  await writeFile(path.join(seed, 'feature.txt'), 'worker\n');
  await git(seed, ['add', '.']); await git(seed, ['commit', '-m', 'worker feature']); await git(seed, ['push', '-u', 'origin', 'feature/worker']);

  const check = pool.submit('check', {roots: [local]});
  // feature/worker is imported by this prepare's sync; opt in so it joins the merge.
  const prepare = pool.submit('prepare', {roots: [local], target: 'dev', selected: {[local]: []}, known: {[local]: ['dev']}, autoSelectNewBranches: true});
  const connection = await check.promise;
  assert.equal(connection[local]?.remotes[0]?.online, true);
  const plans = await prepare.promise;
  assert.deepEqual(plans[0]?.sources.map(s => s.name), ['feature/worker']);
  assert(pool.jobs.find(j => j.id === prepare.id)!.startedAt! >= pool.jobs.find(j => j.id === check.id)!.endedAt!);
  await pool.submit('merge', {plans}).promise;
  assert.equal(await readFile(path.join(local, 'feature.txt'), 'utf8'), 'worker\n');
  const graph = await pool.submit('graph', {root: local}).promise;
  assert(graph.branches.some(branch => branch.name === 'feature/worker'));
  assert(graph.rows.some(row => row.graph.includes('*')));
  const details = await pool.submit('commit', {root: local, sha: graph.headSha}).promise;
  assert.equal(details.subject, 'worker feature');
  assert((await pool.submit('diff', {root: local, sha: graph.headSha, file: 0}).promise).lines.some(line => line.kind === 'add' && line.text.includes('worker')));
  assert(metadata.some(e => e.root === local && e.patch.lastSyncAt));
  assert(metadata.some(e => e.root === local && e.patch.lastMergeAt));
  assert(pool.workers.every(w => w.heartbeat > 0 && w.status === 'idle'));
  assert(messages.length > 0);
  await assert.rejects(pool.submit('graph', {root: path.join(root, 'missing')}).promise);
  assert.equal(pool.jobs.at(-1)?.status, 'failed');
  assert((await pool.submit('graph', {root: local}).promise).commits.length > 0);
});

test('worker shutdown drains queued jobs and rejects subsequent submissions', async () => {
  const pool = new WorkerPool({size: 1});
  const one = pool.submit('check', {roots: []});
  const two = pool.submit('check', {roots: []});
  const closing = pool.close();
  assert.throws(() => pool.submit('check', {roots: []}), /đang đóng/);
  await Promise.all([one.promise, two.promise, closing]);
  assert(pool.jobs.every(j => j.status === 'success'));
  assert(pool.workers.every(w => w.status === 'stopped'));
});
test('prepare leaves branches first seen during sync unselected unless auto-select is enabled, and can skip importing them', async t => {
  const pool = new WorkerPool({size: 1}); t.after(() => pool.close());
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-autoselect-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const remote = path.join(root, 'remote.git'), seed = path.join(root, 'seed');
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['init', '--initial-branch=dev', seed]);
  for (const [name, value] of [['user.name', 'Worker Test'], ['user.email', 'worker@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(seed, ['config', name!, value!]);
  await git(seed, ['commit', '--allow-empty', '-m', 'base']);
  await git(seed, ['remote', 'add', 'origin', remote]); await git(seed, ['push', '-u', 'origin', 'dev']);
  for (const branch of ['feature/old', 'feature/new']) {
    await git(seed, ['switch', '-c', branch, 'dev']); await git(seed, ['commit', '--allow-empty', '-m', branch]); await git(seed, ['push', '-u', 'origin', branch]);
  }
  const clone = async (name: string) => {
    const local = path.join(root, name);
    await git(root, ['clone', '-c', 'core.autocrlf=false', remote, local]);
    await git(local, ['branch', '--track', 'feature/old', 'origin/feature/old']);
    return local;
  };
  // The UI already knew dev and feature/old; feature/new only exists on the remote.
  const request = (local: string, options: {autoSelectNewBranches?: boolean; importRemoteBranches?: boolean} = {}) => pool.submit('prepare', {
    roots: [local], target: 'dev', selected: {[local]: ['feature/old']}, known: {[local]: ['dev', 'feature/old']}, ...options}).promise;
  const byDefault = await clone('default');
  // An unseen branch created locally (no upstream) keeps being selected.
  await git(byDefault, ['branch', '--no-track', 'feature/local', 'dev']);
  assert.deepEqual((await request(byDefault))[0]?.sources.map(s => s.name), ['feature/local', 'feature/old']);
  assert.match(await git(byDefault, ['branch', '--list', 'feature/new']), /feature\/new/, 'still imported for review');
  const auto = await clone('auto');
  assert.deepEqual((await request(auto, {autoSelectNewBranches: true}))[0]?.sources.map(s => s.name), ['feature/new', 'feature/old']);
  const noImport = await clone('no-import');
  assert.deepEqual((await request(noImport, {autoSelectNewBranches: true, importRemoteBranches: false}))[0]?.sources.map(s => s.name), ['feature/old']);
  assert.equal(await git(noImport, ['branch', '--list', 'feature/new']), '');
});

test('status change epochs advance for repository writes but not for reads or Git identity edits', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-epoch-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  await git(root, ['-c', 'user.name=Test', '-c', 'user.email=test@example.test', '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'Base']);
  const pool = new WorkerPool({size: 1});
  t.after(() => pool.close());
  await pool.submit('status', {root}).promise;
  await pool.submit('clean', {root}).promise;
  assert.equal(pool.changeEpoch(root), 0);
  await pool.submit('configSet', {root, scope: 'local', key: 'user.name', value: 'Epoch Test', roots: [root]}).promise;
  assert.equal(pool.changeEpoch(root), 0);
  await pool.submit('branchCreate', {root, name: 'feature/epoch', sha: await git(root, ['rev-parse', 'HEAD'])}).promise;
  assert.equal(pool.changeEpoch(root), 1);
  await writeFile(path.join(root, 'dirty.txt'), 'dirty\n');
  await assert.rejects(pool.submit('clean', {root}).promise, /working tree/);
});

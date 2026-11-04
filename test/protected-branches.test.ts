import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, rm, writeFile, readFile, access} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {executePlans, git, isProtectedBranch, planMerge, protectedBranchNames, status, synchronize} from '../src/git.ts';
import {readGraph} from '../src/git-graph.ts';
import {WorkerPool} from '../src/pool.ts';
import {branchRow} from '../src/views.ts';
import {plain, width} from '../src/screen.ts';

async function identity(root: string) {
  for (const [key, value] of [['user.name', 'Protection Test'], ['user.email', 'protected@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(root, ['config', key!, value!]);
}
async function commit(root: string, file: string) {
  await writeFile(path.join(root, file), file);
  await git(root, ['add', '--', file]); await git(root, ['commit', '-m', `Add ${file}`]);
  return git(root, ['rev-parse', 'HEAD']);
}
async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-protected-'));
  const remote = path.join(root, 'remote.git'), seed = path.join(root, 'seed'), local = path.join(root, 'local');
  const pool = new WorkerPool({size: 2});
  t.after(async () => { await pool.close(); await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); });
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['init', '--initial-branch=dev', seed]); await identity(seed);
  await commit(seed, 'base.txt'); await git(seed, ['remote', 'add', 'origin', remote]); await git(seed, ['push', '-u', 'origin', 'dev']);
  for (const name of ['main', 'master', 'feature']) {
    await git(seed, ['switch', '-c', name, 'dev']); await commit(seed, `${name}.txt`); await git(seed, ['push', '-u', 'origin', name]);
  }
  await git(root, ['clone', remote, local]); await identity(local);
  await synchronize(local);
  return {root, remote, seed, local, pool};
}

test('main/master stay visible but never become merge sources, including persisted and automatic selections', async t => {
  const {remote, local, pool} = await fixture(t);
  const before = await git(remote, ['show-ref', '--heads']);
  const plan = await planMerge(local, 'dev');
  assert.deepEqual(plan.sources.map(source => source.name), ['feature']);
  assert.deepEqual((await planMerge(local, 'dev', new Set(['main', 'master']))).sources, []);
  assert.deepEqual((await planMerge(local, 'dev', undefined, ['feature'])).sources, []);
  await assert.rejects(planMerge(local, 'dev', undefined, ['dev']), /PROTECTED/);
  const graph = await readGraph(local);
  assert(graph.branches.some(branch => branch.name === 'main'));
  assert(graph.branches.some(branch => branch.name === 'master'));
  const plans = await pool.submit('prepare', {roots: [local], target: 'dev', selected: {[local]: ['main', 'master', 'feature']}, known: {[local]: []}}).promise;
  assert.deepEqual(plans.flatMap(item => item.sources.map(source => source.name)), ['feature']);
  await pool.submit('merge', {plans}).promise;
  await access(path.join(local, 'feature.txt'));
  await assert.rejects(access(path.join(local, 'main.txt')));
  await assert.rejects(access(path.join(local, 'master.txt')));
  for (const name of ['main', 'master']) assert.equal(await git(local, ['rev-parse', name]), await git(remote, ['rev-parse', name]));
  assert.equal(await git(remote, ['show-ref', '--heads']), before); // No branch was pushed.
});

test('protected destinations and old/forged previews stop the whole batch before any merge', async t => {
  const {root, remote, seed, local, pool} = await fixture(t);
  const plan = await planMerge(local, 'dev'), before = await git(local, ['show-ref', '--heads']);
  await assert.rejects(executePlans([plan], undefined, undefined, ['feature']), /PROTECTED/);
  const policyPlan = {...plan, protectedBranches: ['main', 'master', 'feature']};
  await assert.rejects(executePlans([policyPlan]), /PROTECTED/);
  await assert.rejects(pool.submit('merge', {plans: [plan], protectedBranches: ['feature']}).promise, /PROTECTED/);
  assert.deepEqual(await pool.submit('prepare', {roots: [local], target: 'dev', protectedBranches: ['feature'], selected: {}, known: {}}).promise, []);
  for (const target of ['main', 'master', 'MAIN', 'refs/heads/main']) {
    await assert.rejects(planMerge(local, target), /PROTECTED/);
    await assert.rejects(executePlans([{...plan, target}]), /PROTECTED/);
  }
  for (const name of ['main', 'master']) {
    const source = {name, sha: await git(local, ['rev-parse', name]), commits: 1};
    await assert.rejects(executePlans([plan, {...plan, sources: [source]}]), /PROTECTED/);
    await assert.rejects(pool.submit('merge', {plans: [plan, {...plan, sources: [source]}]}).promise, /PROTECTED/);
  }
  assert.equal(await git(local, ['show-ref', '--heads']), before);
  assert.equal((await status(local)).branch, 'dev');
  await assert.rejects(access(path.join(local, 'feature.txt')));
  const other = path.join(root, 'other'); await git(root, ['clone', remote, other]); await identity(other);
  const oldRemoteDev = await git(local, ['rev-parse', 'origin/dev']);
  await git(seed, ['switch', 'dev']); await commit(seed, 'new-dev.txt'); await git(seed, ['push']);
  await assert.rejects(pool.submit('prepare', {roots: [local, other], target: 'dev', targets: {[other]: 'master'}, selected: {}, known: {}}).promise, /PROTECTED/);
  assert.equal(await git(local, ['rev-parse', 'origin/dev']), oldRemoteDev);
  assert.equal(await git(other, ['rev-parse', 'origin/dev']), oldRemoteDev); // Rejected before sync.
});

test('protected branches permit fast-forward pulls while divergent protected history is preserved', async t => {
  const {remote, seed, local} = await fixture(t);
  const oldDev = await git(local, ['rev-parse', 'dev']);
  for (const name of ['main', 'master']) { await git(seed, ['switch', name]); await commit(seed, `${name}-remote.txt`); await git(seed, ['push']); }
  const remoteBefore = await git(remote, ['show-ref', '--heads']);
  await git(local, ['switch', 'main']); await synchronize(local);
  for (const name of ['main', 'master']) assert.equal(await git(local, ['rev-parse', name]), await git(seed, ['rev-parse', name]));
  assert.equal(await git(local, ['rev-parse', 'dev']), oldDev);
  assert.equal(await git(remote, ['show-ref', '--heads']), remoteBefore);
  const localMain = await commit(local, 'local-only.txt');
  await git(seed, ['switch', 'main']); await commit(seed, 'remote-only.txt'); await git(seed, ['push']);
  await assert.rejects(synchronize(local), /phân kỳ/);
  assert.equal(await git(local, ['rev-parse', 'main']), localMain);
});

test('protected rows remain read only even if a cached selection says checked', () => {
  assert.deepEqual(protectedBranchNames(['release', 'MAIN']), ['main', 'master', 'release']);
  for (const name of ['main', 'master', 'MAIN', 'refs/heads/master']) assert(isProtectedBranch(name));
  for (const name of ['dev', 'feature/main', 'master-backup']) assert(!isProtectedBranch(name));
  for (const name of ['main', 'master']) for (const active of [false, true]) {
    const row = branchRow({name, sha: 'a'.repeat(40), current: true, upstream: 'origin/' + name, ahead: 0, behind: 0}, true, true, active, 39);
    assert.equal(width(row), 39);
    assert(plain(row).includes(name)); assert(!plain(row).includes('PROTECTED'));
    assert(!plain(row).includes('●'));
    assert(plain(row).includes('↑0 ↓0'));
  }
});

test('fetch all updates remote refs across repositories without touching dirty files or local branches', async t => {
  const {root, remote, seed, local, pool} = await fixture(t);
  const other = path.join(root, 'other'); await git(root, ['clone', remote, other]);
  const before = await Promise.all([local, other].map(repo => git(repo, ['show-ref', '--heads'])));
  await writeFile(path.join(local, 'unsaved.txt'), 'keep local changes');
  await git(seed, ['switch', 'main']); const main = await commit(seed, 'main-fetched.txt'); await git(seed, ['push']);
  await git(seed, ['switch', '-c', 'new-remote-branch']); await commit(seed, 'new-branch.txt'); await git(seed, ['push', '-u', 'origin', 'new-remote-branch']);
  const remoteBefore = await git(remote, ['show-ref', '--heads']);
  await Promise.all([local, other].map(repo => pool.submit('fetch', {roots: [repo]}).promise));
  for (const [index, repo] of [local, other].entries()) {
    assert.equal(await git(repo, ['show-ref', '--heads']), before[index]);
    assert.equal(await git(repo, ['branch', '--show-current']), 'dev');
    assert.equal(await git(repo, ['rev-parse', 'origin/main']), main);
    await git(repo, ['show-ref', '--verify', 'refs/remotes/origin/new-remote-branch']);
    await assert.rejects(git(repo, ['show-ref', '--verify', 'refs/heads/new-remote-branch']));
  }
  assert.equal(await readFile(path.join(local, 'unsaved.txt'), 'utf8'), 'keep local changes');
  assert.equal(await git(remote, ['show-ref', '--heads']), remoteBefore);
});

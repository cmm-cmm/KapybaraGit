import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {createBranch, deleteBranch} from '../src/git-branches.ts';
import {WorkerPool} from '../src/pool.ts';

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-branches-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  for (const [key, value] of [['user.name', 'Branch Tester'], ['user.email', 'branch@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'file.txt'), 'base\n');
  await git(root, ['add', 'file.txt']); await git(root, ['commit', '-m', 'Base']);
  const base = await git(root, ['rev-parse', 'HEAD']);
  for (const name of ['main', 'master', 'release']) await git(root, ['branch', name]);
  await git(root, ['commit', '--allow-empty', '-m', 'Next']);
  const head = await git(root, ['rev-parse', 'HEAD']);
  await writeFile(path.join(root, 'file.txt'), 'uncommitted content\n');
  return {root, base, head};
}

test('local branch creation uses the exact selected commit without checkout, overwrite or dirty file changes', async t => {
  const {root, base, head} = await fixture(t);
  const before = await git(root, ['status', '--porcelain=v1']);
  await createBranch(root, 'feature/phiên-bản', base);
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/phiên-bản']), base);
  await assert.rejects(createBranch(root, 'feature/phiên-bản', head));
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/phiên-bản']), base);
  assert.equal(await git(root, ['branch', '--show-current']), 'dev');
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  assert.equal(await git(root, ['status', '--porcelain=v1']), before);
  assert.equal(await readFile(path.join(root, 'file.txt'), 'utf8'), 'uncommitted content\n');
  for (const name of ['main', 'master']) assert.equal(await git(root, ['rev-parse', `refs/heads/${name}`]), base);
  await git(root, ['switch', '--detach']);
  await createBranch(root, 'detached-copy', base);
  assert.equal(await git(root, ['branch', '--show-current']), '');
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
});

test('branch mutations reject protected names, invalid input and stale or symbolic local references', async t => {
  const {root, base, head} = await fixture(t);
  for (const name of ['main', 'master', 'Main', 'release']) {
    await assert.rejects(createBranch(root, name, base, ['release']), /bảo vệ/);
    await assert.rejects(deleteBranch(root, {name, sha: base}, ['release']), /bảo vệ/);
  }
  for (const name of ['', '-D', 'HEAD', 'refs/heads/main', '../main', 'bad name', 'padded ', 'bad..name']) await assert.rejects(createBranch(root, name, base));
  await assert.rejects(createBranch(root, 'invalid-sha', '--all'), /SHA/);
  const blob = await git(root, ['rev-parse', `${base}:file.txt`]);
  await assert.rejects(createBranch(root, 'from-blob', blob), /commit/);
  await createBranch(root, 'stale', base);
  await git(root, ['branch', '-f', 'stale', head]);
  await assert.rejects(deleteBranch(root, {name: 'stale', sha: base}), /đã thay đổi/);
  await assert.rejects(deleteBranch(root, {name: '../heads/main', sha: base}));
  await assert.rejects(deleteBranch(root, {name: 'stale', sha: '--all'}), /SHA/);
  await git(root, ['symbolic-ref', 'refs/heads/symbolic', 'refs/heads/dev']);
  await assert.rejects(deleteBranch(root, {name: 'symbolic', sha: head}), /đã thay đổi/);
  assert.equal(await git(root, ['rev-parse', 'refs/heads/stale']), head);
  assert.equal(await git(root, ['rev-parse', 'refs/heads/main']), base);
});

test('safe deletion preserves remote branches and removes local branch config while refusing lost commits', async t => {
  const {root, base, head} = await fixture(t);
  const remote = path.join(root, 'remote.git');
  await git(root, ['init', '--bare', remote]); await git(root, ['remote', 'add', 'origin', remote]);
  await createBranch(root, 'feature/done', base);
  await git(root, ['push', '-u', 'origin', 'feature/done']);
  await deleteBranch(root, {name: 'feature/done', sha: base});
  await assert.rejects(git(root, ['rev-parse', '--verify', 'refs/heads/feature/done']));
  assert.equal(await git(remote, ['rev-parse', 'refs/heads/feature/done']), base);
  assert.equal(await git(root, ['rev-parse', 'refs/remotes/origin/feature/done']), base);
  await assert.rejects(git(root, ['config', '--get', 'branch.feature/done.remote']));
  const unmerged = await git(root, ['commit-tree', `${base}^{tree}`, '-p', base, '-m', 'Not merged']);
  await createBranch(root, 'feature/unmerged', unmerged);
  await assert.rejects(deleteBranch(root, {name: 'feature/unmerged', sha: unmerged}), /chưa được merge/);
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/unmerged']), unmerged);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  assert.equal(await readFile(path.join(root, 'file.txt'), 'utf8'), 'uncommitted content\n');
});

test('deletion refuses the current branch and branches used by another worktree', async t => {
  const {root, base, head} = await fixture(t);
  await assert.rejects(deleteBranch(root, {name: 'dev', sha: head}), /used by worktree|checked out/i);
  await createBranch(root, 'feature/worktree', base);
  const worktree = path.join(root, 'other-worktree');
  await git(root, ['worktree', 'add', worktree, 'feature/worktree']);
  await assert.rejects(deleteBranch(root, {name: 'feature/worktree', sha: base}), /used by worktree|checked out/i);
  assert.equal(await git(worktree, ['branch', '--show-current']), 'feature/worktree');
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/worktree']), base);
});

test('workers serialize branch mutations with graph reads and enforce additional protection', async t => {
  const {root, base} = await fixture(t);
  const messages: string[] = [], pool = new WorkerPool({size: 2, onLog: text => messages.push(text)});
  t.after(() => pool.close());
  const create = pool.submit('branchCreate', {root, name: 'feature/worker', sha: base});
  const graph = pool.submit('graph', {root});
  await create.promise;
  const branch = (await graph.promise).branches.find(branch => branch.name === 'feature/worker')!;
  assert(branch); assert.equal(branch.sha, base);
  await assert.rejects(pool.submit('branchDelete', {root, branch, protectedBranches: ['feature/worker']}).promise, /bảo vệ/);
  const remove = pool.submit('branchDelete', {root, branch});
  const refreshed = pool.submit('graph', {root});
  await remove.promise;
  assert(!(await refreshed.promise).branches.some(branch => branch.name === 'feature/worker'));
  assert(messages.some(message => message.includes('Đã tạo branch local')));
  assert(messages.some(message => message.includes('Đã xóa branch local')));
  await assert.rejects(pool.submit('branchCreate', {root, name: 'master', sha: base}).promise, /bảo vệ/);
});

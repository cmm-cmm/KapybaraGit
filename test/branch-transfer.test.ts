import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {executeBranchTransfer, prepareBranchTransfer} from '../src/git-branch-transfer.ts';
import {WorkerPool} from '../src/pool.ts';

async function fixture(t: TestContext) {
  const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-transfer-'));
  t.after(() => rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const root = path.join(directory, 'local'), remote = path.join(directory, 'remote.git');
  await git(directory, ['init', '--bare', remote]);
  await git(directory, ['init', '-b', 'dev', root]);
  for (const [key, value] of [['user.name', 'Transfer Test'], ['user.email', 'transfer@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'a.txt'), 'base\n');
  await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Base']);
  await git(root, ['remote', 'add', 'origin', remote]); await git(root, ['push', '-u', 'origin', 'dev']);
  const branch = async (name = 'dev') => ({name, sha: await git(root, ['rev-parse', `refs/heads/${name}`])});
  const advance = async (name = 'dev', file = 'a.txt') => {
    const base = await git(remote, ['rev-parse', `refs/heads/${name}`]);
    const sha = await git(remote, ['-c', 'user.name=Remote Test', '-c', 'user.email=remote@example.test', 'commit-tree', `${base}^{tree}`, '-p', base, '-m', `Remote ${file}`]);
    await git(remote, ['update-ref', `refs/heads/${name}`, sha]); return sha;
  };
  return {directory, root, remote, branch, advance};
}

test('pull previews without moving local refs, fast-forwards HEAD and other branches without checkout', async t => {
  const f = await fixture(t), next = await f.advance();
  const plan = await prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch()});
  assert.notEqual(await git(f.root, ['rev-parse', 'HEAD']), next);
  await executeBranchTransfer(plan);
  assert.equal(await git(f.root, ['rev-parse', 'HEAD']), next);
  await git(f.root, ['branch', 'main']); await git(f.root, ['push', '-u', 'origin', 'main']);
  const main = await f.advance('main');
  await executeBranchTransfer(await prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch('main')}));
  assert.equal(await git(f.root, ['rev-parse', 'refs/heads/main']), main);
  assert.equal(await git(f.root, ['branch', '--show-current']), 'dev');
  assert.equal(await readFile(path.join(f.root, 'a.txt'), 'utf8'), 'base\n');
});

test('pull refuses dirty trees, divergence, missing upstream, stale previews and occupied worktrees', async t => {
  const f = await fixture(t);
  await writeFile(path.join(f.root, 'a.txt'), 'dirty\n');
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch()}), /working tree/);
  await git(f.root, ['restore', 'a.txt']);
  const plan = await prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch()});
  await f.advance();
  await assert.rejects(executeBranchTransfer(plan), /thay đổi/);
  await git(f.root, ['commit', '--allow-empty', '-m', 'Divergent local']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch()}), /phân kỳ/);
  await git(f.root, ['branch', 'no-upstream']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch('no-upstream')}), /upstream/);
  await git(f.root, ['branch', 'occupied']); await git(f.root, ['push', '-u', 'origin', 'occupied']);
  await git(f.root, ['worktree', 'add', path.join(f.directory, 'linked'), 'occupied']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch('occupied')}), /worktree/);
});

test('push sends one exact branch, preserves tags, sets new upstream and rejects protection and non-fast-forward', async t => {
  const f = await fixture(t);
  await git(f.root, ['branch', 'feature/new']); await git(f.root, ['tag', 'do-not-push']);
  await git(f.root, ['config', 'push.followTags', 'true']); await git(f.root, ['config', 'remote.origin.mirror', 'true']);
  const plan = await prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch('feature/new'), remote: 'origin'});
  await assert.rejects(git(f.remote, ['rev-parse', '--verify', 'refs/heads/feature/new']));
  await executeBranchTransfer(plan);
  assert.equal(await git(f.remote, ['rev-parse', 'refs/heads/feature/new']), plan.request.branch.sha);
  assert.equal(await git(f.root, ['config', '--get', 'branch.feature/new.merge']), 'refs/heads/feature/new');
  assert.equal(await git(f.remote, ['tag']), '');
  await git(f.root, ['branch', 'main']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch('main'), remote: 'origin'}), /bảo vệ/);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'}, ['dev']), /bảo vệ/);
  await f.advance(); await git(f.root, ['commit', '--allow-empty', '-m', 'Divergent']);
  const rejected = await prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'});
  await assert.rejects(executeBranchTransfer(rejected), /rejected|fetch first|non-fast-forward/);
  assert.equal(await git(f.remote, ['rev-parse', 'refs/heads/dev']), rejected.remoteSha);
});

test('push verifies the actual push URL and refuses changed destinations or local tips', async t => {
  const f = await fixture(t), other = path.join(f.directory, 'push.git');
  await git(f.directory, ['init', '--bare', other]); await git(f.root, ['remote', 'set-url', '--push', 'origin', other]);
  const plan = await prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'});
  assert.equal(plan.remoteSha, ''); await executeBranchTransfer(plan);
  assert.equal(await git(other, ['rev-parse', 'refs/heads/dev']), plan.request.branch.sha);
  const stale = await prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'});
  await git(f.root, ['remote', 'set-url', '--push', 'origin', f.remote]);
  await assert.rejects(executeBranchTransfer(stale), /thay đổi/);
  await git(f.root, ['commit', '--allow-empty', '-m', 'Changed tip']);
  await assert.rejects(executeBranchTransfer(stale), /thay đổi/);
});

test('workers run branch transfers under repository locks and record success logs', async t => {
  const f = await fixture(t), messages: string[] = [];
  const pool = new WorkerPool({size: 2, onLog: (_, context) => messages.push(context?.action || '')});
  t.after(() => pool.close()); await f.advance();
  const plan = await pool.submit('branchTransferPlan', {root: f.root, request: {kind: 'pull', branch: await f.branch()}}).promise;
  const apply = pool.submit('branchTransferApply', {root: f.root, plan});
  const read = pool.submit('graph', {root: f.root});
  await apply.promise; assert.equal((await read.promise).headSha, plan.remoteSha);
  const push = await pool.submit('branchTransferPlan', {root: f.root, request: {kind: 'push', branch: await f.branch(), remote: 'origin'}}).promise;
  await pool.submit('branchTransferApply', {root: f.root, plan: push}).promise;
  assert(messages.includes('branch.pull')); assert(messages.includes('branch.push'));
});

test('transfers respect renamed upstreams and reject protected destinations, aliases and multiple push URLs', async t => {
  const f = await fixture(t);
  await git(f.root, ['push', 'origin', 'dev:published']);
  await git(f.root, ['config', 'branch.dev.merge', 'refs/heads/published']);
  await git(f.root, ['commit', '--allow-empty', '-m', 'Ahead']);
  const pull = await prepareBranchTransfer(f.root, {kind: 'pull', branch: await f.branch()});
  const head = await git(f.root, ['rev-parse', 'HEAD']); await executeBranchTransfer(pull);
  assert.equal(await git(f.root, ['rev-parse', 'HEAD']), head);
  const push = await prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'});
  assert.equal(push.destination, 'refs/heads/published'); await executeBranchTransfer(push);
  assert.equal(await git(f.remote, ['rev-parse', 'refs/heads/published']), head);
  await git(f.root, ['config', 'branch.dev.merge', 'refs/heads/main']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'}), /bảo vệ/);
  await git(f.root, ['symbolic-ref', 'refs/heads/alias', 'refs/heads/dev']);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch('alias'), remote: 'origin'}), /symbolic/);
  await git(f.root, ['config', 'branch.dev.merge', 'refs/heads/dev']);
  await git(f.root, ['remote', 'set-url', '--add', '--push', 'origin', f.remote]);
  await git(f.root, ['remote', 'set-url', '--add', '--push', 'origin', path.join(f.directory, 'other.git')]);
  await assert.rejects(prepareBranchTransfer(f.root, {kind: 'push', branch: await f.branch(), remote: 'origin'}), /nhiều địa chỉ/);
});

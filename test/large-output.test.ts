import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git, gitRead, planMerge, status, synchronize} from '../src/git.ts';
import {readGraph} from '../src/git-graph.ts';
import type {TestContext} from 'node:test';

// Long names push ref listings past git()'s 100KB default tail with few refs (~250 bytes per line).
const COUNT = 500;
const longName = (prefix: string, i: number) => `${prefix}/${'x'.repeat(190)}-${String(i).padStart(4, '0')}`;

async function identity(dir: string) {
  await git(dir, ['config', 'user.name', 'Fleet Test']);
  await git(dir, ['config', 'user.email', 'fleet@example.test']);
  await git(dir, ['config', 'commit.gpgsign', 'false']);
  await git(dir, ['config', 'core.autocrlf', 'false']);
}
/** Write refs straight into packed-refs: loose ref files with long names exceed MAX_PATH on Windows. */
async function createRefs(dir: string, refs: string[]) {
  const sha = await git(dir, ['rev-parse', 'HEAD']);
  const file = path.resolve(dir, await git(dir, ['rev-parse', '--git-path', 'packed-refs']));
  const existing = (await readFile(file, 'utf8').catch(() => '')).split('\n').filter(line => line && !line.startsWith('#') && !line.startsWith('^'));
  const lines = [...existing, ...refs.map(ref => `${sha} ${ref}`)].sort((a, b) => {
    const left = a.slice(a.indexOf(' ') + 1), right = b.slice(b.indexOf(' ') + 1);
    return left < right ? -1 : left > right ? 1 : 0;
  });
  await writeFile(file, `# pack-refs with: peeled fully-peeled sorted \n${lines.join('\n')}\n`);
}
async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-large-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const remote = path.join(root, 'remote.git'), seed = path.join(root, 'seed'), local = path.join(root, 'local');
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['init', '--initial-branch=dev', seed]);
  await identity(seed);
  await git(seed, ['commit', '--allow-empty', '-m', 'base']);
  await git(seed, ['remote', 'add', 'origin', remote]);
  await git(seed, ['push', 'origin', 'dev']);
  await git(root, ['clone', '-c', 'core.autocrlf=false', remote, local]);
  await identity(local);
  return {seed, local};
}
const localBranches = () => Array.from({length: COUNT}, (_, i) => `refs/heads/${longName('feature', i)}`);

test('gitRead fails loudly on oversized output instead of returning a truncated tail', async t => {
  const {local} = await fixture(t);
  await createRefs(local, localBranches());
  await assert.rejects(gitRead(local, ['for-each-ref', 'refs/heads/'], 30_000, 1_000), /vượt giới hạn/);
  const full = await gitRead(local, ['for-each-ref', '--format=%(refname)', 'refs/heads/']);
  assert.equal(full.split('\n').length, COUNT + 1);
});

test('status, merge preview and graph keep every branch when ref output exceeds 100KB', async t => {
  const {local} = await fixture(t);
  await createRefs(local, localBranches());
  const s = await status(local);
  assert.equal(s.branches.length, COUNT + 1);
  assert.ok(s.branches.every(b => b.name && /^[a-f0-9]{40,64}$/.test(b.sha)), 'no partial first record');
  // `dev` sorts before `feature/…`; tail truncation used to drop it and break every merge preview.
  assert.ok(s.branches.some(b => b.name === 'dev' && b.current));
  assert.equal((await planMerge(local, 'dev')).sources.length, COUNT);
  assert.equal((await readGraph(local)).branches.filter(b => b.kind === 'local').length, COUNT + 1);
});

test('synchronize imports remote branches listed before a large tail of remote-tracking refs', async t => {
  const {seed, local} = await fixture(t);
  await git(seed, ['push', 'origin', 'HEAD:refs/heads/feature/early']);
  // Refs under a non-remote namespace sort after `origin/*` and are skipped by synchronize,
  // but they used to push `origin/feature/early` out of the retained output tail.
  await createRefs(local, Array.from({length: COUNT}, (_, i) => `refs/remotes/${longName('zz-not-a-remote', i)}`));
  await synchronize(local);
  assert.equal((await status(local)).branches.find(b => b.name === 'feature/early')?.upstream, 'origin/feature/early');
});

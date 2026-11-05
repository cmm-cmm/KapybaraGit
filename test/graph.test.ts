import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {readCommit, readGraph} from '../src/git-graph.ts';
import {inspect} from '../src/git-inspect.ts';
import {GraphBrowser, renderGraph} from '../src/graph-view.ts';
import {plain} from '../src/screen.ts';

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-graph-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  await git(root, ['config', 'user.name', 'Graph Author']);
  await git(root, ['config', 'user.email', 'graph@example.test']);
  await git(root, ['config', 'commit.gpgsign', 'false']);
  await git(root, ['config', 'tag.gpgsign', 'false']);
  const commit = async (file: string, content: string, subject: string) => {
    await writeFile(path.join(root, file), content); await git(root, ['add', '--', file]);
    await git(root, ['commit', '-m', subject]); return git(root, ['rev-parse', 'HEAD']);
  };
  return {root, commit};
}

test('graph exposes local/remote branches, topology, HEAD, merge parents and exact branch filtering without checkout', async t => {
  const {root, commit} = await fixture(t);
  const base = await commit('base.txt', 'base', 'Initial commit');
  await git(root, ['switch', '-c', 'feature/auth']);
  const auth = await commit('auth.txt', 'auth', 'Add authentication');
  await git(root, ['switch', '-c', 'feature/checkout,api', 'dev']);
  const checkout = await commit('checkout.txt', 'checkout', 'Checkout handles abcdef1, commas and tiếng Việt');
  await git(root, ['switch', 'dev']); await git(root, ['merge', '--no-ff', 'feature/auth', '-m', 'Merge auth into dev']);
  const head = await git(root, ['rev-parse', 'HEAD']);
  const remote = path.join(root, 'remote.git');
  await git(root, ['init', '--bare', remote]); await git(root, ['remote', 'add', 'origin', remote]); await git(root, ['push', '--all', 'origin']);
  await git(root, ['symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/dev']);
  const graph = await readGraph(root);
  assert.equal(graph.currentBranch, 'dev'); assert.equal(graph.headSha, head);
  assert.equal(graph.branches.find(b => b.current)?.ref, 'refs/heads/dev');
  assert(graph.branches.some(b => b.ref === 'refs/remotes/origin/dev' && b.kind === 'remote'));
  assert(!graph.branches.some(b => b.ref === 'refs/remotes/origin/HEAD'));
  const browser = new GraphBrowser(graph);
  assert.equal(browser.options.length, graph.branches.filter(branch => branch.kind === 'local').length + 1);
  assert(browser.options.slice(1).every(option => option.remotes?.length === 1));
  assert(graph.branches.filter(branch => branch.kind === 'remote').every(branch => branch.remote === 'origin'));
  assert.equal(graph.commits.find(c => c.sha === head)?.parents.length, 2);
  assert(graph.rows.some(row => !row.sha && /[|/\\]/.test(row.graph)));
  assert(graph.commits.find(c => c.sha === checkout)?.subject.includes('tiếng Việt'));
  const branch = await readGraph(root, 'refs/heads/feature/checkout,api');
  assert.deepEqual(new Set(branch.commits.map(c => c.sha)), new Set([checkout, base]));
  const remoteBranch = await readGraph(root, 'refs/remotes/origin/feature/auth');
  assert.deepEqual(new Set(remoteBranch.commits.map(c => c.sha)), new Set([auth, base]));
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  assert.equal(await git(root, ['branch', '--show-current']), 'dev');
  assert.equal(await readFile(path.join(root, 'auth.txt'), 'utf8'), 'auth');
  await assert.rejects(readGraph(root, '--all'), /không hợp lệ/);
  await assert.rejects(readGraph(root, 'refs/heads/missing'), /không hợp lệ/);
});

test('empty and detached repositories have a usable graph', async t => {
  const {root, commit} = await fixture(t);
  const empty = await readGraph(root);
  assert.deepEqual(empty.commits, []); assert.deepEqual(empty.rows, []); assert.equal(empty.currentBranch, 'dev');
  await commit('base.txt', 'base', 'Base'); await git(root, ['switch', '--detach']);
  const detached = await commit('detached.txt', 'detached', 'Detached-only commit');
  const graph = await readGraph(root);
  assert.equal(graph.headSha, detached); assert.equal(graph.currentBranch, '(detached)');
  assert(graph.commits.some(c => c.sha === detached));
});

test('graph history reports its limit and loading more retains all commit identities', async t => {
  const {root, commit} = await fixture(t);
  for (let i = 0; i < 25; i++) await commit('counter.txt', String(i), `Counter ${i}`);
  const first = await readGraph(root, undefined, 20);
  assert.equal(first.commits.length, 20); assert.equal(first.limited, true);
  const more = await readGraph(root, undefined, 40);
  assert.equal(more.commits.length, 25); assert.equal(more.limited, false);
  assert(first.commits.every(c => more.commits.some(next => next.sha === c.sha)));
});

test('commit details include the full body and changed files and reject invalid revision input', async t => {
  const {root, commit} = await fixture(t);
  const sha = await commit('file with spaces.txt', 'content\n', 'Full commit message\n\nBody explains the implementation.');
  const details = await readCommit(root, sha);
  assert(details.body.includes('Full commit message'));
  assert(details.body.includes('Body explains the implementation.'));
  assert(details.files.some(file => file.path === 'file with spaces.txt'));
  assert.equal(details.author, 'Graph Author');
  await assert.rejects(readCommit(root, '--all'), /không hợp lệ/);
});

test('branch browser filters, commit search navigation and refresh preserve the selected commit', async t => {
  const {root, commit} = await fixture(t);
  await commit('base.txt', 'base', 'Base'); await git(root, ['switch', '-c', 'feature/search']);
  const one = await commit('one.txt', 'one', 'Search result one');
  await commit('two.txt', 'two', 'Search result two');
  const browser = new GraphBrowser(await readGraph(root));
  browser.search('feature'); assert(browser.options.some(b => b.name === 'feature/search'));
  browser.move(1); assert.equal(browser.selectedBranch.ref, 'refs/heads/feature/search');
  browser.cycleBranches(); assert.equal(browser.branchMode, 'local');
  browser.focus = 1; browser.search('Search result'); assert.equal(browser.matches.length, 2);
  browser.nextMatch(1); assert.equal(browser.selectedCommit?.sha, one);
  browser.nextMatch(-1); assert.notEqual(browser.selectedCommit?.sha, one);
  browser.search(one); assert.equal(browser.selectedCommit?.sha, one);
  await commit('three.txt', 'three', 'Third commit');
  browser.replace(await readGraph(root), true); assert.equal(browser.selectedCommit?.sha, one);
  browser.search('no match'); assert.equal(browser.matches.length, 0); assert.match(browser.notice, /Không tìm thấy/);
});

test('graph reads all tag names and annotated metadata without changing HEAD or dropping tag-only commits', async t => {
  const {root, commit} = await fixture(t);
  const sha = await commit('base.txt', 'base', 'Tagged commit');
  await git(root, ['tag', 'v1.0.0', sha]);
  await git(root, ['tag', '-a', 'v1.0.0,stable', '-m', 'Release stable\n\nRelease details.', sha]);
  await git(root, ['tag', 'release/phiên-bản', sha]);
  await git(root, ['-c', 'advice.nestedTag=false', 'tag', '-a', 'nested', '-m', 'Nested release', 'v1.0.0,stable']);
  const tagOnlySha = await git(root, ['commit-tree', `${sha}^{tree}`, '-p', sha, '-m', 'Tag-only commit']);
  await git(root, ['tag', 'tag-only', tagOnlySha]);
  const blob = await git(root, ['rev-parse', `${sha}:base.txt`]);
  await git(root, ['tag', 'blob-tag', blob]);
  const graph = await readGraph(root);
  assert.deepEqual(new Set(graph.tags!.filter(tag => tag.sha === sha).map(tag => tag.name)), new Set(['v1.0.0', 'v1.0.0,stable', 'release/phiên-bản', 'nested']));
  assert.equal(graph.tags!.find(tag => tag.name === 'v1.0.0')?.kind, 'lightweight');
  const annotated = graph.tags!.find(tag => tag.name === 'v1.0.0,stable')!;
  assert.equal(annotated.kind, 'annotated'); assert.equal(annotated.tagger, 'Graph Author');
  assert(annotated.date.startsWith('20')); assert.equal(annotated.subject, 'Release stable');
  assert.equal(graph.tags!.find(tag => tag.name === 'nested')?.sha, sha);
  assert(!graph.tags!.some(tag => tag.name === 'blob-tag'));
  assert(graph.commits.some(commit => commit.sha === tagOnlySha));
  const tags = await inspect(root, 'tags');
  assert.equal(tags.branch, 'dev');
  assert.deepEqual(tags.items.map(item => [item.id, item.sha, item.objectSha]), graph.tags!.map(tag => [tag.name, tag.sha, tag.objectSha]));
  const browser = new GraphBrowser(graph); browser.focus = 1; browser.search('v1.0.0,stable');
  assert.equal(browser.selectedCommit?.sha, sha);
  const rows = renderGraph(browser, 200, 22, 'repo').map(plain);
  assert(rows.some(row => row.includes('tag:v1.0.0,stable')));
  assert(rows.some(row => row.includes('tag:release/phiên-bản')));
  assert(rows.some(row => row.includes('Tags:')));
  assert.equal(await git(root, ['rev-parse', 'HEAD']), sha);
  assert.equal(await git(root, ['branch', '--show-current']), 'dev');
  const filtered = await readGraph(root, 'refs/heads/dev');
  assert(!filtered.commits.some(commit => commit.sha === tagOnlySha));
});

import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {readCommit, readFileDiff} from '../src/git-graph.ts';
import {CommitBrowser} from '../src/commit-view.ts';

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-commit-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  for (const [key, value] of [['user.name', 'Diff Test'], ['user.email', 'diff@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false']]) await git(root, ['config', key!, value!]);
  const commit = async (message: string) => { await git(root, ['add', '-A']); await git(root, ['commit', '-m', message]); return git(root, ['rev-parse', 'HEAD']); };
  return {root, commit};
}

test('unified diff distinguishes additions, deletions, context and exact old/new line numbers', async t => {
  const {root, commit} = await fixture(t);
  await writeFile(path.join(root, 'app.ts'), 'alpha\nold\nlast\n'); await commit('Base');
  await writeFile(path.join(root, 'app.ts'), 'alpha\nnew\nlast\nextra'); const sha = await commit('Implement new result\n\nComplete explanation.');
  const data = await readCommit(root, sha);
  assert.equal(data.files[0]?.status, 'M'); assert(data.body.includes('Complete explanation.'));
  const diff = await readFileDiff(root, sha, 0);
  assert.equal(diff.additions, 2); assert.equal(diff.deletions, 1);
  assert(diff.lines.some(l => l.kind === 'delete' && l.text === 'old' && l.oldLine === 2 && l.newLine === undefined));
  assert(diff.lines.some(l => l.kind === 'add' && l.text === 'new' && l.newLine === 2 && l.oldLine === undefined));
  assert(diff.lines.some(l => l.kind === 'add' && l.text === 'extra' && l.newLine === 4));
  assert(diff.lines.some(l => l.kind === 'context' && l.text === 'alpha' && l.oldLine === 1 && l.newLine === 1));
  assert.equal(await git(root, ['rev-parse', 'HEAD']), sha);
});

test('root, renamed and deleted files retain their real paths and status', async t => {
  const {root, commit} = await fixture(t);
  await writeFile(path.join(root, 'old name.ts'), 'first\nsecond\nthird\n'); const initial = await commit('Root');
  const first = await readFileDiff(root, initial, 0); assert.equal(first.additions, 3); assert.equal(first.deletions, 0);
  await git(root, ['mv', 'old name.ts', 'new name.ts']); const renamed = await commit('Rename');
  const meta = await readCommit(root, renamed);
  assert.equal(meta.files[0]?.oldPath, 'old name.ts'); assert.equal(meta.files[0]?.path, 'new name.ts'); assert.match(meta.files[0]!.status, /^R/);
  const rename = await readFileDiff(root, renamed, 0); assert.equal(rename.additions, 0); assert.equal(rename.deletions, 0);
  assert(rename.lines.some(l => l.text.includes('rename from old name.ts')));
  await git(root, ['rm', 'new name.ts']); const deleted = await commit('Delete');
  assert.equal((await readCommit(root, deleted)).files[0]?.status, 'D');
  const removed = await readFileDiff(root, deleted, 0); assert.equal(removed.deletions, 3); assert.equal(removed.additions, 0);
});

test('literal pathspecs isolate Git glob syntax and platform-valid unusual filenames', async t => {
  const {root, commit} = await fixture(t);
  const odd = process.platform === 'win32' ? 'odd file name.ts' : 'odd\tfile\nname.ts';
  await writeFile(path.join(root, '[a].ts'), 'brackets\n'); await writeFile(path.join(root, 'a.ts'), 'other\n');
  await writeFile(path.join(root, odd), 'odd original\n'); await commit('Base');
  await writeFile(path.join(root, '[a].ts'), 'brackets changed\n'); await writeFile(path.join(root, 'a.ts'), 'UNRELATED_CHANGE\n');
  await writeFile(path.join(root, odd), 'odd changed\n'); const sha = await commit('Paths');
  const data = await readCommit(root, sha);
  const exact = await readFileDiff(root, sha, data.files.findIndex(file => file.path === '[a].ts'));
  assert(exact.lines.some(l => l.text.includes('brackets changed'))); assert(!exact.lines.some(l => l.text.includes('UNRELATED_CHANGE')));
  const unusual = await readFileDiff(root, sha, data.files.findIndex(file => file.path === odd));
  assert(unusual.lines.some(l => l.kind === 'add' && l.text === 'odd changed'));
  await assert.rejects(readFileDiff(root, sha, -1), /File không nằm/);
  await assert.rejects(readFileDiff(root, sha, 99), /File không nằm/);
});

test('merge diffs use the first parent while binary and empty commits have explicit states', async t => {
  const {root, commit} = await fixture(t);
  await writeFile(path.join(root, 'base.txt'), 'base'); await commit('Base');
  await git(root, ['switch', '-c', 'feature']); await writeFile(path.join(root, 'feature.ts'), 'FEATURE_ADDED\n'); await commit('Feature');
  await git(root, ['switch', 'dev']); await git(root, ['merge', '--no-ff', 'feature', '-m', 'Merge feature']);
  const merge = await git(root, ['rev-parse', 'HEAD']); const data = await readCommit(root, merge);
  assert.equal(data.parents.length, 2); assert(data.files.some(f => f.path === 'feature.ts'));
  assert((await readFileDiff(root, merge, 0)).lines.some(l => l.kind === 'add' && l.text === 'FEATURE_ADDED'));
  await writeFile(path.join(root, 'blob.bin'), Buffer.from([0, 1, 2, 3])); const binary = await commit('Binary');
  const binaryDiff = await readFileDiff(root, binary, 0); assert.equal(binaryDiff.binary, true); assert.equal(binaryDiff.additions, 0);
  await git(root, ['commit', '--allow-empty', '-m', 'Empty']); const empty = await git(root, ['rev-parse', 'HEAD']);
  assert.deepEqual((await readCommit(root, empty)).files, []);
  assert.equal(await readFile(path.join(root, 'feature.ts'), 'utf8'), 'FEATURE_ADDED\n');
});

test('commit browser preserves real file indices after filtering and searches diff content', async t => {
  const {root, commit} = await fixture(t);
  await writeFile(path.join(root, 'a.ts'), 'alpha\n'); await writeFile(path.join(root, 'b.ts'), 'beta token\n'); const sha = await commit('Two files');
  const browser = new CommitBrowser(await readCommit(root, sha));
  browser.search('b.ts'); assert.equal(browser.selectedFile?.index, 1);
  const index = browser.selectedFile!.index; browser.load(index, await readFileDiff(root, sha, index));
  browser.focus = 1; browser.search('beta token'); assert.equal(browser.matches.length, 1);
  assert.equal(browser.diff?.lines[browser.offset]?.kind, 'add');
  browser.nextMatch(1); assert.equal(browser.loadedIndex, 1);
  browser.search('not here'); assert.match(browser.notice, /Không tìm thấy/);
});

test('bounded read output fails explicitly rather than showing a partial diff', async t => {
  const {root, commit} = await fixture(t);
  await writeFile(path.join(root, 'large.txt'), 'data\n'.repeat(200)); const sha = await commit('Large');
  await assert.rejects(git(root, ['show', '--format=', sha], 30_000, 100, 'error'), /vượt giới hạn/);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), sha);
});

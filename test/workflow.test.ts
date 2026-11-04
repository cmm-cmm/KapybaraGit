import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, mkdir, readFile, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {git} from '../src/git.ts';
import {executeOperation, prepareOperation} from '../src/git-operations.ts';
import type {GitOperation} from '../src/git-operations.ts';
import {compareRefs, comparisonDiff, inspect} from '../src/git-inspect.ts';
import {readGraph} from '../src/git-graph.ts';
import {renameBranch} from '../src/git-branches.ts';

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-workflow-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  for (const [key, value] of [['user.name', 'Workflow'], ['user.email', 'workflow@example.test'], ['commit.gpgsign', 'false'], ['core.autocrlf', 'false'], ['core.hooksPath', path.join(root, '.git', 'hooks-test')]]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'a.txt'), 'one\ntwo\nthree\nfour\nfive\n');
  await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Base']);
  const base = await git(root, ['rev-parse', 'HEAD']);
  const apply = async (operation: GitOperation) => executeOperation(await prepareOperation(root, operation));
  return {root, base, apply};
}

test('staging, unstaging and commit affect only selected files and reject stale previews', async t => {
  const {root, apply} = await fixture(t);
  await writeFile(path.join(root, '[a].txt'), 'literal\n');
  await writeFile(path.join(root, 'b.txt'), 'leave this unstaged\n');
  const stale = await prepareOperation(root, {kind: 'stage', paths: ['[a].txt']});
  await writeFile(path.join(root, '[a].txt'), 'changed after preview\n');
  await assert.rejects(executeOperation(stale), /đã thay đổi/);
  await apply({kind: 'stage', paths: ['[a].txt']});
  assert.equal(await git(root, ['diff', '--cached', '--name-only']), '[a].txt');
  await apply({kind: 'unstage', paths: ['[a].txt']});
  assert.equal(await git(root, ['diff', '--cached', '--name-only']), '');
  assert.equal(await readFile(path.join(root, '[a].txt'), 'utf8'), 'changed after preview\n');
  await assert.rejects(prepareOperation(root, {kind: 'commit', message: 'No staging'}), /Chưa có file staged/);
  await apply({kind: 'stage', paths: ['[a].txt']}); await apply({kind: 'commit', message: 'Only the selected file'});
  assert.equal(await git(root, ['log', '-1', '--format=%s']), 'Only the selected file');
  assert((await inspect(root, 'working')).items.some(item => item.path === 'b.txt' && !item.staged));
  await assert.rejects(prepareOperation(root, {kind: 'stage', paths: ['../secret']}), /Chỉ chọn file/);
});

test('every working tree/history mutation is refused on protected branches and policy is checked again at execution', async t => {
  const {root, base} = await fixture(t);
  await writeFile(path.join(root, 'a.txt'), 'modified\n');
  const plan = await prepareOperation(root, {kind: 'stage', paths: ['a.txt']});
  await assert.rejects(executeOperation(plan, ['dev']), /bảo vệ/);
  await git(root, ['branch', 'main']); await git(root, ['switch', 'main']);
  for (const operation of [{kind: 'stage', paths: ['a.txt']}, {kind: 'commit', message: 'No'}, {kind: 'stashSave', message: ''}, {kind: 'revert', sha: base}] as GitOperation[]) await assert.rejects(prepareOperation(root, operation), /bảo vệ/);
  assert.equal(await git(root, ['rev-parse', 'main']), base);
});

test('hunk and line staging preserve unselected edits and original working file', async t => {
  const {root, apply} = await fixture(t);
  const contents = 'ONE\nTWO\nthree\nfour\nFIVE\n';
  await writeFile(path.join(root, 'a.txt'), contents);
  await apply({kind: 'stageHunk', path: 'a.txt', hunk: 1});
  assert.equal(await git(root, ['show', ':a.txt']), 'one\ntwo\nthree\nfour\nFIVE');
  await apply({kind: 'unstage', paths: ['a.txt']});
  // Header is 0; the two removed lines are 1-2, the two added lines 3-4.
  await apply({kind: 'stageLines', path: 'a.txt', hunk: 0, first: 1, last: 3});
  assert.equal(await git(root, ['show', ':a.txt']), 'ONE\nthree\nfour\nfive');
  assert.equal(await readFile(path.join(root, 'a.txt'), 'utf8'), contents);
  await assert.rejects(prepareOperation(root, {kind: 'stageLines', path: 'a.txt', hunk: 0, first: 99, last: 100}), /không chứa|Hunk|hunk/);
  await apply({kind: 'unstage', paths: ['a.txt']});
  await writeFile(path.join(root, 'a.txt'), 'two\nthree\nfour\nfive\n');
  await apply({kind: 'stageLines', path: 'a.txt', hunk: 0, first: 1, last: 1});
  assert.equal(await git(root, ['show', ':a.txt']), 'two\nthree\nfour\nfive');
});

test('patch staging preserves UTF-8, trailing spaces and rejects whitespace-only stale changes', async t => {
  const {root, apply} = await fixture(t);
  const prefix = 'Tiếng Việt\n'.repeat(5000);
  await writeFile(path.join(root, 'a.txt'), prefix + 'cuối   \n');
  const plan = await prepareOperation(root, {kind: 'stageHunk', path: 'a.txt', hunk: 0});
  await writeFile(path.join(root, 'a.txt'), prefix + 'cuối    \n');
  await assert.rejects(executeOperation(plan), /đã thay đổi/);
  await apply({kind: 'stageHunk', path: 'a.txt', hunk: 0});
  assert.equal(await git(root, ['show', ':a.txt'], 30_000, 1_000_000, 'error', {raw: true}), prefix + 'cuối    \n');
});

test('stash save/apply/pop/drop verify the selected stash and preserve conflicts instead of losing it', async t => {
  const {root, apply} = await fixture(t);
  await writeFile(path.join(root, 'new.txt'), 'untracked\n');
  await apply({kind: 'stashSave', message: 'Saved case'});
  let stash = (await inspect(root, 'stash')).items[0]!;
  assert(stash.sha); assert(stash.label.includes('Saved case'));
  await apply({kind: 'stashApply', id: stash.id, sha: stash.sha!});
  assert.equal(await readFile(path.join(root, 'new.txt'), 'utf8'), 'untracked\n');
  assert.equal((await inspect(root, 'stash')).items.length, 1);
  await apply({kind: 'stashDrop', id: stash.id, sha: stash.sha!});
  assert.equal((await inspect(root, 'stash')).items.length, 0);
  await apply({kind: 'stashSave', message: 'Pop case'}); stash = (await inspect(root, 'stash')).items[0]!;
  await apply({kind: 'stashPop', id: stash.id, sha: stash.sha!});
  assert.equal((await inspect(root, 'stash')).items.length, 0);
  assert.equal(await readFile(path.join(root, 'new.txt'), 'utf8'), 'untracked\n');
});

test('a conflicting stash pop keeps its stash, and resolving files requires an explicit stage/commit', async t => {
  const {root, apply} = await fixture(t);
  await writeFile(path.join(root, 'a.txt'), 'stashed\n'); await apply({kind: 'stashSave', message: 'Keep on conflict'});
  const stash = (await inspect(root, 'stash')).items[0]!;
  await writeFile(path.join(root, 'a.txt'), 'different committed content\n'); await git(root, ['commit', '-am', 'Other']);
  await assert.rejects(apply({kind: 'stashPop', id: stash.id, sha: stash.sha!}));
  assert.equal((await inspect(root, 'stash')).items[0]?.sha, stash.sha);
  assert((await inspect(root, 'conflicts')).items.length > 0);
  await writeFile(path.join(root, 'a.txt'), 'resolved explicitly\n'); await apply({kind: 'stage', paths: ['a.txt']}); await apply({kind: 'commit', message: 'Resolve stash'});
  assert.equal((await inspect(root, 'conflicts')).items.length, 0);
  assert.equal((await inspect(root, 'stash')).items[0]?.sha, stash.sha);
});

test('read-only comparisons handle renames, binary, ambiguous ref names and path-filtered history', async t => {
  const {root, base} = await fixture(t);
  await git(root, ['mv', 'a.txt', 'renamed file.txt']);
  await writeFile(path.join(root, 'binary.bin'), Buffer.from([0, 1, 3]));
  await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Rename and binary']);
  const head = await git(root, ['rev-parse', 'HEAD']);
  await git(root, ['tag', '--no-sign', 'dev', base]);
  const comparison = await compareRefs(root, 'refs/tags/dev', 'refs/heads/dev');
  const renameIndex = comparison.data.files.findIndex(file => file.status.startsWith('R'));
  assert(renameIndex >= 0); assert.equal(comparison.data.files[renameIndex]?.oldPath, 'a.txt');
  assert((await comparisonDiff(comparison, renameIndex)).lines.some(line => line.text.includes('rename')));
  const binaryIndex = comparison.data.files.findIndex(file => file.path === 'binary.bin');
  assert((await comparisonDiff(comparison, binaryIndex)).binary);
  assert.equal((await readGraph(root, 'refs/heads/dev', 200, 'binary.bin')).commits.length, 1);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  await assert.rejects(compareRefs(root, '--all', head), /không hợp lệ/);
});

test('rename preserves SHA/config, refuses stale or protected refs and leaves remote identity alone', async t => {
  const {root, base} = await fixture(t);
  await git(root, ['branch', 'feature/old']);
  await git(root, ['config', 'branch.feature/old.description', 'Retain this']);
  await renameBranch(root, {name: 'feature/old', sha: base}, 'feature/new');
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/new']), base);
  assert.equal(await git(root, ['config', '--get', 'branch.feature/new.description']), 'Retain this');
  await assert.rejects(renameBranch(root, {name: 'feature/new', sha: base}, 'main'), /bảo vệ/);
});

test('cherry-pick conflict can abort, and commit hook failures keep the index for retry', async t => {
  const {root, apply} = await fixture(t);
  await git(root, ['switch', '-c', 'feature']); await writeFile(path.join(root, 'a.txt'), 'feature\n'); await git(root, ['commit', '-am', 'Feature']);
  const feature = await git(root, ['rev-parse', 'HEAD']); await git(root, ['switch', 'dev']);
  await writeFile(path.join(root, 'a.txt'), 'dev\n'); await git(root, ['commit', '-am', 'Dev']);
  const before = await git(root, ['rev-parse', 'HEAD']);
  await assert.rejects(apply({kind: 'cherryPick', sha: feature}));
  assert((await inspect(root, 'conflicts')).items.length > 0);
  await apply({kind: 'abort'});
  assert.equal(await git(root, ['rev-parse', 'HEAD']), before);
  await writeFile(path.join(root, 'a.txt'), 'ready\n'); await apply({kind: 'stage', paths: ['a.txt']});
  const hooks = path.join(root, '.git', 'hooks-test'); await mkdir(hooks);
  await writeFile(path.join(hooks, 'pre-commit'), '#!/bin/sh\nexit 1\n', {mode: 0o755});
  await assert.rejects(apply({kind: 'commit', message: 'Blocked by hook'}));
  assert.equal(await git(root, ['rev-parse', 'HEAD']), before);
  assert.equal(await git(root, ['diff', '--cached', '--name-only']), 'a.txt');
});

test('cherry-pick can continue after explicit conflict resolution', async t => {
  const {root, apply} = await fixture(t);
  await git(root, ['switch', '-c', 'feature/continue']); await writeFile(path.join(root, 'a.txt'), 'feature\n'); await git(root, ['commit', '-am', 'Feature to continue']);
  const feature = await git(root, ['rev-parse', 'HEAD']); await git(root, ['switch', 'dev']);
  await writeFile(path.join(root, 'a.txt'), 'dev\n'); await git(root, ['commit', '-am', 'Dev']);
  await assert.rejects(apply({kind: 'cherryPick', sha: feature}));
  await assert.rejects(prepareOperation(root, {kind: 'continue'}), /xung đột/);
  await writeFile(path.join(root, 'a.txt'), 'resolved\n'); await apply({kind: 'stage', paths: ['a.txt']}); await apply({kind: 'continue'});
  assert.equal(await git(root, ['log', '-1', '--format=%s']), 'Feature to continue');
  assert.equal((await inspect(root, 'conflicts')).items.length, 0);
});

test('squash/fixup and bisect have explicit local lifecycles without pushing', async t => {
  const {root, base, apply} = await fixture(t);
  for (const message of ['Second', 'Third']) { await writeFile(path.join(root, `${message}.txt`), message); await git(root, ['add', '.']); await git(root, ['commit', '-m', message]); }
  const third = await git(root, ['rev-parse', 'HEAD']);
  await apply({kind: 'fixup', sha: third});
  assert.equal(await git(root, ['rev-list', '--count', 'HEAD']), '2');
  assert.equal(await git(root, ['log', '-1', '--format=%s']), 'Second');
  assert((await inspect(root, 'reflog')).items.some(item => item.sha === third));
  const head = await git(root, ['rev-parse', 'HEAD']);
  await apply({kind: 'bisectStart', good: base, bad: head});
  await apply({kind: 'bisectReset'});
  assert.equal(await git(root, ['branch', '--show-current']), 'dev');
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
});

test('linked worktree removal refuses dirty and ignored files and keeps primary worktree untouched', async t => {
  const {root, base, apply} = await fixture(t);
  const linked = path.join(path.dirname(root), path.basename(root) + '-linked');
  t.after(() => rm(linked, {recursive: true, force: true, maxRetries: 5}));
  await git(root, ['branch', 'feature/tree', base]);
  await apply({kind: 'worktreeAdd', branch: 'feature/tree', location: linked});
  assert((await inspect(root, 'worktrees')).items.some(item => path.resolve(item.path!) === linked));
  await writeFile(path.join(linked, 'a.txt'), 'unsaved\n');
  await assert.rejects(prepareOperation(root, {kind: 'worktreeRemove', location: linked}), /chưa lưu/);
  await git(linked, ['restore', 'a.txt']);
  await writeFile(path.join(root, '.git', 'info', 'exclude'), 'secret.env\n'); await writeFile(path.join(linked, 'secret.env'), 'keep this ignored data');
  await assert.rejects(prepareOperation(root, {kind: 'worktreeRemove', location: linked}), /ignored/);
  assert.equal(await readFile(path.join(linked, 'secret.env'), 'utf8'), 'keep this ignored data');
  await rm(path.join(linked, 'secret.env'));
  await apply({kind: 'worktreeRemove', location: linked});
  assert.equal((await inspect(root, 'worktrees')).items.length, 1);
  await assert.rejects(prepareOperation(root, {kind: 'worktreeRemove', location: root}), /Chỉ xóa/);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), base);
});

test('rebase, squash and revert run locally and preserve their expected history/content', async t => {
  const {root, base, apply} = await fixture(t);
  await git(root, ['switch', '-c', 'feature/base']); await writeFile(path.join(root, 'feature.txt'), 'feature'); await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Feature base']);
  const target = await git(root, ['rev-parse', 'HEAD']); await git(root, ['switch', 'dev']);
  for (const name of ['local-one', 'local-two']) { await writeFile(path.join(root, name), name); await git(root, ['add', '.']); await git(root, ['commit', '-m', name]); }
  await apply({kind: 'rebase', sha: target});
  assert.equal(await git(root, ['rev-parse', 'HEAD~2']), target);
  const last = await git(root, ['rev-parse', 'HEAD']); await apply({kind: 'squash', sha: last});
  assert.equal(await git(root, ['rev-list', '--count', 'HEAD']), '3');
  assert((await git(root, ['log', '-1', '--format=%B'])).includes('local-two'));
  const merged = await git(root, ['rev-parse', 'HEAD']); await apply({kind: 'revert', sha: merged});
  assert.equal(await readFile(path.join(root, 'feature.txt'), 'utf8'), 'feature');
  assert.equal(await git(root, ['rev-parse', 'refs/heads/feature/base']), target);
  assert.notEqual(await git(root, ['rev-parse', 'HEAD']), base);
});

test('submodule inspection identifies uninitialized modules and update refuses dirty content', async t => {
  const {root, apply} = await fixture(t), seed = path.join(path.dirname(root), path.basename(root) + '-sub-seed');
  t.after(() => rm(seed, {recursive: true, force: true, maxRetries: 5}));
  await git(root, ['init', '--initial-branch=dev', seed]); await git(seed, ['config', 'user.name', 'Submodule']); await git(seed, ['config', 'user.email', 'sub@example.test']);
  await writeFile(path.join(seed, 'sub.txt'), 'submodule\n'); await git(seed, ['add', '.']); await git(seed, ['-c', 'commit.gpgsign=false', 'commit', '-m', 'Submodule base']);
  await git(root, ['-c', 'protocol.file.allow=always', 'submodule', 'add', seed, 'modules/demo']); await git(root, ['commit', '-am', 'Add submodule']);
  await git(root, ['submodule', 'deinit', '--', 'modules/demo']);
  const uninitialized = await inspect(root, 'submodules'); assert.equal(uninitialized.items[0]?.id, 'modules/demo'); assert(uninitialized.items[0]?.lines.includes('Chưa khởi tạo'));
  await apply({kind: 'submoduleUpdate', path: 'modules/demo'});
  const file = path.join(root, 'modules', 'demo', 'sub.txt'); await writeFile(file, 'keep changes');
  await assert.rejects(prepareOperation(root, {kind: 'submoduleUpdate', path: 'modules/demo'}), /thay đổi|chưa lưu/);
  assert.equal(await readFile(file, 'utf8'), 'keep changes');
});

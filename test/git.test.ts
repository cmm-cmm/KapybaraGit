import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, mkdir, writeFile, rm, readFile, utimes} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {abortMerge, assertClean, canonicalPath, changedPathCount, checkConnection, executePlans, git, parseWorkingState, planMerge, readWorkingState, repository, samePath, status, synchronize} from '../src/git.ts';
import {readGraph} from '../src/git-graph.ts';
import {loadConfig, saveConfig, scanRepos} from '../src/store.ts';
import {fit, plain, width} from '../src/screen.ts';
import type {TestContext} from 'node:test';

async function identity(dir: string) {
  await git(dir, ['config', 'user.name', 'Fleet Test']);
  await git(dir, ['config', 'user.email', 'fleet@example.test']);
  await git(dir, ['config', 'commit.gpgsign', 'false']);
  await git(dir, ['config', 'tag.gpgsign', 'false']);
  await git(dir, ['config', 'core.autocrlf', 'false']);
}

test('working state counts NUL-delimited changes without treating rename paths as branch headers', () => {
  const head = 'a'.repeat(40), headers = `# branch.oid ${head}\0# branch.head dev\0# branch.upstream origin/dev\0# branch.ab +? -?\0`;
  const changes = '1 .M N... 100644 100644 100644 sha sha file\0' + '2 R. N... 100644 100644 100644 sha sha R100 renamed\0# branch.head main\0' + '? new\n日本語\0u UU N... conflict\0';
  assert.deepEqual(parseWorkingState(headers + changes), {branch: 'dev', headSha: head, dirty: 4});
  assert.deepEqual(parseWorkingState('# branch.oid (initial)\0# branch.head feature/new\0'), {branch: 'feature/new', headSha: '', dirty: 0});
  assert.deepEqual(parseWorkingState(`# branch.oid ${'b'.repeat(64)}\0# branch.head (detached)\0`), {branch: '(detached)', headSha: 'b'.repeat(64), dirty: 0});
  for (const output of ['', '# branch.head dev\0', headers + '2 rename\0', headers + 'invalid record\0']) assert.throws(() => parseWorkingState(output));
});

test('fresh working-state reads detect unborn/detached/dirty HEAD and do not refresh the index on disk', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-state-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']); await identity(root);
  assert.deepEqual(await readWorkingState(root), {branch: 'dev', headSha: '', dirty: 0});
  const sha = await commit(root, 'base.txt', 'base');
  const index = path.resolve(root, await git(root, ['rev-parse', '--git-path', 'index'])), before = await readFile(index);
  const changedTime = new Date(Date.now() + 10_000); await utimes(path.join(root, 'base.txt'), changedTime, changedTime);
  assert.deepEqual(await readWorkingState(root), {branch: 'dev', headSha: sha, dirty: 0});
  await assertClean(root); assert.deepEqual(await readFile(index), before);
  await writeFile(path.join(root, 'untracked.txt'), 'new'); await assert.rejects(assertClean(root), /working tree/);
  await rm(path.join(root, 'untracked.txt')); await git(root, ['switch', '--detach']);
  assert.equal((await readWorkingState(root)).branch, '(detached)'); await assert.rejects(assertClean(root), /detached HEAD/);
});

test('batched operation paths preserve marker priority and isolate linked worktrees', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-operation-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const repo = path.join(root, 'repo'), linked = path.join(root, 'linked worktree');
  await git(root, ['init', '--initial-branch=dev', repo]); await identity(repo);
  const sha = await commit(repo, 'base.txt', 'base'); await git(repo, ['worktree', 'add', '-b', 'feature/linked', linked]);
  const marker = path.resolve(linked, await git(linked, ['rev-parse', '--git-path', 'MERGE_HEAD']));
  await writeFile(marker, sha + '\n');
  assert.equal((await status(linked)).operation, 'MERGE_HEAD'); assert.equal((await status(repo)).operation, '');
  await assert.rejects(assertClean(linked), /MERGE_HEAD/); await assertClean(repo);
  await rm(marker);
  const gitDir = path.resolve(repo, await git(repo, ['rev-parse', '--absolute-git-dir']));
  await writeFile(path.join(gitDir, 'BISECT_LOG'), ''); await writeFile(path.join(gitDir, 'REVERT_HEAD'), sha + '\n');
  assert.equal((await status(repo)).operation, 'REVERT_HEAD'); assert.equal((await status(linked)).operation, '');
  await rm(path.join(gitDir, 'REVERT_HEAD')); assert.equal((await status(repo)).operation, 'BISECT_LOG');
});

test('operation paths containing newlines use unambiguous individual resolution', {skip: process.platform === 'win32'}, async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-operation-newline-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const repo = path.join(root, 'line\nrepo'); await git(root, ['init', '--initial-branch=dev', repo]); await identity(repo);
  await git(repo, ['commit', '--allow-empty', '-m', 'Base']);
  const marker = path.resolve(repo, await git(repo, ['rev-parse', '--git-path', 'BISECT_LOG']));
  await writeFile(marker, ''); assert.equal((await status(repo)).operation, 'BISECT_LOG');
  await assert.rejects(assertClean(repo), /BISECT_LOG/);
});

test('change totals count renamed/copied paths once and count each untracked file consistently in Workspace and Branch', async t => {
  assert.equal(changedPathCount('R  new name\0old name\0 M file\0C  copy\0source\0?? thư mục/file\0'), 4);
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-count-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']); await identity(root);
  for (const name of ['a.txt', 'b.txt', '.gitignore']) await writeFile(path.join(root, name), name === '.gitignore' ? '*.tmp\n' : 'base\n');
  await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Base']);
  const before = await git(root, ['rev-parse', 'HEAD']);
  await git(root, ['mv', 'a.txt', 'renamed.txt']); await rm(path.join(root, 'b.txt'));
  await mkdir(path.join(root, 'new'));
  await writeFile(path.join(root, 'new', 'one.txt'), 'one'); await writeFile(path.join(root, 'new', 'hai 日本語.txt'), 'two');
  await writeFile(path.join(root, 'ignored.tmp'), 'ignored');
  assert.equal((await status(root)).dirty, 4);
  assert.equal((await readGraph(root)).dirty, 4);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), before);
});
async function commit(dir: string, file: string, contents: string) {
  await writeFile(path.join(dir, file), contents);
  await git(dir, ['add', '--', file]);
  await git(dir, ['commit', '-m', `update ${file}`]);
  return git(dir, ['rev-parse', 'HEAD']);
}
async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'repo-fleet-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const remote = path.join(root, 'remote.git'), seed = path.join(root, 'seed'), local = path.join(root, 'local');
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['init', '--initial-branch=dev', seed]);
  await identity(seed);
  await commit(seed, 'base.txt', 'base\n');
  await git(seed, ['remote', 'add', 'origin', remote]);
  await git(seed, ['push', '-u', 'origin', 'dev']);
  await git(root, ['clone', '-c', 'core.autocrlf=false', remote, local]);
  await identity(local);
  return {root, remote, seed, local};
}

test('fetches all remotes, imports branches, fast-forwards current and other branches, then merges into dev', async t => {
  const {seed, local} = await fixture(t);
  await git(seed, ['switch', '-c', 'feature/one']);
  await commit(seed, 'one.txt', 'one\n');
  await git(seed, ['push', '-u', 'origin', 'feature/one']);
  await synchronize(local);
  assert.equal((await status(local)).branches.find(b => b.name === 'feature/one')?.upstream, 'origin/feature/one');
  const nextFeature = await commit(seed, 'one.txt', 'one advanced\n');
  await git(seed, ['push']);
  await git(seed, ['switch', 'dev']);
  const nextDev = await commit(seed, 'dev.txt', 'new dev\n');
  await git(seed, ['push']);
  await git(seed, ['switch', '-c', 'feature/two']);
  await commit(seed, 'two.txt', 'two\n');
  await git(seed, ['push', '-u', 'origin', 'feature/two']);
  await synchronize(local);
  assert.equal(await git(local, ['rev-parse', 'feature/one']), nextFeature);
  assert.equal(await git(local, ['rev-parse', 'dev']), nextDev);
  await executePlans([await planMerge(local, 'dev')]);
  assert.equal(await readFile(path.join(local, 'one.txt'), 'utf8'), 'one advanced\n');
  assert.equal(await readFile(path.join(local, 'two.txt'), 'utf8'), 'two\n');
  assert.equal((await status(local)).branch, 'dev');
  assert.equal((await status(local)).dirty, 0);
  // Merge commits name the source branch, not "Merge commit '<sha>'".
  assert.deepEqual((await git(local, ['log', '--merges', '--format=%s', 'dev'])).split('\n'),
    ["Merge branch 'feature/two' into dev", "Merge branch 'feature/one' into dev"]);
  assert((await planMerge(local, 'dev')).sources.every(b => b.commits === 0));
  // Local-only changes are never pushed by sync/merge.
  assert.equal(await git(seed, ['rev-parse', 'origin/dev']), nextDev);
});

test('with remote import disabled, sync fast-forwards existing branches but creates no new local branch', async t => {
  const {seed, local} = await fixture(t);
  await git(seed, ['switch', '-c', 'feature/remote-only']);
  await commit(seed, 'remote.txt', 'remote\n');
  await git(seed, ['push', '-u', 'origin', 'feature/remote-only']);
  await git(seed, ['switch', 'dev']);
  const nextDev = await commit(seed, 'dev.txt', 'next\n');
  await git(seed, ['push']);
  await synchronize(local, () => {}, {importRemoteBranches: false});
  assert.equal(await git(local, ['rev-parse', 'dev']), nextDev);
  assert.equal(await git(local, ['rev-parse', '--verify', 'refs/remotes/origin/feature/remote-only']).then(sha => sha.length > 0), true, 'still fetched');
  assert.deepEqual((await status(local)).branches.map(b => b.name), ['dev']);
});

test('synchronizes a second remote and tracks an existing local branch with no upstream', async t => {
  const {root, seed, local} = await fixture(t);
  await git(local, ['branch', '--unset-upstream', 'dev']);
  const next = await commit(seed, 'new.txt', 'remote\n');
  await git(seed, ['push']);
  const extra = path.join(root, 'extra.git');
  await git(root, ['clone', '--bare', seed, extra]);
  await git(local, ['remote', 'add', 'backup', extra]);
  await git(extra, ['branch', 'extra', 'dev']);
  await synchronize(local);
  const s = await status(local);
  assert.equal(s.branches.find(b => b.name === 'dev')?.sha, next);
  assert.equal(s.branches.find(b => b.name === 'dev')?.upstream, 'origin/dev');
  assert.equal(s.branches.find(b => b.name === 'extra')?.upstream, 'backup/extra');
});

test('dirty working tree blocks sync before fetch and blocks merge', async t => {
  const {seed, local} = await fixture(t);
  const old = await git(local, ['rev-parse', 'origin/dev']);
  await commit(seed, 'remote.txt', 'new\n'); await git(seed, ['push']);
  await writeFile(path.join(local, 'untracked.txt'), 'keep me');
  await assert.rejects(synchronize(local), /working tree/);
  await assert.rejects(planMerge(local, 'dev'), /working tree/);
  assert.equal(await git(local, ['rev-parse', 'origin/dev']), old);
});

test('fetches remote-only branches even with a single-branch fetch refspec', async t => {
  const {seed, local} = await fixture(t);
  await git(local, ['config', 'remote.origin.fetch', '+refs/heads/dev:refs/remotes/origin/dev']);
  await git(seed, ['switch', '-c', 'hidden-by-refspec']);
  const head = await commit(seed, 'hidden.txt', 'hidden\n');
  await git(seed, ['push', '-u', 'origin', 'hidden-by-refspec']);
  await synchronize(local);
  assert.equal(await git(local, ['rev-parse', 'hidden-by-refspec']), head);
});

test('preflights all upstreams before applying fast-forwards; divergent branch never reset', async t => {
  const {seed, local} = await fixture(t);
  await git(seed, ['switch', '-c', 'aaa']);
  await commit(seed, 'aaa.txt', 'a\n'); await git(seed, ['push', '-u', 'origin', 'aaa']);
  await git(seed, ['switch', '-c', 'zzz', 'dev']);
  await commit(seed, 'zzz.txt', 'z\n'); await git(seed, ['push', '-u', 'origin', 'zzz']);
  await synchronize(local);
  const oldA = await git(local, ['rev-parse', 'aaa']);
  await git(local, ['switch', 'zzz']); const localSha = await commit(local, 'local.txt', 'local\n');
  await commit(seed, 'remote.txt', 'remote\n'); await git(seed, ['push']);
  await git(seed, ['switch', 'aaa']); await commit(seed, 'aaa.txt', 'advance\n'); await git(seed, ['push']);
  await assert.rejects(synchronize(local), /phân kỳ/);
  assert.equal(await git(local, ['rev-parse', 'zzz']), localSha);
  assert.equal(await git(local, ['rev-parse', 'aaa']), oldA);
});

test('local ahead commits survive synchronization', async t => {
  const {local} = await fixture(t);
  const localSha = await commit(local, 'local.txt', 'local\n');
  await synchronize(local);
  assert.equal(await git(local, ['rev-parse', 'dev']), localSha);
});

test('connection checks distinguish reachable, unreachable and local-only repos', async t => {
  const {root, local} = await fixture(t);
  assert.equal((await checkConnection(local)).remotes[0]?.online, true);
  await git(local, ['remote', 'set-url', 'origin', path.join(root, 'missing.git')]);
  const failed = await checkConnection(local);
  assert.equal(failed.remotes[0]?.online, false);
  assert(failed.remotes[0]?.error);
  assert(failed.remotes[0]!.latencyMs >= 0);
  await git(local, ['remote', 'remove', 'origin']);
  assert.deepEqual((await checkConnection(local)).remotes, []);
});

test('preview honors selected branches and refuses stale source/target commits', async t => {
  const {local} = await fixture(t);
  await git(local, ['switch', '-c', 'feature']); await commit(local, 'feature.txt', 'v1\n');
  await git(local, ['branch', 'excluded', 'dev']);
  const plan = await planMerge(local, 'dev', new Set(['feature']));
  assert.deepEqual(plan.sources.map(b => b.name), ['feature']);
  const oldDev = await git(local, ['rev-parse', 'dev']);
  await commit(local, 'feature.txt', 'v2\n');
  await assert.rejects(executePlans([plan]), /đã thay đổi/);
  assert.equal(await git(local, ['rev-parse', 'dev']), oldDev);
  const nextPlan = await planMerge(local, 'dev');
  await git(local, ['switch', 'dev']); await commit(local, 'dev.txt', 'changed\n');
  await assert.rejects(executePlans([nextPlan]), /đã thay đổi/);
});

test('preview counts commits each branch would bring into the target', async t => {
  const {local} = await fixture(t);
  await git(local, ['switch', '-c', 'ahead']);
  await commit(local, 'a.txt', '1\n'); await commit(local, 'a.txt', '2\n');
  await git(local, ['switch', 'dev']);
  await git(local, ['branch', 'merged', 'dev']);
  await commit(local, 'dev.txt', 'dev\n');
  // `merged` now sits behind dev; `diverged` shares only the base with dev.
  await git(local, ['switch', '-c', 'diverged', 'HEAD~1']); await commit(local, 'd.txt', 'd\n');
  await git(local, ['switch', 'dev']);
  const counts = Object.fromEntries((await planMerge(local, 'dev')).sources.map(b => [b.name, b.commits]));
  assert.deepEqual(counts, {ahead: 2, diverged: 1, merged: 0});
});

test('merge conflict stops entire batch, preserves state, and supports abort', async t => {
  const first = await fixture(t), second = await fixture(t);
  await git(first.local, ['switch', '-c', 'feature']);
  await commit(first.local, 'base.txt', 'feature conflict\n');
  await git(first.local, ['switch', 'dev']);
  const before = await commit(first.local, 'base.txt', 'dev conflict\n');
  await git(second.local, ['switch', '-c', 'feature']); await commit(second.local, 'feature.txt', 'second\n');
  const secondBefore = await git(second.local, ['rev-parse', 'dev']);
  await assert.rejects(executePlans([await planMerge(first.local, 'dev'), await planMerge(second.local, 'dev')]), /Xung đột/);
  assert.equal((await status(first.local)).operation, 'MERGE_HEAD');
  // A manual conflict resolution commits with the branch-named message prepared here.
  const mergeMessage = await readFile(path.resolve(first.local, await git(first.local, ['rev-parse', '--git-path', 'MERGE_MSG'])), 'utf8');
  assert.equal(mergeMessage.split('\n')[0], "Merge branch 'feature' into dev");
  assert.equal(await git(second.local, ['rev-parse', 'dev']), secondBefore);
  await abortMerge(first.local);
  assert.equal((await status(first.local)).operation, '');
  assert.equal((await status(first.local)).dirty, 0);
  assert.equal(await git(first.local, ['rev-parse', 'dev']), before);
});

test('returnToBranch goes back to the branch that was checked out after a clean merge, and stays on the target after a conflict', async t => {
  const clean = await fixture(t), conflict = await fixture(t);
  await git(clean.local, ['switch', '-c', 'feature/a']); await commit(clean.local, 'a.txt', 'a\n');
  await git(clean.local, ['switch', '-c', 'work']);
  await executePlans([await planMerge(clean.local, 'dev', new Set(['feature/a']))], () => {}, undefined, [], true);
  assert.equal(await git(clean.local, ['branch', '--show-current']), 'work');
  assert.equal(await git(clean.local, ['rev-parse', 'dev']), await git(clean.local, ['rev-parse', 'feature/a']));
  // Without the option the repo stays on the target as before.
  await git(clean.local, ['switch', '-c', 'feature/b']); await commit(clean.local, 'b.txt', 'b\n');
  await executePlans([await planMerge(clean.local, 'dev', new Set(['feature/b']))]);
  assert.equal(await git(clean.local, ['branch', '--show-current']), 'dev');
  await git(conflict.local, ['switch', '-c', 'feature']); await commit(conflict.local, 'base.txt', 'feature\n');
  await git(conflict.local, ['switch', 'dev']); await commit(conflict.local, 'base.txt', 'dev\n');
  await git(conflict.local, ['switch', 'feature']);
  await assert.rejects(executePlans([await planMerge(conflict.local, 'dev')], () => {}, undefined, [], true), /Xung đột/);
  assert.equal(await git(conflict.local, ['branch', '--show-current']), 'dev');
  assert.equal((await status(conflict.local)).operation, 'MERGE_HEAD');
});

test('whole batch is revalidated before the first merge', async t => {
  const first = await fixture(t), second = await fixture(t);
  await git(first.local, ['switch', '-c', 'feature']); await commit(first.local, 'feature.txt', 'first\n');
  const before = await git(first.local, ['rev-parse', 'dev']);
  const plans = [await planMerge(first.local, 'dev'), await planMerge(second.local, 'dev')];
  await writeFile(path.join(second.local, 'dirty.txt'), 'dirty');
  await assert.rejects(executePlans(plans), /working tree/);
  assert.equal(await git(first.local, ['rev-parse', 'dev']), before);
});

test('protects branches checked out in another worktree for sync and merge', async t => {
  const {root, seed, local} = await fixture(t);
  await git(local, ['switch', '-c', 'feature']);
  const other = path.join(root, 'other worktree');
  await git(local, ['worktree', 'add', other, 'dev']);
  await assert.rejects(planMerge(local, 'dev'), /worktree/);
  await commit(seed, 'dev.txt', 'advance\n'); await git(seed, ['push']);
  await assert.rejects(synchronize(local), /worktree/);
});

test('deleted upstream and missing target produce actionable failures', async t => {
  const {seed, local} = await fixture(t);
  await git(seed, ['switch', '-c', 'temporary']); await commit(seed, 'temp.txt', 'temp\n');
  await git(seed, ['push', '-u', 'origin', 'temporary']); await synchronize(local);
  await git(seed, ['push', 'origin', '--delete', 'temporary']);
  await assert.rejects(synchronize(local), /đã bị xóa/);
  await assert.rejects(planMerge(local, 'missing'), /Không có nhánh/);
});

test('paths with spaces, config persistence, bounded directory scan and terminal sanitization', async t => {
  const {root, local} = await fixture(t);
  const group = path.join(root, 'group with spaces'); await mkdir(group);
  const clone = path.join(group, 'repo with spaces'); await git(root, ['clone', local, clone]);
  // repository() returns the canonical long path; tmpdir() may be an 8.3 name on Windows.
  assert.equal(await canonicalPath(await repository(clone)), await canonicalPath(clone));
  assert(await samePath(await repository(clone), clone));
  const file = path.join(root, 'config', 'config.json');
  assert.deepEqual(await loadConfig(file), {version: 1, repos: [], target: 'dev'});
  await saveConfig({version: 1, repos: [clone], target: 'develop'}, file);
  assert.equal((await loadConfig(file)).target, 'develop');
  const scanned = await scanRepos(group);
  assert.equal(scanned.length, 1); assert(await samePath(scanned[0]!, clone));
  await writeFile(file, 'broken'); await assert.rejects(loadConfig(file), /Không đọc được/);
  assert.equal(width('tiếng Việt'), 10);
  assert.equal(width(fit('\x1b[96mabcdef\x1b[0m', 4)), 4);
  assert.equal(plain('\x1b[31mred\x1b[0m\x07'), 'red');
});

test('samePath matches Windows short names, slash styles and case but keeps distinct folders apart', async () => {
  assert.equal(await canonicalPath('C:/Users/RUNNERADMIN/Temp/repo/', 'win32'), await canonicalPath('c:\\users\\runneradmin\\temp\\repo', 'win32'));
  assert(await samePath(tmpdir(), path.join(tmpdir(), '.')));
  assert(!(await samePath(path.join(tmpdir(), 'a'), path.join(tmpdir(), 'b'))));
});

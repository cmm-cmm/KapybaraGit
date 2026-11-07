import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdir, mkdtemp, rm} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {parseArguments} from '../src/cli-args.ts';
import {displayName, filterCycle, groupName, matchesFilter, needsAttention, repoFilterLabel, repoFilters} from '../src/repo-state.ts';
import {parseConfig} from '../src/store.ts';
import {mergePreview} from '../src/merge-preview.ts';
import {startRepository} from '../src/startup.ts';
import {git, repository} from '../src/git.ts';
import type {RepoStatus} from '../src/git.ts';

test('command line parsing keeps repo paths, scans and screens and names the first invalid option', () => {
  const parsed = parseArguments(['api', '--scan', 'projects', '--config', 'work.json', '--logs', '--lang', 'en', '--color', 'web'], '/home/me');
  assert.deepEqual(parsed, {paths: ['api', 'web'], scans: ['projects'], config: path.resolve('/home/me', 'work.json'), logs: true, settings: false, workspace: false});
  assert.equal(parseArguments(['--workspace']).workspace, true);
  assert.throws(() => parseArguments(['--bogus']), /--bogus/);
  assert.throws(() => parseArguments(['--config']), /--config/);
  assert.throws(() => parseArguments(['--lang', 'fr']), /--lang/);
});

test('repo signals decide attention and each filter; display names are one trimmed line with a folder fallback', () => {
  const clean: RepoStatus = {path: '/r', branch: 'dev', dirty: 0, operation: '', remotes: [], branches: [{name: 'dev', sha: 'a', upstream: '', ahead: 0, behind: 0, current: true}]};
  const quiet = {snapshot: clean, failed: false, offline: false};
  assert.equal(needsAttention(quiet), false);
  assert.equal(needsAttention({...quiet, snapshot: {...clean, branches: [{...clean.branches[0]!, behind: 2}]}}), true);
  assert.equal(needsAttention({...quiet, offline: true}), true);
  assert(repoFilters.every(filter => repoFilterLabel(filter)));
  assert.equal(matchesFilter('changes', {...quiet, snapshot: {...clean, dirty: 3}}), true);
  assert.equal(matchesFilter('errors', {...quiet, snapshot: {...clean, dirty: 3}}), false);
  assert.equal(matchesFilter('errors', {...quiet, snapshot: {...clean, operation: 'MERGE_HEAD'}}), true);
  assert.equal(matchesFilter('all', quiet), true);
  assert.equal(displayName('/x/api', '  Kho\napi\t '), 'Kho api');
  assert.equal(displayName('/x/api', '   '), 'api');
  assert.equal(displayName('/x/api', 'a'.repeat(200)).length, 120);
});

test('groups add one V filter each in name order and are validated in the configuration', () => {
  assert.deepEqual(filterCycle(['web', undefined, 'api', 'web']), [...repoFilters, 'group:api', 'group:web']);
  assert.equal(matchesFilter('group:api', {failed: false, offline: false, group: 'api'}), true);
  assert.equal(matchesFilter('group:api', {failed: false, offline: false}), false);
  assert.match(repoFilterLabel('group:api'), /api/);
  assert.equal(groupName('  back\nend '), 'back end'); assert.equal(groupName('   '), undefined); assert.equal(groupName('x'.repeat(60))!.length, 40);
  const config = parseConfig({version: 1, repos: ['/a'], target: 'dev', repoFilter: 'group:api', metadata: {'/a': {name: 'a', notes: '', addedAt: new Date(0).toISOString(), group: 'api'}}});
  assert.equal(config.metadata!['/a']!.group, 'api'); assert.equal(config.repoFilter, 'group:api');
  assert.throws(() => parseConfig({version: 1, repos: ['/a'], target: 'dev', metadata: {'/a': {name: 'a', notes: '', addedAt: new Date(0).toISOString(), group: 'a\nb'}}}), /Nhóm/);
  assert.throws(() => parseConfig({version: 1, repos: [], target: 'dev', repoFilter: 'group:'}), /Bộ lọc/);
});

test('merge preview lists each plan, says whether repos return to their branch and names skipped repos', () => {
  const plans = [{path: '/p/api', target: 'dev', targetSha: 'a', sources: [{name: 'feature/a', sha: 'b', commits: 2}]}, {path: '/p/web', target: 'release', targetSha: 'c', sources: [{name: 'fix/b', sha: 'd', commits: 0}]}];
  const back = mergePreview(plans, {returnToBranch: true, skipped: ['Docs']});
  assert.equal(back.title, 'MERGE 2 REPO → dev, release');
  assert(back.lines.includes('api → dev') && back.lines.some(line => line.includes('→ feature/a') && line.includes('2 commit')));
  assert(back.lines.some(line => line.includes('quay lại nhánh đang làm')));
  assert(back.lines.some(line => line.includes('Bỏ qua 1 repo') && line.includes('Docs')));
  const stay = mergePreview(plans, {returnToBranch: false});
  assert(stay.lines.some(line => line.includes('giữ tại đó')) && !stay.lines.some(line => line.includes('Bỏ qua')));
});

test('the start repository is the work tree around the folder, reuses the listed path and ignores the app checkout', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-start-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const repo = path.join(root, 'repo'), nested = path.join(repo, 'src', 'deep'), outside = path.join(root, 'plain');
  await git(root, ['init', '--initial-branch=dev', repo]); await mkdir(nested, {recursive: true}); await mkdir(outside);
  const canonical = await repository(repo);
  assert.equal(await startRepository(nested, []), canonical);
  assert.equal(await startRepository(nested, [repo]), repo);
  assert.equal(await startRepository(outside, []), undefined);
  assert.equal(await startRepository(nested, [], repo), undefined);
});

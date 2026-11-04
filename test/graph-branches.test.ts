import {test} from 'node:test';
import assert from 'node:assert/strict';
import {GraphBrowser, renderGraph} from '../src/graph-view.ts';
import type {GraphBranch, GraphData} from '../src/git-graph.ts';
import {MouseMap} from '../src/mouse.ts';
import {plain, width} from '../src/screen.ts';

function branch(name: string, kind: 'local' | 'remote', sha: string, upstream = '', remote?: string): GraphBranch {
  return {ref: `refs/${kind === 'local' ? 'heads' : 'remotes'}/${name}`, name, kind, sha, upstream, remote, current: kind === 'local' && name === 'dev', ahead: 0, behind: 0};
}
function data(branches: GraphBranch[], ref?: string): GraphData {
  return {root: '/test', ref, branches, headSha: 'a', currentBranch: 'dev', rows: [], commits: [], limit: 200, limited: false};
}

test('matching local/upstream refs collapse once without hiding divergent or unrelated branches', () => {
  const branches = [branch('dev', 'local', 'a', 'origin/dev'), branch('origin/dev', 'remote', 'a', '', 'origin'),
    branch('backup/dev', 'remote', 'a', '', 'backup'), branch('feature/a', 'local', 'b', 'origin/feature/a'),
    branch('origin/feature/a', 'remote', 'c', '', 'origin'), branch('backup/feature/a', 'remote', 'b', '', 'backup'),
    branch('unrelated', 'local', 'a'), branch('origin/other', 'remote', 'a', '', 'origin')];
  const browser = new GraphBrowser(data(branches));
  const options = browser.options.slice(1), dev = options.find(option => option.name === 'dev')!;
  assert.deepEqual(dev.refs, ['refs/heads/dev', 'refs/remotes/origin/dev', 'refs/remotes/backup/dev']);
  assert.equal(dev.remotes?.length, 2);
  assert.equal(options.length, branches.length - 2);
  for (const name of ['feature/a', 'origin/feature/a', 'backup/feature/a', 'unrelated', 'origin/other']) assert(options.some(option => option.name === name));
  const refs = options.flatMap(option => option.refs || []);
  assert.deepEqual(refs.slice().sort(), branches.map(branch => branch.ref).sort());
  assert.equal(new Set(refs).size, branches.length);
  assert.equal(browser.data.branches.length, branches.length);
});

test('merged refs retain remote search, active filter, HEAD and mouse activation', async () => {
  const local = branch('dev', 'local', 'a', 'origin/dev'), remote = branch('origin/dev', 'remote', 'a', '', 'origin');
  const browser = new GraphBrowser(data([local, remote], remote.ref));
  browser.search('origin/dev'); browser.branchCursor = 1;
  assert.equal(browser.options.length, 2);
  assert.equal(browser.selectedBranch.name, 'dev');
  assert.equal(browser.selectedBranch.ref, remote.ref);
  const keys: string[] = [], map = new MouseMap(async key => { keys.push(key); });
  const rows = renderGraph(browser, 108, 14, 'repo', map);
  assert(rows.every(row => width(row) === 108));
  assert(plain(rows[4]!).includes('● L/R dev HEAD'));
  await map.dispatch({x: 10, y: 4, scroll: 0, double: true});
  assert.deepEqual(keys, ['Enter']);
  assert.equal(browser.selectedBranch.ref, remote.ref);
  browser.search(''); browser.cycleBranches();
  assert.equal(browser.branchMode, 'local');
  assert.deepEqual(browser.options.slice(1).map(option => option.ref), [local.ref]);
  browser.cycleBranches(); assert.equal(browser.branchMode, 'remote');
  assert.deepEqual(browser.options.slice(1).map(option => option.ref), [remote.ref]);
});

test('refresh preserves branch identity when synchronized rows merge or split', () => {
  const local = branch('dev', 'local', 'a', 'origin/dev'), remote = branch('origin/dev', 'remote', 'b', '', 'origin');
  const browser = new GraphBrowser(data([local, remote]));
  browser.branchCursor = 2;
  assert.equal(browser.selectedBranch.ref, remote.ref);
  browser.replace(data([local, {...remote, sha: 'a'}]));
  assert.equal(browser.branchCursor, 1);
  assert(browser.selectedBranch.refs?.includes(remote.ref));
  browser.replace(data([{...local, sha: 'c'}, {...remote, sha: 'a'}]));
  assert.equal(browser.branchCursor, 1);
  assert.equal(browser.selectedBranch.ref, local.ref);
  assert.equal(browser.options.length, 3);
});

test('untracked matching names and renamed upstreams group without confusing branch or remote slashes', () => {
  const browser = new GraphBrowser(data([branch('feature/auth', 'local', 'a'), branch('auth', 'local', 'a'),
    branch('company/upstream/feature/auth', 'remote', 'a', '', 'company/upstream'),
    branch('deploy', 'local', 'b', 'origin/release'), branch('origin/release', 'remote', 'b', '', 'origin')]));
  const options = browser.options.slice(1);
  assert.equal(options.length, 3);
  assert.equal(options.find(option => option.name === 'feature/auth')?.remotes?.length, 1);
  assert.equal(options.find(option => option.name === 'auth')?.remotes?.length, 0);
  assert.equal(options.find(option => option.name === 'deploy')?.remotes?.[0]?.name, 'origin/release');
});

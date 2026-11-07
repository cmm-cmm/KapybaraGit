import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {GraphBrowser, renderGraph, renderRepoSwitcher} from '../src/graph-view.ts';
import type {GraphBranch, GraphData} from '../src/git-graph.ts';
import {MouseMap} from '../src/mouse.ts';
import {color, plain, width} from '../src/screen.ts';

function branch(name: string, kind: 'local' | 'remote', sha: string, upstream = '', remote?: string): GraphBranch {
  return {ref: `refs/${kind === 'local' ? 'heads' : 'remotes'}/${name}`, name, kind, sha, upstream, remote, current: kind === 'local' && name === 'dev', ahead: 0, behind: 0};
}
function data(branches: GraphBranch[], ref?: string): GraphData {
  return {root: '/test', ref, branches, headSha: 'a', currentBranch: 'dev', rows: [], commits: [], limit: 200, limited: false};
}

test('Branch repo selector fits long names and mouse controls respect repo-list boundaries', async () => {
  for (const size of [72, 108, 158]) for (const index of [0, 1, 2]) {
    const keys: string[] = [], mouse = new MouseMap(async key => { keys.push(key); });
    const row = renderRepoSwitcher('Dự án 界 ' + 'very-long-name'.repeat(15), index, 3, size, mouse);
    assert.equal(width(row), size); assert(plain(row).includes(`REPO ${index + 1}/3`));
    await mouse.dispatch({x: 2, y: 0, scroll: 0});
    await mouse.dispatch({x: plain(row).indexOf('chọn repo'), y: 0, scroll: 0});
    await mouse.dispatch({x: size - 3, y: 0, scroll: 0});
    assert.deepEqual(keys, [...(index > 0 ? ['['] : []), 'e', ...(index < 2 ? [']'] : [])]);
  }
});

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

test('reused branch projections track in-place ref changes, new rows, filtering and fresh status fields', () => {
  const local = branch('dev', 'local', 'a', 'origin/dev'), remote = branch('origin/dev', 'remote', 'a', '', 'origin');
  const browser = new GraphBrowser(data([local, remote]));
  assert.equal(browser.options.length, 2);
  local.sha = 'b'; assert.equal(browser.options.length, 3);
  local.sha = 'a'; assert.equal(browser.options.length, 2);
  remote.name = 'origin/develop'; remote.ref = 'refs/remotes/origin/develop'; local.upstream = remote.name;
  browser.data.ref = remote.ref;
  assert.equal(browser.options[1]?.ref, remote.ref);
  browser.branchQuery = 'develop'; assert.equal(browser.options[1]?.name, 'dev');
  browser.branchMode = 'remote'; assert.equal(browser.options[1]?.name, 'origin/develop');
  browser.branchMode = 'all'; browser.branchQuery = '';
  browser.data.branches.push(branch('feature/new', 'local', 'c')); assert.equal(browser.options.length, 3);
  local.ahead = 3; browser.branchCursor = 1;
  assert.equal(browser.selectedBranch.branch?.ahead, 3);
  browser.data.branches[1] = {...remote, sha: 'different'}; assert.equal(browser.options.length, 4);
  browser.data.branches.splice(1, 1); assert.equal(browser.options.length, 3);
});

test('Branch keeps rows still within the viewport and mouse selection follows edge scrolling', async () => {
  const browser = new GraphBrowser(data(Array.from({length: 30}, (_, index) => branch(`topic-${String(index).padStart(2, '0')}`, 'local', String(index)))));
  const first = renderGraph(browser, 108, 14, 'repo').map(plain);
  browser.move(4); const moved = renderGraph(browser, 108, 14, 'repo').map(plain);
  assert(first[3]!.includes('Tất cả branch')); assert(moved[3]!.includes('Tất cả branch'));
  // The branch list gained the row that used to repeat footer keys, so it scrolls one move later.
  browser.move(5); const mouse = new MouseMap(async () => {});
  const scrolled = renderGraph(browser, 108, 14, 'repo', mouse).map(plain);
  assert(scrolled[3]!.includes('topic-00')); assert(scrolled[10]!.includes('topic-07'));
  await mouse.dispatch({x: 5, y: 3, scroll: 0});
  assert.equal(browser.branchCursor, 1); assert.equal(browser.selectedBranch.name, 'topic-00');
  browser.branchQuery = 'topic-29'; browser.branchCursor = 0;
  assert(renderGraph(browser, 108, 14, 'repo').some(row => plain(row).includes('topic-29')));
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

test('L stays cyan and R stays violet even on selected synchronized rows and when NO_COLOR is set', async () => {
  const branches = [branch('dev', 'local', 'a', 'origin/dev'), branch('origin/dev', 'remote', 'a', '', 'origin'),
    branch('local-only', 'local', 'b'), branch('origin/remote-only', 'remote', 'c', '', 'origin'),
    branch('main', 'local', 'a', 'origin/main'), branch('origin/main', 'remote', 'a', '', 'origin'), branch('release', 'local', 'a'), branch('origin/master', 'remote', 'a', '', 'origin')];
  const script = `
    import assert from 'node:assert/strict';
    import {GraphBrowser, renderGraph} from ${JSON.stringify(new URL('../src/graph-view.ts', import.meta.url).href)};
    import {color, plain, width} from ${JSON.stringify(new URL('../src/screen.ts', import.meta.url).href)};
    assert.notEqual(color.cyan('L'), color.violet('L'));
    const browser = new GraphBrowser(${JSON.stringify(data(branches))});
    for (const [name, tint] of [['dev', color.green], ['local-only', color.cyan], ['origin/remote-only', color.violet], ['main', color.yellow], ['release', color.yellow], ['origin/master', color.yellow]]) {
      browser.branchCursor = browser.options.findIndex(option => option.name === name);
      const rows = renderGraph(browser, 158, 18, 'repo', undefined, ['release']);
      const row = rows.find(row => plain(row).includes(name) && plain(row).includes('›'));
      assert(row.includes(tint(name)));
      if (name === 'dev') assert(row.includes(color.bold(color.red(' HEAD'))));
      assert(!plain(row).includes('PROTECTED'));
      if (name === 'dev' || name === 'main') {
        assert(row.includes(color.cyan('L') + color.dim('/') + color.violet('R')));
        assert(!row.includes(color.green('L/R')));
      } else assert(row.includes(name === 'origin/remote-only' || name === 'origin/master' ? color.violet('R') : color.cyan('L')));
      assert(rows.every(row => width(row) === 158));
    }
    browser.branchCursor = 1;
    browser.data.dirty = 3;
    const modified = renderGraph(browser, 158, 18, 'repo').find(row => plain(row).includes('L/R dev'));
    assert(modified.includes(color.bold(color.red('dev'))));
    assert(modified.includes(color.cyan('L') + color.dim('/') + color.violet('R')));
    browser.data.branches.find(branch => branch.name === 'main').ahead = 1;
    const protectedRow = renderGraph(browser, 158, 18, 'repo').find(row => plain(row).includes('L/R main'));
    assert(protectedRow.includes(color.bold(color.yellow('main'))));
    const multi = new GraphBrowser(${JSON.stringify(data([branch('dev', 'local', 'a', 'origin/dev'), branch('backup/dev', 'remote', 'b', '', 'backup'), branch('origin/dev', 'remote', 'a', '', 'origin')]))});
    const multiRows = renderGraph(multi, 158, 18, 'repo');
    assert(multiRows.find(row => plain(row).includes('L/R dev')).includes(color.green('dev')));
    assert(multiRows.find(row => plain(row).includes('backup/dev')).includes(color.bold(color.red('backup/dev'))));
    for (const size of [72, 108]) for (const focus of [0, 1]) {
      browser.focus = focus;
      const rows = renderGraph(browser, size, 14, 'repo');
      const row = rows.find(row => plain(row).includes('L/R dev'));
      assert(row.includes(color.cyan('L')) && row.includes(color.violet('R')));
      assert(row.includes(color.bold(color.red(' HEAD'))));
    }
  `;
  await promisify(execFile)(process.execPath, ['--input-type=module', '-e', script, '--', '--color'], {env: {...process.env, NO_COLOR: '1'}});
});

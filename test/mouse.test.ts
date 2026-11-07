import {test} from 'node:test';
import assert from 'node:assert/strict';
import {PassThrough} from 'node:stream';
import {emitKeypressEvents} from 'node:readline';
import {MouseMap, TerminalInput} from '../src/mouse.ts';
import type {MouseEvent} from '../src/mouse.ts';
import {activity, branchRow, buttons, flowButtons, footerActions, header, repositoryRows, repositoryState, workerView} from '../src/views.ts';
import {appVersion} from '../src/version.ts';
import {align, color, panel, plain, width} from '../src/screen.ts';
import {GraphBrowser, renderGraph} from '../src/graph-view.ts';
import {CommitBrowser, renderCommit} from '../src/commit-view.ts';
import {SettingsBrowser, renderSettings} from '../src/settings-view.ts';

test('fragmented mouse reports never become keyboard input or prompt text', () => {
  const report = '\x1b[<0;12;7M\x1b[<0;12;7m\x1b[<64;12;7M\x1b[<65;12;7M';
  for (let split = 0; split <= report.length; split++) {
    const events: MouseEvent[] = [], text: string[] = [];
    const input = new TerminalInput(value => text.push(value), event => events.push(event));
    input.feed(Buffer.from(report.slice(0, split)));
    input.feed(Buffer.from(report.slice(split)));
    input.dispose();
    assert.equal(text.join(''), '');
    assert.deepEqual(events, [{x: 11, y: 6, scroll: 0}, {x: 11, y: 6, scroll: -1}, {x: 11, y: 6, scroll: 1}]);
  }
});

test('mouse filtering preserves UTF-8, arrow keys, Enter and Ctrl+C through readline', () => {
  const keyboard = new PassThrough(), keys: string[] = [], text: string[] = [];
  emitKeypressEvents(keyboard);
  keyboard.on('keypress', (str, key) => { keys.push(key.ctrl ? `ctrl+${key.name}` : key.name || str); });
  const input = new TerminalInput(value => { text.push(value); keyboard.write(value); }, () => {});
  const bytes = Buffer.from('Đ\x1b[<0;1;1M\x1b[A\x1b[D\x1b[C\r\x03');
  for (const byte of bytes) input.feed(Buffer.from([byte]));
  input.dispose(); keyboard.destroy();
  assert.equal(text.join(''), 'Đ\x1b[A\x1b[D\x1b[C\r\x03');
  assert.deepEqual(keys, ['Đ', 'up', 'left', 'right', 'return', 'ctrl+c']);
});

test('invalid, motion, modified and release reports do not trigger actions', () => {
  const events: MouseEvent[] = [], text: string[] = [];
  const input = new TerminalInput(value => text.push(value), event => events.push(event));
  input.feed(Buffer.from('\x1b[<32;1;1M\x1b[<4;1;1M\x1b[<0;1;1m\x1b[<0;0;1M\x1b[<128;1;1M\x1b[<0;1;1q'));
  input.feed(Buffer.from('\x1b[<0;4;')); input.flush();
  input.feed(Buffer.from('\x1b')); input.flush(); input.dispose();
  assert.deepEqual(events, []);
  assert.equal(text.join(''), '\x1b');
});

test('right mouse press navigates back once without activating the clicked control', async () => {
  const calls: string[] = [], events: MouseEvent[] = [];
  const map = new MouseMap(async key => { calls.push(key); });
  map.add(0, 0, 20, 10, () => { calls.push('confirm'); });
  const report = '\x1b[<2;5;6M\x1b[<2;5;6m';
  for (let split = 0; split <= report.length; split++) {
    const input = new TerminalInput(text => { throw new Error(`Unexpected text: ${text}`); }, event => events.push(event));
    input.feed(Buffer.from(report.slice(0, split))); input.feed(Buffer.from(report.slice(split))); input.dispose();
    assert.deepEqual(events.splice(0), [{x: 4, y: 5, scroll: 0, button: 'right'}]);
  }
  await map.dispatch({x: 4, y: 5, scroll: 0, button: 'right'});
  assert.deepEqual(calls, ['Esc']);
  await map.dispatch({x: 4, y: 5, scroll: 0});
  assert.deepEqual(calls, ['Esc', 'confirm']);
});

test('nested hit areas use screen cells and scrolling does not activate buttons', async () => {
  const calls: string[] = [];
  const map = new MouseMap(async key => { calls.push(key); });
  map.add(0, 0, 50, 20, undefined, delta => { calls.push(`scroll:${delta}`); });
  buttons([{key: 'y', label: 'confirm'}, {key: 'Esc', label: 'cancel'}], map.at(2, 10));
  await map.dispatch({x: 2, y: 10, scroll: 1});
  await map.dispatch({x: 2, y: 10, scroll: 0});
  await map.dispatch({x: 1, y: 10, scroll: 0});
  await map.dispatch({x: 2, y: 11, scroll: 0});
  assert.deepEqual(calls, ['scroll:1', 'y']);
});

test('footer shortcuts stay grouped with moderate gaps and matching click targets', async () => {
  const items = [{key: 'Enter', label: 'menu'}, {key: 'm', label: 'merge repo'}, {key: 'B', label: 'merge tất cả'}, {key: 'a', label: 'thêm'}];
  for (const size of [72, 108, 158]) {
    const calls: string[] = [], map = new MouseMap(async key => { calls.push(key); });
    const row = buttons(items, map.at(0, 20), size), text = plain(row);
    assert.equal(width(row), size);
    assert(text.trimEnd().endsWith('thêm'));
    let previousEnd = -1;
    for (const item of items) {
      const offset = text.indexOf(` ${item.key} `);
      const x = width(text.slice(0, offset));
      if (previousEnd >= 0) assert(x - previousEnd >= 2 && x - previousEnd <= 4);
      previousEnd = x + width(` ${item.key}  ${item.label}`);
      await map.dispatch({x, y: 20, scroll: 0});
    }
    assert.deepEqual(calls, items.map(item => item.key));
    if (size >= 108) assert(text.startsWith('    '));
  }
});

test('footer actions flow from the left and wrap with correct click targets after resize', async () => {
  for (const size of [72, 88, 108, 158]) for (const [inModal, graph] of [[false, false], [true, false], [true, true]]) {
    const calls: string[] = [], map = new MouseMap(async key => { calls.push(key); });
    const items = footerActions(inModal!, graph), rows = flowButtons(items, size, map.at(0, 20)).map(plain);
    assert(rows.every(row => width(row) <= size && row.startsWith(' ')));
    for (const item of items) {
      const marker = ` ${item.key}  ${item.label}`;
      const y = rows.findIndex(row => row.includes(marker));
      assert(y >= 0, `${item.key} is visible at ${size} columns`);
      const x = width(rows[y]!.slice(0, rows[y]!.indexOf(marker)));
      await map.dispatch({x, y: y + 20, scroll: 0});
    }
    assert.deepEqual(calls, items.map(item => item.key));
    if (!inModal) assert(items.some(item => item.key === 'F' && item.label === 'Fetch all'));
    if (graph) assert.deepEqual(items.slice(0, 6).map(item => item.key), ['b', 'x', 'c', 'd', 'p', 't']);
  }
  assert(flowButtons(footerActions(false), 72).length > flowButtons(footerActions(false), 158).length);
});

test('version and five activity messages remain visible in the supported layouts', () => {
  const state = {page: 'workspace' as const, repos: 0, clean: 0, online: 0, checked: 0, target: 'dev', workers: 2, active: 0, queued: 0};
  const entries = Array.from({length: 7}, (_, i) => ({id: String(i), session: 'test', timestamp: '2026-11-04T00:00:00Z', level: 'info' as const, action: 'test', message: `activity-${i}`}));
  for (const [cols, rows] of [[74, 26], [90, 28], [110, 36], [160, 40]]) {
    const size = cols! - 2, compact = rows! < 32 || cols! < 90;
    const head = header(size, compact, state), menu = flowButtons(footerActions(false), size);
    assert(plain(head[0]!).includes('v' + appVersion));
    const bodyHeight = rows! - head.length - 8 - menu.length - 2;
    assert(bodyHeight >= 8);
    const logs = activity(entries, size, 8, root => root, '').map(plain);
    assert.equal(logs.length, 8);
    assert.equal(logs.filter(row => /activity-\d/.test(row)).length, 5);
    assert(head.length + bodyHeight + logs.length + 1 + menu.length <= rows! - 1);
  }
});

test('tab hit areas match both compact and full headers after resize', async () => {
  for (const [size, compact] of [[72, true], [108, false]] as const) {
    const calls: string[] = [], map = new MouseMap(async key => { calls.push(key); });
    const lines = header(size, compact, {page: 'workspace', repos: 0, clean: 0, online: 0, checked: 0, target: 'dev', workers: 2, active: 0, queued: 0}, map);
    const x = plain(lines[1]!).indexOf('5 Settings');
    await map.dispatch({x, y: 1, scroll: 0});
    assert.deepEqual(calls, ['5']);
    assert(plain(lines[1]!).includes('2 Branch'));
    assert(plain(lines[1]!).includes('3 Logs'));
    assert(plain(lines[1]!).includes('4 Workers'));
    for (const [label, key] of [['2 Branch', '2'], ['3 Logs', '3']]) {
      const x = plain(lines[1]!).indexOf(label!);
      await map.dispatch({x, y: 1, scroll: 0});
      assert.equal(calls.at(-1), key);
    }
  }
});

test('long repository names cannot displace selection pills, status columns or panel borders', () => {
  const snapshot = {path: '/test', branch: 'feature/a-very-long-branch', dirty: 3, operation: '', branches: [], remotes: []};
  for (const size of [24, 35, 48]) for (const expanded of [true, false]) for (const checked of [true, false]) {
    const rows = repositoryRows('Dự án 日本語 ' + 'repository-'.repeat(12), checked, true, true, snapshot, false, {text: 'đang kiểm tra', color: color.cyan}, size, expanded);
    assert(rows.every(row => width(row) === size));
    assert(plain(rows[0]!).startsWith(checked ? '›  ●  ● ' : '›  ○  ● '));
    assert(plain(rows[0]!).endsWith('3'));
    assert(!plain(rows[0]!).includes('[MOD]'));
    assert(panel('REPOS', rows, size + 4, rows.length + 3).every(row => width(row) === size + 4));
  }
  const unknown = repositoryRows('repo', false, false, false, undefined, false, {text: 'chưa kiểm tra', color: color.muted}, 24, false);
  assert(plain(unknown[0]!).endsWith('—'));
  for (const size of [0, 1, 5, 24]) assert.equal(width(align('name', color.red('very long status'), size)), size);
});

test('repository dots and change counts distinguish clean, changed, error, cached and unread states', () => {
  const snapshot = {path: '/test', branch: 'dev', dirty: 0, operation: '', branches: [], remotes: []};
  assert.equal(repositoryState(snapshot).tint, color.green);
  assert.equal(repositoryState({...snapshot, dirty: 3}).tint, color.yellow);
  assert.equal(repositoryState(snapshot, true).tint, color.red);
  assert.equal(repositoryState({...snapshot, operation: 'MERGE_HEAD'}).tint, color.red);
  assert.equal(repositoryState(snapshot, false, true).tint, color.muted);
  assert.equal(repositoryState(undefined).tint, color.muted);
  assert.equal(repositoryState(undefined).count, '—');
  assert.equal(repositoryState({...snapshot, dirty: 3}).count, '3');
  const branch = {name: 'dev', sha: 'a', current: true, upstream: 'origin/dev', ahead: 0, behind: 0};
  assert(branchRow(branch, true, true, true, 60, [], 3).includes(color.bold(color.red('dev'))));
  assert(branchRow({...branch, current: false, name: 'feature/a', ahead: 1}, true, false, false, 60).includes(color.bold(color.red('feature/a'))));
  assert(branchRow({...branch, name: 'main'}, false, false, false, 60, [], 3).includes(color.bold(color.yellow('main'))));
});

test('graph clicks select the visible commit rather than the viewport row index', async () => {
  const commits = Array.from({length: 40}, (_, i) => ({sha: String(i).padStart(40, '0'), shortSha: `sha${i}`, parents: [], author: 'A', date: '2026-11-04', decorations: '', subject: `commit-${i}`}));
  const browser = new GraphBrowser({root: '/test', limit: 200, limited: false, currentBranch: 'dev', headSha: '', branches: [], commits, rows: commits.map(c => ({graph: '* ', sha: c.sha}))});
  browser.commitCursor = 20; browser.focus = 1;
  const calls: string[] = [], map = new MouseMap(async key => { calls.push(key); });
  const rows = renderGraph(browser, 108, 14, 'repo', map.at(0, 4));
  const y = rows.findIndex(line => /commit-\d+/.test(plain(line)));
  assert(y >= 0);
  const target = Number(plain(rows[y]!).match(/commit-(\d+)/)![1]);
  assert(target > 0 && target !== browser.commitCursor);
  await map.dispatch({x: 45, y: y + 4, scroll: 0, double: true});
  assert.equal(browser.commitCursor, target);
  assert.deepEqual(calls, []); // A shifted row must never open the wrong commit.
  await map.dispatch({x: 45, y: y + 4, scroll: 0, double: true});
  assert.deepEqual(calls, ['Enter']);
});

test('file and settings mouse targets follow expanded and compact panel positions', async () => {
  for (const height of [13, 22]) {
    const file = new CommitBrowser({root: '/test', sha: 'a'.repeat(40), shortSha: 'aaaaaaaa', subject: 'test', author: 'A', email: 'a@test', date: '2026-11-04', parents: [], body: '', files: [{path: 'a.ts', status: 'M'}, {path: 'b.ts', status: 'A'}]});
    const keys: string[] = [], map = new MouseMap(async key => { keys.push(key); });
    const rows = renderCommit(file, 108, height, map.at(0, 4));
    const y = rows.findIndex(row => plain(row).includes('b.ts'));
    await map.dispatch({x: 8, y: y + 4, scroll: 0});
    assert.equal(file.fileCursor, 1); assert.deepEqual(keys, ['Enter']);
    const values = {name: {value: 'Name', origin: ''}, email: {value: 'name@test.dev', origin: ''}};
    const settings = new SettingsBrowser({global: values, local: values});
    settings.section = 'git';
    const settingsMap = new MouseMap(async () => {});
    const settingsRows = renderSettings(settings, 108, height, 'git', settingsMap);
    await settingsMap.dispatch({x: 15, y: 3, scroll: 0});
    assert.equal(settings.scope, 'local');
    const emailY = settingsRows.findIndex(row => plain(row).includes('user.email'));
    await settingsMap.dispatch({x: 10, y: emailY, scroll: 0});
    assert.equal(settings.key, 'user.email');
  }
});

test('application settings expose worker buttons, merge targets and cache in small terminals', async () => {
  const values = {name: {value: '', origin: ''}, email: {value: '', origin: ''}};
  const defaults = new SettingsBrowser({global: values});
  assert.equal(defaults.workerCount, 2); assert.equal(defaults.target, 'dev'); assert.equal(defaults.cacheEnabled, true); assert.equal(defaults.mouseEnabled, true);
  assert.equal(defaults.askPushAfterMergeAll, false);
  assert.equal(defaults.autoSelectNewBranches, false); assert.equal(defaults.importRemoteBranches, true);
  assert.deepEqual(defaults.protectedBranches, ['main', 'master']);
  for (const size of [72, 108]) for (const height of [10, 22]) {
    const browser = new SettingsBrowser({root: '/api', global: values}, {workerCount: 4, target: 'dev', repoTarget: 'release/api', cacheEnabled: false});
    const keys: string[] = [], map = new MouseMap(async key => { keys.push(key); });
    const rows = renderSettings(browser, size, height, 'git', map);
    assert.equal(rows.length, height); assert(rows.every(row => width(row) === size));
    assert(rows.some(row => plain(row).includes('release/api')));
    assert(rows.some(row => plain(row).includes('Chuột trong TUI')));
    // Keys are listed once, in the footer; the panel no longer repeats them.
    assert(!rows.some(row => plain(row).includes('1–5 màn hình')));
    const workerRow = rows.findIndex(row => plain(row).includes('Số worker'));
    const plusX = plain(rows[workerRow]!).indexOf('+');
    await map.dispatch({x: plusX, y: workerRow, scroll: 0});
    assert.deepEqual(keys, ['+']);
    const targetRow = rows.findIndex(row => plain(row).includes('Đích merge của repo'));
    await map.dispatch({x: 10, y: targetRow, scroll: 0, double: true});
    assert.equal(browser.appCursor, 2); assert.deepEqual(keys, ['+', 'Enter']);
    browser.appCursor = 5;
    const scrolled = renderSettings(browser, size, height, 'git').map(plain);
    assert(scrolled.some(row => row.includes('Nhánh bảo vệ') && row.includes('main, master')));
    browser.appCursor = 8;
    const last = renderSettings(browser, size, height, 'git').map(plain);
    assert(last.some(row => row.includes('Tạo nhánh từ remote') && row.includes('BẬT')));
  }
  for (const count of [1, 2, 3, 4]) for (const size of [72, 108]) {
    const workers = Array.from({length: count}, (_, i) => ({number: i + 1, threadId: i + 10, status: 'idle' as const, heartbeat: 0, completed: 0}));
    const rows = workerView(workers, [], size, 18, 0, value => value);
    assert.equal(rows.length, 18); assert(rows.every(row => width(row) === size));
  }
});

test('left/right adjust workers within bounds and explicitly disable/enable boolean settings', () => {
  const values = {name: {value: '', origin: ''}, email: {value: '', origin: ''}};
  const browser = new SettingsBrowser({global: values});
  assert.deepEqual(browser.adjustApp(-1), {key: 'workerCount', value: 1});
  assert.deepEqual(browser.adjustApp(1), {key: 'workerCount', value: 3});
  browser.workerCount = 1; assert.deepEqual(browser.adjustApp(-1), {key: 'workerCount', value: 1});
  browser.workerCount = 4; assert.deepEqual(browser.adjustApp(1), {key: 'workerCount', value: 4});
  for (const [cursor, key] of [[3, 'cacheEnabled'], [4, 'mouseEnabled'], [6, 'askPushAfterMergeAll'], [7, 'autoSelectNewBranches'], [8, 'importRemoteBranches']] as const) {
    browser.appCursor = cursor;
    assert.deepEqual(browser.adjustApp(-1), {key, value: false});
    assert.deepEqual(browser.adjustApp(1), {key, value: true});
    browser[key] = false;
    assert.deepEqual(browser.adjustApp(-1), {key, value: false});
    assert.deepEqual(browser.adjustApp(1), {key, value: true});
  }
  browser.appCursor = 1; assert.equal(browser.adjustApp(1), undefined);
  browser.appCursor = 2; assert.equal(browser.adjustApp(-1), undefined);
});

test('Worker row clicks use viewport indices and double click only opens the selected job', async () => {
  const jobs = Array.from({length: 10}, (_, index) => ({id: String(index), kind: 'status' as const, roots: ['/test'], status: 'success' as const, createdAt: 1, message: `job-${index}`}));
  const calls: string[] = [], selected: number[] = [];
  for (const cursor of [5, 6]) {
    const map = new MouseMap(async key => { calls.push(key); });
    const rows = workerView([], jobs, 108, 9, 4, value => value, map, cursor, index => { selected.push(index); }).map(plain);
    const row = rows.findIndex(line => line.includes('job-3'));
    assert(row >= 0);
    await map.dispatch({x: 8, y: row, scroll: 0, double: true});
  }
  assert.deepEqual(selected, [6, 6]);
  assert.deepEqual(calls, ['Enter']);
});

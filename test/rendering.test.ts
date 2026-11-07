import {test} from 'node:test';
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {CommitBrowser, renderCommit} from '../src/commit-view.ts';
import {GraphBrowser, renderGraph} from '../src/graph-view.ts';
import {InspectBrowser, renderInspect} from '../src/inspect-view.ts';
import {MouseMap} from '../src/mouse.ts';
import {ListViewport, plain, setRendering, width} from '../src/screen.ts';
import type {CommitData} from '../src/git-graph.ts';
import {redact} from '../src/journal.ts';
import {matchesQuery, queryMatcher} from '../src/search.ts';

test('search preserves accent-insensitive multiword matching and empty-query behavior', () => {
  for (const query of ['', '   ', '\t\n']) assert(matchesQuery('Đổi tên · 日本語', query));
  const matches = queryMatcher(' DOI   TEN api ');
  assert(matches('API · Đổi tên branch')); assert(matches('đổi branch/API tên'));
  assert(!matches('Đổi tên worker')); assert(!matches('API đổi branch'));
  assert(matchesQuery('đường dẫn', 'duong dan'));
});

test('Inspect and Commit file lists keep rows stable and mouse indices correct after scrolling and filtering', async () => {
  const files = Array.from({length: 30}, (_, index) => ({path: `file-${String(index).padStart(2, '0')}.ts`, status: 'M'}));
  const inspector = new InspectBrowser({root: '/repo', kind: 'working', branch: 'dev', readAt: '2026-11-05T00:00:00Z', items: files.map(file => ({id: file.path, path: file.path, label: `M ${file.path}`, lines: ['Đổi tên file']}))});
  const commit = new CommitBrowser({root: '/repo', sha: 'a'.repeat(40), shortSha: 'aaaaaaa', subject: 'Files', author: 'A', email: '', date: '', parents: [], body: '', files});
  for (const browser of [inspector, commit]) {
    const keys: string[] = [], mouse = new MouseMap(async key => { keys.push(key); });
    const render = () => browser instanceof InspectBrowser ? renderInspect(browser, 108, 14, mouse) : renderCommit(browser, 108, 14, mouse);
    assert(plain(render()[3]!).includes('file-00.ts'));
    browser.move(4); assert(plain(render()[3]!).includes('file-00.ts'));
    browser.move(6);
    const top = Number(/file-(\d\d)/.exec(plain(render()[3]!))?.[1]);
    assert(top >= 1, 'list scrolled at its bottom edge');
    await mouse.dispatch({x: 15, y: 3, scroll: 0});
    if (browser instanceof InspectBrowser) { assert.equal(browser.selected?.id, `file-${String(top).padStart(2, '0')}.ts`); browser.query = 'doi ten 29'; browser.cursor = 0; }
    else { assert.equal(browser.selectedFile?.index, top); browser.fileQuery = 'file-29'; browser.fileCursor = 0; }
    assert(render().some(line => plain(line).includes('file-29.ts')));
    assert.deepEqual(keys, browser instanceof InspectBrowser ? [] : ['Enter']);
  }
  inspector.query = ''; inspector.preview = Array.from({length: 50_000}, (_, index) => `+ line ${index}`).join('\n'); inspector.offset = 40_000;
  assert(renderInspect(inspector, 108, 14).some(line => plain(line).includes('line 40000')));
  inspector.preview = 'Replacement preview'; inspector.offset = 0;
  assert(renderInspect(inspector, 108, 14).some(line => plain(line).includes('Replacement preview')));
  inspector.query = 'nothing matches'; inspector.replace({...inspector.data, items: []});
  assert.equal(inspector.selected, undefined); assert.equal(inspector.preview, '');
  assert.deepEqual(inspector.previewLines, []);
});

test('list navigation keeps visible rows still and clamps on edge, jump, shrink and resize', () => {
  const viewport = new ListViewport(), items = Array.from({length: 30}, (_, index) => `Row ${index}`);
  const show = (cursor: number, count = 6, values = items) => viewport.show(values, cursor, count).map(row => row.index);
  assert.deepEqual(show(0), [0, 1, 2, 3, 4, 5]);
  assert.deepEqual(show(4), [0, 1, 2, 3, 4, 5]);
  assert.deepEqual(show(6), [1, 2, 3, 4, 5, 6]);
  assert.deepEqual(show(29), [24, 25, 26, 27, 28, 29]);
  assert.deepEqual(show(29, 10), [20, 21, 22, 23, 24, 25, 26, 27, 28, 29]);
  assert.deepEqual(show(29, 6, items.slice(0, 2)), [0, 1]);
  assert.deepEqual(show(0), [0, 1, 2, 3, 4, 5]);
  assert.deepEqual(show(100, 6, []), []);
});

test('wrap diff scrolls through continuations and custom panel widths keep terminal cell boundaries', t => {
  t.after(() => setRendering());
  setRendering({wrapDiff: true, sidePanelPercent: 40});
  const data: CommitData = {root: '/repo', sha: 'a'.repeat(40), shortSha: 'aaaaaaaa', subject: 'Wrap', author: 'A', email: '', date: '', parents: [], body: '', files: [{path: 'long.ts', status: 'A'}]};
  const browser = new CommitBrowser(data); browser.focus = 1;
  browser.load(0, {file: data.files[0]!, lines: [{kind: 'add', text: 'start ' + 'nội dung '.repeat(100) + 'THE_END', newLine: 1}], binary: false, additions: 1, deletions: 0});
  let rows = renderCommit(browser, 108, 19).map(plain);
  assert(!rows.some(row => row.includes('THE_END')));
  for (let i = 0; i < 100; i++) browser.move(1);
  rows = renderCommit(browser, 108, 19).map(plain);
  assert(rows.some(row => row.includes('THE_END'))); assert(rows.every(row => width(row) === 108));
  const graph = new GraphBrowser({root: '/repo', branches: [], rows: [], commits: [], currentBranch: 'dev', headSha: '', limit: 200, limited: false});
  const rendered = renderGraph(graph, 108, 19, 'Repo').map(plain);
  assert.equal(rendered[0]!.indexOf('┐') + 1, Math.floor(108 * .4));
});

test('working-tree mouse pills preserve multi-selection across refresh without losing an unchanged preview', async () => {
  const data = {root: '/repo', kind: 'working' as const, branch: 'dev', readAt: new Date().toISOString(), items: [{id: 'one', label: ' M one', path: 'one', lines: []}, {id: 'two', label: ' M two', path: 'two', lines: []}]};
  const browser = new InspectBrowser(data);
  const map = new MouseMap(async key => { if (key === 'Space') { const id = browser.selected!.id; browser.checked.has(id) ? browser.checked.delete(id) : browser.checked.add(id); } });
  const rows = renderInspect(browser, 108, 19, map);
  assert(rows.every(row => width(row) === 108));
  await map.dispatch({x: 4, y: 3, scroll: 0}); await map.dispatch({x: 4, y: 4, scroll: 0});
  assert.deepEqual([...browser.checked], ['one', 'two']);
  browser.preview = 'Keep preview'; browser.replace({...data, readAt: new Date().toISOString()});
  assert.equal(browser.preview, 'Keep preview'); assert.equal(browser.checked.size, 2);
  browser.replace({...data, items: [data.items[0]!]}); assert.equal(browser.checked.size, 1);
  assert.equal(redact('first\nsecond https://a:secret@host/path'), 'first\nsecond https://[redacted]@host/path');
});

test('dark/light/contrast palettes preserve distinct L and R colors', async () => {
  const source = `import assert from 'node:assert/strict'; import * as screen from ${JSON.stringify(new URL('../src/screen.ts', import.meta.url).href)};
    const backgrounds = new Set(); for (const theme of ['dark','light','contrast']) { screen.setRendering({theme}); backgrounds.add(screen.canvas); assert.notEqual(screen.color.cyan('L'), screen.color.violet('L')); } assert.equal(backgrounds.size,3);`;
  await promisify(execFile)(process.execPath, ['--input-type=module', '-e', source, '--', '--color']);
});

// Records what the TypeScript renderer produces for a corpus of inputs, so the Rust port can be
// checked cell for cell (crates/kapygit-tui/tests/golden/*.json). Runs without colors.
// Usage: node scripts/render-golden.ts --no-color
import {writeFile} from 'node:fs/promises';
import * as screen from '../src/screen.ts';
import * as views from '../src/views.ts';
import {TerminalFrame} from '../src/terminal-render.ts';
import {DialogCache, renderDialog} from '../src/dialog-view.ts';
import {LogBrowser, renderLogs} from '../src/log-view.ts';
import {setLanguage} from '../src/i18n.ts';

if (!process.argv.includes('--no-color')) throw new Error('Run with --no-color');
type Case = {fn: string; args: unknown[]; out: unknown};
const cases: Case[] = [];
const record = (fn: string, args: unknown[], out: unknown) => cases.push({fn, args, out});
const texts = ['', 'a', 'abcdef', 'Tiếng Việt có dấu', '漢字漢字漢字', 'e\u0301 combining', 'emoji 🎉 ok', 'tab\tand\nnewline', 'repo with spaces', '→ ✓ ● ○ ◆ ↳ › …'];
for (const text of texts) {
  record('width', [text], screen.width(text));
  for (const size of [0, 1, 2, 3, 5, 8, 12, 30]) record('fit', [text, size], screen.fit(text, size));
  for (const size of [1, 4, 9]) record('wrapText', [text, size, 3], screen.wrapText(text, size, 3));
  record('safe', [text], screen.safe(text));
}
for (const [left, right] of [['left', 'right'], ['Kapybara Git v1.0.9', '↳ dev ● LOCAL'], ['', 'x'], ['long left side text here', 'r']]) for (const size of [0, 1, 6, 12, 40]) record('align', [left, right, size], screen.align(left!, right!, size));
for (const [value, size, home] of [['/home/me/projects/api', 40, '/home/me'], ['/very/long/path/to/the/repository-name', 22, ''], ['C:\\Users\\me\\Documents\\work\\repo', 20, 'C:\\Users\\me'], ['/a/b', 3, ''], ['/tmp/kapygit tui-abc/repo with spaces', 30, '/home/u']] as const) record('shortPath', [value, size, home], screen.shortPath(value, size, home));
for (const [title, lines, size, height, active] of [['REPOSITORIES', ['› ● api', '  web'], 30, 6, true], ['T', ['x'], 8, 4, false], ['LONG TITLE THAT IS CUT', ['a very long line that will be clipped'], 16, 5, false]] as const) record('panel', [title, lines, size, height, active], screen.panel(title, [...lines], size, height, active));
record('stackPanels', [[screen.panel('A', ['1'], 10, 4), screen.panel('B', ['2'], 10, 4)], false], screen.stackPanels([screen.panel('A', ['1'], 10, 4), screen.panel('B', ['2'], 10, 4)]));
for (const [size, fraction, minimum] of [[110, 0.3, 24], [74, 0.34, 20], [200, 0.25, 30]] as const) record('panelWidth', [size, fraction, minimum], screen.panelWidth(size, fraction, minimum));
record('joinColumns', [[['ab', 'cd'], ['x']], ' '], screen.joinColumns([['ab', 'cd'], ['x']], ' '));

// views.ts — both languages, since labels are translated.
const viewCases: Case[] = [];
const view = (fn: string, args: unknown[], out: unknown) => viewCases.push({fn, args, out});
const branch = (name: string, extra: Partial<{sha: string; upstream: string; ahead: number; behind: number; current: boolean}> = {}) => ({name, sha: 'a'.repeat(40), upstream: '', ahead: 0, behind: 0, current: false, ...extra});
const status = (extra: Record<string, unknown> = {}) => ({path: '/r', branch: 'dev', dirty: 0, operation: '', branches: [branch('dev', {current: true})], remotes: ['origin'], ...extra});
for (const lang of ['vi', 'en'] as const) {
  setLanguage(lang);
  const items = [{key: 'Enter', label: 'Overview'}, {key: 'o', label: 'Menu'}, {key: 'p', label: 'Pull'}];
  for (const size of [undefined, 20, 40, 80]) view('buttons', [lang, items, size ?? null], views.buttons(items, undefined, size));
  for (const size of [0, 10, 30, 60]) view('flowButtons', [lang, items, size], views.flowButtons(items, size));
  for (const [inModal, graph, focus] of [[false, false, null], [true, false, null], [true, true, 0], [true, true, 1], [true, true, null]] as const) view('footerActions', [lang, inModal, graph, focus], views.footerActions(inModal, graph, focus ?? undefined));
  for (const checked of [true, false]) view('selectionIndicator', [lang, checked], views.selectionIndicator(checked));
  const snapshots = [null, status(), status({dirty: 3}), status({operation: 'MERGE_HEAD'}), status({branches: [branch('dev', {current: true, ahead: 2, upstream: 'origin/dev'})]})];
  for (const snapshot of snapshots) for (const [error, cached] of [[false, false], [true, false], [false, true]]) for (const expanded of [true, false]) {
    view('repositoryRows', [lang, 'repo with spaces', true, true, false, snapshot, error, {text: 'online', color: 'green'}, 40, expanded, cached], views.repositoryRows('repo with spaces', true, true, false, snapshot as never, error, {text: 'online', color: screen.color.green}, 40, expanded, cached));
  }
  for (const [b, dirty, protectedBranch] of [[branch('feature/x'), 0, false], [branch('main'), 0, true], [branch('dev', {current: true}), 2, false], [branch('fix', {ahead: 1, upstream: 'origin/fix'}), 0, false]] as const) {
    view('branchLabel', [lang, b.name, b, dirty, protectedBranch], views.branchLabel(b.name, b, dirty, protectedBranch));
    for (const size of [20, 36]) view('branchRow', [lang, b, true, true, false, size, [], dirty], views.branchRow(b, true, true, false, size, [], dirty));
  }
  const state = {page: 'graph' as const, repos: 4, clean: 2, online: 3, checked: 4, target: 'dev', workers: 2, active: 1, queued: 0, crumbs: ['Branch', 'api', 'd393460']};
  for (const [size, compact] of [[110, true], [74, true], [60, true], [110, false], [120, false]] as const) view('header', [lang, size, compact, state], views.header(size, compact, state));
  view('header', [lang, 90, true, {...state, crumbs: []}], views.header(90, true, {...state, crumbs: []}));
  const entries = [{id: '1', session: 's', timestamp: '2026-11-07T14:25:09.123Z', level: 'success', action: 'repo.add', repo: '/r/api', message: 'Đã thêm repo'}, {id: '2', session: 's', timestamp: '2026-11-07T14:26:00.000Z', level: 'error', action: 'x', message: 'Lỗi\tvới tab'}, {id: '3', session: 's', timestamp: '2026-11-07T14:27:00.000Z', level: 'info', action: 'x', repo: '/r/web', message: 'info'}];
  for (const [size, height, error] of [[110, 6, ''], [74, 8, 'disk full'], [60, 3, '']] as const) view('activity', [lang, entries, size, height, error], views.activity(entries as never, size, height, root => root.split('/').pop()!, error));
  view('activity', [lang, [], 80, 6, ''], views.activity([], 80, 6, root => root, ''));
  const workers = [{number: 1, threadId: 3, status: 'busy', heartbeat: 0, job: 'job-1-abcdef', completed: 4}, {number: 2, threadId: 4, status: 'idle', heartbeat: 0, completed: 0, retiring: true}];
  const jobs = [{id: 'a', kind: 'status', roots: ['/r/api'], status: 'success', createdAt: 1000, startedAt: 1500, endedAt: 2750, worker: 1, message: 'Hoàn tất'}, {id: 'b', kind: 'merge', roots: ['/r/api', '/r/web'], status: 'failed', createdAt: 1000, endedAt: 9000, worker: 2, message: 'Xung đột: a.txt'}];
  for (const [size, height, offset, cursor] of [[110, 20, 0, 0], [80, 12, 0, 1], [110, 20, 1, 1]] as const) view('workerView', [lang, workers, jobs, size, height, offset, cursor], views.workerView(workers as never, jobs as never, size, height, offset, root => root.split('/').pop()!, undefined, cursor));
  view('workerView', [lang, [], [], 80, 10, 0, 0], views.workerView([], [], 80, 10, 0, root => root, undefined, 0));
}
// terminal-render.ts: frames painted in sequence, with a canvas as the colored renderer emits.
const frameCases: {canvas: string; frames: {lines: string[]; columns: number; rows: number}[]; out: string[]}[] = [];
const canvas = '\x1b[0m\x1b[48;2;10;16;29m\x1b[38;2;219;230;247m';
const styled = (text: string) => `\x1b[38;2;85;217;246m${text}\x1b[38;2;219;230;247m`;
for (const pad of ['', canvas]) {
  const sequences = [
    [['abc', 'def'], ['abX', 'def'], ['abX', 'dXf', 'new'], ['abX'], ['Tiếng Việt', 'x'], ['Tiếng Viẹt', 'x'], [styled('hello') + ' world', 'x'], [styled('hellp') + ' world', 'x'], ['漢字ab', 'x'], ['漢字ac', 'x'], ['e\u0301x', 'x'], ['e\u0301y', 'x']],
  ];
  for (const sequence of sequences) {
    const frame = new TerminalFrame();
    const frames = sequence.map(lines => ({lines, columns: 20, rows: 5}));
    frames.push({lines: ['resized'], columns: 30, rows: 5});
    frameCases.push({canvas: pad, frames, out: frames.map(f => frame.paint(f.lines, f.columns, f.rows, pad))});
  }
}
await writeFile(new URL('../crates/kapygit-tui/tests/golden/terminal.json', import.meta.url), JSON.stringify(frameCases, null, 1) + '\n');
// dialog-view.ts
const dialogCases: Case[] = [];
const background = Array.from({length: 30}, (_, row) => `row ${row} ` + 'background text '.repeat(8));
const models = [
  {kind: 'input', title: 'Thêm branch mới', subtitle: 'api', field: 'Tên branch:', value: 'feature/login', focus: 0, lines: ['Ví dụ: feature/login · Tạo local, giữ nguyên nhánh đang mở.']},
  {kind: 'input', title: 'Thêm branch mới', field: 'Tên branch:', value: 'x'.repeat(120), cursor: 60, focus: 1, error: 'Tên branch không hợp lệ: x'},
  {kind: 'confirm', title: 'MERGE 1 REPO → dev', lines: ['Đã fetch và đồng bộ local.', '', 'api → dev', '/tmp/api', '  → feature/a  · 2 commit chưa có trong dev', ...Array.from({length: 20}, (_, i) => `line ${i}`)], focus: 1, primary: 'Merge', offset: 3},
  {kind: 'confirm', title: 'Xóa branch', lines: ['Branch: feature/x'], focus: 2, primary: 'Xóa', danger: true},
  {kind: 'menu', title: 'CHỌN REPO', items: Array.from({length: 15}, (_, i) => ({label: `Repo ${i} · ~/projects/r${i}`})), selected: 12, focus: 0, query: 'rep'},
  {kind: 'menu', title: 'ACTIONS · api', items: [{label: 'c        Kiểm tra kết nối repo'}, {label: 'm        Merge repo'}], selected: 1, focus: 0},
  {kind: 'menu', title: 'Empty', items: [], selected: 0, focus: 0, query: ''},
  {kind: 'message', title: 'REPO · api', lines: ['Tên: api', 'Đường dẫn: /home/me/projects/api\nsecond line', 'Nhánh đích: dev'], focus: 1},
];
for (const lang of ['vi', 'en'] as const) {
  setLanguage(lang);
  for (const model of models) for (const [size, height] of [[110, 36], [74, 26], [90, 28]] as const) {
    dialogCases.push({fn: 'renderDialog', args: [lang, size, height, model], out: renderDialog(background, size, height, model as never, undefined, undefined, new DialogCache())});
  }
}
// log-view.ts
const logEntries = Array.from({length: 30}, (_, i) => ({id: String(i), session: i % 3 ? 's1' : 's0', timestamp: new Date(Date.UTC(2026, 10, 7, 14, i, 5)).toISOString(), level: ['info', 'success', 'error'][i % 3], action: i % 2 ? 'repo.sync' : 'merge', ...(i % 4 ? {repo: `/r/${['api', 'web'][i % 2]}`} : {}), message: `message ${i} · Tiếng Việt`}));
const logCases: unknown[] = [];
const scenarios: [string, (browser: LogBrowser) => void][] = [['plain', () => {}], ['moved', b => b.move(3)], ['level', b => b.cycleLevel()], ['repo', b => b.cycleRepo(['/r/api', '/r/web'])], ['errors', b => b.toggleErrors()], ['session', b => b.toggleSession()], ['search', b => b.search('message 1')], ['none', b => b.search('zzz')], ['end', b => b.jump(true)]];
for (const lang of ['vi', 'en'] as const) {
  setLanguage(lang);
  for (const [name, act] of scenarios) for (const [size, height, error] of [[110, 20, ''], [80, 12, 'disk full']] as const) {
    const journal = {entries: logEntries, revision: 1, error, session: 's1'};
    const browser = new LogBrowser(journal as never);
    act(browser);
    logCases.push({lang, scenario: name, size, height, error, out: renderLogs(browser, size, height, root => root.split('/').pop()!)});
  }
}
await writeFile(new URL('../crates/kapygit-tui/tests/golden/logs.json', import.meta.url), JSON.stringify({entries: logEntries, cases: logCases}, null, 1) + '\n');
console.log(`${logCases.length} log cases`);
await writeFile(new URL('../crates/kapygit-tui/tests/golden/dialog.json', import.meta.url), JSON.stringify({background, cases: dialogCases}, null, 1) + '\n');
console.log(`${dialogCases.length} dialog cases`);
setLanguage('vi');
await writeFile(new URL('../crates/kapygit-tui/tests/golden/views.json', import.meta.url), JSON.stringify(viewCases, null, 1) + '\n');
console.log(`${viewCases.length} view cases`);
await writeFile(new URL('../crates/kapygit-tui/tests/golden/screen.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n');
console.log(`${cases.length} screen cases`);

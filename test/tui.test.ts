import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {chmod, mkdir, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {git} from '../src/git.ts';
import {realpath as realpathNativeBase} from 'node:fs';
import {promisify} from 'node:util';
const realpathNative = realpathNativeBase.native;

interface Frame {type: string; busy: boolean; statusReads?: number; view: string; page: string; prompt?: string; confirm?: boolean; lines: string[]; dialog?: {kind: string; x: number; y: number; width: number; height: number; focus: number}; selection: {repo: number; branch: number; pane: number; worker?: number; workerJob?: string; graphBranch?: number; graphFocus?: number; horizontal?: number; commitFocus?: number; commitFile?: number; log: number; settings?: number; identity?: number; scope?: string; inspectFocus?: number; inspectOffset?: number; menu?: number}}
function click(frame: Frame, text: string): string {
  const row = frame.lines.findIndex(line => line.includes(text));
  assert(row >= 0, `Missing button ${text}`);
  return `\x1b[<0;${frame.lines[row]!.indexOf(text) + 2};${row + 1}M`;
}

test('long Workspace and Branch lists keep their scroll position and select the visible row with the mouse', async t => {
  const app = await driver(t);
  const sha = await git(app.root, ['rev-parse', 'HEAD']);
  const input = Array.from({length: 30}, (_, index) => `update refs/heads/topic/${String(index).padStart(3, '0')} ${sha}\n`).join('');
  await git(app.root, ['update-ref', '--stdin'], 30_000, 1_000_000, 'error', {input});
  const firstTopic = (frame: Frame) => frame.lines.flatMap(line => [...line.matchAll(/topic\/\d{3}/g)].map(match => match[0]))[0]!;
  await app.send('r', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('topic/000')));
  await app.send('\x1b[C', frame => frame.selection.pane === 1);
  const bottom = await app.send('\x1b[F', frame => frame.selection.branch === 30);
  const anchor = firstTopic(bottom); assert(anchor);
  const moved = await app.send('\x1b[A', frame => frame.selection.branch === 29);
  assert.equal(firstTopic(moved), anchor);
  await app.send(click(moved, anchor), frame => frame.selection.branch === Number(anchor.slice(-3)) + 1);
  await app.send('2', frame => frame.view === 'graph');
  const graph = await app.send('\x1b[F', frame => frame.selection.graphBranch === 32);
  const graphAnchor = firstTopic(graph); assert(graphAnchor);
  const graphMoved = await app.send('\x1b[A', frame => frame.selection.graphBranch === 31);
  assert.equal(firstTopic(graphMoved), graphAnchor);
  await app.send(click(graphMoved, graphAnchor), frame => frame.selection.graphBranch === Number(graphAnchor.slice(-3)) + 3);
  await app.send('\t\x1b[27u', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
});

test('cached dialogs refresh fields and confirmations without losing Branch context or accepting on Cancel', async t => {
  const app = await driver(t, 74, 26);
  await app.send('2', frame => frame.view === 'graph');
  await app.send('b', frame => frame.prompt === 'branch-name');
  await app.send('feature/' + 'a'.repeat(500), frame => frame.prompt === 'branch-name');
  await app.send('\x1b[H\x1b[C\x1b[F\x7f', frame => frame.prompt === 'branch-name');
  const edited = await app.send('\x15feature/cached-one', frame => frame.prompt === 'branch-name' && frame.lines.some(line => line.includes('feature/cached-one|')));
  const outside = edited.lines.filter((_, index) => index < edited.dialog!.y || index >= edited.dialog!.y + edited.dialog!.height);
  const focused = await app.send('\t', frame => frame.dialog?.focus === 1);
  assert.deepEqual(focused.lines.filter((_, index) => index < focused.dialog!.y || index >= focused.dialog!.y + focused.dialog!.height), outside);
  await app.send('\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('feature/cached-one')));
  await app.send('\r', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['branch', '--list', 'feature/cached-one']), '');
  await app.send('b', frame => frame.prompt === 'branch-name');
  const next = await app.send('feature/cached-two\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('feature/cached-two')));
  assert(!next.lines.some(line => line.includes('feature/cached-one')));
  await app.send(click(next, 'Esc · Hủy'), frame => frame.view === 'graph' && !frame.confirm);
  await app.send('5', frame => frame.view === 'settings');
  await app.send('w', frame => frame.prompt === 'worker-count' && frame.page === 'settings');
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'settings' && !frame.prompt);
});
interface Launch {cwd?: (directory: string, roots: string[]) => string; args?: string[]; paths?: boolean; view?: string; config?: (roots: string[]) => object; setup?: (roots: string[]) => Promise<void>}
async function driver(t: TestContext, cols = 110, rows = 36, env: NodeJS.ProcessEnv = {}, keybindings?: Record<string, string>, repoCount = 1, options: {askPushAfterMergeAll?: boolean; autoSelectNewBranches?: boolean} = {}, launch: Launch = {}) {
  const directory = await mkdtemp(path.join(tmpdir(), 'kapygit tui-'));
  const root = path.join(directory, 'repo with spaces'), config = path.join(directory, 'config.json');
  await git(directory, ['init', '--initial-branch=dev', root]);
  for (const [key, value] of [['user.name', 'TUI Test'], ['user.email', 'tui@example.test'], ['core.autocrlf', 'false'], ['commit.gpgsign', 'false']]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'a.txt'), 'base\n'); await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Base']); await git(root, ['branch', 'main']);
  await writeFile(path.join(root, 'a.txt'), 'changed\n');
  const roots = [root];
  if (repoCount > 1) {
    const second = path.join(directory, 'second repo'); roots.push(second);
    await git(directory, ['clone', '-c', 'core.autocrlf=false', root, second]);
    await writeFile(path.join(second, 'second.txt'), 'Second repo\n'); await git(second, ['add', 'second.txt']);
    await git(second, ['-c', 'user.name=TUI Test', '-c', 'user.email=tui@example.test', '-c', 'commit.gpgsign=false', 'commit', '-m', 'Second repository history']);
    await git(second, ['branch', 'topic/second']);
  }
  await launch.setup?.(roots);
  if (launch.config) await writeFile(config, JSON.stringify(launch.config(roots)));
  else if (keybindings || repoCount > 1 || Object.keys(options).length) await writeFile(config, JSON.stringify({version: 1, repos: roots, activeRepo: root, target: 'dev', keybindings, metadata: repoCount > 1 ? {[roots[1]!]: {name: 'Second App', notes: 'Second repo', addedAt: new Date().toISOString(), context: {checked: false, selected: [], known: []}}} : undefined, ...options}));
  const entry = process.env.KAPYGIT_TEST_ENTRY || fileURLToPath(new URL('../src/cli.ts', import.meta.url));
  const child = spawn(process.execPath, [entry, '--no-color', '--config', config, ...(launch.args || []), ...(repoCount > 1 || launch.paths === false ? [] : roots)], {cwd: launch.cwd?.(directory, roots) || directory, env: {...process.env, ...env, KAPYGIT_TEST_DRIVER: '1', KAPYGIT_TEST_COLS: String(cols), KAPYGIT_TEST_ROWS: String(rows)}, stdio: ['pipe', 'pipe', 'pipe']});
  let pending = '', transcript = '', stderr = '', exited = false;
  const frames: Frame[] = [], listeners = new Set<() => void>();
  child.stderr.on('data', chunk => { stderr += String(chunk); });
  child.stdout.on('data', chunk => {
    transcript = (transcript + String(chunk)).slice(-2_000_000);
    pending += String(chunk);
    for (;;) {
      const index = pending.indexOf('\n'); if (index < 0) break;
      const line = pending.slice(0, index); pending = pending.slice(index + 1);
      try { const frame = JSON.parse(line) as Frame; if (frame.type === 'frame') frames.push(frame); } catch { /* startup diagnostics */ }
    }
    listeners.forEach(listener => listener());
  });
  const exit = new Promise<number | null>(resolve => child.on('exit', code => { exited = true; resolve(code); listeners.forEach(listener => listener()); }));
  t.after(async () => { if (!exited) child.stdin.write('\x03'); await Promise.race([exit, new Promise(resolve => setTimeout(resolve, 3000))]); if (!exited) child.kill(); await exit; await rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); });
  async function wait(predicate: (frame: Frame) => boolean, start = 0): Promise<Frame> {
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => { listeners.delete(check); reject(new Error(`TUI timeout: ${stderr}\n${JSON.stringify(frames.at(-1))}`)); }, 12_000);
      const check = () => {
        const found = frames.slice(start).find(frame => !frame.busy && predicate(frame));
        if (found) { clearTimeout(timeout); listeners.delete(check); resolve(found); }
        else if (exited) { clearTimeout(timeout); listeners.delete(check); reject(new Error(`TUI exited: ${stderr}`)); }
      };
      listeners.add(check); check();
    });
  }
  await wait(frame => frame.view === (launch.view || 'workspace'));
  const waitText = (text: string): Promise<void> => new Promise((resolve, reject) => {
    const timer = setTimeout(() => { listeners.delete(check); reject(new Error('Missing terminal text: ' + text)); }, 12_000);
    const check = () => { if (transcript.includes(text)) { clearTimeout(timer); listeners.delete(check); resolve(); } };
    listeners.add(check); check();
  });
  return {root, roots, directory, config, frames, exit, waitText, raw: (keys: string) => child.stdin.write(keys), send: async (keys: string, predicate: (frame: Frame) => boolean) => { const start = frames.length; child.stdin.write(keys); return wait(predicate, start); }, quit: () => child.stdin.write('\x03')};
}

test('headless real TUI shares mouse/keyboard actions, cancels previews and stages/commits exactly once', async t => {
  const app = await driver(t);
  const branch = await app.send('2', frame => frame.view === 'graph');
  assert(branch.lines.some(line => line.includes('2 Branch')));
  assert(!branch.lines.some(line => line.includes('2 Graph')));
  await app.send('z', frame => frame.view === 'inspect' && frame.lines.some(line => line.includes('WORKING TREE')));
  await app.send('s', frame => !!frame.confirm);
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'inspect');
  assert.equal(await git(app.root, ['diff', '--cached', '--name-only']), '');
  await app.send('s', frame => !!frame.confirm);
  await app.send('yy', frame => frame.view === 'inspect' && !frame.confirm);
  assert.equal(await git(app.root, ['diff', '--cached', '--name-only']), 'a.txt');
  await app.send('c', frame => frame.prompt === 'tool-value');
  await app.send('E2E selected commit\r', frame => !!frame.confirm);
  await app.send('yy', frame => frame.view === 'inspect' && !frame.confirm);
  assert.equal(await git(app.root, ['log', '-1', '--format=%s']), 'E2E selected commit');
  await app.send('\x1b', frame => frame.view === 'graph');
  await app.send('\x10', frame => frame.view === 'menu');
  await app.send('tags.list', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('Danh sách tag')));
  await app.send('\r', frame => frame.view === 'inspect' && frame.lines.some(line => line.includes('TAGS')));
  app.quit(); assert.equal(await app.exit, 0);
  const log = await readFile(path.join(app.directory, 'config.logs', 'activity.jsonl'), 'utf8');
  assert.equal(log.split('\n').filter(line => line.includes('"action":"git.stage"')).length, 1);
  assert.equal(log.split('\n').filter(line => line.includes('"action":"git.commit"')).length, 1);
});

test('switching to Logs while a Graph read is running drops stale navigation and compact layout fits', async t => {
  const app = await driver(t, 74, 26);
  const logs = await app.send('23', frame => frame.view === 'logs');
  assert(logs.lines.length <= 25);
  const graph = await app.send('2', frame => frame.view === 'graph');
  assert(graph.lines.length <= 25);
  // Detail pages give the activity rows to the graph; the status line carries the newest entry.
  assert(!graph.lines.some(line => line.includes('ACTIVITY')));
  assert(graph.lines.some(line => line.includes('Sẵn sàng') && line.includes('│')));
  assert(!graph.lines.some(line => /\b1\s+workspace\b/.test(line)));
  const worker = await app.send('4', frame => frame.view === 'workers');
  assert(worker.lines.length <= 25);
  app.quit(); assert.equal(await app.exit, 0);
});

test('Branch buttons stage and commit HEAD, cancel pull, push a branch and return to the graph with logs', async t => {
  const app = await driver(t);
  const remote = path.join(app.directory, 'remote.git');
  await git(app.directory, ['init', '--bare', remote]);
  await git(app.root, ['remote', 'add', 'origin', remote]); await git(app.root, ['push', '-u', 'origin', 'dev']);
  const branch = await app.send('2', frame => frame.view === 'graph');
  await app.send(click(branch, 'Commit / Stage HEAD'), frame => frame.view === 'inspect');
  await app.send('s', frame => !!frame.confirm);
  await app.send('y', frame => frame.view === 'inspect' && !frame.confirm);
  await app.send('c', frame => frame.prompt === 'tool-value');
  await app.send('Commit from Branch\r', frame => !!frame.confirm);
  await app.send('y', frame => frame.view === 'inspect' && !frame.confirm);
  await app.send('\x1b', frame => frame.view === 'graph');
  const selected = await app.send('j', frame => frame.view === 'graph' && frame.lines.some(line => line.includes('↑1')));
  await app.send(click(selected, 'Pull branch'), frame => !!frame.confirm && frame.lines.some(line => line.includes('PULL BRANCH')));
  await app.send('\x1b', frame => frame.view === 'graph');
  await app.send('I', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('chọn remote')));
  await app.send('\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH BRANCH')));
  await app.send('\x1b[27u', frame => frame.view === 'menu');
  await app.send('\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH BRANCH')));
  await app.send('yy', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(remote, ['rev-parse', 'refs/heads/dev']), await git(app.root, ['rev-parse', 'HEAD']));
  await app.send('f', frame => !!frame.confirm);
  await app.send('y', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['log', '-1', '--format=%s']), 'Commit from Branch');
  app.quit(); assert.equal(await app.exit, 0);
  const log = await readFile(path.join(app.directory, 'config.logs', 'activity.jsonl'), 'utf8');
  assert.equal(log.split('\n').filter(line => line.includes('"action":"branch.push"')).length, 1);
  assert.equal(log.split('\n').filter(line => line.includes('"action":"branch.pull"')).length, 1);
});

test('working tree command palette explains protection using the current branch outside Graph', async t => {
  const app = await driver(t);
  await git(app.root, ['switch', 'main']);
  await app.send('z', frame => frame.view === 'inspect');
  await app.send('\x10', frame => frame.view === 'menu');
  const menu = await app.send('tools.stage', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('Branch hiện tại được bảo vệ')));
  assert(menu.lines.some(line => line.includes('chỉ xem hoặc pull')));
  await app.send('\r', frame => frame.view === 'dialog');
  assert.equal(await git(app.root, ['diff', '--cached', '--name-only']), '');
  app.quit(); assert.equal(await app.exit, 0);
});

test('external editor failure restores terminal input and the working tree context', async t => {
  const app = await driver(t, 110, 36, {KAPYGIT_EDITOR: process.execPath});
  // Node is a deterministic stand-in for an editor; no desktop application opens.
  await writeFile(path.join(app.root, 'a.txt'), 'process.exit(7);\n');
  await app.send('z', frame => frame.view === 'inspect');
  const error = await app.send('e', frame => frame.view === 'dialog');
  assert(error.lines.some(line => line.includes('thoát với mã 7')));
  await app.send('\x1b', frame => frame.view === 'inspect');
  const selected = await app.send(' ', frame => frame.lines.some(line => line.includes('1 chọn')));
  assert(selected.lines.some(line => line.includes('WORKING TREE')));
  assert.equal(await git(app.root, ['diff', '--cached', '--name-only']), '');
  app.quit(); assert.equal(await app.exit, 0);
});

test('new branch dialogs validate inline, edit the field and isolate background clicks before confirmation', async t => {
  const app = await driver(t, 74, 26);
  await app.send('2', frame => frame.view === 'graph');
  const form = await app.send('b', frame => frame.prompt === 'branch-name');
  assert.equal(form.dialog?.kind, 'input');
  assert(form.lines.some(line => line.includes('Thêm branch mới')));
  assert(form.dialog && form.dialog.x > 0 && form.dialog.y + form.dialog.height <= 25);
  await app.send('\x1b[<0;3;2M\t', frame => frame.prompt === 'branch-name' && frame.dialog?.focus === 1);
  await app.send('\r', frame => frame.prompt === 'branch-name' && frame.lines.some(line => line.includes('Vui lòng nhập tên branch')));
  const confirmation = await app.send('feature/dialoX\x1b[D\x1b[3~g\r', frame => !!frame.confirm);
  assert(confirmation.lines.some(line => line.includes('feature/dialog')));
  assert.equal(confirmation.dialog?.focus, 2);
  await app.send('\r', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['branch', '--list', 'feature/dialog']), '');
  const again = await app.send('b', frame => frame.prompt === 'branch-name');
  await app.send(click(again, 'Esc · Hủy'), frame => frame.view === 'graph' && !frame.prompt);
  await app.send('b', frame => frame.prompt === 'branch-name');
  const ready = await app.send('feature/dialog\r', frame => !!frame.confirm);
  await app.send(click(ready, 'y · Tạo'), frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['rev-parse', 'refs/heads/feature/dialog']), await git(app.root, ['rev-parse', 'HEAD']));
  assert.equal(await git(app.root, ['branch', '--show-current']), 'dev');
  app.quit(); assert.equal(await app.exit, 0);
});

test('merge-all shows a scrollable confirmation dialog and does not merge until explicitly accepted', async t => {
  const app = await driver(t);
  await git(app.root, ['restore', 'a.txt']);
  await git(app.root, ['switch', '-c', 'feature/dialog-merge']);
  await writeFile(path.join(app.root, 'feature.txt'), 'Merge dialog fixture\n');
  await git(app.root, ['add', 'feature.txt']); await git(app.root, ['commit', '-m', 'Feature dialog']);
  const feature = await git(app.root, ['rev-parse', 'HEAD']);
  await git(app.root, ['switch', 'dev']); const before = await git(app.root, ['rev-parse', 'HEAD']);
  await app.send('r', frame => frame.view === 'workspace');
  const preview = await app.send('B', frame => !!frame.confirm);
  assert.equal(preview.dialog?.kind, 'confirm');
  assert(preview.lines.some(line => line.includes('feature/dialog-merge')));
  assert(preview.lines.some(line => line.includes('→ dev')));
  assert.equal(await git(app.root, ['rev-parse', 'HEAD']), before);
  await app.send(click(preview, 'Esc · Hủy'), frame => frame.view === 'workspace' && !frame.confirm);
  assert.equal(await git(app.root, ['rev-parse', 'HEAD']), before);
  const ready = await app.send('B', frame => !!frame.confirm);
  await app.send(click(ready, 'y · Merge'), frame => !frame.confirm && frame.lines.some(line => line.includes('Merge hoàn tất')));
  assert.equal(await git(app.root, ['rev-parse', 'HEAD']), feature);
  assert.equal(await git(app.root, ['rev-parse', 'refs/heads/main']), before);
  app.quit(); assert.equal(await app.exit, 0);
});

test('invalid repository input retains its value in the dialog and right-click cancels it', async t => {
  const app = await driver(t);
  await app.send('a', frame => frame.prompt === 'add');
  const invalid = path.join(app.directory, 'missing repo');
  const error = await app.send(invalid + '\r', frame => frame.prompt === 'add' && frame.lines.some(line => line.includes('! ')));
  assert.equal(error.dialog?.kind, 'input');
  assert(error.lines.some(line => line.includes('missing repo')));
  await app.send('\x1b[<2;1;1M', frame => frame.view === 'workspace' && !frame.prompt);
  app.quit(); assert.equal(await app.exit, 0);
});

test('open-folder is available in menus and Branch, and reports a removed repository without launching a desktop app', async t => {
  const app = await driver(t, 110, 36, {}, {'repo.openFolder': '!'});
  const menu = await app.send('o', frame => frame.view === 'menu');
  assert(menu.lines.some(line => line.includes('Mở thư mục repo') && line.includes('!')));
  await app.send('\x1b', frame => frame.view === 'workspace');
  await app.send('2', frame => frame.view === 'graph');
  await app.send('\x10', frame => frame.view === 'menu');
  const command = await app.send('repo.openFolder', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('Mở thư mục repo')));
  assert(command.lines.some(line => line.includes('Mở thư mục repo')));
  await app.send('\x1b', frame => frame.view === 'graph');
  assert.equal(path.dirname(app.root), app.directory);
  await rm(app.root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
  const error = await app.send('!', frame => frame.view === 'dialog');
  assert(error.lines.some(line => line.includes('Đã dừng')));
  await app.send('\x1b', frame => frame.view === 'graph');
  await app.send('1', frame => frame.view === 'workspace');
  await app.send('o', frame => frame.view === 'menu');
  await app.send('\x1b[B'.repeat(5) + '\r', frame => frame.view === 'dialog');
  app.quit(); assert.equal(await app.exit, 0);
});

test('Branch switches through the Workspace repo list, preserves per-repo state and retains the old repo on failure', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2), second = app.roots[1]!;
  const head = await git(second, ['rev-parse', 'HEAD']);
  const first = await app.send('2', frame => frame.view === 'graph');
  assert(first.lines.some(line => line.includes('REPO 1/2')));
  const local = await app.send('v', frame => frame.lines.some(line => line.includes('loại: LOCAL')));
  const picker = await app.send(click(local, 'chọn repo'), frame => frame.view === 'menu');
  assert(picker.lines.some(line => line.includes('Second App')));
  const filtered = await app.send('second', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('1/1 mục')));
  await app.send(click(filtered, 'Enter · Chọn'), frame => frame.view === 'graph' && frame.lines.some(line => line.includes('REPO 2/2')));
  const previous = await app.send('[', frame => frame.view === 'graph' && frame.lines.some(line => line.includes('REPO 1/2')));
  assert(previous.lines.some(line => line.includes('loại: LOCAL')));
  const again = await app.send(']', frame => frame.view === 'graph' && frame.lines.some(line => line.includes('REPO 2/2')));
  assert(again.lines.some(line => line.includes('Second repository')));
  assert(again.lines.some(line => line.includes('topic/second')));
  assert.equal(path.dirname(app.root), app.directory);
  await rm(app.root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
  await app.send('e', frame => frame.view === 'menu');
  await app.send('repo with spaces', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('1/1 mục')));
  await app.send('\r', frame => frame.view === 'dialog');
  const retained = await app.send('\x1b', frame => frame.view === 'graph');
  assert(retained.lines.some(line => line.includes('REPO 2/2')));
  assert.equal(await git(second, ['rev-parse', 'HEAD']), head);
  assert.equal(await git(second, ['branch', '--show-current']), 'dev');
  app.quit(); assert.equal(await app.exit, 0);
  const saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.activeRepo, second); assert.equal(saved.metadata[second].context.checked, false);
});

test('Linux CLI opens a shell in the repo and restores the TUI after exit', async t => {
  if (process.platform !== 'linux') { t.skip('Linux terminal integration'); return; }
  const app = await driver(t, 110, 36, {KAPYGIT_FOLDER_MODE: 'shell', SHELL: '/bin/sh'});
  app.raw('O'); await app.waitText('Gõ exit hoặc Ctrl+D');
  await app.send("printf 'shell-pwd:'; pwd\nexit\n", frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('Đã quay lại TUI từ shell')));
  await app.waitText('shell-pwd:' + app.root);
  await app.send('2', frame => frame.view === 'graph');
  assert.equal(await readFile(path.join(app.root, 'a.txt'), 'utf8'), 'changed\n');
  app.quit(); assert.equal(await app.exit, 0);
});

test('starting inside a Git folder opens it in Branch and adds it to the workspace unchecked for batch merge', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 1, {}, {paths: false, cwd: (_, roots) => roots[0]!, view: 'graph'});
  const opened = app.frames.findLast(frame => frame.view === 'graph')!;
  assert(opened.lines.some(line => line.includes('REPO 1/1') && line.includes('repo with spaces')));
  assert(opened.lines.some(line => line.includes('Đã thêm repo with spaces vào workspace')));
  await app.send('1', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('0/1 repo đã chọn')));
  app.quit(); assert.equal(await app.exit, 0);
  const saved = JSON.parse(await readFile(app.config, 'utf8')), root = await promisify(realpathNative)(app.root);
  assert.deepEqual(saved.repos, [root]);
  assert.equal(saved.metadata[root].context.checked, false);
  assert.equal(saved.activeRepo, root);
});

test('starting in a subfolder of a known repo opens it in Branch and keeps its checked state; --workspace stays on Workspace', async t => {
  const config = (roots: string[]) => ({version: 1, repos: roots, activeRepo: roots[0], target: 'dev'});
  const known = await driver(t, 110, 36, {}, undefined, 2, {}, {cwd: (_, roots) => roots[1]!, view: 'graph', config});
  assert(known.frames.findLast(frame => frame.view === 'graph')!.lines.some(line => line.includes('REPO 2/2')));
  await known.send('1', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('2/2 repo đã chọn')));
  known.quit(); assert.equal(await known.exit, 0);
  assert.equal(JSON.parse(await readFile(known.config, 'utf8')).repos.length, 2);
  const plain = await driver(t, 110, 36, {}, undefined, 1, {}, {paths: false, args: ['--workspace'], cwd: (_, roots) => roots[0]!});
  plain.quit(); assert.equal(await plain.exit, 0);
  assert.deepEqual(JSON.parse(await readFile(plain.config, 'utf8').catch(() => '{"repos":[]}')).repos, []);
});

test('two sessions sharing a configuration keep the repo the other session added', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2, {}, {config: roots => ({version: 1, repos: [roots[0]], activeRepo: roots[0], target: 'dev'})});
  const second = app.roots[1]!, entry = process.env.KAPYGIT_TEST_ENTRY || fileURLToPath(new URL('../src/cli.ts', import.meta.url));
  // Another session started inside the second repo adds it to the shared configuration.
  const other = spawn(process.execPath, [entry, '--no-color', '--config', app.config], {cwd: second, env: {...process.env, KAPYGIT_TEST_DRIVER: '1', KAPYGIT_TEST_COLS: '110', KAPYGIT_TEST_ROWS: '36'}, stdio: ['pipe', 'pipe', 'pipe']});
  let output = '';
  other.stdout.on('data', chunk => { output += String(chunk); });
  const otherExit = new Promise(resolve => other.on('exit', resolve));
  t.after(() => { other.kill(); });
  const deadline = Date.now() + 12_000;
  while (!output.includes('vào workspace')) { assert(Date.now() < deadline, 'second session did not start'); await new Promise(resolve => setTimeout(resolve, 50)); }
  other.stdin.write('\x03'); await otherExit;
  // This session saves (repo filter) and then shows the other session's repo instead of dropping it.
  await app.send('V', frame => frame.lines.some(line => line.includes('cần chú ý')));
  let saved = JSON.parse(await readFile(app.config, 'utf8'));
  for (let tries = 0; saved.repoFilter !== 'attention' && tries < 100; tries++) { await new Promise(resolve => setTimeout(resolve, 50)); saved = JSON.parse(await readFile(app.config, 'utf8')); }
  assert.equal(saved.repos.length, 2); assert.equal(saved.repoFilter, 'attention');
  assert.equal(saved.metadata[saved.repos[1]].context.checked, false);
  await app.send('V', frame => frame.lines.some(line => line.includes('/2 repo đã chọn')));
  app.quit(); assert.equal(await app.exit, 0);
  assert.equal(JSON.parse(await readFile(app.config, 'utf8')).repos.length, 2);
});

test('Merge all skips a repo added by starting in its folder until it is checked, and the preview says the repo returns to its branch', async t => {
  const setup = async (roots: string[]) => {
    await git(roots[0]!, ['add', '.']); await git(roots[0]!, ['commit', '-m', 'Base change']);
    await git(roots[0]!, ['switch', '-c', 'feature/x']); await writeFile(path.join(roots[0]!, 'x.txt'), 'x\n');
    await git(roots[0]!, ['add', '.']); await git(roots[0]!, ['commit', '-m', 'Feature x']); await git(roots[0]!, ['switch', 'dev']);
  };
  const app = await driver(t, 110, 36, {}, undefined, 2, {}, {setup, cwd: (_, roots) => roots[1]!, view: 'graph', config: roots => ({version: 1, repos: [roots[0]], activeRepo: roots[0], target: 'dev'})});
  await app.send('1', frame => frame.view === 'workspace');
  const preview = await app.send('B', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('Bỏ qua 1 repo mới thêm')));
  assert(preview.lines.some(line => line.includes('MERGE 1 REPO')));
  assert(preview.lines.some(line => line.includes('quay lại nhánh đang làm')));
  await app.send('\x1b', frame => frame.view === 'workspace');
  let saved = JSON.parse(await readFile(app.config, 'utf8'));
  const added = saved.repos[1];
  assert.equal(saved.metadata[added].mergeAll, false);
  await app.send('\x1b[B', frame => frame.selection.repo === 1);
  await app.send(' ', frame => frame.lines.some(line => line.includes('2/2 repo đã chọn')));
  for (let tries = 0; saved.metadata[added].mergeAll === false && tries < 100; tries++) { await new Promise(resolve => setTimeout(resolve, 50)); saved = JSON.parse(await readFile(app.config, 'utf8')); }
  assert.equal(saved.metadata[added].mergeAll, undefined);
  app.quit(); assert.equal(await app.exit, 0);
});

test('e sets a group after the name and notes, and V then filters the list to that group', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  await app.send('e', frame => frame.prompt !== undefined && frame.lines.some(line => line.includes('Tên hiển thị')));
  await app.send('\r', frame => frame.lines.some(line => line.includes('Ghi chú')));
  await app.send('\r', frame => frame.lines.some(line => line.includes('Nhóm (trống')));
  await app.send('backend\r', frame => frame.view === 'workspace' && !frame.prompt && frame.lines.some(line => line.includes('nhóm backend')));
  let saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.metadata[saved.repos[0]].group, 'backend');
  // all → attention → changes → errors → group backend
  let frame = await app.send('V', item => item.lines.some(line => line.includes('cần chú ý')));
  for (const filter of ['có thay đổi', 'lỗi / offline', 'nhóm backend']) frame = await app.send('V', item => item.lines.some(line => line.includes(`REPOSITORIES · ${filter}`)));
  assert(frame.lines.some(line => line.includes('nhóm backend 1/2')));
  for (let tries = 0; saved.repoFilter !== 'group:backend' && tries < 100; tries++) { await new Promise(resolve => setTimeout(resolve, 50)); saved = JSON.parse(await readFile(app.config, 'utf8')); }
  assert.equal(saved.repoFilter, 'group:backend');
  await app.send('V', item => item.lines.some(line => line.includes('REPOSITORIES') && !line.includes('REPOSITORIES ·')));
  app.quit(); assert.equal(await app.exit, 0);
});

test('moving the cursor while the configuration is being saved keeps the new selection', async t => {
  // Saves take 300 ms here, as on a slow disk: V starts one, then the cursor moves before it ends.
  const app = await driver(t, 110, 36, {KAPYGIT_TEST_SAVE_DELAY_MS: '300'}, undefined, 2);
  await new Promise(resolve => setTimeout(resolve, 700));
  await app.send('V', frame => frame.lines.some(line => line.includes('REPOSITORIES · cần chú ý')));
  await new Promise(resolve => setTimeout(resolve, 80));
  await app.send('VVVj', frame => frame.selection.repo === 1 && frame.lines.some(line => line.includes('REPOSITORIES') && !line.includes('REPOSITORIES ·')));
  await new Promise(resolve => setTimeout(resolve, 1800));
  assert.equal(app.frames.at(-1)!.selection.repo, 1);
  const details = await app.send('i', frame => frame.view === 'dialog');
  assert(details.lines.some(line => line.includes('REPO · Second App')));
  app.quit(); assert.equal(await app.exit, 0);
});

test('E renames the display name from Workspace and Branch and an empty name restores the folder name', async t => {
  const app = await driver(t);
  const prompt = await app.send('E', frame => frame.prompt !== undefined && frame.lines.some(line => line.includes('Tên hiển thị (trống = repo with spaces)')));
  assert(prompt.lines.some(line => line.includes('repo with spaces')));
  await app.send('\x15Kho API\r', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('Đã đổi tên hiển thị thành Kho API')));
  let saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.metadata[saved.repos[0]].name, 'Kho API');
  await app.send('2', frame => frame.view === 'graph' && frame.lines.some(line => line.includes('GIT GRAPH · Kho API')));
  await app.send('E', frame => frame.prompt !== undefined);
  await app.send('\x15\r', frame => frame.view === 'graph' && frame.lines.some(line => line.includes('GIT GRAPH · repo with spaces')));
  saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.metadata[saved.repos[0]].name, 'repo with spaces');
  app.quit(); assert.equal(await app.exit, 0);
});

test('Branch y copies the selected branch or commit and refuses the All branches row without calling the clipboard', async t => {
  if (process.platform !== 'linux') { t.skip('fake xclip on PATH'); return; }
  const tools = await mkdtemp(path.join(tmpdir(), 'kapygit clipboard-')), bin = path.join(tools, 'bin'), log = path.join(tools, 'clipboard.log');
  t.after(() => rm(tools, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await mkdir(bin); await writeFile(path.join(bin, 'xclip'), `#!/bin/sh\ncat >> '${log}'\necho >> '${log}'\n`); await chmod(path.join(bin, 'xclip'), 0o755);
  const app = await driver(t, 110, 36, {PATH: `${bin}${path.delimiter}${process.env.PATH}`, WAYLAND_DISPLAY: ''});
  await app.send('2', frame => frame.view === 'graph');
  const all = await app.send('\x1b[H', frame => frame.view === 'graph' && frame.selection.graphBranch === 0);
  assert(all.lines.some(line => line.includes('Tất cả branch')));
  await app.send('y', frame => frame.lines.some(line => line.includes('Chọn một branch để sao chép tên.')));
  await app.send('\x1b[B', frame => frame.selection.graphBranch === 1);
  const copied = await app.send('y', frame => !frame.busy && frame.lines.some(line => line.includes('vào clipboard')));
  const name = /Đã sao chép (\S+) vào clipboard/.exec(copied.lines.join('\n'))?.[1];
  assert(name && ['dev', 'main'].includes(name));
  await app.send('\t', frame => frame.selection.graphFocus === 1);
  await app.send('y', frame => !frame.busy && frame.lines.some(line => /Đã sao chép [0-9a-f]{40} vào clipboard/.test(line)));
  const sha = await git(app.root, ['rev-parse', 'HEAD']);
  assert.equal(await readFile(log, 'utf8'), `${name}\n${sha}\n`);
  app.quit(); assert.equal(await app.exit, 0);
});

test('terminal folder mode returns to the selected repo and restores keyboard input after the child exits', async t => {
  const app = await driver(t, 110, 36, {KAPYGIT_FOLDER_MODE: 'shell', SHELL: process.execPath});
  app.raw('O'); await app.waitText('Gõ exit hoặc Ctrl+D');
  const returned = await app.send('require("node:fs").writeFileSync("shell-created.txt","created");console.log("shell-folder:"+process.cwd());process.exit(0)\n', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('Đã quay lại TUI từ shell')));
  await app.waitText('shell-folder:' + await promisify(realpathNative)(app.root));
  assert(returned.lines.some(line => line.includes('2 thay đổi')));
  await app.send('2', frame => frame.view === 'graph');
  app.quit(); assert.equal(await app.exit, 0);
});

test('Workspace arrow protocols select repositories and branches with stable focus and list boundaries', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  await git(app.roots[1]!, ['branch', 'feature/arrows']);
  await app.send('r', frame => frame.view === 'workspace');
  await app.send('\x1b[B', frame => frame.selection.repo === 1);
  await app.send('\x1bOB\x1bOB', frame => frame.selection.repo === 1);
  await app.send('\x1b[57352u', frame => frame.selection.repo === 0);
  await app.send('\x1b[40;80;0;1;0;1_', frame => frame.selection.repo === 1);
  await app.send('\x1b[C\x1b[C', frame => frame.selection.pane === 1);
  await app.send('\x1b[B', frame => frame.selection.branch === 1 && frame.selection.repo === 1);
  await app.send('\x1b[1;1:2A', frame => frame.selection.branch === 0);
  await app.send('\x1b[D\x1b[D', frame => frame.selection.pane === 0);
  await app.send('\x1b[H', frame => frame.selection.repo === 0);
  await app.send('\x1b[6~', frame => frame.selection.repo === 1);
  app.quit(); assert.equal(await app.exit, 0);
});

test('extended arrows never activate numbered tabs across Branch, Logs, Workers, Settings and dialogs', async t => {
  const app = await driver(t);
  await app.send('2', frame => frame.view === 'graph');
  await app.send('\x1b[57353u', frame => frame.view === 'graph' && frame.selection.graphBranch === 1);
  await app.send('\x1b[57351u', frame => frame.view === 'graph' && frame.selection.horizontal === 6);
  await app.send('\x1b[57350u', frame => frame.view === 'graph' && frame.selection.horizontal === 0);
  await app.send('\t', frame => frame.view === 'graph' && frame.selection.graphFocus === 1);
  await app.send('\t', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  await app.send('b', frame => frame.prompt === 'branch-name');
  await app.send('feature/arow\x1b[57350u\x1b[57350u\x1b[114u\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('feature/arrow')));
  await app.send('\x1b[57351u\x1b[57351u\r', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['branch', '--list', 'feature/arrow']), '');
  await app.send('3', frame => frame.view === 'logs');
  await app.send('\x1b[40;80;0;1;0;1_', frame => frame.view === 'logs' && frame.selection.log === 1);
  await app.send('4', frame => frame.view === 'workers');
  await app.send('\x1b[57351u', frame => frame.view === 'workers');
  await app.send('5', frame => frame.view === 'settings');
  await app.send('\x1b[57353u', frame => frame.view === 'settings' && frame.selection.settings === 1);
  await app.send('\x1b[57352u', frame => frame.selection.settings === 0);
  await app.send('\x1b[C\x1b[C\x1b[C', frame => frame.lines.some(line => /Số worker.*4/.test(line)));
  await app.send('\x1b[D\x1b[D\x1b[D\x1b[D', frame => frame.lines.some(line => /Số worker.*1/.test(line)));
  await app.send('d\x1b[C\x1b[C\x1b[B\x1b[B', frame => frame.selection.scope === 'local' && frame.selection.identity === 1);
  await app.send('\x1b[D\x1b[D\x1b[A\x1b[A', frame => frame.selection.scope === 'global' && frame.selection.identity === 0);
  await app.send('2', frame => frame.view === 'graph');
  await app.send('\t\r', frame => frame.view === 'commit');
  await app.send('\x1b[57351u\x1b[B\t\x1b[F\x1b[H', frame => frame.view === 'commit');
  await app.send('\x7f', frame => frame.view === 'commit' && frame.selection.commitFocus === 0);
  await app.send('\x7f', frame => frame.view === 'graph');
  app.quit(); assert.equal(await app.exit, 0);
  const saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.workerCount, 1);
});

test('slow terminal input, paste and unsupported reports stay in their current screen and prompt', async t => {
  const app = await driver(t);
  await app.send('2', frame => frame.view === 'graph');
  app.raw('\x1b[1;'); await new Promise(resolve => setTimeout(resolve, 100));
  await app.send('1B', frame => frame.view === 'graph' && frame.selection.graphBranch === 1);
  await app.send('\x1b[57351;1:3u\x1b[27;5;65x\x1b[12;31R\x1b[200~1q5\x1b[201~\x1b[A', frame => frame.view === 'graph' && frame.selection.graphBranch === 0);
  await app.send('b', frame => frame.prompt === 'branch-name');
  const pasted = await app.send('\x1b[200~feature/paste\n123\r\x1b[201~', frame => frame.prompt === 'branch-name' && frame.lines.some(line => line.includes('feature/paste123')));
  assert.equal(pasted.confirm, false);
  await app.send('\x1b', frame => frame.view === 'graph' && !frame.prompt);
  await app.send('z', frame => frame.view === 'inspect');
  await app.send('\r', frame => frame.selection.inspectFocus === 1);
  await app.send('\x1b[57351u\x1b[57351u', frame => frame.view === 'inspect' && frame.selection.inspectFocus === 1);
  await app.send('\x1b[F', frame => (frame.selection.inspectOffset || 0) > 0);
  await app.send('\x1b[H', frame => frame.selection.inspectOffset === 0);
  await app.send('\x1b[57350u\x1b[57350u', frame => frame.view === 'inspect' && frame.selection.inspectFocus === 0);
  app.quit(); assert.equal(await app.exit, 0);
});

test('menu navigation honors boundaries and custom bindings work from keyboard, footer and palette', async t => {
  const app = await driver(t, 110, 36, {}, {'repo.add': ';', 'repo.info': '@'});
  const workspace = app.frames.at(-1)!;
  await app.send(click(workspace, ';  Thêm repo'), frame => frame.prompt === 'add');
  await app.send('\x1b', frame => !frame.prompt && frame.view === 'workspace');
  await app.send(';', frame => frame.prompt === 'add');
  await app.send('\x1b', frame => !frame.prompt && frame.view === 'workspace');
  await app.send('o', frame => frame.view === 'menu');
  await app.send('\t\t\x1b[F', frame => frame.selection.menu === 11 && frame.dialog?.focus === 0);
  await app.send('\x1b[5~', frame => frame.selection.menu === 3);
  await app.send('\x1b[H', frame => frame.selection.menu === 0);
  await app.send('\x1b[B\x1b[B\x1b[B\r', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('REPO ·')));
  await app.send('\x1b', frame => frame.view === 'workspace');
  await app.send('\x10', frame => frame.view === 'menu');
  await app.send('repo.info\r', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('REPO ·')));
  app.quit(); assert.equal(await app.exit, 0);
});

test('finishing merge previews and settings writes cannot pull navigation back from Logs', async t => {
  const app = await driver(t);
  await git(app.root, ['restore', 'a.txt']);
  await git(app.root, ['branch', 'feature/preview']);
  const head = await git(app.root, ['rev-parse', 'HEAD']);
  await app.send('r', frame => frame.view === 'workspace');
  const start = app.frames.length;
  await app.send('m3', frame => frame.view === 'logs');
  assert(app.frames.slice(start).filter(frame => !frame.busy).every(frame => frame.view === 'logs'));
  await app.send('5', frame => frame.view === 'settings');
  await app.send('w', frame => frame.prompt === 'worker-count');
  await app.send('\x154\r3', frame => frame.view === 'logs' && !frame.prompt);
  assert.equal(await git(app.root, ['rev-parse', 'HEAD']), head);
  app.quit(); assert.equal(await app.exit, 0);
  assert.equal(JSON.parse(await readFile(app.config, 'utf8')).workerCount, 4);
});

test('Branch Escape returns Graph focus to the branch list and never leaves the main page', async t => {
  const app = await driver(t);
  const head = await git(app.root, ['rev-parse', 'HEAD']);
  await app.send('2', frame => frame.view === 'graph');
  await app.send('j\r', frame => frame.view === 'graph' && frame.selection.graphFocus === 1 && frame.selection.graphBranch === 1);
  const branches = await app.send('\x1b', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  assert.equal(branches.selection.graphBranch, 1);
  await app.send('\x1b[27u\x1b[27u', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  await app.send('\t', frame => frame.selection.graphFocus === 1);
  const mouseBack = await app.send('\x1b[<2;6;6M', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  assert.equal(mouseBack.selection.graphBranch, 1);
  await app.send('\t\r', frame => frame.view === 'commit');
  await app.send('\x1b[27u', frame => frame.view === 'graph');
  await app.send('\x1b[27u\x1b[27u', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  await app.send('\r\x1b[27u', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  await app.send('b', frame => frame.prompt === 'branch-name');
  await app.send('feature/cancel\r', frame => !!frame.confirm);
  await app.send('\x1b[27u', frame => frame.view === 'graph' && !frame.confirm);
  assert.equal(await git(app.root, ['branch', '--list', 'feature/cancel']), '');
  assert.equal(await git(app.root, ['rev-parse', 'HEAD']), head);
  await app.send('1', frame => frame.view === 'workspace');
  app.quit(); assert.equal(await app.exit, 0);
});

test('all five main pages stay selected on Escape and right click while child dialogs still close', async t => {
  const app = await driver(t, 74, 26);
  for (const [tab, view] of [['1', 'workspace'], ['2', 'graph'], ['3', 'logs'], ['4', 'workers'], ['5', 'settings']]) {
    const page = await app.send(tab!, frame => frame.view === view);
    assert.equal(page.page, view);
    assert(!page.lines.some(line => /Esc.*(?:workspace|dashboard|quay lại)/.test(line)));
    await app.send('\x1b[27u\x1b[27u', frame => frame.view === view && !frame.dialog);
    await app.send('\x1b[<2;6;6M', frame => frame.view === view && !frame.dialog);
    await app.send('\x10', frame => frame.view === 'menu');
    await app.send('\x1b[27u', frame => frame.view === view && !frame.dialog);
    await app.send('\x1b[27u', frame => frame.view === view && !frame.dialog);
  }
  await app.send('d\x1b[B\x1b[C', frame => frame.selection.scope === 'local' && frame.selection.identity === 1);
  await app.send('\x1b[27u', frame => frame.view === 'settings' && frame.selection.scope === 'local' && frame.selection.identity === 1);
  await app.send('i', frame => frame.view === 'dialog');
  await app.send('\x1b[27u\x1b[27u', frame => frame.view === 'settings');
  await app.send('3', frame => frame.view === 'logs');
  await app.send('j', frame => frame.selection.log === 1);
  await app.send('\r', frame => frame.view === 'dialog');
  await app.send('\x1b[27u\x1b[27u', frame => frame.view === 'logs' && frame.selection.log === 1);
  await app.send('4', frame => frame.view === 'workers');
  await app.send('\r', frame => frame.view === 'dialog' && frame.page === 'workers');
  await app.send('\x1b[27u', frame => frame.view === 'workers');
  const workers = app.frames.at(-1)!;
  await app.send(click(workers, '1 Workspace'), frame => frame.view === 'workspace');
  app.quit(); assert.equal(await app.exit, 0);
});

test('detail panels and nested commit dialogs return one level and keep their original main tab', async t => {
  const app = await driver(t);
  await app.send('z', frame => frame.view === 'inspect' && frame.page === 'workspace');
  await app.send('\r', frame => frame.selection.inspectFocus === 1);
  await app.send('\x1b[27u', frame => frame.view === 'inspect' && frame.page === 'workspace' && frame.selection.inspectFocus === 0);
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  await app.send('G', frame => frame.view === 'inspect' && frame.page === 'workspace');
  await app.send('\r', frame => frame.view === 'commit' && frame.page === 'workspace');
  await app.send('i', frame => frame.view === 'dialog' && frame.page === 'workspace');
  await app.send('\x1b[27u', frame => frame.view === 'commit' && frame.page === 'workspace');
  await app.send('\t', frame => frame.selection.commitFocus === 1);
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'commit' && frame.selection.commitFocus === 0);
  await app.send('\x1b[27u', frame => frame.view === 'inspect' && frame.page === 'workspace');
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  await app.send('2', frame => frame.view === 'graph');
  await app.send('z', frame => frame.view === 'inspect' && frame.page === 'graph');
  await app.send('\r', frame => frame.selection.inspectFocus === 1);
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'inspect' && frame.page === 'graph' && frame.selection.inspectFocus === 0);
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'graph');
  await app.send('\x1b[27u', frame => frame.view === 'graph');
  app.quit(); assert.equal(await app.exit, 0);
});

test('unexpected errors close back to the main page that opened them', async t => {
  const app = await driver(t);
  await writeFile(app.config + '.presets.json', '{invalid JSON');
  await app.send('5', frame => frame.view === 'settings');
  await app.send('l', frame => frame.view === 'dialog' && frame.page === 'settings');
  await app.send('\x1b[27u', frame => frame.view === 'settings');
  await app.send('\x1b[27u', frame => frame.view === 'settings');
  await app.send('\x10', frame => frame.view === 'menu' && frame.page === 'settings');
  await app.send('\x1b[27u', frame => frame.view === 'settings');
  app.quit(); assert.equal(await app.exit, 0);
});

test('Workspace activates Repo overview and returns to the selected repo at compact and full sizes', async t => {
  for (const [cols, rows] of [[74, 26], [90, 28], [110, 36]]) await t.test(`${cols}x${rows}`, async t => {
    const app = await driver(t, cols, rows, {}, undefined, 2);
    const status = await git(app.roots[1]!, ['status', '--porcelain']);
    await app.send('j', frame => frame.selection.repo === 1);
    const overview = await app.send('\r', frame => frame.view === 'workspace' && frame.selection.pane === 2);
    assert.equal(overview.page, 'workspace');
    assert(overview.lines.some(line => line.includes('REPO OVERVIEW')));
    assert(overview.lines.length <= rows! - 1);
    await app.send(' v\x1b[B\x1b[F', frame => frame.selection.pane === 2 && frame.selection.repo === 1 && frame.selection.branch === 0);
    await app.send('\r', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('REPO · Second App')));
    await app.send('\x1b[27u', frame => frame.view === 'workspace' && frame.selection.pane === 2);
    const repoList = await app.send('\x1b[27u', frame => frame.selection.pane === 0 && frame.selection.repo === 1);
    const repoRow = repoList.lines.findIndex(line => line.includes('○  ● Second App'));
    assert(repoRow >= 0);
    const repoClick = `\x1b[<0;${repoList.lines[repoRow]!.indexOf('Second App') + 2};${repoRow + 1}M`;
    await app.send(repoClick, frame => frame.selection.pane === 0);
    await app.send(repoClick, frame => frame.selection.pane === 2);
    await app.send('\x1b[<2;6;6M', frame => frame.selection.pane === 0 && frame.selection.repo === 1);
    await app.send('\t', frame => frame.selection.pane === 2);
    await app.send('\t', frame => frame.selection.pane === 1);
    await app.send('\x1b[Z', frame => frame.selection.pane === 2);
    await app.send('\x1b[27u\x1b[C', frame => frame.selection.pane === 1);
    await app.send('\r', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('BRANCH ·')));
    await app.send('\x1b[27u', frame => frame.view === 'workspace' && frame.selection.pane === 1);
    const repos = await app.send('\x1b[27u', frame => frame.selection.pane === 0 && frame.selection.repo === 1);
    if (cols === 110) {
      await app.send(click(repos, 'REPO OVERVIEW'), frame => frame.selection.pane === 2);
      await app.send('\x1b[27u', frame => frame.selection.pane === 0);
    }
    assert.equal(await git(app.roots[1]!, ['status', '--porcelain']), status);
    app.quit(); assert.equal(await app.exit, 0);
    const saved = JSON.parse(await readFile(app.config, 'utf8'));
    assert.equal(saved.activeRepo, app.roots[1]);
    assert.equal(saved.metadata[app.roots[1]!].context.checked, false);
  });
});

test('Workers selects a job and closes its details back to the same row and main tab', async t => {
  const app = await driver(t);
  await app.send('4', frame => frame.view === 'workers');
  const selected = await app.send('j', frame => frame.selection.worker === 1);
  const job = selected.selection.workerJob;
  assert(job);
  await app.send('\r', frame => frame.view === 'dialog' && frame.page === 'workers' && frame.lines.some(line => line.includes('JOB DETAIL')));
  const returned = await app.send('\x1b[27u', frame => frame.view === 'workers' && frame.selection.workerJob === job);
  assert.equal(returned.selection.worker, 1);
  await app.send('\x1b[27u', frame => frame.view === 'workers' && frame.selection.workerJob === job);
  const row = returned.lines.findIndex(line => line.includes('› '));
  assert(row >= 0);
  const report = `\x1b[<0;8;${row + 1}M`;
  await app.send(report, frame => frame.view === 'workers' && frame.selection.workerJob === job);
  await app.send(report, frame => frame.view === 'dialog' && frame.page === 'workers');
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'workers' && frame.selection.workerJob === job);
  app.quit(); assert.equal(await app.exit, 0);
});

async function mergePushRemotes(app: Awaited<ReturnType<typeof driver>>) {
  const fixtures: {root: string; remote: string; before: string; feature: string; main: string}[] = [];
  for (const [index, root] of app.roots.entries()) {
    const remote = path.join(app.directory, `push-${index}.git`);
    await git(root, ['restore', 'a.txt']);
    if (!await git(root, ['branch', '--list', 'main'])) await git(root, ['branch', 'main']);
    await git(app.directory, ['init', '--bare', remote]);
    if (await git(root, ['remote'])) await git(root, ['remote', 'set-url', 'origin', remote]);
    else await git(root, ['remote', 'add', 'origin', remote]);
    await git(root, ['push', '-u', 'origin', 'dev', 'main']);
    const before = await git(root, ['rev-parse', 'dev']), main = await git(root, ['rev-parse', 'main']);
    await git(root, ['switch', '-c', 'feature/merge-push']);
    await writeFile(path.join(root, 'feature.txt'), `feature ${index}\n`);
    await git(root, ['add', 'feature.txt']);
    await git(root, ['-c', 'user.name=TUI Test', '-c', 'user.email=tui@example.test', '-c', 'commit.gpgsign=false', 'commit', '-m', 'Feature for merge push']);
    const feature = await git(root, ['rev-parse', 'HEAD']);
    await git(root, ['switch', 'dev']);
    fixtures.push({root, remote, before, feature, main});
  }
  await app.send('r', frame => frame.view === 'workspace');
  return fixtures;
}

test('Merge all asks to push only when enabled and explicit push cancellation keeps merged branches local', async t => {
  const app = await driver(t, 74, 26);
  const [fixture] = await mergePushRemotes(app);
  assert(fixture);
  await app.send('5', frame => frame.view === 'settings');
  const off = await app.send('j'.repeat(6), frame => frame.selection.settings === 6);
  assert(off.lines.some(line => line.includes('Hỏi push sau Merge') && line.includes('TẮT')));
  await app.send('\x1b[C', frame => frame.lines.some(line => line.includes('Hỏi push sau Merge') && line.includes('BẬT')));
  await app.send('\r', frame => frame.lines.some(line => line.includes('Hỏi push sau Merge') && line.includes('TẮT')));
  await app.send('\x1b[C', frame => frame.lines.some(line => line.includes('Hỏi push sau Merge') && line.includes('BẬT')));
  await app.send('1', frame => frame.view === 'workspace');
  await app.send('B', frame => !!frame.confirm);
  const push = await app.send('y', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH NHÁNH ĐÍCH')));
  assert(push.lines.some(line => line.includes('y · Push')));
  assert.equal(await git(fixture.root, ['rev-parse', 'dev']), fixture.feature);
  assert.equal(await git(fixture.remote, ['rev-parse', 'dev']), fixture.before);
  await app.send('\x1b[27u', frame => frame.view === 'workspace' && !frame.confirm);
  assert.equal(await git(fixture.remote, ['rev-parse', 'dev']), fixture.before);
  app.quit(); assert.equal(await app.exit, 0);
  assert.equal(JSON.parse(await readFile(app.config, 'utf8')).askPushAfterMergeAll, true);
});

test('default-off Merge all and ordinary merge with the option on never offer or perform a push', async t => {
  for (const [setting, key] of [[undefined, 'B'], [true, 'm']] as const) await t.test(`${key}:${String(setting)}`, async t => {
    const app = await driver(t, 110, 36, {}, undefined, 1, setting === undefined ? {} : {askPushAfterMergeAll: setting});
    const [fixture] = await mergePushRemotes(app); assert(fixture);
    await app.send(key, frame => !!frame.confirm);
    await app.send('y', frame => frame.view === 'dialog' && !frame.confirm && frame.lines.some(line => line.includes('Merge hoàn tất')));
    assert.equal(await git(fixture.remote, ['rev-parse', 'dev']), fixture.before);
    assert.equal(await git(fixture.root, ['rev-parse', 'dev']), fixture.feature);
    app.quit(); assert.equal(await app.exit, 0);
  });
});

test('a new branch tracking a remote is selected only with auto-select new; a new local branch always is', async t => {
  for (const setting of [undefined, true] as const) await t.test(`autoSelectNewBranches:${String(setting)}`, async t => {
    const app = await driver(t, 110, 36, {}, undefined, 1, setting === undefined ? {} : {autoSelectNewBranches: setting});
    await app.send('r', frame => frame.view === 'workspace');
    const remote = path.join(app.directory, 'late.git');
    await git(app.directory, ['init', '--bare', remote]);
    await git(app.root, ['remote', 'add', 'origin', remote]);
    await git(app.root, ['push', 'origin', 'dev:refs/heads/feature/late']);
    await git(app.root, ['fetch', 'origin']);
    // Same shape as a branch imported by sync: local branch tracking origin/<name>.
    await git(app.root, ['branch', '--track', 'feature/late', 'origin/feature/late']);
    await git(app.root, ['branch', 'feature/mine']);
    const frame = await app.send('r', frame => frame.lines.some(line => line.includes('feature/late')) && frame.lines.some(line => line.includes('feature/mine')));
    const row = (name: string) => frame.lines.find(line => line.includes(name))!;
    assert(row('feature/late').includes(setting ? '●' : '○'), row('feature/late'));
    assert(row('feature/mine').includes('●'), row('feature/mine'));
    app.quit(); assert.equal(await app.exit, 0);
  });
});

test('auto-select new and import remote toggle from Settings and persist', async t => {
  const app = await driver(t, 110, 36);
  await app.send('5', frame => frame.view === 'settings');
  const auto = await app.send('j'.repeat(7), frame => frame.selection.settings === 7);
  assert(auto.lines.some(line => line.includes('Tự chọn nhánh mới') && line.includes('TẮT')));
  await app.send('\x1b[C', frame => frame.lines.some(line => line.includes('Tự chọn nhánh mới') && line.includes('BẬT')));
  const remote = await app.send('j', frame => frame.selection.settings === 8);
  assert(remote.lines.some(line => line.includes('Tạo nhánh từ remote') && line.includes('BẬT')));
  await app.send('\r', frame => frame.lines.some(line => line.includes('Tạo nhánh từ remote') && line.includes('TẮT')));
  app.quit(); assert.equal(await app.exit, 0);
  const saved = JSON.parse(await readFile(app.config, 'utf8'));
  assert.equal(saved.autoSelectNewBranches, true);
  assert.equal(saved.importRemoteBranches, false);
});

test('accepted post-merge push sends exactly the approved targets for all repos including unchecked ones', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2, {askPushAfterMergeAll: true});
  const fixtures = await mergePushRemotes(app);
  await git(fixtures[1]!.root, ['branch', 'release/api', 'dev']);
  await git(fixtures[1]!.root, ['push', '-u', 'origin', 'release/api']);
  await app.send('j', frame => frame.selection.repo === 1);
  await app.send('t', frame => frame.prompt === 'repo-target');
  await app.send('\x15release/api\r', frame => frame.view === 'workspace' && !frame.prompt);
  await app.send('B', frame => !!frame.confirm);
  await app.send('y', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH NHÁNH ĐÍCH')));
  for (const fixture of fixtures) assert.equal(await git(fixture.remote, ['rev-parse', 'dev']), fixture.before);
  await app.send('y', frame => !frame.confirm && frame.lines.some(line => line.includes('PUSH HOÀN TẤT')));
  for (const [index, fixture] of fixtures.entries()) {
    assert.equal(await git(fixture.remote, ['rev-parse', index === 1 ? 'release/api' : 'dev']), fixture.feature);
    assert.equal(await git(fixture.remote, ['rev-parse', 'main']), fixture.main);
    assert.equal(await git(fixture.remote, ['tag', '--list']), '');
  }
  assert.equal(await git(fixtures[1]!.remote, ['rev-parse', 'dev']), fixtures[1]!.before);
  app.quit(); assert.equal(await app.exit, 0);
});

test('post-merge push revalidates every repo before sending any approved target', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2, {askPushAfterMergeAll: true});
  const fixtures = await mergePushRemotes(app);
  await app.send('B', frame => !!frame.confirm);
  await app.send('y', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH NHÁNH ĐÍCH')));
  await git(fixtures[1]!.root, ['push', 'origin', 'dev']);
  const stopped = await app.send('y', frame => !frame.confirm && frame.lines.some(line => line.includes('PUSH ĐÃ DỪNG')));
  assert(stopped.lines.some(line => line.includes('0/2 repo')));
  assert.equal(await git(fixtures[0]!.remote, ['rev-parse', 'dev']), fixtures[0]!.before);
  for (const fixture of fixtures) assert.equal(await git(fixture.root, ['rev-parse', 'dev']), fixture.feature);
  app.quit(); assert.equal(await app.exit, 0);
});

test('a failed merge never offers post-merge push even when the setting is enabled', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 1, {askPushAfterMergeAll: true});
  const [fixture] = await mergePushRemotes(app); assert(fixture);
  for (const branch of ['feature/merge-push', 'dev']) {
    await git(app.root, ['switch', branch]); await writeFile(path.join(app.root, 'a.txt'), branch + '\n');
    await git(app.root, ['add', 'a.txt']); await git(app.root, ['commit', '-m', branch]);
  }
  await app.send('r', frame => frame.view === 'workspace');
  await app.send('B', frame => !!frame.confirm);
  const start = app.frames.length;
  await app.send('y', frame => frame.view === 'dialog' && !frame.confirm && frame.lines.some(line => line.includes('Đã dừng')));
  assert(!app.frames.slice(start).some(frame => frame.confirm && frame.lines.some(line => line.includes('PUSH NHÁNH ĐÍCH'))));
  assert.equal(await git(fixture.remote, ['rev-parse', 'dev']), fixture.before);
  app.quit(); assert.equal(await app.exit, 0);
});

test('Workspace pull and push preview one selected branch, respect cancellation and protected main', async t => {
  const app = await driver(t), remote = path.join(app.directory, 'workspace-remote.git');
  await git(app.root, ['restore', 'a.txt']);
  await git(app.directory, ['init', '--bare', remote]); await git(app.root, ['remote', 'add', 'origin', remote]);
  await git(app.root, ['push', '-u', 'origin', 'dev', 'main']);
  const base = await git(remote, ['rev-parse', 'dev']);
  await writeFile(path.join(app.root, 'local.txt'), 'local\n'); await git(app.root, ['add', 'local.txt']); await git(app.root, ['commit', '-m', 'Workspace push']);
  const local = await git(app.root, ['rev-parse', 'dev']);
  await app.send('r', frame => frame.view === 'workspace');
  await app.send('P', frame => frame.view === 'menu');
  await app.send('\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH BRANCH')));
  await app.send('\x1b[27u', frame => frame.view === 'menu');
  await app.send('\r', frame => !!frame.confirm && frame.lines.some(line => line.includes('PUSH BRANCH')));
  await app.send('\x1b[27u', frame => frame.view === 'menu');
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  assert.equal(await git(remote, ['rev-parse', 'dev']), base);
  await app.send('P', frame => frame.view === 'menu'); await app.send('\r', frame => !!frame.confirm);
  await app.send('y', frame => frame.view === 'workspace');
  assert.equal(await git(remote, ['rev-parse', 'dev']), local);
  const peer = path.join(app.directory, 'peer'); await git(app.directory, ['clone', '--branch', 'dev', remote, peer]);
  await writeFile(path.join(peer, 'peer.txt'), 'peer\n'); await git(peer, ['add', 'peer.txt']);
  await git(peer, ['-c', 'user.name=Peer', '-c', 'user.email=peer@example.test', '-c', 'commit.gpgsign=false', 'commit', '-m', 'Peer update']); await git(peer, ['push', 'origin', 'dev']);
  const ahead = await git(remote, ['rev-parse', 'dev']);
  await app.send('p', frame => !!frame.confirm && frame.lines.some(line => line.includes('PULL BRANCH')));
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  assert.equal(await git(app.root, ['rev-parse', 'dev']), local);
  await app.send('p', frame => !!frame.confirm); await app.send('y', frame => frame.view === 'workspace');
  assert.equal(await git(app.root, ['rev-parse', 'dev']), ahead);
  await app.send('\x1b[C', frame => frame.selection.pane === 1);
  await app.send('P', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('không được push')));
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  await app.send('p', frame => !!frame.confirm && frame.lines.some(line => line.includes('Branch: main')));
  await app.send('y', frame => frame.view === 'workspace');
  assert.equal(await git(remote, ['rev-parse', 'main']), base);
  app.quit(); assert.equal(await app.exit, 0);
});

test('Branch commit stays available in the Git Graph pane and commits staged files through dialogs', async t => {
  const app = await driver(t);
  await app.send('2', frame => frame.view === 'graph');
  const graph = await app.send('\t', frame => frame.selection.graphFocus === 1);
  await app.send(click(graph, 'Commit / Stage HEAD'), frame => frame.view === 'inspect');
  await app.send('s', frame => !!frame.confirm); await app.send('y', frame => frame.view === 'inspect');
  await app.send('c', frame => frame.prompt === 'tool-value');
  await app.send('Commit from Git Graph\r', frame => !!frame.confirm);
  await app.send('y', frame => frame.view === 'inspect' && !frame.confirm);
  assert.equal(await git(app.root, ['log', '-1', '--format=%s']), 'Commit from Git Graph');
  await app.send('\x1b[27u', frame => frame.view === 'graph');
  app.quit(); assert.equal(await app.exit, 0);
});

test('Workspace and Branch show the same changed-file total and clear it after committing', async t => {
  const app = await driver(t);
  await git(app.root, ['mv', 'a.txt', 'renamed.txt']);
  await writeFile(path.join(app.root, 'one.txt'), 'one\n');
  await writeFile(path.join(app.root, 'hai 日本語.txt'), 'two\n');
  const workspace = await app.send('r', frame => frame.view === 'workspace');
  const repo = workspace.lines.find(line => /│\s*›/.test(line) && line.includes('repo with spaces'));
  assert(repo && /3\s*│/.test(repo));
  assert(!workspace.lines.some(line => /\[(?:OK|MOD|ERR|CACHE|\.\.\.)\]/.test(line)));
  const branch = await app.send('2', frame => frame.view === 'graph');
  assert(branch.lines.some(line => line.includes('REPO 1/1') && /\s3\s/.test(line)));
  await git(app.root, ['add', '-A']); await git(app.root, ['commit', '-m', 'Save changed files']);
  const clean = await app.send('r', frame => frame.view === 'graph');
  assert(clean.lines.some(line => line.includes('REPO 1/1') && /\s0\s/.test(line)));
  const back = await app.send('1', frame => frame.view === 'workspace');
  assert(back.lines.some(line => /│\s*›/.test(line) && line.includes('repo with spaces') && /0\s*│/.test(line)));
  app.quit(); assert.equal(await app.exit, 0);
});

test('coalesced keyboard bursts preserve navigation and a newly opened dialog owns mouse input immediately', async t => {
  const app = await driver(t);
  await app.send('2', frame => frame.view === 'graph');
  const start = app.frames.length;
  await app.send('jk'.repeat(50), frame => frame.view === 'graph' && frame.selection.graphBranch === 0);
  assert(app.frames.length - start < 10);
  await app.send('b\x1b[<0;3;2M', frame => frame.prompt === 'branch-name' && frame.page === 'graph');
  await app.send('feature/coalesced\r', frame => !!frame.confirm);
  await app.send('\x1b', frame => frame.view === 'graph' && !frame.confirm);
  await app.send('\t\x1b[<2;6;6M', frame => frame.view === 'graph' && frame.selection.graphFocus === 0);
  await app.send('\t\r', frame => frame.view === 'commit');
  await app.send('\t', frame => frame.selection.commitFocus === 1);
  await app.send('\x1b\x1b', frame => frame.view === 'graph');
  assert.equal(await git(app.root, ['branch', '--list', 'feature/coalesced']), '');
  app.quit(); assert.equal(await app.exit, 0);
});

test('a blocked terminal resumes painting the latest state after drain without blocking keyboard input', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-output-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const preload = path.join(root, 'delayed-output.mjs');
  await writeFile(preload, `import {isMainThread} from 'node:worker_threads';
if (isMainThread) {
  const write = process.stdout.write; let delayed = false;
  process.stdout.write = function(data, ...args) {
    const accepted = write.call(this, data, ...args);
    if (!delayed && typeof data === 'string' && data.startsWith('{') && data.includes('frame')) {
      delayed = true; setTimeout(() => this.emit('drain'), 80); return false;
    }
    return accepted;
  };
}
`);
  const app = await driver(t, 74, 26, {NODE_OPTIONS: '--import=' + pathToFileURL(preload).href});
  await app.send('2', frame => frame.view === 'graph');
  await app.send('b', frame => frame.prompt === 'branch-name');
  await app.send('\x1b[<2;6;6M', frame => frame.view === 'graph' && !frame.prompt);
  await app.send('1', frame => frame.view === 'workspace');
  app.quit(); assert.equal(await app.exit, 0);
});

test('read-only screens reuse Workspace status and r reads every repository exactly once', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  const start = app.frames.at(-1)!.statusReads!;
  await app.send('2', frame => frame.view === 'graph');
  await app.send('\t\r', frame => frame.view === 'commit');
  await app.send('\x1b[27u\x1b[27u', frame => frame.view === 'graph');
  const back = await app.send('1', frame => frame.view === 'workspace');
  // Only the repo shown in the Branch bar is read again; the other repo keeps its snapshot.
  assert.equal(back.statusReads! - start, 1);
  const refreshed = await app.send('r', frame => frame.view === 'workspace');
  assert.equal(refreshed.statusReads! - back.statusReads!, 2);
  app.quit(); assert.equal(await app.exit, 0);
});

test('Workspace keeps its activity feed and footer position while focus moves between panes', async t => {
  const app = await driver(t, 110, 36);
  const list = app.frames.at(-1)!, statusRow = (frame: Frame) => frame.lines.findIndex(line => line.includes('Sẵn sàng'));
  assert(list.lines.some(line => line.includes('ACTIVITY')));
  assert(!list.lines.some(line => /\b1\s+workspace\b/.test(line)));
  const branches = await app.send('\x1b[C', frame => frame.selection.pane === 1);
  assert.equal(statusRow(branches), statusRow(list));
  assert(branches.lines.some(line => line.includes('Esc') && line.includes('danh sách repo')));
  const overview = await app.send('\t', frame => frame.selection.pane === 0);
  assert.equal(statusRow(overview), statusRow(list));
  app.quit(); assert.equal(await app.exit, 0);
});

test('Merge all checks every repo before syncing any, then prepares the clean batch in parallel', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2), [first, second] = app.roots as [string, string];
  await git(first, ['branch', 'topic/remote-new']);
  const blocked = await app.send('B', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('Chưa sync repo nào')));
  assert(blocked.lines.some(line => line.includes('repo with spaces')));
  await assert.rejects(git(second, ['rev-parse', '--verify', 'refs/remotes/origin/topic/remote-new']));
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  await git(first, ['checkout', '--', 'a.txt']);
  const preview = await app.send('B', frame => !!frame.confirm && frame.lines.some(line => line.includes('topic/second')));
  assert(preview.lines.some(line => line.includes('MERGE')));
  assert.match(await git(second, ['rev-parse', '--verify', 'refs/remotes/origin/topic/remote-new']), /^[a-f0-9]{40}/);
  const head = await git(second, ['rev-parse', 'HEAD']);
  await app.send('\x1b[27u', frame => frame.view === 'workspace' && !frame.confirm);
  assert.equal(await git(second, ['rev-parse', 'HEAD']), head);
  app.quit(); assert.equal(await app.exit, 0);
});

test('English display reaches worker messages and Settings switches the language live and saves it', async t => {
  const app = await driver(t, 110, 36, {KAPYGIT_LANG: 'en'});
  const start = await app.send('c', frame => frame.view === 'workspace' && frame.lines.some(line => line.includes('Local repo, no remote configured')));
  assert(start.lines.some(line => line.includes('Ready')) && start.lines.some(line => line.includes('Add repo')));
  assert(!start.lines.some(line => line.includes('Sẵn sàng')));
  await app.send('5', frame => frame.view === 'settings' && frame.lines.some(line => line.includes('English')));
  const vietnamese = await app.send('n', frame => frame.view === 'settings' && frame.lines.some(line => line.includes('Ngôn ngữ hiển thị: Tiếng Việt')));
  // The confirmation shows in the status line; the page itself is already in Vietnamese.
  assert(vietnamese.lines.some(line => line.includes('Tự lưu cấu hình ứng dụng')));
  await app.send('1', frame => frame.view === 'workspace');
  await app.send('c', frame => frame.lines.filter(line => line.includes('Repo local, chưa cấu hình remote')).length > 0);
  app.quit(); assert.equal(await app.exit, 0);
  assert.equal(JSON.parse(await readFile(app.config, 'utf8')).language, 'vi');
});

test('repo search follows each keystroke without accents, Esc restores and n jumps to repos needing attention', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  await app.send('/', frame => frame.prompt === 'repo-search');
  // "sêcond" matches "Second App" because search ignores Vietnamese diacritics.
  await app.send('sêcond', frame => frame.prompt === 'repo-search' && frame.selection.repo === 1 && frame.lines.some(line => line.includes('1 repo khớp')));
  await app.send('\x1b[27u', frame => !frame.prompt && frame.selection.repo === 0);
  await app.send('/', frame => frame.prompt === 'repo-search');
  await app.send('zzz\r', frame => frame.prompt === 'repo-search' && frame.lines.some(line => line.includes('Không tìm thấy repository phù hợp')));
  await app.send('\x15second\r', frame => !frame.prompt && frame.selection.repo === 1);
  // The first repo has uncommitted changes and the second is ahead of origin: n/N cycle between them.
  await app.send('n', frame => frame.selection.repo === 0);
  await app.send('N', frame => frame.selection.repo === 1);
  await git(app.root, ['checkout', '--', 'a.txt']);
  await git(app.roots[1]!, ['reset', '--hard', 'origin/dev']);
  await app.send('r', frame => frame.view === 'workspace' && !frame.lines.some(line => line.includes('thay đổi')));
  await app.send('n', frame => frame.lines.some(line => line.includes('Không có repo nào cần chú ý')));
  app.quit(); assert.equal(await app.exit, 0);
});

test('V filters the repo list by state and navigation stays inside the filtered rows', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  await app.send('\x1b[B', frame => frame.selection.repo === 1);
  // The first repo has local changes and the second is ahead: both need attention.
  await app.send('V', frame => frame.lines.some(line => line.includes('REPOSITORIES · cần chú ý 2/2')));
  const changes = await app.send('V', frame => frame.lines.some(line => line.includes('REPOSITORIES · có thay đổi 1/2')));
  assert.equal(changes.selection.repo, 0);
  assert(!changes.lines.some(line => line.includes('● Second App')));
  await app.send('\x1b[B', frame => frame.selection.repo === 0);
  await app.send('V', frame => frame.lines.some(line => line.includes('Không có repo khớp bộ lọc')));
  const all = await app.send('V', frame => frame.lines.some(line => line.includes('● Second App')));
  assert(!all.lines.some(line => line.includes('REPOSITORIES ·')));
  await app.send('\x1b[B', frame => frame.selection.repo === 1);
  app.quit(); assert.equal(await app.exit, 0);
});

test('Ctrl+P lists recently run commands first and remembers them in the configuration', async t => {
  const app = await driver(t);
  await app.send('\x10', frame => frame.view === 'menu');
  await app.send('repo.info\r', frame => frame.view === 'dialog' && frame.lines.some(line => line.includes('REPO ·')));
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  const palette = await app.send('\x10', frame => frame.view === 'menu');
  // Look only inside the dialog box: the dimmed page behind it has its own › cursor.
  const box = palette.dialog!, first = palette.lines.slice(box.y, box.y + box.height).map(line => [...line].slice(box.x, box.x + box.width).join('')).find(line => line.includes('›'))!;
  assert(first.includes('↺') && first.includes('Thông tin repo'), first);
  await app.send('\x1b[27u', frame => frame.view === 'workspace');
  app.quit(); assert.equal(await app.exit, 0);
  assert.deepEqual(JSON.parse(await readFile(app.config, 'utf8')).recentCommands, ['repo.info']);
});

test('Ctrl+P finds repositories by name and the repo filter is remembered for the next start', async t => {
  const app = await driver(t, 110, 36, {}, undefined, 2);
  await app.send('\x10', frame => frame.view === 'menu');
  await app.send('second', frame => frame.view === 'menu' && frame.lines.some(line => line.includes('repo') && line.includes('Second App')));
  // Commands matching the text come first; the repo row is the last entry.
  await app.send('\x1b[F\r', frame => frame.view === 'workspace' && frame.selection.repo === 1);
  await app.send('V', frame => frame.lines.some(line => line.includes('REPOSITORIES · cần chú ý')));
  app.quit(); assert.equal(await app.exit, 0);
  assert.equal(JSON.parse(await readFile(app.config, 'utf8')).repoFilter, 'attention');
});

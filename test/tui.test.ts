import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {git} from '../src/git.ts';

interface Frame {type: string; busy: boolean; view: string; prompt?: string; confirm?: boolean; lines: string[]; dialog?: {kind: string; x: number; y: number; width: number; height: number; focus: number}}
function click(frame: Frame, text: string): string {
  const row = frame.lines.findIndex(line => line.includes(text));
  assert(row >= 0, `Missing button ${text}`);
  return `\x1b[<0;${frame.lines[row]!.indexOf(text) + 2};${row + 1}M`;
}
async function driver(t: TestContext, cols = 110, rows = 36, env: NodeJS.ProcessEnv = {}) {
  const directory = await mkdtemp(path.join(tmpdir(), 'kapygit tui-'));
  const root = path.join(directory, 'repo with spaces'), config = path.join(directory, 'config.json');
  await git(directory, ['init', '--initial-branch=dev', root]);
  for (const [key, value] of [['user.name', 'TUI Test'], ['user.email', 'tui@example.test'], ['core.autocrlf', 'false'], ['commit.gpgsign', 'false']]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'a.txt'), 'base\n'); await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Base']); await git(root, ['branch', 'main']);
  await writeFile(path.join(root, 'a.txt'), 'changed\n');
  const entry = process.env.KAPYGIT_TEST_ENTRY || fileURLToPath(new URL('../src/cli.ts', import.meta.url));
  const child = spawn(process.execPath, [entry, '--no-color', '--config', config, root], {cwd: directory, env: {...process.env, ...env, KAPYGIT_TEST_DRIVER: '1', KAPYGIT_TEST_COLS: String(cols), KAPYGIT_TEST_ROWS: String(rows)}, stdio: ['pipe', 'pipe', 'pipe']});
  let pending = '', stderr = '', exited = false;
  const frames: Frame[] = [], listeners = new Set<() => void>();
  child.stderr.on('data', chunk => { stderr += String(chunk); });
  child.stdout.on('data', chunk => {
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
  await wait(frame => frame.view === 'workspace');
  return {root, directory, config, frames, exit, send: async (keys: string, predicate: (frame: Frame) => boolean) => { const start = frames.length; child.stdin.write(keys); return wait(predicate, start); }, quit: () => child.stdin.write('\x03')};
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
  assert(graph.lines.some(line => line.includes('ACTIVITY')));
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
  await app.send(click(ready, 'y · Xác nhận'), frame => frame.view === 'graph' && !frame.confirm);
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

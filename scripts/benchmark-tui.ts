import {spawn} from 'node:child_process';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {git} from '../src/git.ts';

interface Frame {busy: boolean; view: string; prompt?: string; selection: {pane: number; graphFocus?: number}; lines: string[]}
const args = process.argv.slice(2), option = (name: string) => args[args.indexOf(name) + 1];
const entry = args.includes('--entry') ? path.resolve(option('--entry')!) : fileURLToPath(new URL('../src/cli.ts', import.meta.url));
const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-tui-bench-'));
const root = path.join(directory, 'repo'), config = path.join(directory, 'config.json');
let child: ReturnType<typeof spawn> | undefined, exited = false;
try {
  await git(directory, ['init', '--initial-branch=dev', root]);
  for (const [key, value] of [['user.name', 'Benchmark'], ['user.email', 'benchmark@example.test'], ['commit.gpgsign', 'false']]) await git(root, ['config', key!, value!]);
  await writeFile(path.join(root, 'file.txt'), 'base\n'); await git(root, ['add', '.']); await git(root, ['commit', '-m', 'Baseline']); await git(root, ['branch', 'feature/test']);
  const branchCount = args.includes('--branches') ? Math.max(1, Math.min(2000, Math.floor(Number(option('--branches'))) || 1)) : 0;
  if (branchCount) {
    const sha = await git(root, ['rev-parse', 'HEAD']);
    const input = Array.from({length: branchCount}, (_, index) => `update refs/heads/feature/${index} ${sha}\n`).join('');
    await git(root, ['update-ref', '--stdin'], 30_000, 1_000_000, 'error', {input});
  }
  child = spawn(process.execPath, [entry, '--no-color', '--config', config, root], {windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'], env: {...process.env, KAPYGIT_TEST_DRIVER: '1', KAPYGIT_TEST_COLS: '110', KAPYGIT_TEST_ROWS: '36'}});
  let pending = '', stderr = '';
  const frames: Frame[] = [], listeners = new Set<() => void>();
  child.stdout!.on('data', chunk => {
    pending += String(chunk);
    for (;;) {
      const end = pending.indexOf('\n'); if (end < 0) break;
      const line = pending.slice(0, end); pending = pending.slice(end + 1);
      try { const frame = JSON.parse(line); if (frame.type === 'frame') frames.push(frame); } catch {}
    }
    listeners.forEach(listener => listener());
  });
  child.stderr!.on('data', chunk => { stderr += String(chunk); });
  child.on('exit', () => { exited = true; listeners.forEach(listener => listener()); });
  function wait(predicate: (frame: Frame) => boolean, start = 0): Promise<void> {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { listeners.delete(check); reject(new Error('TUI benchmark timeout: ' + stderr)); }, 15000);
      const check = () => {
        if (frames.slice(start).some(frame => !frame.busy && predicate(frame))) { clearTimeout(timer); listeners.delete(check); resolve(); }
        else if (exited) { clearTimeout(timer); listeners.delete(check); reject(new Error(stderr || 'TUI exited')); }
      };
      listeners.add(check); check();
    });
  }
  async function send(keys: string, predicate: (frame: Frame) => boolean) {
    const start = frames.length, time = performance.now(); child!.stdin!.write(keys); await wait(predicate, start);
    return {ms: performance.now() - time, frames: frames.length - start};
  }
  await wait(frame => frame.view === 'workspace');
  const dialogSamples: {action: string; ms: number; frames: number}[] = [];
  if (args.includes('--dialogs')) {
    const measure = async (action: string, keys: string, predicate: (frame: Frame) => boolean) => {
      const result = await send(keys, predicate); dialogSamples.push({action, ms: Number(result.ms.toFixed(2)), frames: result.frames});
    };
    for (let sample = 0; sample < 3; sample++) {
      await measure('open-input', 'a', frame => frame.prompt === 'add');
      for (const char of 'example/repository/path') await measure('type', char, frame => frame.prompt === 'add');
      await measure('focus', '\t', frame => frame.prompt === 'add');
      await measure('close-input', '\x1b[27u', frame => frame.view === 'workspace' && !frame.prompt);
      await measure('open-menu', 'o', frame => frame.view === 'menu');
      for (let index = 0; index < 12; index++) await measure('menu-move', '\x1b[B', frame => frame.view === 'menu');
      await measure('close-menu', '\x1b[27u', frame => frame.view === 'workspace');
    }
  }
  const samples: {view: string; escapeMs: number; frames: number}[] = [];
  const navigation: {action: string; ms: number; frames: number}[] = [];
  if (args.includes('--navigation')) {
    await send('2', frame => frame.view === 'graph');
    for (let sample = 0; sample < 3; sample++) {
      for (let index = 0; index < 12; index++) {
        const result = await send(index < 6 ? '\x1b[B' : '\x1b[A', frame => frame.view === 'graph');
        navigation.push({action: 'branch-arrow', ms: Number(result.ms.toFixed(2)), frames: result.frames});
      }
      const open = await send('\x10', frame => frame.view === 'menu');
      navigation.push({action: 'branch-command-menu', ms: Number(open.ms.toFixed(2)), frames: open.frames});
      for (const char of 'branch') {
        const result = await send(char, frame => frame.view === 'menu');
        navigation.push({action: 'branch-command-search', ms: Number(result.ms.toFixed(2)), frames: result.frames});
      }
      await send('\x1b[27u', frame => frame.view === 'graph');
    }
  }
  for (const view of ['workspace', 'graph', 'logs', 'workers', 'settings']) {
    await send(String(['workspace', 'graph', 'logs', 'workers', 'settings'].indexOf(view) + 1), frame => frame.view === view);
    for (let sample = 0; sample < 3; sample++) {
      if (view === 'workspace') await send('\r', frame => frame.selection.pane === 2);
      else if (view === 'graph') await send('\t', frame => frame.selection.graphFocus === 1);
      else if (view === 'settings') await send('w', frame => frame.prompt === 'worker-count');
      else await send('\r', frame => frame.view === 'dialog');
      const result = await send('\x1b', frame => frame.view === view && !frame.prompt && (view !== 'workspace' || frame.selection.pane === 0) && (view !== 'graph' || frame.selection.graphFocus === 0));
      samples.push({view, escapeMs: Number(result.ms.toFixed(2)), frames: result.frames});
    }
  }
  const percentile = (values: number[], fraction: number) => values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * fraction))]!;
  const dialogActions = [...new Set(dialogSamples.map(sample => sample.action))].map(action => {
    const values = dialogSamples.filter(sample => sample.action === action).map(sample => sample.ms);
    return {action, count: values.length, p50: percentile(values, .5), p95: percentile(values, .95)};
  });
  let dialogRendering, nativeInputBytes;
  if (args.includes('--dialogs')) {
    process.argv.push('--color'); // Native byte/render measurements always include ANSI styles.
    const module = (name: string) => import(pathToFileURL(path.join(path.dirname(entry), name + path.extname(entry))).href);
    const {renderDialog, DialogCache} = await module('dialog-view'), {TerminalFrame} = await module('terminal-render'), {canvas, surface} = await module('screen');
    const cache = DialogCache ? new DialogCache() : undefined, terminal = new TerminalFrame();
    const background = Array.from({length: 35}, (_, index) => surface(`Repository ${index} · ` + 'workspace '.repeat(12)));
    const preview = Array.from({length: 1000}, (_, index) => `Repo ${index} → dev · ` + 'feature/branch '.repeat(12));
    const times: number[] = [], bytes: number[] = [];
    for (let index = 0; index < 50; index++) {
      const start = performance.now();
      renderDialog(background, 108, 35, {kind: 'confirm', title: 'Merge all → dev', lines: preview, offset: index, focus: 2}, undefined, undefined, cache);
      if (index) times.push(performance.now() - start);
    }
    for (let index = 0; index < 40; index++) {
      const dialog = renderDialog(background, 108, 35, {kind: 'input', title: 'New branch', value: 'feature/' + 'a'.repeat(index), focus: 0}, undefined, undefined, cache);
      const output = terminal.paint(dialog.lines, 110, 36, canvas);
      if (index) bytes.push(Buffer.byteLength(output));
    }
    dialogRendering = {lines: preview.length, count: times.length, p50: Number(percentile(times, .5).toFixed(3)), p95: Number(percentile(times, .95).toFixed(3))};
    nativeInputBytes = {color: !!canvas, count: bytes.length, p50: percentile(bytes, .5), p95: percentile(bytes, .95)};
  }
  const navigationActions = [...new Set(navigation.map(sample => sample.action))].map(action => {
    const values = navigation.filter(sample => sample.action === action).map(sample => sample.ms);
    return {action, count: values.length, p50: percentile(values, .5), p95: percentile(values, .95)};
  });
  const report = {node: process.versions.node, platform: process.platform, branchCount: branchCount + 2, samples, p50: percentile(samples.map(sample => sample.escapeMs), .5), p95: percentile(samples.map(sample => sample.escapeMs), .95), navigationActions, navigation, dialogActions, dialogSamples, dialogRendering, nativeInputBytes};
  if (args.includes('--out')) await writeFile(option('--out')!, JSON.stringify(report, null, 2) + '\n');
  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
} finally {
  if (child && !exited) {
    child.stdin!.write('\x03');
    await Promise.race([new Promise(resolve => child!.once('exit', resolve)), new Promise(resolve => setTimeout(resolve, 3000))]);
    if (!exited) child.kill();
  }
  if (!path.resolve(directory).startsWith(path.join(path.resolve(tmpdir()), 'kapygit-tui-bench-'))) throw new Error('Unexpected benchmark directory');
  await rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
}

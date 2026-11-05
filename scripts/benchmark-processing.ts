import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const args = process.argv.slice(2), option = (name: string) => args[args.indexOf(name) + 1];
const runtime = path.resolve(args.includes('--runtime') ? option('--runtime')! : 'dist');
const module = (name: string) => import(pathToFileURL(path.join(runtime, name + '.js')).href);
process.argv.push('--color');
const {git, gitMetrics, status, assertClean} = await module('git');
const {readGraph} = await module('git-graph');
const {GraphBrowser, renderGraph} = await module('graph-view');
const {LogBrowser, renderLogs} = await module('log-view');
const {Journal} = await module('journal');
const {TerminalFrame} = await module('terminal-render');
const {canvas} = await module('screen');
const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-processing-bench-'));
const percentile = (values: number[], p: number) => Number(values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * p))]!.toFixed(3));
const samples: {action: string; count: number; p50: number; p95: number; commands: number}[] = [];
async function measure(action: string, count: number, run: () => unknown) {
  await run();
  const values: number[] = [], before = gitMetrics().count;
  for (let index = 0; index < count; index++) { const start = performance.now(); await run(); values.push(performance.now() - start); }
  samples.push({action, count, p50: percentile(values, .5), p95: percentile(values, .95), commands: (gitMetrics().count - before) / count});
}
try {
  await git(directory, ['init', '--initial-branch=dev']);
  let input = '';
  for (let index = 0; index < 200; index++) {
    const message = `Benchmark ${index}`;
    input += `commit refs/heads/dev\ncommitter Benchmark <benchmark@example.test> ${1_700_000_000 + index} +0000\ndata ${Buffer.byteLength(message)}\n${message}\ndeleteall\n\n`;
  }
  await git(directory, ['fast-import', '--quiet'], 30_000, 1_000_000, 'error', {input});
  const head = await git(directory, ['rev-parse', 'HEAD']), parent = await git(directory, ['rev-parse', 'HEAD~1']);
  let refs = '';
  for (let index = 0; index < 500; index++) refs += `update refs/heads/feature/${index} ${index % 7 ? head : parent}\nupdate refs/remotes/origin/feature/${index} ${head}\n`;
  await git(directory, ['update-ref', '--stdin'], 30_000, 1_000_000, 'error', {input: refs});
  await git(directory, ['remote', 'add', 'origin', '.']);
  await measure('read-status', 7, () => status(directory));
  await measure('assert-clean', 7, () => assertClean(directory));
  let data = await readGraph(directory);
  await measure('read-graph', 7, async () => { data = await readGraph(directory); });
  const browser = new GraphBrowser(data);
  await measure('branch-navigation', 150, () => {
    browser.move(browser.branchCursor > 50 ? -1 : 1);
    // Footer/action lookup asks for the selected branch before rendering the page.
    for (let index = 0; index < 8; index++) void browser.selectedBranch;
    renderGraph(browser, 108, 19, 'Benchmark');
  });
  const native = new GraphBrowser(data), frame = new TerminalFrame(), nativeBytes: number[] = [];
  frame.paint(renderGraph(native, 108, 14, 'Benchmark'), 110, 36, canvas);
  for (let index = 0; index < 36; index++) {
    native.move(index % 12 < 6 ? 1 : -1);
    nativeBytes.push(Buffer.byteLength(frame.paint(renderGraph(native, 108, 14, 'Benchmark'), 110, 36, canvas)));
  }
  const journal = new Journal(path.join(directory, 'benchmark.jsonl'));
  journal.entries = Array.from({length: 2000}, (_, index) => ({id: String(index), session: 'benchmark', timestamp: '2026-11-05T00:00:00.000Z', level: 'info', action: 'fetch', repo: '/repo', message: `Log ${index} ` + 'feature/branch '.repeat(40)}));
  const logs = new LogBrowser(journal); logs.search('branch');
  await measure('log-navigation', 150, () => { logs.move(logs.cursor > 50 ? -1 : 1); void logs.selected; renderLogs(logs, 108, 19, () => 'Benchmark'); });
  const nativeBranchUpdate = {count: nativeBytes.length, total: nativeBytes.reduce((sum, value) => sum + value, 0), p50: percentile(nativeBytes, .5), p95: percentile(nativeBytes, .95)};
  const report = {node: process.versions.node, platform: process.platform, commits: data.commits.length, branches: data.branches.length, logs: journal.entries.length, color: true, samples, nativeBranchUpdate};
  if (args.includes('--out')) await writeFile(option('--out')!, JSON.stringify(report, null, 2) + '\n');
  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
} finally {
  if (path.dirname(path.resolve(directory)) !== path.resolve(tmpdir()) || !path.basename(directory).startsWith('kapygit-processing-bench-')) throw new Error('Unexpected benchmark directory');
  await rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
}

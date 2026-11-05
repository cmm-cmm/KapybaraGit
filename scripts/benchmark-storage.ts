import {mkdir, mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {pathToFileURL} from 'node:url';

const args = process.argv.slice(2), option = (name: string) => args[args.indexOf(name) + 1];
const runtime = path.resolve(args.includes('--runtime') ? option('--runtime')! : 'dist');
process.argv.push('--color');
const module = (name: string) => import(pathToFileURL(path.join(runtime, name + '.js')).href);
const store = await module('store'), {Journal} = await module('journal'), {git} = await module('git');
const {inspect, inspectDiff, workingItems} = await module('git-inspect'), {InspectBrowser, renderInspect} = await module('inspect-view');
const {prepareOperation} = await module('git-operations');
const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-storage-bench-'));
const samples: {action: string; count: number; p50: number; p95: number}[] = [];
const percentile = (values: number[], p: number) => Number(values.toSorted((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * p))]!.toFixed(3));
async function measure(action: string, count: number, run: () => unknown) {
  await run(); const values: number[] = [];
  for (let index = 0; index < count; index++) { const start = performance.now(); await run(); values.push(performance.now() - start); }
  samples.push({action, count, p50: percentile(values, .5), p95: percentile(values, .95)});
}
try {
  const repos = Array.from({length: 1000}, (_, index) => `/repos/app-${index}`), names = Array.from({length: 100}, (_, index) => `feature/${index}`);
  const config = {version: 1, repos, target: 'dev', metadata: Object.fromEntries(repos.map(root => [root, {name: root, notes: '', addedAt: '2026-11-05T00:00:00.000Z', context: {checked: false, selected: [], known: []}}]))};
  const context = {checked: new Set(repos), selected: new Map(repos.map(root => [root, new Set(names.slice(0, 50))])), known: new Map(repos.map(root => [root, new Set(names)])), activeRepo: repos[0]};
  const updateContext = store.updateWorkspaceContext || ((current: any, state: typeof context) => {
    let next = current;
    for (const root of current.repos) {
      const saved = {checked: state.checked.has(root), selected: [...(state.selected.get(root) || [])], known: [...(state.known.get(root) || [])]};
      if (JSON.stringify(current.metadata?.[root]?.context) !== JSON.stringify(saved)) next = store.updateRepoInfo(next, root, {context: saved});
    }
    return state.activeRepo !== next.activeRepo ? {...next, activeRepo: state.activeRepo} : next;
  });
  await measure('context-all-changed', 7, () => updateContext(config, context));
  const saved = updateContext(config, context);
  await measure('context-unchanged', 50, () => updateContext(saved, context));
  let journalIndex = 0;
  await measure('append-flush-1000-logs', 5, async () => {
    const journal = new Journal(path.join(directory, `journal-${journalIndex++}.jsonl`));
    for (let index = 0; index < 1000; index++) journal.append(`Record ${index} · feature/branch`, {action: 'benchmark'});
    await journal.flush(); if (journal.error) throw new Error(journal.error);
  });
  const logFile = path.join(directory, 'load.jsonl');
  const logData = Array.from({length: 3000}, (_, index) => JSON.stringify({id: String(index), session: 'benchmark', timestamp: '2026-11-05T00:00:00.000Z', level: 'info', action: 'benchmark', message: `Record ${index} ` + 'feature/branch '.repeat(8)})).join('\n') + '\n';
  for (const suffix of ['', '.1', '.2']) await writeFile(logFile + suffix, logData);
  await measure('load-recent-100-of-9000-logs', 7, () => new Journal(logFile, {maxEntries: 100}).load());
  const root = path.join(directory, 'repo'); await mkdir(root);
  await git(root, ['init', '--initial-branch=dev']);
  await git(root, ['-c', 'user.name=Benchmark', '-c', 'user.email=benchmark@example.test', '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'Base']);
  for (let start = 0; start < 600; start += 32) await Promise.all(Array.from({length: Math.min(32, 600 - start)}, (_, index) => writeFile(path.join(root, `file-${start + index}.txt`), 'Benchmark file\n')));
  await measure('working-items-600-files', 7, () => workingItems(root));
  await measure('preview-one-of-600-files', 7, () => inspectDiff(root, 'working', 'file-300.txt'));
  await measure('prepare-stage-one-of-600-files', 3, () => prepareOperation(root, {kind: 'stage', paths: ['file-300.txt']}));
  const sha = await git(root, ['rev-parse', 'HEAD']);
  await git(root, ['update-ref', '--stdin'], 30_000, 1_000_000, 'error', {input: Array.from({length: 300}, (_, index) => `update refs/tags/v${index} ${sha}\n`).join('')});
  await measure('inspect-300-tags', 7, () => inspect(root, 'tags'));
  const browser = new InspectBrowser({root, kind: 'working', branch: 'dev', readAt: '2026-11-05T00:00:00.000Z', items: Array.from({length: 2000}, (_, index) => ({id: String(index), label: `M src/đường-dẫn/file-${index}.ts`, lines: ['File: ' + index, 'Trạng thái: thay đổi ' + 'working tree '.repeat(30)]}))});
  await measure('render-inspector-2000-items', 100, () => { browser.move(browser.cursor > 10 ? -1 : 1); renderInspect(browser, 108, 19); });
  const report = {node: process.versions.node, platform: process.platform, repos: 1000, workingFiles: 600, inspectorItems: 2000, color: true, samples};
  if (args.includes('--out')) await writeFile(option('--out')!, JSON.stringify(report, null, 2) + '\n');
  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
} finally {
  if (path.dirname(path.resolve(directory)) !== path.resolve(tmpdir()) || !path.basename(directory).startsWith('kapygit-storage-bench-')) throw new Error('Unexpected benchmark directory');
  await rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
}

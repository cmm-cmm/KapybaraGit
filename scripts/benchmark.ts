import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {readGraph} from '../src/git-graph.ts';
import {GraphBrowser, renderGraph} from '../src/graph-view.ts';
import {WorkerPool} from '../src/pool.ts';

const root = await mkdtemp(path.join(tmpdir(), 'kapygit-benchmark-'));
const percentile = (values: number[], p: number) => values.slice().sort((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * p))]!.toFixed(2);
try {
  await git(root, ['init', '--initial-branch=dev']);
  let input = '';
  for (let i = 0; i < 200; i++) { const message = `Benchmark ${i}`; input += `commit refs/heads/dev\ncommitter Benchmark <benchmark@example.test> ${1_700_000_000 + i} +0000\ndata ${Buffer.byteLength(message)}\n${message}\ndeleteall\n\n`; }
  await git(root, ['fast-import', '--quiet'], 30_000, 1_000_000, 'error', {input});
  const sha = await git(root, ['rev-parse', 'HEAD']);
  for (let i = 0; i < 50; i++) await git(root, ['update-ref', `refs/heads/feature/${i}`, sha]);
  const reads: number[] = []; let data = await readGraph(root);
  for (let i = 0; i < 8; i++) { const started = performance.now(); data = await readGraph(root); reads.push(performance.now() - started); }
  const browser = new GraphBrowser(data), renders: number[] = [];
  for (let i = 0; i < 100; i++) { const started = performance.now(); renderGraph(browser, 108, 19, 'Benchmark'); renders.push(performance.now() - started); }
  const second = path.join(root, 'second'); await git(root, ['clone', '-c', 'core.autocrlf=false', root, second]);
  const throughput: string[] = [];
  for (const workers of [1, 2, 4]) {
    const pool = new WorkerPool({size: workers});
    try {
      const started = performance.now();
      await Promise.all([pool.submit('graph', {root}).promise, pool.submit('graph', {root: second}).promise]); await pool.whenIdle();
      throughput.push(`| ${workers} | ${(performance.now() - started).toFixed(2)} |`);
    } finally { await pool.close(); }
  }
  const markdown = `# Kapybara Git · benchmark tổng hợp\n\nĐo lúc ${new Date().toISOString()}, Node ${process.versions.node}, ${process.platform}/${process.arch}, ${await git(root, ['--version'])}.\n\nDữ liệu tổng hợp: 200 commit, 51 branch local, 2 repo; không network, không sửa repo người dùng. Đây là số đo tại máy chạy, không phải cam kết hiệu năng cho repo thực tế.\n\n| Phép đo | Số lần | p50 (ms) | p95 (ms) |\n| --- | --- | --- | --- |\n| Đọc Graph đầy đủ | 8 | ${percentile(reads, .5)} | ${percentile(reads, .95)} |\n| Render Graph 108×19 | 100 | ${percentile(renders, .5)} | ${percentile(renders, .95)} |\n\nHai job Graph khác repo, gồm thời gian khởi động worker (cold start):\n\n| Worker | Tổng thời gian (ms) |\n| --- | --- |\n${throughput.join('\n')}\n\nLặp lại: \`npm run benchmark -- --out docs/benchmark.md\`. Profiling CPU/heap dùng công cụ Node, ví dụ \`node --cpu-prof src/cli.ts --color\`; không mở máy chủ profiling.\n`;
  const outIndex = process.argv.indexOf('--out');
  if (outIndex >= 0 && process.argv[outIndex + 1]) await writeFile(process.argv[outIndex + 1]!, markdown);
  else process.stdout.write(markdown);
} finally { await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); }

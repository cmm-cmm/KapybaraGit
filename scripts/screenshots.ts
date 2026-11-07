// Regenerates docs/*.png from the real TUI: a throwaway workspace, tmux for the terminal,
// ANSI → HTML, and Chromium (Playwright) for the picture. Needs tmux and Playwright installed.
// Usage: node scripts/screenshots.ts [--out docs] [--only dashboard,graph]
import {execFileSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {mkdir, mkdtemp, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';
import {git} from '../src/git.ts';

const args = process.argv.slice(2), option = (name: string) => args.includes(name) ? args[args.indexOf(name) + 1] : undefined;
const repoRoot = fileURLToPath(new URL('..', import.meta.url));
const out = path.resolve(option('--out') || path.join(repoRoot, 'docs'));
const only = option('--only')?.split(',');
const tmux = (...command: string[]) => execFileSync('tmux', command, {encoding: 'utf8'});

interface Shot {name: string; language: 'vi' | 'en'; cols: number; rows: number; steps: {keys?: string[]; text?: string; wait?: string}[]}
const shots: Shot[] = [
  {name: 'dashboard', language: 'vi', cols: 120, rows: 40, steps: [{wait: 'online'}]},
  {name: 'dashboard-en', language: 'en', cols: 120, rows: 40, steps: [{wait: 'online'}]},
  {name: 'workspace-filter', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['V'], wait: 'cần chú ý'}]},
  {name: 'graph', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['2'], wait: 'GIT GRAPH'}]},
  {name: 'graph-en', language: 'en', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['2'], wait: 'GIT GRAPH'}]},
  {name: 'commit', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['2'], wait: 'GIT GRAPH'}, {keys: ['Tab', 'Enter'], wait: 'DIFF ·'}]},
  {name: 'logs', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['3'], wait: 'LOGS ·'}]},
  {name: 'workers', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['4'], wait: 'JOB QUEUE'}]},
  {name: 'settings', language: 'vi', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['5'], wait: 'SETTINGS'}]},
  {name: 'command-palette', language: 'en', cols: 110, rows: 32, steps: [{wait: 'online'}, {keys: ['C-p'], wait: 'FIND COMMAND'}, {text: 'merge', wait: 'FIND COMMAND · merge'}]},
];

async function fixture(directory: string) {
  const home = path.join(directory, 'home'), projects = path.join(home, 'projects'), gitconfig = path.join(directory, 'gitconfig');
  await mkdir(projects, {recursive: true});
  const env = {GIT_CONFIG_GLOBAL: gitconfig};
  await writeFile(gitconfig, '[user]\n\tname = Linh Tran\n\temail = linh@example.test\n[init]\n\tdefaultBranch = dev\n[commit]\n\tgpgsign = false\n');
  const run = (cwd: string, command: string[]) => git(cwd, command, 30_000, 1_000_000, 'error', {env});
  const repos: string[] = [];
  for (const [name, branches] of [['api', ['feature/login', 'feature/payments', 'fix/timeout']], ['web', ['feature/dashboard', 'feature/i18n']], ['mobile', ['feature/push', 'fix/crash']], ['docs', []]] as const) {
    const remote = path.join(directory, `${name}.git`), root = path.join(projects, name);
    await run(directory, ['init', '--bare', remote]); await run(directory, ['clone', remote, root]);
    for (const [index, message] of ['Initial project layout', 'Add configuration loader', 'Document local setup'].entries()) {
      await writeFile(path.join(root, `step-${index}.md`), `${message}\n`); await run(root, ['add', '.']); await run(root, ['commit', '-m', message]);
    }
    await run(root, ['push', '-u', 'origin', 'dev']); await run(root, ['branch', 'main']);
    for (const branch of branches) {
      await run(root, ['checkout', '-b', branch]);
      await writeFile(path.join(root, `${branch.replace('/', '-')}.ts`), `export const feature = '${branch}';\n`);
      await run(root, ['add', '.']); await run(root, ['commit', '-m', `Implement ${branch}`]); await run(root, ['push', '-u', 'origin', branch]);
      await run(root, ['checkout', 'dev']);
    }
    repos.push(root);
  }
  await writeFile(path.join(projects, 'web', 'notes.txt'), 'Uncommitted change\n');
  await writeFile(path.join(projects, 'mobile', 'step-0.md'), 'Edited\n');
  const metadata = Object.fromEntries(repos.map(root => [root, {name: path.basename(root), notes: {api: 'REST API · Node service', web: 'Dashboard frontend', mobile: 'iOS/Android app', docs: 'Product documentation'}[path.basename(root)] || '', addedAt: new Date().toISOString()}]));
  const config = path.join(directory, 'config.json');
  await writeFile(config, JSON.stringify({version: 1, repos, target: 'dev', activeRepo: repos[0], metadata}, null, 2));
  return {home, gitconfig, config};
}

function ansiToHtml(lines: string[]): string {
  const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  const palette = [[0, 0, 0], [205, 49, 49], [13, 188, 121], [229, 229, 16], [36, 114, 200], [188, 63, 188], [17, 168, 205], [229, 229, 229]];
  let fg = '', bg = '', bold = false;
  const color = (codes: number[], index: number): [string, number] => {
    if (codes[index + 1] === 2) return [`rgb(${codes[index + 2]},${codes[index + 3]},${codes[index + 4]})`, 4];
    if (codes[index + 1] === 5) { const n = codes[index + 2]!; const [r, g, b] = n < 8 ? palette[n]! : [n * 3, n * 3, n * 3]; return [`rgb(${r},${g},${b})`, 2]; }
    return ['', 0];
  };
  return lines.map(line => {
    let html = '';
    for (const token of line.match(/\x1b\[[0-9;]*m|[^\x1b]+/g) || []) {
      if (!token.startsWith('\x1b')) { html += `<span style="${fg ? `color:${fg};` : ''}${bg ? `background:${bg};` : ''}${bold ? 'font-weight:700;' : ''}">${escape(token)}</span>`; continue; }
      const codes = token.slice(2, -1).split(';').map(code => Number(code || 0));
      for (let index = 0; index < codes.length; index++) {
        const code = codes[index]!;
        if (code === 0) { fg = ''; bg = ''; bold = false; }
        else if (code === 1) bold = true; else if (code === 22) bold = false;
        else if (code === 39) fg = ''; else if (code === 49) bg = '';
        else if (code >= 30 && code <= 37) fg = `rgb(${palette[code - 30]!.join(',')})`;
        else if (code >= 40 && code <= 47) bg = `rgb(${palette[code - 40]!.join(',')})`;
        else if (code === 38 || code === 48) { const [value, skip] = color(codes, index); if (code === 38) fg = value; else bg = value; index += skip; }
      }
    }
    return `<div class="row">${html || ' '}</div>`;
  }).join('');
}

const require = createRequire(import.meta.url);
let playwright: {chromium: {launch(): Promise<{newPage(options: object): Promise<{setContent(html: string): Promise<void>; locator(selector: string): {screenshot(options: object): Promise<Buffer>}}>; close(): Promise<void>}>}};
try { playwright = require('playwright'); } catch { throw new Error('Cần Playwright (npm i -g playwright) để chụp ảnh.'); }
const directory = await mkdtemp(path.join(tmpdir(), 'kapygit-shots-'));
const browser = await playwright.chromium.launch();
try {
  const {home, gitconfig, config} = await fixture(directory);
  await mkdir(out, {recursive: true});
  for (const shot of shots.filter(shot => !only || only.includes(shot.name))) {
    const session = `kapygit-shot-${process.pid}`;
    const command = `cd '${repoRoot}' && HOME='${home}' GIT_CONFIG_GLOBAL='${gitconfig}' TERM=xterm-256color COLORTERM=truecolor node src/cli.ts --color --lang ${shot.language} --config '${config}'; sleep 60`;
    tmux('new-session', '-d', '-s', session, '-x', String(shot.cols), '-y', String(shot.rows), command);
    try {
      for (const step of shot.steps) {
        if (step.keys) tmux('send-keys', '-t', session, ...step.keys);
        if (step.text) tmux('send-keys', '-t', session, '-l', step.text);
        const deadline = Date.now() + 15_000;
        while (step.wait && !tmux('capture-pane', '-t', session, '-p').includes(step.wait)) {
          if (Date.now() > deadline) throw new Error(`${shot.name}: không thấy "${step.wait}"`);
          await delay(100);
        }
        await delay(500); // Let connection checks and background reads settle.
      }
      const lines = tmux('capture-pane', '-t', session, '-e', '-p').replace(/\n$/, '').split('\n').slice(0, shot.rows - 1);
      const page = await browser.newPage({deviceScaleFactor: 2, viewport: {width: shot.cols * 9 + 48, height: shot.rows * 19 + 48}});
      await page.setContent(`<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#070b14}#t{display:inline-block;margin:16px;padding:12px 14px;background:#0a101d;border-radius:10px;box-shadow:0 8px 28px #0008;font:14px/19px 'JetBrains Mono','DejaVu Sans Mono',monospace;color:#dbe6f7;white-space:pre}.row{height:19px}</style><div id="t">${ansiToHtml(lines)}</div>`);
      await writeFile(path.join(out, `${shot.name}.png`), await page.locator('#t').screenshot({type: 'png'}));
      console.log(`✓ ${shot.name}.png`);
    } finally { try { tmux('kill-session', '-t', session); } catch { /* already closed */ } }
  }
} finally {
  await browser.close();
  await rm(directory, {recursive: true, force: true, maxRetries: 5, retryDelay: 100});
}

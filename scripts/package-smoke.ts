import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {mkdtemp, readdir, rm} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {isolationFlags} from './test-flags.ts';

const npm = process.env.npm_execpath;
if (!npm) throw new Error('Chạy bằng npm run package:smoke.');
const exec = promisify(execFile), root = await mkdtemp(path.join(tmpdir(), 'kapygit package-smoke-'));
const workspace = fileURLToPath(new URL('../', import.meta.url));
try {
  await exec(process.execPath, [npm, 'pack', '--pack-destination', root, '--json'], {cwd: workspace, timeout: 120_000, maxBuffer: 10_000_000});
  const archive = (await readdir(root)).find(file => file.endsWith('.tgz')); assert(archive);
  const prefix = path.join(root, 'installed');
  await exec(process.execPath, [npm, 'install', '--global', '--prefix', prefix, path.join(root, archive), '--offline', '--ignore-scripts', '--no-audit', '--no-fund'], {timeout: 60_000});
  const packageRoot = process.platform === 'win32' ? path.join(prefix, 'node_modules', 'kapybara-git') : path.join(prefix, 'lib', 'node_modules', 'kapybara-git');
  const entry = path.join(packageRoot, 'bin', 'kapygit.js');
  const {stdout: help} = await exec(process.execPath, [entry, '--help'], {cwd: root}); assert(help.includes('Usage: kapygit'));
  const {stdout: diagnostics} = await exec(process.execPath, [entry, '--diagnostics'], {cwd: root}); assert.equal(JSON.parse(diagnostics).command, 'kapygit');
  const {stdout} = await exec(process.execPath, ['--test', ...isolationFlags(), fileURLToPath(new URL('../test/tui.test.ts', import.meta.url))], {cwd: workspace, env: {...process.env, KAPYGIT_TEST_ENTRY: entry}, timeout: 300_000, maxBuffer: 10_000_000});
  process.stdout.write(stdout);
  console.log('Installed package CLI, compiled workers, confirmations and TUI navigation passed from an external directory.');
} finally { assert.equal(path.dirname(path.resolve(root)), path.resolve(tmpdir())); await rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); }

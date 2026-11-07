import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdir, mkdtemp, readFile, realpath, rm, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {folderOpener, launchFolder, openFolder} from '../src/external-tools.ts';
import type {FolderRequest} from '../src/external-tools.ts';
import {git, samePath} from '../src/git.ts';
import {actionButtons, contextActions, disabledReason, validateBindings} from '../src/actions.ts';

test('folder opening uses native managers and preserves spaces, Unicode and shell characters as one argument', () => {
  for (const platform of ['win32', 'darwin', 'linux'] as const) {
    const root = platform === 'win32' ? 'D:\\Dự án\\repo ; $(literal)' : '/tmp/Dự án/repo ; $(literal)';
    const opener = folderOpener(root, platform, {DISPLAY: ':1'});
    assert.equal(opener.cwd, root); assert(!opener.interactive);
    if (platform === 'win32') {
      assert.equal(path.win32.basename(opener.command).toLowerCase(), 'powershell.exe');
      assert.equal(opener.env.KAPYGIT_OPEN_FOLDER, root);
      assert(opener.args.some(arg => arg.includes('Invoke-Item -LiteralPath')));
      assert(opener.args.every(arg => !arg.includes(root)));
    } else { assert.deepEqual(opener.args, [root]); assert.equal(opener.command, platform === 'darwin' ? 'open' : 'xdg-open'); }
  }
});

test('opening a protected and dirty repo resolves its real root without changing Git or files', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-folder-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const repo = path.join(root, 'repo with spaces ; literal');
  await mkdir(repo); await git(repo, ['init', '--initial-branch=main']);
  await git(repo, ['-c', 'user.name=Folder Test', '-c', 'user.email=folder@example.test', '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'Base']);
  const nested = path.join(repo, 'nested'); await mkdir(nested);
  const file = path.join(repo, 'local.txt'); await writeFile(file, 'Keep uncommitted content\n');
  const head = await git(repo, ['rev-parse', 'HEAD']), status = await git(repo, ['status', '--porcelain']);
  let opened: FolderRequest | undefined;
  await openFolder(nested, async request => { opened = request; });
  assert.deepEqual(opened, folderOpener(await realpath(repo)));
  assert.equal(await git(repo, ['rev-parse', 'HEAD']), head);
  assert.equal(await git(repo, ['branch', '--show-current']), 'main');
  assert.equal(await git(repo, ['status', '--porcelain']), status);
  assert.equal(await readFile(file, 'utf8'), 'Keep uncommitted content\n');
  let launched = false;
  await assert.rejects(openFolder(root, async () => { launched = true; }));
  await assert.rejects(openFolder(path.join(root, 'missing'), async () => { launched = true; }));
  assert(!launched);
  // Linux terminals without a desktop open a shell instead, so the expected wording follows the opener.
  const missing = folderOpener(await realpath(repo)).interactive ? /Không tìm thấy shell/ : /Không tìm thấy trình mở thư mục/;
  await assert.rejects(openFolder(repo, async () => { throw Object.assign(new Error('missing opener'), {code: 'ENOENT'}); }), missing);
});

test('Linux CLI and SSH use an interactive shell in the repo, with explicit desktop/shell overrides', () => {
  const root = '/tmp/repo with spaces';
  for (const env of [{}, {SHELL: '/bin/bash'}, {DISPLAY: ':0', SSH_CONNECTION: 'ssh'}, {WAYLAND_DISPLAY: 'wayland-0', KAPYGIT_FOLDER_MODE: 'shell'}]) {
    const request = folderOpener(root, 'linux', env);
    assert(request.interactive); assert.equal(request.cwd, root); assert.deepEqual(request.args, ['-i']);
    assert.equal(request.command, 'SHELL' in env ? env.SHELL : '/bin/sh');
  }
  assert.equal(folderOpener(root, 'linux', {SHELL: 'sh -c injected'}).command, '/bin/sh');
  const desktop = folderOpener(root, 'linux', {KAPYGIT_FOLDER_MODE: 'desktop'});
  assert(!desktop.interactive); assert.equal(desktop.command, 'xdg-open');
  // macOS opens Finder by default and a shell when asked or over SSH.
  assert.equal(folderOpener(root, 'darwin', {}).command, 'open');
  for (const env of [{KAPYGIT_FOLDER_MODE: 'shell', SHELL: '/bin/zsh'}, {SSH_TTY: '/dev/ttys001', SHELL: '/bin/zsh'}]) {
    const shell = folderOpener(root, 'darwin', env);
    assert(shell.interactive); assert.equal(shell.command, '/bin/zsh');
  }
  assert.equal(folderOpener(root, 'darwin', {SSH_TTY: '/dev/ttys001', KAPYGIT_FOLDER_MODE: 'desktop'}).command, 'open');
});

test('folder launcher waits for acknowledgment and reports command failures instead of succeeding at spawn', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-opener-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const marker = path.join(root, 'marker.txt');
  const request: FolderRequest = {command: process.execPath, args: ['-e', 'require("node:fs").writeFileSync(process.argv[1], process.cwd()+"\\n"+process.env.TEST_FOLDER_VALUE)', marker], env: {TEST_FOLDER_VALUE: 'literal ; $()'}, cwd: root, interactive: false};
  await launchFolder(request);
  // The child reports its working directory in its own form: /private/var on macOS, an 8.3 name on Windows.
  const [cwd, value] = (await readFile(marker, 'utf8')).split('\n');
  assert(await samePath(cwd!, root), `${cwd} is ${root}`); assert.equal(value, 'literal ; $()');
  await assert.rejects(launchFolder({...request, args: ['-e', 'process.stderr.write("not allowed");process.exit(9)']}), /không mở được thư mục/);
  await launchFolder({...request, args: ['-e', 'process.exit(7)'], interactive: true});
});

test('open-folder action is discoverable, remappable and read-only on protected branches', () => {
  for (const context of ['workspace', 'graph'] as const) {
    const action = contextActions(context, 'mo thu muc').find(action => action.id === 'repo.openFolder');
    assert(action); assert.equal(action.key, 'O');
    assert(actionButtons(context).some(button => button.key === 'O'));
    assert.equal(disabledReason(action, {context, hasRepo: true, protected: true}), '');
    assert.match(disabledReason(action, {context, hasRepo: false}), /Chưa chọn/);
  }
  assert.deepEqual(validateBindings({'repo.openFolder': '!'}), {'repo.openFolder': '!'});
});

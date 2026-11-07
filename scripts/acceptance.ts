// Acceptance run of a packed release on Linux/macOS: installs the .tgz into a prefix with a space, drives the
// installed TUI in a real terminal (tmux) and checks the external tools through fake executables that log their calls.
// Usage: node scripts/acceptance.ts [--package kapybara-git-<version>.tgz] (default: release/…, packed first if missing)
import {execFileSync} from 'node:child_process';
import {access, chmod, mkdir, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {existsSync, mkdirSync} from 'node:fs';
import path from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';
import {appVersion} from '../src/version.ts';

if (process.platform === 'win32') throw new Error('scripts/acceptance.ts cần tmux và shell POSIX (Linux/macOS).');
const args = process.argv.slice(2);
const repoRoot = fileURLToPath(new URL('..', import.meta.url));
const archive = path.resolve(args.includes('--package') ? args[args.indexOf('--package') + 1]! : path.join(repoRoot, 'release', `kapybara-git-${appVersion}.tgz`));
if (!args.includes('--package') && !existsSync(archive)) {
  console.log(`Đóng gói ${path.relative(repoRoot, archive)}…`);
  mkdirSync(path.dirname(archive), {recursive: true});
  execFileSync('npm', ['pack', '--pack-destination', path.dirname(archive)], {cwd: repoRoot, stdio: 'ignore', shell: process.platform === 'win32'});
}
const base = await mkdtemp(path.join(tmpdir(), 'kapygit acceptance-'));
try {
const home = path.join(base, 'home'), bin = path.join(base, 'fake bin'), prefix = path.join(base, 'prefix with space'), logs = path.join(base, 'tool-logs');
await mkdir(home, {recursive: true}); await mkdir(bin, {recursive: true}); await mkdir(logs, {recursive: true});
const gitconfig = path.join(base, 'gitconfig');
const sh = (cmd: string, args: string[], opts: object = {}) => execFileSync(cmd, args, {encoding: 'utf8', env: {...process.env, HOME: home, GIT_CONFIG_GLOBAL: gitconfig}, ...opts});
const results: [string, boolean, string][] = [];
const check = (name: string, ok: boolean, detail = '') => { results.push([name, ok, detail]); console.log(`${ok ? '✓' : '✗'} ${name}${detail ? ' — ' + detail : ''}`); };

// Fake tools
const script = async (name: string, body: string) => { const file = path.join(bin, name); await writeFile(file, `#!/bin/sh\n${body}\n`); await chmod(file, 0o755); return file; };
await script('xdg-open', `echo "$@" >> '${logs}/xdg-open.log'`);
await script('xclip', `echo "args=$*" >> '${logs}/xclip.log'; cat >> '${logs}/xclip.log'; echo >> '${logs}/xclip.log'`);
const editor = await script('fake-editor', `echo "$1" >> '${logs}/editor.log'`);
const shell = await script('fake-shell', `pwd >> '${logs}/shell.log'; exit 0`);
const difftool = await script('fake-difftool', `echo "$1 $2" >> '${logs}/difftool.log'`);
await writeFile(gitconfig, `[user]\n\tname = Linh Tran\n\temail = linh@example.test\n[init]\n\tdefaultBranch = dev\n[commit]\n\tgpgsign = false\n[diff]\n\ttool = fake\n[difftool \"fake\"]\n\tcmd = '${difftool}' \"$LOCAL\" \"$REMOTE\"\n[difftool]\n\tprompt = false\n`);

// Install the packed release into a prefix with a space
sh('npm', ['install', '--global', '--prefix', prefix, archive, '--offline', '--no-audit', '--no-fund']);
const kapygit = path.join(prefix, 'bin', 'kapygit');
check('cài gói vào prefix có khoảng trắng', !!(await access(kapygit).then(() => true, () => false)), kapygit);
check('--version', sh(kapygit, ['--version']).trim() === appVersion);

// Fixture: one repo with a github-style origin (for P) and a local bare remote for pushes
const projects = path.join(home, 'projects'), root = path.join(projects, 'demo app'), remote = path.join(base, 'demo.git');
await mkdir(projects, {recursive: true});
sh('git', ['init', '--bare', remote]); sh('git', ['clone', remote, root]);
for (const [i, m] of ['Initial layout', 'Add loader', 'Document setup'].entries()) { await writeFile(path.join(root, `step-${i}.md`), `${m}\n`); sh('git', ['add', '.'], {cwd: root}); sh('git', ['commit', '-m', m], {cwd: root}); }
sh('git', ['push', '-u', 'origin', 'dev'], {cwd: root});
sh('git', ['checkout', '-b', 'feature/login'], {cwd: root});
await writeFile(path.join(root, 'step-1.md'), 'Add loader v2\n'); sh('git', ['commit', '-am', 'Improve loader'], {cwd: root});
sh('git', ['remote', 'set-url', 'origin', 'https://github.com/acme/demo-app.git'], {cwd: root});
sh('git', ['remote', 'set-url', '--push', 'origin', remote], {cwd: root});
await writeFile(path.join(root, 'notes.txt'), 'draft\n');
const config = path.join(base, 'config.json');
await writeFile(config, JSON.stringify({version: 1, repos: [root], target: 'dev', activeRepo: root}, null, 2));

const session = `kapygit-accept-${process.pid}`;
const tmux = (...a: string[]) => execFileSync('tmux', a, {encoding: 'utf8'});
const screen = () => tmux('capture-pane', '-t', session, '-p');
async function waitFor(text: string | RegExp, ms = 15_000) {
  const end = Date.now() + ms;
  for (;;) { const s = screen(); if (typeof text === 'string' ? s.includes(text) : text.test(s)) return s; if (Date.now() > end) throw new Error(`Không thấy ${text}\n${s}`); await delay(100); }
}
async function waitFile(file: string, ms = 10_000) { const end = Date.now() + ms; for (;;) { try { return await readFile(file, 'utf8'); } catch { if (Date.now() > end) return ''; await delay(100); } } }
const keys = async (...k: string[]) => { tmux('send-keys', '-t', session, ...k); await delay(400); };
function start() {
  const env = `HOME='${home}' GIT_CONFIG_GLOBAL='${gitconfig}' PATH='${bin}':"$PATH" KAPYGIT_EDITOR='${editor}' KAPYGIT_FOLDER_MODE=shell SHELL='${shell}' TERM=xterm-256color`;
  tmux('new-session', '-d', '-s', session, '-x', '120', '-y', '36', `cd '${base}' && ${env} '${kapygit}' --color --config '${config}'; echo EXITED=$?; sleep 30`);
}
try {
  start();
  let s = await waitFor('Sẵn sàng');
  check('TUI khởi động từ gói cài (vi)', s.includes('Workspace') && s.includes(appVersion), `header có version ${appVersion}`);

  await keys('O'); await waitFile(path.join(logs, 'shell.log'));
  const shellCwd = (await waitFile(path.join(logs, 'shell.log'))).trim();
  check('O mở shell tại repo (KAPYGIT_FOLDER_MODE=shell)', shellCwd === root, shellCwd);
  s = await waitFor(/demo app/); check('quay lại TUI sau shell', s.includes('Workspace'));

  await keys('2'); s = await waitFor('GIT GRAPH');
  await keys('Home'); await keys('y'); s = await waitFor('Chọn một branch để sao chép tên.');
  check('y trên dòng "Tất cả branch" báo cần chọn branch, không gọi clipboard', !(await waitFile(path.join(logs, 'xclip.log'), 500)));
  for (let i = 0; i < 6 && !/│ › [^│]*feature\/login/.test(screen()); i++) await keys('Down');
  await keys('y'); const clip = await waitFile(path.join(logs, 'xclip.log'));
  check('y sao chép tên branch qua clipboard', clip.includes('feature/login'), clip.replace(/\n/g, ' ⏎ ').trim());
  // Select local branch feature/login (current) and open PR page
  await keys('P'); const url = (await waitFile(path.join(logs, 'xdg-open.log'))).trim();
  check('P mở trang tạo Pull Request', /^https:\/\/github\.com\/acme\/demo-app\/compare\/.+\?expand=1$/.test(url), url);

  await keys('Tab', 'Enter'); s = await waitFor('DIFF ·');
  await keys('E'); const diff = (await waitFile(path.join(logs, 'difftool.log'))).trim();
  check('E mở git difftool cho file trong commit', diff.split(' ').length === 2, diff);
  s = await waitFor('DIFF ·'); check('quay lại diff sau difftool', true);

  await keys('Escape'); await keys('Escape'); await keys('1'); await waitFor('Sẵn sàng');
  await keys('z'); s = await waitFor('notes.txt');
  // move to notes.txt row
  for (let i = 0; i < 5 && !/› [^│]*notes\.txt/.test(screen()); i++) await keys('Down');
  await keys('e'); const edited = (await waitFile(path.join(logs, 'editor.log'))).trim();
  check('e mở editor (KAPYGIT_EDITOR) trên branch feature', edited.startsWith(root + path.sep), edited);

  await keys('Escape'); await keys('5'); await waitFor('SETTINGS');
  await keys('n'); s = await waitFor(/Language|Workers/);
  const saved = JSON.parse(await readFile(config, 'utf8'));
  check('n đổi sang English ngay và lưu cấu hình', saved.language === 'en', `language=${saved.language}`);
  await keys('q'); await waitFor('EXITED=0', 8000).catch(() => keys('y'));
  s = await waitFor('EXITED=0', 8000); check('thoát bằng q, mã 0', true);
  tmux('kill-session', '-t', session);

  start(); s = await waitFor('demo app');
  check('mở lại giữ English', /Workspace/.test(s) && !/Sẵn sàng/.test(s) && /Ready|ready/.test(s));
  await keys('q'); await waitFor('EXITED=0', 8000).catch(async () => { await keys('y'); });

  // Started inside a Git folder with a fresh configuration: Branch opens and the repo is added unchecked.
  const fresh = path.join(base, 'fresh.json');
  try { tmux('kill-session', '-t', session); } catch { /* already closed */ }
  await mkdir(path.join(root, 'step-dir'), {recursive: true});
  tmux('new-session', '-d', '-s', session, '-x', '120', '-y', '36', `cd '${path.join(root, 'step-dir')}' && HOME='${home}' GIT_CONFIG_GLOBAL='${gitconfig}' TERM=xterm-256color '${kapygit}' --color --lang vi --config '${fresh}'; echo EXITED=$?; sleep 30`);
  s = await waitFor('GIT GRAPH');
  check('mở trong thư mục con của repo Git → vào Branch của repo đó', s.includes('Branch › demo app') && s.includes('Đã thêm demo app vào workspace'));
  const added = JSON.parse(await readFile(fresh, 'utf8'));
  check('repo mới được thêm, chưa chọn cho Merge các repo đã chọn', added.repos.length === 1 && added.metadata[added.repos[0]].context.checked === false);
  await keys('E'); await waitFor('Tên hiển thị (trống = demo app)'); await keys('C-u'); tmux('send-keys', '-t', session, '-l', 'Demo chính'); await keys('Enter');
  s = await waitFor('GIT GRAPH · Demo chính');
  check('E đổi tên hiển thị ngay trong Branch', JSON.parse(await readFile(fresh, 'utf8')).metadata[added.repos[0]].name === 'Demo chính');
  await keys('q'); await waitFor('EXITED=0', 8000);
} finally { try { tmux('kill-session', '-t', session); } catch { /* closed */ } }

sh('npm', ['uninstall', '--global', '--prefix', prefix, 'kapybara-git']);
check('gỡ cài đặt xóa lệnh kapygit', !(await access(kapygit).then(() => true, () => false)));
const failed = results.filter(r => !r[1]);
console.log(`\n${results.length - failed.length}/${results.length} đạt`);
process.exitCode = failed.length ? 1 : 0;
} finally { await rm(base, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}); }

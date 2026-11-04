#!/usr/bin/env node
import {emitKeypressEvents} from 'node:readline';
import type {Key} from 'node:readline';
import {PassThrough} from 'node:stream';
import path from 'node:path';
import {homedir} from 'node:os';
import {writeSync} from 'node:fs';
import {assertMergeTarget, git, isProtectedBranch, protectedBranchNames, repository, status} from './git.ts';
import type {RepoStatus} from './git.ts';
import {configFile, loadConfig, mergeTarget, repoInfo, saveConfig, scanRepos, updateRepoInfo} from './store.ts';
import type {Config} from './store.ts';
import {align, canvas, color as c, fit, keycap, panel, safe, stackPanels, surface, viewport, width} from './screen.ts';
import {actionMenu, activity, ago, branchRow, buttons, flowButtons, footerActions, header, repositoryRows, workerView} from './views.ts';
import {appVersion} from './version.ts';
import {MouseMap, TerminalInput, mouseOn, mouseOff} from './mouse.ts';
import type {MouseEvent} from './mouse.ts';
import {loadStatusCache, saveStatusCache} from './cache.ts';
import {GraphBrowser, renderGraph} from './graph-view.ts';
import {CommitBrowser, renderCommit} from './commit-view.ts';
import {SettingsBrowser, renderSettings} from './settings-view.ts';
import {gitProblemLines, probeGit} from './git-runtime.ts';
import type {IdentityKey, IdentityScope} from './git-identity.ts';
import {Journal, journalPath} from './journal.ts';
import type {LogContext, LogEntry} from './journal.ts';
import {LogBrowser, renderLogs} from './log-view.ts';
import {WorkerPool} from './pool.ts';
import type {Kind, Payloads, Results} from './work.ts';

const argv = process.argv.slice(2);
function startupError(message: string): never {
  // Fatal startup diagnostics must reach pipes too, before process.exit.
  writeSync(process.stderr.fd, message + '\n');
  process.exit(1);
}
if (argv.includes('--help') || argv.includes('-h')) {
  console.log(`Kapybara Git · Git workspace manager

Usage: npm start -- [repo-path ...] [--scan directory] [--config file] [--logs | --settings] [--color | --no-color]

Node >=22.18 + Git required. Runtime has no third-party dependencies.

  Enter  Repo action menu       a  Add repo / s  Scan directory
  1–5    Workspace / Graph / Logs / Workers / Settings    Ctrl+P  Command menu
  m  Merge current repo         b  Merge checked repos / B  Merge all repos
  f  Fetch + sync / F Fetch all  c  Check Git connection / C  Check all
  i  Repo information           e  Edit name and notes
  g  Git graph                  w  Session workers and job queue
  l  Persistent logs            L  Current repo logs
  npm run logs                  Open the TUI log browser directly
  npm run settings              Workers, merge targets, cache and Git identity
  t  Target (dev)               A  Abort pending merge
  ?  Help                       q  Drain jobs, save logs, stop workers, quit

Mouse: left-click to select, right-click to go back, double-click selected rows to open, wheel to scroll.

Sync: fetch --all --prune, import remote branches, fast-forward local upstreams.
Merge requires preview + confirmation; never pushes or force-resets branches.
main/master are protected: view/pull only, never merge sources or destinations.
Repository metadata and rotating JSONL logs survive application restarts.`);
  process.exit(0);
}
if (argv.includes('--version')) { console.log(appVersion); process.exit(0); }
const gitStatus = await probeGit();
if (gitStatus.state !== 'ready') {
  const lines = gitProblemLines(gitStatus);
  if (process.stdout.isTTY && process.stdin.isTTY) {
    const size = Math.max(32, Math.min(92, (process.stdout.columns || 80) - 2));
    const text = wrapped(lines, size - 4);
    startupError(panel('GIT CHƯA SẴN SÀNG', text, size, text.length + 3, true).join('\n'));
  } else startupError(`Kapybara Git · Git chưa sẵn sàng\n\n${lines.join('\n')}`);
}
const gitVersion = gitStatus.version;
if (!process.stdin.isTTY || !process.stdout.isTTY) {
  startupError('Kapybara Git cần terminal tương tác (TTY). Chạy npm start trong terminal; --help để xem hướng dẫn.');
}

let file = configFile;
const startWithLogs = argv.includes('--logs');
const startWithSettings = argv.includes('--settings');
const paths: string[] = [], scans: string[] = [];
for (let i = 0; i < argv.length; i++) {
  const arg = argv[i]!;
  if (['--logs', '--settings', '--color', '--no-color'].includes(arg)) continue;
  if (arg === '--config' || arg === '--scan') {
    const value = argv[++i];
    if (!value) startupError(`${arg} cần một đường dẫn.`);
    if (arg === '--config') file = path.resolve(value); else scans.push(value);
  } else if (arg.startsWith('-')) startupError(`Tùy chọn không hợp lệ: ${arg}`);
  else paths.push(arg);
}

type MenuItem = {label: string; key: string};
type Modal = {title: string; lines: string[]; offset: number; action?: () => Promise<void>; confirm?: boolean; kind?: 'logs' | 'workers' | 'graph' | 'commit' | 'settings' | 'menu'; menu?: MenuItem[]; backToLogs?: boolean; backToGraph?: boolean; backToCommit?: boolean; backToSettings?: boolean};
type Prompt = {kind: 'add' | 'scan' | 'target' | 'repo-target' | 'worker-count' | 'protected-branches' | 'name' | 'notes' | 'search' | 'graph-search' | 'diff-search' | 'identity'; label: string; value: string; root?: string; draftName?: string; scope?: IdentityScope; identityKey?: IdentityKey};
let config: Config;
try { config = await loadConfig(file); }
catch (error) { startupError(String(error)); }
const snapshots = config.cacheEnabled === false ? new Map<string, RepoStatus>() : await loadStatusCache(file, config.repos);
const cachedRoots = new Set(snapshots.keys());
const errors = new Map<string, string>();
const selected = new Map<string, Set<string>>();
const known = new Map<string, Set<string>>();
const checked = new Set(config.repos.filter(root => config.metadata?.[root]?.context?.checked !== false));
for (const root of config.repos) {
  const context = config.metadata?.[root]?.context;
  if (context) { selected.set(root, new Set(context.selected.filter(name => !isProtectedBranch(name, config.protectedBranches)))); known.set(root, new Set(context.known)); }
}
let metadataQueue: Promise<void> = Promise.resolve();
let configQueue: Promise<void> = Promise.resolve();
let cacheQueue: Promise<void> = Promise.resolve();
let contextTimer: ReturnType<typeof setTimeout> | undefined;
let repoCursor = 0, branchCursor = 0, pane = 0, busy = '', frame = 0;
repoCursor = Math.max(0, config.repos.indexOf(config.activeRepo || ''));
let modal: Modal | undefined, prompt: Prompt | undefined, exiting = false, quitPending = false, shuttingDown = false;
let previousScreen = '';
let visibleLogRows = 1;
let mouseMap = new MouseMap(pressKey);
let terminalInput: TerminalInput | undefined;
let lastClick = {x: -1, y: -1, time: 0};
const journal = new Journal(journalPath(file), {onChange: () => render()});
const logBrowser = new LogBrowser(journal);
let graphBrowser: GraphBrowser | undefined;
let commitBrowser: CommitBrowser | undefined;
let settingsBrowser: SettingsBrowser | undefined;
try { await journal.load(); } catch (error) { journal.error = `Không đọc được log: ${String(error)}`; }
const pool = new WorkerPool({
  size: config.workerCount ?? 2,
  onLog: (text, context) => log(text, context),
  onMetadata: (root, patch) => {
    metadataQueue = metadataQueue.then(async () => { if (config.repos.includes(root)) { await persist(current => updateRepoInfo(current, root, patch)); render(); } })
      .catch(error => { log(`Không lưu được thông tin repo: ${String(error)}`, {repo: root, level: 'error', action: 'storage'}); });
  },
  onChange: () => render(),
});
const current = () => config.repos[repoCursor];
const targetFor = (root = current()) => mergeTarget(config, root);
const branches = () => (snapshots.get(current() || '')?.branches || []).filter(b => b.name !== targetFor());
const expanded = (input: string) => input === '~' ? homedir() : input.startsWith('~/') ? path.join(homedir(), input.slice(2)) : input;
const message = (title: string, text: string) => { modal = {title, lines: text.split('\n'), offset: 0}; };
function log(text: string, context: LogContext = {}) {
  journal.append(text, context);
  render();
}
const stamp = (value?: string) => value ? new Date(value).toLocaleString('vi-VN', {hour12: false}) : 'Chưa có';
const label = (root: string) => safe(repoInfo(config, root).name);
function connection(root: string): {text: string; color: (s: string) => string} {
  if (errors.has(root)) return {text: 'lỗi repo', color: c.red};
  const running = pool.jobs.some(j => j.kind === 'check' && j.roots.includes(root) && ['queued', 'running'].includes(j.status));
  if (running) return {text: 'đang kiểm tra', color: c.cyan};
  const conn = config.metadata?.[root]?.connection;
  if (!conn) return {text: 'chưa kiểm tra', color: c.muted};
  if (!conn.remotes.length) return {text: 'local', color: c.muted};
  return conn.remotes.every(r => r.online) ? {text: 'online', color: c.green} : {text: 'offline', color: c.red};
}
async function work<K extends Kind>(kind: K, payload: Payloads[K]): Promise<Results[K]> {
  return pool.submit(kind, payload).promise;
}
function checkRepos(roots: string[]) {
  for (const root of roots) {
    if (pool.jobs.some(j => j.kind === 'check' && j.roots.includes(root) && ['queued', 'running'].includes(j.status))) continue;
    void work('check', {roots: [root]}).catch(() => {}).finally(() => render());
  }
}
function showLogs(root?: string) {
  logBrowser.open(root);
  modal = {title: 'LOGS', lines: [], offset: 0, kind: 'logs'};
}
function logDetails(entry: LogEntry) {
  modal = {title: `LOG DETAIL · ${entry.level.toUpperCase()}`, offset: 0, backToLogs: true, lines: [
    `Thời gian: ${stamp(entry.timestamp)} (${entry.timestamp})`, `Mức: ${entry.level.toUpperCase()}`,
    `Repo: ${entry.repo ? label(entry.repo) : 'Ứng dụng'}`, `Đường dẫn repo: ${entry.repo || '(toàn ứng dụng)'}`,
    `Tác vụ: ${entry.action}`, `Phiên: ${entry.session}`, `ID: ${entry.id}`, '', 'NỘI DUNG', entry.message,
  ]};
}
function details(root: string) {
  const info = repoInfo(config, root), s = snapshots.get(root);
  const branch = s?.branches.find(b => b.current);
  message(`REPO · ${label(root)}`, [
    `Tên: ${info.name}`, `Đường dẫn: ${root}`, `Ghi chú: ${info.notes || 'Chưa có'}`, '',
    `Nhánh hiện tại: ${s?.branch || 'Không đọc được'}`, `Nhánh đích: ${targetFor(root)}`,
    `Upstream: ${branch?.upstream || 'Chưa có'} · ahead ${branch?.ahead ?? 0} / behind ${branch?.behind ?? 0}`,
    `Working tree: ${s?.operation || (s ? s.dirty ? `${s.dirty} thay đổi` : 'sạch' : errors.get(root))}`,
    `Local branches: ${s?.branches.length ?? 0}`, `Remote: ${s?.remotes.join(', ') || 'Chưa có'}`, '',
    `Thêm lúc: ${stamp(info.addedAt)}`, `Sync thành công: ${stamp(info.lastSyncAt)}`, `Merge thành công: ${stamp(info.lastMergeAt)}`,
    `Kiểm tra kết nối: ${stamp(info.connection?.checkedAt)}`,
    ...(info.connection?.remotes.flatMap(r => [`  ${r.name}: ${r.online ? 'ONLINE' : 'OFFLINE'} · ${r.latencyMs}ms`, ...(r.error ? [r.error] : [])]) || []), '',
    'e: chỉnh sửa từ dashboard · g: Git graph · L: log repo',
  ].join('\n'));
}
async function loadGraph(root: string, ref?: string, limit = 200, preserveCommit = false, fresh = false) {
  await run('Worker đang đọc Git graph…', async () => {
    const data = await work('graph', {root, ref, limit});
    if (!graphBrowser || graphBrowser.data.root !== root || fresh) graphBrowser = new GraphBrowser(data);
    else graphBrowser.replace(data, preserveCommit);
    modal = {title: 'GIT GRAPH', lines: [], offset: 0, kind: 'graph'};
  });
}
async function loadCommit(root: string, sha: string) {
  await run('Worker đang đọc commit và file thay đổi…', async () => {
    const data = await work('commit', {root, sha});
    const browser = new CommitBrowser(data);
    if (data.files.length) {
      try { browser.load(0, await work('diff', {root, sha, file: 0})); }
      catch (error) { browser.fail(0, error instanceof Error ? error.message : String(error)); }
    }
    commitBrowser = browser;
    modal = {title: 'COMMIT', lines: [], offset: 0, kind: 'commit'};
  }, 'graph');
}
async function loadCommitFile(index: number) {
  const browser = commitBrowser;
  if (!browser) return;
  await run('Worker đang đọc diff của file…', async () => {
    browser.load(index, await work('diff', {root: browser.data.root, sha: browser.data.sha, file: index}));
    modal = {title: 'COMMIT', lines: [], offset: 0, kind: 'commit'};
  }, 'commit');
}
async function openSettings() {
  await run('Worker đang đọc cấu hình Git…', async () => {
    const data = await work('identity', {root: current()});
    if (settingsBrowser && settingsBrowser.data.root === data.root) {
      settingsBrowser.data = data;
      settingsBrowser.notice = data.localError || '';
      if (!data.local) settingsBrowser.scope = 'global';
    }
    else settingsBrowser = new SettingsBrowser(data);
    settingsBrowser.configure({workerCount: config.workerCount, target: config.target, repoTarget: current() ? config.metadata?.[current()!]?.target : undefined, cacheEnabled: config.cacheEnabled, mouseEnabled: config.mouseEnabled, protectedBranches: config.protectedBranches});
    modal = {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'};
  }, undefined, false);
}
function editAppSetting(index = settingsBrowser?.appCursor ?? 0) {
  if (!settingsBrowser) return;
  settingsBrowser.appCursor = index;
  if (index === 0) prompt = {kind: 'worker-count', label: 'Số worker (1–4):', value: String(config.workerCount ?? 2)};
  else if (index === 1) prompt = {kind: 'target', label: 'Nhánh merge mặc định:', value: config.target};
  else if (index === 2 && current()) prompt = {kind: 'repo-target', label: 'Nhánh đích repo (trống = kế thừa):', value: config.metadata?.[current()!]?.target || '', root: current()};
  else if (index === 2) settingsBrowser.notice = 'Thêm hoặc chọn một repo ở Workspace trước.';
  else if (index === 5) prompt = {kind: 'protected-branches', label: 'Nhánh bảo vệ (phân cách bằng dấu phẩy):', value: protectedBranchNames(config.protectedBranches).join(', ')};
}
async function setWorkerCount(size: number) {
  await run('Lưu số worker…', async () => {
    if (!Number.isInteger(size) || size < 1 || size > 4) throw new Error('Số worker phải là số nguyên từ 1 đến 4.');
    await persist(current => ({...current, workerCount: size}));
    pool.resize(size);
    if (settingsBrowser) { settingsBrowser.workerCount = size; settingsBrowser.notice = `Đã lưu ${size} worker. Worker dư hoàn tất job hiện tại rồi dừng.`; }
    modal = {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'};
  }, 'settings', false);
}
async function setToggle(key: 'cacheEnabled' | 'mouseEnabled', enabled?: boolean) {
  await persist(current => {
    const value = enabled ?? (current[key] === false);
    return (current[key] !== false) === value ? current : {...current, [key]: value};
  });
  if (settingsBrowser) {
    settingsBrowser[key] = config[key] !== false;
    settingsBrowser.notice = key === 'mouseEnabled' ? 'Đã lưu thiết lập chuột. Dùng bàn phím để bật lại nếu đã tắt.' : 'Đã lưu thiết lập cache.';
  }
  if (key === 'mouseEnabled') { lastClick.time = 0; process.stdout.write(config.mouseEnabled === false ? mouseOff : mouseOn); }
  else saveCache();
}
function editIdentity(key?: IdentityKey) {
  const browser = settingsBrowser;
  if (!browser) return;
  if (key) browser.cursor = key === 'user.name' ? 0 : 1;
  const selected = browser.key;
  const effective = browser.data.effective?.[selected === 'user.name' ? 'name' : 'email'].value || '';
  prompt = {kind: 'identity', label: `${browser.scope.toUpperCase()} · ${selected}:`,
    value: browser.value(selected).value || (browser.scope === 'local' ? effective : ''), root: browser.data.root, scope: browser.scope, identityKey: selected};
}

async function persist(update: (current: Config) => Config) {
  const pending = configQueue.then(async () => { const next = update(config); if (next !== config) { await saveConfig(next, file); config = next; } });
  configQueue = pending.catch(() => {});
  await pending;
}
async function persistContext() {
  await persist(current => {
    let next = current;
    for (const root of current.repos) {
      const context = {checked: checked.has(root), selected: [...(selected.get(root) || [])], known: [...(known.get(root) || [])]};
      if (JSON.stringify(current.metadata?.[root]?.context) !== JSON.stringify(context)) next = updateRepoInfo(next, root, {context});
    }
    const activeRepo = current.repos[repoCursor];
    return activeRepo !== next.activeRepo ? {...next, activeRepo} : next;
  });
}
function saveContextSoon() {
  clearTimeout(contextTimer);
  contextTimer = setTimeout(() => { void persistContext().catch(error => log(`Không lưu được ngữ cảnh: ${String(error)}`, {level: 'error', action: 'storage.context'})); }, 200);
  contextTimer.unref();
}
function saveCache() {
  if (config.cacheEnabled === false) return;
  const copy = new Map(snapshots), roots = [...config.repos];
  cacheQueue = cacheQueue.then(() => saveStatusCache(file, copy, roots)).catch(error => { log(`Không ghi được cache: ${String(error)}`, {level: 'error', action: 'cache'}); });
}
async function fetchAllRepos() {
  if (!config.repos.length) throw new Error('Thêm repo trước khi Fetch all.');
  const roots = [...config.repos];
  const results = await Promise.allSettled(roots.map(root => work('fetch', {roots: [root]})));
  const failures = results.flatMap((result, index) => result.status === 'rejected' ? [`${label(roots[index]!)}: ${String(result.reason)}`] : []);
  if (failures.length) throw new Error(`Fetch thất bại ở ${failures.length}/${roots.length} repo:\n${failures.join('\n')}`);
  log(`Fetch all hoàn tất: ${roots.length} repo`, {action: 'fetch.all', level: 'success'});
}
async function addRepos(inputs: string[]) {
  const roots = await Promise.all(inputs.map(input => repository(expanded(input))));
  await persist(current => {
    let next = {...current, repos: [...new Set([...current.repos, ...roots])]};
    for (const root of roots) next = updateRepoInfo(next, root, {});
    return next;
  });
  for (const root of roots) checked.add(root);
  for (const root of roots) log(`Đã thêm repo: ${root}`, {repo: root, action: 'repo.add', level: 'success'});
  if (!startWithLogs && !startWithSettings) checkRepos(roots);
}
async function refresh() {
  await Promise.all(config.repos.map(async root => {
    try {
      const snapshot = await status(root);
      snapshots.set(root, snapshot); errors.delete(root); cachedRoots.delete(root);
      const before = known.get(root) || new Set<string>();
      const picks = selected.get(root) || new Set<string>();
      for (const branch of snapshot.branches) if (!isProtectedBranch(branch.name, config.protectedBranches) && !before.has(branch.name) && branch.name !== targetFor(root)) picks.add(branch.name);
      for (const name of picks) if (isProtectedBranch(name, config.protectedBranches) || !snapshot.branches.some(b => b.name === name) || name === targetFor(root)) picks.delete(name);
      selected.set(root, picks); known.set(root, new Set(snapshot.branches.map(b => b.name)));
    } catch (error) { errors.set(root, String(error)); snapshots.delete(root); cachedRoots.delete(root); }
  }));
  repoCursor = Math.min(repoCursor, Math.max(0, config.repos.length - 1));
  branchCursor = Math.min(branchCursor, Math.max(0, branches().length - 1));
  saveContextSoon(); saveCache();
  render();
}
async function run(label: string, action: () => Promise<void>, returnTo?: 'graph' | 'commit' | 'settings', refreshRepos = true) {
  if (busy) return;
  busy = label; render();
  try { await action(); }
  catch (error) {
    const text = error instanceof Error ? error.message : String(error); log(`Lỗi: ${text}`, {level: 'error', action: 'operation'}); message('Đã dừng · xem chi tiết', text);
    if (returnTo === 'graph') modal!.backToGraph = true;
    if (returnTo === 'commit') modal!.backToCommit = true;
    if (returnTo === 'settings') modal!.backToSettings = true;
  }
  finally {
    if (refreshRepos) await refresh();
    busy = ''; render();
    if (quitPending) void shutdown();
  }
}
async function prepare(roots: string[]) {
  if (!roots.length) throw new Error('Chưa chọn repo. Dùng Space trong cột REPOSITORIES.');
  const picks: Record<string, string[]> = {};
  const knownBranches: Record<string, string[]> = {};
  for (const root of roots) {
    assertMergeTarget(targetFor(root), config.protectedBranches);
    picks[root] = [...(selected.get(root) || [])].filter(name => !isProtectedBranch(name, config.protectedBranches));
    knownBranches[root] = [...(known.get(root) || [])];
  }
  const targets = Object.fromEntries(roots.map(root => [root, targetFor(root)]));
  const plans = await work('prepare', {roots, target: config.target, targets, protectedBranches: config.protectedBranches, selected: picks, known: knownBranches});
  await metadataQueue;
  await refresh();
  if (!plans.length) { message('Không có nhánh nguồn', 'Dùng Space hoặc v trong cột BRANCHES để chọn nhánh.\nmain/master là PROTECTED (read only), không được dùng để merge.'); return; }
  const lines = ['Đã fetch và đồng bộ local. Nhánh đích theo từng repo:', '',
    ...plans.flatMap(plan => [`${path.basename(plan.path)} → ${plan.target}`, plan.path,
      ...plan.sources.map(b => `  ${b.commits ? '→' : '✓'} ${b.name}  · ${b.commits} commit chưa có trong ${plan.target}`), '']),
    'Thứ tự: tên nhánh tăng dần. Số commit có thể chồng lặp giữa các nhánh.',
    'Mỗi repo sẽ chuyển sang nhánh đích hiển thị ở trên và giữ tại đó.',
    'Xung đột sẽ dừng cả batch. Các merge đã thành công vẫn được giữ.',
    'Không push. Nhấn y để merge, Esc để quay lại.'];
  modal = {title: 'PREVIEW · xác nhận merge', lines, offset: 0, confirm: true,
    action: async () => { await work('merge', {plans, protectedBranches: config.protectedBranches}); await metadataQueue; log(`Hoàn tất merge ${plans.length} repo`, {action: 'merge.batch', level: 'success'}); message('Merge hoàn tất', `Đã merge vào nhánh đích của từng repo.\n${plans.map(plan => `${path.basename(plan.path)} → ${plan.target}`).join('\n')}\nCác thay đổi hiện ở local. Có thể kiểm tra và push bằng Git khi cần.`); }};
}

function wrapped(lines: string[], size: number): string[] {
  return lines.flatMap(line => {
    const out: string[] = []; let row = '', used = 0;
    for (const ch of safe(line)) {
      const cells = width(ch);
      if (used + cells > size) { out.push(row); row = ''; used = 0; }
      row += ch; used += cells;
    }
    out.push(row); return out;
  });
}

function render() {
  if (exiting) return;
  mouseMap = new MouseMap(pressKey);
  const cols = process.stdout.columns || 100, rows = process.stdout.rows || 30;
  if (cols < 74 || rows < 26) {
    process.stdout.write(`\x1b[H\x1b[2J${c.cyan('Kapybara Git')} ${c.dim('v' + appVersion)}\r\nCần terminal ít nhất 74 × 26 (hiện ${cols} × ${rows}).\r\n${safe(busy || 'Phóng to cửa sổ hoặc nhấn q để thoát.')}\r\n`);
    return;
  }
  const size = cols - 2;
  const inspecting = modal?.kind === 'graph' || modal?.kind === 'commit' || modal?.kind === 'settings' || modal?.backToGraph || modal?.backToCommit || modal?.backToSettings;
  const compact = !!inspecting || rows < 28 || cols < 90;
  const activityHeight = 8;
  const actions = footerActions(!!modal);
  const menuHeight = flowButtons(actions, size).length;
  const contentHeight = rows - activityHeight - (compact ? 4 : 8) - menuHeight - 2;
  const leftSize = Math.max(28, Math.floor(size * .37)), rightSize = size - leftSize - 1;
  const showDetails = contentHeight >= 15;
  const branchHeight = contentHeight - (showDetails ? 6 : 0);
  const s = snapshots.get(current() || '');
  const healthy = [...snapshots.values()].filter(repo => !repo.dirty && !repo.operation).length;
  const online = config.repos.filter(root => connection(root).text === 'online').length;
  const activeJobs = pool.jobs.filter(j => j.status === 'running').length;
  const queuedJobs = pool.jobs.filter(j => j.status === 'queued').length;
  const page = modal?.kind === 'logs' || modal?.backToLogs ? 'logs' : modal?.kind === 'workers' ? 'workers' : modal?.kind === 'settings' || modal?.backToSettings ? 'settings' : inspecting ? 'graph' : 'workspace';
  const head = header(size, compact, {page, repos: config.repos.length, clean: healthy, online, checked: checked.size, target: targetFor(),
    workers: pool.workers.filter(w => w.status !== 'failed' && w.status !== 'stopped').length, active: activeJobs, queued: queuedJobs}, mouseMap);
  const bodyMouse = mouseMap.at(0, head.length);
  const doubleRows = contentHeight >= 14;
  if (!modal) {
    bodyMouse.add(0, 0, leftSize, contentHeight, () => { pane = 0; }, delta => {
      pane = 0; repoCursor = Math.max(0, Math.min(config.repos.length - 1, repoCursor + delta * 3)); branchCursor = 0;
    });
    bodyMouse.add(leftSize + 1, showDetails ? 6 : 0, rightSize, branchHeight, () => { pane = 1; }, delta => {
      pane = 1; branchCursor = Math.max(0, Math.min(branches().length - 1, branchCursor + delta * 3));
    });
  }
  const repoLines = viewport(config.repos, repoCursor, Math.max(1, Math.floor((contentHeight - 4) / (doubleRows ? 2 : 1)))).flatMap(({item: root, index}, row) => {
    const snap = snapshots.get(root);
    const select = () => { if (repoCursor !== index) branchCursor = 0; repoCursor = index; pane = 0; };
    if (!modal) {
      const y = 2 + row * (doubleRows ? 2 : 1);
      bodyMouse.add(2, y, leftSize - 4, doubleRows ? 2 : 1, async event => {
        const focused = repoCursor === index && pane === 0;
        select(); if (event.double && focused) await pressKey('Enter');
      });
      bodyMouse.add(4, y, 3, 1, async () => { select(); await pressKey('Space'); });
    }
    return repositoryRows(label(root), checked.has(root), index === repoCursor, pane === 0 && index === repoCursor, snap, errors.has(root), connection(root), leftSize - 4, doubleRows, cachedRoots.has(root));
  });
  if (!config.repos.length) repoLines.push(c.cyan(c.bold('Workspace của bạn')), c.muted('Thêm repo để bắt đầu.'), '', keycap('a', 'Thêm repository'), keycap('s', 'Quét thư mục'));
  if (!modal && !config.repos.length) {
    bodyMouse.add(2, 5, leftSize - 4, 1, () => pressKey('a'));
    bodyMouse.add(2, 6, leftSize - 4, 1, () => pressKey('s'));
  }
  while (repoLines.length < contentHeight - 4) repoLines.push('');
  repoLines.push(c.muted(` ${checked.size}/${config.repos.length} repo đã chọn · Space`));
  const branchLines = [s ? `${c.blue('● ' + safe(s.branch))}  ${(s.operation || s.dirty ? c.yellow : c.green)(s.operation || (s.dirty ? `${s.dirty} thay đổi` : 'working tree sạch'))}` : c.muted('Chọn repo để xem nhánh'), c.dim('   CHỌN  NHÁNH NGUỒN')];
  const list = branches();
  for (const [row, {item: b, index}] of viewport(list, branchCursor, Math.max(1, branchHeight - 7)).entries()) {
    const picks = selected.get(current() || '');
    branchLines.push(branchRow(b, picks?.has(b.name) || false, index === branchCursor, pane === 1 && index === branchCursor, rightSize - 4, config.protectedBranches));
    if (!modal) {
      const x = leftSize + 1, y = (showDetails ? 6 : 0) + 4 + row;
      const select = () => { pane = 1; branchCursor = index; };
      bodyMouse.add(x + 2, y, rightSize - 4, 1, async event => {
        const focused = branchCursor === index && pane === 1;
        select(); if (event.double && focused) await pressKey('Space');
      });
      bodyMouse.add(x + 4, y, 3, 1, async () => { select(); await pressKey('Space'); });
    }
  }
  if (errors.has(current() || '')) branchLines.push(c.red(safe(errors.get(current() || '')!)));
  if (s && !list.length) branchLines.push(c.muted('Chưa có nhánh nguồn. Nhấn f để đồng bộ remote.'));
  while (branchLines.length < branchHeight - 4) branchLines.push('');
  branchLines.push(`${c.violet(`↳ ${safe(targetFor())}`)}   ${c.muted(`${selected.get(current() || '')?.size || 0}/${list.length} nhánh được chọn`)}  ${c.cyan('m merge')}`);
  if (!current()) branchLines.splice(0, branchLines.length, c.cyan(c.bold('  Git gọn gàng. Tất cả ở một nơi.')), '',
    c.muted('  01  Thêm repository của bạn'), c.muted('  02  Chọn nhánh cần tích hợp'), c.muted('  03  Xem preview và merge vào dev'), '', keycap('a', 'Thêm repo đầu tiên'));
  const left = panel('REPOSITORIES', repoLines, leftSize, contentHeight, pane === 0);
  let right = panel(`BRANCHES → ${safe(targetFor())}`, branchLines, rightSize, branchHeight, pane === 1);
  if (showDetails) {
    const root = current(), info = root ? repoInfo(config, root) : undefined;
    const infoLines = info ? [align(c.bold(label(root!)), connection(root!).color('● ' + connection(root!).text), rightSize - 4), c.dim(safe(root!)), safe(info.notes || 'e: thêm tên và ghi chú cho repo'),
      `${c.muted('Sync')} ${ago(info.lastSyncAt)}   ${c.muted('Merge')} ${ago(info.lastMergeAt)}`] : ['Thêm repo để bắt đầu', 'Danh sách và log được tự động lưu.', '', 'a thêm repo · s quét thư mục'];
    right = stackPanels([panel('REPO OVERVIEW · i chi tiết', infoLines, rightSize, 7), right], pane === 1);
  }
  let body = left.map((line, i) => `${line} ${right[i]}`);
  if (modal && (!modal.confirm || !busy)) {
    if (modal.kind === 'logs') {
      visibleLogRows = Math.max(1, contentHeight - 8);
      body = renderLogs(logBrowser, size, contentHeight, label, bodyMouse);
    } else if (modal.kind === 'workers') {
      const count = Math.max(1, contentHeight - (contentHeight >= 15 ? 6 : 0) - 5);
      modal.offset = Math.max(0, Math.min(modal.offset, pool.jobs.length - count));
      body = workerView(pool.workers, pool.jobs, size, contentHeight, modal.offset, label);
      bodyMouse.add(0, 0, size, contentHeight, undefined, delta => { if (modal) modal.offset += delta * 3; });
    } else if (modal.kind === 'graph' && graphBrowser) {
      body = renderGraph(graphBrowser, size, contentHeight, label(graphBrowser.data.root), bodyMouse);
    } else if (modal.kind === 'commit' && commitBrowser) {
      body = renderCommit(commitBrowser, size, contentHeight, bodyMouse);
    } else if (modal.kind === 'settings' && settingsBrowser) {
      body = renderSettings(settingsBrowser, size, contentHeight, gitVersion, bodyMouse);
    } else if (modal.kind === 'menu') {
      const items = modal.menu || [];
      modal.offset = Math.max(0, Math.min(modal.offset, items.length - 1));
      body = actionMenu(modal.title, items, modal.offset, size, contentHeight, bodyMouse, async index => {
        if (modal?.kind === 'menu') { modal.offset = index; await pressKey('Enter'); }
      });
    } else {
      const lines = wrapped(modal.lines, size - 4);
      const count = contentHeight - 5;
      modal.offset = Math.max(0, Math.min(modal.offset, Math.max(0, lines.length - count)));
      const visible = lines.slice(modal.offset, modal.offset + count).map(line => line.includes('[ERROR]') ? c.red(line) : line.includes('[SUCCESS]') ? c.green(line) : line);
      while (visible.length < count) visible.push('');
      const controls = buttons([...(modal.confirm ? [{key: 'y', label: 'xác nhận'}] : []), {key: 'Esc', label: 'đóng'}], bodyMouse.at(2, contentHeight - 2));
      body = panel(modal.title, [...visible, '', `${controls} ${c.dim(`· ↑↓ cuộn · ${modal.offset + 1}/${Math.max(1, lines.length)}`)}`], size, contentHeight, true);
      bodyMouse.add(0, 0, size, contentHeight, undefined, delta => { if (modal) modal.offset += delta * 3; });
    }
  }
  const activityRows = activity(journal.entries, size, activityHeight, label, journal.error);
  mouseMap.add(0, head.length + body.length, size, activityRows.length, () => pressKey('3'));
  const statusLine = prompt
    ? `${c.cyan(prompt.label)} ${safe(prompt.value)}${c.bold('▏')} ${c.muted('Enter lưu · Esc hủy')}`
    : busy || shuttingDown ? c.yellow(`${['◐', '◓', '◑', '◒'][frame % 4]} ${busy || 'Đang dừng worker và lưu log…'}${quitPending ? ' · sẽ thoát sau tác vụ' : ''}`)
      : `${c.green('● Sẵn sàng')}  ${c.muted(safe(current() || 'Nhấn a để thêm repo đầu tiên'))}`;
  const footerY = head.length + body.length + activityRows.length;
  const footer = [surface(fit(` ${statusLine}`, size), 236), ...flowButtons(actions, size, mouseMap.at(0, footerY + 1))];
  const output = [...head, ...body, ...activityRows, ...footer];
  const screen = canvas + '\x1b[H' + output.slice(0, rows - 1).map(line => fit(line, size) + canvas + '\x1b[K').join('\r\n') + canvas + '\x1b[J';
  if (screen !== previousScreen) { process.stdout.write(screen); previousScreen = screen; }
}

function cleanup() {
  if (exiting) return;
  exiting = true;
  clearInterval(ticker);
  terminalInput?.dispose();
  if (process.stdin.isTTY) process.stdin.setRawMode(false);
  process.stdin.pause();
  process.stdout.write(mouseOff + '\x1b[0m\x1b[?25h\x1b[?1049l');
}
async function pressKey(name: string) {
  const aliases: Record<string, string> = {Enter: 'return', Esc: 'escape', Space: 'space', Tab: 'tab', 'Ctrl+P': 'p'};
  await input(name.length === 1 ? name : undefined, {name: aliases[name] || name, ctrl: name === 'Ctrl+P'});
}
function inputError(error: unknown) { log(String(error), {level: 'error'}); message('Lỗi', String(error)); render(); }
async function mouseInput(event: MouseEvent) {
  if (config.mouseEnabled === false || exiting || shuttingDown || event.x >= (process.stdout.columns || 100) - 2 || event.y >= (process.stdout.rows || 30) - 1) return;
  if (event.button === 'right') { lastClick.time = 0; await mouseMap.dispatch(event); return; }
  if (busy || prompt) return;
  if (!event.scroll) {
    const now = Date.now();
    event.double = event.x === lastClick.x && event.y === lastClick.y && now - lastClick.time < 350;
    lastClick = {x: event.x, y: event.y, time: event.double ? 0 : now};
  } else lastClick.time = 0;
  await mouseMap.dispatch(event);
  saveContextSoon();
  render();
}
function requestQuit() {
  if (shuttingDown || quitPending) return;
  quitPending = true;
  if (busy) log('Sẽ thoát sau tác vụ và dừng worker trong phiên.');
  else void shutdown();
}
async function shutdown() {
  if (shuttingDown) return;
  shuttingDown = true; render();
  clearTimeout(contextTimer);
  await pool.close();
  await metadataQueue; await configQueue;
  await persistContext(); await cacheQueue;
  log('Đã dừng worker trong phiên', {action: 'worker.stop'});
  await journal.flush();
  cleanup();
  if (journal.error) { console.error(journal.error); process.exitCode = 1; }
}

async function input(str: string | undefined, key: Key) {
  if ((key.ctrl && key.name === 'c') || (str === 'q' && !prompt)) { requestQuit(); return; }
  if (exiting || shuttingDown) return;
  if (!prompt && key.ctrl && key.name === 'p' && !busy) {
    modal = {title: 'COMMAND MENU · Ctrl+P', lines: [], offset: 0, kind: 'menu', menu: [
      ...(current() ? [
        {label: '↳  Merge repo hiện tại                 m', key: 'm'},
        {label: '↓  Fetch và đồng bộ repo               f', key: 'f'},
        {label: '◎  Kiểm tra kết nối Git                c', key: 'c'},
        {label: '◇  Thông tin repo                      i', key: 'i'},
        {label: '⑂  Git graph                          g', key: 'g'},
      ] : []),
      {label: '+  Thêm repository                     a', key: 'a'},
      {label: '⌕  Quét thư mục                        s', key: 's'},
      {label: '↳  Merge toàn bộ danh sách             B', key: 'B'},
      {label: '↓  Fetch all repositories              F', key: 'F'},
      {label: '≡  Mở trình xem log                    l', key: 'l'},
      {label: '◌  Worker và hàng đợi                  w', key: 'w'},
      {label: '⚙  Settings · workers/targets/cache    5', key: '5'},
      {label: '?  Trợ giúp phím tắt                    ?', key: '?'},
    ]};
    render(); return;
  }
  if (!prompt && (['1', '2', '3', '4', '5'].includes(str || '') || str === ',')) {
    if (['2', '5', ','].includes(str || '') && busy) return;
    modal = undefined;
    if (str === '3') showLogs();
    else if (str === '4') modal = {title: 'WORKERS', lines: [], offset: 0, kind: 'workers'};
    else if (str === '2') {
      if (current()) await input('g', {name: 'g'});
      else message('GIT GRAPH', 'Thêm repository bằng phím a để xem lịch sử commit.');
    }
    else if (str === '5' || str === ',') await openSettings();
    render(); return;
  }
  if (busy && prompt?.kind !== 'search' && modal?.kind !== 'logs' && !modal?.backToLogs && !modal?.backToCommit && !['w', 'l', 'L', 'i', '?'].includes(str || '') && !['up', 'down', 'tab', 'left', 'right', 'escape', 'pageup', 'pagedown'].includes(key.name || '')) return;
  if (prompt) {
    if (key.name === 'escape') prompt = undefined;
    else if (key.ctrl && key.name === 'u') prompt.value = '';
    else if (key.ctrl && key.name === 'w') prompt.value = prompt.value.replace(/\S+\s*$/, '');
    else if (key.name === 'backspace') prompt.value = [...prompt.value].slice(0, -1).join('');
    else if (key.name === 'return') {
      const p = prompt; prompt = undefined;
      if (!p.value.trim() && ['add', 'scan', 'target'].includes(p.kind)) { render(); return; }
      if (p.kind === 'name') {
        prompt = {kind: 'notes', label: 'Ghi chú:', value: repoInfo(config, p.root!).notes, root: p.root, draftName: p.value.trim().slice(0, 120) || path.basename(p.root!)};
        render(); return;
      }
      if (p.kind === 'search') {
        logBrowser.search(p.value.trim()); modal = {title: 'LOGS', lines: [], offset: 0, kind: 'logs'}; render(); return;
      }
      if (p.kind === 'graph-search' && graphBrowser) {
        graphBrowser.search(p.value.trim()); modal = {title: 'GIT GRAPH', lines: [], offset: 0, kind: 'graph'}; render(); return;
      }
      if (p.kind === 'diff-search' && commitBrowser) {
        commitBrowser.search(p.value.trim()); modal = {title: 'COMMIT', lines: [], offset: 0, kind: 'commit'}; render(); return;
      }
      if (p.kind === 'worker-count') {
        await setWorkerCount(Number(p.value.trim())); render(); return;
      }
      if (p.kind === 'protected-branches') {
        await run('Lưu nhánh bảo vệ…', async () => {
          const names = protectedBranchNames(p.value.split(/[\s,;]+/));
          for (const name of names) await git(current() || process.cwd(), ['check-ref-format', '--branch', name]);
          await persist(current => ({...current, protectedBranches: names}));
          for (const picks of selected.values()) for (const name of picks) if (isProtectedBranch(name, names)) picks.delete(name);
          if (settingsBrowser) { settingsBrowser.protectedBranches = names; settingsBrowser.notice = 'Đã lưu nhánh bảo vệ. main/master luôn được giữ.'; }
          saveContextSoon();
          modal = {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'};
        }, 'settings', false);
        render(); return;
      }
      if (p.kind === 'identity' && settingsBrowser) {
        await run(`Lưu ${p.identityKey} (${p.scope})…`, async () => {
          const data = await work('configSet', {root: p.root, scope: p.scope!, key: p.identityKey!, value: p.value, roots: [...config.repos]});
          settingsBrowser!.data = data;
          const values = p.scope === 'global' ? data.global : data.local;
          const actual = values?.[p.identityKey === 'user.name' ? 'name' : 'email'].value;
          settingsBrowser!.notice = actual === p.value.trim() ? `Đã lưu ${p.identityKey} (${p.scope}).` : 'Đã ghi cấu hình; include có thể ghi đè. Nhấn i xem nguồn.';
          modal = {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'};
        }, 'settings');
        render(); return;
      }
      await run('Lưu cấu hình…', async () => {
        if (p.kind === 'add') await addRepos([p.value.trim()]);
        if (p.kind === 'scan') {
          const roots = await scanRepos(expanded(p.value.trim()));
          if (!roots.length) throw new Error('Không tìm thấy repo trong phạm vi 2 cấp thư mục.');
          await addRepos(roots);
        }
        if (p.kind === 'target' || p.kind === 'repo-target') {
          const target = p.value.trim();
          assertMergeTarget(target || config.target, config.protectedBranches);
          if (target) await git(p.root || current() || process.cwd(), ['check-ref-format', '--branch', target]);
          if (p.kind === 'repo-target') await persist(current => updateRepoInfo(current, p.root!, {target: target || undefined}));
          else await persist(current => ({...current, target}));
          for (const root of config.repos) selected.get(root)?.delete(targetFor(root));
          saveContextSoon();
          log(`Đổi nhánh đích thành ${target || 'kế thừa mặc định'}`, {repo: p.root, action: 'target.change'});
          if (settingsBrowser && modal?.kind === 'settings') {
            settingsBrowser.configure({workerCount: config.workerCount, target: config.target, repoTarget: current() ? config.metadata?.[current()!]?.target : undefined, cacheEnabled: config.cacheEnabled, mouseEnabled: config.mouseEnabled, protectedBranches: config.protectedBranches});
            settingsBrowser.notice = 'Đã lưu nhánh merge đích.';
          }
        }
        if (p.kind === 'notes') {
          await persist(current => updateRepoInfo(current, p.root!, {name: p.draftName!, notes: p.value.trim().slice(0, 1000)}));
          log('Đã lưu tên hiển thị và ghi chú', {repo: p.root, action: 'repo.edit', level: 'success'});
        }
      }, modal?.kind === 'settings' ? 'settings' : undefined, p.kind === 'add' || p.kind === 'scan');
    } else if (str && !key.ctrl && !key.meta && !['left', 'right', 'up', 'down', 'delete', 'home', 'end', 'tab'].includes(key.name || '')) prompt.value = (prompt.value + safe(str)).slice(0, 1000);
    render(); return;
  }
  if (modal) {
    if (modal.kind === 'settings' && settingsBrowser) {
      const browser = settingsBrowser;
      if (str === 'o' || str === 'd') { browser.section = str === 'o' ? 'app' : 'git'; browser.notice = ''; render(); return; }
      if (browser.section === 'app') {
        if (key.name === 'escape') modal = undefined;
        else if (key.name === 'up' || str === 'k') browser.appCursor = Math.max(0, browser.appCursor - 1);
        else if (key.name === 'down' || str === 'j') browser.appCursor = Math.min(5, browser.appCursor + 1);
        else if (key.name === 'left' || key.name === 'right') {
          const change = browser.adjustApp(key.name === 'left' ? -1 : 1);
          if (change?.key === 'workerCount') await setWorkerCount(change.value);
          else if (change) await setToggle(change.key, change.value);
        }
        else if (str === '+' || str === '-' || str === '=') { browser.appCursor = 0; await setWorkerCount(Math.max(1, Math.min(4, browser.workerCount + (str === '-' ? -1 : 1)))); }
        else if (str === 'w') editAppSetting(0);
        else if (str === 't') editAppSetting(1);
        else if (str === 'b') editAppSetting(2);
        else if (str === 'p') editAppSetting(5);
        else if (str === 'c' || (key.name === 'return' && browser.appCursor === 3)) await setToggle('cacheEnabled');
        else if (str === 'm' || (key.name === 'return' && browser.appCursor === 4)) await setToggle('mouseEnabled');
        else if (key.name === 'return') editAppSetting();
        else if (str === 'u' && current()) {
          assertMergeTarget(config.target, config.protectedBranches);
          await persist(currentConfig => updateRepoInfo(currentConfig, current()!, {target: undefined}));
          selected.get(current()!)?.delete(targetFor()); saveContextSoon();
          browser.repoTarget = undefined; browser.notice = `Repo dùng nhánh mặc định: ${config.target}`;
        }
        render(); return;
      }
      if (key.name === 'escape') modal = undefined;
      else if (key.name === 'up' || key.name === 'down' || str === 'j' || str === 'k') browser.cursor = browser.cursor ? 0 : 1;
      else if (key.name === 'tab' || key.name === 'left' || key.name === 'right') browser.choose(browser.scope === 'global' ? 'local' : 'global');
      else if (str === 'g') browser.choose('global');
      else if (str === 'l') browser.choose('local');
      else if (key.name === 'return') editIdentity();
      else if (str === 'n') editIdentity('user.name');
      else if (str === 'e') editIdentity('user.email');
      else if (str === 'r') await openSettings();
      else if (str === 'u' && browser.scope === 'local' && browser.data.root) {
        const root = browser.data.root;
        modal = {title: 'Dùng danh tính Git kế thừa?', lines: [root, '', 'Xóa user.name và user.email trực tiếp trong cấu hình local của repo.',
          'Git sẽ dùng cấu hình còn lại (global/system/include).', 'Nhấn y để thực hiện, Esc quay lại Settings.'], offset: 0, confirm: true, backToSettings: true,
          action: async () => {
            browser.data = await work('configInherit', {root});
            browser.notice = browser.data.local?.name.value || browser.data.local?.email.value ? 'Đã bỏ khóa trực tiếp; include vẫn còn. Nhấn i xem nguồn.' : 'Đã xóa khóa local; Git dùng cấu hình kế thừa.';
            modal = {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'};
          }};
      } else if (str === 'i' || str === '?') {
        const {data} = browser;
        modal = {title: 'SETTINGS · nguồn cấu hình Git', offset: 0, backToSettings: true, lines: [
          gitVersion, `Repo: ${data.root || '(chưa chọn)'}`, `Phạm vi chỉnh sửa: ${browser.scope}`, '',
          ...(['global', 'local', 'effective'] as const).flatMap(scope => {
            const values = data[scope];
            return values ? [scope.toUpperCase(), `user.name: ${values.name.value || '(trống)'}`, `Nguồn: ${values.name.origin || '(chưa có)'}`,
              `user.email: ${values.email.value || '(trống)'}`, `Nguồn: ${values.email.origin || '(chưa có)'}`, ''] : [];
          }),
          data.localError || '', 'Enter/n/e: chỉnh và lưu từng trường. g/l/Tab: chọn global hoặc local.',
          'Global là mặc định của người dùng hiện tại; cấu hình riêng có thể ghi đè.',
          'u ở local: bỏ khóa riêng và dùng cấu hình kế thừa. Danh tính áp dụng cho commit mới.',
          `Cấu hình ứng dụng: ${file}`, `Log: ${journal.file}`, `Nhánh đích: ${config.target}`,
        ]};
      }
      render(); return;
    }
    if (modal.kind === 'commit' && commitBrowser) {
      const browser = commitBrowser, {data} = browser;
      if (key.name === 'escape' || key.name === 'backspace') modal = graphBrowser ? {title: 'GIT GRAPH', lines: [], offset: 0, kind: 'graph'} : undefined;
      else if (key.name === 'tab') browser.focus = browser.focus ? 0 : 1;
      else if (key.name === 'up' || str === 'k') browser.move(-1);
      else if (key.name === 'down' || str === 'j') browser.move(1);
      else if (key.name === 'pageup') browser.move(-10);
      else if (key.name === 'pagedown') browser.move(10);
      else if (key.name === 'home') browser.jump(false);
      else if (key.name === 'end') browser.jump(true);
      else if (key.name === 'left' || str === 'h') browser.horizontal = Math.max(0, browser.horizontal - 8);
      else if (key.name === 'right' || str === 'l') browser.horizontal += 8;
      else if (str === 'n') { browser.focus = 1; browser.nextMatch(1); }
      else if (str === 'N') { browser.focus = 1; browser.nextMatch(-1); }
      else if (str === '/') prompt = {kind: 'diff-search', label: browser.focus ? 'Tìm trong diff:' : 'Tìm file:', value: browser.focus ? browser.diffQuery : browser.fileQuery};
      else if (str === 'r' && browser.loadedIndex >= 0) await loadCommitFile(browser.loadedIndex);
      else if (str === '0') { browser.fileQuery = ''; browser.diffQuery = ''; browser.fileCursor = 0; browser.notice = ''; }
      else if (key.name === 'return' && browser.focus === 0 && browser.selectedFile) { const index = browser.selectedFile.index; browser.focus = 1; await loadCommitFile(index); }
      else if (str === 'i') modal = {title: `COMMIT INFO · ${data.shortSha}`, offset: 0, backToCommit: true, lines: [
        `SHA: ${data.sha}`, `Tác giả: ${data.author} <${data.email}>`, `Ngày: ${data.date}`,
        `Parents: ${data.parents.join(', ') || '(root commit)'}`, data.parents.length > 1 ? 'Merge commit: diff so với parent đầu tiên.' : '',
        '', 'MESSAGE', data.body, '', `FILES · ${data.files.length}`,
        ...data.files.map(file => `${file.status} ${file.oldPath ? file.oldPath + ' → ' : ''}${file.path}`),
      ].flatMap(line => line.split('\n'))};
      else if (str === '?') modal = {title: 'COMMIT DIFF · phím tắt', offset: 0, backToCommit: true, lines: [
        'Tab: chuyển danh sách file / nội dung diff. ↑↓, PgUp/PgDn, Home/End: di chuyển.',
        'Enter ở danh sách file: mở diff. ←→ hoặc h/l: cuộn ngang phần code.',
        'Xanh: dòng thêm (+), đỏ: dòng xóa (−). Hai cột số là dòng cũ / dòng mới.',
        'A file mới, M chỉnh sửa, D xóa, R đổi tên. File binary hiển thị thông báo thay vì diff văn bản.',
        '/: tìm file hoặc nội dung theo cột đang mở. n/N: kết quả diff tiếp/trước. 0: bỏ tìm kiếm.',
        'i: message đầy đủ, tác giả, SHA, parents và danh sách file. r: đọc lại diff.',
        'Merge commit được so với parent đầu tiên; root commit hiển thị các file mới.',
        'Esc/Backspace: quay lại graph, giữ nguyên commit đã chọn. Màn hình chỉ đọc dữ liệu commit.',
      ]};
      render(); return;
    }
    if (modal.kind === 'graph' && graphBrowser) {
      const browser = graphBrowser, {data} = browser;
      if (key.name === 'escape') modal = undefined;
      else if (key.name === 'tab') browser.focus = browser.focus ? 0 : 1;
      else if (key.name === 'up' || str === 'k') browser.move(-1);
      else if (key.name === 'down' || str === 'j') browser.move(1);
      else if (key.name === 'pageup') browser.move(-8);
      else if (key.name === 'pagedown') browser.move(8);
      else if (key.name === 'home') browser.jump(false);
      else if (key.name === 'end') browser.jump(true);
      else if (key.name === 'left' || str === 'h') browser.horizontal = Math.max(0, browser.horizontal - 6);
      else if (key.name === 'right' || str === 'l') browser.horizontal += 6;
      else if (str === 'v') browser.cycleBranches();
      else if (str === 'n') { browser.focus = 1; browser.nextMatch(1); }
      else if (str === 'N') { browser.focus = 1; browser.nextMatch(-1); }
      else if (str === '/') prompt = {kind: 'graph-search', label: browser.focus ? 'Tìm commit (SHA/message/tác giả):' : 'Tìm branch:', value: browser.focus ? browser.commitQuery : browser.branchQuery};
      else if (str === 'r') await loadGraph(data.root, data.ref, data.limit, true);
      else if (str === 'a') { browser.branchQuery = ''; browser.branchCursor = 0; await loadGraph(data.root, undefined, data.limit); }
      else if (str === '+' || str === '=') {
        if (data.limited && data.limit < 1000) await loadGraph(data.root, data.ref, Math.min(1000, data.limit * 2), true);
        else browser.notice = data.limited ? 'Đang hiển thị giới hạn 1.000 commit. Chọn branch để thu hẹp lịch sử.' : 'Đã hiển thị toàn bộ lịch sử trong phạm vi này.';
      } else if (key.name === 'return') {
        if (browser.focus === 0) { browser.focus = 1; browser.horizontal = 0; await loadGraph(data.root, browser.selectedBranch.ref, data.limit); }
        else if (browser.selectedCommit) {
          const commit = browser.selectedCommit;
          await loadCommit(data.root, commit.sha);
        }
      } else if (str === '?') modal = {title: 'GIT GRAPH · phím tắt', offset: 0, backToGraph: true, lines: [
        'Tab: chuyển cột branch / lịch sử. ↑↓ hoặc j/k: chọn branch hoặc commit.',
        'Enter ở branch: lọc lịch sử theo nhánh. Enter ở commit: xem tác giả, message đầy đủ và file thay đổi.',
        'L = local, R = remote, L/R = local và remote đồng nhất. HEAD = hiện tại; ◆ = merge commit.',
        'a: xem tất cả branch. v: đổi loại branch local / remote / tất cả.',
        '/: tìm branch hoặc tìm commit theo cột đang mở. n/N: kết quả commit tiếp/trước.',
        '←→ hoặc h/l: cuộn ngang. PgUp/PgDn, Home/End: di chuyển nhanh.',
        '+: tải thêm lịch sử, từ 200 đến tối đa 1.000 commit. r: tải lại.',
        'Màn hình chỉ đọc: chọn branch không checkout, không thay đổi working tree.',
        'Esc: quay lại workspace. Chi tiết commit giữ nguyên vị trí khi quay lại graph.',
      ]};
      render(); return;
    }
    if (modal.kind === 'menu') {
      if (key.name === 'escape') modal = undefined;
      else if (key.name === 'up') modal.offset--;
      else if (key.name === 'down') modal.offset++;
      else if (key.name === 'return') {
        const action = modal.menu?.[modal.offset]; modal = undefined;
        if (action) await input(action.key, {name: action.key});
      }
      render(); return;
    }
    if (modal.kind === 'logs') {
      const pageSize = visibleLogRows;
      if (key.name === 'escape') modal = undefined;
      else if (key.name === 'up' || str === 'k') logBrowser.move(-1);
      else if (key.name === 'down' || str === 'j') logBrowser.move(1);
      else if (key.name === 'pageup') logBrowser.move(-pageSize);
      else if (key.name === 'pagedown') logBrowser.move(pageSize);
      else if (key.name === 'home') logBrowser.jump(false);
      else if (key.name === 'end') logBrowser.jump(true);
      else if (key.name === 'return' && logBrowser.selected) logDetails(logBrowser.selected);
      else if (str === 'r') logBrowser.cycleRepo(config.repos);
      else if (str === 'v') logBrowser.cycleLevel();
      else if (str === 'e') logBrowser.toggleErrors();
      else if (str === 's') logBrowser.toggleSession();
      else if (str === 'f') logBrowser.toggleLive();
      else if (str === '0') logBrowser.resetFilters();
      else if (str === '/') prompt = {kind: 'search', label: 'Tìm log:', value: logBrowser.filter.query || ''};
      else if (str === 'p') modal = {title: 'LOG STORAGE', offset: 0, backToLogs: true, lines: [
        `Tệp: ${journal.file}`, `Định dạng: JSONL · UTF-8`, `Xoay vòng: ${journal.maxBytes / 1024 / 1024} MiB/tệp · 3 tệp`,
        `TUI nạp tối đa: ${journal.maxEntries} bản ghi gần nhất`, `Phiên hiện tại: ${journal.session}`,
        journal.error || 'Log được ghi tự động; khi thoát, ứng dụng chờ ghi xong trước khi đóng.',
      ]};
      render(); return;
    }
    if (key.name === 'escape' || (!modal.confirm && key.name === 'return')) modal = modal.backToLogs ? {title: 'LOGS', lines: [], offset: 0, kind: 'logs'} : modal.backToGraph ? {title: 'GIT GRAPH', lines: [], offset: 0, kind: 'graph'} : modal.backToCommit ? {title: 'COMMIT', lines: [], offset: 0, kind: 'commit'} : modal.backToSettings ? {title: 'SETTINGS', lines: [], offset: 0, kind: 'settings'} : undefined;
    else if (key.name === 'up') modal.offset--;
    else if (key.name === 'down') modal.offset++;
    else if (key.name === 'pageup') modal.offset -= 8;
    else if (key.name === 'pagedown') modal.offset += 8;
    else if (str === 'y' && modal.action) { const action = modal.action; modal = undefined; await run('Đang thực thi…', action); }
    render(); return;
  }
  const root = current();
  if (key.name === 'return' && root && !pane) modal = {title: `ACTIONS · ${label(root)}`, lines: [], offset: 0, kind: 'menu', menu: [
    {label: 'Merge các nhánh vào nhánh đích         m', key: 'm'},
    {label: 'Đồng bộ tất cả remote                 f', key: 'f'},
    {label: 'Kiểm tra kết nối Git                  c', key: 'c'},
    {label: 'Xem thông tin repo                    i', key: 'i'},
    {label: 'Xem Git graph                        g', key: 'g'},
    {label: 'Sửa tên hiển thị và ghi chú            e', key: 'e'},
    {label: 'Xem log của repo                      L', key: 'L'},
    {label: 'Bỏ repo khỏi danh sách                x', key: 'x'},
  ]};
  else if (key.name === 'tab' || key.name === 'left' || key.name === 'right') pane = pane ? 0 : 1;
  else if (key.name === 'up' || str === 'k') { if (pane) branchCursor = Math.max(0, branchCursor - 1); else { repoCursor = Math.max(0, repoCursor - 1); branchCursor = 0; } }
  else if (key.name === 'down' || str === 'j') { if (pane) branchCursor = Math.min(Math.max(0, branches().length - 1), branchCursor + 1); else { repoCursor = Math.min(Math.max(0, config.repos.length - 1), repoCursor + 1); branchCursor = 0; } }
  else if (key.name === 'space' && root) {
    if (!pane) { if (checked.has(root)) checked.delete(root); else checked.add(root); }
    else {
      const name = branches()[branchCursor]?.name;
      const picks = selected.get(root);
      if (name && picks && !isProtectedBranch(name, config.protectedBranches)) { if (picks.has(name)) picks.delete(name); else picks.add(name); }
    }
  } else if (str === 'v') {
    if (!pane) { if (checked.size === config.repos.length) checked.clear(); else config.repos.forEach(r => checked.add(r)); }
    else if (root) {
      const allowed = branches().filter(branch => !isProtectedBranch(branch.name, config.protectedBranches));
      selected.set(root, selected.get(root)?.size === allowed.length ? new Set() : new Set(allowed.map(branch => branch.name)));
    }
  } else if (str === 'a') prompt = {kind: 'add', label: 'Đường dẫn repo:', value: ''};
  else if (str === 's') prompt = {kind: 'scan', label: 'Thư mục quét:', value: ''};
  else if (str === 't') prompt = current() ? {kind: 'repo-target', label: 'Nhánh đích repo (trống = kế thừa):', value: targetFor(), root: current()}
    : {kind: 'target', label: 'Nhánh merge mặc định:', value: config.target};
  else if (str === 'r') await run('Đọc trạng thái Git…', refresh);
  else if (str === 'e' && root) prompt = {kind: 'name', label: 'Tên hiển thị:', value: repoInfo(config, root).name, root};
  else if (str === 'i' && root) details(root);
  else if (str === 'g' && root) await loadGraph(root, undefined, 200, false, true);
  else if (str === 'c' && root) checkRepos([root]);
  else if (str === 'C') checkRepos(config.repos);
  else if (str === 'w') modal = {title: 'WORKERS · trạng thái trực tiếp', lines: [], offset: 0, kind: 'workers'};
  else if (str === 'F') await run('Fetch all repositories…', fetchAllRepos);
  else if (str === 'f' && root) await run('Worker đang fetch + fast-forward…', async () => { await work('sync', {roots: [root]}); await metadataQueue; });
  else if (str === 'm' && root) await run('Đồng bộ + lập kế hoạch merge…', () => prepare([root]));
  else if (str === 'b') await run('Đồng bộ batch + lập kế hoạch…', () => prepare(config.repos.filter(r => checked.has(r))));
  else if (str === 'B') await run('Đồng bộ toàn bộ danh sách + lập kế hoạch…', () => prepare([...config.repos]));
  else if (str === 'x' && root) modal = {title: 'Bỏ repo khỏi danh sách?', lines: [root, '', 'Thao tác chỉ sửa cấu hình. Nhấn y để xác nhận.'], offset: 0, confirm: true,
    action: async () => {
      await persist(current => { const metadata = {...current.metadata}; delete metadata[root]; return {...current, repos: current.repos.filter(r => r !== root), metadata}; });
      checked.delete(root); snapshots.delete(root); selected.delete(root); known.delete(root); errors.delete(root);
      log(`Đã bỏ ${root} khỏi danh sách`, {repo: root, action: 'repo.remove'});
    }};
  else if (str === 'A' && root) modal = {title: 'Hủy merge đang chờ?', lines: [root, 'git merge --abort sẽ bỏ các chỉnh sửa xử lý xung đột của merge hiện tại.', 'Nhấn y để xác nhận.'], offset: 0, confirm: true, action: async () => { await work('abort', {root}); }};
  else if (str === 'l') showLogs();
  else if (str === 'L' && root) showLogs(root);
  else if (str === '?') message('KEYBOARD · trợ giúp', [
    '1 Workspace · 2 Graph · 3 Logs · 4 Workers · 5 Settings · Ctrl+P menu lệnh.',
    'Settings: ↑↓ chọn, ←→ đổi worker/trạng thái; w worker, t/b đích, p nhánh bảo vệ.',
    'Settings Git (d): g global / l local, n tên, e email, Enter sửa, u bỏ local, i xem nguồn.',
    'Chuột: trái chọn/thực hiện, phải quay lại (Esc), nhấp đúp để mở, cuộn từng cột.',
    'Tab / ← → : chuyển cột. ↑ ↓ / j k : chọn repo hoặc nhánh.',
    'Space : bật/tắt repo trong batch hoặc nhánh nguồn. v : chọn/bỏ tất cả.',
    'a : thêm repo bằng đường dẫn. s : quét thư mục (tối đa 2 cấp).',
    'f : fetch + fast-forward repo hiện tại. F : fetch tất cả repo, giữ nguyên branch/working tree.',
    'Enter : menu thao tác repo. m : merge repo. b : repo đã chọn. B : tất cả repo.',
    'Nhánh remote mới được tạo local; chỉ nhánh không được bảo vệ mới tự chọn để merge.',
    'main/master luôn PROTECTED: chỉ xem/pull, không làm nguồn hoặc đích merge; không push.',
    'Ưu tiên origin khi nhiều remote có cùng tên nhánh mới.',
    'Nhánh phân kỳ/upstream bị xóa/working tree bẩn: dừng, không reset.',
    't : đổi đích repo; trống để kế thừa. r : tải lại. e : sửa tên/ghi chú. i : thông tin repo.',
    'c / C : kiểm tra kết nối repo / toàn bộ. g : graph với branch local/remote.',
    'Trong graph: Tab cột, Enter chọn branch/xem commit, / tìm, + tải thêm, ? phím tắt.',
    'Trong commit: Tab chọn file/diff, Enter mở file, i message đầy đủ, / tìm, Esc trở lại graph.',
    'w : tình trạng worker và hàng đợi. Worker chỉ chạy trong phiên TUI.',
    'l / L : bảng log tất cả / repo. Enter xem chi tiết, r repo, v mức, / tìm.',
    'Trong log: s phiên hiện tại, f live/tạm dừng, 0 bỏ lọc, p xem tệp log.',
    'A : hủy merge đang chờ. x : bỏ repo khỏi danh sách cấu hình.',
    'Xung đột: dừng batch. Dùng Git giải quyết + commit, hoặc A để abort.',
    'Sau lỗi batch, chọn repo báo MERGE_HEAD ở cột trái để abort.',
    'Merge thành công trước lỗi được giữ nguyên. Không tự push.',
    'Không chạy Git ghi vào cùng repo từ ứng dụng khác trong lúc tác vụ chạy.',
    `Cấu hình: ${file}`, `Log: ${journal.file}`, 'q / Ctrl+C : đợi tác vụ, lưu log rồi dừng worker và thoát.',
  ].join('\n'));
  saveContextSoon(); render();
}

const keyboard = new PassThrough();
emitKeypressEvents(keyboard);
terminalInput = new TerminalInput(text => { keyboard.write(text); }, event => { void mouseInput(event).catch(inputError); });
process.stdin.setRawMode(true);
process.stdout.write('\x1b[?1049h\x1b[?25l\x1b[2J' + (config.mouseEnabled === false ? mouseOff : mouseOn));
keyboard.on('keypress', (str: string | undefined, key: Key) => { lastClick.time = 0; void input(str, key).catch(inputError); });
process.stdin.on('data', (chunk: Buffer) => terminalInput?.feed(chunk));
process.stdout.on('resize', render);
process.on('SIGINT', requestQuit);
process.on('SIGTERM', requestQuit);
process.on('exit', cleanup);
const ticker = setInterval(() => { if (busy || shuttingDown || pool.hasWork || modal?.kind === 'workers') { frame++; render(); } }, 140);
ticker.unref();
await run('Mở workspace…', async () => {
  if (config.repos.some(root => !config.metadata?.[root])) await persist(current => {
    let next = current; for (const root of current.repos) next = updateRepoInfo(next, root, {}); return next;
  });
  if (paths.length) await addRepos(paths);
  for (const input of scans) await addRepos(await scanRepos(expanded(input)));
  if (!startWithLogs && !startWithSettings) checkRepos(config.repos);
  log(`Workspace sẵn sàng · đích ${config.target}`);
});
if (startWithLogs && !exiting && !shuttingDown) { showLogs(); render(); }
else if (startWithSettings && !exiting && !shuttingDown) await openSettings();

#!/usr/bin/env node
import {emitKeypressEvents} from 'node:readline';
import type {Key} from 'node:readline';
import {PassThrough} from 'node:stream';
import path from 'node:path';
import {homedir} from 'node:os';
import {writeSync} from 'node:fs';
import {assertMergeTarget, git, isProtectedBranch, protectedBranchNames, repository} from './git.ts';
import type {RepoStatus} from './git.ts';
import {configFile, configStamp, loadConfig, recentLimit, mergeTarget, parseConfig, repoInfo, scanRepos, updateConfigFile, updateRepoInfo, updateRepoInfos, updateWorkspaceContext} from './store.ts';
import type {ConfigStamp, RepoInfo} from './store.ts';
import type {Config} from './store.ts';
import {align, canvas, color as c, fit, formatTime, keycap, locale, shortPath, ListViewport, panel, panelWidth, plain, safe, setRendering, stackPanels, surface, width} from './screen.ts';
import {activity, ago, branchLabel, branchRow, flowButtons, footerActions, header, repositoryRows, workerView} from './views.ts';
import {appVersion} from './version.ts';
import {helpText} from './help-text.ts';
import {parseArguments} from './cli-args.ts';
import {displayName, filterCycle, groupName, matchesFilter, needsAttention as attention, repoFilterLabel as filterLabel} from './repo-state.ts';
import type {RepoFilter, RepoSignals} from './repo-state.ts';
import {startRepository} from './startup.ts';
import {mergePreview} from './merge-preview.ts';
import type {CliArguments} from './cli-args.ts';
import {MouseMap, TerminalInput, mouseOn, mouseOff, pasteOn, pasteOff} from './mouse.ts';
import type {MouseEvent} from './mouse.ts';
import {RenderQueue, TerminalFrame} from './terminal-render.ts';
import {loadStatusCache, saveStatusCache} from './cache.ts';
import {GraphBrowser, renderGraph, renderRepoSwitcher} from './graph-view.ts';
import type {GraphBranch, GraphTag} from './git-graph.ts';
import type {BranchSelection} from './git-branches.ts';
import {CommitBrowser, renderCommit} from './commit-view.ts';
import {SettingsBrowser, languageRow, lastAppRow, nextLanguage, renderSettings, toggleRows} from './settings-view.ts';
import type {ToggleKey} from './settings-view.ts';
import {gitProblemLines, probeGit} from './git-runtime.ts';
import type {IdentityKey, IdentityScope} from './git-identity.ts';
import {Journal, journalPath, redact} from './journal.ts';
import type {LogContext, LogEntry} from './journal.ts';
import {LogBrowser, renderLogs} from './log-view.ts';
import {WorkerPool} from './pool.ts';
import type {Kind, Payloads, Results} from './work.ts';
import {actionButtons, actions, contextActions, disabledReason, validateBindings} from './actions.ts';
import type {ActionContext, ActionState} from './actions.ts';
import {ActivityGate, Navigation} from './navigation.ts';
import {InspectBrowser, renderInspect, inspectTitles, inspectButtons} from './inspect-view.ts';
import {inspectInput} from './inspect-controller.ts';
import type {Comparison, InspectKind} from './git-inspect.ts';
import type {GitOperation} from './git-operations.ts';
import {operationLabels} from './git-operations.ts';
import {copyText, externalDiff, launchFolder, openEditor, openFolder, openUrl, pullRequestUrl} from './external-tools.ts';
import {exportWorkspace, importWorkspace, listPresets, readBundle, savePreset} from './profiles.ts';
import {text as uiText} from './ui-text.ts';
import {DialogCache, renderDialog} from './dialog-view.ts';
import type {DialogModel} from './dialog-view.ts';
import {queryMatcher} from './search.ts';
import {language, languageNames, onLanguageChange, setLanguage, startupLanguage, t} from './i18n.ts';
import type {Language} from './i18n.ts';

const argv = process.argv.slice(2);
const testDriver = process.env.KAPYGIT_TEST_DRIVER === '1';
if (testDriver && !argv.includes('--config')) throw new Error('Test driver requires an isolated --config file.');
function startupError(message: string): never {
  // Fatal startup diagnostics must reach pipes too, before process.exit.
  writeSync(process.stderr.fd, message + '\n');
  process.exit(1);
}
if (argv.includes('--help') || argv.includes('-h')) {
  console.log(helpText(language()));
  process.exit(0);
}
if (argv.includes('--version')) { console.log(appVersion); process.exit(0); }
const gitStatus = await probeGit();
if (gitStatus.state !== 'ready') {
  const lines = gitProblemLines(gitStatus);
  if (process.stdout.isTTY && process.stdin.isTTY) {
    const size = Math.max(32, Math.min(92, (process.stdout.columns || 80) - 2));
    const text = wrapped(lines, size - 4);
    startupError(panel(t('GIT CHƯA SẴN SÀNG'), text, size, text.length + 3, true).join('\n'));
  } else startupError(t`Kapybara Git · Git chưa sẵn sàng\n\n${lines.join('\n')}`);
}
const gitVersion = gitStatus.version;
if (argv.includes('--diagnostics')) {
  console.log(JSON.stringify({application: 'Kapybara Git', command: 'kapygit', version: appVersion, node: process.versions.node, platform: process.platform, arch: process.arch, git: gitVersion, memory: process.memoryUsage()}, null, 2));
  process.exit(0);
}
if ((!process.stdin.isTTY || !process.stdout.isTTY) && !testDriver) {
  startupError(t('Kapybara Git cần terminal tương tác (TTY). Chạy npm start trong terminal; --help để xem hướng dẫn.'));
}

let parsed: CliArguments;
try { parsed = parseArguments(argv); } catch (error) { startupError(error instanceof Error ? error.message : String(error)); }
const file = parsed.config || configFile;
const {logs: startWithLogs, settings: startWithSettings, workspace: startWithWorkspace, paths, scans} = parsed;
// run.bat's caller folder; dropped at once so shells and tools opened from the TUI do not inherit it.
const startDirectory = process.env.KAPYGIT_START_DIR || process.cwd();
delete process.env.KAPYGIT_START_DIR;

type MenuItem = {label: string; key?: string; action?: () => void | Promise<void>};
type Modal = {title: string; lines: string[]; offset: number; cursor?: number; jobId?: string; action?: () => Promise<void>; confirm?: boolean; kind?: 'logs' | 'workers' | 'graph' | 'commit' | 'settings' | 'menu' | 'inspect'; browser?: InspectBrowser; menu?: MenuItem[]; parent?: Modal; query?: string; repoPicker?: boolean; commandContext?: ActionContext; backToLogs?: boolean; primary?: string; danger?: boolean; done?: string; backToGraph?: boolean; backToCommit?: boolean; backToSettings?: boolean};
type Prompt = {kind: 'add' | 'scan' | 'target' | 'repo-target' | 'worker-count' | 'protected-branches' | 'name' | 'notes' | 'group' | 'repo-name' | 'search' | 'graph-search' | 'diff-search' | 'identity' | 'tag-name' | 'tag-message' | 'branch-name' | 'branch-rename' | 'history-path' | 'inspect-search' | 'repo-search' | 'tool-value'; label: string; value: string; cursor?: number; error?: string; root?: string; sha?: string; draftName?: string; scope?: IdentityScope; identityKey?: IdentityKey; origin?: number; accept?: (value: string) => void | Promise<void>};
let config: Config;
let savedStamp: ConfigStamp | undefined = await configStamp(file);
const testSaveDelay = testDriver ? Math.min(2000, Number(process.env.KAPYGIT_TEST_SAVE_DELAY_MS) || 0) : 0;
try { config = await loadConfig(file); }
catch (error) { startupError(String(error)); }
setRendering(config);
let recentCommands: readonly string[] = config.recentCommands || [];
// --lang / KAPYGIT_LANG decide this run; otherwise the saved choice applies.
if (!startupLanguage() && config.language) setLanguage(config.language);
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
let repoCursor = 0, branchCursor = 0, pane: 0 | 1 | 2 = 0, busy = '', frame = 0;
const repoViewport = new ListViewport(), branchViewport = new ListViewport();
repoCursor = Math.max(0, config.repos.indexOf(config.activeRepo || ''));
let modal: Modal | undefined, prompt: Prompt | undefined, exiting = false, quitPending = false, shuttingDown = false;
let dialogOwner: Modal | Prompt | undefined, dialogFocus = 0, dialogOffset = 0;
let dialogCache = new DialogCache();
let dialogBackdrop: {owner: Modal | Prompt; key: string; lines: string[]} | undefined;
let activeForm: {prompt: Prompt; parent?: Modal} | undefined;
let previousScreen = '';
let outputBlocked = false;
const renderQueue = new RenderQueue(renderNow, 16), terminalFrame = new TerminalFrame();
let previousDriverBusy: boolean | undefined;
let driverInputRevision = 0, previousDriverInputRevision = -1;
let metadataPending = 0;
let externalActive = false;
let ignoredKey = '';
type NoticeLevel = 'info' | 'success' | 'error';
// One-shot status-line message, cleared by the next key. Every screen reports feedback here.
let notice = '', noticeLevel: NoticeLevel = 'info';
let repoFilter: RepoFilter = config.repoFilter || 'all';
// Change epoch of each repo when its status was last requested; a later write job makes it stale.
const readEpochs = new Map<string, number>();
let statusReads = 0;
let visibleLogRows = 1;
let mouseMap = new MouseMap(pressKey);
let terminalInput: TerminalInput | undefined;
let lastClick = {x: -1, y: -1, time: 0};
const journal = new Journal(journalPath(file), {onChange: () => render()});
const logBrowser = new LogBrowser(journal);
let graphBrowser: GraphBrowser | undefined;
const graphRepos = new Map<string, GraphBrowser>();
let inspectBrowser: InspectBrowser | undefined;
let comparison: Comparison | undefined;
let markedRef: {root: string; sha: string; label: string} | undefined;
const activityGate = new ActivityGate();
const navigation = new Navigation<Modal>();
let viewRevision = 0;
let commitBrowser: CommitBrowser | undefined;
let settingsBrowser: SettingsBrowser | undefined;
try { await journal.load(); } catch (error) { journal.error = t`Không đọc được log: ${String(error)}`; }
const pool = new WorkerPool({
  size: config.workerCount ?? 2,
  onLog: (text, context) => log(text, context),
  onMetadata: (root, patch) => {
    metadataPending++;
    metadataQueue = metadataQueue.then(async () => { if (config.repos.includes(root)) { await persist(current => updateRepoInfo(current, root, patch)); render(); } })
      .catch(error => { log(t`Không lưu được thông tin repo: ${String(error)}`, {repo: root, level: 'error', action: 'storage'}); })
      .finally(() => { metadataPending--; render(); });
  },
  onChange: () => render(),
});
// Every frame is rebuilt from translated text; cached dialog backdrops are dropped so nothing stale remains.
onLanguageChange(next => { pool.setLanguage(next); dialogBackdrop = undefined; dialogCache = new DialogCache(); previousScreen = ''; render(true); });
const current = () => config.repos[repoCursor];
type ScreenKind = 'graph' | 'commit' | 'settings' | 'logs' | 'workers';
const screenTitles: Record<ScreenKind, string> = {graph: 'BRANCH', commit: 'COMMIT', settings: 'SETTINGS', logs: 'LOGS', workers: 'WORKERS'};
/** A fresh full-page view; its browser object keeps cursors and data between visits. */
function screen(kind: ScreenKind): Modal { return {title: screenTitles[kind], lines: [], offset: 0, kind}; }
/** Where Esc leads from a dialog: its parent, or the page that opened it. */
function backTarget(value: Modal): Modal | undefined {
  return value.parent || (value.backToLogs ? screen('logs') : value.backToGraph ? screen('graph') : value.backToCommit ? screen('commit') : value.backToSettings ? screen('settings') : undefined);
}
const targetFor = (root = current()) => mergeTarget(config, root);
const branches = () => (snapshots.get(current() || '')?.branches || []).filter(b => b.name !== targetFor());
const expanded = (input: string) => input === '~' ? homedir() : input.startsWith('~/') ? path.join(homedir(), input.slice(2)) : input;
const message = (title: string, text: string) => { modal = {title, lines: redact(text).split('\n'), offset: 0, parent: modal}; };
function log(text: string, context: LogContext = {}) {
  journal.append(text, context);
  render();
}
const stamp = (value?: string) => value ? new Date(value).toLocaleString(locale(), {hour12: false}) : t('Chưa có');
const label = (root: string) => safe(repoInfo(config, root).name);
function renameRepo(root: string) {
  prompt = {kind: 'repo-name', label: t`Tên hiển thị (trống = ${path.basename(root)}):`, value: repoInfo(config, root).name, root};
}
function connection(root: string, runningChecks?: ReadonlySet<string>): {text: string; color: (s: string) => string} {
  if (errors.has(root)) return {text: t('lỗi repo'), color: c.red};
  const running = runningChecks ? runningChecks.has(root) : pool.jobs.some(j => j.kind === 'check' && j.roots.includes(root) && ['queued', 'running'].includes(j.status));
  if (running) return {text: t('đang kiểm tra'), color: c.cyan};
  const conn = config.metadata?.[root]?.connection;
  if (!conn) return {text: t('chưa kiểm tra'), color: c.muted};
  if (!conn.remotes.length) return {text: 'local', color: c.muted};
  return conn.remotes.every(r => r.online) ? {text: 'online', color: c.green} : {text: 'offline', color: c.red};
}
async function work<K extends Kind>(kind: K, payload: Payloads[K], priority = 1): Promise<Results[K]> {
  return pool.submit(kind, payload, priority).promise;
}
function checkRepos(roots: string[]) {
  for (const root of roots) {
    if (pool.jobs.some(j => j.kind === 'check' && j.roots.includes(root) && ['queued', 'running'].includes(j.status))) continue;
    // Network checks yield to status reads so the workspace fills in first on slow remotes.
    void work('check', {roots: [root]}, 0).catch(() => {}).finally(() => render());
  }
}
function showLogs(root?: string) {
  logBrowser.open(root);
  modal = screen('logs');
}
function selectWorkerJob(index: number) {
  if (modal?.kind !== 'workers') return;
  const jobs = pool.jobs.toReversed();
  modal.cursor = Math.max(0, Math.min(jobs.length - 1, index));
  modal.jobId = jobs[modal.cursor]?.id;
}
function workerDetails() {
  if (modal?.kind !== 'workers') return;
  const job = pool.jobs.toReversed()[modal.cursor || 0];
  if (!job) return;
  message(`JOB DETAIL · ${job.kind}`, [t`Trạng thái: ${job.status}`, t`Repo: ${job.roots.map(label).join(', ') || t('Toàn workspace')}`, ...job.roots,
    t`Tạo lúc: ${stamp(new Date(job.createdAt).toISOString())}`, t`Bắt đầu: ${job.startedAt ? stamp(new Date(job.startedAt).toISOString()) : t('Đang chờ')}`,
    t`Hoàn tất: ${job.endedAt ? stamp(new Date(job.endedAt).toISOString()) : t('Chưa hoàn tất')}`, t`Worker: ${job.worker || t('Chưa phân công')}`,
    t`Lệnh Git: ${job.commands ?? 0} · lỗi: ${job.failedCommands ?? 0} · thời gian Git: ${job.gitMs ?? 0} ms`, '', job.message || t('(Chưa có thông báo)')].join('\n'));
}
function logDetails(entry: LogEntry) {
  modal = {title: `LOG DETAIL · ${entry.level.toUpperCase()}`, offset: 0, parent: modal, backToLogs: true, lines: [
    t`Thời gian: ${stamp(entry.timestamp)} (${entry.timestamp})`, t`Mức: ${entry.level.toUpperCase()}`,
    t`Repo: ${entry.repo ? label(entry.repo) : t('Ứng dụng')}`, t`Đường dẫn repo: ${entry.repo || t('(toàn ứng dụng)')}`,
    t`Tác vụ: ${entry.action}`, t`Phiên: ${entry.session}`, `ID: ${entry.id}`, '', t('NỘI DUNG'), entry.message,
  ]};
}
/** Repos whose name, path or notes match, ignoring case and Vietnamese diacritics. */
function repoMatches(query: string): number[] {
  const matches = queryMatcher(query);
  return config.repos.flatMap((root, index) => matches(`${label(root)} ${root} ${repoInfo(config, root).notes} ${repoInfo(config, root).group || ''}`) ? [index] : []);
}
const signals = (root: string): RepoSignals => ({snapshot: snapshots.get(root), failed: errors.has(root), offline: connection(root).text === 'offline', group: config.metadata?.[root]?.group});
const repoFilterLabel = (filter = repoFilter) => filterLabel(filter);
const repoVisible = (root: string, filter = repoFilter) => matchesFilter(filter, signals(root));
function visibleRepos(): number[] {
  return repoFilter === 'all' ? config.repos.map((_, index) => index) : config.repos.flatMap((root, index) => repoVisible(root) ? [index] : []);
}
/** Moves through the filtered list; ±Infinity jumps to its ends. A hidden current repo steps to its visible neighbour. */
function stepRepo(delta: number) {
  const shown = visibleRepos();
  branchCursor = 0;
  if (!shown.length) return;
  let position = shown.indexOf(repoCursor);
  if (position < 0) { const after = shown.findIndex(index => index > repoCursor), next = after < 0 ? shown.length : after; position = delta > 0 ? next - 1 : next; }
  repoCursor = shown[Math.max(0, Math.min(shown.length - 1, Number.isFinite(delta) ? position + delta : delta < 0 ? 0 : shown.length - 1))]!;
}
/** The list filter is a view preference: kept for the next start, never part of exported workspaces' Git state. */
function setRepoFilter(next: RepoFilter) {
  repoFilter = next;
  void persist(current => (current.repoFilter || 'all') === next ? current : {...current, repoFilter: next}).catch(error => log(String(error), {level: 'error', action: 'storage'}));
}
function cycleRepoFilter() {
  const cycle = filterCycle(config.repos.map(root => config.metadata?.[root]?.group));
  setRepoFilter(cycle[(cycle.indexOf(repoFilter) + 1) % cycle.length]!);
  const shown = visibleRepos();
  if (shown.length && !shown.includes(repoCursor)) { repoCursor = shown[0]!; branchCursor = 0; }
  notify(t`Bộ lọc repo: ${repoFilterLabel()} · ${shown.length}/${config.repos.length} repo`);
}
function notify(text: string, level: NoticeLevel = 'info') { notice = text; noticeLevel = level; render(); }
/** The page's own browser notice (graph, commit, settings, inspector) shares the status line. */
function viewNotice(view: Modal | undefined): string {
  const kind = view?.kind;
  return (kind === 'graph' ? graphBrowser?.notice : kind === 'commit' ? commitBrowser?.notice : kind === 'settings' ? settingsBrowser?.notice : kind === 'inspect' ? inspectBrowser?.notice : '') || '';
}
function clearViewNotice(view: Modal | undefined) {
  const kind = view?.kind;
  if (kind === 'graph' && graphBrowser) graphBrowser.notice = '';
  else if (kind === 'commit' && commitBrowser) commitBrowser.notice = '';
  else if (kind === 'settings' && settingsBrowser) settingsBrowser.notice = '';
  else if (kind === 'inspect' && inspectBrowser) inspectBrowser.notice = '';
}
function moveRepoCursor(index: number) {
  // Search and attention jumps may land on a repo the filter hides: show everything again.
  if (repoFilter !== 'all' && config.repos[index] && !repoVisible(config.repos[index]!)) setRepoFilter('all');
  if (index === repoCursor) return;
  repoCursor = index; branchCursor = 0; pane = 0;
  dialogBackdrop = undefined; // The list behind the search dialog moves with each keystroke.
}
function followRepoSearch() {
  if (prompt?.kind !== 'repo-search') return;
  const found = prompt.value.trim() ? repoMatches(prompt.value) : [];
  moveRepoCursor(found[0] ?? prompt.origin ?? repoCursor);
}
function stepRepoMatch(delta: 1 | -1) {
  const found = prompt?.value.trim() ? repoMatches(prompt.value) : [];
  if (!found.length) return;
  const position = found.indexOf(repoCursor);
  moveRepoCursor(found[(position < 0 ? 0 : position + delta + found.length) % found.length]!);
}
/** Repos that need a look: uncommitted changes, ahead/behind, a Git operation, a read error or an offline remote. */
const needsAttention = (root: string) => attention(signals(root));
function jumpToAttention(delta: 1 | -1) {
  const count = config.repos.length;
  for (let step = 1; step <= count; step++) {
    const index = ((repoCursor + delta * step) % count + count) % count;
    if (needsAttention(config.repos[index]!)) { moveRepoCursor(index); notice = ''; return; }
  }
  notify(t('Không có repo nào cần chú ý: tất cả sạch, đồng bộ và online.'), 'success');
}
function details(root: string) {
  const info = repoInfo(config, root), s = snapshots.get(root);
  const branch = s?.branches.find(b => b.current);
  message(`REPO · ${label(root)}`, [
    t`Tên: ${info.name}`, t`Đường dẫn: ${root}`, t`Nhóm: ${info.group || t('Chưa có')}`, t`Ghi chú: ${info.notes || t('Chưa có')}`, '',
    t`Nhánh hiện tại: ${s?.branch || t('Không đọc được')}`, t`Nhánh đích: ${targetFor(root)}`,
    t`Upstream: ${branch?.upstream || t('Chưa có')} · ahead ${branch?.ahead ?? 0} / behind ${branch?.behind ?? 0}`,
    t`Working tree: ${s?.operation || (s ? s.dirty ? t`${s.dirty} thay đổi` : t('sạch') : errors.get(root))}`,
    t`Dữ liệu Git: ${cachedRoots.has(root) ? 'cache · ' : ''}${s?.readAt ? stamp(s.readAt) : t('chờ đọc Git')}`,
    `Local branches: ${s?.branches.length ?? 0}`, t`Remote: ${s?.remotes.join(', ') || t('Chưa có')}`, '',
    t`Thêm lúc: ${stamp(info.addedAt)}`, t`Sync thành công: ${stamp(info.lastSyncAt)}`, t`Merge thành công: ${stamp(info.lastMergeAt)}`,
    t`Kiểm tra kết nối: ${stamp(info.connection?.checkedAt)}`,
    ...(info.connection?.remotes.flatMap(r => [`  ${r.name}: ${r.online ? 'ONLINE' : 'OFFLINE'} · ${r.latencyMs}ms`, ...(r.error ? [r.error] : [])]) || []), '',
    t('e: chỉnh sửa từ dashboard · g: Branch · L: log repo'),
  ].join('\n'));
}
async function loadGraph(root: string, ref?: string, limit = 200, preserveCommit = false, fresh = false) {
  const revision = viewRevision;
  await run(t('Worker đang đọc Git graph…'), async () => {
    // The repo bar shows this repo's status; read it alongside the graph instead of every repo afterwards.
    const [data] = await Promise.all([work('graph', {root, ref, limit, filePath: graphBrowser?.data.root === root && !fresh ? graphBrowser.data.filePath : undefined}), refresh(false, [root])]);
    if (revision !== viewRevision) return;
    if (!graphBrowser || graphBrowser.data.root !== root || fresh) graphBrowser = new GraphBrowser(data);
    else graphBrowser.replace(data, preserveCommit);
    modal = screen('graph');
  });
}
async function switchGraphRepo(root: string) {
  if (busy || !config.repos.includes(root)) return;
  if (root === graphBrowser?.data.root) return;
  if (graphBrowser) graphRepos.set(graphBrowser.data.root, graphBrowser);
  const revision = ++viewRevision, cached = graphRepos.get(root);
  await run(t('Đang chuyển repository…'), async () => {
    const [data] = await Promise.all([work('graph', {root, ref: cached?.data.ref, limit: cached?.data.limit || 200, filePath: cached?.data.filePath}), refresh(false, [root])]);
    if (revision !== viewRevision || !config.repos.includes(root)) return;
    if (cached) { cached.replace(data, true); graphBrowser = cached; }
    else graphBrowser = new GraphBrowser(data);
    graphRepos.set(root, graphBrowser);
    repoCursor = config.repos.indexOf(root); branchCursor = 0;
    comparison = undefined; markedRef = undefined;
    modal = screen('graph');
    saveContextSoon();
  }, 'graph', false);
}
function repoPickerItems(query: string, parent: Modal): MenuItem[] {
  const matches = queryMatcher(query);
  return config.repos.filter(root => matches(`${label(root)} ${root} ${repoInfo(config, root).notes} ${repoInfo(config, root).group || ''}`)).map(root => ({
    label: `${root === graphBrowser?.data.root ? '●' : '○'} ${label(root)} · ${root}`,
    action: async () => { modal = parent; await switchGraphRepo(root); },
  }));
}
function chooseGraphRepo() {
  if (!graphBrowser || modal?.kind !== 'graph') return;
  const parent = modal;
  modal = {title: t('CHỌN REPO · danh sách Workspace'), lines: [], offset: Math.max(0, config.repos.indexOf(graphBrowser.data.root)), kind: 'menu', parent, query: '', repoPicker: true, menu: repoPickerItems('', parent)};
}
async function applyGraphTag<K extends 'tagCreate' | 'tagDelete' | 'tagPush'>(kind: K, payload: Payloads[K]) {
  const revision = viewRevision;
  await work(kind, payload);
  const browser = graphBrowser;
  if (!browser) return;
  browser.replace(await work('graph', {root: browser.data.root, ref: browser.data.ref, limit: browser.data.limit}), true);
  if (revision === viewRevision) modal = screen('graph');
}
async function applyGraphBranch(request: {kind: 'branchCreate'; root: string; name: string; sha: string} | {kind: 'branchDelete'; root: string; branch: GraphBranch}) {
  const revision = viewRevision;
  if (request.kind === 'branchCreate') await work('branchCreate', {...request, protectedBranches: config.protectedBranches});
  else await work('branchDelete', {...request, protectedBranches: config.protectedBranches});
  const browser = graphBrowser;
  if (!browser) return;
  const ref = request.kind === 'branchCreate' || browser.data.ref === request.branch.ref ? undefined : browser.data.ref;
  browser.replace(await work('graph', {root: request.root, ref, limit: browser.data.limit}), true);
  if (request.kind === 'branchCreate') {
    browser.branchQuery = ''; browser.branchMode = 'all'; browser.focus = 0;
    browser.branchCursor = Math.max(0, browser.options.findIndex(option => option.branch?.ref === `refs/heads/${request.name}`));
    browser.commitCursor = Math.max(0, browser.data.commits.findIndex(commit => commit.sha === request.sha));
  }
  if (revision === viewRevision) modal = screen('graph');
}
function deleteGraphBranch() {
  const browser = graphBrowser;
  if (!browser) return;
  const select = (branch: GraphBranch) => {
    const reason = disabledReason(actions.find(action => action.id === 'branch.delete')!, {context: 'graph', hasRepo: true, localBranch: true, protected: isProtectedBranch(branch.name, config.protectedBranches), currentBranch: branch.current, worktree: branch.worktree, merged: branch.merged});
    if (reason) { browser.notice = reason; return; }
    if (isProtectedBranch(branch.name, config.protectedBranches)) { browser.notice = t`${branch.name} là nhánh được bảo vệ, không được xóa.`; return; }
    if (branch.current) { browser.notice = t('Không xóa branch đang checkout. Chọn branch local khác.'); return; }
    modal = {title: t('XÓA BRANCH LOCAL'), offset: 0, backToGraph: true, confirm: true, primary: t('Xóa'), danger: true, done: t`Đã xóa branch local ${branch.name}`,
      lines: [`Repo: ${label(browser.data.root)}`, `Branch: ${branch.name}`, `Commit: ${branch.sha}`, '',
        t('Chỉ xóa branch local; nhánh remote được giữ nguyên.'), t('Git sẽ từ chối nếu branch chưa merge đầy đủ hoặc đang dùng ở worktree khác.')],
      action: () => applyGraphBranch({kind: 'branchDelete', root: browser.data.root, branch})};
  };
  const branch = browser.selectedBranch.branch;
  if (branch) {
    if (branch.kind === 'local') select(branch);
    else browser.notice = t('Dòng R là branch remote. Chọn dòng L hoặc L/R để xóa branch local.');
    return;
  }
  const candidates = browser.data.branches.filter(branch => branch.kind === 'local' && !branch.current && !isProtectedBranch(branch.name, config.protectedBranches));
  if (!candidates.length) { browser.notice = t('Không có branch local phù hợp để xóa.'); return; }
  modal = {title: t('XÓA BRANCH LOCAL · chọn branch'), lines: [], offset: 0, kind: 'menu', backToGraph: true,
    menu: candidates.map(branch => ({label: `${branch.name} · ${branch.sha.slice(0, 8)}`, action: () => select(branch)}))};
}
/** Pull/push preview shared by Workspace and Branch: choose a remote for push, preview, confirm, then reload. */
async function transferBranch(kind: 'pull' | 'push', root: string, branch: BranchSelection, parent: Modal | undefined, reload: () => Promise<void>, returnTo?: 'graph') {
  const revision = viewRevision;
  const preview = async (remote?: string) => {
    const revision = viewRevision;
    const plan = await work('branchTransferPlan', {root, request: {kind, branch, remote}, protectedBranches: config.protectedBranches});
    if (revision !== viewRevision) return;
    confirmAction(`${kind.toUpperCase()} BRANCH`, plan.lines, async () => {
      await work('branchTransferApply', {root, plan, protectedBranches: config.protectedBranches});
      await reload();
    }, parent ?? null, {primary: kind === 'pull' ? 'Pull' : 'Push', done: t`Hoàn tất ${kind} · ${branch.name}`});
  };
  if (kind === 'pull') { await preview(); return; }
  const remotes = await work('tagRemotes', {root});
  if (!remotes.length) throw new Error(t('Repo chưa có remote. Cấu hình git remote add trước khi push.'));
  if (revision !== viewRevision) return;
  modal = {title: t`PUSH ${branch.name} · chọn remote`, kind: 'menu', lines: [], offset: 0, parent,
    menu: remotes.map(remote => ({label: remote.name, action: () => run(t('Đọc đích push…'), () => preview(remote.name), returnTo, false)}))};
}
async function transferGraphBranch(kind: 'pull' | 'push') {
  const browser = graphBrowser, parent = modal;
  if (!browser) return;
  const reason = disabledReason(actions.find(action => action.id === `branch.${kind}`)!, actionState('graph'));
  if (reason) { browser.notice = reason; return; }
  const root = browser.data.root, branch = browser.selectedBranch.branch!;
  await run(t`Chuẩn bị ${kind} branch…`, () => transferBranch(kind, root, branch, parent, async () => {
    browser.replace(await work('graph', {root, ref: browser.data.ref, limit: browser.data.limit, filePath: browser.data.filePath}), true);
  }, 'graph'), 'graph', false);
}
function chooseGraphTag(action: 'delete' | 'push') {
  const browser = graphBrowser;
  if (!browser) return;
  const tags = (browser.data.tags || []).filter(tag => tag.sha === browser.selectedCommit?.sha);
  if (!tags.length) { browser.notice = t('Commit đang chọn chưa có tag. Nhấn c để tạo tag.'); return; }
  const select = async (tag: GraphTag) => {
    const root = browser.data.root, revision = viewRevision;
    if (action === 'delete') {
      modal = {title: t('XÓA TAG LOCAL'), offset: 0, backToGraph: true, confirm: true, primary: t('Xóa'), danger: true, done: t`Đã xóa tag local ${tag.name}`,
        lines: [`Repo: ${label(root)}`, `Tag: ${tag.name}`, `Commit: ${tag.sha}`, '', t('Chỉ xóa tag local. Tag trên remote được giữ nguyên.')],
        action: () => applyGraphTag('tagDelete', {root, tag})};
      return;
    }
    await run(t('Đang đọc remote để push tag…'), async () => {
      const remotes = await work('tagRemotes', {root});
      if (revision !== viewRevision) return;
      if (!remotes.length) {
        modal = {title: 'PUSH TAG', offset: 0, backToGraph: true, lines: [t('Repo chưa có remote. Cấu hình remote bằng git remote add trước khi push tag.')]};
        return;
      }
      modal = {title: t`PUSH ${tag.name} · chọn remote`, lines: [], offset: 0, kind: 'menu', backToGraph: true,
        menu: remotes.map(remote => ({label: remote.name, action: () => {
          modal = {title: 'PUSH TAG', offset: 0, backToGraph: true, confirm: true, primary: 'Push', done: t`Đã push tag ${tag.name} → ${remote.name}`,
            lines: [`Repo: ${label(root)}`, `Tag: ${tag.name}`, `Commit: ${tag.sha}`, `Remote: ${remote.name}`, ...remote.urls.map(url => t`Đích push: ${url}`), '',
              t('Chỉ gửi tag này. Không force, không push branch hoặc các tag khác.')],
            action: () => applyGraphTag('tagPush', {root, tag, remote: remote.name})};
        }}))};
    }, 'graph', false);
  };
  modal = {title: t`${action === 'delete' ? t('XÓA TAG LOCAL') : 'PUSH TAG'} · chọn tag`, lines: [], offset: 0, kind: 'menu', backToGraph: true,
    menu: tags.map(tag => ({label: `${tag.name} · ${tag.kind} · ${tag.sha.slice(0, 8)}`, action: () => select(tag)}))};
}
async function transferWorkspaceBranch(kind: 'pull' | 'push') {
  const root = current(), name = pane === 1 ? branches()[branchCursor]?.name : snapshots.get(current() || '')?.branch;
  const parent = modal;
  if (!root || !name) { message(kind.toUpperCase(), t('Chọn repo và branch local trước.')); return; }
  await run(t`Chuẩn bị ${kind} · ${name}…`, async () => {
    const state = await work('status', {root}), branch = state.branches.find(branch => branch.name === name);
    if (!branch) throw new Error(t('Branch không còn tồn tại. Tải lại Workspace.'));
    if (kind === 'push' && isProtectedBranch(branch.name, config.protectedBranches)) throw new Error(t('main/master và nhánh bảo vệ chỉ xem/pull, không được push.'));
    await transferBranch(kind, root, branch, parent, refreshStale);
  }, undefined, false);
}
async function loadCommit(root: string, sha: string) {
  const revision = viewRevision, parent = modal;
  await run(t('Worker đang đọc commit và file thay đổi…'), async () => {
    const data = await work('commit', {root, sha});
    const browser = new CommitBrowser(data);
    if (data.files.length) {
      try { browser.load(0, await work('diff', {root, sha, file: 0})); }
      catch (error) { browser.fail(0, error instanceof Error ? error.message : String(error)); }
    }
    if (revision !== viewRevision) return;
    comparison = undefined; commitBrowser = browser;
    modal = {title: 'COMMIT', lines: [], offset: 0, kind: 'commit', parent};
  }, 'graph');
}
async function loadCommitFile(index: number) {
  const browser = commitBrowser;
  if (!browser) return;
  const revision = viewRevision, parent = modal;
  await run(t('Worker đang đọc diff của file…'), async () => {
    browser.load(index, comparison ? await work('compareDiff', {root: browser.data.root, comparison, file: index, word: browser.word}) : await work('diff', {root: browser.data.root, sha: browser.data.sha, file: index, word: browser.word}));
    if (revision === viewRevision) modal = parent || screen('commit');
  }, 'commit');
}
async function openInspect(view: InspectKind, root = graphBrowser?.data.root || current()) {
  if (!root) return;
  const revision = viewRevision, parent = modal;
  await run(t`Đang đọc ${inspectTitles[view]}…`, async () => {
    const data = await work('inspect', {root, view});
    if (revision !== viewRevision) return;
    inspectBrowser = new InspectBrowser(data);
    navigation.reset(parent); navigation.push({title: inspectTitles[view], lines: [], offset: 0, kind: 'inspect', parent, browser: inspectBrowser});
    modal = navigation.current;
  }, undefined, false);
}
function askValue(label: string, value: string, accept: (value: string) => void | Promise<void>) { prompt = {kind: 'tool-value', label, value, accept}; }
function childMenu(title: string, menu: MenuItem[]) { modal = {title, lines: [], offset: 0, kind: 'menu', parent: modal, menu}; }
/** Every write goes through one shape: preview lines, an explicit primary button, then the action. */
function confirmAction(title: string, lines: string[], action: () => Promise<void>, destination: Modal | null | undefined = modal, options: {primary?: string; danger?: boolean; done?: string} = {}) {
  const parent = modal;
  modal = {title, lines, offset: 0, parent, confirm: true, ...options, action: async () => { const revision = viewRevision; await action(); if (revision === viewRevision) modal = destination ?? undefined; }};
}
async function previewOperation(operation: GitOperation, root: string) {
  const parent = modal, revision = viewRevision;
  let owner = parent;
  while (owner?.kind === 'menu' && owner.parent) owner = owner.parent;
  await run(t('Đọc Git và lập preview…'), async () => {
    const plan = await work('operationPlan', {root, operation, protectedBranches: config.protectedBranches});
    if (revision !== viewRevision) return;
    confirmAction(`GIT · ${operationLabels[operation.kind].toUpperCase()}`, plan.lines, async () => {
      await work('operationApply', {root, plan, protectedBranches: config.protectedBranches});
      if (owner?.browser) owner.browser.replace(await work('inspect', {root, view: owner.browser.data.kind}));
      if (graphBrowser?.data.root === root) graphBrowser.replace(await work('graph', {root, limit: graphBrowser.data.limit, filePath: graphBrowser.data.filePath}), true);
    }, owner, {primary: operationVerb(operation.kind), danger: ['stashDrop', 'abort', 'worktreeRemove', 'skip'].includes(operation.kind), done: t`Hoàn tất: ${operationLabels[operation.kind]}`});
  }, undefined, false);
}
/** The verb on a Git workflow's confirm button. */
function operationVerb(kind: GitOperation['kind']): string {
  const verbs: Partial<Record<GitOperation['kind'], string>> = {stage: 'Stage', unstage: 'Unstage', commit: 'Commit', stashSave: 'Stash', stashApply: 'Apply', stashPop: 'Pop', stashDrop: t('Xóa'),
    cherryPick: 'Cherry-pick', revert: 'Revert', rebase: 'Rebase', squash: 'Squash', fixup: 'Fixup', continue: t('Tiếp tục'), abort: 'Abort', skip: 'Skip',
    worktreeAdd: t('Tạo'), worktreeRemove: t('Xóa'), submoduleUpdate: t('Cập nhật'), stageHunk: 'Stage', stageLines: 'Stage'};
  return verbs[kind] || 'Bisect';
}
/** A confirm dialog without an explicit button still names its action, in either language. */
function inferredPrimary(title: string): string | undefined {
  const rules: [RegExp, string][] = [[/^(?:XÓA|DELETE|DROP)/i, t('Xóa')], [/^(?:TẠO|CREATE)/i, t('Tạo')], [/PUSH/i, 'Push'], [/PULL/i, 'Pull'], [/MERGE/i, 'Merge']];
  return rules.find(([pattern]) => pattern.test(title))?.[1];
}
async function withExternalTerminal(action: () => Promise<void>): Promise<void> {
  externalActive = true;
  process.stdin.pause();
  terminalInput?.dispose();
  if (process.stdin.isTTY) process.stdin.setRawMode(false);
  if (!testDriver) process.stdout.write(pasteOff + mouseOff + '\x1b[?1049l\x1b[?25h');
  try { await action(); }
  finally {
    if (process.stdin.isTTY) process.stdin.setRawMode(true);
    terminalInput?.dispose();
    if (!testDriver) process.stdout.write('\x1b[?1049h\x1b[?25l' + pasteOn + (config.mouseEnabled === false ? mouseOff : mouseOn));
    externalActive = false;
    previousScreen = '';
    process.stdin.resume();
  }
}
function actionState(context = modal?.kind || 'workspace'): ActionState {
  const graph = graphBrowser, state = snapshots.get(current() || '');
  const branch = context === 'workspace' ? pane === 1 ? branches()[branchCursor] : state?.branches.find(branch => branch.name === state.branch) : graph?.selectedBranch.branch;
  const inspector = context === 'inspect' || context === inspectBrowser?.data.kind ? inspectBrowser : undefined;
  return {context: inspector ? inspector.data.kind : context === 'menu' ? 'tools' : context as ActionContext, hasRepo: !!current(), hasCommit: !!graph?.selectedCommit,
    localBranch: context === 'workspace' ? !!branch : branch && 'kind' in branch && branch.kind === 'local', protected: inspector ? isProtectedBranch(inspector.data.branch, config.protectedBranches) : !!branch && isProtectedBranch(branch.name, config.protectedBranches), currentBranch: branch?.current,
    hasTags: graph?.data.tags?.some(tag => tag.sha === graph.selectedCommit?.sha), busy: !!busy, worktree: branch && 'worktree' in branch && typeof branch.worktree === 'string' ? branch.worktree : undefined, merged: branch && 'merged' in branch && typeof branch.merged === 'boolean' ? branch.merged : undefined};
}
function effectiveKey(action: (typeof actions)[number]): string { return config.keybindings?.[action.id] || action.key; }
/** Menu rows for actions: same keys, labels and blocked reasons as the footer and help. */
function actionItems(list: readonly (typeof actions)[number][], context: ActionContext, parent?: Modal, recent: ReadonlySet<string> = new Set(), remember = false): MenuItem[] {
  const state = actionState(context);
  return list.map(action => {
    const reason = disabledReason(action, state);
    return {label: `${recent.has(action.id) ? '↺ ' : ''}${effectiveKey(action).padEnd(8)} ${action.label}${reason ? ' · ' + reason : ''}`, action: async () => {
      modal = parent;
      const freshReason = disabledReason(action, actionState(context));
      if (freshReason) { modal = {title: action.label, lines: [freshReason], offset: 0, parent}; return; }
      if (remember) rememberCommand(action.id);
      await pressKey(effectiveKey(action));
    }};
  });
}
/** Most recent first; saved with the configuration so the palette remembers across sessions. */
function rememberCommand(id: string) {
  // The palette reads the in-memory list at once; the configuration file catches up in the background.
  recentCommands = [id, ...recentCommands.filter(item => item !== id)].slice(0, recentLimit);
  const recent = recentCommands;
  void persist(current => recent.join() === (current.recentCommands || []).join() ? current : {...current, recentCommands: [...recent]}).catch(error => log(t`Không lưu được lệnh gần đây: ${String(error)}`, {level: 'error', action: 'storage'}));
}
// Global page/app commands go last so the palette opens on what the current screen can do.
function orderedActions(context: ActionContext, query = '') {
  const list = contextActions(context, query), global = (action: (typeof actions)[number]) => action.id.startsWith('page.') || action.id.startsWith('app.');
  return [...list.filter(action => !global(action)), ...list.filter(global)];
}
const paletteHidden = new Set(['app.commands', 'app.back']);
function commandItems(context: ActionContext, query: string, parent?: Modal): MenuItem[] {
  const list = orderedActions(context, query).filter(action => !paletteHidden.has(action.id));
  // With an empty query, recently run commands available here come first, marked ↺.
  const recent = query ? [] : recentCommands.flatMap(id => list.filter(action => action.id === id));
  const ids = new Set(recent.map(action => action.id));
  const items = actionItems([...recent, ...list.filter(action => !ids.has(action.id))], context, parent, ids, true);
  // A typed query also finds repositories, so one palette both runs commands and jumps between repos.
  return query.trim() && (context === 'workspace' || context === 'graph') ? [...items, ...repoItems(query, context, parent)] : items;
}
function repoItems(query: string, context: ActionContext, parent?: Modal): MenuItem[] {
  return repoMatches(query).slice(0, 20).map(index => {
    const root = config.repos[index]!;
    return {label: `${'repo'.padEnd(8)} ${label(root)} · ${shortPath(root, 60)}`, action: async () => {
      modal = parent;
      if (context === 'graph') await switchGraphRepo(root);
      else moveRepoCursor(index);
    }};
  });
}
const repoMenu = ['repo.merge', 'repo.sync', 'repo.connection', 'repo.info', 'repo.graph', 'repo.openFolder', 'repo.rename', 'repo.edit', 'repo.logs', 'repo.remove', 'repo.pull', 'repo.push'];
/** Keys first, then notes that only this screen needs; both stay in sync with custom bindings. */
function helpLines(context: ActionContext, notes: readonly string[] = []): string[] {
  return [...orderedActions(context).map(action => `${effectiveKey(action).padEnd(8)} ${action.label}`), ...(notes.length ? ['', t('GHI CHÚ'), ...notes] : [])];
}
const workspaceNotes = () => [
  t('Space bật/tắt repo trong batch hoặc nhánh nguồn; v chọn/bỏ tất cả trong cột.'),
  t('Enter: Repo overview, Esc về danh sách repo. Chuột trái chọn, phải quay lại, nhấp đúp để mở.'),
  t('m merge repo hiện tại, b các repo đã tích, B toàn bộ danh sách; luôn có preview và cần y để xác nhận.'),
  t('Sync = fetch --all --prune, tạo nhánh local cho remote mới và fast-forward upstream; không reset, không push.'),
  t('main/master và nhánh bảo vệ: chỉ xem/pull, không làm nguồn hay đích merge, không push.'),
  t('Nhánh phân kỳ, upstream bị xóa hoặc working tree bẩn: dừng, không reset.'),
  t('Xung đột dừng cả batch; merge thành công trước đó được giữ. A để abort merge đang chờ.'),
  t('Không chạy Git ghi vào cùng repo từ ứng dụng khác trong lúc tác vụ chạy.'),
];
async function useWorkspace(next: Config) {
  const parent = modal, revision = viewRevision;
  const roots = await Promise.all(next.repos.map(root => repository(root)));
  if (revision !== viewRevision) return;
  const metadata = Object.fromEntries(next.repos.flatMap((root, index) => next.metadata?.[root] ? [[roots[index]!, next.metadata[root]]] : []));
  const value = parseConfig({...next, repos: roots, metadata, activeRepo: roots[next.repos.indexOf(next.activeRepo || '')]});
  confirmAction(t('ÁP DỤNG WORKSPACE'), [`${roots.length} repo`, t`Đích mặc định: ${value.target}`, `Worker: ${value.workerCount ?? 2}`, t('Thay cấu hình ứng dụng và ngữ cảnh repo; không đổi danh tính Git hoặc nội dung repo.')], async () => {
    await persist(() => value); pool.resize(value.workerCount ?? 2);
    setRendering(value);
    checked.clear(); selected.clear(); known.clear(); snapshots.clear(); graphRepos.clear(); readEpochs.clear(); recentCommands = value.recentCommands || [];
    for (const root of value.repos) {
      const context = value.metadata?.[root]?.context;
      if (context?.checked !== false) checked.add(root);
      if (context) { selected.set(root, new Set(context.selected.filter(name => !isProtectedBranch(name, value.protectedBranches)))); known.set(root, new Set(context.known)); }
    }
    repoCursor = Math.max(0, value.repos.indexOf(value.activeRepo || '')); branchCursor = 0;
    configureSettings();
    if (!testDriver) process.stdout.write(value.mouseEnabled === false ? mouseOff : mouseOn);
    if (revision === viewRevision) modal = parent;
  }, modal, {primary: t('Áp dụng')});
}
function advancedSettings() {
  const items = ([['refreshSeconds', t('Làm mới màn hình'), 15], ['autoFetchSeconds', t('Auto-fetch repo đang xem'), 0]] as const).map(([name, label, fallback]) => ({label: t`${label}: ${config[name] ?? fallback}s (0 = tắt)`, action: () => askValue(t`${label} · số giây:`, String(config[name] ?? fallback), async value => {
    await run(t('Lưu thiết lập…'), async () => { await persist(current => parseConfig({...current, [name]: Number(value)})); }, 'settings', false);
  })}));
  const extra: MenuItem[] = [
    {label: `Theme: ${config.theme || 'dark'}`, action: () => childMenu('THEME', (['dark', 'light', 'contrast'] as const).map(theme => ({label: theme, action: async () => { await persist(current => ({...current, theme})); setRendering(config); }})))},
    {label: t`Độ rộng cột trái: ${config.sidePanelPercent ? config.sidePanelPercent + '%' : t('mặc định từng màn hình')}`, action: () => askValue(t('Cột trái 20–45%, trống = mặc định:'), String(config.sidePanelPercent || ''), async value => { await persist(current => { const next = {...current}; if (value.trim()) next.sidePanelPercent = Number(value); else delete next.sidePanelPercent; return parseConfig(next); }); setRendering(config); })},
    {label: t`Wrap diff: ${config.wrapDiff ? t('BẬT') : t('TẮT')}`, action: async () => { await persist(current => ({...current, wrapDiff: !current.wrapDiff})); setRendering(config); }},
  ];
  childMenu(t('SETTINGS · giao diện / làm mới nền'), [...items, ...extra]);
}
const pageNames: Record<ReturnType<typeof mainPageFor>, string> = {workspace: 'Workspace', graph: 'Branch', logs: 'Logs', workers: 'Workers', settings: 'Settings'};
/** Page › repo › item, built the same way for every screen so the header always says where you are. */
function breadcrumb(view: Modal | undefined, page: ReturnType<typeof mainPageFor>): string[] {
  const crumbs = [pageNames[page]];
  const repo = (root?: string) => { if (root && config.repos.includes(root)) crumbs.push(label(root)); };
  if (!view) { repo(current()); if (repoFilter !== 'all') crumbs.push(repoFilterLabel()); }
  else if (view.kind === 'graph' && graphBrowser) {
    repo(graphBrowser.data.root);
    const ref = graphBrowser.data.ref;
    if (ref) crumbs.push(graphBrowser.data.branches.find(branch => branch.ref === ref)?.name || ref);
    if (graphBrowser.data.filePath) crumbs.push(graphBrowser.data.filePath);
  } else if (view.kind === 'commit' && commitBrowser) { repo(commitBrowser.data.root); crumbs.push(comparison ? t('so sánh A → B') : commitBrowser.data.shortSha); }
  else if (view.kind === 'inspect' && inspectBrowser) { repo(inspectBrowser.data.root); crumbs.push(inspectTitles[inspectBrowser.data.kind]); }
  else if (view.kind === 'logs') crumbs.push(logBrowser.filter.repo ? label(logBrowser.filter.repo) : t('tất cả repo'));
  else if (view.kind === 'settings' && settingsBrowser) crumbs.push(settingsBrowser.section === 'app' ? t('Ứng dụng') : 'Git identity');
  return crumbs;
}
/** Settings → Git identity keys; they are local to that section, so they stay out of the action registry. */
function identityButtons(scope: IdentityScope): {key: string; label: string}[] {
  return [{key: 'g', label: 'Global'}, {key: 'l', label: 'Local'}, {key: 'n', label: 'user.name'}, {key: 'e', label: 'user.email'},
    ...(scope === 'local' ? [{key: 'u', label: t('Dùng kế thừa')}] : []), {key: 'i', label: t('Nguồn cấu hình')}, {key: 'r', label: t('Tải lại')}, {key: 'o', label: t('Ứng dụng')}];
}
/** Mirrors the saved application settings into the Settings page. */
function configureSettings() {
  settingsBrowser?.configure({workerCount: config.workerCount, target: config.target, repoTarget: current() ? config.metadata?.[current()!]?.target : undefined, cacheEnabled: config.cacheEnabled, mouseEnabled: config.mouseEnabled, askPushAfterMergeAll: config.askPushAfterMergeAll, returnAfterMerge: config.returnAfterMerge, autoSelectNewBranches: config.autoSelectNewBranches, importRemoteBranches: config.importRemoteBranches, protectedBranches: config.protectedBranches, language: language()});
}
async function openSettings() {
  const revision = viewRevision;
  await run(t('Worker đang đọc cấu hình Git…'), async () => {
    const data = await work('identity', {root: current()});
    if (revision !== viewRevision) return;
    if (settingsBrowser && settingsBrowser.data.root === data.root) {
      settingsBrowser.data = data;
      settingsBrowser.notice = data.localError || '';
      if (!data.local) settingsBrowser.scope = 'global';
    }
    else settingsBrowser = new SettingsBrowser(data);
    configureSettings();
    modal = screen('settings');
  }, undefined, false);
}
function editAppSetting(index = settingsBrowser?.appCursor ?? 0) {
  if (!settingsBrowser) return;
  settingsBrowser.appCursor = index;
  if (index === 0) prompt = {kind: 'worker-count', label: t('Số worker (1–4):'), value: String(config.workerCount ?? 2)};
  else if (index === 1) prompt = {kind: 'target', label: t('Nhánh merge mặc định:'), value: config.target};
  else if (index === 2 && current()) prompt = {kind: 'repo-target', label: t('Nhánh đích repo (trống = kế thừa):'), value: config.metadata?.[current()!]?.target || '', root: current()};
  else if (index === 2) settingsBrowser.notice = t('Thêm hoặc chọn một repo ở Workspace trước.');
  else if (index === 5) prompt = {kind: 'protected-branches', label: t('Nhánh bảo vệ (phân cách bằng dấu phẩy):'), value: protectedBranchNames(config.protectedBranches).join(', ')};
}
async function setWorkerCount(size: number) {
  const revision = viewRevision;
  await run(t('Lưu số worker…'), async () => {
    if (!Number.isInteger(size) || size < 1 || size > 4) throw new Error(t('Số worker phải là số nguyên từ 1 đến 4.'));
    await persist(current => ({...current, workerCount: size}));
    pool.resize(size);
    if (settingsBrowser) { settingsBrowser.workerCount = size; settingsBrowser.notice = t`Đã lưu ${size} worker. Worker dư hoàn tất job hiện tại rồi dừng.`; }
    if (revision === viewRevision) modal = screen('settings');
  }, 'settings', false);
}
async function adjustWorkers(delta: number) {
  // Evaluate against the queued configuration so held arrows cannot lose increments.
  await persist(current => ({...current, workerCount: Math.max(1, Math.min(4, (current.workerCount ?? 2) + delta))}));
  pool.resize(config.workerCount ?? 2);
  if (settingsBrowser) settingsBrowser.workerCount = config.workerCount ?? 2;
}
// Toggles whose default is off; every other toggle defaults to on.
const offByDefault = new Set<ToggleKey>(['askPushAfterMergeAll', 'autoSelectNewBranches']);
const toggleNotices = (): Record<ToggleKey, string> => ({
  cacheEnabled: t('Đã lưu thiết lập cache.'),
  mouseEnabled: t('Đã lưu thiết lập chuột. Dùng bàn phím để bật lại nếu đã tắt.'),
  askPushAfterMergeAll: t('Chỉ hỏi push sau Merge all thành công; luôn cần xác nhận trước khi push.'),
  autoSelectNewBranches: t('Nhánh mới có upstream remote (thường do sync import) chỉ được tự chọn để merge khi BẬT; nhánh tạo local vẫn được chọn.'),
  importRemoteBranches: t('Khi TẮT, sync chỉ fast-forward nhánh local đã có, không tạo nhánh local cho nhánh chỉ có trên remote.'),
  returnAfterMerge: t('Khi BẬT, merge xong mỗi repo quay lại nhánh đang làm; khi xung đột vẫn ở nhánh đích để xử lý.'),
});
function toggleValue(source: Config, key: ToggleKey): boolean { return offByDefault.has(key) ? source[key] === true : source[key] !== false; }
async function setToggle(key: ToggleKey, enabled?: boolean) {
  await persist(current => {
    const active = toggleValue(current, key);
    const value = enabled ?? !active;
    return active === value ? current : {...current, [key]: value};
  });
  if (settingsBrowser) {
    settingsBrowser[key] = toggleValue(config, key);
    settingsBrowser.notice = toggleNotices()[key];
  }
  if (key === 'mouseEnabled') { lastClick.time = 0; process.stdout.write(config.mouseEnabled === false ? mouseOff : mouseOn); }
  else saveCache();
}
/** Switches the display language now and remembers it for the next start. */
async function chooseLanguage(next: Language) {
  setLanguage(next);
  await persist(current => current.language === next ? current : {...current, language: next});
  if (settingsBrowser) { settingsBrowser.language = next; settingsBrowser.notice = t`Ngôn ngữ hiển thị: ${languageNames[next]}`; }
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
  const pending = configQueue.then(async () => {
    const result = await updateConfigFile(file, config, savedStamp, update);
    // Tests stretch the save to reproduce slow disks (Windows antivirus, network drives).
    if (testSaveDelay) await new Promise(resolve => setTimeout(resolve, testSaveDelay));
    savedStamp = result.stamp;
    // The cursor may have moved while the file was written: read the selected repo only now.
    if (result.config !== config) { const before = config, active = before.repos[repoCursor]; config = result.config; adoptSavedRepos(before, active); }
  });
  configQueue = pending.catch(() => {});
  await pending;
}
/** Repos another session added or removed in the shared configuration join or leave this one. */
function adoptSavedRepos(before: Config, active: string | undefined) {
  const previous = new Set(before.repos), now = new Set(config.repos);
  const added = config.repos.filter(root => !previous.has(root) && !selected.has(root) && !known.has(root));
  for (const root of added) {
    const context = config.metadata?.[root]?.context;
    if (context?.checked !== false) checked.add(root);
    if (context) { selected.set(root, new Set(context.selected.filter(name => !isProtectedBranch(name, config.protectedBranches)))); known.set(root, new Set(context.known)); }
  }
  for (const root of before.repos) if (!now.has(root)) { checked.delete(root); snapshots.delete(root); selected.delete(root); known.delete(root); errors.delete(root); readEpochs.delete(root); }
  // Only a changed repo list moves the cursor, and then it follows the repo it was on.
  if (before.repos.length === config.repos.length && before.repos.every((root, index) => config.repos[index] === root)) return;
  if (active && now.has(active)) repoCursor = config.repos.indexOf(active);
  repoCursor = Math.min(repoCursor, Math.max(0, config.repos.length - 1));
  const unread = added.filter(root => !snapshots.has(root));
  if (unread.length) setTimeout(() => { void refresh(true, unread).catch(() => {}).finally(render); }, 0);
}
async function persistContext() {
  const roots = new Set(config.repos);
  await persist(current => updateWorkspaceContext(current, {checked, selected, known, activeRepo: config.repos[repoCursor], roots}));
}
function saveContextSoon() {
  clearTimeout(contextTimer);
  contextTimer = setTimeout(() => { void persistContext().catch(error => log(t`Không lưu được ngữ cảnh: ${String(error)}`, {level: 'error', action: 'storage.context'})); }, 200);
  contextTimer.unref();
}
function saveCache() {
  if (config.cacheEnabled === false) return;
  const copy = new Map(snapshots), roots = [...config.repos];
  cacheQueue = cacheQueue.then(() => saveStatusCache(file, copy, roots)).catch(error => { log(t`Không ghi được cache: ${String(error)}`, {level: 'error', action: 'cache'}); });
}
/** Reports every failing repo of a parallel batch at once instead of only the first one. */
function failedRepos(title: string, roots: readonly string[], results: readonly PromiseSettledResult<unknown>[]) {
  const failures = results.flatMap((result, index) => result.status === 'rejected' ? [`${label(roots[index]!)}: ${result.reason instanceof Error ? result.reason.message : String(result.reason)}`] : []);
  if (failures.length) throw new Error(t`${title} · lỗi ở ${failures.length}/${roots.length} repo:\n${failures.join('\n')}`);
}
async function fetchAllRepos() {
  if (!config.repos.length) throw new Error(t('Thêm repo trước khi Fetch all.'));
  const roots = [...config.repos];
  failedRepos(t('Fetch thất bại'), roots, await Promise.allSettled(roots.map(root => work('fetch', {roots: [root]}))));
  log(t`Fetch all hoàn tất: ${roots.length} repo`, {action: 'fetch.all', level: 'success'});
}
async function addRepos(inputs: string[], check = true) {
  const roots = await Promise.all(inputs.map(input => repository(expanded(input))));
  // An unchecked repo saves its context now: without one, the next start would treat it as checked.
  const changes: Partial<RepoInfo> = check ? {} : {mergeAll: false, context: {checked: false, selected: [], known: []}};
  await persist(current => {
    return updateRepoInfos({...current, repos: [...new Set([...current.repos, ...roots])]}, roots.map(root => ({root, changes: current.repos.includes(root) ? {} : changes})));
  });
  for (const root of roots) if (check) checked.add(root);
  for (const root of roots) log(t`Đã thêm repo: ${root}`, {repo: root, action: 'repo.add', level: 'success'});
  if (!startWithLogs && !startWithSettings) checkRepos(roots);
}
function staleRoots(): string[] { return config.repos.filter(root => readEpochs.get(root) !== pool.changeEpoch(root)); }
/** Reads only repos written since their last status read (or never read in this session). */
async function refreshStale() { const roots = staleRoots(); if (roots.length) await refresh(false, roots); }
async function refresh(background = false, only: readonly string[] = config.repos) {
  const roots = only.filter(root => config.repos.includes(root)).sort((a, b) => Number(b === current()) - Number(a === current()));
  await Promise.all(roots.map(async root => {
    const epoch = pool.changeEpoch(root);
    statusReads++;
    try {
      const snapshot = await work('status', {root}, background ? -1 : 1);
      if (!config.repos.includes(root)) return;
      readEpochs.set(root, epoch);
      snapshots.set(root, snapshot); errors.delete(root); cachedRoots.delete(root); pool.shareRepository(root, snapshot.commonDir);
      const before = known.get(root);
      const names = new Set(snapshot.branches.map(branch => branch.name));
      const picks = selected.get(root) || new Set<string>();
      // A saved but empty `known` list means the repo was never read: first sight selects every branch.
      const firstSight = !before?.size;
      for (const branch of snapshot.branches) {
        if (isProtectedBranch(branch.name, config.protectedBranches) || before?.has(branch.name) || branch.name === targetFor(root)) continue;
        // A new branch tracking a remote branch normally came from sync importing someone else's work:
        // leave it for review unless auto-select is on. Branches created locally keep being selected.
        if (branch.upstream && !firstSight && config.autoSelectNewBranches !== true) continue;
        picks.add(branch.name);
      }
      for (const name of picks) if (isProtectedBranch(name, config.protectedBranches) || !names.has(name) || name === targetFor(root)) picks.delete(name);
      selected.set(root, picks); known.set(root, names);
    } catch (error) { readEpochs.set(root, epoch); errors.set(root, String(error)); snapshots.delete(root); cachedRoots.delete(root); }
  }));
  repoCursor = Math.min(repoCursor, Math.max(0, config.repos.length - 1));
  branchCursor = Math.min(branchCursor, Math.max(0, branches().length - 1));
  saveContextSoon(); saveCache();
  render();
}
async function run(label: string, action: () => Promise<void>, returnTo?: 'graph' | 'commit' | 'settings', refreshRepos = true) {
  if (busy) return;
  const revision = viewRevision, parent = modal, form = activeForm;
  busy = label; render();
  try { await activityGate.run(action); }
  catch (error) {
    const text = error instanceof Error ? error.message : String(error); log(t`Lỗi: ${text}`, {level: 'error', action: 'operation'});
    if (revision === viewRevision && form) {
      modal = form.parent; prompt = form.prompt; prompt.error = redact(text); dialogFocus = 0;
    } else if (revision === viewRevision) {
      message(t('Đã dừng · xem chi tiết'), text);
      modal!.parent = parent;
      if (returnTo === 'graph') modal!.backToGraph = true;
      if (returnTo === 'commit') modal!.backToCommit = true;
      if (returnTo === 'settings') modal!.backToSettings = true;
    }
  }
  finally {
    // Read-only screens and actions that already reloaded their repos skip the status pass.
    if (refreshRepos) await refreshStale();
    busy = ''; ignoredKey = ''; render();
    if (quitPending) void shutdown();
  }
}
async function offerPushMergedTargets(merged: Payloads['merge']['plans'], revision: number) {
  const transfers: Results['branchTransferPlan'][] = [];
  try {
    for (const item of merged) {
      assertMergeTarget(item.target, config.protectedBranches);
      const state = await work('status', {root: item.path}), branch = state.branches.find(branch => branch.name === item.target);
      if (!branch) throw new Error(t`${label(item.path)}: không tìm thấy nhánh đích ${item.target}.`);
      const remotes = await work('tagRemotes', {root: item.path});
      const remote = branch.upstream ? undefined : remotes.length === 1 ? remotes[0]?.name : remotes.find(remote => remote.name === 'origin')?.name;
      if (!branch.upstream && !remote) throw new Error(t`${label(item.path)}: chọn upstream hoặc remote origin trước khi push.`);
      transfers.push(await work('branchTransferPlan', {root: item.path, request: {kind: 'push', branch, remote}, protectedBranches: config.protectedBranches}));
    }
  } catch (error) {
    log(t`Merge thành công; chưa thể lập preview push: ${String(error)}`, {level: 'error', action: 'merge.push.preview'});
    if (revision === viewRevision) message(t('MERGE ALL HOÀN TẤT · CHƯA PUSH'), t`Các merge đã được giữ ở local. Chưa push repo nào.\n${String(error)}\nCấu hình remote/upstream rồi dùng P trong Workspace để push.`);
    return;
  }
  if (revision !== viewRevision) return;
  modal = {title: t('MERGE ALL HOÀN TẤT · PUSH NHÁNH ĐÍCH?'), confirm: true, offset: 0, primary: 'Push',
    lines: [t('Merge all đã thành công. Bạn có muốn push các nhánh đích vừa merge?'), ...transfers.flatMap(plan => ['', ...plan.lines]), '',
      t('Chỉ gửi những nhánh đích này; không force, không push tag hoặc main/master.'), t('Push tuần tự; nếu một repo lỗi thì dừng. Repo đã push thành công giữ kết quả.'), t('Hủy: giữ các merge ở local và bỏ qua push.')],
    action: async () => {
      const revision = viewRevision, pushed: string[] = [];
      try {
        // Validate every approved destination before sending the first repository.
        for (const plan of transfers) {
          const fresh = await work('branchTransferPlan', {root: plan.root, request: plan.request, protectedBranches: config.protectedBranches});
          if (JSON.stringify(fresh) !== JSON.stringify(plan)) throw new Error(t`${label(plan.root)}: Git hoặc remote đã thay đổi sau xác nhận. Tạo preview mới bằng P.`);
        }
        for (const plan of transfers) {
          await work('branchTransferApply', {root: plan.root, plan, protectedBranches: config.protectedBranches});
          pushed.push(`${label(plan.root)} → ${plan.request.branch.name} (${plan.remote})`);
        }
        await refreshStale();
        log(t`Push sau Merge all hoàn tất: ${pushed.length} repo`, {action: 'merge.push', level: 'success'});
        if (revision === viewRevision) message(t('PUSH HOÀN TẤT'), pushed.join('\n'));
      } catch (error) {
        log(t`Push sau Merge all dừng: ${String(error)}`, {action: 'merge.push', level: 'error'});
        if (revision === viewRevision) message(t('PUSH ĐÃ DỪNG'), [t`Đã push ${pushed.length}/${transfers.length} repo. Merge local được giữ nguyên.`, ...pushed, String(error), t('Kiểm tra remote và dùng P để tạo preview mới cho repo còn lại.')].join('\n'));
      }
    }};
}
async function prepare(roots: string[], mergeAll = false, skipped: readonly string[] = []) {
  const revision = viewRevision;
  if (!roots.length) throw new Error(t('Chưa chọn repo. Dùng Space trong cột REPOSITORIES.'));
  const picks: Record<string, string[]> = {};
  const knownBranches: Record<string, string[]> = {};
  for (const root of roots) {
    assertMergeTarget(targetFor(root), config.protectedBranches);
    picks[root] = [...(selected.get(root) || [])].filter(name => !isProtectedBranch(name, config.protectedBranches));
    knownBranches[root] = [...(known.get(root) || [])];
  }
  const targets = Object.fromEntries(roots.map(root => [root, targetFor(root)]));
  // Check every repo first so a dirty tree stops the batch before anything is synced,
  // then sync and plan each repo on its own job so workers fetch remotes in parallel.
  failedRepos(t('Chưa sync repo nào'), roots, await Promise.allSettled(roots.map(root => work('clean', {root}))));
  const results = await Promise.allSettled(roots.map(root => work('prepare', {roots: [root], target: config.target, targets: {[root]: targets[root]!}, protectedBranches: config.protectedBranches,
    selected: {[root]: picks[root]!}, known: {[root]: knownBranches[root]!}, autoSelectNewBranches: config.autoSelectNewBranches === true, importRemoteBranches: config.importRemoteBranches !== false})));
  failedRepos(t('Không lập được kế hoạch merge'), roots, results);
  const plans = results.flatMap(result => result.status === 'fulfilled' ? result.value : []);
  await metadataQueue;
  await refreshStale();
  if (revision !== viewRevision) return;
  if (!plans.length) { message(t('Không có nhánh nguồn'), t('Dùng Space hoặc v trong cột BRANCHES để chọn nhánh.\nmain/master là PROTECTED (read only), không được dùng để merge.')); return; }
  const {title, lines} = mergePreview(plans, {returnToBranch: config.returnAfterMerge !== false, skipped: skipped.map(root => label(root))});
  modal = {title, lines, offset: 0, confirm: true, primary: 'Merge',
    action: async () => {
      const revision = viewRevision;
      await work('merge', {plans, protectedBranches: config.protectedBranches, returnToBranch: config.returnAfterMerge !== false}); await metadataQueue;
      log(t`Hoàn tất merge ${plans.length} repo`, {action: 'merge.batch', level: 'success'});
      if (revision === viewRevision && mergeAll && config.askPushAfterMergeAll === true) { await offerPushMergedTargets(plans, revision); return; }
      if (revision === viewRevision) message(t('Merge hoàn tất'), t`Đã merge vào nhánh đích của từng repo.\n${plans.map(plan => `${path.basename(plan.path)} → ${plan.target}`).join('\n')}\nCác thay đổi hiện ở local. Có thể kiểm tra và push bằng Git khi cần.`);
    }};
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

function interactionDialog(): Modal | Prompt | undefined { return prompt || (modal && (!modal.kind || modal.kind === 'menu') ? modal : undefined); }
function syncDialog() {
  const owner = interactionDialog();
  if (owner !== dialogOwner) {
    dialogOwner = owner; dialogOffset = 0;
    dialogCache = new DialogCache();
    dialogFocus = prompt || modal?.kind === 'menu' ? 0 : modal?.confirm ? 2 : 1;
  }
}
function backgroundModal(value: Modal | undefined): Modal | undefined {
  while (value && (!value.kind || value.kind === 'menu')) {
    if (value.parent) value = value.parent;
    else return backTarget(value);
  }
  return value;
}
function mainPageFor(value: Modal | undefined): 'workspace' | 'graph' | 'logs' | 'workers' | 'settings' {
  while (value?.parent) value = value.parent;
  const root = backgroundModal(value)?.kind;
  return root === 'graph' || root === 'commit' ? 'graph' : root === 'logs' || root === 'workers' || root === 'settings' ? root : 'workspace';
}
function dialogModel(): DialogModel {
  syncDialog();
  const root = prompt?.root || modal?.browser?.data.root || current();
  const subtitle = root ? label(root) : 'Kapybara Git';
  if (prompt) {
    const titles: Partial<Record<Prompt['kind'], string>> = {'branch-name': t('Thêm branch mới'), 'branch-rename': t('Đổi tên branch'), 'tag-name': t('Tạo tag · Tên tag'), 'tag-message': t('Tạo tag · Chú thích'), add: t('Thêm repository'), scan: t('Quét thư mục repository'), target: t('Nhánh merge mặc định'), 'repo-target': t('Nhánh merge của repo'), identity: t('Danh tính Git'), 'worker-count': t('Số lượng worker'), name: t('Tên hiển thị repository'), notes: t('Ghi chú repository'), group: t('Nhóm repository'), 'protected-branches': t('Nhánh được bảo vệ')};
    return {kind: 'input', title: titles[prompt.kind] || prompt.label.replace(/:$/, ''), subtitle, field: prompt.label, value: prompt.value, cursor: prompt.cursor, error: prompt.error, focus: dialogFocus,
      lines: prompt.kind === 'repo-search' ? [prompt.value.trim() ? t`${repoMatches(prompt.value).length} repo khớp · ↑↓ chuyển kết quả` : t('Gõ tên, đường dẫn hoặc ghi chú; không phân biệt dấu.'), t('Enter giữ vị trí · Esc quay về repo ban đầu')] : prompt.sha ? [t`Commit gốc: ${prompt.sha.slice(0, 12)}`, prompt.kind === 'branch-name' ? t('Ví dụ: feature/login · Tạo local, giữ nguyên nhánh đang mở.') : prompt.draftName ? t`Tên: ${prompt.draftName}` : ''] : [prompt.kind === 'add' ? t('Nhập đường dẫn repository Git, ví dụ D:\\projects\\api.') : t('Ctrl+U xóa ô nhập · ←→ di chuyển con trỏ')]};
  }
  const value = modal!;
  if (value.kind === 'menu') value.offset = Math.max(0, Math.min(value.offset, (value.menu?.length || 1) - 1));
  return {kind: value.kind === 'menu' ? 'menu' : value.confirm ? 'confirm' : 'message', title: value.title, subtitle,
    lines: value.lines, items: value.menu, selected: value.offset, offset: dialogOffset, query: value.commandContext || value.repoPicker ? value.query || '' : undefined,
    focus: dialogFocus, primary: value.confirm ? value.primary ?? inferredPrimary(value.title) : undefined, danger: value.danger ?? /(?:xóa|drop|hủy workflow|abort|delete|remove|cancel workflow)/i.test(value.title)};
}
async function activateDialog(primary: boolean) {
  if (busy) return;
  if (!primary) { await input(undefined, {name: 'escape'}, true, true); return; }
  if (prompt || modal?.kind === 'menu') await input(undefined, {name: 'return'}, true, true);
  else if (modal?.confirm) await input('y', {name: 'y'}, true, true);
  else await input(undefined, {name: 'escape'}, true, true);
}
function dialogKey(str: string | undefined, key: Key): boolean | Promise<boolean> {
  if (!interactionDialog()) return false;
  if (key.ctrl && key.name === 'c') return false;
  syncDialog();
  const choices = prompt || modal?.kind === 'menu' ? [0, 1, 2] : modal?.confirm ? [1, 2] : [1];
  if (key.name === 'tab' || !prompt && ['left', 'right'].includes(key.name || '')) {
    const delta = key.shift || key.name === 'left' ? -1 : 1;
    dialogFocus = choices[(choices.indexOf(dialogFocus) + delta + choices.length) % choices.length]!;
    return true;
  }
  if (key.name === 'return' || key.name === 'space' && dialogFocus !== 0) return activateDialog(dialogFocus !== 2).then(() => true);
  if (!prompt && modal?.confirm && str === 'n') return activateDialog(false).then(() => true);
  if (!prompt && modal?.confirm && str !== 'y' && key.name !== 'escape') {
    if (key.name === 'up') dialogOffset = Math.max(0, dialogOffset - 1);
    else if (key.name === 'down') dialogOffset++;
    else if (key.name === 'pageup') dialogOffset = Math.max(0, dialogOffset - 8);
    else if (key.name === 'pagedown') dialogOffset += 8;
    return true;
  }
  if (!prompt && modal?.kind !== 'menu' && !modal?.confirm && key.name !== 'escape') {
    if (key.name === 'up') dialogOffset = Math.max(0, dialogOffset - 1);
    else if (key.name === 'down') dialogOffset++;
    else if (key.name === 'pageup') dialogOffset = Math.max(0, dialogOffset - 8);
    else if (key.name === 'pagedown') dialogOffset += 8;
    return true;
  }
  if (prompt && str && !key.ctrl && !key.meta) dialogFocus = 0;
  if (modal?.kind === 'menu' && ['up', 'down', 'pageup', 'pagedown', 'home', 'end'].includes(key.name || '')) dialogFocus = 0;
  return false;
}

function render(urgent = false) { renderQueue.request(urgent); }
function renderNow() {
  const view = backgroundModal(modal);
  if (view?.browser) inspectBrowser = view.browser;
  if (exiting || externalActive || outputBlocked) return;
  mouseMap = new MouseMap(pressKey);
  const cols = process.stdout.columns || Number(process.env.KAPYGIT_TEST_COLS) || 100, rows = process.stdout.rows || Number(process.env.KAPYGIT_TEST_ROWS) || 30;
  if (cols < 74 || rows < 26) {
    terminalFrame.reset(); previousScreen = ''; dialogBackdrop = undefined;
    process.stdout.write(t`\x1b[H\x1b[2J${c.cyan('Kapybara Git')} ${c.dim('v' + appVersion)}\r\nCần terminal ít nhất 74 × 26 (hiện ${cols} × ${rows}).\r\n${safe(busy || t('Phóng to cửa sổ hoặc nhấn q để thoát.'))}\r\n`);
    return;
  }
  const size = cols - 2;
  const page = mainPageFor(modal), owner = interactionDialog();
  const backdropKey = `${cols}:${rows}:${canvas}:${config.sidePanelPercent}:${config.wrapDiff}:${busy}:${shuttingDown}`;
  let output: string[];
  if (owner && dialogBackdrop?.owner === owner && dialogBackdrop.key === backdropKey) output = dialogBackdrop.lines;
  else {
    let contextModal = view;
    while (contextModal?.parent && (!contextModal.kind || contextModal.kind === 'menu')) contextModal = contextModal.parent;
    const inspecting = contextModal?.kind === 'graph' || contextModal?.kind === 'commit' || contextModal?.kind === 'settings' || contextModal?.kind === 'inspect' || view?.backToGraph || view?.backToCommit || view?.backToSettings;
    // Only the Workspace dashboard spends rows on summary cards and the activity feed; other pages
    // show the latest log entry in the status line and give the space to their lists and diffs.
    const compact = !!inspecting || !!view || rows < 40 || cols < 90;
    const activityHeight = !view && rows >= 30 ? rows >= 40 ? 8 : 6 : 0;
    const availableActions = contextActions(actionState().context);
    const actions = [...(view?.kind === 'inspect' && inspectBrowser ? inspectButtons(inspectBrowser.data.kind) : []), ...(view?.kind === 'workers' ? actionButtons('workers') : []), ...(view?.kind === 'logs' ? actionButtons('logs') : []), ...(view?.kind === 'commit' && commitBrowser ? actionButtons('commit', commitBrowser.focus) : []), ...(view?.kind === 'settings' && settingsBrowser?.section === 'app' ? actionButtons('settings') : []), ...(view?.kind === 'settings' && settingsBrowser?.section === 'git' ? identityButtons(settingsBrowser.scope) : []), ...footerActions(!!view, view?.kind === 'graph', graphBrowser?.focus), ...(!view && pane !== 0 ? [{key: 'Esc', label: t('danh sách repo')}] : [])]
      .filter(button => button.key !== 'Space' || !view && pane !== 2 || view?.kind === 'inspect' && ['working', 'conflicts'].includes(inspectBrowser?.data.kind || ''))
      .filter(button => button.key !== 'Tab' || !view || ['graph', 'commit', 'inspect'].includes(view.kind || '') || view.kind === 'settings' && settingsBrowser?.section === 'git')
      .filter(button => button.key !== 'Esc' || !view && pane !== 0 || view?.kind === 'commit' || view?.kind === 'inspect' || view?.kind === 'graph' && graphBrowser?.focus === 1)
      .map(button => button.key !== 'Esc' ? button : view?.kind === 'graph' ? {...button, label: t('danh sách branch')} : view?.kind === 'commit' && commitBrowser?.focus === 1 ? {...button, label: t('danh sách file')} : view?.kind === 'inspect' && inspectBrowser?.focus === 1 ? {...button, label: t('danh sách')} : button)
      .map(button => !view && button.key === 'Enter' && pane !== 0 ? {...button, label: pane === 2 ? t('chi tiết repo') : t('chi tiết branch')} : button)
      .map(button => { const action = availableActions.find(action => action.key === button.key); return action ? {...button, key: effectiveKey(action)} : button; });
    // Reserve the Esc button's row on the repo list too, so moving focus never shifts the layout.
    const menuHeight = flowButtons(!view && pane === 0 ? [...actions, {key: 'Esc', label: t('danh sách repo')}] : actions, size).length;
    const s = snapshots.get(current() || '');
    const healthy = [...snapshots.values()].filter(repo => !repo.dirty && !repo.operation).length;
    const runningChecks = new Set(pool.jobs.flatMap(job => job.kind === 'check' && (job.status === 'queued' || job.status === 'running') ? job.roots : []));
    const online = config.repos.filter(root => connection(root, runningChecks).text === 'online').length;
    const activeJobs = pool.jobs.filter(j => j.status === 'running').length;
    const queuedJobs = pool.jobs.filter(j => j.status === 'queued').length;
    const head = header(size, compact, {page, repos: config.repos.length, clean: healthy, online, checked: checked.size, target: targetFor(),
      workers: pool.workers.filter(w => w.status !== 'failed' && w.status !== 'stopped').length, active: activeJobs, queued: queuedJobs, crumbs: breadcrumb(view, page)}, mouseMap);
    const contentHeight = rows - activityHeight - head.length - menuHeight - 2;
    const leftSize = panelWidth(size, .37, 28), rightSize = size - leftSize - 1;
    const showDetails = contentHeight >= 15;
    const branchHeight = contentHeight - (showDetails ? 6 : 0);
    const bodyMouse = mouseMap.at(0, head.length);
    let body: string[] = [];
    if (!view) {
      const doubleRows = contentHeight >= 14;
      if (!view) {
        bodyMouse.add(0, 0, leftSize, contentHeight, () => { pane = 0; }, delta => {
          pane = 0; stepRepo(delta * 3);
        });
        if (showDetails || pane !== 2) bodyMouse.add(leftSize + 1, showDetails ? 6 : 0, rightSize, branchHeight, () => { pane = 1; }, delta => {
          pane = 1; branchCursor = Math.max(0, Math.min(branches().length - 1, branchCursor + delta * 3));
        });
        if (showDetails || pane === 2) bodyMouse.add(leftSize + 1, 0, rightSize, showDetails ? 6 : contentHeight, async event => {
          const focused = pane === 2; pane = 2;
          if (event.double && focused && current()) details(current()!);
        });
      }
      const shown = visibleRepos();
      const repoLines = repoViewport.show(shown, Math.max(0, shown.indexOf(repoCursor)), Math.max(1, Math.floor((contentHeight - 4) / (doubleRows ? 2 : 1)))).flatMap(({item: index}, row) => {
        const root = config.repos[index]!, snap = snapshots.get(root);
        const select = () => { if (repoCursor !== index) branchCursor = 0; repoCursor = index; pane = 0; };
        if (!view) {
          const y = 2 + row * (doubleRows ? 2 : 1);
          bodyMouse.add(2, y, leftSize - 4, doubleRows ? 2 : 1, async event => {
            const focused = repoCursor === index && pane === 0;
            select(); if (event.double && focused) await pressKey('Enter');
          });
          bodyMouse.add(4, y, 3, 1, async () => { select(); await pressKey('Space'); });
        }
        return repositoryRows(label(root), checked.has(root), index === repoCursor, pane === 0 && index === repoCursor, snap, errors.has(root), connection(root, runningChecks), leftSize - 4, doubleRows, cachedRoots.has(root));
      });
      if (!config.repos.length) repoLines.push(c.cyan(c.bold(t('Workspace của bạn'))), c.muted(t('Thêm repo để bắt đầu.')), '', keycap('a', t('Thêm repository')), keycap('s', t('Quét thư mục')));
      if (!view && !config.repos.length) {
        bodyMouse.add(2, 5, leftSize - 4, 1, () => pressKey('a'));
        bodyMouse.add(2, 6, leftSize - 4, 1, () => pressKey('s'));
      }
      while (repoLines.length < contentHeight - 4) repoLines.push('');
      if (config.repos.length && !shown.length) repoLines.splice(0, repoLines.length, c.green(t('Không có repo khớp bộ lọc.')), c.muted(t('Nhấn V để đổi bộ lọc.')), ...Array.from({length: Math.max(0, contentHeight - 6)}, () => ''));
      repoLines.push(c.muted(t` ${checked.size}/${config.repos.length} repo đã chọn · Space · V lọc`));
      const currentBranch = s?.branches.find(branch => branch.current);
      const branchLines = [s ? t`${c.blue('● ')}${currentBranch ? branchLabel(s.branch, currentBranch, s.dirty, isProtectedBranch(s.branch, config.protectedBranches), c.blue) : c.blue(safe(s.branch))}  ${(s.operation || s.dirty ? c.yellow : c.green)(s.operation || (s.dirty ? t`${s.dirty} thay đổi` : t('working tree sạch')))}` : c.muted(t('Chọn repo để xem nhánh')), c.dim(t('   CHỌN  NHÁNH NGUỒN'))];
      const list = branches();
      for (const [row, {item: b, index}] of branchViewport.show(list, branchCursor, Math.max(1, branchHeight - 7)).entries()) {
        const picks = selected.get(current() || '');
        branchLines.push(branchRow(b, picks?.has(b.name) || false, index === branchCursor, pane === 1 && index === branchCursor, rightSize - 4, config.protectedBranches, s?.dirty));
        if (!view && (showDetails || pane !== 2)) {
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
      if (s && !list.length) branchLines.push(c.muted(t('Chưa có nhánh nguồn. Nhấn f để đồng bộ remote.')));
      while (branchLines.length < branchHeight - 4) branchLines.push('');
      branchLines.push(t`${c.violet(`↳ ${safe(targetFor())}`)}   ${c.muted(t`${selected.get(current() || '')?.size || 0}/${list.length} nhánh được chọn`)}  ${c.cyan('m merge')}`);
      if (!current()) branchLines.splice(0, branchLines.length, c.cyan(c.bold(t('  Git gọn gàng. Tất cả ở một nơi.'))), '',
        c.muted(t('  01  Thêm repository của bạn')), c.muted(t('  02  Chọn nhánh cần tích hợp')), c.muted(t('  03  Xem preview và merge vào dev')), '', keycap('a', t('Thêm repo đầu tiên')));
      const left = panel(repoFilter === 'all' ? 'REPOSITORIES' : `REPOSITORIES · ${repoFilterLabel()} ${shown.length}/${config.repos.length}`, repoLines, leftSize, contentHeight, pane === 0);
      let right = panel(`BRANCHES → ${safe(targetFor())}`, branchLines, rightSize, branchHeight, pane === 1);
      if (showDetails || pane === 2) {
        const root = current(), info = root ? repoInfo(config, root) : undefined;
        const link = info ? connection(root!, runningChecks) : undefined;
        const infoLines = info ? [align(c.bold(label(root!)), link!.color('● ' + link!.text), rightSize - 4), c.dim(shortPath(root!, rightSize - 4)), safe([info.group && t`nhóm ${info.group}`, info.notes].filter(Boolean).join(' · ') || t('e: thêm tên, ghi chú và nhóm cho repo')),
          `${c.muted('Sync')} ${ago(info.lastSyncAt)}   ${c.muted('Merge')} ${ago(info.lastMergeAt)}`] : [t('Thêm repo để bắt đầu'), t('Danh sách và log được tự động lưu.'), '', t('a thêm repo · s quét thư mục')];
        const overview = panel('REPO OVERVIEW', infoLines, rightSize, showDetails ? 7 : contentHeight, pane === 2);
        right = showDetails ? stackPanels([overview, right], pane !== 0) : overview;
      }
      body = left.map((line, i) => `${line} ${right[i]}`);
    }
    if (view) {
      if (view.kind === 'logs') {
        visibleLogRows = Math.max(1, contentHeight - 6);
        body = renderLogs(logBrowser, size, contentHeight, label, bodyMouse);
      } else if (view.kind === 'workers') {
        const count = Math.max(1, contentHeight - (contentHeight >= 15 ? 6 : 0) - 4);
        const jobs = pool.jobs.toReversed(), index = view.jobId ? jobs.findIndex(job => job.id === view.jobId) : view.cursor || 0;
        view.cursor = Math.max(0, Math.min(jobs.length - 1, index)); view.jobId = jobs[view.cursor]?.id;
        if (view.cursor < view.offset) view.offset = view.cursor;
        if (view.cursor >= view.offset + count) view.offset = view.cursor - count + 1;
        view.offset = Math.max(0, Math.min(view.offset, pool.jobs.length - count));
        body = workerView(pool.workers, pool.jobs, size, contentHeight, view.offset, label, bodyMouse, view.cursor, selectWorkerJob);
        bodyMouse.add(0, 0, size, contentHeight, undefined, delta => { selectWorkerJob((view?.cursor || 0) + delta * 3); });
      } else if (view.kind === 'graph' && graphBrowser) {
        body = [renderRepoSwitcher(label(graphBrowser.data.root), config.repos.indexOf(graphBrowser.data.root), config.repos.length, size, bodyMouse, {...graphBrowser.data, operation: snapshots.get(graphBrowser.data.root)?.operation}),
          ...renderGraph(graphBrowser, size, contentHeight - 1, label(graphBrowser.data.root), bodyMouse.at(0, 1), config.protectedBranches)];
      } else if (view.kind === 'commit' && commitBrowser) {
        body = renderCommit(commitBrowser, size, contentHeight, bodyMouse);
      } else if (view.kind === 'settings' && settingsBrowser) {
        body = renderSettings(settingsBrowser, size, contentHeight, gitVersion, bodyMouse);
      } else if (view.kind === 'inspect' && inspectBrowser) {
        body = renderInspect(inspectBrowser, size, contentHeight, bodyMouse);
      }
    }
    const activityRows = activityHeight ? activity(journal.entries, size, activityHeight, label, journal.error) : [];
    mouseMap.add(0, head.length + body.length, size, activityRows.length, () => pressKey('3'));
    const footerY = head.length + body.length + activityRows.length;
    const shownNotice = notice || viewNotice(view), shownLevel: NoticeLevel = notice ? noticeLevel : 'info';
    const statusRoot = view === undefined ? current() : graphBrowser && (view.kind === 'graph' || view.kind === 'commit') ? graphBrowser.data.root : current();
    const statusSnapshot = statusRoot ? snapshots.get(statusRoot) : undefined;
    const latest = activityRows.length || view?.kind === 'logs' ? undefined : journal.entries.at(-1);
    const statusLine = busy || shuttingDown ? c.yellow(t`${['◐', '◓', '◑', '◒'][frame % 4]} ${busy || t('Đang dừng worker và lưu log…')}${quitPending ? t(' · sẽ thoát sau tác vụ') : ''}${ignoredKey ? t` · đang bận, chưa nhận phím ${ignoredKey}` : ''}`)
        : shownNotice ? ({success: c.green, error: c.red, info: c.cyan} as const)[shownLevel](`${{success: '✓', error: '!', info: '›'}[shownLevel]} ${safe(shownNotice)}`) : t`${c.green(uiText('ready'))}  ${statusRoot ? `${c.bold(label(statusRoot))}${statusSnapshot ? c.muted(` · ${safe(statusSnapshot.branch)}`) : ''}` : c.muted(t('Nhấn a để thêm repo đầu tiên'))}${latest ? `  ${c.dim('│')} ${(latest.level === 'error' ? c.red : latest.level === 'success' ? c.green : c.muted)(`${formatTime(new Date(latest.timestamp))} ${latest.repo ? label(latest.repo) + ': ' : ''}${safe(latest.message)}`)}` : ''}`;
    mouseMap.add(0, footerY, size, latest ? 1 : 0, () => pressKey('3'));
    const buttons = flowButtons(actions, size, mouseMap.at(0, footerY + 1));
    while (buttons.length < menuHeight) buttons.push('');
    const footer = [surface(fit(` ${statusLine}`, size), 236), ...buttons];
    output = [...head, ...body, ...activityRows, ...footer];
    // Keep the dimmed page still while editing; closing/resize/busy changes rebuild it.
    dialogBackdrop = owner ? {owner, key: backdropKey, lines: output} : undefined;
  }
  let dialog: ReturnType<typeof renderDialog> | undefined;
  if (interactionDialog()) {
    mouseMap = new MouseMap(pressKey);
    dialog = renderDialog(output, size, rows - 1, dialogModel(), mouseMap, {
      primary: () => activateDialog(true), cancel: () => activateDialog(false),
      focus: value => { dialogFocus = value; },
      select: async (index, activate) => { if (modal?.kind === 'menu') { modal.offset = index; dialogFocus = 0; if (activate) await activateDialog(true); } },
      scroll: delta => {
        if (modal?.kind === 'menu') modal.offset = Math.max(0, Math.min((modal.menu?.length || 1) - 1, modal.offset + delta));
        else dialogOffset = Math.max(0, dialogOffset + delta);
      },
    }, dialogCache);
    output = dialog.lines;
    if (!prompt && modal?.kind !== 'menu') dialogOffset = dialog.offset;
  }
  const lines = output.slice(0, rows - 1).map(line => fit(line, size));
  const screen = `${cols}:${rows}:${canvas}\n` + lines.join('\n');
  const driverBusy = !!busy || pool.hasWork || activityGate.busy || metadataPending > 0;
  if (screen !== previousScreen || testDriver && (driverBusy !== previousDriverBusy || driverInputRevision !== previousDriverInputRevision)) {
    let accepted: boolean;
    if (testDriver) accepted = process.stdout.write(JSON.stringify({type: 'frame', busy: driverBusy, view: modal ? modal.kind || 'dialog' : 'workspace', page, confirm: !!modal?.confirm, dialog: dialog && {x: dialog.x, y: dialog.y, width: dialog.width, height: dialog.height, kind: dialogModel().kind, focus: dialogFocus}, prompt: prompt?.kind, lines: output.map(plain), revision: viewRevision, statusReads,
      selection: {repo: repoCursor, branch: branchCursor, pane, worker: view?.kind === 'workers' ? view.cursor : undefined, workerJob: view?.kind === 'workers' ? view.jobId : undefined, graphBranch: graphBrowser?.branchCursor, graphFocus: graphBrowser?.focus, horizontal: graphBrowser?.horizontal, commitFocus: commitBrowser?.focus, commitFile: commitBrowser?.fileCursor, log: logBrowser.cursor, settings: settingsBrowser?.appCursor, identity: settingsBrowser?.cursor, scope: settingsBrowser?.scope, inspectFocus: inspectBrowser?.focus, inspectOffset: inspectBrowser?.offset, menu: modal?.kind === 'menu' ? modal.offset : undefined}}) + '\n');
    else {
      if (!previousScreen) terminalFrame.reset();
      accepted = process.stdout.write(terminalFrame.paint(lines, cols, rows, canvas));
    }
    if (!accepted) { outputBlocked = true; process.stdout.once('drain', () => { outputBlocked = false; render(true); }); }
    previousScreen = screen;
    previousDriverBusy = driverBusy;
    previousDriverInputRevision = driverInputRevision;
  }
}

function cleanup() {
  if (exiting) return;
  exiting = true;
  renderQueue.dispose();
  clearInterval(ticker);
  clearInterval(refreshTicker);
  terminalInput?.dispose();
  if (process.stdin.isTTY) process.stdin.setRawMode(false);
  process.stdin.pause();
  if (!testDriver) process.stdout.write(pasteOff + mouseOff + '\x1b[0m\x1b[?25h\x1b[?1049l');
  else process.stdout.write(JSON.stringify({type: 'exit'}) + '\n');
}
async function pressKey(name: string) {
  const aliases: Record<string, string> = {Enter: 'return', Esc: 'escape', Space: 'space', Tab: 'tab'};
  const ctrl = /^Ctrl\+[A-Z]$/.test(name);
  await input(name.length === 1 ? name : undefined, {name: ctrl ? name.slice(-1).toLowerCase() : aliases[name] || name, ctrl});
}
function inputError(error: unknown) { log(String(error), {level: 'error'}); message(t('Lỗi'), String(error)); render(); }
async function mouseInput(event: MouseEvent) {
  if (config.mouseEnabled === false || exiting || shuttingDown || event.x >= (process.stdout.columns || Number(process.env.KAPYGIT_TEST_COLS) || 100) - 2 || event.y >= (process.stdout.rows || Number(process.env.KAPYGIT_TEST_ROWS) || 30) - 1) return;
  if (event.button === 'right') { lastClick.time = 0; await mouseMap.dispatch(event); return; }
  if (busy || outputBlocked) return;
  renderQueue.flush();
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
  if (busy) log(t('Sẽ thoát sau tác vụ và dừng worker trong phiên.'));
  else void shutdown();
}
async function shutdown() {
  if (shuttingDown) return;
  shuttingDown = true; render();
  clearTimeout(contextTimer);
  await pool.close();
  await metadataQueue; await configQueue;
  await persistContext(); await cacheQueue;
  log(t('Đã dừng worker trong phiên'), {action: 'worker.stop'});
  await journal.flush();
  cleanup();
  if (journal.error) { console.error(journal.error); process.exitCode = 1; }
}

async function input(str: string | undefined, key: Key, canonical = false, fromDialog = false) {
  if (key.ctrl || key.meta) str = undefined;
  if (!fromDialog) {
    const handled = dialogKey(str, key);
    if (handled) { if (handled instanceof Promise) await handled; render(); return; }
  }
  if (!canonical && !interactionDialog() && !(modal?.kind === 'settings' && settingsBrowser?.section === 'git')) {
    const physical = key.ctrl ? `Ctrl+${key.name?.toUpperCase()}` : key.name === 'return' ? 'Enter' : key.name === 'escape' ? 'Esc' : key.name === 'space' ? 'Space' : key.name === 'tab' ? 'Tab' : str;
    const candidates = contextActions(actionState().context);
    const custom = physical === undefined ? undefined : candidates.find(action => config.keybindings?.[action.id] === physical);
    if (custom && custom.key !== physical) { const names: Record<string, string> = {Enter: 'return', Space: 'space', Tab: 'tab', Esc: 'escape'}; await input(custom.key, {name: names[custom.key] || custom.key}, true); return; }
    if (candidates.some(action => action.key === physical && config.keybindings?.[action.id] && config.keybindings[action.id] !== physical)) return;
  }
  if ((key.ctrl && key.name === 'c') || (str === 'q' && !interactionDialog())) { requestQuit(); return; }
  if (exiting || shuttingDown) return;
  // Main pages are selected explicitly. Back returns detail panels to their list.
  if (key.name === 'escape' && !interactionDialog() && (!modal || ['graph', 'logs', 'workers', 'settings'].includes(modal.kind || ''))) {
    if (!modal) pane = 0;
    if (modal?.kind === 'graph' && graphBrowser?.focus === 1) { viewRevision++; graphBrowser.focus = 0; }
    render(); return;
  }
  if (!interactionDialog() && str === '?' && modal?.kind !== 'graph' && modal?.kind !== 'commit') {
    const parent = modal, context = actionState().context;
    if (busy) viewRevision++;
    modal = {title: t('PHÍM TẮT · ') + context.toUpperCase(), parent, offset: 0, lines: helpLines(context, context === 'workspace' ? [...workspaceNotes(), '', t`Cấu hình: ${file}`, `Log: ${journal.file}`] : [])};
    render(); return;
  }
  if (!interactionDialog() && str === 'D' && !busy) {
    const memory = process.memoryUsage(), parent = modal;
    modal = {title: t('CHẨN ĐOÁN PHIÊN · chỉ đọc'), offset: 0, parent, lines: [`Kapybara Git ${appVersion} · Node ${process.versions.node} · ${gitVersion}`, `Worker ${pool.size} · busy ${pool.hasWork || activityGate.busy}`, `Heap ${Math.round(memory.heapUsed / 1024 / 1024)} MiB · RSS ${Math.round(memory.rss / 1024 / 1024)} MiB`, ...pool.jobs.slice(-30).map(job => t`${job.kind} · ${job.status} · ${job.endedAt && job.startedAt ? job.endedAt - job.startedAt : 0}ms · Git ${job.commands ?? 0} lệnh / ${job.gitMs ?? 0}ms`)]};
    render(); return;
  }
  if (key.name === 'escape' && !prompt) viewRevision++;
  if (!interactionDialog() && key.ctrl && key.name === 'p' && !busy) {
    const context = actionState().context, parent = modal;
    modal = {title: t('TÌM LỆNH · gõ để lọc'), lines: [], offset: 0, kind: 'menu', commandContext: context, query: '', parent, menu: commandItems(context, '', parent)};
    render(); return;
  }
  if (!interactionDialog() && !key.ctrl && !key.meta && (['1', '2', '3', '4', '5'].includes(str || '') || str === ',')) {
    if (['2', '5', ','].includes(str || '') && busy) return;
    viewRevision++; navigation.reset(); modal = undefined;
    if (str === '3') showLogs();
    else if (str === '4') modal = screen('workers');
    else if (str === '2') {
      if (current()) await input('g', {name: 'g'});
      else message('BRANCH', t('Thêm repository bằng phím a để xem lịch sử commit.'));
    }
    else if (str === '5' || str === ',') await openSettings();
    render(); return;
  }
  if (busy && prompt?.kind !== 'search' && modal?.kind !== 'logs' && !modal?.backToLogs && !modal?.backToCommit && !['w', 'l', 'L', 'i', '?'].includes(str || '') && !['up', 'down', 'tab', 'left', 'right', 'escape', 'pageup', 'pagedown'].includes(key.name || '')) {
    // Say why the key did nothing instead of silently dropping it.
    ignoredKey = str && str.trim() ? str : key.name || ''; render(); return;
  }
  if (prompt) { await promptKeys(str, key); return; }
  if (!busy && (!modal || modal.kind === 'graph')) {
    if (str === 'O') {
      const root = modal?.kind === 'graph' ? graphBrowser?.data.root : current();
      const browser = modal?.kind === 'graph' ? graphBrowser : undefined, revision = viewRevision;
      if (root) await run(t('Đang mở thư mục repo…'), async () => {
        let shell = false;
        await openFolder(root, async request => {
          shell = request.interactive;
          if (request.interactive) await withExternalTerminal(async () => {
            process.stdout.write(t`\nKapybara Git · ${safe(request.cwd)}\nGõ exit hoặc Ctrl+D để quay lại TUI.\n\n`);
            await launchFolder(request);
          });
          else await launchFolder(request);
        });
        if (shell) {
          await refresh();
          if (browser && revision === viewRevision && graphBrowser === browser) {
            const data = await work('graph', {root, ref: browser.data.ref, limit: browser.data.limit, filePath: browser.data.filePath});
            if (revision === viewRevision && graphBrowser === browser) browser.replace(data, true);
          }
        }
        log(shell ? t('Đã quay lại TUI từ shell của repo') : t('Đã mở thư mục repo'), {repo: root, action: 'repo.openFolder', level: 'success'});
      }, modal?.kind === 'graph' ? 'graph' : undefined, false);
      else message(t('Mở thư mục repo'), t('Chọn hoặc thêm repository trước khi mở thư mục.'));
      render(); return;
    }
    if (str === ':') {
      const context = modal ? 'graph' : 'workspace', root = modal ? graphBrowser?.data.root : current();
      const commands = (config.customCommands || []).filter(command => command.contexts.includes(context));
      if (!commands.length) {
        const parent = modal;
        modal = {title: t('CUSTOM COMMAND · cấu hình JSON'), parent, offset: 0, lines: [t('Thêm customCommands vào cấu hình hoặc nhập workspace có cấu hình này.'), t('Chỉ nhận Git read-only; không chạy shell hoặc executable tùy ý.'), JSON.stringify({name: t('Lịch sử gọn'), executable: 'git', args: ['log', '--oneline', '--max-count=30'], contexts: ['workspace', 'graph']}, null, 2), t('{sha}, {branch}, {path} được thay vào từng đối số, không chèn vào shell.')]};
      } else if (root) childMenu(t('CUSTOM COMMAND · chỉ đọc'), commands.map(command => ({label: command.name, action: async () => {
        const parent = modal, revision = viewRevision;
        await run(t('Đang đọc Git…'), async () => {
          const output = await work('customRead', {root, command, values: {sha: graphBrowser?.selectedCommit?.sha || 'HEAD', branch: graphBrowser?.selectedBranch.ref || `refs/heads/${snapshots.get(root)?.branch || 'dev'}`, path: graphBrowser?.data.filePath || ''}});
          if (revision === viewRevision) modal = {title: command.name, lines: redact(output).split('\n'), offset: 0, parent};
        }, undefined, false);
      }})));
      render(); return;
    }
    const views: Record<string, InspectKind> = {T: 'tags', z: 'working', S: 'stash', G: 'reflog', W: 'worktrees', U: 'submodules'};
    if (str && views[str]) { await openInspect(views[str]!, modal?.kind === 'graph' ? graphBrowser?.data.root : current()); render(); return; }
    if (!modal && str === '/') { prompt = {kind: 'repo-search', label: t('Tìm repo:'), value: '', origin: repoCursor}; render(); return; }
  }
  if (modal) {
    if (modal.kind === 'inspect' && inspectBrowser) {
      const browser = inspectBrowser, parent = modal.parent, root = browser.data.root;
      await inspectInput(browser, str, key, {
        back: () => { viewRevision++; modal = parent; },
        search: () => { prompt = {kind: 'inspect-search', label: t('Tìm trong danh sách:'), value: browser.query}; },
        work, run: (label, action) => run(label, action, undefined, false), ask: askValue, menu: childMenu, confirm: confirmAction,
        show: (title, lines) => { modal = {title, lines, offset: 0, parent: modal}; },
        preview: operation => previewOperation(operation, root),
        openCommit: sha => loadCommit(root, sha),
        openRepo: async location => {
          const revision = viewRevision;
          let destination: string | undefined;
          await run(t('Mở repository…'), async () => { await addRepos([location]); destination = await repository(location); });
          if (destination && revision === viewRevision) { repoCursor = config.repos.indexOf(destination); branchCursor = 0; viewRevision++; modal = undefined; }
        },
        recovery: sha => { prompt = {kind: 'branch-name', label: t('Tên branch phục hồi:'), value: '', root, sha}; },
        conflicts: () => openInspect('conflicts', root),
        editor: async file => { await run(t('Đang mở editor…'), async () => {
          await withExternalTerminal(() => openEditor(root, file, config.protectedBranches || []));
          browser.replace(await work('inspect', {root, view: browser.data.kind}));
        }, undefined, false); },
      });
      render(); return;
    }
    if (modal.kind === 'settings' && settingsBrowser) { await settingsKeys(str, key); return; }
    if (modal.kind === 'commit' && commitBrowser) { await commitKeys(str, key); return; }
    if (modal.kind === 'graph' && graphBrowser) { await graphKeys(str, key); return; }
    if (modal.kind === 'menu') {
      if (key.name === 'escape') modal = backTarget(modal);
      else if (key.name === 'up') modal.offset--;
      else if (key.name === 'down') modal.offset++;
      else if (key.name === 'pageup') modal.offset -= 8;
      else if (key.name === 'pagedown') modal.offset += 8;
      else if (key.name === 'home') modal.offset = 0;
      else if (key.name === 'end') modal.offset = Math.max(0, (modal.menu?.length || 1) - 1);
      else if (key.name === 'return') {
        const action = modal.menu?.[modal.offset];
        if (action?.action) await action.action();
        else if (action?.key) { modal = undefined; await input(action.key, {name: action.key}, true); }
      }
      else if ((modal.commandContext || modal.repoPicker) && (str || key.name === 'backspace') && !key.ctrl && !key.meta) {
        modal.query = key.name === 'backspace' ? [...(modal.query || '')].slice(0, -1).join('') : ((modal.query || '') + safe(str || '')).slice(0, 1000);
        modal.menu = modal.repoPicker ? repoPickerItems(modal.query, modal.parent!) : commandItems(modal.commandContext!, modal.query, modal.parent); modal.offset = 0;
        modal.title = modal.repoPicker ? t('CHỌN REPO · danh sách Workspace') : t`TÌM LỆNH · ${modal.query || t('gõ để lọc')}`;
      }
      render(); return;
    }
    if (modal.kind === 'logs') {
      const pageSize = visibleLogRows;
      if (key.name === 'up' || str === 'k') logBrowser.move(-1);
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
      else if (str === '/') prompt = {kind: 'search', label: t('Tìm log:'), value: logBrowser.filter.query || ''};
      else if (str === 'p') modal = {title: 'LOG STORAGE', offset: 0, backToLogs: true, lines: [
        t`Tệp: ${journal.file}`, t`Định dạng: JSONL · UTF-8`, t`Xoay vòng: ${journal.maxBytes / 1024 / 1024} MiB/tệp · 3 tệp`,
        t`TUI nạp tối đa: ${journal.maxEntries} bản ghi gần nhất`, t`Phiên hiện tại: ${journal.session}`,
        journal.error || t('Log được ghi tự động; khi thoát, ứng dụng chờ ghi xong trước khi đóng.'),
      ]};
      render(); return;
    }
    if (modal.kind === 'workers') {
      if (key.name === 'up' || str === 'k') selectWorkerJob((modal.cursor || 0) - 1);
      else if (key.name === 'down' || str === 'j') selectWorkerJob((modal.cursor || 0) + 1);
      else if (key.name === 'pageup') selectWorkerJob((modal.cursor || 0) - 8);
      else if (key.name === 'pagedown') selectWorkerJob((modal.cursor || 0) + 8);
      else if (key.name === 'home') selectWorkerJob(0);
      else if (key.name === 'end') selectWorkerJob(pool.jobs.length - 1);
      else if (key.name === 'return') workerDetails();
      render(); return;
    }
    if (key.name === 'escape' || (!modal.confirm && key.name === 'return')) modal = backTarget(modal);
    else if (key.name === 'up') modal.offset--;
    else if (key.name === 'down') modal.offset++;
    else if (key.name === 'pageup') modal.offset -= 8;
    else if (key.name === 'pagedown') modal.offset += 8;
    else if (str === 'y' && modal.action) {
      const {action, backToGraph, parent, title, done} = modal;
      let finished = false;
      modal = parent;
      await run(t('Đang thực thi…'), async () => { await action(); finished = true; }, backToGraph ? 'graph' : undefined);
      // Same feedback for every confirmed write: a ✓ line, unless the action opened its own result dialog.
      if (finished && !interactionDialog()) notify(done || t`Hoàn tất: ${title}`, 'success');
    }
    render(); return;
  }
  await workspaceKeys(str, key);
}

/** Keys on the Workspace page (repo list, branch list and overview). */
async function workspaceKeys(str: string | undefined, key: Key) {
  const root = current();
  if ((str === 'p' || str === 'P') && root) { await transferWorkspaceBranch(str === 'p' ? 'pull' : 'push'); render(); return; }
  if (str === 'o' && root) modal = {title: `ACTIONS · ${label(root)}`, lines: [], offset: 0, kind: 'menu',
    menu: actionItems(repoMenu.map(id => actions.find(action => action.id === id)!), 'workspace')};
  else if (key.name === 'return' && root) {
    if (pane === 0) pane = 2;
    else if (pane === 2) details(root);
    else {
      const branch = branches()[branchCursor];
      if (branch) message(`BRANCH · ${branch.name}`, [`Repo: ${label(root)}`, `Branch: ${branch.name}`, t`Upstream: ${branch.upstream || t('Chưa có')}`, `Ahead: ${branch.ahead} · behind: ${branch.behind}`, isProtectedBranch(branch.name, config.protectedBranches) ? t('Nhánh được bảo vệ · chỉ xem/pull.') : t('Space để chọn/bỏ nhánh nguồn trong danh sách.')].join('\n'));
    }
  }
  else if (key.name === 'tab') { const order = [0, 2, 1] as const; pane = order[(order.indexOf(pane) + (key.shift ? 2 : 1)) % 3]!; }
  else if (key.name === 'left' || key.name === 'right') pane = key.name === 'left' ? 0 : 1;
  else if (key.name === 'up' || str === 'k') { if (pane === 1) branchCursor = Math.max(0, branchCursor - 1); else if (pane === 0) stepRepo(-1); }
  else if (key.name === 'down' || str === 'j') { if (pane === 1) branchCursor = Math.min(Math.max(0, branches().length - 1), branchCursor + 1); else if (pane === 0) stepRepo(1); }
  else if (pane !== 2 && ['home', 'end', 'pageup', 'pagedown'].includes(key.name || '')) {
    const delta = key.name === 'home' ? -Infinity : key.name === 'end' ? Infinity : key.name === 'pageup' ? -8 : 8;
    if (pane === 1) { const count = branches().length; branchCursor = Math.max(0, Math.min(count - 1, Number.isFinite(delta) ? branchCursor + delta : delta < 0 ? 0 : count - 1)); }
    else stepRepo(delta);
  }
  else if (key.name === 'space' && root) {
    if (pane === 0) {
      if (checked.has(root)) checked.delete(root);
      else {
        checked.add(root);
        if (config.metadata?.[root]?.mergeAll === false) void persist(current => current.repos.includes(root) ? updateRepoInfo(current, root, {mergeAll: undefined}) : current).catch(error => log(String(error), {level: 'error', action: 'storage'}));
      }
    }
    else if (pane === 1) {
      const name = branches()[branchCursor]?.name;
      const picks = selected.get(root);
      if (name && picks && !isProtectedBranch(name, config.protectedBranches)) { if (picks.has(name)) picks.delete(name); else picks.add(name); }
    }
  } else if (str === 'v') {
    if (pane === 0) { if (checked.size === config.repos.length) checked.clear(); else config.repos.forEach(r => checked.add(r)); }
    else if (pane === 1 && root) {
      const allowed = branches().filter(branch => !isProtectedBranch(branch.name, config.protectedBranches));
      selected.set(root, selected.get(root)?.size === allowed.length ? new Set() : new Set(allowed.map(branch => branch.name)));
    }
  } else if ((str === 'n' || str === 'N') && config.repos.length) jumpToAttention(str === 'n' ? 1 : -1);
  else if (str === 'V') cycleRepoFilter();
  else if (str === 'a') prompt = {kind: 'add', label: t('Đường dẫn repo:'), value: ''};
  else if (str === 's') prompt = {kind: 'scan', label: t('Thư mục quét:'), value: ''};
  else if (str === 't') prompt = current() ? {kind: 'repo-target', label: t('Nhánh đích repo (trống = kế thừa):'), value: targetFor(), root: current()}
    : {kind: 'target', label: t('Nhánh merge mặc định:'), value: config.target};
  else if (str === 'r') await run(t('Đọc trạng thái Git…'), () => refresh(), undefined, false);
  else if (str === 'e' && root) prompt = {kind: 'name', label: t('Tên hiển thị:'), value: repoInfo(config, root).name, root};
  else if (str === 'E' && root) renameRepo(root);
  else if (str === 'i' && root) details(root);
  else if (str === 'g' && root) await loadGraph(root, undefined, 200, false, true);
  else if (str === 'c' && root) checkRepos([root]);
  else if (str === 'C') checkRepos(config.repos);
  else if (str === 'w') modal = screen('workers');
  else if (str === 'F') await run('Fetch all repositories…', fetchAllRepos);
  else if (str === 'f' && root) await run(t('Worker đang fetch + fast-forward…'), async () => { await work('sync', {roots: [root], importRemoteBranches: config.importRemoteBranches !== false}); await metadataQueue; });
  else if (str === 'm' && root) await run(t('Đồng bộ + lập kế hoạch merge…'), () => prepare([root]));
  else if (str === 'b') await run(t('Đồng bộ batch + lập kế hoạch…'), () => prepare(config.repos.filter(r => checked.has(r))));
  else if (str === 'B') {
    // Repos added by starting inside their folder stay out of Merge all until they are checked once.
    const skipped = config.repos.filter(root => config.metadata?.[root]?.mergeAll === false);
    await run(t('Đồng bộ toàn bộ danh sách + lập kế hoạch…'), () => prepare(config.repos.filter(root => !skipped.includes(root)), true, skipped));
  }
  else if (str === 'x' && root) modal = {title: t('BỎ REPO KHỎI DANH SÁCH'), lines: [root, '', t('Chỉ sửa cấu hình; thư mục repo giữ nguyên.')], offset: 0, confirm: true, primary: t('Bỏ khỏi danh sách'), danger: true, done: t`Đã bỏ ${label(root)} khỏi danh sách`,
    action: async () => {
      await persist(current => { const metadata = {...current.metadata}; delete metadata[root]; return {...current, repos: current.repos.filter(r => r !== root), metadata}; });
      checked.delete(root); snapshots.delete(root); selected.delete(root); known.delete(root); errors.delete(root); graphRepos.delete(root); readEpochs.delete(root);
      log(t`Đã bỏ ${root} khỏi danh sách`, {repo: root, action: 'repo.remove'});
    }};
  else if (str === 'A' && root) modal = {title: t('HỦY MERGE ĐANG CHỜ'), primary: 'Abort', danger: true, done: t('Đã hủy merge đang chờ'), lines: [root, t('git merge --abort sẽ bỏ các chỉnh sửa xử lý xung đột của merge hiện tại.')], offset: 0, confirm: true, action: async () => { await work('abort', {root}); }};
  else if (str === 'l') showLogs();
  else if (str === 'L' && root) showLogs(root);
  saveContextSoon(); render();
}


/** Keys while a prompt (dialog field or inline search) is open. */
async function promptKeys(str: string | undefined, key: Key) {
  if (!prompt) return;
    const chars = [...prompt.value], cursor = Math.max(0, Math.min(chars.length, prompt.cursor ?? chars.length));
    const before = prompt.value;
    if (key.name === 'escape') { if (prompt.kind === 'repo-search' && prompt.origin !== undefined) { repoCursor = prompt.origin; branchCursor = 0; } prompt = undefined; }
    else if (prompt.kind === 'repo-search' && (key.name === 'up' || key.name === 'down')) stepRepoMatch(key.name === 'up' ? -1 : 1);
    else if (key.ctrl && key.name === 'u') { prompt.value = ''; prompt.cursor = 0; prompt.error = undefined; }
    else if (key.ctrl && key.name === 'w') {
      const before = chars.slice(0, cursor).join('').replace(/\S+\s*$/, '');
      prompt.value = before + chars.slice(cursor).join(''); prompt.cursor = [...before].length; prompt.error = undefined;
    }
    else if (key.name === 'left') prompt.cursor = Math.max(0, cursor - 1);
    else if (key.name === 'right') prompt.cursor = Math.min(chars.length, cursor + 1);
    else if (key.name === 'home') prompt.cursor = 0;
    else if (key.name === 'end') prompt.cursor = chars.length;
    else if (key.name === 'backspace') { if (cursor) chars.splice(cursor - 1, 1); prompt.value = chars.join(''); prompt.cursor = Math.max(0, cursor - 1); prompt.error = undefined; }
    else if (key.name === 'delete') { chars.splice(cursor, 1); prompt.value = chars.join(''); prompt.cursor = cursor; prompt.error = undefined; }
    else if (key.name === 'return') {
      const p = prompt, parent = modal, revision = viewRevision, submission = {prompt, parent}; prompt = undefined;
      activeForm = submission;
      try {
        if (p.kind === 'tool-value') { await p.accept?.(p.value); render(); return; }
        if (p.kind === 'inspect-search' && inspectBrowser) { inspectBrowser.query = p.value; inspectBrowser.cursor = 0; inspectBrowser.preview = ''; render(); return; }
        if (p.kind === 'repo-search') {
          // The cursor already follows the typed text; Enter keeps it, an unmatched query stays open.
          if (p.value.trim() && !repoMatches(p.value).length) { prompt = p; p.error = t('Không tìm thấy repository phù hợp.'); }
          else saveContextSoon();
          render(); return;
        }
        if (p.kind === 'history-path' && graphBrowser) {
          graphBrowser.data.filePath = p.value.trim() || undefined;
          await loadGraph(graphBrowser.data.root, graphBrowser.data.ref, graphBrowser.data.limit, true); render(); return;
        }
        if (p.kind === 'branch-rename') {
          const root = p.root!, name = p.value.trim(), branch = {name: p.draftName!, sha: p.sha!}, parent = modal;
          if (!name) throw new Error(t('Vui lòng nhập tên branch.'));
          modal = {title: t('ĐỔI TÊN BRANCH LOCAL'), primary: t('Đổi tên'), done: t`Đã đổi tên branch ${branch.name} → ${name}`, lines: [`Repo: ${label(root)}`, `${branch.name} → ${name}`, `SHA: ${branch.sha}`, t('Chỉ đổi tên local; không đổi branch remote.')], offset: 0, confirm: true, parent, backToGraph: true,
            action: async () => {
              await work('branchRename', {root, branch, name, protectedBranches: config.protectedBranches});
              if (graphBrowser) {
                const ref = graphBrowser.data.ref === `refs/heads/${branch.name}` ? `refs/heads/${name}` : graphBrowser.data.ref;
                graphBrowser.replace(await work('graph', {root, ref, limit: graphBrowser.data.limit, filePath: graphBrowser.data.filePath}), true);
                graphBrowser.branchQuery = ''; graphBrowser.branchCursor = Math.max(0, graphBrowser.options.findIndex(option => option.branch?.name === name));
              }
              modal = parent;
            }};
          render(); return;
        }
        if (p.kind === 'branch-name') {
          const root = p.root!, name = p.value.trim(), sha = p.sha!, parent = modal;
          if (!name) throw new Error(t('Vui lòng nhập tên branch mới, ví dụ feature/login.'));
          modal = {title: t('TẠO BRANCH LOCAL'), offset: 0, backToGraph: parent?.kind === 'graph', parent, confirm: true, primary: t('Tạo'), done: t`Đã tạo branch local ${name}`,
            lines: [`Repo: ${label(root)}`, `Branch: ${name}`, t`Commit gốc: ${sha}`, '',
              t('Tạo branch local tại commit này; giữ nguyên branch đang checkout và working tree.')],
            action: async () => {
              if (parent?.kind === 'inspect') {
                const revision = viewRevision;
                await work('branchCreate', {root, name, sha, protectedBranches: config.protectedBranches});
                parent.browser?.replace(await work('inspect', {root, view: parent.browser.data.kind}));
                if (revision === viewRevision) modal = parent;
              } else await applyGraphBranch({kind: 'branchCreate', root, name, sha});
            }};
          render(); return;
        }
        if (p.kind === 'tag-name') {
          if (!p.value.trim()) throw new Error(t('Vui lòng nhập tên tag.'));
          prompt = {kind: 'tag-message', label: t('Chú thích (bỏ trống = lightweight):'), value: '', root: p.root, sha: p.sha, draftName: p.value.trim()};
          render(); return;
        }
        if (p.kind === 'tag-message') {
          const root = p.root!, name = p.draftName!, sha = p.sha!, annotation = p.value.trim();
          modal = {title: t('TẠO TAG'), offset: 0, backToGraph: true, confirm: true, primary: t('Tạo'), done: t`Đã tạo tag ${name}`,
            lines: [`Repo: ${label(root)}`, `Tag: ${name}`, `Commit: ${sha}`, t`Loại: ${annotation ? t('Annotated (có chú thích)') : 'Lightweight'}`,
              ...(annotation ? [t`Chú thích: ${annotation}`] : []), '', t('Tạo tại commit đã chọn, chưa push lên remote.')],
            action: () => applyGraphTag('tagCreate', {root, name, sha, message: annotation})};
          render(); return;
        }
        if (!p.value.trim() && ['add', 'scan', 'target'].includes(p.kind)) throw new Error(t('Vui lòng nhập giá trị trước khi tiếp tục.'));
        if (p.kind === 'repo-name') {
          const root = p.root!, name = displayName(root, p.value);
          await run(t('Đổi tên hiển thị…'), async () => {
            if (!config.repos.includes(root)) throw new Error(t('Repo chưa được thêm vào quản lý.'));
            await persist(current => updateRepoInfo(current, root, {name}));
            log(t`Đổi tên hiển thị ${root} thành ${name}`, {repo: root, action: 'repo.rename', level: 'success'});
          }, modal?.kind === 'graph' ? 'graph' : undefined, false);
          if (label(root) === safe(name)) notify(t`Đã đổi tên hiển thị thành ${name}`, 'success');
          render(); return;
        }
        if (p.kind === 'name') {
          prompt = {kind: 'notes', label: t('Ghi chú:'), value: repoInfo(config, p.root!).notes, root: p.root, draftName: displayName(p.root!, p.value)};
          render(); return;
        }
        if (p.kind === 'notes') {
          // Name and notes are saved here; the group step that follows can be left as it is.
          const root = p.root!, name = p.draftName!, notes = p.value.trim().slice(0, 1000);
          await run(t('Lưu cấu hình…'), async () => {
            await persist(current => updateRepoInfo(current, root, {name, notes}));
            log(t('Đã lưu tên hiển thị và ghi chú'), {repo: root, action: 'repo.edit', level: 'success'});
          }, undefined, false);
          if (config.repos.includes(root)) prompt = {kind: 'group', label: t('Nhóm (trống = không nhóm; V lọc theo nhóm):'), value: repoInfo(config, root).group || '', root};
          render(); return;
        }
        if (p.kind === 'search') {
          logBrowser.search(p.value.trim()); modal = screen('logs'); render(); return;
        }
        if (p.kind === 'graph-search' && graphBrowser) {
          graphBrowser.search(p.value.trim()); modal = screen('graph'); render(); return;
        }
        if (p.kind === 'diff-search' && commitBrowser) {
          commitBrowser.search(p.value.trim()); modal = screen('commit'); render(); return;
        }
        if (p.kind === 'worker-count') {
          await setWorkerCount(Number(p.value.trim())); render(); return;
        }
        if (p.kind === 'protected-branches') {
          await run(t('Lưu nhánh bảo vệ…'), async () => {
            const names = protectedBranchNames(p.value.split(/[\s,;]+/));
            for (const name of names) await git(current() || process.cwd(), ['check-ref-format', '--branch', name]);
            await persist(current => ({...current, protectedBranches: names}));
            for (const picks of selected.values()) for (const name of picks) if (isProtectedBranch(name, names)) picks.delete(name);
            if (settingsBrowser) { settingsBrowser.protectedBranches = names; settingsBrowser.notice = t('Đã lưu nhánh bảo vệ. main/master luôn được giữ.'); }
            saveContextSoon();
            if (revision === viewRevision) modal = screen('settings');
          }, 'settings', false);
          render(); return;
        }
        if (p.kind === 'identity' && settingsBrowser) {
          await run(t`Lưu ${p.identityKey} (${p.scope})…`, async () => {
            const data = await work('configSet', {root: p.root, scope: p.scope!, key: p.identityKey!, value: p.value, roots: [...config.repos]});
            settingsBrowser!.data = data;
            const values = p.scope === 'global' ? data.global : data.local;
            const actual = values?.[p.identityKey === 'user.name' ? 'name' : 'email'].value;
            settingsBrowser!.notice = actual === p.value.trim() ? t`Đã lưu ${p.identityKey} (${p.scope}).` : t('Đã ghi cấu hình; include có thể ghi đè. Nhấn i xem nguồn.');
            if (revision === viewRevision) modal = screen('settings');
          }, 'settings');
          render(); return;
        }
        await run(t('Lưu cấu hình…'), async () => {
          if (p.kind === 'add') await addRepos([p.value.trim()]);
          if (p.kind === 'scan') {
            const roots = await scanRepos(expanded(p.value.trim()));
            if (!roots.length) throw new Error(t('Không tìm thấy repo trong phạm vi 2 cấp thư mục.'));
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
            log(t`Đổi nhánh đích thành ${target || t('kế thừa mặc định')}`, {repo: p.root, action: 'target.change'});
            if (settingsBrowser && modal?.kind === 'settings') {
              configureSettings();
              settingsBrowser.notice = t('Đã lưu nhánh merge đích.');
            }
          }
          if (p.kind === 'group') {
            const group = groupName(p.value);
            await persist(current => updateRepoInfo(current, p.root!, {group}));
            if (!group && repoFilter.startsWith('group:') && !config.repos.some(root => config.metadata?.[root]?.group === repoFilter.slice(6))) setRepoFilter('all');
            log(group ? t`Đã đặt nhóm ${group}` : t('Đã bỏ nhóm của repo'), {repo: p.root, action: 'repo.group', level: 'success'});
          }
        }, modal?.kind === 'settings' ? 'settings' : undefined, p.kind === 'add' || p.kind === 'scan');
      } catch (error) {
        if (revision === viewRevision) { modal = parent; prompt = p; prompt.error = redact(error instanceof Error ? error.message : String(error)); dialogFocus = 0; }
      } finally {
        if (activeForm === submission) activeForm = undefined;
      }
    } else if (str && !key.ctrl && !key.meta && !['up', 'down', 'tab'].includes(key.name || '')) {
      const inserted = [...safe(str)].slice(0, Math.max(0, 1000 - chars.length));
      chars.splice(cursor, 0, ...inserted); prompt.value = chars.join(''); prompt.cursor = cursor + inserted.length; prompt.error = undefined;
    }
    if (prompt?.kind === 'repo-search' && prompt.value !== before) followRepoSearch();
    render(); return;
}

/** Keys on the Settings page (app settings and Git identity). */
async function settingsKeys(str: string | undefined, key: Key) {
  if (!modal || !settingsBrowser) return;
    const browser = settingsBrowser;
    if (str === 'o' || str === 'd') { browser.section = str === 'o' ? 'app' : 'git'; browser.notice = ''; render(); return; }
    if (browser.section === 'app') {
      if (str === 'x') askValue(t('Xuất workspace tới file JSON:'), file + '.export.json', value => {
        if (path.resolve(value) === path.resolve(file)) throw new Error(t('Chọn file xuất khác cấu hình đang dùng.'));
        confirmAction(t('XUẤT WORKSPACE'), [path.resolve(value), t('Gồm cấu hình app và context repo; không gồm danh tính Git hoặc cache kết nối.')], async () => { await persistContext(); await exportWorkspace(value, config); });
      });
      else if (str === 'I') askValue(t('Nhập workspace từ file JSON:'), '', async value => { await useWorkspace(await importWorkspace(value)); });
      else if (str === 's') askValue(t('Tên preset:'), '', async name => { await persistContext(); await savePreset(file, name, config); browser.notice = t`Đã lưu preset ${name}.`; });
      else if (str === 'l') {
        const revision = viewRevision;
        const presets = await listPresets(file);
        if (revision !== viewRevision) return;
        childMenu(t('PRESETS · chọn bộ cấu hình'), Object.entries(presets).map(([name, value]) => ({label: name, action: () => useWorkspace(readBundle(value))})));
      }
      else if (str === 'K') {
        childMenu(t('KEYBINDINGS · chọn action'), actions.filter(action => action.group !== 'navigate' && !['app.quit', 'app.commands'].includes(action.id)).map(action => ({label: `${action.id} · ${effectiveKey(action)}`, action: () => askValue(t`Phím cho ${action.id} (trống = mặc định):`, config.keybindings?.[action.id] || '', async value => {
          const next = {...config.keybindings}; if (value) next[action.id] = value; else delete next[action.id];
          validateBindings(next);
          await persist(current => ({...current, keybindings: next})); browser.notice = t('Đã lưu phím; menu và footer dùng cùng action.');
        })})));
      }
      else if (str === 'v') advancedSettings();
      else if (key.name === 'up' || str === 'k') browser.appCursor = Math.max(0, browser.appCursor - 1);
      else if (key.name === 'down' || str === 'j') browser.appCursor = Math.min(lastAppRow, browser.appCursor + 1);
      else if (key.name === 'left' || key.name === 'right') {
        const change = browser.adjustApp(key.name === 'left' ? -1 : 1);
        if (change?.key === 'workerCount') await adjustWorkers(key.name === 'left' ? -1 : 1);
        else if (change?.key === 'language') await chooseLanguage(change.value);
        else if (change) await setToggle(change.key, change.value);
      }
      else if (str === '+' || str === '-' || str === '=') { browser.appCursor = 0; await adjustWorkers(str === '-' ? -1 : 1); }
      else if (str === 'w') editAppSetting(0);
      else if (str === 't') editAppSetting(1);
      else if (str === 'b') editAppSetting(2);
      else if (str === 'p') editAppSetting(5);
      else if (str === 'c' || (key.name === 'return' && browser.appCursor === 3)) await setToggle('cacheEnabled');
      else if (str === 'm' || (key.name === 'return' && browser.appCursor === 4)) await setToggle('mouseEnabled');
      else if (str === 'a') { browser.appCursor = 6; await setToggle('askPushAfterMergeAll'); }
      else if (str === 'n' || key.name === 'return' && browser.appCursor === languageRow) { browser.appCursor = languageRow; await chooseLanguage(nextLanguage(language())); }
      else if (key.name === 'return' && toggleRows[browser.appCursor]) await setToggle(toggleRows[browser.appCursor]!);
      else if (key.name === 'return') editAppSetting();
      else if (str === 'u' && current()) {
        assertMergeTarget(config.target, config.protectedBranches);
        await persist(currentConfig => updateRepoInfo(currentConfig, current()!, {target: undefined}));
        selected.get(current()!)?.delete(targetFor()); saveContextSoon();
        browser.repoTarget = undefined; browser.notice = t`Repo dùng nhánh mặc định: ${config.target}`;
      }
      render(); return;
    }
    if (key.name === 'up' || str === 'k') browser.cursor = 0;
    else if (key.name === 'down' || str === 'j') browser.cursor = 1;
    else if (key.name === 'tab') browser.choose(browser.scope === 'global' ? 'local' : 'global');
    else if (key.name === 'left' || key.name === 'right') browser.choose(key.name === 'left' ? 'global' : 'local');
    else if (str === 'g') browser.choose('global');
    else if (str === 'l') browser.choose('local');
    else if (key.name === 'return') editIdentity();
    else if (str === 'n') editIdentity('user.name');
    else if (str === 'e') editIdentity('user.email');
    else if (str === 'r') await openSettings();
    else if (str === 'u' && browser.scope === 'local' && browser.data.root) {
      const root = browser.data.root;
      modal = {title: t('DÙNG DANH TÍNH GIT KẾ THỪA'), lines: [root, '', t('Xóa user.name và user.email trực tiếp trong cấu hình local của repo.'),
        t('Git sẽ dùng cấu hình còn lại (global/system/include).')], offset: 0, confirm: true, backToSettings: true, primary: t('Dùng kế thừa'),
        action: async () => {
          const revision = viewRevision;
          browser.data = await work('configInherit', {root});
          browser.notice = browser.data.local?.name.value || browser.data.local?.email.value ? t('Đã bỏ khóa trực tiếp; include vẫn còn. Nhấn i xem nguồn.') : t('Đã xóa khóa local; Git dùng cấu hình kế thừa.');
          if (revision === viewRevision) modal = screen('settings');
        }};
    } else if (str === 'i' || str === '?') {
      const {data} = browser;
      modal = {title: t('SETTINGS · nguồn cấu hình Git'), offset: 0, parent: modal, backToSettings: true, lines: [
        gitVersion, t`Repo: ${data.root || t('(chưa chọn)')}`, t`Phạm vi chỉnh sửa: ${browser.scope}`, '',
        ...(['global', 'local', 'effective'] as const).flatMap(scope => {
          const values = data[scope];
          return values ? [scope.toUpperCase(), t`user.name: ${values.name.value || t('(trống)')}`, t`Nguồn: ${values.name.origin || t('(chưa có)')}`,
            t`user.email: ${values.email.value || t('(trống)')}`, t`Nguồn: ${values.email.origin || t('(chưa có)')}`, ''] : [];
        }),
        data.localError || '', t('Enter/n/e: chỉnh và lưu từng trường. g/l/Tab: chọn global hoặc local.'),
        t('Global là mặc định của người dùng hiện tại; cấu hình riêng có thể ghi đè.'),
        t('u ở local: bỏ khóa riêng và dùng cấu hình kế thừa. Danh tính áp dụng cho commit mới.'),
        t`Cấu hình ứng dụng: ${file}`, `Log: ${journal.file}`, t`Nhánh đích: ${config.target}`,
      ]};
    }
    render(); return;
}

/** Keys in the commit / file diff viewer. */
async function commitKeys(str: string | undefined, key: Key) {
  if (!modal || !commitBrowser) return;
    const browser = commitBrowser, {data} = browser;
    if (key.name === 'escape' || key.name === 'backspace') {
      if (browser.focus === 1) browser.focus = 0;
      else modal = modal.parent || (graphBrowser ? screen('graph') : undefined);
    }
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
    else if (str === '/') prompt = {kind: 'diff-search', label: browser.focus ? t('Tìm trong diff:') : t('Tìm file:'), value: browser.focus ? browser.diffQuery : browser.fileQuery};
    else if (str === 'r' && browser.loadedIndex >= 0) await loadCommitFile(browser.loadedIndex);
    else if (str === 'v' && browser.loadedIndex >= 0) { browser.word = !browser.word; await loadCommitFile(browser.loadedIndex); browser.notice = browser.word ? t('Word diff: [-xóa-] {+thêm+}') : 'Unified diff'; }
    else if (str === 'E' && browser.selectedFile) {
      const from = comparison?.fromSha || browser.data.parents[0], file = browser.selectedFile.file.path;
      if (!from) browser.notice = t('Root commit không có ref gốc để mở difftool.');
      else await run(t('Đang mở difftool…'), async () => {
        await withExternalTerminal(() => externalDiff(browser.data.root, from, browser.data.sha, file));
      }, 'commit', false);
    }
    else if (str === '0') { browser.fileQuery = ''; browser.diffQuery = ''; browser.fileCursor = 0; browser.notice = ''; }
    else if (key.name === 'return' && browser.focus === 0 && browser.selectedFile) { const index = browser.selectedFile.index; browser.focus = 1; await loadCommitFile(index); }
    else if (str === 'i') modal = {title: `COMMIT INFO · ${data.shortSha}`, offset: 0, parent: modal, backToCommit: true, lines: [
      `SHA: ${data.sha}`, t`Tác giả: ${data.author} <${data.email}>`, t`Ngày: ${data.date}`,
      `Parents: ${data.parents.join(', ') || '(root commit)'}`, data.parents.length > 1 ? t('Merge commit: diff so với parent đầu tiên.') : '',
      '', 'MESSAGE', data.body, '', `FILES · ${data.files.length}`,
      ...data.files.map(file => `${file.status} ${file.oldPath ? file.oldPath + ' → ' : ''}${file.path}`),
    ].flatMap(line => line.split('\n'))};
    else if (str === '?') modal = {title: t('COMMIT DIFF · phím tắt'), offset: 0, parent: modal, backToCommit: true, lines: [
      t('Tab: chuyển danh sách file / nội dung diff. ↑↓, PgUp/PgDn, Home/End: di chuyển.'),
      t('Enter ở danh sách file: mở diff. ←→ hoặc h/l: cuộn ngang phần code.'),
      t('Xanh: dòng thêm (+), đỏ: dòng xóa (−). Hai cột số là dòng cũ / dòng mới.'),
      t('A file mới, M chỉnh sửa, D xóa, R đổi tên. File binary hiển thị thông báo thay vì diff văn bản.'),
      t('/: tìm file hoặc nội dung theo cột đang mở. n/N: kết quả diff tiếp/trước. 0: bỏ tìm kiếm.'),
      t('i: message đầy đủ, tác giả, SHA, parents và danh sách file. r: đọc lại diff.'),
      t('Merge commit được so với parent đầu tiên; root commit hiển thị các file mới.'),
      t('Esc/Backspace: từ diff về danh sách file; ở danh sách quay lại màn hình đã mở commit.'),
    ]};
    render(); return;
}

/** Keys on the Branch page (branch list and Git graph). */
async function graphKeys(str: string | undefined, key: Key) {
  if (!modal || !graphBrowser) return;
    const browser = graphBrowser, {data} = browser;
    if (str === 'e') chooseGraphRepo();
    else if (str === 'E') renameRepo(data.root);
    else if (str === '[' || str === ']') {
      const index = config.repos.indexOf(data.root) + (str === '[' ? -1 : 1);
      if (index >= 0 && index < config.repos.length) await switchGraphRepo(config.repos[index]!);
    }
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
    else if (str === '/') prompt = {kind: 'graph-search', label: browser.focus ? t('Tìm commit (SHA/message/tác giả):') : t('Tìm branch:'), value: browser.focus ? browser.commitQuery : browser.branchQuery};
    else if (str === 'r') await loadGraph(data.root, data.ref, data.limit, true);
    else if (str === 'C') await openInspect('working', data.root);
    else if (str === 'f') await transferGraphBranch('pull');
    else if (str === 'I') await transferGraphBranch('push');
    else if (str === 'a') { browser.branchQuery = ''; browser.branchCursor = 0; await loadGraph(data.root, undefined, data.limit); }
    else if (str === 't') {
      const commit = browser.selectedCommit;
      const tags = commit ? (data.tags || []).filter(tag => tag.sha === commit.sha) : [];
      modal = {title: `TAGS${commit ? ' · ' + commit.shortSha : ''}`, lines: tags.length ? tags.flatMap(tag => [
        `Tag: ${tag.name}`, `Ref: ${tag.ref}`, `Commit: ${tag.sha}`, t`Loại: ${tag.kind === 'annotated' ? t('Annotated (có chú thích)') : 'Lightweight'}`,
        ...(tag.kind === 'annotated' ? [t`Người tạo: ${tag.tagger || '—'}`, t`Ngày: ${tag.date || '—'}`, t`Tóm tắt: ${tag.subject.replace(/\r?\n/g, ' ') || '—'}`] : []), '',
      ]) : [t('Commit đang chọn không có tag.')], offset: 0, parent: modal, backToGraph: true};
    }
    else if (str === 'c') {
      const commit = browser.selectedCommit;
      if (commit) prompt = {kind: 'tag-name', label: t`Tên tag tại ${commit.shortSha}:`, value: '', root: data.root, sha: commit.sha};
      else browser.notice = t('Repo chưa có commit để tạo tag.');
    }
    else if (str === 'd') chooseGraphTag('delete');
    else if (str === 'p') chooseGraphTag('push');
    else if (str === 'b') {
      const sha = (browser.focus === 0 ? browser.selectedBranch.branch?.sha : undefined) || browser.selectedCommit?.sha;
      if (sha) prompt = {kind: 'branch-name', label: t`Tên branch mới tại ${sha.slice(0, 8)}:`, value: '', root: data.root, sha};
      else browser.notice = t('Repo chưa có commit để tạo branch.');
    }
    else if (str === 'x') deleteGraphBranch();
    else if (str === 'R') {
      const branch = browser.selectedBranch.branch, reason = disabledReason(actions.find(action => action.id === 'branch.rename')!, actionState('graph'));
      if (reason) browser.notice = reason;
      else if (branch) prompt = {kind: 'branch-rename', label: t('Tên branch mới:'), value: branch.name, draftName: branch.name, sha: branch.sha, root: data.root};
    }
    else if (str === 'i') {
      const branch = browser.selectedBranch.branch, parent = modal, revision = viewRevision;
      await run(t('Đọc upstream / worktree…'), async () => {
        const trees = await work('worktreeInfo', {root: data.root});
        if (revision === viewRevision) modal = {title: 'BRANCH · upstream / worktree', offset: 0, parent, lines: branch ? [`Branch: ${branch.name}`, `Ref: ${branch.ref}`, `SHA: ${branch.sha}`, t`Upstream: ${branch.upstream || t('Chưa đặt')}`, `Ahead: ${branch.ahead} · behind: ${branch.behind}`, ...trees.filter(tree => tree.branch === branch.name).map(tree => `Worktree: ${tree.path}`)] : trees.map(tree => `${tree.branch || '(detached)'} · ${tree.path}`)};
      }, 'graph', false);
    }
    else if (str === 'F') prompt = {kind: 'history-path', label: t('Lọc lịch sử theo file (trống = tất cả):'), value: data.filePath || ''};
    else if (str === 'y') {
      const value = browser.focus === 0 ? browser.selectedBranch.ref && browser.selectedBranch.name : browser.selectedCommit?.sha;
      if (!value) browser.notice = browser.focus === 0 ? t('Chọn một branch để sao chép tên.') : t('Chưa có commit để sao chép SHA.');
      else await run(t('Sao chép…'), async () => { await copyText(value); browser.notice = t`Đã sao chép ${value} vào clipboard.`; }, 'graph', false);
    }
    else if (str === 'P') {
      const branch = browser.selectedBranch.branch;
      if (!branch || branch.kind !== 'local') browser.notice = t('Chọn branch local để mở trang tạo PR.');
      else await run(t('Mở trang Pull Request…'), async () => openUrl(await pullRequestUrl(data.root, branch.name)), 'graph', false);
    }
    else if (str === 'M') {
      const sha = browser.selectedCommit?.sha;
      if (!sha) browser.notice = t('Chọn commit để mở Git workflow.');
      else childMenu(t('GIT WORKFLOW · local, có preview'), [
        ...(['cherryPick', 'revert', 'rebase', 'squash', 'fixup'] as const).map(kind => ({label: `${operationLabels[kind]} · ${sha.slice(0, 8)}`, action: () => previewOperation({kind, sha}, data.root)})),
        {label: t('Bisect · mốc A là good, commit đang chọn là bad'), action: async () => { if (markedRef?.root !== data.root) throw new Error(t('Đánh dấu commit good bằng u trước.')); await previewOperation({kind: 'bisectStart', good: markedRef.sha, bad: sha}, data.root); }},
        ...(['continue', 'skip', 'abort', 'bisectGood', 'bisectBad', 'bisectSkip', 'bisectReset'] as const).map(kind => ({label: operationLabels[kind], action: () => previewOperation({kind}, data.root)})),
      ]);
    }
    else if (str === 'u' || str === 'o') {
      const branch = browser.focus === 0 ? browser.selectedBranch.branch : undefined;
      const sha = branch?.sha || browser.selectedCommit?.sha, name = branch?.ref || browser.selectedCommit?.shortSha || '';
      if (sha && str === 'u') { markedRef = {root: data.root, sha, label: name}; browser.notice = t`Ref A: ${name}. Chọn B rồi nhấn o để so sánh.`; }
      else if (sha && markedRef?.root === data.root) {
        const parent = modal, revision = viewRevision, from = markedRef.sha;
        await run(t('Đang so sánh hai ref…'), async () => {
          const result = await work('compare', {root: data.root, from, to: sha});
          if (revision !== viewRevision) return;
          const commit = new CommitBrowser(result.data);
          if (result.data.files.length) commit.load(0, await work('compareDiff', {root: data.root, comparison: result, file: 0}));
          if (revision !== viewRevision) return;
          comparison = result; commitBrowser = commit;
          modal = {title: t('SO SÁNH HAI REF'), lines: [], offset: 0, kind: 'commit', parent};
        }, 'graph', false);
      } else browser.notice = t('Nhấn u để đánh dấu ref A trước khi so sánh.');
    }
    else if (str === '+' || str === '=') {
      if (data.limited && data.limit < 1000) await loadGraph(data.root, data.ref, Math.min(1000, data.limit * 2), true);
      else browser.notice = data.limited ? t('Đang hiển thị giới hạn 1.000 commit. Chọn branch để thu hẹp lịch sử.') : t('Đã hiển thị toàn bộ lịch sử trong phạm vi này.');
    } else if (key.name === 'return') {
      if (browser.focus === 0) { browser.focus = 1; browser.horizontal = 0; await loadGraph(data.root, browser.selectedBranch.ref, data.limit); }
      else if (browser.selectedCommit) {
        const commit = browser.selectedCommit;
        await loadCommit(data.root, commit.sha);
      }
    } else if (str === '?') modal = {title: t('BRANCH · phím tắt'), offset: 0, parent: modal, backToGraph: true, lines: helpLines('graph', [
      t('Tab: chuyển cột branch / lịch sử. ↑↓ hoặc j/k: chọn branch hoặc commit.'),
      t('C: stage/unstage, xem diff và commit trên HEAD hiện tại; Esc quay lại Branch.'),
      t('f: pull branch local đang chọn theo upstream, chỉ fast-forward. I: chọn remote và push branch.'),
      t('Pull/push cần preview + xác nhận; main/master và nhánh bảo vệ chỉ được pull.'),
      t('Enter ở branch: lọc lịch sử theo nhánh. Enter ở commit: xem tác giả, message đầy đủ và file thay đổi.'),
      t('L luôn cyan, R luôn tím, kể cả dòng L/R đồng nhất. HEAD = hiện tại; ◆ = merge commit.'),
      t('Tag màu vàng trên commit. t: tên, loại, commit và chú thích tag; / cũng tìm được tên tag.'),
      t('c: tạo tag tại commit đang chọn; chú thích trống = lightweight, có nội dung = annotated.'),
      t('d: chọn và xóa tag local. p: chọn tag và remote để push. Mỗi thao tác cần xác nhận y.'),
      t('b: tạo branch local từ branch ở cột trái hoặc commit ở cột phải; không checkout.'),
      t('x: xóa branch local đã chọn; ở dòng tất cả sẽ mở danh sách chọn. Cần xác nhận y.'),
      t('Không xóa branch được bảo vệ, branch đang checkout/worktree hoặc branch chưa merge.'),
      t('a: xem tất cả branch. v: đổi loại branch local / remote / tất cả.'),
      t('/: tìm branch hoặc tìm commit theo cột đang mở. n/N: kết quả commit tiếp/trước.'),
      t('←→ hoặc h/l: cuộn ngang. PgUp/PgDn, Home/End: di chuyển nhanh.'),
      t('+: tải thêm lịch sử, từ 200 đến tối đa 1.000 commit. r: tải lại.'),
      t('Duyệt branch/commit không checkout. Tạo/xóa branch chỉ tác động local sau xác nhận.'),
      t('Esc: từ Git Graph về danh sách branch; ở danh sách giữ nguyên màn hình Branch.'),
      t('Chọn 1–5 hoặc click tab để đổi màn hình chính. Chi tiết commit giữ nguyên vị trí khi quay lại.'),
    ])};
    render(); return;
}

const keyboard = new PassThrough();
emitKeypressEvents(keyboard);
function keyboardInput(str: string | undefined, key: Key) {
  driverInputRevision++;
  notice = ''; clearViewNotice(backgroundModal(modal));
  lastClick.time = 0;
  const revision = viewRevision;
  void activityGate.run(() => input(str, key)).catch(error => { if (revision === viewRevision) inputError(error); else log(String(error), {level: 'error'}); }).finally(() => render(true));
}
terminalInput = new TerminalInput(text => { keyboard.write(text); }, event => {
  driverInputRevision++;
  const revision = viewRevision;
  void activityGate.run(() => mouseInput(event)).catch(error => { if (revision === viewRevision) inputError(error); else log(String(error), {level: 'error'}); }).finally(() => render(true));
}, {
  key: event => keyboardInput(event.text, event.key),
  paste: text => {
    // Paste edits a field atomically; embedded Enter, Escape and shortcuts never execute.
    if (prompt || modal?.kind === 'menu' && (modal.commandContext || modal.repoPicker)) keyboardInput(text.replace(/[\x00-\x1f\x7f-\x9f]/g, ''), {});
  },
});
if (process.stdin.isTTY) process.stdin.setRawMode(true);
if (!testDriver) process.stdout.write('\x1b[?1049h\x1b[?25l\x1b[2J' + pasteOn + (config.mouseEnabled === false ? mouseOff : mouseOn));
keyboard.on('keypress', keyboardInput);
process.stdin.on('data', (chunk: Buffer) => terminalInput?.feed(chunk));
process.stdout.on('resize', () => render(true));
process.on('SIGINT', () => { if (!externalActive) requestQuit(); });
process.on('SIGTERM', requestQuit);
process.on('exit', cleanup);
const ticker = setInterval(() => { if (busy || shuttingDown || pool.hasWork || modal?.kind === 'workers') { frame++; render(); } }, 140);
let lastRefresh = Date.now(), lastFetch = Date.now(), backgroundReading = false;
const refreshTicker = setInterval(() => {
  if (exiting || shuttingDown || busy || prompt || backgroundReading) return;
  const now = Date.now(), seconds = config.refreshSeconds ?? 15;
  if (seconds && now - lastRefresh >= seconds * 1000 && (!modal || ['graph', 'inspect'].includes(modal.kind || ''))) {
    lastRefresh = now; backgroundReading = true;
    const revision = viewRevision, screen = modal;
    void (async () => {
      if (screen?.kind === 'graph' && graphBrowser) {
        const browser = graphBrowser, {root, ref, limit, filePath} = browser.data;
        const data = await work('graph', {root, ref, limit, filePath}, -1);
        if (revision === viewRevision && screen === modal && browser === graphBrowser) browser.replace(data, true);
      } else if (screen?.kind === 'inspect' && screen.browser) {
        const browser = screen.browser, data = await work('inspect', {root: browser.data.root, view: browser.data.kind}, -1);
        if (revision === viewRevision && screen === modal) browser.replace(data);
      } else await refresh(true);
    })().catch(error => {
      if (revision === viewRevision && screen === modal && graphBrowser && screen?.kind === 'graph') graphBrowser.notice = t`Giữ dữ liệu cũ · tải mới lỗi: ${String(error)}`;
      log(t`Không làm mới được dữ liệu: ${String(error)}`, {level: 'error', action: 'refresh'});
    }).finally(() => { backgroundReading = false; render(); });
  }
  const fetchSeconds = config.autoFetchSeconds ?? 0;
  if (fetchSeconds && current() && now - lastFetch >= fetchSeconds * 1000 && !pool.hasWork) {
    lastFetch = now;
    void work('fetch', {roots: [current()!]}).catch(error => log(`Auto-fetch: ${String(error)}`, {level: 'error', action: 'fetch.auto'}));
  }
}, 1000);
refreshTicker.unref();
ticker.unref();
/**
 * The Git repo the program was started in, when nothing else was asked for. run.bat passes the
 * caller's folder in KAPYGIT_START_DIR; the app's own checkout (run.bat, npm start) never counts.
 */
async function startRepo(): Promise<string | undefined> {
  if (paths.length || scans.length || startWithLogs || startWithSettings || startWithWorkspace) return undefined;
  return startRepository(startDirectory, config.repos);
}
let startRoot: string | undefined;
await run(t('Mở workspace…'), async () => {
  if (config.repos.some(root => !config.metadata?.[root])) await persist(current => updateRepoInfos(current, current.repos.filter(root => !current.metadata?.[root]).map(root => ({root, changes: {}}))));
  if (paths.length) await addRepos(paths);
  for (const input of scans) await addRepos(await scanRepos(expanded(input)));
  startRoot = await startRepo();
  if (startRoot && !config.repos.includes(startRoot)) {
    await addRepos([startRoot], false);
    notify(t`Đã thêm ${label(startRoot)} vào workspace · chưa chọn cho Merge các repo đã chọn (Space ở Workspace để chọn)`, 'success');
  }
  if (startRoot) { repoCursor = Math.max(0, config.repos.indexOf(startRoot)); branchCursor = 0; saveContextSoon(); }
  if (!startWithLogs && !startWithSettings) checkRepos(config.repos);
  log(t`Workspace sẵn sàng · đích ${config.target}`);
});
if (startWithLogs && !exiting && !shuttingDown) { showLogs(); render(); }
else if (startWithSettings && !exiting && !shuttingDown) await openSettings();
else if (startRoot && config.repos.includes(startRoot) && !exiting && !shuttingDown) await loadGraph(startRoot, undefined, 200, false, true);

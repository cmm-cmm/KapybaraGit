import {align, color as c, fit, formatTime, joinColumns, keycap, panel, safe, surface, viewport, width} from './screen.ts';
import type {WorkerStatus, Job} from './pool.ts';
import type {LogEntry} from './journal.ts';
import type {Branch, RepoStatus} from './git.ts';
import {isProtectedBranch} from './git.ts';
import type {MouseMap} from './mouse.ts';
import {appVersion} from './version.ts';
import {actionButtons, contextActions} from './actions.ts';
import {t} from './i18n.ts';

export type Page = 'workspace' | 'logs' | 'workers' | 'graph' | 'settings';
export function ago(value?: string): string {
  if (!value) return t('chưa chạy');
  const seconds = Math.max(0, Math.floor((Date.now() - Date.parse(value)) / 1000));
  return seconds < 60 ? t('vừa xong') : seconds < 3600 ? t`${Math.floor(seconds / 60)}p trước` : seconds < 86400 ? t`${Math.floor(seconds / 3600)}g trước` : t`${Math.floor(seconds / 86400)} ngày trước`;
}
export function buttons(items: {key: string; label: string}[], mouse?: MouseMap, size?: number): string {
  const parts = items.map(({key, label}) => keycap(key, label));
  const gaps = Math.max(0, parts.length - 1);
  const contentWidth = parts.reduce((sum, text) => sum + width(text), 0);
  const gap = size === undefined || !gaps ? 2 : Math.max(2, Math.min(4, Math.floor((size - contentWidth) / gaps)));
  const spare = Math.max(0, (size ?? 0) - contentWidth - gap * gaps);
  const padding = Math.floor(spare / 2);
  let x = padding;
  return ' '.repeat(padding) + parts.map((text, index) => {
    mouse?.add(x, 0, width(text), 1, () => mouse.key(items[index]!.key));
    if (index === parts.length - 1) return text;
    x += width(text) + gap;
    return text + ' '.repeat(gap);
  }).join('') + ' '.repeat(spare - padding);
}

export function flowButtons(items: {key: string; label: string}[], size: number, mouse?: MouseMap): string[] {
  if (size <= 0 || !items.length) return [];
  const rows = [''];
  let x = 0, y = 0;
  for (const {key, label} of items) {
    const raw = keycap(key, label), text = fit(raw, Math.min(size, width(raw)));
    if (x && x + 2 + width(text) > size) { rows.push(''); y++; x = 0; }
    if (x) { rows[y] += '  '; x += 2; }
    mouse?.add(x, y, width(text), 1, () => mouse.key(key));
    rows[y] += text; x += width(text);
  }
  return rows;
}

export function footerActions(inModal: boolean, graph = false, focus?: number): {key: string; label: string}[] {
  return [
    ...(graph ? focus === undefined ? contextActions('graph').filter(action => ['branch.create', 'branch.delete', 'tag.create', 'tag.delete', 'tag.push', 'tag.info'].includes(action.id)).map(action => ({key: action.key, label: action.label})) : actionButtons('graph', focus) : []),
    // Pages 1–5 are clickable tabs in the header; repeating them here only cost a footer row.
    ...(inModal ? [{key: 'Esc', label: t('quay lại')}] : actionButtons('workspace')),
    {key: 'Ctrl+P', label: t('lệnh')}, {key: 'Tab', label: t('cột')}, {key: 'Space', label: t('chọn')}, {key: '?', label: 'help'}, {key: 'q', label: t('thoát')},
  ];
}

export function selectionIndicator(checked: boolean): string {
  return surface(checked ? c.bold(c.green(' ● ')) : c.muted(' ○ '), checked ? 22 : 238);
}

export interface RepositoryIndicator {dirty?: number; operation?: string; branches?: readonly {ahead: number; behind: number}[]}
export function repositoryState(snapshot: RepositoryIndicator | undefined, error = false, cached = false) {
  const pending = snapshot?.dirty || snapshot?.branches?.some(branch => branch.ahead || branch.behind);
  const tint = error ? c.red : cached ? c.muted : snapshot?.operation ? c.red : snapshot?.dirty === undefined ? c.muted : pending ? c.yellow : c.green;
  return {tint, count: snapshot?.dirty === undefined ? '—' : String(snapshot.dirty)};
}
export function repositoryRows(name: string, checked: boolean, cursor: boolean, active: boolean, snapshot: RepoStatus | undefined, error: boolean, connection: {text: string; color: (s: string) => string}, size: number, expanded: boolean, cached = false): string[] {
  const {tint, count} = repositoryState(snapshot, error, cached);
  const prefix = `${cursor ? '›' : ' '} ${selectionIndicator(checked)} ${tint('●')} `;
  const line = prefix + align(safe(name), tint(count), size - width(prefix));
  const result = [active ? surface(line, 24) : line];
  if (expanded) {
    const detail = error ? t('không đọc được repo') : snapshot?.operation || (!snapshot ? t('đang đọc trạng thái') : snapshot.dirty ? t`${snapshot.dirty} thay đổi` : snapshot.branch);
    result.push(fit(`      ${connection.color(connection.text)} ${c.dim('·')} ${c.muted(safe(detail))}`, size));
  }
  return result;
}

export function branchLabel(name: string, branch: Pick<Branch, 'current' | 'ahead' | 'behind'>, dirty: number, protectedBranch: boolean, tint: (text: string) => string = value => value, different = false): string {
  const changed = different || branch.ahead > 0 || branch.behind > 0 || branch.current && dirty > 0;
  const text = (protectedBranch ? c.yellow : changed ? c.red : tint)(safe(name));
  return changed ? c.bold(text) : text;
}

export function branchRow(branch: Branch, checked: boolean, cursor: boolean, active: boolean, size: number, protectedBranches: readonly string[] = [], dirty = 0): string {
  const protectedBranch = isProtectedBranch(branch.name, protectedBranches);
  const indicator = protectedBranch ? surface(c.yellow(' ○ '), 238) : selectionIndicator(checked);
  const prefix = `${cursor ? '›' : ' '} ${indicator} ${branch.current ? c.cyan('*') : ' '} `;
  const status = branch.upstream ? `${c.green('↑' + branch.ahead)} ${c.yellow('↓' + branch.behind)}` : c.dim('local');
  const row = prefix + align(branchLabel(branch.name, branch, dirty, protectedBranch), status, size - width(prefix));
  return active ? surface(row, 24) : row;
}

export function header(size: number, compact: boolean, state: {page: Page; repos: number; clean: number; online: number; checked: number; target: string; workers: number; active: number; queued: number; crumbs?: readonly string[]}, mouse?: MouseMap): string[] {
  const name = c.bold(`${c.cyan('Ka')}${c.blue('py')}${c.violet('ba')}${c.red('ra')} ${c.yellow('Git')}`);
  // Breadcrumb: where you are (page › repo › item), the same shape on every screen.
  const crumbs = state.crumbs?.length ? state.crumbs.map((crumb, index, all) => index === all.length - 1 ? c.bold(safe(crumb)) : c.muted(safe(crumb))).join(c.dim(' › ')) : c.muted('GIT WORKSPACE');
  const brand = ` ${name} ${c.dim('v' + appVersion)}  ${c.dim('/')}  ${crumbs}`;
  const line = align(brand, `${c.violet('↳ ' + safe(state.target))}  ${c.green('●')} ${c.muted('LOCAL')}`, size);
  const tabs: [Page, string, string][] = [['workspace', '1', 'Workspace'], ['graph', '2', 'Branch'], ['logs', '3', 'Logs'], ['workers', '4', 'Workers'], ['settings', '5', 'Settings']];
  let tabX = 0;
  const nav = tabs.map(([page, key, text]) => {
    const label = ` ${key} ${text} `;
    mouse?.add(tabX, 1, width(label), 1, () => mouse.key(key));
    tabX += width(label) + 2;
    return state.page === page ? surface(label, 24) : ` ${c.dim(key)} ${c.muted(text)} `;
  }).join('  ');
  if (compact) {
    // Stats share the tab row when it fits, so compact pages spend two rows on chrome instead of four.
    const dot = c.dim(' · ');
    const stats = t`${c.cyan(`${state.repos} repo`)}${dot}${c.green(`${state.online} online`)}${dot}${c.muted(t`${state.checked} chọn`)}${dot}${(state.active || state.queued ? c.yellow : c.muted)(t`${state.active} chạy/${state.queued} chờ`)}`;
    return width(nav) + 2 + width(stats) <= size ? [line, nav + ' '.repeat(size - width(nav) - width(stats)) + stats] : [line, nav, stats];
  }
  const widths = Array.from({length: 4}, (_, i) => Math.floor((size - 3) / 4) + (i < (size - 3) % 4 ? 1 : 0));
  const cards = [
    panel('WORKSPACE', [c.bold(c.cyan(`${String(state.repos).padStart(2, '0')} repositories`)), c.muted(t`${state.checked} đã chọn · ${state.clean} sạch`)], widths[0]!, 5),
    panel('GIT CONNECTION', [c.bold(c.green(`${String(state.online).padStart(2, '0')} / ${String(state.repos).padStart(2, '0')} online`)), c.muted(t('c repo · C tất cả'))], widths[1]!, 5),
    panel('MERGE TARGET', [c.bold(c.violet(`↳ ${safe(state.target)}`)), c.muted(t('m từng repo · B tất cả'))], widths[2]!, 5),
    panel('SESSION WORKERS', [c.bold(c.blue(t`${state.workers} worker hoạt động`)), c.muted(t`${state.active} đang chạy · ${state.queued} chờ`)], widths[3]!, 5),
  ];
  return [line, nav, ...joinColumns(cards), ''];
}

export function activity(entries: LogEntry[], size: number, height: number, label: (root: string) => string, error: string): string[] {
  const rows = entries.slice(-(height - 3)).map(entry => {
    const time = formatTime(new Date(entry.timestamp));
    const severity = entry.level === 'error' ? c.red : entry.level === 'success' ? c.green : c.blue;
    const icon = entry.level === 'error' ? '!' : entry.level === 'success' ? '✓' : '·';
    const repo = entry.repo ? label(entry.repo) : 'system';
    return `${c.dim(time)}  ${severity(icon)} ${c.muted(fit(repo, Math.min(16, Math.floor(size / 5))))} ${safe(entry.message)}`;
  });
  if (!rows.length) rows.push(c.muted(t('Chưa có tác vụ. Nhấn a để thêm repo đầu tiên.')));
  return panel(error ? t('ACTIVITY · LỖI GHI LOG') : 'ACTIVITY', rows, size, height);
}

export function workerView(workers: WorkerStatus[], jobs: Job[], size: number, height: number, offset: number, label: (root: string) => string, mouse?: MouseMap, cursor = 0, select?: (index: number) => void): string[] {
  const summaryHeight = height >= 15 && workers.length ? 6 : 0;
  const cards = summaryHeight ? joinColumns(workers.map((w, i) => {
    const available = size - workers.length + 1;
    const length = Math.floor(available / workers.length) + (i < available % workers.length ? 1 : 0);
    const tint = w.status === 'failed' ? c.red : w.status === 'busy' ? c.yellow : c.green;
    const age = w.heartbeat ? `${Math.floor((Date.now() - w.heartbeat) / 1000)}s` : '—';
    return panel(`WORKER ${w.number} · T${w.threadId}`, [tint(c.bold(`● ${w.status.toUpperCase()}`)), c.muted(w.retiring ? t('Đang dừng sau job') : t`heartbeat ${age} · ${w.completed} hoàn tất`),
      c.muted(w.job ? `Job ${w.job.slice(0, 8)}` : t('Sẵn sàng nhận tác vụ'))], length, summaryHeight, w.status === 'busy');
  })) : [];
  const list = jobs.slice().reverse();
  const tableHeight = height - summaryHeight;
  const count = Math.max(1, tableHeight - 4);
  const rows = list.slice(Math.max(0, offset), Math.max(0, offset) + count).map((j, row) => {
    const index = Math.max(0, offset) + row;
    mouse?.add(2, summaryHeight + 3 + row, size - 4, 1, async event => { select?.(index); if (event.double && index === cursor) await mouse.key('Enter'); });
    const tint = j.status === 'failed' ? c.red : j.status === 'success' ? c.green : j.status === 'running' ? c.yellow : c.muted;
    const seconds = (((j.endedAt || Date.now()) - (j.startedAt || j.createdAt)) / 1000).toFixed(1);
    const text = `${index === cursor ? '›' : ' '} ${tint(fit(j.status.toUpperCase(), 8))} ${c.blue(fit(j.kind, 9))} ${fit(j.roots.map(label).join(', '), Math.max(10, Math.floor(size * .2)))} ${c.dim(`${j.worker ? 'W' + j.worker : '—'} ${seconds}s`)}  ${safe(j.message)}`;
    return index === cursor ? c.selected(fit(text, size - 4)) : text;
  });
  if (!rows.length) rows.push('', c.muted(t('  Hàng đợi trống. m để merge một repo, B để merge tất cả.')));
  while (rows.length < count) rows.push('');
  return [...cards, ...panel('JOB QUEUE', [c.muted(t`${jobs.filter(j => j.status === 'running').length} đang chạy · ${jobs.filter(j => j.status === 'queued').length} đang chờ · worker trong phiên TUI`),
    ...rows], size, tableHeight, true)];
}

export function actionMenu(title: string, items: {label: string}[], cursor: number, size: number, height: number, mouse?: MouseMap, activate?: (index: number) => Promise<void>): string[] {
  mouse?.add(0, 0, size, height, undefined, delta => mouse.key(delta < 0 ? 'up' : 'down'));
  const content = viewport(items, cursor, Math.max(1, height - 6)).map(({item, index}, rowIndex) => {
    mouse?.add(2, rowIndex + 4, size - 4, 1, () => activate?.(index));
    const row = ` ${index === cursor ? '›' : ' '} ${item.label}`;
    return index === cursor ? c.selected(fit(row, size - 4)) : c.muted(row);
  });
  while (content.length < height - 6) content.push('');
  return panel(title, [c.muted(t('Chọn một mục · Esc/chuột phải để quay lại')), '', ...content,
    t`${keycap('↑↓', t('chọn'))}  ${keycap('Enter', t('thực hiện'))}  ${keycap('Esc', t('quay lại'))}`], size, height, true);
}

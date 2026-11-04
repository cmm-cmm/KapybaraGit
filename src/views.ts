import {align, color as c, fit, joinColumns, keycap, panel, safe, surface, viewport} from './screen.ts';
import type {WorkerStatus, Job} from './pool.ts';
import type {LogEntry} from './journal.ts';

export type Page = 'workspace' | 'logs' | 'workers' | 'graph' | 'settings';
export function ago(value?: string): string {
  if (!value) return 'chưa chạy';
  const seconds = Math.max(0, Math.floor((Date.now() - Date.parse(value)) / 1000));
  return seconds < 60 ? 'vừa xong' : seconds < 3600 ? `${Math.floor(seconds / 60)}p trước` : seconds < 86400 ? `${Math.floor(seconds / 3600)}g trước` : `${Math.floor(seconds / 86400)} ngày trước`;
}
export function header(size: number, compact: boolean, state: {page: Page; repos: number; clean: number; online: number; checked: number; target: string; workers: number; active: number; queued: number}): string[] {
  const name = c.bold(`${c.cyan('Ka')}${c.blue('py')}${c.violet('ba')}${c.red('ra')} ${c.yellow('Git')}`);
  const brand = ` ${name}  ${c.dim('/')}  ${c.muted('GIT WORKSPACE')}`;
  const line = align(brand, `${c.violet('↳ ' + safe(state.target))}  ${c.green('●')} ${c.muted('LOCAL')}`, size);
  const tabs: [Page, string, string][] = [['workspace', '1', 'Workspace'], ['logs', '2', 'Logs'], ['workers', '3', 'Workers'], ['graph', '4', 'Graph'], ['settings', '5', 'Settings']];
  const nav = tabs.map(([page, key, text]) => state.page === page ? surface(` ${key} ${text} `, 24) : ` ${c.dim(key)} ${c.muted(text)} `).join('  ');
  if (compact) return [line, nav,
    `${c.cyan(`${state.repos} repos`)}  ${c.green(`${state.online} online`)}  ${c.muted(`${state.checked} chọn`)}  ${c.violet(`${state.workers} workers`)}  ${c.yellow(`${state.active} chạy / ${state.queued} chờ`)}`, ''];
  const widths = Array.from({length: 4}, (_, i) => Math.floor((size - 3) / 4) + (i < (size - 3) % 4 ? 1 : 0));
  const cards = [
    panel('WORKSPACE', [c.bold(c.cyan(`${String(state.repos).padStart(2, '0')} repositories`)), c.muted(`${state.checked} đã chọn · ${state.clean} sạch`)], widths[0]!, 5),
    panel('GIT CONNECTION', [c.bold(c.green(`${String(state.online).padStart(2, '0')} / ${String(state.repos).padStart(2, '0')} online`)), c.muted('c repo · C tất cả')], widths[1]!, 5),
    panel('MERGE TARGET', [c.bold(c.violet(`↳ ${safe(state.target)}`)), c.muted('m từng repo · B tất cả')], widths[2]!, 5),
    panel('SESSION WORKERS', [c.bold(c.blue(`${state.workers} worker hoạt động`)), c.muted(`${state.active} đang chạy · ${state.queued} chờ`)], widths[3]!, 5),
  ];
  return [line, nav, ...joinColumns(cards), ''];
}

export function activity(entries: LogEntry[], size: number, height: number, label: (root: string) => string, error: string): string[] {
  const rows = entries.slice(-(height - 3)).map(entry => {
    const time = new Date(entry.timestamp).toLocaleTimeString('vi-VN', {hour12: false});
    const severity = entry.level === 'error' ? c.red : entry.level === 'success' ? c.green : c.blue;
    const icon = entry.level === 'error' ? '!' : entry.level === 'success' ? '✓' : '·';
    const repo = entry.repo ? label(entry.repo) : 'system';
    return `${c.dim(time)}  ${severity(icon)} ${c.muted(fit(repo, Math.min(16, Math.floor(size / 5))))} ${safe(entry.message)}`;
  });
  if (!rows.length) rows.push(c.muted('Chưa có tác vụ. Nhấn a để thêm repo đầu tiên.'));
  return panel(error ? 'ACTIVITY · LỖI GHI LOG' : 'ACTIVITY · l xem lịch sử · LƯU TỰ ĐỘNG', rows, size, height);
}

export function workerView(workers: WorkerStatus[], jobs: Job[], size: number, height: number, offset: number, label: (root: string) => string): string[] {
  const summaryHeight = height >= 15 ? 6 : 0;
  const cards = summaryHeight ? joinColumns(workers.map((w, i) => {
    const length = Math.floor((size - 1) / 2) + (i === 0 ? (size - 1) % 2 : 0);
    const tint = w.status === 'failed' ? c.red : w.status === 'busy' ? c.yellow : c.green;
    const age = w.heartbeat ? `${Math.floor((Date.now() - w.heartbeat) / 1000)}s` : '—';
    return panel(`WORKER ${w.number} · THREAD ${w.threadId}`, [tint(c.bold(`● ${w.status.toUpperCase()}`)), c.muted(`heartbeat ${age} · ${w.completed} hoàn tất`),
      c.muted(w.job ? `Job ${w.job.slice(0, 8)}` : 'Sẵn sàng nhận tác vụ')], length, summaryHeight, w.status === 'busy');
  })) : [];
  const list = jobs.slice().reverse();
  const tableHeight = height - summaryHeight;
  const count = Math.max(1, tableHeight - 5);
  const rows = list.slice(Math.max(0, offset), Math.max(0, offset) + count).map(j => {
    const tint = j.status === 'failed' ? c.red : j.status === 'success' ? c.green : j.status === 'running' ? c.yellow : c.muted;
    const seconds = (((j.endedAt || Date.now()) - (j.startedAt || j.createdAt)) / 1000).toFixed(1);
    return `${tint(fit(j.status.toUpperCase(), 8))} ${c.blue(fit(j.kind, 9))} ${fit(j.roots.map(label).join(', '), Math.max(10, Math.floor(size * .2)))} ${c.dim(`${j.worker ? 'W' + j.worker : '—'} ${seconds}s`)}  ${safe(j.message)}`;
  });
  if (!rows.length) rows.push('', c.muted('  Hàng đợi trống. m để merge một repo, B để merge tất cả.'));
  while (rows.length < count) rows.push('');
  return [...cards, ...panel('JOB QUEUE · tác vụ mới nhất trước', [c.muted(`${jobs.filter(j => j.status === 'running').length} đang chạy · ${jobs.filter(j => j.status === 'queued').length} đang chờ · worker trong phiên TUI`),
    ...rows, c.dim('↑↓ / PgUp PgDn cuộn · Esc quay lại workspace')], size, tableHeight, true)];
}

export function actionMenu(title: string, items: {label: string; key: string}[], cursor: number, size: number, height: number): string[] {
  const content = viewport(items, cursor, Math.max(1, height - 6)).map(({item, index}) => {
    const row = ` ${index === cursor ? '›' : ' '} ${item.label}`;
    return index === cursor ? c.selected(fit(row, size - 4)) : c.muted(row);
  });
  while (content.length < height - 6) content.push('');
  return panel(title, [c.muted('Chọn thao tác cho repo · mọi merge đều có preview'), '', ...content,
    `${keycap('↑↓', 'chọn')}  ${keycap('Enter', 'thực hiện')}  ${keycap('Esc', 'quay lại')}`], size, height, true);
}

import {filterEntries} from './journal.ts';
import type {Journal, Level, LogEntry, LogFilter} from './journal.ts';
import {color as c, fit, formatTime, ListViewport, panel, safe} from './screen.ts';
import type {MouseMap} from './mouse.ts';
import {t} from './i18n.ts';

export class LogBrowser {
  filter: LogFilter = {};
  cursor = 0;
  live = true;
  readonly viewport = new ListViewport();
  private frozen?: LogEntry[];
  private source?: LogEntry[];
  private version = -1;
  private filterKey = '';
  private filtered: LogEntry[] = [];
  readonly journal: Journal;

  constructor(journal: Journal) { this.journal = journal; }
  get entries(): LogEntry[] {
    const source = this.frozen || this.journal.entries, version = this.frozen ? 0 : this.journal.revision;
    const {repo, level, session, errorsOnly, query} = this.filter;
    const key = JSON.stringify([repo, level, session, errorsOnly, query?.toLocaleLowerCase()]);
    if (source !== this.source || version !== this.version || key !== this.filterKey) {
      this.source = source; this.version = version; this.filterKey = key;
      this.filtered = filterEntries(source, this.filter).reverse();
    }
    return this.filtered;
  }
  get selected(): LogEntry | undefined { return this.entries[this.cursor]; }
  open(repo?: string) { this.filter = repo ? {repo} : {}; this.cursor = 0; this.live = true; this.frozen = undefined; }
  private pause() { if (this.live) { this.frozen = this.journal.entries.slice(); this.live = false; } }
  move(delta: number) { this.pause(); this.cursor = Math.max(0, Math.min(this.entries.length - 1, this.cursor + delta)); }
  jump(last: boolean) { this.pause(); this.cursor = last ? Math.max(0, this.entries.length - 1) : 0; }
  toggleLive() {
    if (this.live) this.pause();
    else { this.frozen = undefined; this.live = true; this.cursor = 0; }
  }
  cycleRepo(roots: string[]) {
    const repos = [...new Set([...roots, ...this.journal.entries.flatMap(e => e.repo ? [e.repo] : [])])];
    const options: (string | undefined)[] = [undefined, ...repos];
    this.filter.repo = options[(options.indexOf(this.filter.repo) + 1) % options.length]; this.cursor = 0;
  }
  cycleLevel() {
    const levels: (Level | undefined)[] = [undefined, 'error', 'success', 'info'];
    this.filter.level = levels[(levels.indexOf(this.filter.level) + 1) % levels.length];
    this.filter.errorsOnly = false; this.cursor = 0;
  }
  toggleErrors() { this.filter.level = this.filter.level === 'error' ? undefined : 'error'; this.filter.errorsOnly = false; this.cursor = 0; }
  toggleSession() { this.filter.session = this.filter.session ? undefined : this.journal.session; this.cursor = 0; }
  search(query: string) { this.filter.query = query; this.cursor = 0; }
  resetFilters() { this.filter = {}; this.cursor = 0; }
}

export function renderLogs(browser: LogBrowser, size: number, height: number, repoLabel: (root: string) => string, mouse?: MouseMap): string[] {
  const entries = browser.entries;
  browser.cursor = Math.max(0, Math.min(browser.cursor, entries.length - 1));
  const filter = browser.filter;
  const count = Math.max(1, height - 8);
  const timeWidth = 14, levelWidth = 7, repoWidth = size >= 95 ? 17 : 11, actionWidth = size >= 95 ? 16 : 11;
  const tableHead = t`${fit(t('THỜI GIAN'), timeWidth)} ${fit(t('MỨC'), levelWidth)} ${fit('REPO', repoWidth)} ${fit(t('TÁC VỤ'), actionWidth)} NỘI DUNG`;
  mouse?.add(0, 0, size, height, undefined, delta => { browser.move(delta * 3); });
  const rows = browser.viewport.show(entries, browser.cursor, count).map(({item: entry, index}, rowIndex) => {
    mouse?.add(2, rowIndex + 5, size - 4, 1, async event => {
      const focused = browser.cursor === index;
      browser.move(index - browser.cursor);
      if (event.double && focused) await mouse.key('Enter');
    });
    const time = new Date(entry.timestamp);
    const stamp = `${formatTime(time)} ${String(time.getDate()).padStart(2, '0')}/${String(time.getMonth() + 1).padStart(2, '0')}`;
    const level = fit(entry.level.toUpperCase(), levelWidth);
    const severity = entry.level === 'error' ? c.red : entry.level === 'success' ? c.green : c.blue;
    const row = t`${fit(stamp, timeWidth)} ${severity(level)} ${fit(entry.repo ? repoLabel(entry.repo) : t('Ứng dụng'), repoWidth)} ${fit(safe(entry.action), actionWidth)} ${safe(entry.message)}`;
    return index === browser.cursor ? c.selected(fit(row, size - 4)) : row;
  });
  if (!entries.length) rows.push(c.muted(t('Không có log phù hợp. Nhấn 0 để bỏ bộ lọc.')));
  while (rows.length < count) rows.push('');
  const title = t`LOGS · ${entries.length} bản ghi · ${browser.live ? 'LIVE' : t('TẠM DỪNG')} · ${entries.length ? browser.cursor + 1 : 0}/${entries.length}`;
  return panel(title, [
    browser.journal.error ? c.red(browser.journal.error) : t`Repo: ${filter.repo ? repoLabel(filter.repo) : t('TẤT CẢ')} · Mức: ${filter.level?.toUpperCase() || t('TẤT CẢ')} · Phiên: ${filter.session ? t('HIỆN TẠI') : t('TẤT CẢ')}`,
    c.muted(t`Tìm: ${filter.query || t('(không lọc)')} · ${browser.live ? t('Tự cập nhật log mới') : t('Đã giữ cố định danh sách để đọc')}`),
    c.bold(tableHead), ...rows,
    c.cyan(t('↑↓ chọn · Enter chi tiết · / tìm · r repo · v mức · e lỗi')),
    c.cyan(t('s phiên · f live · 0 bỏ lọc · p tệp log · 1–5 màn hình')),
  ], size, height, true);
}

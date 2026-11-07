import type {ChangedFile, CommitData, DiffLine, FileDiff} from './git-graph.ts';
import {color as c, fit, joinColumns, ListViewport, panel, panelWidth, rendering, safe, surface, wrapText} from './screen.ts';
import type {MouseMap} from './mouse.ts';
import {t} from './i18n.ts';

export class CommitBrowser {
  data: CommitData;
  focus: 0 | 1 = 0;
  fileCursor = 0;
  loadedIndex = -1;
  diff?: FileDiff;
  offset = 0;
  horizontal = 0;
  fileQuery = '';
  diffQuery = '';
  notice = '';
  error = '';
  word = false;
  readonly viewport = new ListViewport();
  private wrapCache?: {diff: FileDiff; size: number; rows: {line: DiffLine; index: number; text: string; continuation: boolean}[]};
  private wrapOffset = 0;
  private wrapLogical = 0;

  constructor(data: CommitData) { this.data = data; }
  get files(): {file: ChangedFile; index: number}[] {
    const query = this.fileQuery.toLocaleLowerCase();
    return this.data.files.flatMap((file, index) => !query || `${file.path} ${file.oldPath || ''}`.toLocaleLowerCase().includes(query) ? [{file, index}] : []);
  }
  get selectedFile(): {file: ChangedFile; index: number} | undefined { return this.files[this.fileCursor]; }
  load(index: number, diff: FileDiff) {
    this.wrapCache = undefined; this.wrapOffset = 0;
    this.loadedIndex = index; this.diff = diff;
    this.offset = Math.max(0, diff.lines.findIndex(line => line.kind === 'hunk'));
    this.horizontal = 0; this.notice = ''; this.error = '';
  }
  fail(index: number, error: string) { this.loadedIndex = index; this.diff = undefined; this.wrapCache = undefined; this.error = error; this.offset = 0; }
  move(delta: number) {
    if (this.focus === 0) this.fileCursor = Math.max(0, Math.min(this.files.length - 1, this.fileCursor + delta));
    else if (rendering.wrapDiff && this.wrapCache?.rows.length) {
      this.wrapOffset = Math.max(0, Math.min(this.wrapCache.rows.length - 1, this.wrapOffset + delta));
      this.offset = this.wrapLogical = this.wrapCache.rows[this.wrapOffset]!.index;
    }
    else this.offset = Math.max(0, Math.min((this.diff?.lines.length || 1) - 1, this.offset + delta));
  }
  jump(last: boolean) {
    if (this.focus === 0) this.fileCursor = last ? Math.max(0, this.files.length - 1) : 0;
    else if (rendering.wrapDiff && this.wrapCache?.rows.length) { this.wrapOffset = last ? this.wrapCache.rows.length - 1 : 0; this.offset = this.wrapLogical = this.wrapCache.rows[this.wrapOffset]!.index; }
    else this.offset = last ? Math.max(0, (this.diff?.lines.length || 1) - 1) : 0;
  }
  wrapped(size: number, count: number) {
    if (!this.diff) return [];
    if (this.wrapCache?.diff !== this.diff || this.wrapCache.size !== size) {
      const rows: {line: DiffLine; index: number; text: string; continuation: boolean}[] = [];
      for (const [index, line] of this.diff.lines.entries()) {
        for (const [chunk, text] of wrapText(line.text.replaceAll('\t', '    '), Math.max(1, size - 15), 100_001).entries()) rows.push({line, index, text, continuation: chunk > 0});
        if (rows.length > 100_000) { rows.length = 0; this.notice = t('Diff vượt giới hạn wrap; dùng cuộn ngang để xem đầy đủ.'); break; }
      }
      this.wrapCache = {diff: this.diff, size, rows}; this.wrapOffset = 0; this.wrapLogical = -1;
    }
    if (this.offset !== this.wrapLogical) { this.wrapOffset = Math.max(0, this.wrapCache.rows.findIndex(row => row.index === this.offset)); this.wrapLogical = this.offset; }
    return this.wrapCache.rows.slice(this.wrapOffset, this.wrapOffset + count);
  }
  get matches(): number[] {
    const query = this.diffQuery.toLocaleLowerCase();
    return query ? (this.diff?.lines || []).flatMap((line, i) => line.text.toLocaleLowerCase().includes(query) ? [i] : []) : [];
  }
  search(query: string) {
    if (this.focus === 0) { this.fileQuery = query; this.fileCursor = 0; }
    else {
      this.diffQuery = query;
      const found = this.matches[0];
      if (found !== undefined) { this.offset = found; this.notice = ''; }
      else this.notice = query ? t('Không tìm thấy nội dung phù hợp.') : '';
    }
  }
  nextMatch(direction: 1 | -1) {
    const matches = this.matches;
    if (!matches.length) { this.notice = t('Nhấn / để tìm trong nội dung thay đổi.'); return; }
    this.offset = direction === 1 ? matches.find(index => index > this.offset) ?? matches[0]!
      : matches.slice().reverse().find(index => index < this.offset) ?? matches.at(-1)!;
    this.notice = '';
  }
}

function diffRow(line: DiffLine, browser: CommitBrowser, size: number, override?: string, continuation = false): string {
  const code = override ?? safe(line.text.replaceAll('\t', '    ')).slice(browser.horizontal);
  const old = line.oldLine === undefined ? '' : String(line.oldLine);
  const next = line.newLine === undefined ? '' : String(line.newLine);
  const sign = line.kind === 'add' ? '+' : line.kind === 'delete' ? '−' : ' ';
  const numbered = continuation ? `${' '.repeat(11)} ↪ ${code}` : `${c.dim(fit(old, 5))}${c.dim('│')}${c.dim(fit(next, 5))} ${sign} ${code}`;
  let row = line.kind === 'meta' || line.kind === 'hunk' ? code : numbered;
  if (line.kind === 'add') row = surface(c.green(fit(numbered, size)), 22);
  else if (line.kind === 'delete') row = surface(c.red(fit(numbered, size)), 52);
  else if (line.kind === 'hunk') row = c.violet(code);
  else if (line.kind === 'meta') row = c.muted(code);
  if (browser.diffQuery && line.text.toLocaleLowerCase().includes(browser.diffQuery.toLocaleLowerCase())) row = c.selected(fit(row, size));
  return row;
}

export function renderCommit(browser: CommitBrowser, size: number, height: number, mouse?: MouseMap): string[] {
  const {data, diff} = browser;
  const summaryHeight = height >= 17 ? 5 : 0;
  // The summary sits directly on the file/diff panels; a spacer row only cost a diff line.
  const contentHeight = height - summaryHeight;
  const leftSize = panelWidth(size, .3, 23, 39), rightSize = size - leftSize - 1;
  const count = Math.max(1, contentHeight - 6);
  const contentMouse = mouse?.at(0, summaryHeight);
  contentMouse?.add(0, 0, leftSize, contentHeight, () => { browser.focus = 0; }, delta => { browser.focus = 0; browser.move(delta * 3); });
  contentMouse?.add(leftSize + 1, 0, rightSize, contentHeight, () => { browser.focus = 1; }, delta => { browser.focus = 1; browser.move(delta * 3); });
  const visibleFiles = browser.files;
  browser.fileCursor = Math.max(0, Math.min(visibleFiles.length - 1, browser.fileCursor));
  const files = browser.viewport.show(visibleFiles, browser.fileCursor, count).map(({item, index}, row) => {
    contentMouse?.add(2, row + 3, leftSize - 4, 1, async () => {
      browser.focus = 0; browser.fileCursor = index;
      await mouse!.key('Enter');
    });
    const status = item.file.status[0]!;
    const tint = status === 'A' ? c.green : status === 'D' ? c.red : status === 'R' ? c.violet : c.yellow;
    const line = `${index === browser.fileCursor ? '›' : ' '} ${item.index === browser.loadedIndex ? '●' : '○'} ${tint(status)} ${safe(item.file.path)}`;
    return index === browser.fileCursor && browser.focus === 0 ? c.selected(fit(line, leftSize - 4)) : line;
  });
  if (!files.length) files.push(c.muted(data.files.length ? t('Không có file phù hợp.') : t('Commit không thay đổi file.')));
  while (files.length < count) files.push('');
  const left = panel(t`FILES · ${data.files.length} thay đổi`, [c.muted(browser.fileQuery ? t`Tìm: ${browser.fileQuery}` : t('A thêm · M sửa · D xóa · R đổi tên')),
    ...files, c.cyan(t('Enter mở diff · / tìm file')), c.dim(t('Tab cột · i commit · Esc quay lại'))], leftSize, contentHeight, browser.focus === 0);

  const visibleCount = Math.max(1, contentHeight - 5);
  const wrapped = rendering.wrapDiff ? browser.wrapped(rightSize - 4, visibleCount) : [];
  const rows = wrapped.length ? wrapped.map(item => diffRow(item.line, browser, rightSize - 4, item.text, item.continuation))
    : (diff?.lines || []).slice(browser.offset, browser.offset + visibleCount).map(line => diffRow(line, browser, rightSize - 4));
  if (!rows.length) rows.push(browser.error ? c.red(browser.error) : c.muted(data.files.length ? t('Chọn file rồi nhấn Enter để xem thay đổi.') : t('Không có diff trong commit này.')));
  while (rows.length < contentHeight - 5) rows.push('');
  const info = browser.error ? c.red(t('Không đọc được diff · chọn file khác hoặc mở log (3)')) : diff ? t`${c.green(`+${diff.additions}`)} ${c.red(`−${diff.deletions}`)}  ${diff.binary ? c.yellow(t('BINARY · không có diff văn bản')) : c.dim(t('dòng cũ │ dòng mới · nội dung'))}` : c.dim(t('Chọn file ở cột bên trái'));
  const footer = browser.notice || (browser.diffQuery ? t`${browser.matches.length} kết quả · n/N tiếp/trước` : t('↑↓ cuộn · ←→ ngang · / tìm · Tab file'));
  const right = panel(diff ? `DIFF · ${safe(diff.file.path)}` : 'FILE DIFF', [info, ...rows, c.muted(footer)], rightSize, contentHeight, browser.focus === 1);
  const content = joinColumns([left, right]);
  if (!summaryHeight) return content;
  const basis = data.parents[0] ? t`parent ${data.parents[0].slice(0, 8)}${data.parents.length > 1 ? t(' · merge, so với parent đầu tiên') : ''}` : t('root commit · tất cả file mới');
  return [...panel(t`COMMIT · ${data.shortSha} · i xem message đầy đủ`, [c.bold(safe(data.subject)), c.muted(`${safe(data.author)} · ${data.date.slice(0, 19).replace('T', ' ')} · ${basis}`)], size, summaryHeight), ...content];
}

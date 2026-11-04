import type {ChangedFile, CommitData, DiffLine, FileDiff} from './git-graph.ts';
import {color as c, fit, joinColumns, panel, safe, surface, viewport} from './screen.ts';
import type {MouseMap} from './mouse.ts';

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

  constructor(data: CommitData) { this.data = data; }
  get files(): {file: ChangedFile; index: number}[] {
    const query = this.fileQuery.toLocaleLowerCase();
    return this.data.files.flatMap((file, index) => !query || `${file.path} ${file.oldPath || ''}`.toLocaleLowerCase().includes(query) ? [{file, index}] : []);
  }
  get selectedFile(): {file: ChangedFile; index: number} | undefined { return this.files[this.fileCursor]; }
  load(index: number, diff: FileDiff) {
    this.loadedIndex = index; this.diff = diff;
    this.offset = Math.max(0, diff.lines.findIndex(line => line.kind === 'hunk'));
    this.horizontal = 0; this.notice = ''; this.error = '';
  }
  fail(index: number, error: string) { this.loadedIndex = index; this.diff = undefined; this.error = error; this.offset = 0; }
  move(delta: number) {
    if (this.focus === 0) this.fileCursor = Math.max(0, Math.min(this.files.length - 1, this.fileCursor + delta));
    else this.offset = Math.max(0, Math.min((this.diff?.lines.length || 1) - 1, this.offset + delta));
  }
  jump(last: boolean) {
    if (this.focus === 0) this.fileCursor = last ? Math.max(0, this.files.length - 1) : 0;
    else this.offset = last ? Math.max(0, (this.diff?.lines.length || 1) - 1) : 0;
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
      else this.notice = query ? 'Không tìm thấy nội dung phù hợp.' : '';
    }
  }
  nextMatch(direction: 1 | -1) {
    const matches = this.matches;
    if (!matches.length) { this.notice = 'Nhấn / để tìm trong nội dung thay đổi.'; return; }
    this.offset = direction === 1 ? matches.find(index => index > this.offset) ?? matches[0]!
      : matches.slice().reverse().find(index => index < this.offset) ?? matches.at(-1)!;
    this.notice = '';
  }
}

function diffRow(line: DiffLine, browser: CommitBrowser, size: number): string {
  const code = safe(line.text.replaceAll('\t', '    ')).slice(browser.horizontal);
  const old = line.oldLine === undefined ? '' : String(line.oldLine);
  const next = line.newLine === undefined ? '' : String(line.newLine);
  const sign = line.kind === 'add' ? '+' : line.kind === 'delete' ? '−' : ' ';
  const numbered = `${c.dim(fit(old, 5))}${c.dim('│')}${c.dim(fit(next, 5))} ${sign} ${code}`;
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
  const contentHeight = height - (summaryHeight ? summaryHeight + 1 : 0);
  const leftSize = Math.max(23, Math.min(39, Math.floor(size * .3))), rightSize = size - leftSize - 1;
  const count = Math.max(1, contentHeight - 6);
  const contentMouse = mouse?.at(0, summaryHeight ? summaryHeight + 1 : 0);
  contentMouse?.add(0, 0, leftSize, contentHeight, () => { browser.focus = 0; }, delta => { browser.focus = 0; browser.move(delta * 3); });
  contentMouse?.add(leftSize + 1, 0, rightSize, contentHeight, () => { browser.focus = 1; }, delta => { browser.focus = 1; browser.move(delta * 3); });
  browser.fileCursor = Math.max(0, Math.min(browser.files.length - 1, browser.fileCursor));
  const files = viewport(browser.files, browser.fileCursor, count).map(({item, index}, row) => {
    contentMouse?.add(2, row + 3, leftSize - 4, 1, async () => {
      browser.focus = 0; browser.fileCursor = index;
      await mouse!.key('Enter');
    });
    const status = item.file.status[0]!;
    const tint = status === 'A' ? c.green : status === 'D' ? c.red : status === 'R' ? c.violet : c.yellow;
    const line = `${index === browser.fileCursor ? '›' : ' '} ${item.index === browser.loadedIndex ? '●' : '○'} ${tint(status)} ${safe(item.file.path)}`;
    return index === browser.fileCursor && browser.focus === 0 ? c.selected(fit(line, leftSize - 4)) : line;
  });
  if (!files.length) files.push(c.muted(data.files.length ? 'Không có file phù hợp.' : 'Commit không thay đổi file.'));
  while (files.length < count) files.push('');
  const left = panel(`FILES · ${data.files.length} thay đổi`, [c.muted(browser.fileQuery ? `Tìm: ${browser.fileQuery}` : 'A thêm · M sửa · D xóa · R đổi tên'),
    ...files, c.cyan('Enter mở diff · / tìm file'), c.dim('Tab cột · i commit · Esc graph')], leftSize, contentHeight, browser.focus === 0);

  const rows = (diff?.lines || []).slice(browser.offset, browser.offset + Math.max(1, contentHeight - 5)).map(line => diffRow(line, browser, rightSize - 4));
  if (!rows.length) rows.push(browser.error ? c.red(browser.error) : c.muted(data.files.length ? 'Chọn file rồi nhấn Enter để xem thay đổi.' : 'Không có diff trong commit này.'));
  while (rows.length < contentHeight - 5) rows.push('');
  const info = browser.error ? c.red('Không đọc được diff · chọn file khác hoặc mở log (2)') : diff ? `${c.green(`+${diff.additions}`)} ${c.red(`−${diff.deletions}`)}  ${diff.binary ? c.yellow('BINARY · không có diff văn bản') : c.dim('dòng cũ │ dòng mới · nội dung')}` : c.dim('Chọn file ở cột bên trái');
  const footer = browser.notice || (browser.diffQuery ? `${browser.matches.length} kết quả · n/N tiếp/trước` : '↑↓ cuộn · ←→ ngang · / tìm · Tab file');
  const right = panel(diff ? `DIFF · ${safe(diff.file.path)}` : 'FILE DIFF', [info, ...rows, c.muted(footer)], rightSize, contentHeight, browser.focus === 1);
  const content = joinColumns([left, right]);
  if (!summaryHeight) return content;
  const basis = data.parents[0] ? `parent ${data.parents[0].slice(0, 8)}${data.parents.length > 1 ? ' · merge, so với parent đầu tiên' : ''}` : 'root commit · tất cả file mới';
  return [...panel(`COMMIT · ${data.shortSha} · i xem message đầy đủ`, [c.bold(safe(data.subject)), c.muted(`${safe(data.author)} · ${data.date.slice(0, 19).replace('T', ' ')} · ${basis}`)], size, summaryHeight), '', ...content];
}

import type {InspectData, InspectItem} from './git-inspect.ts';
import {color as c, fit, formatTime, joinColumns, ListViewport, panel, panelWidth, safe, surface} from './screen.ts';
import type {MouseMap} from './mouse.ts';
import {contextActions} from './actions.ts';
import {text} from './ui-text.ts';
import {queryMatcher} from './search.ts';
import {t} from './i18n.ts';

export const inspectTitles = {tags: 'TAGS', working: 'WORKING TREE', stash: 'STASH', reflog: 'REFLOG', worktrees: 'WORKTREES', submodules: 'SUBMODULES', conflicts: 'CONFLICTS'};
export function inspectButtons(kind: InspectData['kind']): {key: string; label: string}[] {
  return contextActions(kind).filter(action => action.id.startsWith('tools.') && !['tools.search', 'tools.select'].includes(action.id)).map(action => ({key: action.key, label: action.label}));
}
export class InspectBrowser {
  data: InspectData;
  cursor = 0;
  offset = 0;
  query = '';
  focus: 0 | 1 = 0;
  preview = '';
  notice = '';
  staged = false;
  checked = new Set<string>();
  readonly viewport = new ListViewport();
  private previewText = '';
  private previewRows: string[] = [];
  constructor(data: InspectData) { this.data = data; }
  get items(): InspectItem[] {
    if (!this.query.trim()) return this.data.items;
    const matches = queryMatcher(this.query);
    return this.data.items.filter(item => matches(`${item.label} ${item.lines.join(' ')}`));
  }
  get previewLines(): string[] {
    if (this.preview !== this.previewText) { this.previewText = this.preview; this.previewRows = this.preview ? this.preview.split('\n') : []; }
    return this.previewRows;
  }
  get selected(): InspectItem | undefined { return this.items[this.cursor]; }
  replace(data: InspectData) {
    const item = this.selected; this.data = data;
    const items = this.items, ids = new Set(data.items.map(item => item.id));
    this.cursor = Math.max(0, items.findIndex(candidate => candidate.id === item?.id));
    for (const id of this.checked) if (!ids.has(id)) this.checked.delete(id);
    if (!items[this.cursor] || JSON.stringify(item) !== JSON.stringify(items[this.cursor])) { this.preview = ''; this.offset = 0; }
  }
  move(delta: number) { if (this.focus) this.offset = Math.max(0, this.offset + delta); else { this.cursor = Math.max(0, Math.min(this.items.length - 1, this.cursor + delta)); this.preview = ''; this.offset = 0; } }
}
export function renderInspect(browser: InspectBrowser, size: number, height: number, mouse?: MouseMap): string[] {
  const left = panelWidth(size, .4, 24), right = size - left - 1;
  const count = Math.max(1, height - 6);
  const items = browser.items;
  browser.cursor = Math.max(0, Math.min(browser.cursor, items.length - 1));
  mouse?.add(0, 0, left, height, () => { browser.focus = 0; }, delta => { browser.focus = 0; browser.move(delta * 3); });
  mouse?.add(left + 1, 0, right, height, () => { browser.focus = 1; }, delta => { browser.focus = 1; browser.move(delta * 3); });
  const rows = browser.viewport.show(items, browser.cursor, count).map(({item, index}, row) => {
    mouse?.add(2, row + 3, left - 4, 1, async event => { browser.cursor = index; browser.focus = 0; browser.preview = ''; if (event.double) await mouse.key('Enter'); });
    const multi = ['working', 'conflicts'].includes(browser.data.kind);
    if (multi) mouse?.add(4, row + 3, 2, 1, async () => { browser.cursor = index; await mouse.key('Space'); });
    const line = `${index === browser.cursor ? '›' : ' '} ${multi ? (browser.checked.has(item.id) ? c.green('● ') : c.dim('○ ')) : ''}${safe(item.label)}`;
    return index === browser.cursor ? surface(fit(line, left - 4), 24) : line;
  });
  if (!rows.length) rows.push(c.muted(text('noMatches')));
  while (rows.length < count) rows.push('');
  const previewLines = browser.previewLines;
  const lines = browser.preview ? previewLines : items[browser.cursor]?.lines || [t('Chọn một mục để xem thông tin.')];
  const preview = lines.slice(browser.offset, browser.offset + Math.max(1, height - 5)).map(line => line.startsWith('+') ? c.green(safe(line)) : line.startsWith('-') ? c.red(safe(line)) : safe(line));
  while (preview.length < height - 5) preview.push('');
  return joinColumns([
    panel(inspectTitles[browser.data.kind], [c.muted(browser.query ? t`Tìm: ${browser.query}` : t`${browser.data.branch} · / tìm`), ...rows, c.dim(t`${items.length}/${browser.data.items.length} mục${browser.checked.size ? t` · ${browser.checked.size} chọn` : ''}`), c.cyan(t('Enter chi tiết · r tải lại'))], left, height, browser.focus === 0),
    panel(t('CHI TIẾT'), [c.muted(t`Đọc lúc ${formatTime(new Date(browser.data.readAt))} · Tab đổi cột`), ...preview, c.yellow(safe(browser.notice || (browser.focus ? t('Esc/chuột phải về danh sách') : t('Esc/chuột phải quay lại'))))], right, height, browser.focus === 1),
  ]);
}

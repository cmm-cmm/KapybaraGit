import {canvas, charWidth, color as c, fit, plain, safe, surface, width, wrapText} from './screen.ts';
import type {MouseMap} from './mouse.ts';
import {t} from './i18n.ts';

export interface DialogModel {
  kind: 'input' | 'confirm' | 'menu' | 'message';
  title: string;
  subtitle?: string;
  lines?: string[];
  field?: string;
  value?: string;
  cursor?: number;
  error?: string;
  query?: string;
  items?: {label: string}[];
  selected?: number;
  offset?: number;
  focus: number; // 0: field/list, 1: primary action, 2: cancel
  primary?: string;
  danger?: boolean;
}
export interface DialogEvents {
  primary(): void | Promise<void>;
  cancel(): void | Promise<void>;
  focus(value: number): void;
  select(index: number, activate: boolean): void | Promise<void>;
  scroll(delta: number): void;
}
export interface DialogLayout {lines: string[]; x: number; y: number; width: number; height: number; visibleRows: number; offset: number}

/** One active dialog retains only its backdrop, wrapped preview and menu viewport. */
export class DialogCache {
  private background: string[] = [];
  private backgroundKey = '';
  private backdrop = {lines: [] as string[], left: [] as string[], right: [] as string[]};
  private source: string[] = [];
  private inner = 0;
  private wrapped: string[] = [];
  private items?: DialogModel['items'];
  private query?: string;
  private start = 0;
  backgroundRows(background: string[], size: number, height: number, x: number, dialogWidth: number) {
    const key = `${size}:${height}:${x}:${dialogWidth}:${canvas}`;
    if (key !== this.backgroundKey || background.length !== this.background.length || background.some((line, index) => line !== this.background[index])) {
      this.backgroundKey = key; this.background = background.slice();
      const base = Array.from({length: height}, (_, index) => fit(plain(background[index] || ''), size));
      this.backdrop = {lines: base.map(c.dim), left: base.map(line => c.dim(cells(line, 0, x))), right: base.map(line => c.dim(cells(line, x + dialogWidth, size)))};
    }
    return this.backdrop;
  }
  wrap(lines: string[], inner: number): string[] {
    if (inner !== this.inner || lines.length !== this.source.length || lines.some((line, index) => line !== this.source[index])) {
      this.inner = inner; this.source = lines.slice();
      this.wrapped = lines.flatMap(line => line.split('\n').flatMap(part => wrapText(part, inner, 10_000)));
    }
    return this.wrapped;
  }
  menuStart(items: NonNullable<DialogModel['items']>, query: string | undefined, selected: number, count: number): number {
    if (items !== this.items || query !== this.query) { this.items = items; this.query = query; this.start = 0; }
    this.start = Math.max(0, Math.min(this.start, items.length - count, selected));
    if (selected >= this.start + count) this.start = selected - count + 1;
    return this.start;
  }
}

function cells(value: string, start: number, end: number): string {
  let column = 0, result = '';
  for (const char of plain(value)) {
    const next = column + charWidth(char);
    if (column >= start && next <= end) result += char;
    else if (next > start && column < end) result += ' '.repeat(Math.min(next, end) - Math.max(column, start));
    column = next;
    if (column >= end) break;
  }
  return result;
}

function inputText(value: string, cursor: number, size: number, focused: boolean): string {
  const chars = [...safe(value)], caret = Math.max(0, Math.min(chars.length, cursor));
  let start = caret, used = 0, end = caret, afterWidth = 0;
  while (start > 0 && used + charWidth(chars[start - 1]!) < size - 4) used += charWidth(chars[--start]!);
  while (end < chars.length && afterWidth <= size) afterWidth += charWidth(chars[end++]!);
  const before = chars.slice(start, caret).join(''), after = chars.slice(caret, end).join('');
  return fit(`${start ? '‹' : ' '}${before}${focused ? c.bold(c.cyan('|')) : ''}${after}`, size);
}

/** A centered modal owns its mouse map; the page behind it cannot receive clicks. */
export function renderDialog(background: string[], size: number, height: number, model: DialogModel, mouse?: MouseMap, events?: DialogEvents, cache = new DialogCache()): DialogLayout {
  const dialogWidth = Math.min(84, size - 6), inner = dialogWidth - 6, maxHeight = Math.max(12, height - 4);
  const kind = {input: t('NHẬP THÔNG TIN'), confirm: t('XÁC NHẬN THAO TÁC'), menu: t('CHỌN THAO TÁC'), message: t('THÔNG BÁO')}[model.kind];
  const accent = model.danger ? c.red : model.kind === 'confirm' ? c.yellow : c.cyan;
  const intro = [c.dim(kind), c.bold(accent(safe(model.title))), c.muted(safe(model.subtitle || 'Kapybara Git'))];
  const content: string[] = [];
  let fieldRow = -1, listRow = -1, listStart = 0, visibleRows = 0, offset = 0;
  if (model.kind === 'input') {
    content.push('', c.bold(safe(model.field || t('Giá trị'))));
    fieldRow = intro.length + content.length;
    content.push(surface(`┌${'─'.repeat(inner - 2)}┐`, 236), surface('│' + inputText(model.value || '', model.cursor ?? [...(model.value || '')].length, inner - 2, model.focus === 0) + '│', model.focus === 0 ? 24 : 236), surface(`└${'─'.repeat(inner - 2)}┘`, 236));
    const detail = model.error ? wrapText('! ' + model.error, inner, 2).map(c.red) : (model.lines || []).flatMap(line => wrapText(line, inner, 2)).slice(0, 2).map(c.muted);
    while (detail.length < 2) detail.push('');
    content.push(...detail);
  } else if (model.kind === 'menu') {
    if (model.query !== undefined) content.push(surface(fit(` / ${safe(model.query)}|`, inner), 236));
    else content.push(c.muted(t('↑↓ chọn · Enter thực hiện')));
    listRow = intro.length + content.length;
    visibleRows = Math.max(1, Math.min(10, maxHeight - intro.length - content.length - 6));
    const items = model.items || [], selection = Math.max(0, Math.min(items.length - 1, model.selected || 0));
    listStart = cache.menuStart(items, model.query, selection, visibleRows);
    const shown = items.slice(listStart, listStart + visibleRows).map((item, index) => ({item, index: listStart + index}));
    content.push(...shown.map(({item, index}) => index === selection ? surface(fit(` › ${safe(item.label)}`, inner), 24) : fit(`   ${safe(item.label)}`, inner)));
    if (!items.length) content.push(c.muted(t('Không có mục phù hợp.')));
    while (content.length < 1 + visibleRows) content.push('');
    content.push(c.dim(t`${items.length ? selection + 1 : 0}/${items.length} mục`));
  } else {
    content.push('');
    const lines = cache.wrap(model.lines || [], inner);
    visibleRows = Math.max(1, Math.min(14, maxHeight - intro.length - 7));
    offset = Math.max(0, Math.min(model.offset || 0, Math.max(0, lines.length - visibleRows)));
    content.push(...lines.slice(offset, offset + visibleRows).map(line => /(?:→|Branch:|Nhánh đích|Target:|Target branch)/i.test(line) ? c.bold(c.cyan(line)) : safe(line)));
    if (lines.length > visibleRows) content.push(c.dim(t`↑↓ cuộn · ${offset + 1}–${Math.min(lines.length, offset + visibleRows)}/${lines.length} dòng`));
  }
  const primaryKey = model.kind === 'confirm' ? 'y' : 'Enter';
  const primaryLabel = model.primary || (model.kind === 'input' ? t('Tiếp tục') : model.kind === 'confirm' ? t('Xác nhận') : model.kind === 'menu' ? t('Chọn') : t('Đóng'));
  const primary = ` ${model.focus === 1 ? '›' : ' '} ${primaryKey} · ${primaryLabel} `;
  const cancel = t` ${model.focus === 2 ? '›' : ' '} Esc · Hủy `;
  const hasCancel = model.kind !== 'message';
  const buttonSize = width(primary) + (hasCancel ? width(cancel) + 3 : 0), buttonX = Math.max(0, inner - buttonSize);
  const buttonRow = ' '.repeat(buttonX) + surface(c.bold((model.danger ? c.red : c.green)(primary)), model.focus === 1 ? 24 : 238) + (hasCancel ? '   ' + surface(model.focus === 2 ? c.bold(c.cyan(cancel)) : c.muted(cancel), model.focus === 2 ? 24 : 238) : '');
  const hint = model.kind === 'input' ? t('Tab đổi mục · Enter tiếp tục · Esc / chuột phải hủy') : model.kind === 'confirm' ? t('y xác nhận · Tab / ←→ chọn nút · Esc / chuột phải hủy') : t('Esc / chuột phải quay lại');
  // A menu's Choose/Cancel buttons already say how to leave; other dialogs keep the keyboard hint.
  const body = [...intro, ...content, '', c.edge('─'.repeat(inner)), buttonRow, ...(model.kind === 'menu' ? [] : [c.dim(hint)])];
  const dialogHeight = body.length + 2, x = Math.floor((size - dialogWidth) / 2), y = Math.max(0, Math.floor((height - dialogHeight) / 2));
  const rows = [accent(`╭${'─'.repeat(dialogWidth - 2)}╮`), ...body.map(line => accent('│') + surface('  ' + fit(line, inner) + '  ', 235) + accent('│')), accent(`╰${'─'.repeat(dialogWidth - 2)}╯`)];
  const backdrop = cache.backgroundRows(background, size, height, x, dialogWidth), lines = backdrop.lines.slice();
  for (let row = 0; row < rows.length && y + row < height; row++) {
    lines[y + row] = backdrop.left[y + row] + rows[row]! + backdrop.right[y + row];
  }
  if (mouse && events) {
    mouse.add(0, 0, size, height, () => {}, () => {});
    mouse.add(x, y, dialogWidth, dialogHeight, () => {}, delta => events.scroll(delta * 3));
    mouse.add(x + dialogWidth - 5, y + 1, 3, 1, events.cancel);
    if (fieldRow >= 0) mouse.add(x + 3, y + 1 + fieldRow, inner, 3, () => events.focus(0));
    if (listRow >= 0) {
      const count = Math.min(visibleRows, model.items?.length || 0);
      for (let row = 0; row < count; row++) mouse.add(x + 3, y + 1 + listRow + row, inner, 1, event => events.select(listStart + row, event.double === true));
    }
    const controlY = y + 1 + body.indexOf(buttonRow);
    mouse.add(x + 3 + buttonX, controlY, width(primary), 1, events.primary);
    if (hasCancel) mouse.add(x + 3 + buttonX + width(primary) + 3, controlY, width(cancel), 1, events.cancel);
  }
  // The close affordance shares the context row so the title remains unclipped.
  const closeRow = y + 1, row = lines[closeRow];
  if (row) {
    const content = body[0] || '';
    const close = fit(content, inner - 3) + c.muted(' × ');
    lines[closeRow] = backdrop.left[closeRow] + accent('│') + surface('  ' + close + '  ', 235) + accent('│') + backdrop.right[closeRow];
  }
  return {lines, x, y, width: dialogWidth, height: dialogHeight, visibleRows, offset};
}

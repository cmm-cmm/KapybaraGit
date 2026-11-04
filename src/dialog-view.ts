import {color as c, fit, plain, safe, surface, viewport, width, wrapText} from './screen.ts';
import type {MouseMap} from './mouse.ts';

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

function cells(value: string, start: number, end: number): string {
  let column = 0, result = '';
  for (const char of plain(value)) {
    const next = column + width(char);
    if (column >= start && next <= end) result += char;
    else if (next > start && column < end) result += ' '.repeat(Math.min(next, end) - Math.max(column, start));
    column = next;
    if (column >= end) break;
  }
  return result;
}

function inputText(value: string, cursor: number, size: number, focused: boolean): string {
  const chars = [...safe(value)], caret = Math.max(0, Math.min(chars.length, cursor));
  let start = caret;
  while (start > 0 && width(chars.slice(start - 1, caret).join('')) < size - 4) start--;
  const before = chars.slice(start, caret).join(''), after = chars.slice(caret).join('');
  return fit(`${start ? '‹' : ' '}${before}${focused ? c.bold(c.cyan('|')) : ''}${after}`, size);
}

/** A centered modal owns its mouse map; the page behind it cannot receive clicks. */
export function renderDialog(background: string[], size: number, height: number, model: DialogModel, mouse?: MouseMap, events?: DialogEvents): DialogLayout {
  const dialogWidth = Math.min(84, size - 6), inner = dialogWidth - 6, maxHeight = Math.max(12, height - 4);
  const kind = {input: 'NHẬP THÔNG TIN', confirm: 'XÁC NHẬN THAO TÁC', menu: 'CHỌN THAO TÁC', message: 'THÔNG BÁO'}[model.kind];
  const accent = model.danger ? c.red : model.kind === 'confirm' ? c.yellow : c.cyan;
  const intro = [c.dim(kind), c.bold(accent(safe(model.title))), c.muted(safe(model.subtitle || 'Kapybara Git'))];
  const content: string[] = [];
  let fieldRow = -1, listRow = -1, listStart = 0, visibleRows = 0, offset = 0;
  if (model.kind === 'input') {
    content.push('', c.bold(safe(model.field || 'Giá trị')));
    fieldRow = intro.length + content.length;
    content.push(surface(`┌${'─'.repeat(inner - 2)}┐`, 236), surface('│' + inputText(model.value || '', model.cursor ?? [...(model.value || '')].length, inner - 2, model.focus === 0) + '│', model.focus === 0 ? 24 : 236), surface(`└${'─'.repeat(inner - 2)}┘`, 236));
    const detail = model.error ? wrapText('! ' + model.error, inner, 2).map(c.red) : (model.lines || []).flatMap(line => wrapText(line, inner, 2)).slice(0, 2).map(c.muted);
    while (detail.length < 2) detail.push('');
    content.push(...detail);
  } else if (model.kind === 'menu') {
    if (model.query !== undefined) content.push(surface(fit(` / ${safe(model.query)}|`, inner), 236));
    else content.push(c.muted('↑↓ chọn · Enter thực hiện'));
    listRow = intro.length + content.length;
    visibleRows = Math.max(1, Math.min(10, maxHeight - intro.length - content.length - 6));
    const items = model.items || [], selection = Math.max(0, Math.min(items.length - 1, model.selected || 0));
    const shown = viewport(items, selection, visibleRows); listStart = shown[0]?.index || 0;
    content.push(...shown.map(({item, index}) => index === selection ? surface(fit(` › ${safe(item.label)}`, inner), 24) : fit(`   ${safe(item.label)}`, inner)));
    if (!items.length) content.push(c.muted('Không có mục phù hợp.'));
    while (content.length < 1 + visibleRows) content.push('');
    content.push(c.dim(`${items.length ? selection + 1 : 0}/${items.length} mục`));
  } else {
    content.push('');
    const lines = (model.lines || []).flatMap(line => line.split('\n').flatMap(part => wrapText(part, inner, 10_000)));
    visibleRows = Math.max(1, Math.min(14, maxHeight - intro.length - 7));
    offset = Math.max(0, Math.min(model.offset || 0, Math.max(0, lines.length - visibleRows)));
    content.push(...lines.slice(offset, offset + visibleRows).map(line => /(?:→|Branch:|Nhánh đích|Target:)/i.test(line) ? c.bold(c.cyan(line)) : safe(line)));
    if (lines.length > visibleRows) content.push(c.dim(`↑↓ cuộn · ${offset + 1}–${Math.min(lines.length, offset + visibleRows)}/${lines.length} dòng`));
  }
  const primaryKey = model.kind === 'confirm' ? 'y' : 'Enter';
  const primaryLabel = model.primary || (model.kind === 'input' ? 'Tiếp tục' : model.kind === 'confirm' ? 'Xác nhận' : model.kind === 'menu' ? 'Chọn' : 'Đóng');
  const primary = ` ${model.focus === 1 ? '›' : ' '} ${primaryKey} · ${primaryLabel} `;
  const cancel = ` ${model.focus === 2 ? '›' : ' '} Esc · Hủy `;
  const hasCancel = model.kind !== 'message';
  const buttonSize = width(primary) + (hasCancel ? width(cancel) + 3 : 0), buttonX = Math.max(0, inner - buttonSize);
  const buttonRow = ' '.repeat(buttonX) + surface(c.bold((model.danger ? c.red : c.green)(primary)), model.focus === 1 ? 24 : 238) + (hasCancel ? '   ' + surface(model.focus === 2 ? c.bold(c.cyan(cancel)) : c.muted(cancel), model.focus === 2 ? 24 : 238) : '');
  const hint = model.kind === 'input' ? 'Tab đổi mục · Enter tiếp tục · Esc / chuột phải hủy' : model.kind === 'confirm' ? 'Tab / ←→ chọn nút · Enter thực hiện nút đã chọn' : 'Esc / chuột phải quay lại';
  const body = [...intro, ...content, '', c.edge('─'.repeat(inner)), buttonRow, c.dim(hint)];
  const dialogHeight = body.length + 2, x = Math.floor((size - dialogWidth) / 2), y = Math.max(0, Math.floor((height - dialogHeight) / 2));
  const rows = [accent(`╭${'─'.repeat(dialogWidth - 2)}╮`), ...body.map(line => accent('│') + surface('  ' + fit(line, inner) + '  ', 235) + accent('│')), accent(`╰${'─'.repeat(dialogWidth - 2)}╯`)];
  const lines = Array.from({length: height}, (_, index) => c.dim(fit(plain(background[index] || ''), size)));
  for (let row = 0; row < rows.length && y + row < height; row++) {
    const base = fit(plain(background[y + row] || ''), size);
    lines[y + row] = c.dim(cells(base, 0, x)) + rows[row]! + c.dim(cells(base, x + dialogWidth, size));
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
    const controlY = y + 1 + body.length - 2;
    mouse.add(x + 3 + buttonX, controlY, width(primary), 1, events.primary);
    if (hasCancel) mouse.add(x + 3 + buttonX + width(primary) + 3, controlY, width(cancel), 1, events.cancel);
  }
  // The close affordance shares the context row so the title remains unclipped.
  const closeRow = y + 1, row = lines[closeRow];
  if (row) {
    const content = body[0] || '';
    const close = fit(content, inner - 3) + c.muted(' × ');
    const base = fit(plain(background[closeRow] || ''), size);
    lines[closeRow] = c.dim(cells(base, 0, x)) + accent('│') + surface('  ' + close + '  ', 235) + accent('│') + c.dim(cells(base, x + dialogWidth, size));
  }
  return {lines, x, y, width: dialogWidth, height: dialogHeight, visibleRows, offset};
}

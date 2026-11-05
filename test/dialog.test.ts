import {test} from 'node:test';
import assert from 'node:assert/strict';
import {DialogCache, renderDialog} from '../src/dialog-view.ts';
import type {DialogEvents, DialogModel} from '../src/dialog-view.ts';
import {MouseMap} from '../src/mouse.ts';
import {plain, setRendering, width} from '../src/screen.ts';

test('dialogs fit compact terminals, long Unicode input and scrollable merge previews', () => {
  for (const size of [72, 108, 158]) for (const height of [25, 35]) {
    const background = Array.from({length: height}, () => '界 Git repository '.repeat(12));
    const models: DialogModel[] = [
      {kind: 'input', title: 'Thêm branch mới', field: 'Tên branch:', value: 'feature/' + '界'.repeat(500), focus: 0, error: 'Tên branch không hợp lệ'},
      {kind: 'confirm', title: 'Merge tất cả vào dev', lines: Array.from({length: 40}, (_, i) => `Repo ${i} → dev · feature/login`), offset: 1000, focus: 2},
      {kind: 'menu', title: 'Chọn remote', items: Array.from({length: 50}, (_, i) => ({label: `origin-${i}`})), selected: 49, focus: 0},
    ];
    for (const model of models) {
      const dialog = renderDialog(background, size, height, model);
      assert.equal(dialog.lines.length, height);
      assert(dialog.lines.every(line => width(line) === size));
      assert(dialog.x > 0 && dialog.y >= 0);
      assert(dialog.x + dialog.width <= size && dialog.y + dialog.height <= height);
      assert(dialog.lines.some(line => plain(line).includes('Esc · Hủy')));
      if (model.kind === 'confirm') assert(dialog.lines.some(line => plain(line).includes('Repo 39')));
      if (model.kind === 'menu') assert(dialog.lines.some(line => plain(line).includes('origin-49')));
    }
  }
});

test('dialog mouse input blocks the backdrop and separates selecting from executing a menu item', async () => {
  let primary = 0, cancel = 0, selected = -1, activated = false;
  const keys: string[] = [];
  const mouse = new MouseMap(async key => { keys.push(key); });
  const events: DialogEvents = {primary: () => { primary++; }, cancel: () => { cancel++; }, focus: () => {}, select: (index, activate) => { selected = index; activated = activate; }, scroll: () => {}};
  const dialog = renderDialog([], 108, 35, {kind: 'menu', title: 'Chọn remote', items: [{label: 'origin'}, {label: 'backup'}], focus: 0}, mouse, events);
  await mouse.dispatch({x: 0, y: 0, scroll: 0});
  assert.equal(primary, 0); assert.equal(cancel, 0); assert.equal(selected, -1);
  const itemRow = dialog.lines.findIndex(line => plain(line).includes('backup'));
  await mouse.dispatch({x: dialog.x + 5, y: itemRow, scroll: 0});
  assert.equal(selected, 1); assert(!activated); assert.equal(primary, 0);
  await mouse.dispatch({x: dialog.x + 5, y: itemRow, scroll: 0, double: true}); assert(activated);
  const controls = dialog.lines.findIndex(line => plain(line).includes('Enter · Chọn'));
  const row = plain(dialog.lines[controls]!);
  await mouse.dispatch({x: row.indexOf('Enter · Chọn'), y: controls, scroll: 0}); assert.equal(primary, 1);
  await mouse.dispatch({x: row.indexOf('Esc · Hủy'), y: controls, scroll: 0}); assert.equal(cancel, 1);
  await mouse.dispatch({x: 0, y: 0, scroll: 0, button: 'right'}); assert.deepEqual(keys, ['Esc']);
});

test('cached previews match fresh rendering after scrolling, edits, resize and theme changes', t => {
  const cache = new DialogCache(), background = Array.from({length: 35}, (_, row) => `Workspace ${row} 界`);
  const model: DialogModel = {kind: 'confirm', title: 'Merge → dev', lines: Array.from({length: 500}, (_, row) => `Repo ${row} → dev · ` + 'feature/界'.repeat(20)), focus: 2};
  t.after(() => setRendering());
  const compare = (size = 108, height = 35) => {
    const cached = renderDialog(background, size, height, model, undefined, undefined, cache);
    assert.deepEqual(cached, renderDialog(background, size, height, model));
    assert(cached.lines.every(line => width(line) === size));
    return cached;
  };
  compare(); model.offset = 300; compare(); model.focus = 1; compare();
  model.lines![0] = 'Updated preview'; model.lines!.push('Additional repository'); model.offset = 0;
  assert(compare().lines.some(line => plain(line).includes('Updated preview')));
  background[0] = 'Changed background'; assert(plain(compare().lines[0]!).includes('Changed background'));
  compare(72, 25); setRendering({theme: 'light'}); compare(); setRendering({theme: 'contrast'}); compare();
});

test('menu viewport stays still until the selection crosses an edge and mouse rows follow it', async () => {
  const cache = new DialogCache(), mouse = new MouseMap(async () => {}), selected: number[] = [];
  const model: DialogModel = {kind: 'menu', title: 'Repository actions', items: Array.from({length: 30}, (_, row) => ({label: `Action-${String(row).padStart(2, '0')}`})), selected: 0, focus: 0};
  const events: DialogEvents = {primary() {}, cancel() {}, focus() {}, scroll() {}, select: index => { selected.push(index); }};
  const render = () => renderDialog([], 108, 35, model, mouse, events, cache);
  const first = render(), firstRow = first.lines.findIndex(line => plain(line).includes('Action-00'));
  model.selected = first.visibleRows - 1;
  assert(plain(render().lines[firstRow]!).includes('Action-00'));
  model.selected = first.visibleRows;
  const scrolled = render(); assert(plain(scrolled.lines[firstRow]!).includes('Action-01'));
  await mouse.dispatch({x: scrolled.x + 5, y: firstRow, scroll: 0}); assert.equal(selected.at(-1), 1);
  model.items = [{label: 'Filtered result'}]; model.query = 'Filtered'; model.selected = 0;
  assert(render().lines.some(line => plain(line).includes('Filtered result')));
});

test('long Unicode input keeps its caret visible and cached field errors clear after editing', () => {
  const cache = new DialogCache(), model: DialogModel = {kind: 'input', title: 'New branch', value: 'feature/' + '界e\u0301'.repeat(20_000), cursor: 30_000, error: 'Invalid branch', focus: 0};
  let dialog = renderDialog([], 108, 35, model, undefined, undefined, cache);
  assert(dialog.lines.some(line => plain(line).includes('|'))); assert(dialog.lines.every(line => width(line) === 108));
  model.value = 'feature/fixed'; model.cursor = 7; model.error = undefined;
  dialog = renderDialog([], 72, 25, model, undefined, undefined, cache);
  assert(dialog.lines.some(line => plain(line).includes('feature|/fixed')));
  assert(!dialog.lines.some(line => plain(line).includes('Invalid branch')));
});

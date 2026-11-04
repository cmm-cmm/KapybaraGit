import {test} from 'node:test';
import assert from 'node:assert/strict';
import {renderDialog} from '../src/dialog-view.ts';
import type {DialogEvents, DialogModel} from '../src/dialog-view.ts';
import {MouseMap} from '../src/mouse.ts';
import {plain, width} from '../src/screen.ts';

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

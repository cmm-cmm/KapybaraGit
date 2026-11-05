import {test} from 'node:test';
import assert from 'node:assert/strict';
import {setImmediate as turn} from 'node:timers/promises';
import {RenderQueue, TerminalFrame} from '../src/terminal-render.ts';
import {fit} from '../src/screen.ts';

// Explicit ANSI keeps color regressions covered even when the runner sets NO_COLOR.
const canvas = '\x1b[0m\x1b[38;2;219;230;247m\x1b[48;2;10;16;29m';

test('terminal paints only changed rows and erases removed content without losing colors', () => {
  const frame = new TerminalFrame(), canvas = '\x1b[0m';
  const lines = Array.from({length: 35}, (_, index) => `row-${index} Đ日本語`);
  const full = frame.paint(lines, 110, 36, canvas);
  assert(full.startsWith(canvas + '\x1b[H'));
  assert.equal(frame.paint(lines, 110, 36, canvas), '');
  const changed = lines.slice(); changed[10] = '\x1b[31mchanged\x1b[0m';
  const patch = frame.paint(changed, 110, 36, canvas);
  assert.equal(patch, canvas + '\x1b[11;1H' + changed[10] + canvas + '\x1b[K');
  assert(Buffer.byteLength(patch) < Buffer.byteLength(full) / 10);
  const short = frame.paint(changed.slice(0, 3), 110, 36, canvas);
  assert.equal(short, canvas + '\x1b[4;1H\x1b[J');
  assert(!short.includes('row-0'));
});

test('resize, theme changes and returning from external tools repaint the whole screen', () => {
  const frame = new TerminalFrame(), lines = ['one', 'two'];
  frame.paint(lines, 110, 36, 'dark');
  assert(frame.paint(lines, 90, 28, 'dark').includes('\x1b[Hone'));
  assert(frame.paint(lines, 90, 28, 'light').startsWith('light\x1b[H'));
  frame.reset();
  assert(frame.paint(lines, 90, 28, 'light').includes('one'));
});

test('worker/input bursts paint once with the latest state and mouse flushing cannot duplicate a paint', async () => {
  const values: number[] = []; let value = 0;
  const queue = new RenderQueue(() => values.push(value));
  for (value = 0; value < 100; value++) queue.request();
  await turn(); assert.deepEqual(values, [100]);
  value = 101; queue.request(); queue.flush();
  await turn(); assert.deepEqual(values, [100, 101]);
  queue.request(); queue.dispose(); queue.request();
  await turn(); assert.deepEqual(values, [100, 101]);
});

test('input preempts paced background paints and mouse flushing or disposal cancels delayed frames', async () => {
  let paints = 0;
  const queue = new RenderQueue(() => { paints++; }, 60_000);
  try {
    queue.request(); await turn(); assert.equal(paints, 1);
    for (let index = 0; index < 100; index++) queue.request();
    await turn(); assert.equal(paints, 1);
    queue.request(true); await turn(); assert.equal(paints, 2);
    queue.request(); queue.flush(); await turn(); assert.equal(paints, 3);
    queue.request(); queue.dispose(); queue.request(true); await turn(); assert.equal(paints, 3);
  } finally { queue.dispose(); }
});

test('small edits patch display columns, replay active colors and leave the unchanged suffix untouched', () => {
  const frame = new TerminalFrame();
  const before = canvas + '\x1b[48;2;16;25;42m界\x1b[1;38;2;85;217;246mfeature/one' + ' '.repeat(70) + canvas;
  const after = canvas + '\x1b[48;2;16;25;42m界\x1b[1;38;2;85;217;246mfeature/two' + ' '.repeat(70) + canvas;
  frame.paint([before], 110, 36, canvas);
  const patch = frame.paint([after], 110, 36, canvas);
  assert(patch.includes('\x1b[1;11H')); assert(patch.includes('two')); assert(!patch.includes('feature/'));
  assert(!patch.includes('\x1b[K')); assert(patch.endsWith(canvas));
  assert(patch.includes('1;38;2;85;217;246;48;2;16;25;42'));
  assert(Buffer.byteLength(patch) < Buffer.byteLength(after));
  const plainFrame = new TerminalFrame(); plainFrame.paint(['left old    right'], 40, 26, '');
  assert.equal(plainFrame.paint(['left new    right'], 40, 26, ''), '\x1b[1;6Hnew');
});

test('cell patches preserve styled terminal cells across text, focus, color and wide-character edits', () => {
  // Independent terminal emulator for cursor movement, erasure and the emitted SGR subset.
  const grid: {text: string; fg: string; bg: string; bold: boolean}[][] = [];
  let row = 0, column = 0, fg = '', bg = '', bold = false;
  const apply = (output: string) => {
    for (const token of output.match(/\x1b\[[0-9;]*[HmKJ]|\r|\n|[^]/gu) || []) {
      if (token.startsWith('\x1b[')) {
        const codes = token.slice(2, -1).split(';').map(Number), command = token.at(-1);
        if (command === 'H') { row = (codes[0] || 1) - 1; column = (codes[1] || 1) - 1; }
        else if (command === 'K') (grid[row] ||= []).splice(column);
        else if (command === 'J') { if (grid[row]) grid[row]!.splice(column); grid.splice(row + 1); }
        else for (let index = 0; index < codes.length; index++) {
          const code = codes[index]!;
          if (code === 0) { fg = ''; bg = ''; bold = false; }
          else if (code === 1 || code === 22) bold = code === 1;
          else if (code === 39) fg = '';
          else if (code === 49) bg = '';
          else if (code >= 30 && code <= 37 || code >= 90 && code <= 97) fg = String(code);
          else if (code >= 40 && code <= 47 || code >= 100 && code <= 107) bg = String(code);
          else if (code === 38 || code === 48) {
            const count = codes[index + 1] === 2 ? 5 : 3, color = codes.slice(index, index + count).join(';');
            if (code === 38) fg = color; else bg = color; index += count - 1;
          } else assert.fail(`Unexpected SGR ${code}`);
        }
      } else if (token === '\r') column = 0;
      else if (token === '\n') row++;
      else {
        const cells = token === '界' ? 2 : 1;
        for (let index = 0; index < cells; index++) (grid[row] ||= [])[column++] = {text: index ? '' : token, fg, bg, bold};
      }
    }
  };
  const frame = new TerminalFrame(), line = (name: string, focus: boolean, wide = false) => canvas + (focus ? '\x1b[48;2;24;59;84m' : '\x1b[48;2;16;25;42m') + fit((wide ? '界' : 'ab') + (focus ? '\x1b[1;38;2;85;217;246m' : '\x1b[38;2;134;153;185m') + name + '\x1b[22;38;2;219;230;247m', 70) + canvas;
  for (const next of [line('feature/one', true), line('feature/two', true), line('feature/two', false), line('feature/two', false, true), line('longer branch', true, true), line('short', false), '\x1b[48;5;236m' + fit('\x1b[38;5;121m256 colors', 70) + canvas, '\x1b[43m' + fit('\x1b[31mStandard colors', 70) + canvas]) {
    apply(frame.paint([next], 80, 26, canvas));
    const actual = structuredClone(grid);
    grid.length = 0; row = 0; column = 0; fg = ''; bg = ''; bold = false;
    apply(new TerminalFrame().paint([next], 80, 26, canvas));
    assert.deepEqual(actual, grid);
  }
});

test('combining text, emoji, unsupported styles and width changes retain safe whole-row painting', () => {
  for (const [before, after] of [['e\u0301 one', 'e\u0301 two'], ['🐾 one', '🐾 two'], ['\x1b[4mone', '\x1b[4mtwo'], ['short', 'longer']]) {
    const frame = new TerminalFrame(); frame.paint([before!], 80, 26, '\x1b[0m');
    assert.equal(frame.paint([after!], 80, 26, '\x1b[0m'), `\x1b[0m\x1b[1;1H${after}\x1b[0m\x1b[K`);
  }
});

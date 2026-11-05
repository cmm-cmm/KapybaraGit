import {test} from 'node:test';
import assert from 'node:assert/strict';
import {PassThrough} from 'node:stream';
import {emitKeypressEvents} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {escapeDelay, TerminalInput} from '../src/mouse.ts';
import {terminalKey} from '../src/terminal-keys.ts';
import type {TerminalKey} from '../src/terminal-keys.ts';

function keyboard() {
  const events: TerminalKey[] = [], pastes: string[] = [], stream = new PassThrough();
  emitKeypressEvents(stream);
  stream.on('keypress', (text, key) => events.push({text, key}));
  const input = new TerminalInput(text => stream.write(text), () => {}, {key: event => events.push(event), paste: text => pastes.push(text)});
  return {input, events, pastes, close: () => { input.dispose(); stream.destroy(); }};
}

test('arrows and editing keys stay atomic across every UTF-8 byte split in supported terminal protocols', () => {
  const reports: [string, string][] = [
    ['\x1b[A', 'up'], ['\x1bOB', 'down'], ['\x1b[1C', 'right'], ['\x1b[1;5D', 'left'],
    ['\x1b[1;2:2A', 'up'], ['\x1b[57351u', 'right'], ['\x1b[57352;1:2u', 'up'], ['\x1b[57353u', 'down'],
    ['\x1b[57350u', 'left'], ['\x1b[38;72;0;1;0;1_', 'up'], ['\x1b[40;80;0;1;256;1_', 'down'],
    ['\x1b[3~', 'delete'], ['\x1b[6;2~', 'pagedown'], ['\x1bOH', 'home'], ['\x1b[F', 'end'],
    ['\x1b[27;5;65~', 'a'], ['\x1b[27u', 'escape'], ['\x1b[13u', 'return'], ['\x1b[Z', 'tab'],
    ['\x1b[a', 'up'], ['\x1bOb', 'down'], ['\x1bO5D', 'left'], ['\x1b\x1b[1;5C', 'right'],
  ];
  for (const [report, name] of reports) {
    const bytes = Buffer.from('Đ' + report + '🙂');
    for (let split = 0; split <= bytes.length; split++) {
      const app = keyboard();
      app.input.feed(bytes.subarray(0, split)); app.input.feed(bytes.subarray(split)); app.close();
      assert.deepEqual(app.events.map(event => event.key.name || event.text), ['Đ', name, '🙂'], JSON.stringify({report, split}));
      assert.equal(app.events[1]!.key.sequence, report);
    }
  }
});

test('modifiers, key repeat and release events cannot turn into bare shortcuts', () => {
  const app = keyboard();
  app.input.feed(Buffer.from('\x1b[57352;1:3u\x1b[1;1:3B\x1b[38;72;0;0;0;1_\x1b[38;72;0;1;0;3_'));
  assert.deepEqual(app.events.map(event => event.key.name), ['up', 'up', 'up']);
  assert.equal(terminalKey('\x1b[Z')?.key.shift, true);
  assert.equal(terminalKey('\x1b[1;5D')?.key.ctrl, true);
  assert.equal(terminalKey('\x1b[49;3u')?.text, undefined);
  assert.equal(terminalKey('\x1b[49;3u')?.key.meta, true);
  assert.equal(terminalKey('\x1b[27;5;65~')?.key.ctrl, true);
  assert.equal(terminalKey('\x1b[67;46;3;1;8;1_')?.key.name, 'c');
  assert.equal(terminalKey('\x1b[67;46;3;1;8;1_')?.key.ctrl, true);
  assert.equal(terminalKey('\x1b[111:79;2u')?.text, 'O');
  assert.equal(terminalKey('\x1b[97;1;225u')?.text, 'á');
  app.close();
});

test('slow fragmented arrows survive delays exceeding the previous 50ms timeout', async () => {
  const app = keyboard();
  app.input.feed(Buffer.from('\x1b[')); await delay(85);
  app.input.feed(Buffer.from('1;')); await delay(85);
  app.input.feed(Buffer.from('1A'));
  assert.deepEqual(app.events.map(event => event.key.name), ['up']); app.close();
});

test('timed-out, malformed and unsupported reports never leak numeric tails into navigation', () => {
  const app = keyboard();
  app.input.feed(Buffer.from('\x1b[1;')); app.input.flush(); app.input.feed(Buffer.from('1A'));
  app.input.feed(Buffer.from('\x1b[M')); app.input.flush(); app.input.feed(Buffer.from('123'));
  app.input.feed(Buffer.from('\x1b[57399;1u\x1b[12;31R\x1b[?1;2c\x1b[27;5;65x\x1b[I\x1b[O\x1b[[A\x1b[[11~\x1b[[1;5A\x1b[M !!'));
  app.input.feed(Buffer.from('\x1b[5735\x1b[B\u009b1;1A'));
  assert.deepEqual(app.events.map(event => event.key.name), ['down', 'up']);
  app.input.feed(Buffer.from('\x1b')); app.input.flush();
  assert.equal(app.events.at(-1)?.key.name, 'escape');
  app.input.feed(Buffer.from('12345'));
  assert.deepEqual(app.events.slice(-5).map(event => event.text), ['1', '2', '3', '4', '5']); app.close();
});

test('terminal control strings and bracketed paste cannot execute embedded shortcuts', () => {
  const report = '\x1b]0;12345\x07\x1bP12345\x1b\\\x1b[200~12345\nq\rĐ🙂\x1b[201~';
  for (let split = 0; split <= Buffer.byteLength(report); split++) {
    const app = keyboard(), bytes = Buffer.from(report);
    app.input.feed(bytes.subarray(0, split)); app.input.feed(bytes.subarray(split));
    assert.deepEqual(app.events, [], String(split));
    assert.deepEqual(app.pastes, ['12345\nq\rĐ🙂'], String(split)); app.close();
  }
});

test('unsupported reports consume their entire payload at every byte boundary', () => {
  for (const report of ['\x1b[[11~', '\x1b[[1;5A', '\x1b[12;31R', '\x1b[?1;2c', '\x1b[M123', '\x1b[57399;1u', '\x1b[40;80;0;0;0;1_']) {
    const bytes = Buffer.from('j' + report + 'k');
    for (let split = 0; split <= bytes.length; split++) {
      const app = keyboard();
      app.input.feed(bytes.subarray(0, split)); app.input.feed(bytes.subarray(split));
      assert.deepEqual(app.events.map(event => event.text), ['j', 'k'], JSON.stringify({report, split})); app.close();
    }
  }
});

test('oversized reports remain bounded and fresh Escape recovers input', () => {
  const app = keyboard();
  app.input.feed(Buffer.from('\x1b[' + '1;'.repeat(2000)));
  app.input.feed(Buffer.from('12345A\x1b[B'));
  assert.deepEqual(app.events.map(event => event.key.name), ['down']);
  app.input.feed(Buffer.from('\x1b[200~unfinished')); app.input.dispose();
  app.input.feed(Buffer.from('\x1b[A'));
  assert.deepEqual(app.events.map(event => event.key.name), ['down', 'up']); app.close();
});

test('standalone Escape responds quickly while incomplete CSI keeps its own longer timeout', async () => {
  const events: TerminalKey[] = [];
  const input = new TerminalInput(() => {}, () => {}, {key: event => events.push(event), escapeTimeoutMs: 20});
  input.feed(Buffer.from('\x1b')); await delay(70);
  assert.deepEqual(events.map(event => event.key.name), ['escape']);
  events.length = 0;
  input.feed(Buffer.from('\x1b[1;')); await delay(85);
  assert.equal(events.length, 0);
  input.feed(Buffer.from('1B'));
  assert.deepEqual(events.map(event => event.key.name), ['down']); input.dispose();
});

test('SSH keeps a longer standalone prefix allowance and the delay can be configured', async () => {
  assert.equal(escapeDelay({}), 35);
  assert.equal(escapeDelay({SSH_TTY: '/dev/pts/1'}), 200);
  assert.equal(escapeDelay({KAPYGIT_ESCAPE_TIMEOUT_MS: '350'}), 350);
  assert.equal(escapeDelay({KAPYGIT_ESCAPE_TIMEOUT_MS: 'invalid'}), 35);
  const events: TerminalKey[] = [];
  const input = new TerminalInput(() => {}, () => {}, {key: event => events.push(event), escapeTimeoutMs: escapeDelay({SSH_CONNECTION: 'test'})});
  input.feed(Buffer.from('\x1b')); await delay(85); input.feed(Buffer.from('[1;')); await delay(85); input.feed(Buffer.from('1A'));
  assert.deepEqual(events.map(event => event.key.name), ['up']); input.dispose();
});

test('two rapid literal Escape keys both execute without waiting for the CSI timeout', async () => {
  const events: TerminalKey[] = [];
  const input = new TerminalInput(() => {}, () => {}, {key: event => events.push(event), escapeTimeoutMs: 20});
  input.feed(Buffer.from('\x1b\x1b')); await delay(70);
  assert.deepEqual(events.map(event => event.key.name), ['escape', 'escape']); input.dispose();
});

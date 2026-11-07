// Records the keyboard/mouse/paste events the TypeScript input layer (TerminalInput + Node
// readline) produces for byte sequences, for crates/kapygit-tui/tests/golden/input.json.
// Usage: node scripts/input-golden.ts
import {writeFile} from 'node:fs/promises';
import {PassThrough} from 'node:stream';
import {emitKeypressEvents} from 'node:readline';
import {TerminalInput} from '../src/mouse.ts';

type Event = {type: 'key'; text: string | null; name: string | null; ctrl: boolean; meta: boolean; shift: boolean} | {type: 'mouse'; x: number; y: number; scroll: number; button: string} | {type: 'paste'; text: string};
const cases: {chunks: string[]; flush: boolean; events: Event[]}[] = [];
async function run(chunks: string[], flush: boolean) {
  const events: Event[] = [];
  const keyboard = new PassThrough();
  emitKeypressEvents(keyboard);
  const push = (text: string | undefined, key: {name?: string; ctrl?: boolean; meta?: boolean; shift?: boolean} = {}) => events.push({type: 'key', text: text ?? null, name: key.name ?? null, ctrl: !!key.ctrl, meta: !!key.meta, shift: !!key.shift});
  keyboard.on('keypress', push);
  const input = new TerminalInput(text => { keyboard.write(text); }, event => events.push({type: 'mouse', x: event.x, y: event.y, scroll: event.scroll, button: event.button || 'left'}), {
    key: event => push(event.text, event.key), paste: text => events.push({type: 'paste', text}), escapeTimeoutMs: 100000, sequenceTimeoutMs: 100000,
  });
  for (const chunk of chunks) { input.feed(Buffer.from(chunk, 'latin1')); await new Promise(resolve => setImmediate(resolve)); }
  if (flush) input.flush();
  await new Promise(resolve => setImmediate(resolve));
  input.dispose();
  cases.push({chunks: chunks.map(chunk => Buffer.from(chunk, 'latin1').toString('base64')), flush, events});
}
const utf8 = (text: string) => Buffer.from(text, 'utf8').toString('latin1');
const sequences = [
  ['jK\r\t\x7f\x10 1'], ['\x1b[A\x1b[B\x1b[C\x1b[D', '\x1b[H\x1b[F'], ['\x1b[', 'B'], ['\x1b[1;5C\x1b[1;2A\x1b[Z\x1b[1;3D'], ['\x1bOA\x1bOP\x1b[a\x1bOb'],
  ['\x1b[2~\x1b[3~\x1b[5~\x1b[6~\x1b[1~\x1b[4~\x1b[5;5~'], ['\x1b[27u\x1b[97;5u\x1b[13u\x1b[127u\x1b[57352u\x1b[97;1:3u\x1b[65;2u'], ['\x1b[97;1;;72:105u'],
  ['\x1b[27;5;97~\x1b[27;2;65~'], ['\x1b[<0;6;6M\x1b[<65;1;1M\x1b[<64;2;2M\x1b[<2;3;4M\x1b[<0;6;6m\x1b[<35;1;1M'], ['\x1b[200~a\rb\x1b[2', '01~c'],
  ['\x1b'], ['\x1b\x1b'], ['\x1bx\x1bJ\x1b\r'], [utf8('é').slice(0, 1), utf8('é').slice(1) + utf8('Việt')], ['\x1b]0;title\x07x\x1bP1$r\x1b\\y'],
  ['\x1b[M !!z'], ['\x1b[[A1'], ['\x1b[38;5;1m'], ['\x1b[65;0;65;1;0;1_\x1b[65;0;65;0;0;1_\x1b[13;0;13;1;0;3_\x1b[38;0;0;1;8;1_'],
  ['\x1b\x1b[A'], ['a\x1b', '[B'], ['\x9bA'], ['\x03\x1a\x00'], ['\x1b[1;2:3A\x1b[2;1:3~'], ['abc\x1b[200~', 'pas', 'te\x1b[201~d'], ['\x1b[999~q'],
];
for (const chunks of sequences) { await run(chunks, false); await run(chunks, true); }
await writeFile(new URL('../crates/kapygit-tui/tests/golden/input.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n');
console.log(`${cases.length} input cases`);

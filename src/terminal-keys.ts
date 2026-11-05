import type {Key} from 'node:readline';

export interface TerminalKey {text?: string; key: Key; repeat?: number}
const navigation: Record<string, string> = {A: 'up', B: 'down', C: 'right', D: 'left', H: 'home', F: 'end', Z: 'tab'};
const tilde: Record<number, string> = {1: 'home', 2: 'insert', 3: 'delete', 4: 'end', 5: 'pageup', 6: 'pagedown', 7: 'home', 8: 'end'};
const virtual: Record<number, string> = {8: 'backspace', 9: 'tab', 13: 'return', 27: 'escape', 33: 'pageup', 34: 'pagedown', 35: 'end', 36: 'home', 37: 'left', 38: 'up', 39: 'right', 40: 'down', 45: 'insert', 46: 'delete'};
const special: Record<number, string> = {9: 'tab', 13: 'return', 27: 'escape', 127: 'backspace', 57348: 'insert', 57349: 'delete', 57350: 'left', 57351: 'right', 57352: 'up', 57353: 'down', 57354: 'pageup', 57355: 'pagedown', 57356: 'home', 57357: 'end'};

/** Decode complete keyboard reports. Unknown terminal responses are never shortcuts. */
export function terminalKey(sequence: string): TerminalKey | undefined {
  if (sequence.startsWith('\x1b\x1b')) {
    const event = terminalKey(sequence.slice(1));
    if (event) { event.text = undefined; event.key.meta = true; event.key.sequence = sequence; }
    return event;
  }
  const result = (name: string, modifiers = 1, text?: string): TerminalKey => {
    const bits = Math.max(0, modifiers - 1);
    return {text: bits & 62 ? undefined : text, key: {sequence, name, shift: !!(bits & 1), meta: !!(bits & 58), ctrl: !!(bits & 4)}};
  };
  const unicode = (code: number, modifiers: number): TerminalKey | undefined => {
    if (special[code]) return result(special[code]!, modifiers);
    if (!Number.isInteger(code) || code < 32 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff) || (code >= 0xe000 && code <= 0xf8ff)) return;
    const text = String.fromCodePoint(code);
    return result(code === 32 ? 'space' : text.toLowerCase(), modifiers, text);
  };
  if (sequence === '\x1b') return result('escape');
  const shifted = sequence.match(/^\x1b(\[|O)([a-d])$/);
  if (shifted) return result(navigation[shifted[2]!.toUpperCase()]!, shifted[1] === '[' ? 2 : 5);
  const legacy = sequence.match(/^\x1b(?:\[|O)([\d;:]*)([ABCDHFZ])$/);
  if (legacy) {
    const params = legacy[1]!.split(';'), modifier = (params[1] || (sequence.startsWith('\x1bO') ? params[0] : '') || '1').split(':');
    if (modifier[1] === '3') return;
    return result(navigation[legacy[2]!]!, legacy[2] === 'Z' ? 1 + (((Number(modifier[0]) || 1) - 1) | 1) : Number(modifier[0]) || 1);
  }
  const numbered = sequence.match(/^\x1b\[(\d+)(?:;(\d+)(?::([123]))?)?~$/);
  if (numbered && tilde[Number(numbered[1])] && numbered[3] !== '3') return result(tilde[Number(numbered[1])]!, Number(numbered[2]) || 1);
  const modern = sequence.match(/^\x1b\[(\d+)(?::([\d:]*))?(?:;(\d+)(?::([123]))?)?(?:;([\d:]+))?u$/);
  if (modern && modern[4] !== '3') {
    const modifiers = Number(modern[3]) || 1, shiftedCode = Number(modern[2]?.split(':')[0]);
    const code = (modifiers - 1) & 1 && shiftedCode ? shiftedCode : Number(modern[1]);
    const event = unicode(code, modifiers);
    if (event?.text && modern[5]) {
      const points = modern[5].split(':').map(Number);
      if (points.length <= 64 && points.every(point => Number.isInteger(point) && point >= 32 && point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff))) event.text = String.fromCodePoint(...points);
    }
    return event;
  }
  const modified = sequence.match(/^\x1b\[27;(\d+);(\d+)~$/);
  if (modified) return unicode(Number(modified[2]), Number(modified[1]));
  // ConPTY's Win32 input mode reports key-up separately and uses virtual-key codes.
  const windows = sequence.match(/^\x1b\[([\d;]*)_$/);
  if (windows) {
    const fields = windows[1]!.split(';');
    if (fields.length > 6) return;
    const [vk = 0, , code = 0, down = 0, state = 0, repeat = 1] = fields.map((value, index) => value ? Number(value) : index === 5 ? 1 : 0);
    if (down !== 1) return;
    const modifiers = 1 + (state & 16 ? 1 : 0) + (state & 3 ? 2 : 0) + (state & 12 ? 4 : 0);
    const event = virtual[vk] ? result(virtual[vk]!, modifiers) : unicode(state & 12 && vk >= 65 && vk <= 90 ? vk + 32 : code, modifiers);
    if (event) event.repeat = Math.min(100, Math.max(1, repeat));
    return event;
  }
}

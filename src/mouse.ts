import {StringDecoder} from 'node:string_decoder';
import {terminalKey} from './terminal-keys.ts';
import type {TerminalKey} from './terminal-keys.ts';

export const mouseOn = '\x1b[?1000h\x1b[?1006h';
export const mouseOff = '\x1b[?1006l\x1b[?1000l';
export const pasteOn = '\x1b[?2004h';
export const pasteOff = '\x1b[?2004l';
export function escapeDelay(env: NodeJS.ProcessEnv = process.env): number {
  const configured = Number(env.KAPYGIT_ESCAPE_TIMEOUT_MS);
  return Number.isFinite(configured) && configured >= 1 && configured <= 2000 ? configured : env.SSH_CONNECTION || env.SSH_CLIENT || env.SSH_TTY ? 200 : 35;
}
export interface MouseEvent {x: number; y: number; scroll: number; double?: boolean; button?: 'left' | 'right'}
interface Area {x: number; y: number; width: number; height: number; click?: (event: MouseEvent) => void | Promise<void>; scroll?: (delta: number) => void | Promise<void>}

/** Coordinates are zero-based terminal cells. Child maps share the same hit areas. */
export class MouseMap {
  private areas: Area[];
  private originX: number;
  private originY: number;
  readonly key: (name: string) => Promise<void>;
  constructor(key: (name: string) => Promise<void>, x = 0, y = 0, areas: Area[] = []) {
    this.key = key; this.originX = x; this.originY = y; this.areas = areas;
  }
  at(x: number, y: number): MouseMap { return new MouseMap(this.key, this.originX + x, this.originY + y, this.areas); }
  add(x: number, y: number, width: number, height: number, click?: Area['click'], scroll?: Area['scroll']) {
    if (width > 0 && height > 0) this.areas.push({x: x + this.originX, y: y + this.originY, width, height, click, scroll});
  }
  async dispatch(event: MouseEvent) {
    if (event.button === 'right') { await this.key('Esc'); return; }
    const area = this.areas.findLast(a => event.x >= a.x && event.x < a.x + a.width && event.y >= a.y && event.y < a.y + a.height && (event.scroll ? a.scroll : a.click));
    if (event.scroll) await area?.scroll?.(event.scroll);
    else await area?.click?.(event);
  }
}

/** Frame terminal reports before readline can interpret their numeric payload as shortcuts. */
export class TerminalInput {
  private decoder = new StringDecoder('utf8');
  private pending = '';
  private timer?: ReturnType<typeof setTimeout>;
  private text: (text: string) => void;
  private mouse: (event: MouseEvent) => void;
  private options: {key?: (event: TerminalKey) => void; paste?: (text: string) => void; escapeTimeoutMs?: number; sequenceTimeoutMs?: number};
  private discarded = false;
  private discardedBytes = 0;
  private paste?: string;
  private control = false;
  constructor(text: (text: string) => void, mouse: (event: MouseEvent) => void, options: TerminalInput['options'] = {}) { this.text = text; this.mouse = mouse; this.options = options; }
  private emit(sequence: string) {
    const event = terminalKey(sequence);
    if (!event) return;
    if (this.options.key) { for (let i = 0; i < (event.repeat || 1); i++) this.options.key(event); }
    else {
      const sequences: Record<string, string> = {up: '\x1b[A', down: '\x1b[B', right: '\x1b[C', left: '\x1b[D', home: '\x1b[H', end: '\x1b[F', insert: '\x1b[2~', delete: '\x1b[3~', pageup: '\x1b[5~', pagedown: '\x1b[6~', escape: '\x1b', return: '\r', tab: event.key.shift ? '\x1b[Z' : '\t', backspace: '\x7f'};
      this.text(sequences[event.key.name || ''] || event.text || '');
    }
  }
  feed(chunk: Buffer) {
    clearTimeout(this.timer);
    const controls: Record<string, string> = {'\u009b': '[', '\u009d': ']', '\u0090': 'P', '\u0098': 'X', '\u009e': '^', '\u009f': '_', '\u009c': '\\'};
    this.pending += this.decoder.write(chunk).replace(/[\u0090\u0098\u009b-\u009f]/g, character => '\x1b' + controls[character]);
    while (this.pending) {
      if (this.paste !== undefined) {
        const end = this.pending.indexOf('\x1b[201~');
        if (end < 0) {
          const keep = Math.min(5, this.pending.length);
          this.paste = (this.paste + this.pending.slice(0, -keep)).slice(0, 65536);
          this.pending = this.pending.slice(-keep); break;
        }
        this.options.paste?.((this.paste + this.pending.slice(0, end)).slice(0, 65536));
        this.paste = undefined; this.pending = this.pending.slice(end + 6); continue;
      }
      if (this.control) {
        const end = this.pending.search(/\x07|\x1b\\/);
        if (end < 0) { this.pending = this.pending.endsWith('\x1b') ? '\x1b' : ''; break; }
        this.pending = this.pending.slice(end + (this.pending[end] === '\x07' ? 1 : 2)); this.control = false; continue;
      }
      if (this.discarded) {
        const end = this.pending.search(/[@-~]|\x1b/);
        if (end < 0) { this.pending = ''; break; }
        this.pending = this.pending.slice(end + (this.pending[end] === '\x1b' ? 0 : 1)); this.discarded = false; continue;
      }
      if (this.discardedBytes) {
        if (this.pending.startsWith('\x1b')) this.discardedBytes = 0;
        else {
          const count = Math.min(this.discardedBytes, this.pending.length);
          this.discardedBytes -= count; this.pending = this.pending.slice(count); continue;
        }
      }
      const start = this.pending.indexOf('\x1b');
      if (start < 0) { this.text(this.pending); this.pending = ''; break; }
      if (start > 0) { this.text(this.pending.slice(0, start)); this.pending = this.pending.slice(start); }
      if (this.pending === '\x1b' || this.pending === '\x1b[' || this.pending === '\x1bO' || this.pending === '\x1b\x1b') break;
      if (/^\x1b\x1b[\[O]/.test(this.pending)) {
        const end = this.pending.slice(3).search(/[@-~]|\x1b/);
        if (end < 0) { if (this.pending.length > 1024) { this.pending = ''; this.discarded = true; } break; }
        if (this.pending[end + 3] === '\x1b') { this.pending = this.pending.slice(end + 3); continue; }
        this.emit(this.pending.slice(0, end + 4)); this.pending = this.pending.slice(end + 4); continue;
      }
      if (/^\x1b[\]P_^X]/.test(this.pending)) { this.control = true; this.pending = this.pending.slice(2); continue; }
      if (!/^\x1b[\[O]/.test(this.pending)) {
        if (this.pending[1] === '\x1b') { this.emit('\x1b'); this.pending = this.pending.slice(1); continue; }
        const character = String.fromCodePoint(this.pending.codePointAt(1)!);
        this.text('\x1b' + character); this.pending = this.pending.slice(1 + character.length); continue;
      }
      if (this.pending.startsWith('\x1b[[')) {
        const end = this.pending.slice(3).search(/[@-~]|\x1b/);
        if (end < 0) { if (this.pending.length > 1024) { this.pending = ''; this.discarded = true; } break; }
        this.pending = this.pending.slice(end + (this.pending[end + 3] === '\x1b' ? 3 : 4)); continue; // Linux console function keys.
      }
      if (this.pending.startsWith('\x1b[M')) {
        if (this.pending.length < 6) break;
        this.pending = this.pending.slice(6); continue; // Legacy X10 mouse reports.
      }
      const end = this.pending.slice(2).search(/[@-~]|\x1b/);
      if (end < 0) {
        if (this.pending.length > 1024) { this.pending = ''; this.discarded = true; }
        break;
      }
      if (this.pending[end + 2] === '\x1b') { this.pending = this.pending.slice(end + 2); continue; }
      const sequence = this.pending.slice(0, end + 3);
      this.pending = this.pending.slice(end + 3);
      if (sequence === '\x1b[200~') { this.paste = ''; continue; }
      if (!sequence.startsWith('\x1b[<')) { this.emit(sequence); continue; }
      const match = sequence.match(/^\x1b\[<(\d+);(\d+);(\d+)([Mm])$/);
      if (match) {
        const button = Number(match[1]), x = Number(match[2]) - 1, y = Number(match[3]) - 1;
        if (match[4] === 'm' || !Number.isSafeInteger(button) || button < 0 || button > 127 || (button & 60) || x < 0 || y < 0 || x > 100000 || y > 100000) continue;
        if (button === 2) this.mouse({x, y, scroll: 0, button: 'right'});
        else if (button === 0 || button === 64 || button === 65) this.mouse({x, y, scroll: button === 64 ? -1 : button === 65 ? 1 : 0});
      }
    }
    if (this.pending && this.paste === undefined && !this.control) {
      const timeout = this.pending === '\x1b' || this.pending === '\x1b\x1b' ? this.options.escapeTimeoutMs ?? escapeDelay() : this.options.sequenceTimeoutMs ?? 500;
      this.timer = setTimeout(() => this.flush(), timeout); this.timer.unref();
    }
  }
  flush() {
    clearTimeout(this.timer);
    if ((this.pending === '\x1b' || this.pending === '\x1b\x1b') && !this.control && this.paste === undefined) {
      const count = this.pending.length;
      for (let index = 0; index < count; index++) this.emit('\x1b');
    }
    else if (this.pending.startsWith('\x1b[M')) this.discardedBytes = Math.max(0, 6 - this.pending.length);
    else if (this.pending && this.paste === undefined && !this.control) this.discarded = true;
    this.pending = '';
  }
  dispose() { clearTimeout(this.timer); this.pending = ''; this.paste = undefined; this.control = false; this.discarded = false; this.discardedBytes = 0; this.decoder = new StringDecoder('utf8'); }
}

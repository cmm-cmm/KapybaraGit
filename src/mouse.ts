import {StringDecoder} from 'node:string_decoder';

export const mouseOn = '\x1b[?1000h\x1b[?1006h';
export const mouseOff = '\x1b[?1006l\x1b[?1000l';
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

/** Remove SGR mouse reports before readline can interpret their digits as keys. */
export class TerminalInput {
  private decoder = new StringDecoder('utf8');
  private pending = '';
  private timer?: ReturnType<typeof setTimeout>;
  private text: (text: string) => void;
  private mouse: (event: MouseEvent) => void;
  constructor(text: (text: string) => void, mouse: (event: MouseEvent) => void) { this.text = text; this.mouse = mouse; }
  feed(chunk: Buffer) {
    clearTimeout(this.timer);
    this.pending += this.decoder.write(chunk);
    while (this.pending) {
      const start = this.pending.indexOf('\x1b');
      if (start < 0) { this.text(this.pending); this.pending = ''; break; }
      if (start > 0) { this.text(this.pending.slice(0, start)); this.pending = this.pending.slice(start); }
      if (this.pending === '\x1b' || this.pending === '\x1b[') break;
      if (!this.pending.startsWith('\x1b[<')) { this.text('\x1b'); this.pending = this.pending.slice(1); continue; }
      const match = this.pending.match(/^\x1b\[<(\d+);(\d+);(\d+)([Mm])/);
      if (match) {
        this.pending = this.pending.slice(match[0].length);
        const button = Number(match[1]), x = Number(match[2]) - 1, y = Number(match[3]) - 1;
        if (match[4] === 'm' || !Number.isSafeInteger(button) || button < 0 || button > 127 || (button & 60) || x < 0 || y < 0 || x > 100000 || y > 100000) continue;
        if (button === 2) this.mouse({x, y, scroll: 0, button: 'right'});
        else if (button === 0 || button === 64 || button === 65) this.mouse({x, y, scroll: button === 64 ? -1 : button === 65 ? 1 : 0});
      } else {
        // Discard malformed/unsupported mouse reports rather than injecting input.
        const end = this.pending.slice(3).search(/[@-~]/);
        if (end >= 0) { this.pending = this.pending.slice(end + 4); continue; }
        if (this.pending.length > 64) this.pending = '';
        break;
      }
    }
    if (this.pending) { this.timer = setTimeout(() => this.flush(), 50); this.timer.unref(); }
  }
  flush() {
    clearTimeout(this.timer);
    if (this.pending && !this.pending.startsWith('\x1b[<')) this.text(this.pending);
    this.pending = '';
  }
  dispose() { clearTimeout(this.timer); this.pending = ''; }
}

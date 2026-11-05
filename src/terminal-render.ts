import {charWidth} from './screen.ts';

/** Bound background painting; input and mouse-map flushing bypass the frame interval. */
export class RenderQueue {
  private pending?: ReturnType<typeof setImmediate>;
  private timer?: ReturnType<typeof setTimeout>;
  private action: () => void;
  private closed = false;
  private interval: number;
  private lastPaint = -Infinity;
  constructor(action: () => void, interval = 0) { this.action = action; this.interval = Math.max(0, interval); }
  private paint() { this.lastPaint = performance.now(); this.action(); }
  request(urgent = false) {
    if (this.closed || this.pending) return;
    if (this.timer) {
      if (!urgent) return;
      clearTimeout(this.timer); this.timer = undefined;
    }
    const delay = this.interval - (performance.now() - this.lastPaint);
    if (!urgent && delay > 0) {
      this.timer = setTimeout(() => { this.timer = undefined; if (!this.closed) this.paint(); }, delay);
    } else this.pending = setImmediate(() => { this.pending = undefined; if (!this.closed) this.paint(); });
  }
  flush() {
    if ((!this.pending && !this.timer) || this.closed) return;
    clearImmediate(this.pending); clearTimeout(this.timer); this.pending = undefined; this.timer = undefined; this.paint();
  }
  dispose() { this.closed = true; clearImmediate(this.pending); clearTimeout(this.timer); this.pending = undefined; this.timer = undefined; }
}

interface Glyph {text: string; width: number; style: string}

/** Only SGR styles emitted by our renderer are eligible for a cell patch. */
function styledGlyphs(line: string, canvas: string): Glyph[] | undefined {
  if (canvas.replace(/\x1b\[[0-9;]*m/g, '')) return undefined;
  const styles = new Map<string, string>(), glyphs: Glyph[] = [];
  let style = '';
  for (const token of (canvas + line).match(/\x1b\[[0-9;]*m|[^]/gu) || []) {
    if (token.startsWith('\x1b[')) {
      const codes = token.slice(2, -1).split(';').map(Number);
      for (let index = 0; index < codes.length; index++) {
        const code = codes[index]!;
        if (code === 0) styles.clear();
        else if (code === 1) styles.set('bold', '1');
        else if (code === 22) styles.delete('bold');
        else if (code === 39 || code === 49) styles.delete(code === 39 ? 'fg' : 'bg');
        else if (code >= 30 && code <= 37 || code >= 90 && code <= 97) styles.set('fg', String(code));
        else if (code >= 40 && code <= 47 || code >= 100 && code <= 107) styles.set('bg', String(code));
        else if (code === 38 || code === 48) {
          const mode = codes[index + 1], count = mode === 2 ? 5 : mode === 5 ? 3 : 0;
          if (!count || index + count > codes.length) return undefined;
          if (codes.slice(index + 2, index + count).some(value => value > 255)) return undefined;
          styles.set(code === 38 ? 'fg' : 'bg', codes.slice(index, index + count).join(';')); index += count - 1;
        } else return undefined;
      }
      style = [styles.get('bold'), styles.get('fg'), styles.get('bg')].filter(Boolean).join(';');
    } else {
      const cells = charWidth(token);
      // Grapheme clusters and unknown controls retain whole-row painting.
      const point = token.codePointAt(0)!;
      if (!cells || point < 32 || point >= 127 && point < 160 || point >= 0x10000 || token === '\u200d') return undefined;
      glyphs.push({text: token, width: cells, style});
    }
  }
  return glyphs;
}

function cellPatch(before: string, after: string, row: number, canvas: string): string | undefined {
  const previous = styledGlyphs(before, canvas), next = styledGlyphs(after, canvas);
  if (!previous || !next || previous.reduce((sum, glyph) => sum + glyph.width, 0) !== next.reduce((sum, glyph) => sum + glyph.width, 0)) return undefined;
  const same = (a: Glyph, b: Glyph) => a.text === b.text && a.width === b.width && a.style === b.style;
  let start = 0, column = 1, end = next.length, previousEnd = previous.length;
  while (start < end && start < previousEnd && same(previous[start]!, next[start]!)) column += next[start++]!.width;
  while (end > start && previousEnd > start && same(previous[previousEnd - 1]!, next[end - 1]!)) { end--; previousEnd--; }
  if (start === end) return '';
  let output = `${canvas}\x1b[${row};${column}H`, style: string | undefined;
  for (const glyph of next.slice(start, end)) {
    if (glyph.style !== style) {
      if (canvas || glyph.style || style) output += `\x1b[0m${glyph.style ? `\x1b[${glyph.style}m` : ''}`;
      style = glyph.style;
    }
    output += glyph.text;
  }
  return output + canvas;
}

/** Patch changed cells where safe; erase/full-paint rows for resize and complex Unicode. */
export class TerminalFrame {
  private lines: readonly string[] = [];
  private columns = 0;
  private rows = 0;
  private canvas = '';
  reset() { this.lines = []; this.columns = 0; this.rows = 0; this.canvas = ''; }
  paint(lines: readonly string[], columns: number, rows: number, canvas: string): string {
    let output = '';
    if (!this.lines.length || columns !== this.columns || rows !== this.rows || canvas !== this.canvas) {
      output = canvas + '\x1b[H' + lines.map(line => line + canvas + '\x1b[K').join('\r\n') + canvas + '\x1b[J';
    } else {
      for (let index = 0; index < lines.length; index++) {
        if (lines[index] === this.lines[index]) continue;
        const whole = `${canvas}\x1b[${index + 1};1H${lines[index]}${canvas}\x1b[K`;
        const patch = this.lines[index] === undefined ? undefined : cellPatch(this.lines[index]!, lines[index]!, index + 1, canvas);
        output += patch !== undefined && Buffer.byteLength(patch) < Buffer.byteLength(whole) ? patch : whole;
      }
      if (lines.length < this.lines.length) output += `${canvas}\x1b[${lines.length + 1};1H\x1b[J`;
    }
    this.lines = lines.slice(); this.columns = columns; this.rows = rows; this.canvas = canvas;
    return output;
  }
}

// Small ANSI renderer: no runtime dependency, with control-character sanitization.
const ansi = /\x1b\[[0-?]*[ -/]*[@-~]/g;
export const plain = (text: string): string => text.replace(ansi, '').replace(/[\x00-\x1f\x7f-\x9f]/g, '');
export const safe = (text: string): string => text.replace(/[\x00-\x1f\x7f-\x9f]/g, '');
const colored = !process.argv.includes('--no-color') && (process.argv.includes('--color') || (process.env.FORCE_COLOR !== undefined && process.env.FORCE_COLOR !== '0') || !('NO_COLOR' in process.env));
const rgb: Record<number, number[]> = {22: [16, 47, 39], 24: [24, 59, 84], 52: [56, 25, 37], 81: [85, 217, 246], 111: [132, 180, 255], 121: [102, 225, 175],
  147: [180, 162, 247], 210: [255, 127, 151], 222: [255, 207, 118], 234: [10, 16, 29], 235: [16, 25, 42],
  231: [245, 249, 255], 236: [22, 34, 54], 238: [35, 49, 73], 240: [47, 64, 91], 243: [93, 111, 143], 245: [134, 153, 185], 253: [219, 230, 247]};
const fg = (n: number) => colored ? rgb[n] ? `\x1b[38;2;${rgb[n].join(';')}m` : `\x1b[38;5;${n}m` : '';
const bg = (n: number) => colored ? rgb[n] ? `\x1b[48;2;${rgb[n].join(';')}m` : `\x1b[48;5;${n}m` : '';
export const canvas = colored ? `\x1b[0m${bg(234)}${fg(253)}` : '';
const tint = (n: number, s: string) => `${fg(n)}${s}${fg(253)}`;
export const color = {
  blue: (s: string) => tint(111, s),
  cyan: (s: string) => tint(81, s),
  violet: (s: string) => tint(147, s),
  green: (s: string) => tint(121, s),
  yellow: (s: string) => tint(222, s),
  red: (s: string) => tint(210, s),
  muted: (s: string) => tint(245, s),
  dim: (s: string) => tint(243, s),
  edge: (s: string) => tint(240, s),
  bold: (s: string) => colored ? `\x1b[1m${s}\x1b[22m` : s,
  selected: (s: string) => colored ? `${bg(24)}${fg(231)}${plain(s)}\x1b[49m${fg(253)}` : s,
};

export function surface(text: string, background = 235): string {
  if (!colored) return plain(text);
  const prefix = bg(background) + fg(253);
  return prefix + text.replaceAll('\x1b[0m', prefix).replaceAll('\x1b[49m', bg(background)) + canvas;
}
export function keycap(key: string, text = ''): string {
  return `${surface(` ${key} `, 238)}${text ? ` ${color.muted(text)}` : ''}`;
}
export function align(left: string, right: string, size: number): string {
  if (size <= 0) return '';
  const rightSize = Math.min(size - 1, width(right));
  return fit(left, size - rightSize - 1) + ' ' + fit(right, rightSize);
}
export function joinColumns(columns: string[][], gap = ' '): string[] {
  return Array.from({length: Math.max(0, ...columns.map(c => c.length))}, (_, i) => columns.map(c => c[i] || ' '.repeat(width(c[0] || ''))).join(gap));
}

function charWidth(char: string): number {
  if (/\p{Mark}/u.test(char)) return 0;
  const c = char.codePointAt(0)!;
  return c >= 0x1100 && (c <= 0x115f || c === 0x2329 || c === 0x232a || (c >= 0x2e80 && c <= 0xa4cf) ||
    (c >= 0xac00 && c <= 0xd7a3) || (c >= 0xf900 && c <= 0xfaff) || (c >= 0xfe10 && c <= 0xfe6f) ||
    (c >= 0xff00 && c <= 0xff60) || c >= 0x1f300) ? 2 : 1;
}

export const width = (text: string): number => [...plain(text)].reduce((n, ch) => n + charWidth(ch), 0);
export function fit(text: string, size: number): string {
  size = Math.max(0, size);
  if (width(text) <= size) return text + ' '.repeat(size - width(text));
  let result = '', used = 0;
  // Preserve SGR sequences while clipping by display columns.
  for (const token of text.match(/\x1b\[[0-9;]*m|[^]/gu) || []) {
    if (token.startsWith('\x1b')) { result += token; continue; }
    const w = charWidth(token);
    if (used + w > Math.max(0, size - 1)) break;
    result += token; used += w;
  }
  return result + (size ? '…' : '') + (colored ? '\x1b[0m' : '') + ' '.repeat(Math.max(0, size - used - 1));
}

export function panel(title: string, lines: string[], size: number, height: number, active = false): string[] {
  const border = active ? color.cyan : color.edge;
  const inner = size - 4;
  const heading = color.bold((active ? color.cyan : color.muted)(safe(title)));
  return [border(`┌${'─'.repeat(Math.max(0, size - 2))}┐`),
    `${border('│')}${surface(` ${fit(heading, inner)} `, 236)}${border('│')}`,
    ...Array.from({length: Math.max(0, height - 3)}, (_, i) => `${border('│')}${surface(` ${fit(lines[i] || '', inner)} `)}${border('│')}`),
    border(`└${'─'.repeat(Math.max(0, size - 2))}┘`)];
}

/** Same-width sections share a full divider rather than disconnected boxes. */
export function stackPanels(sections: string[][], active = false): string[] {
  const output: string[] = [];
  for (const section of sections) {
    if (!output.length) { output.push(...section); continue; }
    const size = width(section[0] || '');
    output[output.length - 1] = (active ? color.cyan : color.edge)(`├${'─'.repeat(Math.max(0, size - 2))}┤`);
    output.push(...section.slice(1));
  }
  return output;
}

export function viewport<T>(items: T[], cursor: number, count: number): {item: T; index: number}[] {
  const start = Math.max(0, Math.min(cursor - Math.floor(count / 2), items.length - count));
  return items.slice(start, start + count).map((item, i) => ({item, index: start + i}));
}

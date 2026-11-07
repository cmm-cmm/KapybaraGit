// Records what the TypeScript renderer produces for a corpus of inputs, so the Rust port can be
// checked cell for cell (crates/kapygit-tui/tests/golden/*.json). Runs without colors.
// Usage: node scripts/render-golden.ts --no-color
import {writeFile} from 'node:fs/promises';
import * as screen from '../src/screen.ts';

if (!process.argv.includes('--no-color')) throw new Error('Run with --no-color');
type Case = {fn: string; args: unknown[]; out: unknown};
const cases: Case[] = [];
const record = (fn: string, args: unknown[], out: unknown) => cases.push({fn, args, out});
const texts = ['', 'a', 'abcdef', 'Tiếng Việt có dấu', '漢字漢字漢字', 'e\u0301 combining', 'emoji 🎉 ok', 'tab\tand\nnewline', 'repo with spaces', '→ ✓ ● ○ ◆ ↳ › …'];
for (const text of texts) {
  record('width', [text], screen.width(text));
  for (const size of [0, 1, 2, 3, 5, 8, 12, 30]) record('fit', [text, size], screen.fit(text, size));
  for (const size of [1, 4, 9]) record('wrapText', [text, size, 3], screen.wrapText(text, size, 3));
  record('safe', [text], screen.safe(text));
}
for (const [left, right] of [['left', 'right'], ['Kapybara Git v1.0.9', '↳ dev ● LOCAL'], ['', 'x'], ['long left side text here', 'r']]) for (const size of [0, 1, 6, 12, 40]) record('align', [left, right, size], screen.align(left!, right!, size));
for (const [value, size, home] of [['/home/me/projects/api', 40, '/home/me'], ['/very/long/path/to/the/repository-name', 22, ''], ['C:\\Users\\me\\Documents\\work\\repo', 20, 'C:\\Users\\me'], ['/a/b', 3, ''], ['/tmp/kapygit tui-abc/repo with spaces', 30, '/home/u']] as const) record('shortPath', [value, size, home], screen.shortPath(value, size, home));
for (const [title, lines, size, height, active] of [['REPOSITORIES', ['› ● api', '  web'], 30, 6, true], ['T', ['x'], 8, 4, false], ['LONG TITLE THAT IS CUT', ['a very long line that will be clipped'], 16, 5, false]] as const) record('panel', [title, lines, size, height, active], screen.panel(title, [...lines], size, height, active));
record('stackPanels', [[screen.panel('A', ['1'], 10, 4), screen.panel('B', ['2'], 10, 4)], false], screen.stackPanels([screen.panel('A', ['1'], 10, 4), screen.panel('B', ['2'], 10, 4)]));
for (const [size, fraction, minimum] of [[110, 0.3, 24], [74, 0.34, 20], [200, 0.25, 30]] as const) record('panelWidth', [size, fraction, minimum], screen.panelWidth(size, fraction, minimum));
record('joinColumns', [[['ab', 'cd'], ['x']], ' '], screen.joinColumns([['ab', 'cd'], ['x']], ' '));
await writeFile(new URL('../crates/kapygit-tui/tests/golden/screen.json', import.meta.url), JSON.stringify(cases, null, 1) + '\n');
console.log(`${cases.length} screen cases`);

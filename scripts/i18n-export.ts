// i18n/en.json is the canonical English catalog shared by the TypeScript and Rust versions.
// This merges the TypeScript entries into it and keeps keys used only by the Rust code.
// Usage: node scripts/i18n-export.ts [--check]
import {readFile, writeFile} from 'node:fs/promises';
import {en} from '../src/i18n-en.ts';

const file = new URL('../i18n/en.json', import.meta.url);
const current = await readFile(file, 'utf8').catch(() => '');
const existing: Record<string, string> = current ? JSON.parse(current) : {};
const merged = {...existing, ...en};
const text = JSON.stringify(Object.fromEntries(Object.entries(merged).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)), null, 1) + '\n';
if (process.argv.includes('--check')) {
  if (current !== text) { console.error('i18n/en.json is stale: run node scripts/i18n-export.ts'); process.exit(1); }
} else await writeFile(file, text);

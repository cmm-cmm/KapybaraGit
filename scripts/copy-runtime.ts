import {copyFile} from 'node:fs/promises';
await copyFile(new URL('../src/rebase-editor.cjs', import.meta.url), new URL('../dist/rebase-editor.cjs', import.meta.url));

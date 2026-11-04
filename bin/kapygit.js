#!/usr/bin/env node
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {existsSync} from 'node:fs';

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const installed = root.split(/[\\/]/).includes('node_modules') || !existsSync(path.join(root, 'src/cli.ts'));
await import(pathToFileURL(path.join(root, installed ? 'dist/cli.js' : 'src/cli.ts')).href);

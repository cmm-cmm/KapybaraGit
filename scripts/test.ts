// Runs every test file in one process with the isolation flag this Node version understands.
import {spawnSync} from 'node:child_process';
import {readdirSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {isolationFlags} from './test-flags.ts';

const root = fileURLToPath(new URL('..', import.meta.url));
const isolation = isolationFlags();
const args = process.argv.slice(2);
const files = args.filter(arg => !arg.startsWith('-'));
const options = args.filter(arg => arg.startsWith('-'));
const tests = files.length ? files : readdirSync(path.join(root, 'test')).filter(name => name.endsWith('.test.ts')).sort().map(name => path.join('test', name));
const result = spawnSync(process.execPath, ['--test', ...isolation, ...options, ...tests], {cwd: root, stdio: 'inherit'});
process.exit(result.status ?? 1);

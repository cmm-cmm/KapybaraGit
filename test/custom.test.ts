import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {customRead, validateCustomCommands} from '../src/custom-commands.ts';
import {git} from '../src/git.ts';
import {pullRequestUrl} from '../src/external-tools.ts';

test('custom commands restrict executables, output/mutation flags and preserve literal argv values', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'kapygit-custom-')); t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5}));
  await git(root, ['init', '--initial-branch=dev']); await git(root, ['config', 'user.name', 'Custom']); await git(root, ['config', 'user.email', 'custom@example.test']);
  await git(root, ['-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-m', 'First']);
  const make = (args: string[]) => ({name: 'Read', executable: 'git', args, contexts: ['workspace']});
  for (const args of [['push', 'origin', 'main'], ['reset', '--hard'], ['diff', '--output=secret'], ['show', '--ext-diff'], ['branch', '-D', 'main'], ['-c', 'alias.x=!bad', 'x'], ['status', '--porcelain', ';bad']]) assert.throws(() => validateCustomCommands([make(args)]));
  assert.throws(() => validateCustomCommands([{...make(['status']), executable: 'cmd.exe'}]));
  const [command] = validateCustomCommands([make(['log', '--oneline', '--max-count=5', '{sha}'])]);
  const result = await customRead(root, command!, {sha: await git(root, ['rev-parse', 'HEAD']), branch: 'refs/heads/dev', path: ''}); assert(result.includes('First'));
  await writeFile(path.join(root, 'odd;name.txt'), 'data');
  const [status] = validateCustomCommands([make(['status', '--short'])]);
  assert((await customRead(root, status!, {sha: 'HEAD', branch: '', path: ''})).includes('odd;name.txt'));
  await git(root, ['remote', 'add', 'origin', 'git@github.com:org/repo.git']);
  assert.equal(await pullRequestUrl(root, 'feature/a'), 'https://github.com/org/repo/compare/feature%2Fa?expand=1');
});

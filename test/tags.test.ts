import {test} from 'node:test';
import type {TestContext} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {git} from '../src/git.ts';
import {readGraph} from '../src/git-graph.ts';
import {createTag, deleteTag, pushTag, readTagRemotes} from '../src/git-tags.ts';
import {WorkerPool} from '../src/pool.ts';

async function fixture(t: TestContext) {
  const root = await mkdtemp(path.join(tmpdir(), 'kapybara-tags-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  await git(root, ['init', '--initial-branch=dev']);
  for (const [key, value] of [['user.name', 'Tag Tester'], ['user.email', 'tag@example.test'], ['commit.gpgsign', 'false'], ['tag.gpgsign', 'false']]) await git(root, ['config', key!, value!]);
  await git(root, ['commit', '--allow-empty', '-m', 'Base']);
  const base = await git(root, ['rev-parse', 'HEAD']);
  await git(root, ['branch', 'main']); await git(root, ['branch', 'master']);
  const remote = path.join(root, 'remote.git');
  await git(root, ['init', '--bare', '--initial-branch=dev', remote]);
  await git(root, ['remote', 'add', 'origin', remote]);
  await git(root, ['push', '--all', 'origin']);
  await writeFile(path.join(root, 'file.txt'), 'committed\n');
  await git(root, ['add', 'file.txt']); await git(root, ['commit', '-m', 'New commit']);
  const head = await git(root, ['rev-parse', 'HEAD']);
  await writeFile(path.join(root, 'file.txt'), 'dirty content\n');
  return {root, remote, base, head};
}

test('tags target the selected commit and preserve HEAD, protected branches and dirty files', async t => {
  const {root, base, head} = await fixture(t);
  await git(root, ['config', 'tag.gpgsign', 'true']);
  await createTag(root, 'release/phiên-bản', base);
  await createTag(root, 'v1.0.0', head, 'Release notes\n\nDetails.');
  const tags = (await readGraph(root)).tags!;
  const light = tags.find(tag => tag.name === 'release/phiên-bản')!;
  const annotated = tags.find(tag => tag.name === 'v1.0.0')!;
  assert.equal(light.kind, 'lightweight'); assert.equal(light.sha, base); assert.equal(light.objectSha, base);
  assert.equal(annotated.kind, 'annotated'); assert.equal(annotated.sha, head); assert.notEqual(annotated.objectSha, head);
  assert.equal(annotated.subject, 'Release notes'); assert.equal(annotated.tagger, 'Tag Tester');
  await assert.rejects(createTag(root, 'v1.0.0', base));
  assert.equal(await git(root, ['rev-parse', 'refs/tags/v1.0.0']), annotated.objectSha);
  await deleteTag(root, annotated); await deleteTag(root, light);
  assert.deepEqual((await readGraph(root)).tags, []);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  assert.equal(await git(root, ['branch', '--show-current']), 'dev');
  for (const name of ['main', 'master']) assert.equal(await git(root, ['rev-parse', `refs/heads/${name}`]), base);
  assert.equal(await readFile(path.join(root, 'file.txt'), 'utf8'), 'dirty content\n');
});

test('invalid or stale tag selections cannot create, delete or push another reference', async t => {
  const {root, base, head, remote} = await fixture(t);
  for (const name of ['', '-f', 'bad name', '../main', 'v..1', 'refs/../heads/main', ' padded ']) await assert.rejects(createTag(root, name, base));
  await assert.rejects(createTag(root, 'bad-sha', '--all'), /SHA/);
  const blob = await git(root, ['hash-object', 'file.txt']);
  await git(root, ['hash-object', '-w', 'file.txt']);
  await assert.rejects(createTag(root, 'blob', blob), /commit/);
  await createTag(root, 'v1', base);
  const old = (await readGraph(root)).tags![0]!;
  await git(root, ['tag', '-f', 'v1', head]);
  await assert.rejects(deleteTag(root, old), /đã thay đổi/);
  await assert.rejects(pushTag(root, old, 'origin'), /đã thay đổi/);
  await assert.rejects(git(remote, ['rev-parse', '--verify', 'refs/tags/v1']));
  const latest = (await readGraph(root)).tags![0]!;
  await assert.rejects(deleteTag(root, {...latest, name: '../heads/main'}));
  await assert.rejects(deleteTag(root, {...latest, objectSha: '--all'}));
  await git(root, ['symbolic-ref', 'refs/tags/symbolic', 'refs/heads/main']);
  await assert.rejects(deleteTag(root, {name: 'symbolic', objectSha: base}), /đã thay đổi/);
  assert.equal(await git(root, ['rev-parse', 'refs/heads/main']), base);
  await deleteTag(root, latest);
  await assert.rejects(deleteTag(root, latest), /đã thay đổi/);
});

test('pushing sends exactly one tag despite mirror, followTags and branch push configuration', async t => {
  const {root, remote, base, head} = await fixture(t);
  await createTag(root, 'v1.0.0', head, 'Release');
  await createTag(root, 'other-annotated', base, 'Do not push');
  await createTag(root, 'other-lightweight', head);
  await git(root, ['branch', '-f', 'main', head]); await git(root, ['branch', '-f', 'master', head]);
  await git(root, ['config', 'remote.origin.mirror', 'true']);
  await git(root, ['config', 'remote.origin.push', '+refs/heads/*:refs/heads/*']);
  await git(root, ['config', 'push.followTags', 'true']);
  await git(root, ['config', 'push.default', 'matching']);
  const tag = (await readGraph(root)).tags!.find(tag => tag.name === 'v1.0.0')!;
  await pushTag(root, tag, 'origin');
  await pushTag(root, tag, 'origin'); // Already up to date is successful.
  assert.equal(await git(remote, ['rev-parse', 'refs/tags/v1.0.0']), tag.objectSha);
  assert.equal(await git(remote, ['tag', '--list']), 'v1.0.0');
  for (const name of ['dev', 'main', 'master']) assert.equal(await git(remote, ['rev-parse', `refs/heads/${name}`]), base);
  assert.equal(await git(remote, ['for-each-ref', '--format=%(refname)', 'refs/remotes/']), '');
  await deleteTag(root, tag);
  assert.equal(await git(remote, ['rev-parse', 'refs/tags/v1.0.0']), tag.objectSha);
  assert.equal(await git(root, ['rev-parse', 'HEAD']), head);
  assert.equal(await readFile(path.join(root, 'file.txt'), 'utf8'), 'dirty content\n');
});

test('push uses configured remotes and rejects remote tag conflicts without overwriting them', async t => {
  const {root, remote, base, head} = await fixture(t);
  await createTag(root, 'v1', head);
  await git(remote, ['update-ref', 'refs/tags/v1', base]);
  const tag = (await readGraph(root)).tags![0]!;
  const remotes = await readTagRemotes(root);
  assert.equal(remotes[0]?.name, 'origin');
  assert.deepEqual(remotes[0]?.urls.map(url => path.normalize(url)), [path.normalize(remote)]);
  await assert.rejects(pushTag(root, tag, 'missing'), /Remote/);
  await assert.rejects(pushTag(root, tag, 'origin'), /already exists|rejected/);
  assert.equal(await git(remote, ['rev-parse', 'refs/tags/v1']), base);
  await git(root, ['remote', 'set-url', '--push', 'origin', path.join(root, 'offline.git')]);
  assert((await readTagRemotes(root))[0]!.urls[0]!.includes('offline.git'));
  await assert.rejects(pushTag(root, tag, 'origin'), /repository|access/);
});

test('workers queue tag mutations and graph refreshes for the same repo and record each result', async t => {
  const {root, remote, head} = await fixture(t);
  const messages: string[] = [];
  const pool = new WorkerPool({size: 2, onLog: text => messages.push(text)});
  t.after(() => pool.close());
  const create = pool.submit('tagCreate', {root, name: 'worker-tag', sha: head, message: 'Worker release'});
  const graph = pool.submit('graph', {root});
  await create.promise;
  const tag = (await graph.promise).tags!.find(tag => tag.name === 'worker-tag')!;
  assert(tag); assert.equal(tag.kind, 'annotated');
  assert.equal((await pool.submit('tagRemotes', {root}).promise)[0]?.name, 'origin');
  await pool.submit('tagPush', {root, tag, remote: 'origin'}).promise;
  const remove = pool.submit('tagDelete', {root, tag});
  const refreshed = pool.submit('graph', {root});
  await remove.promise;
  assert.deepEqual((await refreshed.promise).tags, []);
  assert.equal(await git(remote, ['rev-parse', 'refs/tags/worker-tag']), tag.objectSha);
  assert(messages.some(message => message.includes('Đã tạo tag')));
  assert(messages.some(message => message.includes('Đã push tag')));
  assert(messages.some(message => message.includes('Đã xóa tag local')));
  await assert.rejects(pool.submit('tagDelete', {root, tag}).promise, /đã thay đổi/);
  assert.equal(pool.jobs.at(-1)?.status, 'failed');
});

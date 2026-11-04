import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtemp, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import path from 'node:path';
import {Journal} from '../src/journal.ts';
import {LogBrowser} from '../src/log-view.ts';

test('log browser reads previous sessions and combines repo, level, session and search filters', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-log-view-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const file = path.join(root, 'activity.jsonl');
  const previous = new Journal(file);
  previous.append('merge cũ thất bại', {repo: '/repos/removed', level: 'error', action: 'merge'});
  previous.append('sync API hoàn tất', {repo: '/repos/api', level: 'success', action: 'sync'});
  await previous.flush();
  const current = new Journal(file); await current.load();
  current.append('fetch API thất bại', {repo: '/repos/api', level: 'error', action: 'fetch'});
  current.append('Worker đã khởi động', {action: 'worker.start'});
  await current.flush();

  const view = new LogBrowser(current);
  view.open(); assert.equal(view.entries.length, 4);
  view.cycleRepo(['/repos/api']); assert.equal(view.entries.length, 2);
  view.cycleLevel(); assert.equal(view.entries.length, 1);
  assert.equal(view.selected?.message, 'fetch API thất bại');
  view.search('FETCH'); assert.equal(view.entries.length, 1);
  view.toggleSession(); assert.equal(view.entries.length, 1);
  view.search('sync'); assert.equal(view.entries.length, 0);
  view.resetFilters(); assert.equal(view.entries.length, 4);
  view.cycleRepo(['/repos/api']); view.cycleRepo(['/repos/api']);
  assert.equal(view.filter.repo, '/repos/removed');
  assert.equal(view.selected?.session, previous.session);
  view.toggleSession(); assert.equal(view.entries.length, 0);
});

test('reading older log entries freezes the list until live mode resumes', async t => {
  const root = await mkdtemp(path.join(tmpdir(), 'fleet-log-live-'));
  t.after(() => rm(root, {recursive: true, force: true, maxRetries: 5, retryDelay: 100}));
  const journal = new Journal(path.join(root, 'activity.jsonl'));
  journal.append('one'); journal.append('two'); journal.append('three');
  const view = new LogBrowser(journal); view.open();
  assert.equal(view.selected?.message, 'three');
  view.move(1); assert.equal(view.selected?.message, 'two'); assert.equal(view.live, false);
  journal.append('four');
  assert.equal(view.entries.length, 3); assert.equal(view.selected?.message, 'two');
  view.jump(true); assert.equal(view.selected?.message, 'one');
  view.toggleLive(); assert.equal(view.live, true); assert.equal(view.selected?.message, 'four');
  view.search('no matches'); view.move(10); assert.equal(view.selected, undefined);
  view.resetFilters(); assert.equal(view.entries.length, 4);
  await journal.flush();
});

import {parentPort} from 'node:worker_threads';
import {abortMerge, assertClean, assertMergeTarget, checkConnection, executePlans, fetchRemotes, planMerge, synchronize} from './git.ts';
import {readCommit, readFileDiff, readGraph} from './git-graph.ts';
import {inheritGlobalIdentity, readIdentity, writeIdentity} from './git-identity.ts';
import type {Request, WorkerEvent} from './work.ts';
import type {RepoInfo} from './store.ts';
import type {LogContext} from './journal.ts';

if (!parentPort) throw new Error('Chạy worker qua Kapybara Git.');
const send = (event: WorkerEvent) => parentPort!.postMessage(event);
const log = (message: string, context: LogContext) => send({type: 'log', message, context});
const metadata = (repo: string, patch: Partial<RepoInfo>) => send({type: 'metadata', repo, patch});
setInterval(() => send({type: 'heartbeat'}), 1000).unref();

async function sync(root: string) {
  await synchronize(root, message => log(message, {repo: root, action: 'sync'}));
  metadata(root, {lastSyncAt: new Date().toISOString()});
  log('Đồng bộ hoàn tất', {repo: root, action: 'sync.complete', level: 'success'});
}
async function execute(request: Request): Promise<unknown> {
  switch (request.kind) {
    case 'check': {
      const results: Record<string, Awaited<ReturnType<typeof checkConnection>>> = {};
      for (const root of request.payload.roots) {
        const connection = await checkConnection(root); results[root] = connection;
        metadata(root, {connection});
        log(connection.remotes.length ? connection.remotes.map(r => `${r.name}: ${r.online ? 'online' : 'offline'} (${r.latencyMs}ms)${r.error ? ` · ${r.error}` : ''}`).join(' | ') : 'Repo local, chưa cấu hình remote',
          {repo: root, action: 'connection', level: connection.remotes.some(r => !r.online) ? 'error' : 'success'});
      }
      return results;
    }
    case 'fetch':
      for (const root of request.payload.roots) {
        await fetchRemotes(root, message => log(message, {repo: root, action: 'fetch'}));
        log('Fetch hoàn tất', {repo: root, action: 'fetch.complete', level: 'success'});
      }
      return;
    case 'sync':
      for (const root of request.payload.roots) await assertClean(root);
      for (const root of request.payload.roots) await sync(root);
      return;
    case 'prepare': {
      const {roots, target, targets, protectedBranches, selected, known} = request.payload;
      for (const root of roots) assertMergeTarget(targets?.[root] || target, protectedBranches);
      for (const root of roots) await assertClean(root);
      for (const root of roots) await sync(root);
      const plans = [];
      for (const root of roots) {
        // Remote-only branches imported during sync are automatically selected.
        const chosen = selected[root] ? new Set(selected[root]) : undefined;
        const all = await planMerge(root, targets?.[root] || target, undefined, protectedBranches);
        if (chosen && known[root]) for (const source of all.sources) if (!known[root]!.includes(source.name)) chosen.add(source.name);
        const plan = chosen ? {...all, sources: all.sources.filter(s => chosen.has(s.name))} : all;
        if (plan.sources.length) plans.push(plan);
      }
      return plans;
    }
    case 'merge':
      await executePlans(request.payload.plans, (message, repo) => log(message, {repo, action: 'merge'}), async plan => {
        metadata(plan.path, {lastMergeAt: new Date().toISOString()});
        log(`Merge hoàn tất → ${plan.target}`, {repo: plan.path, action: 'merge.complete', level: 'success'});
      }, request.payload.protectedBranches);
      return;
    case 'graph': return readGraph(request.payload.root, request.payload.ref, request.payload.limit);
    case 'commit': return readCommit(request.payload.root, request.payload.sha);
    case 'diff': return readFileDiff(request.payload.root, request.payload.sha, request.payload.file);
    case 'identity': return readIdentity(request.payload.root);
    case 'configSet': {
      const {scope, key, value, root} = request.payload;
      const result = await writeIdentity(scope, key, value, root);
      log(`Đã ghi ${key} vào cấu hình Git ${scope}`, {repo: scope === 'local' ? root : undefined, action: 'git.config', level: 'success'});
      return result;
    }
    case 'configInherit': {
      const result = await inheritGlobalIdentity(request.payload.root);
      log('Đã bỏ khóa user.name/user.email trực tiếp trong cấu hình local', {repo: request.payload.root, action: 'git.config.inherit', level: 'success'});
      return result;
    }
    case 'abort':
      await abortMerge(request.payload.root);
      log('Đã hủy merge đang chờ', {repo: request.payload.root, action: 'merge.abort', level: 'success'});
      return;
  }
}

parentPort.on('message', async ({id, request}: {id: string; request: Request}) => {
  try { send({type: 'result', id, result: await execute(request)}); }
  catch (error) { send({type: 'result', id, error: error instanceof Error ? error.message : String(error)}); }
});
send({type: 'heartbeat'});

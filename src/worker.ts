import {parentPort, workerData} from 'node:worker_threads';
import {abortMerge, assertClean, assertMergeTarget, checkConnection, executePlans, fetchRemotes, gitMetrics, planMerge, status, synchronize} from './git.ts';
import {readCommit, readFileDiff, readGraph} from './git-graph.ts';
import {createTag, deleteTag, pushTag, readTagRemotes} from './git-tags.ts';
import {createBranch, deleteBranch, renameBranch} from './git-branches.ts';
import {executeBranchTransfer, prepareBranchTransfer} from './git-branch-transfer.ts';
import {compareRefs, comparisonDiff, inspect, inspectDiff, worktreeInfo} from './git-inspect.ts';
import {diffHunks, executeOperation, prepareOperation} from './git-operations.ts';
import {customRead} from './custom-commands.ts';
import {inheritGlobalIdentity, readIdentity, writeIdentity} from './git-identity.ts';
import type {Request, WorkerEvent} from './work.ts';
import type {RepoInfo} from './store.ts';
import type {LogContext} from './journal.ts';
import {parseLanguage, setLanguage, t} from './i18n.ts';

if (!parentPort) throw new Error(t('Chạy worker qua Kapybara Git.'));
const send = (event: WorkerEvent) => parentPort!.postMessage(event);
const log = (message: string, context: LogContext) => send({type: 'log', message, context});
const metadata = (repo: string, patch: Partial<RepoInfo>) => send({type: 'metadata', repo, patch});
setInterval(() => send({type: 'heartbeat'}), 1000).unref();

async function sync(root: string, importRemoteBranches?: boolean) {
  await synchronize(root, message => log(message, {repo: root, action: 'sync'}), {importRemoteBranches});
  metadata(root, {lastSyncAt: new Date().toISOString()});
  log(t('Đồng bộ hoàn tất'), {repo: root, action: 'sync.complete', level: 'success'});
}
async function execute(request: Request): Promise<unknown> {
  switch (request.kind) {
    case 'branchTransferPlan': return prepareBranchTransfer(request.payload.root, request.payload.request, request.payload.protectedBranches);
    case 'branchTransferApply': {
      const {root, plan, protectedBranches} = request.payload;
      if (root !== plan.root) throw new Error(t('Preview không thuộc repo đang khóa.'));
      await executeBranchTransfer(plan, protectedBranches);
      log(t`Hoàn tất ${plan.request.kind} · ${plan.request.branch.name} ↔ ${plan.remote}`, {repo: root, action: `branch.${plan.request.kind}`, level: 'success'});
      return;
    }
    case 'status': return status(request.payload.root);
    case 'clean': return assertClean(request.payload.root);
    case 'customRead': return customRead(request.payload.root, request.payload.command, request.payload.values);
    case 'check': {
      const results: Record<string, Awaited<ReturnType<typeof checkConnection>>> = {};
      for (const root of request.payload.roots) {
        const connection = await checkConnection(root); results[root] = connection;
        metadata(root, {connection});
        log(connection.remotes.length ? connection.remotes.map(r => `${r.name}: ${r.online ? 'online' : 'offline'} (${r.latencyMs}ms)${r.error ? ` · ${r.error}` : ''}`).join(' | ') : t('Repo local, chưa cấu hình remote'),
          {repo: root, action: 'connection', level: connection.remotes.some(r => !r.online) ? 'error' : 'success'});
      }
      return results;
    }
    case 'fetch':
      for (const root of request.payload.roots) {
        await fetchRemotes(root, message => log(message, {repo: root, action: 'fetch'}));
        log(t('Fetch hoàn tất'), {repo: root, action: 'fetch.complete', level: 'success'});
      }
      return;
    case 'sync':
      for (const root of request.payload.roots) await assertClean(root);
      for (const root of request.payload.roots) await sync(root, request.payload.importRemoteBranches);
      return;
    case 'prepare': {
      const {roots, target, targets, protectedBranches, selected, known, autoSelectNewBranches, importRemoteBranches} = request.payload;
      for (const root of roots) assertMergeTarget(targets?.[root] || target, protectedBranches);
      for (const root of roots) await assertClean(root);
      for (const root of roots) await sync(root, importRemoteBranches);
      const plans = [];
      for (const root of roots) {
        const chosen = selected[root] ? new Set(selected[root]) : undefined;
        const all = await planMerge(root, targets?.[root] || target, undefined, protectedBranches);
        if (chosen && known[root]) {
          const upstreams = new Map((await status(root)).branches.map(b => [b.name, b.upstream]));
          for (const source of all.sources) {
            if (known[root]!.includes(source.name)) continue;
            // Unseen branches tracking a remote branch were normally just imported by this sync (someone
            // else's work): they join the merge only when explicitly enabled. Local-only branches still do.
            if (!upstreams.get(source.name) || autoSelectNewBranches === true) chosen.add(source.name);
          }
        }
        const plan = chosen ? {...all, sources: all.sources.filter(s => chosen.has(s.name))} : all;
        if (plan.sources.length) plans.push(plan);
      }
      return plans;
    }
    case 'merge':
      await executePlans(request.payload.plans, (message, repo) => log(message, {repo, action: 'merge'}), async plan => {
        metadata(plan.path, {lastMergeAt: new Date().toISOString()});
        log(t`Merge hoàn tất → ${plan.target}`, {repo: plan.path, action: 'merge.complete', level: 'success'});
      }, request.payload.protectedBranches, request.payload.returnToBranch === true);
      return;
    case 'graph': return readGraph(request.payload.root, request.payload.ref, request.payload.limit, request.payload.filePath);
    case 'compare': return compareRefs(request.payload.root, request.payload.from, request.payload.to);
    case 'compareDiff': return comparisonDiff(request.payload.comparison, request.payload.file, request.payload.word);
    case 'inspect': return inspect(request.payload.root, request.payload.view);
    case 'inspectDiff': return inspectDiff(request.payload.root, request.payload.view, request.payload.id, request.payload.sha, request.payload.staged);
    case 'worktreeInfo': return worktreeInfo(request.payload.root);
    case 'operationPlan': return prepareOperation(request.payload.root, request.payload.operation, request.payload.protectedBranches);
    case 'operationApply': {
      const {root, plan, protectedBranches} = request.payload;
      if (root !== plan.root) throw new Error(t('Preview không thuộc repo đang khóa.'));
      await executeOperation(plan, protectedBranches);
      log(t`Hoàn tất ${plan.operation.kind} · ${plan.branch}`, {repo: root, action: `git.${plan.operation.kind}`, level: 'success'});
      return;
    }
    case 'hunks': return diffHunks(request.payload.root, request.payload.path);
    case 'branchRename': {
      const {root, branch, name, protectedBranches} = request.payload;
      await renameBranch(root, branch, name, protectedBranches);
      log(t`Đã đổi tên branch ${branch.name} → ${name}`, {repo: root, action: 'branch.rename', level: 'success'});
      return;
    }
    case 'branchCreate': {
      const {root, name, sha, protectedBranches} = request.payload;
      await createBranch(root, name, sha, protectedBranches);
      log(t`Đã tạo branch local ${name} → ${sha.slice(0, 8)}`, {repo: root, action: 'branch.create', level: 'success'});
      return;
    }
    case 'branchDelete': {
      const {root, branch, protectedBranches} = request.payload;
      await deleteBranch(root, branch, protectedBranches);
      log(t`Đã xóa branch local ${branch.name}`, {repo: root, action: 'branch.delete', level: 'success'});
      return;
    }
    case 'tagRemotes': return readTagRemotes(request.payload.root);
    case 'tagCreate': {
      const {root, name, sha, message} = request.payload;
      await createTag(root, name, sha, message);
      log(t`Đã tạo tag ${name} → ${sha.slice(0, 8)}`, {repo: root, action: 'tag.create', level: 'success'});
      return;
    }
    case 'tagDelete': {
      const {root, tag} = request.payload;
      await deleteTag(root, tag);
      log(t`Đã xóa tag local ${tag.name}`, {repo: root, action: 'tag.delete', level: 'success'});
      return;
    }
    case 'tagPush': {
      const {root, tag, remote} = request.payload;
      await pushTag(root, tag, remote);
      log(t`Đã push tag ${tag.name} → ${remote}`, {repo: root, action: 'tag.push', level: 'success'});
      return;
    }
    case 'commit': return readCommit(request.payload.root, request.payload.sha);
    case 'diff': return readFileDiff(request.payload.root, request.payload.sha, request.payload.file, request.payload.word);
    case 'identity': return readIdentity(request.payload.root);
    case 'configSet': {
      const {scope, key, value, root} = request.payload;
      const result = await writeIdentity(scope, key, value, root);
      log(t`Đã ghi ${key} vào cấu hình Git ${scope}`, {repo: scope === 'local' ? root : undefined, action: 'git.config', level: 'success'});
      return result;
    }
    case 'configInherit': {
      const result = await inheritGlobalIdentity(request.payload.root);
      log(t('Đã bỏ khóa user.name/user.email trực tiếp trong cấu hình local'), {repo: request.payload.root, action: 'git.config.inherit', level: 'success'});
      return result;
    }
    case 'abort':
      await abortMerge(request.payload.root);
      log(t('Đã hủy merge đang chờ'), {repo: request.payload.root, action: 'merge.abort', level: 'success'});
      return;
  }
}

const initial = parseLanguage((workerData as {language?: string} | null)?.language);
if (initial) setLanguage(initial);
parentPort.on('message', async (message: {id: string; request: Request} | {language: string}) => {
  if ('language' in message) { const next = parseLanguage(message.language); if (next) setLanguage(next); return; }
  const {id, request} = message;
  const before = gitMetrics();
  const measurements = () => { const after = gitMetrics(); return {commands: after.count - before.count, gitMs: Math.round(after.totalMs - before.totalMs), failed: after.failed - before.failed}; };
  try { send({type: 'result', id, result: await execute(request), metrics: measurements()}); }
  catch (error) { send({type: 'result', id, error: error instanceof Error ? error.message : String(error), metrics: measurements()}); }
});
send({type: 'heartbeat'});

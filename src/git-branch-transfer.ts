import path from 'node:path';
import {assertClean, git, isProtectedBranch, samePath, status} from './git.ts';
import {readTagRemotes} from './git-tags.ts';
import {worktreeInfo} from './git-inspect.ts';
import {redact} from './journal.ts';
import type {BranchSelection} from './git-branches.ts';
import {t} from './i18n.ts';

export interface BranchTransfer {kind: 'pull' | 'push'; branch: BranchSelection; remote?: string}
export interface BranchTransferPlan {
  root: string; request: BranchTransfer; remote: string; destination: string; remoteSha: string;
  urls: string[]; tracking: string; current: string; lines: string[];
}
async function tracking(root: string, branch: string): Promise<[string, string]> {
  const read = async (key: string) => {
    try { return await git(root, ['config', '--get', `branch.${branch}.${key}`]); } catch (error) {
      if ((error as {exitCode?: number}).exitCode === 1) return '';
      throw error;
    }
  };
  return [await read('remote'), await read('merge')];
}
async function remoteHead(root: string, remote: string, destination: string): Promise<string> {
  const refs = await git(root, ['ls-remote', '--heads', '--', remote, destination]);
  return refs.split('\n').map(line => line.split('\t')).find(fields => fields[1] === destination)?.[0] || '';
}
export async function prepareBranchTransfer(root: string, request: BranchTransfer, protectedBranches: readonly string[] = [], fetch = true): Promise<BranchTransferPlan> {
  const {branch, kind} = request;
  if (!branch.name || branch.name.startsWith('-') || await git(root, ['check-ref-format', '--branch', branch.name]) !== branch.name) throw new Error(t('Chọn branch local hợp lệ.'));
  const state = await status(root), selected = state.branches.find(item => item.name === branch.name);
  if (!selected || selected.sha !== branch.sha || !/^[a-f0-9]{40,64}$/.test(branch.sha)) throw new Error(t('Branch đã thay đổi. Tải lại Branch và tạo preview mới.'));
  const refs = await git(root, ['for-each-ref', '--format=%(refname)%09%(symref)', `refs/heads/${branch.name}`]);
  const entry = refs.split('\n').map(line => line.split('\t')).find(fields => fields[0] === `refs/heads/${branch.name}`);
  if (!entry || entry[1]) throw new Error(t('Chọn branch local trực tiếp, không dùng symbolic ref.'));
  if (state.operation) throw new Error(t('Hoàn tất hoặc hủy Git workflow trước khi pull/push.'));
  const upstream = await tracking(root, branch.name);
  const remote = kind === 'pull' ? upstream[0] : request.remote || upstream[0];
  const destination = upstream[0] === remote && upstream[1] ? upstream[1] : `refs/heads/${branch.name}`;
  const remotes = await readTagRemotes(root);
  if (!remote || !remotes.some(item => item.name === remote)) throw new Error(kind === 'pull' ? t('Branch chưa có upstream remote. Push branch để thiết lập upstream trước.') : t('Chọn remote đã cấu hình.'));
  if (!destination.startsWith('refs/heads/')) throw new Error(t('Upstream phải là branch remote.'));
  await git(root, ['check-ref-format', destination]);
  if (kind === 'push' && (isProtectedBranch(branch.name, protectedBranches) || isProtectedBranch(destination.slice(11), protectedBranches))) throw new Error(t('Branch được bảo vệ: chỉ xem hoặc pull, không push.'));
  if (kind === 'pull') {
    await assertClean(root);
    let occupied: {path: string} | undefined;
    for (const tree of await worktreeInfo(root)) if (tree.branch === branch.name && !(await samePath(tree.path, root))) { occupied = tree; break; }
    if (occupied) throw new Error(t`Branch đang dùng tại worktree ${occupied.path}.`);
  }
  const urls = kind === 'push' ? remotes.find(item => item.name === remote)!.urls : (await git(root, ['remote', 'get-url', '--all', remote])).split('\n');
  if (kind === 'push' && urls.length !== 1) throw new Error(t('Remote có nhiều địa chỉ push; chọn remote với một đích push để xác nhận chính xác.'));
  let remoteSha: string;
  if (kind === 'pull' && fetch) {
    await git(root, ['fetch', '--no-tags', '--', remote, destination], 300_000);
    remoteSha = await git(root, ['rev-parse', '--verify', 'FETCH_HEAD^{commit}']);
    try { await git(root, ['merge-base', '--is-ancestor', branch.sha, remoteSha]); }
    catch (error) {
      // An ahead local branch needs no update; divergence must never create a merge.
      if ((error as {exitCode?: number}).exitCode !== 1) throw error;
      try { await git(root, ['merge-base', '--is-ancestor', remoteSha, branch.sha]); }
      catch { throw new Error(t('Branch phân kỳ với upstream; pull chỉ hỗ trợ fast-forward.')); }
    }
  } else remoteSha = await remoteHead(root, kind === 'push' ? urls[0]! : remote, destination);
  if (kind === 'pull' && !remoteSha) throw new Error(t('Branch upstream đã bị xóa.'));
  return {root, request, remote, destination, remoteSha, urls, tracking: JSON.stringify(upstream), current: state.branch,
    lines: [`Repo: ${root}`, `Branch: ${branch.name}${selected.current ? ' · HEAD' : ''}`, `Local: ${branch.sha}`, `Remote: ${remote}`, t`Đích: ${destination}`, ...urls.map(url => `URL: ${redact(url)}`), t`Remote HEAD: ${remoteSha || t('(branch mới)')}`,
      kind === 'pull' ? t('Chỉ fast-forward branch này; giữ nguyên branch đang checkout. Local ahead được giữ nguyên.') : t('Chỉ push branch này; không force hoặc gửi kèm tag. Branch chưa có upstream sẽ được thiết lập sau khi push.')]};
}
export async function executeBranchTransfer(plan: BranchTransferPlan, protectedBranches: readonly string[] = []): Promise<void> {
  const {root, request, remote, destination} = plan;
  const fresh = await prepareBranchTransfer(root, request, protectedBranches, false);
  if (fresh.remote !== remote || fresh.destination !== destination || fresh.tracking !== plan.tracking || fresh.current !== plan.current || fresh.remoteSha !== plan.remoteSha || JSON.stringify(fresh.urls) !== JSON.stringify(plan.urls)) throw new Error(t('Git hoặc remote đã thay đổi sau preview. Xác nhận lại.'));
  if (request.kind === 'pull') {
    // Fetch again, then compare the exact object with the confirmed preview.
    const fetched = await prepareBranchTransfer(root, request, protectedBranches);
    if (fetched.remoteSha !== plan.remoteSha) throw new Error(t('Remote đã thay đổi sau preview. Xác nhận lại.'));
    if (plan.remoteSha === request.branch.sha) return;
    try { await git(root, ['merge-base', '--is-ancestor', plan.remoteSha, request.branch.sha]); return; }
    catch (error) { if ((error as {exitCode?: number}).exitCode !== 1) throw error; }
    if (fresh.current === request.branch.name) await git(root, ['merge', '--ff-only', '--', plan.remoteSha]);
    else await git(root, ['update-ref', '-m', 'kapybara-git: pull fast-forward', `refs/heads/${request.branch.name}`, plan.remoteSha, request.branch.sha]);
  } else {
    await git(root, ['-c', `remote.${remote}.mirror=false`, 'push', '--no-mirror', '--no-follow-tags', '--no-force', '--recurse-submodules=no', '--', remote, `${request.branch.sha}:${destination}`], 300_000);
    if (plan.tracking === '["",""]') {
      await git(root, ['config', `branch.${request.branch.name}.remote`, remote]);
      await git(root, ['config', `branch.${request.branch.name}.merge`, destination]);
    }
  }
}

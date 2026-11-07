import {spawn} from 'node:child_process';
import {access, realpath} from 'node:fs/promises';
import {realpath as realpathCallback} from 'node:fs';
import {promisify} from 'node:util';
import path from 'node:path';
import {t} from './i18n.ts';

export class GitError extends Error {
  args: string[];
  output: string;
  exitCode?: number | null;
  constructor(args: string[], output: string, exitCode?: number | null) {
    super(output.trim() || `git ${args.join(' ')} failed`);
    this.args = args;
    this.output = output;
    this.exitCode = exitCode;
  }
}

export interface GitOptions {input?: string; env?: Record<string, string>; raw?: boolean}
const metrics = {count: 0, totalMs: 0, failed: 0};
export function gitMetrics() { return {...metrics}; }
export async function git(cwd: string, args: string[], timeout = 120_000, maxOutput = 100_000, overflow: 'tail' | 'error' = 'tail', options: GitOptions = {}): Promise<string> {
  const started = performance.now(); metrics.count++;
  return new Promise((resolve, reject) => {
    const child = spawn('git', args, {
      cwd, shell: false, windowsHide: true, stdio: [options.input === undefined ? 'ignore' : 'pipe', 'pipe', 'pipe'],
      env: {...process.env, GIT_TERMINAL_PROMPT: '0', GIT_EDITOR: 'true', GIT_MERGE_AUTOEDIT: 'no', LC_ALL: 'C', ...options.env},
    });
    let out = '', err = '', timedOut = false, tooLarge = false;
    child.stdout!.setEncoding('utf8'); child.stderr!.setEncoding('utf8');
    if (options.input !== undefined) { child.stdin!.on('error', () => {}); child.stdin!.end(options.input); }
    const timer = setTimeout(() => { timedOut = true; child.kill('SIGTERM'); }, timeout);
    timer.unref();
    child.stdout!.on('data', data => {
      if (tooLarge) return;
      const next = out + String(data);
      if (overflow === 'error' && next.length > maxOutput) { tooLarge = true; child.kill('SIGTERM'); return; }
      // Slice only on overflow: slicing every chunk flattens the string and makes large reads quadratic.
      out = next.length > maxOutput ? next.slice(-maxOutput) : next;
    });
    child.stderr!.on('data', data => { err = (err + String(data)).slice(-maxOutput); });
    child.on('error', error => { clearTimeout(timer); reject(error); });
    child.on('close', code => {
      clearTimeout(timer);
      metrics.totalMs += performance.now() - started;
      if (code !== 0 || timedOut || tooLarge) metrics.failed++;
      if (tooLarge) { reject(new GitError(args, t('Nội dung vượt giới hạn hiển thị. Chọn phạm vi nhỏ hơn hoặc xem file bằng Git.'))); return; }
      if (code === 0 && !timedOut) resolve(options.raw ? out : out.trimEnd());
      else reject(new GitError(args, timedOut ? `Git timeout; inspect repository before retrying.\n${err}` : `${err}\n${out}`, code));
    });
  });
}

/** Upper bound for machine-readable output (refs, porcelain, worktrees, rev-lists). */
export const PARSE_LIMIT = 64 * 1024 * 1024;
/**
 * Run a read-only Git command whose stdout is parsed. Output must be complete: the default
 * 'tail' mode keeps only the last bytes, which silently drops leading records and leaves a
 * partial first line. Never use this for mutating commands (overflow kills the child).
 */
export function gitRead(cwd: string, args: string[], timeout = 120_000, maxOutput = PARSE_LIMIT): Promise<string> {
  return git(cwd, args, timeout, maxOutput, 'error');
}

export interface Branch {name: string; sha: string; upstream: string; ahead: number; behind: number; current: boolean}
export interface RepoStatus {path: string; branch: string; dirty: number; operation: string; commonDir?: string; branches: Branch[]; remotes: string[]; readAt?: string}
export interface MergePlan {path: string; target: string; targetSha: string; sources: {name: string; sha: string; commits: number}[]; protectedBranches?: string[]}
export type Log = (message: string, repo?: string) => void;
export interface Connection {checkedAt: string; remotes: {name: string; online: boolean; latencyMs: number; error?: string}[]}

export function protectedBranchNames(additional: readonly string[] = []): string[] {
  return [...new Set(['main', 'master', ...additional].map(name => name.trim().replace(/^refs\/heads\//, '').toLowerCase()).filter(Boolean))];
}
export function isProtectedBranch(name: string, additional: readonly string[] = []): boolean {
  return protectedBranchNames(additional).includes(name.replace(/^refs\/heads\//, '').toLowerCase());
}
export function assertMergeTarget(target: string, protectedBranches: readonly string[] = []): void {
  if (isProtectedBranch(target, protectedBranches)) throw new Error(t`${target} là nhánh PROTECTED (read only), chỉ được xem hoặc pull; không được làm đích merge.`);
}
function assertMergeSource(source: string, protectedBranches: readonly string[] = []): void {
  if (isProtectedBranch(source, protectedBranches)) throw new Error(t`${source} là nhánh PROTECTED (read only); không được merge vào bất kỳ nhánh nào.`);
}

export async function checkConnection(cwd: string): Promise<Connection> {
  const names = (await git(cwd, ['remote'])).split('\n').filter(Boolean);
  const remotes: Connection['remotes'] = [];
  for (const name of names) {
    const start = Date.now();
    try {
      await git(cwd, ['ls-remote', '--symref', '--', name, 'HEAD'], 15_000);
      remotes.push({name, online: true, latencyMs: Date.now() - start});
    } catch (error) {
      remotes.push({name, online: false, latencyMs: Date.now() - start, error: error instanceof Error ? error.message : String(error)});
    }
  }
  return {checkedAt: new Date().toISOString(), remotes};
}

export async function repository(input: string): Promise<string> {
  const root = await git(path.resolve(input), ['rev-parse', '--show-toplevel']);
  return realpath(root);
}

async function exists(file: string): Promise<boolean> {
  try { await access(file); return true; } catch { return false; }
}

const nativeRealpath = promisify(realpathCallback.native);
/** Canonical form for comparing locations: expands Windows 8.3 names (RUNNER~1), unifies separators and case. */
export async function canonicalPath(location: string, platform: NodeJS.Platform = process.platform): Promise<string> {
  let value = (platform === 'win32' ? path.win32 : path.posix).resolve(location);
  if (platform === process.platform) try { value = await nativeRealpath(value); } catch { /* missing paths compare as written */ }
  return platform === 'win32' ? value.replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase() : value.replace(/\/+$/, '') || '/';
}
/** True when both refer to the same directory, even through short names, symlinks or slash styles. */
export async function samePath(a: string, b: string): Promise<boolean> {
  if (path.resolve(a) === path.resolve(b)) return true;
  const [left, right] = await Promise.all([canonicalPath(a), canonicalPath(b)]);
  return left === right;
}

async function operation(cwd: string): Promise<string> { return (await operationAndCommonDir(cwd)).operation; }
/** The pending Git operation, and the repository directory that all linked worktrees share. */
async function operationAndCommonDir(cwd: string): Promise<{operation: string; commonDir?: string}> {
  const names = ['MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD', 'rebase-merge', 'rebase-apply', 'BISECT_LOG'];
  const [commonDir, ...locations] = (await gitRead(cwd, ['rev-parse', '--path-format=absolute', '--git-common-dir', ...names.flatMap(name => ['--git-path', name])])).split(/\r?\n/);
  if (locations.length === names.length) {
    const present = await Promise.all(locations.map(location => exists(path.resolve(cwd, location))));
    return {operation: names.find((_, index) => present[index]) || '', commonDir};
  }
  // A worktree path may contain a newline: resolve each path without line framing.
  for (const name of names) {
    if (await exists(path.resolve(cwd, await git(cwd, ['rev-parse', '--git-path', name])))) return {operation: name};
  }
  return {operation: ''};
}

export interface WorkingState {branch: string; headSha: string; dirty: number}
export function parseWorkingState(porcelain: string): WorkingState {
  let branch: string | undefined, headSha: string | undefined, dirty = 0;
  const records = porcelain.split('\0');
  for (let index = 0; index < records.length; index++) {
    const record = records[index]!;
    if (!record) continue;
    if (record.startsWith('# branch.head ')) branch = record.slice(14);
    else if (record.startsWith('# branch.oid ')) headSha = record.slice(13);
    else if (record.startsWith('# ')) continue;
    else if (/^[1u?] /.test(record)) dirty++;
    else if (record.startsWith('2 ')) {
      if (!records[index + 1]) throw new Error(t('Không đọc đủ đường dẫn rename/copy của Git.'));
      index++; dirty++;
    } else throw new Error(t('Không đọc được trạng thái working tree của Git.'));
  }
  if (!branch || headSha === undefined || headSha !== '(initial)' && !/^[a-f0-9]{40,64}$/.test(headSha)) throw new Error(t('Không đọc được HEAD của Git.'));
  return {branch, headSha: headSha === '(initial)' ? '' : headSha, dirty};
}
/** HEAD and all changed paths in one read, without refreshing/writing the index. */
export async function readWorkingState(cwd: string): Promise<WorkingState> {
  return parseWorkingState(await gitRead(cwd, ['--no-optional-locks', 'status', '--porcelain=v2', '--branch', '--no-ahead-behind', '-z', '--untracked-files=all']));
}

export async function status(cwd: string): Promise<RepoStatus> {
  const [state, refs, remotes, op] = await Promise.all([
    readWorkingState(cwd),
    gitRead(cwd, ['for-each-ref', '--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:track,nobracket)', 'refs/heads/']),
    git(cwd, ['remote']), operationAndCommonDir(cwd),
  ]);
  const {branch, dirty} = state;
  return {path: cwd, branch: branch || '(detached)', dirty, readAt: new Date().toISOString(),
    operation: op.operation, ...(op.commonDir ? {commonDir: op.commonDir} : {}), remotes: remotes.split('\n').filter(Boolean),
    branches: refs.split('\n').filter(Boolean).map(line => {
      const [ref, sha, upstreamRef, track = ''] = line.split('\t');
      const name = ref!.slice('refs/heads/'.length);
      const upstream = upstreamRef?.startsWith('refs/remotes/') ? upstreamRef.slice('refs/remotes/'.length) : upstreamRef;
      return {name: name!, sha: sha!, upstream: upstream || '', ahead: Number(track.match(/ahead (\d+)/)?.[1] || 0),
        behind: Number(track.match(/behind (\d+)/)?.[1] || 0), current: name === branch};
    })};
}

/** Porcelain -z stores a second path for renames/copies; count each changed entry once. */
export function changedPathCount(porcelain: string): number {
  const entries = porcelain.split('\0'); let count = 0;
  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i]!; if (!entry) continue;
    count++;
    if (/^[RC]|^.[RC]/.test(entry)) i++;
  }
  return count;
}
export async function workingChanges(cwd: string): Promise<number> {
  return changedPathCount(await gitRead(cwd, ['status', '--porcelain=v1', '-z', '--untracked-files=all']));
}

export async function assertClean(cwd: string): Promise<void> {
  const [state, op] = await Promise.all([readWorkingState(cwd), operation(cwd)]);
  if (op) throw new Error(t`${path.basename(cwd)}: Git operation ${op} đang diễn ra. Hoàn tất hoặc hủy trước.`);
  if (state.dirty) throw new Error(t`${path.basename(cwd)}: working tree có thay đổi/untracked. Commit hoặc stash trước.`);
  if (state.branch === '(detached)') throw new Error(t`${path.basename(cwd)}: detached HEAD. Chuyển sang một nhánh trước.`);
}

async function ancestor(cwd: string, from: string, to: string): Promise<boolean> {
  try { await git(cwd, ['merge-base', '--is-ancestor', from, to]); return true; }
  catch (error) {
    // Exit 1 is the ordinary negative answer; other Git failures must propagate.
    if (error instanceof GitError && !error.output.trim()) return false;
    throw error;
  }
}

async function occupiedBranches(cwd: string): Promise<Map<string, string>> {
  const output = await gitRead(cwd, ['worktree', 'list', '--porcelain', '-z']);
  const occupied = new Map<string, string>();
  let location = '';
  for (const item of output.split('\0')) {
    if (item.startsWith('worktree ')) location = item.slice(9);
    if (item.startsWith('branch refs/heads/')) occupied.set(item.slice(18), location);
  }
  return occupied;
}

/** Fetch remote refs without changing local branches, HEAD or the working tree. */
export async function fetchRemotes(cwd: string, log: Log = () => {}): Promise<void> {
  log(`${path.basename(cwd)} · fetch --all --prune`);
  await git(cwd, ['fetch', '--all', '--prune'], 300_000);
  // Single-branch clones and skipFetchAll remotes still need every remote head.
  const remotes = (await git(cwd, ['remote'])).split('\n').filter(Boolean);
  for (const remote of remotes) {
    let specs = '', skip = '';
    try { specs = await git(cwd, ['config', '--get-all', `remote.${remote}.fetch`]); } catch { /* no configured refspec */ }
    try { skip = await git(cwd, ['config', '--bool', '--get', `remote.${remote}.skipFetchAll`]); } catch { /* default false */ }
    const wildcard = `refs/heads/*:refs/remotes/${remote}/*`;
    const fullMapping = specs.split('\n').some(s => s.replace(/^\+/, '') === wildcard);
    if (skip === 'true' || specs.split('\n').some(s => s.startsWith('^')) || !fullMapping) {
      log(t`${remote} · fetch toàn bộ nhánh (bổ sung refspec)`);
      await git(cwd, ['fetch', '--prune', '--', remote, `+${wildcard}`], 300_000);
      if (!fullMapping) {
        // Git needs a persistent remote mapping to establish new upstreams.
        await git(cwd, ['config', '--local', '--add', `remote.${remote}.fetch`, `+${wildcard}`]);
        log(t`${remote} · đã thêm fetch refspec cho toàn bộ nhánh`);
      }
    }
  }
}

export interface SyncOptions {
  /** Create a local tracking branch for every remote-only branch (default true). */
  importRemoteBranches?: boolean;
}

/** Fetch every configured remote, then fast-forward all upstreams and, unless disabled, import remote-only branches. */
export async function synchronize(cwd: string, log: Log = () => {}, options: SyncOptions = {}): Promise<void> {
  const importRemote = options.importRemoteBranches !== false;
  await assertClean(cwd);
  await fetchRemotes(cwd, log);
  await assertClean(cwd);
  const s = await status(cwd);
  const occupied = await occupiedBranches(cwd);
  const remoteRefs = await gitRead(cwd, ['for-each-ref', '--format=%(refname)%09%(objectname)%09%(symref)', 'refs/remotes/']);
  const candidates = new Map<string, {ref: string; sha: string}[]>();
  // Every remote-tracking SHA from one listing: no per-branch rev-parse.
  const remoteShas = new Map<string, string>();
  const remotesByLength = s.remotes.slice().sort((a, b) => b.length - a.length);
  for (const line of remoteRefs.split('\n').filter(Boolean)) {
    const [fullRef, sha, symref] = line.split('\t');
    const ref = fullRef!.slice('refs/remotes/'.length);
    remoteShas.set(ref, sha!);
    if (symref) continue;
    const remote = remotesByLength.find(r => ref!.startsWith(`${r}/`));
    if (!remote) continue;
    const name = ref!.slice(remote.length + 1);
    const values = candidates.get(name) || [];
    values.push({ref: ref!, sha: sha!}); candidates.set(name, values);
  }
  const updates: {name: string; sha: string; old: string; upstream: string}[] = [];
  const tracking: {name: string; upstream: string}[] = [];
  function choose(name: string): {ref: string; sha: string} | undefined {
    const refs = candidates.get(name) || [];
    const preferred = refs.find(r => r.ref === `origin/${name}`) || (refs.length === 1 ? refs[0] : undefined);
    if (!preferred && refs.length > 1) throw new Error(t`${name} có ở nhiều remote. Tạo nhánh local và chọn upstream trước.`);
    return preferred;
  }
  for (const branch of s.branches) {
    const upstream = branch.upstream || choose(branch.name)?.ref;
    if (!upstream || !s.remotes.some(r => upstream.startsWith(`${r}/`))) continue;
    const remoteSha = remoteShas.get(upstream);
    if (!remoteSha) throw new Error(t`${branch.name}: upstream ${upstream} đã bị xóa hoặc không fetch được.`);
    if (!branch.upstream) tracking.push({name: branch.name, upstream});
    if (remoteSha === branch.sha) continue;
    if (await ancestor(cwd, remoteSha, branch.sha)) { log(t`${branch.name}: local ahead, giữ commit local`); continue; }
    if (!(await ancestor(cwd, branch.sha, remoteSha))) throw new Error(t`${branch.name} phân kỳ với ${upstream}. Hãy rebase/merge thủ công trước.`);
    const location = occupied.get(branch.name);
    if (location && !(await samePath(location, cwd))) throw new Error(t`${branch.name} đang được dùng tại worktree ${location}`);
    updates.push({name: branch.name, sha: remoteSha, old: branch.sha, upstream});
  }
  const localNames = new Set(s.branches.map(b => b.name));
  for (const name of importRemote ? candidates.keys() : []) {
    if (localNames.has(name)) continue;
    const preferred = choose(name)!;
    // A remote-tracking ref name is already a valid refname; these are the extra
    // rules `check-ref-format --branch` applies to branch names. update-ref below
    // still rejects any invalid refs/heads/<name> before creating anything.
    if (name === 'HEAD' || name.startsWith('-')) throw new Error(t`${preferred.ref}: tên nhánh không hợp lệ cho branch local.`);
    updates.push({name, sha: preferred.sha, old: '', upstream: preferred.ref});
  }
  for (const branch of tracking) await git(cwd, ['branch', `--set-upstream-to=${branch.upstream}`, branch.name]);
  // Every ref was validated above before changing any local branch; never reset or force-pull.
  const current = updates.find(update => update.old && update.name === s.branch);
  if (current) {
    // Only the checked-out branch touches the working tree, so only it needs a clean tree.
    await assertClean(cwd);
    await git(cwd, ['merge', '--ff-only', current.sha]);
    log(`↓ ${current.name} · fast-forward`);
  }
  const refUpdates = updates.filter(update => update !== current);
  if (refUpdates.length) {
    // Moving another branch's ref is only safe while it is not checked out here.
    const head = await git(cwd, ['branch', '--show-current']) || '(detached)';
    if (head !== s.branch) throw new Error(t('HEAD đã thay đổi bên ngoài ứng dụng trong lúc đồng bộ; dừng trước khi cập nhật nhánh.'));
    // One atomic transaction: `update` checks each old SHA (compare-and-swap), `create`
    // fails if the branch appeared meanwhile, and nothing is applied unless all succeed.
    await git(cwd, ['update-ref', '-m', 'kapybara-git: synchronize', '--stdin'], 120_000, 100_000, 'tail', {
      input: refUpdates.map(update => update.old ? `update refs/heads/${update.name} ${update.sha} ${update.old}\n` : `create refs/heads/${update.name} ${update.sha}\n`).join(''),
    });
    // Tracking config has no batch form in Git: one `--set-upstream-to` per new branch.
    for (const update of refUpdates) {
      if (update.old) log(`↓ ${update.name} · fast-forward`);
      else {
        await git(cwd, ['branch', `--set-upstream-to=${update.upstream}`, update.name]);
        log(`+ ${update.name} ← ${update.upstream}`);
      }
    }
  }
  log(t`${path.basename(cwd)} · đồng bộ xong (${updates.length} nhánh cập nhật)`);
}

/** Commits on each local branch that `base` lacks, keyed by branch name, for branches whose SHA still matches. */
async function commitsAhead(cwd: string, base: string, branches: readonly Branch[]): Promise<Map<string, number>> {
  const counts = new Map<string, number>();
  const expected = new Map(branches.map(b => [b.name, b.sha]));
  try {
    // Git >= 2.41 counts every branch in one walk.
    const output = await gitRead(cwd, ['for-each-ref', `--format=%(refname)%09%(objectname)%09%(ahead-behind:${base})`, 'refs/heads/']);
    for (const line of output.split('\n').filter(Boolean)) {
      const [ref, sha, aheadBehind] = line.split('\t');
      const name = ref!.slice('refs/heads/'.length), ahead = Number(aheadBehind?.split(' ')[0]);
      if (expected.get(name) === sha && Number.isInteger(ahead)) counts.set(name, ahead);
    }
  } catch (error) {
    if (!(error instanceof GitError)) throw error;
    // Older Git: branches already merged into base need no individual count.
    const merged = await gitRead(cwd, ['for-each-ref', `--merged=${base}`, '--format=%(refname)%09%(objectname)', 'refs/heads/']);
    for (const line of merged.split('\n').filter(Boolean)) {
      const [ref, sha] = line.split('\t');
      const name = ref!.slice('refs/heads/'.length);
      if (expected.get(name) === sha) counts.set(name, 0);
    }
  }
  return counts;
}

export async function planMerge(cwd: string, target: string, selected?: Set<string>, protectedBranches: readonly string[] = []): Promise<MergePlan> {
  assertMergeTarget(target, protectedBranches);
  await assertClean(cwd);
  const s = await status(cwd);
  const targetBranch = s.branches.find(b => b.name === target);
  if (!targetBranch) throw new Error(t`Không có nhánh local ${target}. Tạo nhánh hoặc kiểm tra remote.`);
  const occupied = await occupiedBranches(cwd);
  const location = occupied.get(target);
  if (location && !(await samePath(location, cwd))) throw new Error(t`${target} đang mở tại worktree ${location}`);
  const sources: MergePlan['sources'] = [];
  const chosen = s.branches.filter(b => !(isProtectedBranch(b.name, protectedBranches) || b.name === target || (selected && !selected.has(b.name))));
  const counts = chosen.length ? await commitsAhead(cwd, targetBranch.sha, chosen) : new Map<string, number>();
  for (const b of chosen) {
    // Fall back to an exact per-branch count when the batch could not answer (old Git or a ref that moved).
    const commits = counts.get(b.name) ?? Number(await git(cwd, ['rev-list', '--count', `${targetBranch.sha}..${b.sha}`]));
    sources.push({name: b.name, sha: b.sha, commits});
  }
  return {path: cwd, target, targetSha: targetBranch.sha, sources, ...(protectedBranches.length ? {protectedBranches: protectedBranchNames(protectedBranches)} : {})};
}

export async function validatePlan(plan: MergePlan, protectedBranches: readonly string[] = []): Promise<void> {
  const protectedNames = [...protectedBranches, ...(plan.protectedBranches || [])];
  assertMergeTarget(plan.target, protectedNames);
  for (const source of plan.sources) assertMergeSource(source.name, protectedNames);
  await assertClean(plan.path);
  const s = await status(plan.path);
  if (s.branches.find(b => b.name === plan.target)?.sha !== plan.targetSha) throw new Error(t`${plan.target} đã thay đổi. Hãy tạo preview mới.`);
  for (const b of plan.sources) {
    if (s.branches.find(local => local.name === b.name)?.sha !== b.sha) throw new Error(t`${b.name} đã thay đổi. Hãy tạo preview mới.`);
  }
  const occupied = await occupiedBranches(plan.path);
  const location = occupied.get(plan.target);
  if (location && !(await samePath(location, plan.path))) throw new Error(t`${plan.target} đang mở tại worktree ${location}`);
}

/** With `returnToBranch`, each repo goes back to the branch it had checked out once its merges succeed. */
export async function executePlans(plans: MergePlan[], log: Log = () => {}, onComplete?: (plan: MergePlan) => Promise<void>, protectedBranches: readonly string[] = [], returnToBranch = false): Promise<void> {
  // Revalidate the whole batch before the first checkout/merge.
  for (const plan of plans) await validatePlan(plan, protectedBranches);
  for (const plan of plans) {
    await validatePlan(plan, protectedBranches);
    const {path: cwd, target} = plan;
    const original = await git(cwd, ['branch', '--show-current']);
    await git(cwd, ['switch', target]);
    let expectedTarget = plan.targetSha;
    for (const source of plan.sources) {
      await assertClean(cwd);
      if (await git(cwd, ['rev-parse', 'HEAD']) !== expectedTarget || await git(cwd, ['branch', '--show-current']) !== target) {
        throw new Error(t('HEAD đã thay đổi bên ngoài ứng dụng; dừng merge.'));
      }
      if (await git(cwd, ['rev-parse', '--verify', `refs/heads/${source.name}`]) !== source.sha) throw new Error(t`${source.name} đã thay đổi; tạo preview mới.`);
      if (await ancestor(cwd, source.sha, expectedTarget)) { log(t`✓ ${source.name} · đã có trong ${target}`, cwd); continue; }
      log(`${path.basename(cwd)} · merge ${source.name} → ${target}`, cwd);
      // Merge the verified SHA (not the moving ref) but keep Git's branch-named message for history.
      try { await git(cwd, ['merge', '--no-edit', '-m', `Merge branch '${source.name}' into ${target}`, source.sha]); }
      catch (error) {
        const files = await git(cwd, ['diff', '--name-only', '--diff-filter=U']);
        throw new Error(t`${path.basename(cwd)}: merge ${source.name} dừng. ${files ? t`Xung đột: ${files.split('\n').join(', ')}. Nhấn A để abort hoặc xử lý bằng Git.` : error instanceof Error ? error.message : String(error)}\nCác merge thành công trước đó vẫn được giữ.`);
      }
      expectedTarget = await git(cwd, ['rev-parse', 'HEAD']);
      log(`✓ ${source.name} → ${target}`, cwd);
    }
    // A conflict stops above and leaves the target checked out for resolving; only a clean finish returns.
    if (returnToBranch && original && original !== target) {
      await assertClean(cwd);
      await git(cwd, ['switch', original]);
      log(t`↩ ${path.basename(cwd)} · quay lại ${original}`, cwd);
    }
    await onComplete?.(plan);
  }
}

export async function abortMerge(cwd: string): Promise<void> {
  if (await operation(cwd) !== 'MERGE_HEAD') throw new Error(t('Repo này không có merge đang chờ.'));
  await git(cwd, ['merge', '--abort']);
}

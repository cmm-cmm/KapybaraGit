import path from 'node:path';
import {lstat, readFile, readlink, realpath} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import {git, gitRead, isProtectedBranch, samePath, status} from './git.ts';
import {commitSha, inspect, worktreeInfo, workingItems} from './git-inspect.ts';
import {t} from './i18n.ts';

export type GitOperation =
  | {kind: 'stage' | 'unstage'; paths: string[]}
  | {kind: 'commit' | 'stashSave'; message: string}
  | {kind: 'stashApply' | 'stashPop' | 'stashDrop'; id: string; sha: string}
  | {kind: 'cherryPick' | 'revert' | 'rebase' | 'squash' | 'fixup'; sha: string}
  | {kind: 'continue' | 'abort' | 'skip' | 'bisectGood' | 'bisectBad' | 'bisectSkip' | 'bisectReset'}
  | {kind: 'bisectStart'; good: string; bad: string}
  | {kind: 'worktreeAdd'; location: string; branch: string}
  | {kind: 'worktreeRemove'; location: string}
  | {kind: 'submoduleUpdate'; path: string}
  | {kind: 'stageHunk' | 'stageLines'; path: string; hunk: number; first?: number; last?: number};
export interface OperationPlan {root: string; branch: string; head: string; fingerprint: string; operation: GitOperation; lines: string[]}
// Getters so labels follow the display language at the moment they are shown.
export const operationLabels: Readonly<Record<GitOperation['kind'], string>> = {
  get stage() { return t('Stage file đã chọn'); }, get unstage() { return t('Bỏ stage file đã chọn'); }, get commit() { return t('Commit nội dung staged'); }, get stashSave() { return t('Lưu stash'); }, get stashApply() { return t('Áp dụng stash'); }, get stashPop() { return t('Áp dụng và bỏ stash khi thành công'); }, get stashDrop() { return t('Xóa stash'); },
  get cherryPick() { return 'Cherry-pick commit'; }, get revert() { return 'Revert commit'; }, get rebase() { return t('Rebase branch hiện tại'); }, get squash() { return t('Squash commit vào commit trước'); }, get fixup() { return t('Fixup commit vào commit trước'); },
  get continue() { return t('Tiếp tục workflow'); }, get abort() { return t('Hủy workflow'); }, get skip() { return t('Bỏ qua commit đang xử lý'); }, get bisectStart() { return t('Bắt đầu bisect'); }, get bisectGood() { return t('Đánh dấu good'); }, get bisectBad() { return t('Đánh dấu bad'); }, get bisectSkip() { return t('Bỏ qua bước bisect'); }, get bisectReset() { return t('Kết thúc bisect, quay lại branch ban đầu'); },
  get worktreeAdd() { return t('Tạo linked worktree'); }, get worktreeRemove() { return t('Xóa linked worktree'); }, get submoduleUpdate() { return t('Khởi tạo/cập nhật submodule đã chọn'); }, get stageHunk() { return t('Stage hunk đã chọn'); }, get stageLines() { return t('Stage dải dòng đã chọn'); },
};

async function branchDuringOperation(root: string, branch: string): Promise<string> {
  if (branch !== '(detached)') return branch;
  for (const name of ['rebase-merge/head-name', 'rebase-apply/head-name', 'BISECT_START']) {
    try { const file = await git(root, ['rev-parse', '--git-path', name]); const value = (await readFile(path.resolve(root, file), 'utf8')).trim(); if (value) return value.replace(/^refs\/heads\//, ''); } catch { /* not this operation */ }
  }
  return branch;
}
async function fingerprint(root: string): Promise<string> {
  const hash = createHash('sha256');
  for (const args of [['--no-optional-locks', 'status', '--porcelain=v1', '-z', '--untracked-files=all'], ['ls-files', '--stage', '-z'],
    ['diff', '--no-ext-diff', '--no-textconv', '--binary'], ['diff', '--cached', '--no-ext-diff', '--no-textconv', '--binary'], ['for-each-ref', '--format=%(refname) %(objectname)', 'refs/heads/', 'refs/stash']]) {
    hash.update(await git(root, args, 30_000, 8_000_000, 'error', {raw: true})); hash.update('\0');
  }
  const items = (await workingItems(root)).filter(item => item.label.startsWith('??'));
  const untracked: {path: string; regular: boolean; content?: string}[] = [];
  for (let start = 0; start < items.length; start += 16) untracked.push(...await Promise.all(items.slice(start, start + 16).map(async item => {
    const info = await lstat(path.resolve(root, item.id));
    return {path: item.id, regular: info.isFile(), content: info.isSymbolicLink() ? await readlink(path.resolve(root, item.id)) : undefined};
  })));
  const regular = untracked.filter(item => item.regular);
  for (let start = 0; start < regular.length; start += 128) {
    const batch = regular.slice(start, start + 128);
    // Git's C-quoted stdin paths preserve whitespace, newlines and UTF-8 bytes.
    const input = batch.map(item => '"' + [...Buffer.from(item.path)].map(byte => byte >= 32 && byte < 127 && byte !== 34 && byte !== 92 ? String.fromCharCode(byte) : '\\' + byte.toString(8).padStart(3, '0')).join('') + '"').join('\n') + '\n';
    const hashes = (await git(root, ['hash-object', '--stdin-paths'], 120_000, 1_000_000, 'error', {input})).split(/\r?\n/);
    if (hashes.length !== batch.length || hashes.some(value => !/^[a-f0-9]{40,64}$/.test(value))) throw new Error(t('Không đọc đủ hash của file chưa theo dõi. Tải lại trước khi xác nhận.'));
    batch.forEach((item, index) => { item.content = hashes[index]!; });
  }
  // Keep record ordering and include link targets, never content outside the repo.
  for (const item of untracked) {
    hash.update(item.path);
    if (item.content !== undefined) hash.update(item.content);
  }
  return hash.digest('hex');
}
function requireSha(sha: string) { if (!/^[a-f0-9]{40,64}$/.test(sha)) throw new Error(t('SHA commit không hợp lệ.')); }
export async function writableBranch(root: string, protectedBranches: readonly string[] = []): Promise<string> {
  const branch = await branchDuringOperation(root, (await status(root)).branch);
  if (branch === '(detached)' || isProtectedBranch(branch, protectedBranches)) throw new Error(t`${branch}: chỉ đọc; chọn branch không được bảo vệ trước khi ghi.`);
  return branch;
}
async function validPaths(root: string, paths: string[]): Promise<void> {
  const items = await workingItems(root);
  if (!paths.length || paths.some(name => !items.some(item => item.id === name))) throw new Error(t('Chỉ chọn file đang xuất hiện trong working tree. Tải lại trước khi thử.'));
}
export async function prepareOperation(root: string, operation: GitOperation, protectedBranches: readonly string[] = []): Promise<OperationPlan> {
  if (!Object.hasOwn(operationLabels, operation.kind)) throw new Error(t('Thao tác Git không được hỗ trợ.'));
  const state = await status(root), branch = await branchDuringOperation(root, state.branch);
  if (isProtectedBranch(branch, protectedBranches)) throw new Error(t`${branch} là nhánh được bảo vệ (read only); chỉ xem hoặc pull.`);
  if (branch === '(detached)') throw new Error(t('Detached HEAD: chuyển sang branch không được bảo vệ trước khi ghi.'));
  const continuation = ['continue', 'abort', 'skip', 'bisectGood', 'bisectBad', 'bisectSkip', 'bisectReset'].includes(operation.kind);
  if (state.operation && !continuation && !['stage', 'unstage', 'stageHunk', 'stageLines'].includes(operation.kind)) throw new Error(t`Đang có ${state.operation}. Hoàn tất hoặc hủy trước.`);
  if (continuation && !state.operation) throw new Error(t('Không có Git workflow đang chờ để tiếp tục/hủy.'));
  let head = '';
  try { head = await git(root, ['rev-parse', '--verify', 'HEAD']); } catch { /* unborn */ }
  const lines = [`Repo: ${root}`, `Branch: ${branch}`, t`HEAD: ${head || t('(chưa có commit)')}`, t`Thao tác: ${operationLabels[operation.kind]}`];
  if (operation.kind === 'stage' || operation.kind === 'unstage') { await validPaths(root, operation.paths); lines.push(...operation.paths.map(name => `File: ${name}`)); }
  if (operation.kind === 'stageHunk' || operation.kind === 'stageLines') {
    await validPaths(root, [operation.path]);
    const patch = await selectedPatch(root, operation);
    await git(root, ['apply', '--cached', '--check', '--unidiff-zero', '-'], 30_000, 1_000_000, 'error', {input: patch});
    lines.push(`File: ${operation.path}`, patch);
  }
  if (operation.kind === 'commit') {
    if (!operation.message.trim() || /\0/.test(operation.message)) throw new Error(t('Cần message commit hợp lệ.'));
    const staged = await gitRead(root, ['diff', '--cached', '--name-status']);
    if (!staged) throw new Error(t('Chưa có file staged. Chọn file và stage trước, không tự stage mọi thứ.'));
    lines.push(`Message: ${operation.message}`, staged, t('Chỉ commit nội dung trong index; giữ nguyên file chưa stage. Hook Git vẫn chạy.'));
  }
  if (operation.kind === 'stashSave') { if (!state.dirty) throw new Error(t('Working tree sạch, không có gì để stash.')); lines.push(t('Lưu tracked + untracked; không gồm ignored files.'), ...(await workingItems(root)).map(item => item.label)); }
  if (['stashApply', 'stashPop', 'stashDrop'].includes(operation.kind)) {
    const selected = operation as Extract<GitOperation, {kind: 'stashApply' | 'stashPop' | 'stashDrop'}>;
    requireSha(selected.sha);
    if (!(await inspect(root, 'stash')).items.some(item => item.id === selected.id && item.sha === selected.sha)) throw new Error(t('Stash đã thay đổi. Tải lại danh sách.'));
    if (operation.kind !== 'stashDrop' && state.dirty) throw new Error(t('Working tree có thay đổi. Commit hoặc stash trước khi apply/pop.'));
    lines.push(`Stash: ${selected.id}`, `SHA: ${selected.sha}`, operation.kind === 'stashDrop' ? t('Xóa stash này; không thể hứa khôi phục bằng undo.') : t('Nếu xung đột, dừng để xử lý; không bỏ thay đổi tự động.'));
  }
  if (['cherryPick', 'revert', 'rebase', 'squash', 'fixup'].includes(operation.kind)) {
    const selected = operation as Extract<GitOperation, {sha: string}>; requireSha(selected.sha);
    await commitSha(root, selected.sha);
    if (state.dirty) throw new Error(t('Working tree có thay đổi. Commit hoặc stash trước khi sửa lịch sử.'));
    if (['squash', 'fixup'].includes(operation.kind)) await rebaseTodo(root, selected.sha, operation.kind as 'squash' | 'fixup');
    if (['cherryPick', 'revert'].includes(operation.kind) && (await git(root, ['rev-list', '--parents', '-n', '1', selected.sha])).split(' ').length > 2) throw new Error(t('Commit merge có nhiều parent; thao tác này chỉ nhận commit thường.'));
    lines.push(`Commit: ${selected.sha}`, t('Thao tác local; không push và không force. Khi xung đột có thể tiếp tục hoặc hủy.'));
    if (operation.kind === 'rebase') {
      if (await git(root, ['rev-list', '--merges', `${selected.sha}..HEAD`])) throw new Error(t('Không tự rebase đoạn lịch sử có merge commit. Chọn đoạn tuyến tính hoặc xử lý bằng Git.'));
      lines.push(t('Các commit có thể được viết lại:'), await git(root, ['log', '--reverse', '--oneline', `${selected.sha}..HEAD`], 30_000, 1_000_000, 'error'));
    } else if (operation.kind === 'squash' || operation.kind === 'fixup') {
      const {base, todo} = await rebaseTodo(root, selected.sha, operation.kind);
      lines.push(t`Gộp vào: ${todo.split('\n')[0]!.slice(5)}`, t('Đoạn lịch sử được viết lại:'), await git(root, ['log', '--reverse', '--oneline', `${base}..HEAD`], 30_000, 1_000_000, 'error'));
    } else lines.push(await git(root, ['show', '--no-patch', '--format=%h %s', selected.sha]), await git(root, ['diff-tree', '--root', '--name-status', '--no-commit-id', '-r', selected.sha], 30_000, 1_000_000, 'error'));
  }
  if (operation.kind === 'bisectStart') {
    if (state.dirty) throw new Error(t('Working tree có thay đổi. Commit hoặc stash trước khi bisect.'));
    requireSha(operation.good); requireSha(operation.bad);
    await commitSha(root, operation.good); await commitSha(root, operation.bad);
    lines.push(`Good: ${operation.good}`, `Bad: ${operation.bad}`, t('Git sẽ checkout các commit để tìm lỗi. Bisect reset quay lại branch ban đầu.'));
  }
  if (continuation) {
    lines.push(`Workflow: ${state.operation}`, ...(await workingItems(root)).map(item => item.label));
    if (operation.kind === 'abort' || operation.kind === 'skip') lines.push(t('Thao tác này bỏ bước/chỉnh sửa đang xử lý trong workflow. Không phải undo cho mọi dữ liệu working tree.'));
    if (operation.kind === 'continue' && (await workingItems(root)).some(item => item.conflict)) throw new Error(t('Còn file xung đột. Sửa nội dung và stage file đã giải quyết trước khi tiếp tục.'));
  }
  if (operation.kind === 'worktreeAdd') {
    if (isProtectedBranch(operation.branch, protectedBranches)) throw new Error(t('Không tạo worktree ghi cho branch được bảo vệ.'));
    await git(root, ['check-ref-format', '--branch', operation.branch]);
    await commitSha(root, `refs/heads/${operation.branch}`);
    const location = path.resolve(operation.location);
    if (await samePath(location, root) || /[\x00-\x1f]/.test(location)) throw new Error(t('Đường dẫn worktree không hợp lệ.'));
    lines.push(t`Worktree mới: ${location}`, `Branch: ${operation.branch}`);
  }
  if (operation.kind === 'worktreeRemove') {
    const location = await realpath(operation.location), trees = await worktreeInfo(root);
    let tree: (typeof trees)[number] | undefined;
    for (const item of trees) if (await samePath(item.path, location)) { tree = item; break; }
    if (!tree || trees[0] === tree || await samePath(location, root) || tree.locked || isProtectedBranch(tree.branch, protectedBranches)) throw new Error(t('Chỉ xóa linked worktree không được bảo vệ, không khóa, khác worktree hiện tại.'));
    if ((await status(location)).dirty) throw new Error(t('Worktree có dữ liệu chưa lưu. Không xóa cưỡng bức.'));
    if (await git(location, ['ls-files', '--others', '--ignored', '--exclude-standard', '-z'])) throw new Error(t('Worktree còn file ignored chưa được lưu trong Git. Không xóa để tránh mất dữ liệu.'));
    lines.push(t`Xóa worktree và metadata: ${location}`, t('Git từ chối nếu có dữ liệu chưa lưu; không dùng force.'));
  }
  if (operation.kind === 'submoduleUpdate') {
    if (!(await inspect(root, 'submodules')).items.some(item => item.path === operation.path)) throw new Error(t('Không phải submodule được theo dõi.'));
    if (state.dirty) throw new Error(t('Repo có thay đổi. Commit hoặc stash trước khi cập nhật submodule.'));
    const absolute = path.resolve(root, operation.path);
    try { if ((await status(absolute)).dirty) throw new Error(t('Submodule có thay đổi chưa lưu.')); }
    catch (error) { if (error instanceof Error && error.message.includes(t('chưa lưu'))) throw error; }
    lines.push(`Submodule: ${operation.path}`, t('Khởi tạo/cập nhật đúng SHA trong index; không cập nhật đệ quy các submodule khác.'));
  }
  return {root, branch, head, operation, fingerprint: await fingerprint(root), lines};
}

async function rebaseTodo(root: string, sha: string, mode: 'squash' | 'fixup'): Promise<{base: string; todo: string}> {
  const first = await git(root, ['rev-parse', '--verify', `${sha}^`]);
  const base = await git(root, ['rev-parse', '--verify', `${first}^`]);
  const commits = (await gitRead(root, ['rev-list', '--reverse', '--first-parent', `${base}..HEAD`])).split('\n');
  if (!commits.includes(sha) || commits[0] !== first) throw new Error(t('Chọn commit trên lịch sử branch hiện tại có commit trước nó để squash/fixup.'));
  if (await git(root, ['rev-list', '--merges', `${base}..HEAD`])) throw new Error(t('Không tự viết lại đoạn lịch sử có merge commit.'));
  return {base, todo: commits.map(commit => `${commit === sha ? mode : 'pick'} ${commit}`).join('\n') + '\n'};
}
function quoteExecutable(value: string) { return "'" + value.replaceAll("'", "'\\''") + "'"; }
export async function executeOperation(plan: OperationPlan, protectedBranches: readonly string[] = []): Promise<void> {
  const fresh = await prepareOperation(plan.root, plan.operation, protectedBranches);
  if (fresh.branch !== plan.branch || fresh.head !== plan.head || fresh.fingerprint !== plan.fingerprint) throw new Error(t('Git đã thay đổi sau preview. Tải lại và xác nhận lại trước khi thực thi.'));
  const root = plan.root, op = plan.operation;
  switch (op.kind) {
    case 'stage': await git(root, ['--literal-pathspecs', 'add', '--', ...op.paths]); return;
    case 'unstage': await git(root, ['--literal-pathspecs', ...(plan.head ? ['restore', '--staged'] : ['rm', '--cached']), '--', ...op.paths]); return;
    case 'commit': await git(root, ['commit', '--message', op.message]); return;
    case 'stashSave': await git(root, ['stash', 'push', '--include-untracked', '--message', op.message || 'Kapybara Git stash']); return;
    case 'stashApply': await git(root, ['stash', 'apply', '--index', op.sha]); return;
    case 'stashPop': await git(root, ['stash', 'pop', '--index', op.id]); return;
    case 'stashDrop': await git(root, ['stash', 'drop', op.id]); return;
    case 'cherryPick': await git(root, ['cherry-pick', op.sha]); return;
    case 'revert': await git(root, ['revert', '--no-edit', op.sha]); return;
    case 'rebase': await git(root, ['rebase', op.sha]); return;
    case 'squash': case 'fixup': {
      const {base, todo} = await rebaseTodo(root, op.sha, op.kind);
      const helper = fileURLToPath(new URL('./rebase-editor.cjs', import.meta.url)).replaceAll('\\', '/');
      await git(root, ['rebase', '--interactive', base], 120_000, 1_000_000, 'error', {env: {GIT_SEQUENCE_EDITOR: `${quoteExecutable(process.execPath.replaceAll('\\', '/'))} ${quoteExecutable(helper)}`, KAPYGIT_REBASE_TODO: Buffer.from(todo).toString('base64')}}); return;
    }
    case 'bisectStart': await git(root, ['bisect', 'start', op.bad, op.good]); return;
    case 'bisectGood': case 'bisectBad': case 'bisectSkip': case 'bisectReset': await git(root, ['bisect', op.kind.slice(6).toLowerCase()]); return;
    case 'continue': case 'abort': case 'skip': {
      const operation = (await status(root)).operation;
      const command = operation.startsWith('rebase') ? 'rebase' : operation === 'CHERRY_PICK_HEAD' ? 'cherry-pick' : operation === 'REVERT_HEAD' ? 'revert' : operation === 'MERGE_HEAD' ? 'merge' : undefined;
      if (!command || (command === 'merge' && op.kind === 'skip')) throw new Error(t('Workflow này không hỗ trợ thao tác đã chọn.'));
      await git(root, [command, `--${op.kind}`]); return;
    }
    case 'worktreeAdd': await git(root, ['worktree', 'add', '--', path.resolve(op.location), op.branch]); return;
    case 'worktreeRemove': await git(root, ['worktree', 'remove', '--', path.resolve(op.location)]); return;
    case 'submoduleUpdate': await git(root, ['submodule', 'update', '--init', '--', op.path], 300_000); return;
    case 'stageHunk': case 'stageLines': await git(root, ['apply', '--cached', '--unidiff-zero', '-'], 30_000, 1_000_000, 'error', {input: await selectedPatch(root, op)}); return;
  }
}

export async function diffHunks(root: string, name: string): Promise<{header: string; hunks: string[]} > {
  const diff = await git(root, ['--literal-pathspecs', 'diff', '--no-color', '--no-ext-diff', '--no-textconv', '--no-renames', '--unified=0', '--', name], 30_000, 4_000_000, 'error', {raw: true});
  const chunks = diff.split(/(?=^@@ )/m), header = chunks.shift() || '';
  if (!chunks.length || /^(old mode|new mode|deleted file|new file|Binary files)/m.test(header)) throw new Error(t('Chọn hunk chỉ áp dụng file văn bản đã theo dõi, không đổi mode. Dùng stage file cho trường hợp này.'));
  return {header, hunks: chunks};
}
async function selectedPatch(root: string, op: Extract<GitOperation, {kind: 'stageHunk' | 'stageLines'}>): Promise<string> {
  const {header, hunks} = await diffHunks(root, op.path), hunk = hunks[op.hunk];
  if (!hunk || !Number.isInteger(op.hunk)) throw new Error(t('Hunk không tồn tại. Tải lại diff.'));
  if (op.kind === 'stageHunk') return header + hunk + '\n';
  const lines = hunk.split('\n'), match = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(lines[0]!);
  if (!match || !Number.isInteger(op.first) || !Number.isInteger(op.last) || op.first! < 1 || op.last! < op.first!) throw new Error(t('Khoảng dòng trong hunk không hợp lệ.'));
  if (op.last! > lines.length - (lines.at(-1) === '' ? 2 : 1)) throw new Error(t('Khoảng dòng vượt quá hunk đã chọn.'));
  let oldCount = 0, newCount = 0, changed = 0;
  const patch: string[] = [];
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i]!; if (!line || line.startsWith('\\')) continue;
    const selected = i >= op.first! && i <= op.last!;
    if (line.startsWith('-')) { oldCount++; if (selected) { patch.push(line); changed++; } else { patch.push(' ' + line.slice(1)); newCount++; } }
    else if (line.startsWith('+')) { if (selected) { patch.push(line); newCount++; changed++; } }
    else if (line.startsWith(' ')) { patch.push(line); oldCount++; newCount++; }
    if (lines[i + 1]?.startsWith('\\') && (line.startsWith('-') || line.startsWith(' ') || selected)) patch.push(lines[i + 1]!);
  }
  if (!changed) throw new Error(t('Khoảng đã chọn không chứa dòng thay đổi.'));
  const oldStart = Number(match[1]), oldLength = Number(match[2] ?? 1);
  const newStart = newCount === 0 ? Math.max(0, oldStart - 1) : oldLength === 0 ? oldStart + 1 : oldStart;
  return header + `@@ -${oldStart},${oldCount} +${newStart},${newCount} @@\n` + patch.join('\n') + '\n';
}

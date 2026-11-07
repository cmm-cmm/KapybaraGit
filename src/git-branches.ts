import {git, GitError, isProtectedBranch} from './git.ts';
import {t} from './i18n.ts';

export interface BranchSelection {name: string; sha: string}

async function validateBranchName(root: string, name: string, protectedBranches: readonly string[]): Promise<string> {
  if (!name || name !== name.trim() || name.startsWith('-') || name.startsWith('refs/')) throw new Error(t('Tên branch không hợp lệ. Ví dụ: feature/login.'));
  if (isProtectedBranch(name, protectedBranches)) throw new Error(t`${name} là nhánh được bảo vệ (read only); không được tạo hoặc xóa trong Branch.`);
  // --branch also rejects HEAD; reject @{-n} expansion so the preview stays exact.
  if (await git(root, ['check-ref-format', '--branch', name]) !== name) throw new Error(t('Nhập tên branch cụ thể, không dùng cú pháp chuyển nhánh trước đó.'));
  return `refs/heads/${name}`;
}

export async function createBranch(root: string, name: string, sha: string, protectedBranches: readonly string[] = []): Promise<void> {
  await validateBranchName(root, name, protectedBranches);
  if (!/^[a-f0-9]{40,64}$/.test(sha)) throw new Error(t('SHA commit không hợp lệ.'));
  if (await git(root, ['cat-file', '-t', sha]) !== 'commit') throw new Error(t('Chỉ tạo branch từ commit.'));
  await git(root, ['branch', '--no-track', '--', name, sha]);
}

export async function deleteBranch(root: string, branch: BranchSelection, protectedBranches: readonly string[] = []): Promise<void> {
  const ref = await validateBranchName(root, branch.name, protectedBranches);
  if (!/^[a-f0-9]{40,64}$/.test(branch.sha)) throw new Error(t('SHA branch không hợp lệ. Tải lại Branch.'));
  const refs = await git(root, ['for-each-ref', '--format=%(refname)%09%(objectname)%09%(symref)', ref]);
  const entry = refs.split('\n').map(line => line.split('\t')).find(fields => fields[0] === ref);
  if (!entry || entry[1] !== branch.sha || entry[2]) throw new Error(t('Branch đã thay đổi hoặc bị xóa. Nhấn r để tải lại Branch trước khi thử lại.'));
  try {
    // Native deletion preserves Git's merged-history and all worktree checks,
    // and removes the branch reflog/config. Never use -D or --force.
    await git(root, ['branch', '--delete', '--', branch.name]);
  } catch (error) {
    if (error instanceof GitError && error.output.includes('not fully merged')) throw new Error(t`${branch.name} chưa được merge đầy đủ vào upstream hoặc HEAD. Merge trước khi xóa; ứng dụng không xóa cưỡng bức.\n${error.output.trim()}`);
    throw error;
  }
}

export async function renameBranch(root: string, branch: BranchSelection, name: string, protectedBranches: readonly string[] = []): Promise<void> {
  await validateBranchName(root, branch.name, protectedBranches);
  await validateBranchName(root, name, protectedBranches);
  if (!/^[a-f0-9]{40,64}$/.test(branch.sha) || await git(root, ['rev-parse', '--verify', `refs/heads/${branch.name}`]) !== branch.sha) throw new Error(t('Branch đã thay đổi. Tải lại trước khi đổi tên.'));
  await git(root, ['branch', '--move', '--', branch.name, name]);
}

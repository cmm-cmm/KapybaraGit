import {git} from './git.ts';
import {t} from './i18n.ts';

export interface TagSelection {name: string; objectSha: string}
export interface TagRemote {name: string; urls: string[]}

export async function validateTagName(root: string, name: string): Promise<string> {
  if (!name || name.startsWith('-') || name !== name.trim()) throw new Error(t('Tên tag không hợp lệ. Ví dụ: v1.2.0 hoặc release/v1.2.0.'));
  const ref = `refs/tags/${name}`;
  await git(root, ['check-ref-format', ref]);
  return ref;
}

async function verifyTag(root: string, tag: TagSelection): Promise<string> {
  const ref = await validateTagName(root, tag.name);
  if (!/^[a-f0-9]{40,64}$/.test(tag.objectSha)) throw new Error(t('Đối tượng tag không hợp lệ. Tải lại Branch.'));
  const value = await git(root, ['for-each-ref', '--format=%(refname)%09%(objectname)%09%(symref)', ref]);
  const entry = value.split('\n').map(line => line.split('\t')).find(fields => fields[0] === ref);
  if (!entry || entry[1] !== tag.objectSha || entry[2]) throw new Error(t('Tag đã thay đổi hoặc bị xóa. Nhấn r để tải lại Branch trước khi thử lại.'));
  return ref;
}

export async function createTag(root: string, name: string, sha: string, message = ''): Promise<void> {
  await validateTagName(root, name);
  if (!/^[a-f0-9]{40,64}$/.test(sha)) throw new Error(t('SHA commit không hợp lệ.'));
  if (await git(root, ['cat-file', '-t', sha]) !== 'commit') throw new Error(t('Chỉ tạo tag cho commit.'));
  // Explicitly disable signing so a lightweight tag never opens a signing prompt.
  await git(root, ['tag', '--no-sign', ...(message.trim() ? ['--annotate', '--message', message.trim()] : []), '--', name, sha]);
}

export async function deleteTag(root: string, tag: TagSelection): Promise<void> {
  const ref = await verifyTag(root, tag);
  // Compare-and-delete avoids removing a tag changed after the confirmation.
  await git(root, ['update-ref', '--no-deref', '-d', ref, tag.objectSha]);
}

export async function readTagRemotes(root: string): Promise<TagRemote[]> {
  const names = (await git(root, ['remote'])).split('\n').filter(Boolean);
  return Promise.all(names.map(async name => ({name, urls: (await git(root, ['remote', 'get-url', '--push', '--all', name])).split('\n').filter(Boolean)})));
}

export async function pushTag(root: string, tag: TagSelection, remote: string): Promise<void> {
  const ref = await verifyTag(root, tag);
  if (!(await git(root, ['remote'])).split('\n').includes(remote)) throw new Error(t('Remote không tồn tại. Tải lại danh sách remote.'));
  // Override mirror/followTags settings and use the confirmed object, never a branch ref.
  await git(root, ['-c', `remote.${remote}.mirror=false`, 'push', '--no-mirror', '--no-follow-tags', '--no-force', '--recurse-submodules=no', '--', remote, `${tag.objectSha}:${ref}`]);
}

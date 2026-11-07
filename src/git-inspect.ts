import path from 'node:path';
import {lstat, readFile} from 'node:fs/promises';
import {git, gitRead} from './git.ts';
import {readTags} from './git-graph.ts';
import type {ChangedFile, CommitData, FileDiff} from './git-graph.ts';
import {t} from './i18n.ts';

export interface WorktreeInfo {path: string; sha: string; branch: string; bare: boolean; locked: boolean}
export interface InspectItem {id: string; label: string; lines: string[]; sha?: string; objectSha?: string; path?: string; staged?: boolean; conflict?: boolean; stamp?: string}
export type InspectKind = 'tags' | 'working' | 'stash' | 'reflog' | 'worktrees' | 'submodules' | 'conflicts';
export interface InspectData {root: string; kind: InspectKind; items: InspectItem[]; readAt: string; branch: string}

export async function commitSha(root: string, ref: string): Promise<string> {
  if (!ref || ref.startsWith('-') || /[\x00-\x1f]/.test(ref)) throw new Error(t('Ref không hợp lệ.'));
  return git(root, ['rev-parse', '--verify', '--end-of-options', `${ref}^{commit}`]);
}
export function parseChangedFiles(output: string): ChangedFile[] {
  const fields = output.split('\0'), files: ChangedFile[] = [];
  for (let i = 0; i < fields.length && fields[i];) {
    const status = fields[i++]!;
    if (/^[RC]/.test(status)) { const oldPath = fields[i++]!, name = fields[i++]!; files.push({status, oldPath, path: name}); }
    else files.push({status, path: fields[i++]!});
  }
  return files;
}
export function parseDiff(output: string, file: ChangedFile): FileDiff {
  const diff: FileDiff = {file, lines: [], binary: false, additions: 0, deletions: 0};
  let oldLine = 0, newLine = 0, hunk = false;
  for (const text of output.split('\n')) {
    const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(text);
    if (match) { oldLine = +match[1]!; newLine = +match[2]!; hunk = true; diff.lines.push({kind: 'hunk', text}); }
    else if (hunk && text.startsWith('+')) { diff.lines.push({kind: 'add', text: text.slice(1), newLine: newLine++}); diff.additions++; }
    else if (hunk && text.startsWith('-')) { diff.lines.push({kind: 'delete', text: text.slice(1), oldLine: oldLine++}); diff.deletions++; }
    else if (hunk && text.startsWith(' ')) diff.lines.push({kind: 'context', text: text.slice(1), oldLine: oldLine++, newLine: newLine++});
    else { if (/^(Binary files |GIT binary patch)/.test(text)) diff.binary = true; if (text) diff.lines.push({kind: 'meta', text}); }
  }
  return diff;
}
export interface Comparison {root: string; from: string; to: string; fromSha: string; toSha: string; data: CommitData}
export async function compareRefs(root: string, from: string, to: string): Promise<Comparison> {
  const [fromSha, toSha] = await Promise.all([commitSha(root, from), commitSha(root, to)]);
  const files = parseChangedFiles(await git(root, ['diff', '--no-ext-diff', '--no-textconv', '--name-status', '-z', '--find-renames', fromSha, toSha, '--'], 30_000, 4_000_000, 'error'));
  return {root, from, to, fromSha, toSha, data: {root, sha: toSha, shortSha: toSha.slice(0, 8), subject: `${from} → ${to}`, author: t('So sánh hai ref'), email: '', date: '', parents: [fromSha], body: `${from} (${fromSha})\n→ ${to} (${toSha})`, files}};
}
export async function comparisonDiff(comparison: Comparison, index: number, word = false): Promise<FileDiff> {
  const file = comparison.data.files[index];
  if (!file || !Number.isInteger(index)) throw new Error(t('File không nằm trong so sánh.'));
  // SHA snapshots keep the file list and diff consistent if refs move meanwhile.
  const output = await git(comparison.root, ['--literal-pathspecs', 'diff', '--no-color', '--no-ext-diff', '--no-textconv', '--find-renames', '--unified=3',
    ...(word ? ['--word-diff=plain'] : []), comparison.fromSha, comparison.toSha, '--', ...new Set([...(file.oldPath ? [file.oldPath] : []), file.path])], 30_000, 4_000_000, 'error');
  return parseDiff(output, file);
}
export async function worktreeInfo(root: string): Promise<WorktreeInfo[]> {
  const fields = (await gitRead(root, ['worktree', 'list', '--porcelain', '-z'])).split('\0');
  const trees: WorktreeInfo[] = [];
  for (const field of fields) {
    if (field.startsWith('worktree ')) trees.push({path: field.slice(9), sha: '', branch: '', bare: false, locked: false});
    else if (trees.length) {
      const current = trees.at(-1)!;
      if (field.startsWith('HEAD ')) current.sha = field.slice(5);
      if (field.startsWith('branch refs/heads/')) current.branch = field.slice(18);
      if (field === 'bare') current.bare = true;
      if (field.startsWith('locked')) current.locked = true;
    }
  }
  return trees;
}
export async function workingItems(root: string, selectedPath?: string): Promise<InspectItem[]> {
  const fields = (await git(root, ['--no-optional-locks', 'status', '--porcelain=v1', '-z', '--untracked-files=all'], 30_000, 4_000_000, 'error')).split('\0');
  const items: InspectItem[] = [];
  for (let i = 0; i < fields.length && fields[i]; i++) {
    const field = fields[i]!, code = field.slice(0, 2), name = field.slice(3);
    const old = /[RC]/.test(code) ? fields[++i] : undefined;
    if (selectedPath !== undefined && name !== selectedPath) continue;
    const conflict = ['DD', 'AU', 'UD', 'UA', 'DU', 'AA', 'UU'].includes(code);
    items.push({id: name, path: name, stamp: 'deleted', label: `${code} ${name}`, staged: code[0] !== ' ' && code[0] !== '?', conflict,
      lines: [`File: ${name}`, t`Trạng thái index / working tree: ${code}`, ...(old ? [t`Tên cũ: ${old}`] : []), ...(conflict ? [t('XUNG ĐỘT · cần xử lý và stage trước khi tiếp tục.')] : [])]});
  }
  for (let start = 0; start < items.length; start += 16) await Promise.all(items.slice(start, start + 16).map(async item => {
    try { const info = await lstat(path.resolve(root, item.path!)); item.stamp = `${info.size}/${info.mtimeMs}`; } catch { /* deleted */ }
  }));
  return items;
}
export async function inspect(root: string, kind: InspectKind): Promise<InspectData> {
  const branch = await git(root, ['branch', '--show-current']);
  let items: InspectItem[] = [];
  if (kind === 'working' || kind === 'conflicts') {
    items = await workingItems(root);
    if (kind === 'conflicts') items = items.filter(item => item.conflict);
  } else if (kind === 'tags') {
    items = (await readTags(root)).map(tag => ({id: tag.name, sha: tag.sha, objectSha: tag.objectSha, label: `${tag.name} · ${tag.kind} · ${tag.sha.slice(0, 8)}`,
      lines: [`Tag: ${tag.name}`, t`Loại: ${tag.kind}`, `Commit: ${tag.sha}`, t`Đối tượng: ${tag.objectSha}`, t`Người tạo: ${tag.tagger || '—'}`, t`Ngày: ${tag.date || '—'}`, tag.subject]}));
  } else if (kind === 'stash' || kind === 'reflog') {
    const format = '%H%x00%gd%x00%gs%x00%aI%x00%an%x00';
    const output = await git(root, kind === 'stash' ? ['stash', 'list', `--format=${format}`] : ['reflog', '--all', '--max-count=300', `--format=${format}`], 30_000, 4_000_000, 'error');
    const fields = output.split('\0');
    for (let i = 0; i + 4 < fields.length; i += 5) {
      const sha = fields[i]!.replace(/^\r?\n/, '');
      if (!/^[a-f0-9]{40,64}$/.test(sha)) continue;
      items.push({id: fields[i + 1]!, sha, label: `${fields[i + 1]} ${sha.slice(0, 8)} ${fields[i + 2]}`,
        lines: [`Ref: ${fields[i + 1]}`, `Commit: ${sha}`, t`Ngày: ${fields[i + 3]}`, t`Tác giả: ${fields[i + 4]}`, fields[i + 2]!]});
    }
  } else if (kind === 'worktrees') {
    items = (await worktreeInfo(root)).map(tree => ({id: tree.path, path: tree.path, sha: tree.sha, label: `${tree.branch || '(detached)'} · ${tree.path}`,
      lines: [t`Đường dẫn: ${tree.path}`, `Branch: ${tree.branch || '(detached)'}`, `HEAD: ${tree.sha}`, tree.locked ? t('Đã khóa') : '', tree.bare ? 'Bare repository' : '']}));
  } else {
    const output = await gitRead(root, ['ls-files', '--stage', '-z']);
    for (const field of output.split('\0')) {
      const match = /^160000 ([a-f0-9]+) 0\t(.+)$/.exec(field);
      if (!match) continue;
      const [, sha, name] = match;
      const absolute = path.resolve(root, name!);
      if (!absolute.startsWith(path.resolve(root) + path.sep)) continue;
      let state = t('Chưa khởi tạo');
      try {
        const top = path.resolve(await git(absolute, ['rev-parse', '--show-toplevel']));
        if ((process.platform === 'win32' ? top.toLowerCase() === absolute.toLowerCase() : top === absolute)) state = `${await git(absolute, ['rev-parse', 'HEAD'])}\n${await git(absolute, ['status', '--short'])}`;
      } catch { /* uninitialized */ }
      items.push({id: name!, path: name!, sha, label: `${name} · ${sha!.slice(0, 8)}`, lines: [`Submodule: ${name}`, `SHA trong index: ${sha}`, state]});
    }
  }
  return {root, kind, items, branch: branch || '(detached)', readAt: new Date().toISOString()};
}
export async function inspectDiff(root: string, kind: InspectKind, id: string, sha?: string, staged = false): Promise<string> {
  if (kind === 'stash') {
    if (!sha || !/^[a-f0-9]{40,64}$/.test(sha)) throw new Error(t('SHA stash không hợp lệ.'));
    return git(root, ['stash', 'show', '--patch', '--include-untracked', '--no-color', '--no-ext-diff', '--no-textconv', sha], 30_000, 4_000_000, 'error');
  }
  if (kind === 'working' || kind === 'conflicts') {
    const item = (await workingItems(root, id)).find(item => item.id === id);
    if (!item) throw new Error(t('File đã thay đổi hoặc không còn trong working tree.'));
    if (item.label.startsWith('??')) {
      const location = path.resolve(root, id), info = await lstat(location);
      if (!info.isFile() || info.size > 1_000_000) return t('File chưa theo dõi là thư mục/symlink hoặc vượt giới hạn preview 1 MiB.');
      const data = await readFile(location); return data.includes(0) ? t('BINARY · file chưa theo dõi') : data.toString('utf8');
    }
    return git(root, ['--literal-pathspecs', 'diff', '--no-color', '--no-ext-diff', '--no-textconv', ...(staged ? ['--cached'] : []), '--', id], 30_000, 4_000_000, 'error');
  }
  return '';
}

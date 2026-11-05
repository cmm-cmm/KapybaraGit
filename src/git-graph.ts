import {git, GitError, gitRead} from './git.ts';

export interface GraphBranch {
  ref: string; name: string; kind: 'local' | 'remote'; sha: string; current: boolean; upstream: string; ahead: number; behind: number;
  remote?: string;
  worktree?: string; merged?: boolean; upstreamRef?: string;
}
export interface GraphCommit {sha: string; shortSha: string; parents: string[]; author: string; date: string; decorations: string; subject: string}
export interface GraphRow {graph: string; sha?: string}
export interface GraphTag {ref: string; name: string; sha: string; objectSha: string; kind: 'annotated' | 'lightweight'; tagger: string; date: string; subject: string}
export interface GraphData {
  root: string; ref?: string; limit: number; limited: boolean; currentBranch: string; headSha: string;
  branches: GraphBranch[]; rows: GraphRow[]; commits: GraphCommit[]; tags?: GraphTag[]; filePath?: string; readAt?: string;
}

async function readTags(root: string): Promise<GraphTag[]> {
  const output = await git(root, ['for-each-ref', '--sort=refname', '--format=%(refname)%00%(objectname)%00%(*objectname)%00%(objecttype)%00%(*objecttype)%00%(taggername)%00%(taggerdate:iso-strict)%00%(subject)%00', 'refs/tags/'], 30_000, 8_000_000, 'error');
  const fields = output.split('\0'), tags: GraphTag[] = [];
  for (let i = 0; i + 7 < fields.length; i += 8) {
    const ref = fields[i]!.replace(/^\r?\n/, '');
    const [objectSha, peeledSha, type, peeledType, tagger, date, subject] = fields.slice(i + 1, i + 8);
    let sha = type === 'commit' ? objectSha : peeledType === 'commit' ? peeledSha : undefined;
    if (type === 'tag' && peeledType === 'tag') {
      try { sha = await git(root, ['rev-parse', '--verify', `${ref}^{commit}`]); }
      catch (error) { if (!(error instanceof GitError)) throw error; }
    }
    if (!sha || !/^[a-f0-9]{40,64}$/.test(sha) || !ref.startsWith('refs/tags/')) continue;
    tags.push({ref, name: ref.slice('refs/tags/'.length), sha, objectSha: objectSha!, kind: type === 'tag' ? 'annotated' : 'lightweight', tagger: tagger || '', date: date || '', subject: type === 'tag' ? subject || '' : ''});
  }
  return tags;
}

export async function readGraph(root: string, ref?: string, requestedLimit = 200, filePath?: string): Promise<GraphData> {
  const limit = Math.max(20, Math.min(1000, Math.floor(requestedLimit) || 200));
  const [rawRefs, currentBranch, rawRemotes, tags] = await Promise.all([
    gitRead(root, ['for-each-ref', '--sort=refname', '--format=%(refname)%09%(objectname)%09%(upstream)%09%(upstream:track,nobracket)%09%(symref)', 'refs/heads/', 'refs/remotes/'], 30_000),
    git(root, ['branch', '--show-current']),
    git(root, ['remote']),
    readTags(root),
  ]);
  const remoteNames = rawRemotes.split('\n').filter(Boolean).sort((a, b) => b.length - a.length);
  const branches: GraphBranch[] = rawRefs.split('\n').filter(Boolean).flatMap(line => {
    const [ref, sha, upstream = '', track = '', symbolic] = line.split('\t');
    if (symbolic) return [];
    const kind = ref!.startsWith('refs/heads/') ? 'local' : 'remote';
    const name = ref!.slice(kind === 'local' ? 'refs/heads/'.length : 'refs/remotes/'.length);
    const remote = kind === 'remote' ? remoteNames.find(remote => name.startsWith(remote + '/')) : undefined;
    return [{ref: ref!, name, kind, sha: sha!, current: kind === 'local' && name === currentBranch,
      upstream: upstream.replace(/^refs\/(remotes|heads)\//, ''), upstreamRef: upstream, ahead: Number(track.match(/ahead (\d+)/)?.[1] || 0), behind: Number(track.match(/behind (\d+)/)?.[1] || 0), ...(remote ? {remote} : {})}];
  });
  if (ref && !branches.some(b => b.ref === ref)) throw new Error('Nhánh đã bị xóa hoặc ref không hợp lệ. Nhấn r để tải lại.');
  let headSha = '';
  try { headSha = await git(root, ['rev-parse', '--verify', '--quiet', 'HEAD']); }
  catch (error) { if (branches.length) throw error; }
  const [trees, mergedOutput] = await Promise.all([
    gitRead(root, ['worktree', 'list', '--porcelain', '-z']),
    headSha ? gitRead(root, ['for-each-ref', '--merged=HEAD', '--format=%(refname)', 'refs/heads/']) : Promise.resolve(''),
  ]);
  const merged = new Set(mergedOutput.split('\n'));
  const occupied = new Map<string, string>(); let worktreePath = '';
  for (const field of trees.split('\0')) {
    if (field.startsWith('worktree ')) worktreePath = field.slice(9);
    else if (field.startsWith('branch ')) occupied.set(field.slice(7), worktreePath);
  }
  for (const branch of branches) if (branch.kind === 'local') {
    branch.worktree = occupied.get(branch.ref);
    branch.merged = branch.upstreamRef && branches.some(candidate => candidate.ref === branch.upstreamRef) ? branch.ahead === 0 : merged.has(branch.ref);
  }
  const result: GraphData = {root, ref, limit, limited: false, currentBranch: currentBranch || '(detached)', headSha, branches, rows: [], commits: [], tags, filePath, readAt: new Date().toISOString()};
  if (!headSha && !branches.length && !tags.length) return result;
  // Record/field delimiters separate topology from metadata without parsing a
  // branch name, subject or abbreviated SHA out of a decorated log line.
  const args = ['--literal-pathspecs', 'log', '--graph', '--topo-order', '--decorate=short', '--no-color', '--no-show-signature', `--max-count=${limit + 1}`,
    '--pretty=format:%x1e%H%x00%h%x00%P%x00%an%x00%aI%x00%D%x00%s%x1f',
    ...(ref ? [ref] : ['--all', ...(headSha ? ['HEAD'] : [])]), '--', ...(filePath ? [filePath] : [])];
  const output = await git(root, args, 30_000, 8_000_000, 'error');
  for (const line of output.split('\n')) {
    const marker = line.indexOf('\x1e');
    if (marker < 0) { if (line) result.rows.push({graph: line}); continue; }
    if (result.commits.length === limit) { result.limited = true; break; }
    const fields = line.slice(marker + 1).replace(/\x1f$/, '').split('\0');
    const [sha, shortSha, parents, author, date, decorations, ...subject] = fields;
    if (!sha || !/^[a-f0-9]{40,64}$/.test(sha) || fields.length < 7) throw new Error('Không đọc được dữ liệu Git graph. Thử tải lại với ít commit hơn.');
    result.commits.push({sha, shortSha: shortSha!, parents: parents ? parents.split(' ') : [], author: author!, date: date!, decorations: decorations!, subject: subject.join('\0')});
    result.rows.push({graph: line.slice(0, marker), sha});
  }
  return result;
}

export interface ChangedFile {path: string; oldPath?: string; status: string}
export interface CommitData {root: string; sha: string; shortSha: string; subject: string; author: string; email: string; date: string; parents: string[]; body: string; files: ChangedFile[]}
export interface DiffLine {kind: 'meta' | 'hunk' | 'context' | 'add' | 'delete'; text: string; oldLine?: number; newLine?: number}
export interface FileDiff {file: ChangedFile; lines: DiffLine[]; binary: boolean; additions: number; deletions: number}

export async function readCommit(root: string, sha: string): Promise<CommitData> {
  if (!/^[a-f0-9]{40,64}$/.test(sha)) throw new Error('SHA commit không hợp lệ.');
  const raw = await git(root, ['show', '--no-patch', '--no-show-signature', '--format=%H%x00%s%x00%an%x00%ae%x00%aI%x00%P%x00%B', sha, '--'], 30_000, 2_000_000, 'error');
  const [fullSha, subject, author, email, date, parents, ...body] = raw.split('\0');
  if (!fullSha || !/^[a-f0-9]{40,64}$/.test(fullSha) || body.length === 0) throw new Error('Đối tượng được chọn không phải commit hợp lệ.');
  const result: CommitData = {root, sha: fullSha!, shortSha: fullSha!.slice(0, 8), subject: subject!, author: author!, email: email!, date: date!,
    parents: parents ? parents.split(' ') : [], body: body.join('\0'), files: []};
  const names = (await git(root, ['diff-tree', '--root', '--no-commit-id', '--name-status', '-r', '-z', '--find-renames',
    ...(result.parents[0] ? [result.parents[0], sha] : [sha]), '--'], 30_000, 4_000_000, 'error')).split('\0');
  for (let i = 0; i < names.length && names[i];) {
    const status = names[i++]!;
    if (/^[RC]/.test(status)) {
      const oldPath = names[i++], newPath = names[i++];
      if (oldPath === undefined || newPath === undefined) throw new Error('Không đọc được danh sách file.');
      result.files.push({path: newPath, oldPath, status});
    } else {
      const file = names[i++];
      if (file === undefined) throw new Error('Không đọc được danh sách file.');
      result.files.push({path: file, status});
    }
  }
  return result;
}

export async function readFileDiff(root: string, sha: string, fileIndex: number, word = false): Promise<FileDiff> {
  const commit = await readCommit(root, sha);
  if (!Number.isInteger(fileIndex) || fileIndex < 0 || !commit.files[fileIndex]) throw new Error('File không nằm trong commit đã chọn.');
  const file = commit.files[fileIndex]!;
  const paths = [...new Set([...(file.oldPath ? [file.oldPath] : []), file.path])];
  const shared = ['--no-color', '--no-ext-diff', '--no-textconv', '--find-renames', '--unified=3', ...(word ? ['--word-diff=plain'] : [])];
  const args = commit.parents[0] ? ['--literal-pathspecs', 'diff', ...shared, commit.parents[0], commit.sha, '--', ...paths]
    : ['--literal-pathspecs', 'show', '--format=', '--root', ...shared, '--no-show-signature', commit.sha, '--', ...paths];
  const output = await git(root, args, 30_000, 4_000_000, 'error');
  const result: FileDiff = {file, lines: [], binary: false, additions: 0, deletions: 0};
  let oldLine = 0, newLine = 0, inHunk = false;
  for (const text of output.split('\n')) {
    const hunk = text.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
    if (hunk) { oldLine = Number(hunk[1]); newLine = Number(hunk[2]); inHunk = true; result.lines.push({kind: 'hunk', text}); }
    else if (inHunk && text.startsWith('+')) { result.lines.push({kind: 'add', text: text.slice(1), newLine: newLine++}); result.additions++; }
    else if (inHunk && text.startsWith('-')) { result.lines.push({kind: 'delete', text: text.slice(1), oldLine: oldLine++}); result.deletions++; }
    else if (inHunk && text.startsWith(' ')) result.lines.push({kind: 'context', text: text.slice(1), oldLine: oldLine++, newLine: newLine++});
    else {
      if (/^(Binary files |GIT binary patch)/.test(text)) result.binary = true;
      if (text) result.lines.push({kind: 'meta', text});
    }
  }
  return result;
}

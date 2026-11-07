import type {GraphBranch, GraphCommit, GraphData, GraphRow} from './git-graph.ts';
import {isProtectedBranch} from './git.ts';
import {align, color as c, fit, joinColumns, keycap, ListViewport, panel, panelWidth, plain, safe, stackPanels, surface, width} from './screen.ts';
import type {MouseMap} from './mouse.ts';
import {branchLabel, repositoryState} from './views.ts';
import type {RepositoryIndicator} from './views.ts';
import {t} from './i18n.ts';

interface BranchOption {ref?: string; name: string; branch?: GraphBranch; refs?: string[]; remotes?: GraphBranch[]}
export function renderRepoSwitcher(name: string, index: number, total: number, size: number, mouse?: MouseMap, snapshot?: RepositoryIndicator): string {
  const previous = index > 0 ? keycap('[', t('trước')) : c.dim(t(' [ trước '));
  const next = index >= 0 && index < total - 1 ? keycap(']', t('sau')) : c.dim(t(' ] sau '));
  const picker = keycap('e', t('chọn repo'));
  const middleSize = Math.max(1, size - width(previous) - width(picker) - width(next) - 6);
  const {tint, count} = repositoryState(snapshot);
  const middle = align(c.bold(c.cyan(`REPO ${Math.max(0, index + 1)}/${total}`)) + ' · ' + tint('●') + ' ' + safe(name), tint(count), middleSize);
  mouse?.add(0, 0, width(previous), 1, () => index > 0 ? mouse.key('[') : undefined);
  mouse?.add(width(previous) + 2, 0, middleSize, 1, () => mouse.key('e'));
  const pickerX = width(previous) + middleSize + 4;
  mouse?.add(pickerX, 0, width(picker), 1, () => mouse.key('e'));
  mouse?.add(pickerX + width(picker) + 2, 0, width(next), 1, () => index >= 0 && index < total - 1 ? mouse.key(']') : undefined);
  return surface(fit(`${previous}  ${middle}  ${picker}  ${next}`, size), 236);
}
export class GraphBrowser {
  data: GraphData;
  focus: 0 | 1 = 0;
  branchCursor = 0;
  commitCursor = 0;
  horizontal = 0;
  branchQuery = '';
  commitQuery = '';
  branchMode: 'all' | 'local' | 'remote' = 'all';
  notice = '';
  readonly branchViewport = new ListViewport();
  readonly graphViewport = new ListViewport();
  private optionCache?: BranchOption[];
  private optionKey = '';
  private optionBranches: (GraphBranch & {source: GraphBranch})[] = [];

  constructor(data: GraphData) { this.data = data; }
  get options(): BranchOption[] {
    const query = this.branchQuery.toLocaleLowerCase();
    const key = `${this.branchMode}\0${query}\0${this.data.ref || ''}`;
    if (this.optionCache && key === this.optionKey && this.optionBranches.length === this.data.branches.length && this.optionBranches.every((before, index) => {
      const branch = this.data.branches[index]!;
      return before.source === branch && before.ref === branch.ref && before.name === branch.name && before.kind === branch.kind && before.sha === branch.sha && before.upstream === branch.upstream && before.remote === branch.remote;
    })) return this.optionCache;
    const grouped = new Map<string, GraphBranch[]>(), hidden = new Set<string>();
    if (this.branchMode === 'all') {
      const remotes = this.data.branches.filter(branch => branch.kind === 'remote');
      const byName = new Map(remotes.map(branch => [branch.name, branch]));
      const byShortName = new Map<string, GraphBranch[]>();
      for (const remote of remotes) {
        if (!remote.remote) continue;
        const name = remote.name.slice(remote.remote.length + 1);
        byShortName.set(name, [...(byShortName.get(name) || []), remote]);
      }
      for (const local of this.data.branches.filter(branch => branch.kind === 'local')) {
        const tracked = byName.get(local.upstream);
        // A divergent upstream always stays separate, even if another remote matches.
        if (local.upstream && (!tracked || tracked.sha !== local.sha)) continue;
        const candidates = [...(tracked ? [tracked] : []), ...(byShortName.get(local.name) || [])];
        const matches = candidates.filter(remote => remote.sha === local.sha && !hidden.has(remote.ref));
        const unique = [...new Map(matches.map(remote => [remote.ref, remote])).values()];
        if (unique.length) { grouped.set(local.ref, unique); unique.forEach(remote => hidden.add(remote.ref)); }
      }
    }
    const options = this.data.branches.flatMap(branch => {
      if ((this.branchMode !== 'all' && this.branchMode !== branch.kind) || hidden.has(branch.ref)) return [];
      const remotes = grouped.get(branch.ref) || [];
      const refs = [branch.ref, ...remotes.map(remote => remote.ref)];
      if (query && ![branch.name, ...remotes.map(remote => remote.name)].some(name => name.toLocaleLowerCase().includes(query))) return [];
      const ref = this.data.ref && refs.includes(this.data.ref) ? this.data.ref : branch.ref;
      return [{ref, name: branch.name, branch, refs, remotes}];
    });
    this.optionKey = key;
    this.optionBranches = this.data.branches.map(branch => ({...branch, source: branch}));
    return this.optionCache = [{name: t('Tất cả branch')}, ...options];
  }
  get selectedBranch(): BranchOption { return this.options[this.branchCursor] || this.options[0]!; }
  get selectedCommit(): GraphCommit | undefined { return this.data.commits[this.commitCursor]; }
  get rowCursor(): number { return Math.max(0, this.data.rows.findIndex(row => row.sha === this.selectedCommit?.sha)); }
  get matches(): number[] {
    const query = this.commitQuery.toLocaleLowerCase();
    if (!query) return [];
    const tagNames = new Map<string, string[]>();
    for (const tag of this.data.tags || []) tagNames.set(tag.sha, [...(tagNames.get(tag.sha) || []), tag.name]);
    return this.data.commits.flatMap((commit, index) => `${commit.sha} ${commit.subject} ${commit.author} ${commit.decorations} ${(tagNames.get(commit.sha) || []).join(' ')}`.toLocaleLowerCase().includes(query) ? [index] : []);
  }
  replace(data: GraphData, preserveCommit = false) {
    const sha = preserveCommit ? this.selectedCommit?.sha : undefined;
    const ref = this.selectedBranch.ref;
    this.data = data;
    this.commitCursor = sha ? Math.max(0, data.commits.findIndex(commit => commit.sha === sha)) : 0;
    const options = this.options;
    const selected = ref ? options.findIndex(option => option.refs?.includes(ref)) : 0;
    this.branchCursor = selected >= 0 ? selected : Math.min(this.branchCursor, options.length - 1);
    this.notice = '';
  }
  move(delta: number) {
    if (this.focus === 0) this.branchCursor = Math.max(0, Math.min(this.options.length - 1, this.branchCursor + delta));
    else this.commitCursor = Math.max(0, Math.min(this.data.commits.length - 1, this.commitCursor + delta));
  }
  jump(last: boolean) {
    if (this.focus === 0) this.branchCursor = last ? this.options.length - 1 : 0;
    else this.commitCursor = last ? Math.max(0, this.data.commits.length - 1) : 0;
  }
  cycleBranches() {
    const modes = ['all', 'local', 'remote'] as const;
    this.branchMode = modes[(modes.indexOf(this.branchMode) + 1) % modes.length]!; this.branchCursor = 0;
  }
  search(query: string) {
    if (this.focus === 0) { this.branchQuery = query; this.branchCursor = 0; }
    else {
      this.commitQuery = query;
      const first = this.matches[0];
      if (first !== undefined) { this.commitCursor = first; this.notice = ''; }
      else this.notice = query ? t('Không tìm thấy commit phù hợp.') : '';
    }
  }
  nextMatch(direction: 1 | -1) {
    const matches = this.matches;
    if (!matches.length) { this.notice = t('Nhấn / để tìm SHA, message, tác giả hoặc tên branch.'); return; }
    this.commitCursor = direction === 1 ? matches.find(index => index > this.commitCursor) ?? matches[0]!
      : matches.slice().reverse().find(index => index < this.commitCursor) ?? matches.at(-1)!;
    this.notice = '';
  }
}

const laneColors = [c.cyan, c.violet, c.green, c.yellow, c.blue];
const synchronizedMarker = () => `${c.cyan('L')}${c.dim('/')}${c.violet('R')}`;
function topology(prefix: string, commit: GraphCommit | undefined, head: boolean, skip: number): string {
  return [...prefix].slice(skip).map((char, index) => {
    const color = laneColors[Math.floor((index + skip) / 2) % laneColors.length]!;
    if (char === '*') return (head ? c.green : color)(commit && commit.parents.length > 1 ? '◆' : '●');
    const symbol: Record<string, string> = {'|': '│', '/': '╱', '\\': '╲', '_': '─', '-': '─'};
    return color(symbol[char] || char);
  }).join('');
}

interface Decorations {branches: Map<string, {locals: string[]; remote?: string}>; tags: Map<string, string[]>}
function tagNames(commit: GraphCommit, data: GraphData, decorations: Decorations): string[] {
  if (data.tags) return decorations.tags.get(commit.sha) || [];
  return [...commit.decorations.matchAll(/(?:^|, )tag: ([^,]+)/g)].map(match => match[1]!);
}

function badges(commit: GraphCommit, data: GraphData, decorations: Decorations): string {
  const branches = decorations.branches.get(commit.sha);
  const names = [...(commit.sha === data.headSha ? ['HEAD'] : []), ...(branches?.locals || []),
    ...(!branches?.locals.length && branches?.remote ? [branches.remote] : [])];
  const tags = tagNames(commit, data, decorations);
  return (tags.length ? c.yellow(`[${tags.map(tag => `tag:${safe(tag)}`).join(' · ')}]`) + ' ' : '') + (names.length ? c.violet(`[${names.map(safe).join(' · ')}]`) + ' ' : '');
}

function graphLine(row: GraphRow, data: GraphData, commits: Map<string, GraphCommit>, horizontal: number, decorations: Decorations): string {
  const commit = row.sha ? commits.get(row.sha) : undefined;
  const prefix = topology(row.graph, commit, row.sha === data.headSha, horizontal);
  if (!commit) return prefix;
  const metadata = `${c.green(commit.shortSha)} ${badges(commit, data, decorations)}${safe(commit.subject)} ${c.dim(`· ${safe(commit.author)} · ${commit.date.slice(0, 10)}`)}`;
  // Horizontal scrolling skips graph lanes first, then the readable metadata.
  const skip = Math.max(0, horizontal - row.graph.length);
  if (!skip) return prefix + metadata;
  return plain(metadata).slice(skip);
}

export function renderGraph(browser: GraphBrowser, size: number, height: number, repoLabel: string, mouse?: MouseMap, protectedBranches: readonly string[] = []): string[] {
  const {data} = browser;
  const leftSize = panelWidth(size, .29, 23, 36), rightSize = size - leftSize - 1;
  const infoHeight = height >= 15 ? 6 : 0;
  const timelineHeight = height - (infoHeight ? infoHeight - 1 : 0);
  const allOptions = browser.options;
  const decorations: Decorations = {branches: new Map(), tags: new Map()};
  for (const tag of data.tags || []) {
    const names = decorations.tags.get(tag.sha) || []; names.push(tag.name); decorations.tags.set(tag.sha, names);
  }
  const localByName = new Map<string, GraphBranch>(), remoteByName = new Map<string, GraphBranch>();
  const localByUpstream = new Map<string, GraphBranch>(), remotesByShortName = new Map<string, GraphBranch[]>();
  for (const branch of data.branches) {
    const badge = decorations.branches.get(branch.sha) || {locals: []};
    if (branch.kind === 'local' && badge.locals.length < 2) badge.locals.push(branch.name);
    else if (branch.kind === 'remote' && !badge.remote) badge.remote = branch.name;
    decorations.branches.set(branch.sha, badge);
    if (branch.kind === 'local') { localByName.set(branch.name, branch); if (branch.upstream) localByUpstream.set(branch.upstream, branch); }
    else {
      remoteByName.set(branch.name, branch);
      if (branch.remote) { const name = branch.name.slice(branch.remote.length + 1); remotesByShortName.set(name, [...(remotesByShortName.get(name) || []), branch]); }
    }
  }
  browser.branchCursor = Math.max(0, Math.min(browser.branchCursor, allOptions.length - 1));
  const options = browser.branchViewport.show(allOptions, browser.branchCursor, Math.max(1, height - 6));
  mouse?.add(0, 0, leftSize, height, () => { browser.focus = 0; }, delta => { browser.focus = 0; browser.move(delta * 3); });
  mouse?.add(leftSize + 1, 0, rightSize, height, () => { browser.focus = 1; }, delta => { browser.focus = 1; browser.move(delta * 3); });
  const branchRows = options.map(({item, index}, row) => {
    mouse?.add(2, row + 3, leftSize - 4, 1, async event => {
      const focused = browser.focus === 0 && browser.branchCursor === index;
      browser.focus = 0; browser.branchCursor = index;
      if (event.double && focused) await mouse.key('Enter');
    });
    const selected = item.ref === data.ref || !!(data.ref && item.refs?.includes(data.ref));
    const type = !item.branch ? c.dim('◎') : item.remotes?.length ? synchronizedMarker() : item.branch.kind === 'local' ? c.cyan('L') : c.violet('R');
    const head = item.branch?.current ? c.bold(c.red(' HEAD')) : '';
    const name = item.branch?.kind === 'remote' && item.branch.remote ? item.name.slice(item.branch.remote.length + 1) : item.name;
    const tint = item.branch && isProtectedBranch(name, protectedBranches) ? c.yellow : item.remotes?.length ? c.green : item.branch?.kind === 'local' ? c.cyan : item.branch?.kind === 'remote' ? c.violet : c.muted;
    const branch = item.branch;
    const peer = branch?.kind === 'remote' ? localByUpstream.get(branch.name) || localByName.get(name) : branch?.upstream ? remoteByName.get(branch.upstream) : undefined;
    const different = branch ? peer ? peer.sha !== branch.sha : branch.kind === 'local' && !branch.upstream && (remotesByShortName.get(name) || []).some(remote => remote.sha !== branch.sha) : false;
    const text = branch ? branchLabel(item.name, branch, data.dirty || 0, isProtectedBranch(name, protectedBranches), tint, different) : tint(safe(item.name));
    const line = `${index === browser.branchCursor ? '›' : ' '} ${selected ? '●' : '○'} ${type} ${text}${head}`;
    return index === browser.branchCursor && browser.focus === 0 ? surface(fit(line, leftSize - 4), 24) : line;
  });
  while (branchRows.length < height - 6) branchRows.push('');
  const option = allOptions[browser.branchCursor] || allOptions[0]!, picked = option.branch;
  const remoteNames = option.remotes?.map(remote => remote.name).join(', ');
  const branchFooter = picked ? t`↑${picked.ahead} ↓${picked.behind}${picked.current && data.dirty ? t` · ${data.dirty} thay đổi` : ''} · ${remoteNames || picked.upstream || t('không upstream')}` : t`${c.cyan('L local')} ${c.violet('R remote')} ${synchronizedMarker()} đồng nhất`;
  const left = panel(t('BRANCHES · chọn để lọc graph'), [c.muted(browser.branchQuery ? t`Tìm: ${safe(browser.branchQuery)}` : t`v loại: ${browser.branchMode.toUpperCase()}`),
    ...branchRows, c.dim(branchFooter), c.cyan(t('Enter mở · / tìm · a tất cả'))], leftSize, height, browser.focus === 0);

  const count = Math.max(1, timelineHeight - 5);
  const commits = new Map(data.commits.map(commit => [commit.sha, commit]));
  const rows = browser.graphViewport.show(data.rows, browser.rowCursor, count).map(({item}, row) => {
    if (item.sha) mouse?.add(leftSize + 3, row + 3, rightSize - 4, 1, async event => {
      const focused = browser.focus === 1 && browser.selectedCommit?.sha === item.sha;
      browser.focus = 1; browser.commitCursor = data.commits.findIndex(commit => commit.sha === item.sha);
      if (event.double && focused) await mouse.key('Enter');
    });
    const text = graphLine(item, data, commits, browser.horizontal, decorations);
    return item.sha && item.sha === browser.selectedCommit?.sha && browser.focus === 1 ? surface(fit(text, rightSize - 4), 24) : text;
  });
  if (!rows.length) rows.push(c.muted(t('Repo chưa có commit.')));
  while (rows.length < count) rows.push('');
  const scope = data.ref ? data.branches.find(b => b.ref === data.ref)?.name || data.ref : t('tất cả branch');
  const age = data.readAt ? Math.max(0, Math.floor((Date.now() - Date.parse(data.readAt)) / 1000)) : 0;
  const legend = `${c.cyan('● commit')} ${c.yellow('◆ merge · tag')} ${c.green('HEAD')} · ${safe(data.filePath || scope)} · ${age}s`;
  const footer = browser.notice || (browser.commitQuery ? t`Tìm: ${browser.commitQuery} · ${browser.matches.length} khớp · n/N tiếp/trước`
    : t`${data.commits.length} commit${data.limited ? t(' · + tải thêm') : ''} · Tab cột · Enter chi tiết · t tag`);
  let right = panel(`GIT GRAPH · ${safe(repoLabel)}`, [legend, ...rows, c.muted(safe(footer))], rightSize, timelineHeight, browser.focus === 1);
  if (infoHeight) {
    const commit = browser.selectedCommit;
    const tags = commit ? tagNames(commit, data, decorations) : [];
    const preview = commit ? [c.bold(safe(commit.subject)), c.muted(`${safe(commit.author)} · ${commit.date.slice(0, 19).replace('T', ' ')}`),
      tags.length ? c.yellow(t`Tags: ${tags.map(safe).join(' · ')} · t chi tiết`) : `${c.green(commit.shortSha)} ${c.dim(`· ${commit.parents.length} parent${commit.parents.length > 1 ? 's · merge' : ''}`)} ${c.violet(safe(commit.decorations))}`]
      : [c.muted(t('Chọn commit để xem thông tin.')), '', t('Tab chuyển sang lịch sử commit.')];
    right = stackPanels([right, panel(t('COMMIT PREVIEW · Enter xem đầy đủ'), preview, rightSize, infoHeight)], browser.focus === 1);
  }
  return joinColumns([left, right]);
}

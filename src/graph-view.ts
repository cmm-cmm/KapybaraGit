import type {GraphBranch, GraphCommit, GraphData, GraphRow} from './git-graph.ts';
import {color as c, fit, joinColumns, panel, safe, stackPanels, viewport} from './screen.ts';
import type {MouseMap} from './mouse.ts';

interface BranchOption {ref?: string; name: string; branch?: GraphBranch}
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

  constructor(data: GraphData) { this.data = data; }
  get options(): BranchOption[] {
    const query = this.branchQuery.toLocaleLowerCase();
    return [{name: 'Tất cả branch'}, ...this.data.branches.filter(b => (this.branchMode === 'all' || this.branchMode === b.kind) &&
      (!query || b.name.toLocaleLowerCase().includes(query))).map(branch => ({ref: branch.ref, name: branch.name, branch}))];
  }
  get selectedBranch(): BranchOption { return this.options[this.branchCursor] || this.options[0]!; }
  get selectedCommit(): GraphCommit | undefined { return this.data.commits[this.commitCursor]; }
  get rowCursor(): number { return Math.max(0, this.data.rows.findIndex(row => row.sha === this.selectedCommit?.sha)); }
  get matches(): number[] {
    const query = this.commitQuery.toLocaleLowerCase();
    if (!query) return [];
    return this.data.commits.flatMap((commit, index) => `${commit.sha} ${commit.subject} ${commit.author} ${commit.decorations}`.toLocaleLowerCase().includes(query) ? [index] : []);
  }
  replace(data: GraphData, preserveCommit = false) {
    const sha = preserveCommit ? this.selectedCommit?.sha : undefined;
    this.data = data;
    this.commitCursor = sha ? Math.max(0, data.commits.findIndex(commit => commit.sha === sha)) : 0;
    this.branchCursor = Math.min(this.branchCursor, this.options.length - 1);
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
      else this.notice = query ? 'Không tìm thấy commit phù hợp.' : '';
    }
  }
  nextMatch(direction: 1 | -1) {
    const matches = this.matches;
    if (!matches.length) { this.notice = 'Nhấn / để tìm SHA, message, tác giả hoặc tên branch.'; return; }
    this.commitCursor = direction === 1 ? matches.find(index => index > this.commitCursor) ?? matches[0]!
      : matches.slice().reverse().find(index => index < this.commitCursor) ?? matches.at(-1)!;
    this.notice = '';
  }
}

const laneColors = [c.cyan, c.violet, c.green, c.yellow, c.blue];
function topology(prefix: string, commit: GraphCommit | undefined, head: boolean, skip: number): string {
  return [...prefix].slice(skip).map((char, index) => {
    const color = laneColors[Math.floor((index + skip) / 2) % laneColors.length]!;
    if (char === '*') return (head ? c.green : color)(commit && commit.parents.length > 1 ? '◆' : '●');
    const symbol: Record<string, string> = {'|': '│', '/': '╱', '\\': '╲', '_': '─', '-': '─'};
    return color(symbol[char] || char);
  }).join('');
}

function badges(commit: GraphCommit, data: GraphData): string {
  const locals = data.branches.filter(b => b.sha === commit.sha && b.kind === 'local');
  const remote = data.branches.find(b => b.sha === commit.sha && b.kind === 'remote');
  const names = [...(commit.sha === data.headSha ? ['HEAD'] : []), ...locals.slice(0, 2).map(b => b.name),
    ...(!locals.length && remote ? [remote.name] : [])];
  const tag = commit.decorations.match(/(?:^|, )tag: ([^,]+)/)?.[1];
  if (tag) names.push(`tag:${tag}`);
  return names.length ? c.violet(`[${names.map(safe).join(' · ')}]`) + ' ' : '';
}

function graphLine(row: GraphRow, data: GraphData, commits: Map<string, GraphCommit>, horizontal: number): string {
  const commit = row.sha ? commits.get(row.sha) : undefined;
  const prefix = topology(row.graph, commit, row.sha === data.headSha, horizontal);
  if (!commit) return prefix;
  const metadata = `${c.green(commit.shortSha)} ${badges(commit, data)}${safe(commit.subject)} ${c.dim(`· ${safe(commit.author)} · ${commit.date.slice(0, 10)}`)}`;
  // Horizontal scrolling skips graph lanes first, then the readable metadata.
  const skip = Math.max(0, horizontal - row.graph.length);
  if (!skip) return prefix + metadata;
  const unstyled = `${commit.shortSha} ${commit.decorations ? `[${commit.decorations}] ` : ''}${commit.subject} · ${commit.author} · ${commit.date.slice(0, 10)}`;
  return safe(unstyled).slice(skip);
}

export function renderGraph(browser: GraphBrowser, size: number, height: number, repoLabel: string, mouse?: MouseMap): string[] {
  const {data} = browser;
  const leftSize = Math.max(23, Math.min(36, Math.floor(size * .29))), rightSize = size - leftSize - 1;
  const infoHeight = height >= 15 ? 6 : 0;
  const timelineHeight = height - (infoHeight ? infoHeight - 1 : 0);
  browser.branchCursor = Math.max(0, Math.min(browser.branchCursor, browser.options.length - 1));
  const options = viewport(browser.options, browser.branchCursor, Math.max(1, height - 6));
  mouse?.add(0, 0, leftSize, height, () => { browser.focus = 0; }, delta => { browser.focus = 0; browser.move(delta * 3); });
  mouse?.add(leftSize + 1, 0, rightSize, height, () => { browser.focus = 1; }, delta => { browser.focus = 1; browser.move(delta * 3); });
  const branchRows = options.map(({item, index}, row) => {
    mouse?.add(2, row + 3, leftSize - 4, 1, async event => {
      const focused = browser.focus === 0 && browser.branchCursor === index;
      browser.focus = 0; browser.branchCursor = index;
      if (event.double && focused) await mouse.key('Enter');
    });
    const selected = item.ref === data.ref;
    const type = !item.branch ? c.dim('◎') : item.branch.kind === 'local' ? c.cyan('L') : c.violet('R');
    const head = item.branch?.current ? c.green(' HEAD') : '';
    const line = `${index === browser.branchCursor ? '›' : ' '} ${selected ? '●' : '○'} ${type} ${safe(item.name)}${head}`;
    return index === browser.branchCursor && browser.focus === 0 ? c.selected(fit(line, leftSize - 4)) : line;
  });
  while (branchRows.length < height - 6) branchRows.push('');
  const picked = browser.selectedBranch.branch;
  const branchFooter = picked ? `↑${picked.ahead} ↓${picked.behind} · ${picked.upstream || 'không upstream'}` : 'L local · R remote · HEAD hiện tại';
  const left = panel('BRANCHES · chọn để lọc graph', [c.muted(browser.branchQuery ? `Tìm: ${safe(browser.branchQuery)}` : `v loại: ${browser.branchMode.toUpperCase()}`),
    ...branchRows, c.dim(branchFooter), c.cyan('Enter mở · / tìm · a tất cả')], leftSize, height, browser.focus === 0);

  const count = Math.max(1, timelineHeight - 5);
  const commits = new Map(data.commits.map(commit => [commit.sha, commit]));
  const rows = viewport(data.rows, browser.rowCursor, count).map(({item}, row) => {
    if (item.sha) mouse?.add(leftSize + 3, row + 3, rightSize - 4, 1, async event => {
      const focused = browser.focus === 1 && browser.selectedCommit?.sha === item.sha;
      browser.focus = 1; browser.commitCursor = data.commits.findIndex(commit => commit.sha === item.sha);
      if (event.double && focused) await mouse.key('Enter');
    });
    const text = graphLine(item, data, commits, browser.horizontal);
    return item.sha && item.sha === browser.selectedCommit?.sha && browser.focus === 1 ? c.selected(fit(text, rightSize - 4)) : text;
  });
  if (!rows.length) rows.push(c.muted('Repo chưa có commit.'));
  while (rows.length < count) rows.push('');
  const scope = data.ref ? data.branches.find(b => b.ref === data.ref)?.name || data.ref : 'tất cả branch';
  const legend = `${c.cyan('● commit')} ${c.yellow('◆ merge')} ${c.green('HEAD')} · ${safe(scope)}`;
  const footer = browser.notice || (browser.commitQuery ? `Tìm: ${browser.commitQuery} · ${browser.matches.length} khớp · n/N tiếp/trước`
    : `${data.commits.length} commit${data.limited ? ' · + tải thêm' : ''} · Tab cột · Enter chi tiết`);
  let right = panel(`GIT GRAPH · ${safe(repoLabel)}`, [legend, ...rows, c.muted(safe(footer))], rightSize, timelineHeight, browser.focus === 1);
  if (infoHeight) {
    const commit = browser.selectedCommit;
    const preview = commit ? [c.bold(safe(commit.subject)), c.muted(`${safe(commit.author)} · ${commit.date.slice(0, 19).replace('T', ' ')}`),
      `${c.green(commit.shortSha)} ${c.dim(`· ${commit.parents.length} parent${commit.parents.length > 1 ? 's · merge' : ''}`)} ${c.violet(safe(commit.decorations))}`]
      : [c.muted('Chọn commit để xem thông tin.'), '', 'Tab chuyển sang lịch sử commit.'];
    right = stackPanels([right, panel('COMMIT PREVIEW · Enter xem đầy đủ', preview, rightSize, infoHeight)], browser.focus === 1);
  }
  return joinColumns([left, right]);
}

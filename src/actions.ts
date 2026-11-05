import {text} from './ui-text.ts';
import {queryMatcher} from './search.ts';
export type ActionContext = 'workspace' | 'graph' | 'commit' | 'settings' | 'logs' | 'workers' | 'tools' | 'working' | 'conflicts' | 'stash' | 'reflog' | 'worktrees' | 'submodules' | 'tags';
export interface Action {id: string; key: string; label: string; contexts: readonly ActionContext[]; group: 'navigate' | 'inspect' | 'write' | 'app'}
const tools: ActionContext[] = ['working', 'conflicts', 'stash', 'reflog', 'worktrees', 'submodules', 'tags'];
const all: ActionContext[] = ['workspace', 'graph', 'commit', 'settings', 'logs', 'workers', 'tools', ...tools];
const graph: ActionContext[] = ['graph'];
export const actions: readonly Action[] = [
  ...([['workspace', 'Workspace'], ['graph', 'Branch'], ['logs', 'Logs'], ['workers', 'Workers'], ['settings', 'Settings']] as const).map(([page, label], i): Action => ({id: `page.${page}`, key: String(i + 1), label, contexts: all, group: 'navigate'})),
  {id: 'branch.create', key: 'b', label: text('branch.create'), contexts: graph, group: 'write'},
  {id: 'branch.delete', key: 'x', label: text('branch.delete'), contexts: graph, group: 'write'},
  {id: 'branch.rename', key: 'R', label: text('branch.rename'), contexts: graph, group: 'write'},
  {id: 'branch.info', key: 'i', label: text('branch.info'), contexts: graph, group: 'inspect'},
  {id: 'branch.commit', key: 'C', label: text('branch.commit'), contexts: graph, group: 'write'},
  {id: 'branch.pull', key: 'f', label: text('branch.pull'), contexts: graph, group: 'write'},
  {id: 'branch.push', key: 'I', label: text('branch.push'), contexts: graph, group: 'write'},
  {id: 'tag.create', key: 'c', label: text('tag.create'), contexts: graph, group: 'write'},
  {id: 'tag.delete', key: 'd', label: text('tag.delete'), contexts: graph, group: 'write'},
  {id: 'tag.push', key: 'p', label: text('tag.push'), contexts: graph, group: 'write'},
  {id: 'tag.info', key: 't', label: text('tag.info'), contexts: graph, group: 'inspect'},
  {id: 'tags.list', key: 'T', label: text('tags.list'), contexts: ['graph', 'workspace'], group: 'inspect'},
  {id: 'compare.mark', key: 'u', label: text('compare.mark'), contexts: graph, group: 'inspect'},
  {id: 'compare.open', key: 'o', label: text('compare.open'), contexts: graph, group: 'inspect'},
  {id: 'history.path', key: 'F', label: text('history.path'), contexts: graph, group: 'inspect'},
  {id: 'history.workflow', key: 'M', label: text('history.workflow'), contexts: graph, group: 'write'},
  {id: 'history.copy', key: 'y', label: text('history.copy'), contexts: graph, group: 'inspect'},
  {id: 'history.pr', key: 'P', label: text('history.pr'), contexts: graph, group: 'inspect'},
  {id: 'diff.word', key: 'v', label: text('diff.word'), contexts: ['commit'], group: 'inspect'},
  {id: 'diff.external', key: 'E', label: text('diff.external'), contexts: ['commit'], group: 'inspect'},
  {id: 'graph.next', key: 'n', label: text('graph.next'), contexts: graph, group: 'inspect'},
  {id: 'graph.previous', key: 'N', label: text('graph.previous'), contexts: graph, group: 'inspect'},
  {id: 'graph.all', key: 'a', label: text('graph.all'), contexts: graph, group: 'inspect'},
  {id: 'graph.mode', key: 'v', label: text('graph.mode'), contexts: graph, group: 'inspect'},
  {id: 'graph.search', key: '/', label: text('graph.search'), contexts: graph, group: 'inspect'},
  {id: 'app.diagnostics', key: 'D', label: text('app.diagnostics'), contexts: all, group: 'app'},
  {id: 'app.custom', key: ':', label: text('app.custom'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'settings.export', key: 'x', label: text('settings.export'), contexts: ['settings'], group: 'app'},
  {id: 'settings.import', key: 'I', label: text('settings.import'), contexts: ['settings'], group: 'app'},
  {id: 'settings.savePreset', key: 's', label: text('settings.savePreset'), contexts: ['settings'], group: 'app'},
  {id: 'settings.loadPreset', key: 'l', label: text('settings.loadPreset'), contexts: ['settings'], group: 'app'},
  {id: 'settings.keys', key: 'K', label: text('settings.keys'), contexts: ['settings'], group: 'app'},
  {id: 'settings.refresh', key: 'v', label: text('settings.refresh'), contexts: ['settings'], group: 'app'},
  {id: 'settings.workers', key: 'w', label: text('settings.workers'), contexts: ['settings'], group: 'app'},
  {id: 'settings.target', key: 't', label: text('settings.target'), contexts: ['settings'], group: 'app'},
  {id: 'settings.repoTarget', key: 'b', label: text('settings.repoTarget'), contexts: ['settings'], group: 'app'},
  {id: 'settings.protected', key: 'p', label: text('settings.protected'), contexts: ['settings'], group: 'app'},
  {id: 'settings.cache', key: 'c', label: text('settings.cache'), contexts: ['settings'], group: 'app'},
  {id: 'settings.mouse', key: 'm', label: text('settings.mouse'), contexts: ['settings'], group: 'app'},
  {id: 'settings.askPush', key: 'a', label: text('settings.askPush'), contexts: ['settings'], group: 'app'},
  {id: 'settings.identity', key: 'd', label: text('settings.identity'), contexts: ['settings'], group: 'app'},
  {id: 'tools.diff', key: 'Enter', label: text('tools.diff'), contexts: tools, group: 'inspect'},
  {id: 'tools.stage', key: 's', label: text('tools.stage'), contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.unstage', key: 'u', label: text('tools.unstage'), contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.hunk', key: 'h', label: text('tools.hunk'), contexts: ['working'], group: 'write'},
  {id: 'tools.commit', key: 'c', label: text('tools.commit'), contexts: ['working'], group: 'write'},
  {id: 'tools.saveStash', key: 'S', label: text('tools.saveStash'), contexts: ['working'], group: 'write'},
  {id: 'tools.index', key: 'v', label: text('tools.index'), contexts: ['working'], group: 'inspect'},
  {id: 'tools.conflicts', key: 'f', label: text('tools.conflicts'), contexts: ['working'], group: 'inspect'},
  {id: 'tools.editor', key: 'e', label: text('tools.editor'), contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.workflow', key: 'm', label: text('tools.workflow'), contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.stashApply', key: 'a', label: text('tools.stashApply'), contexts: ['stash'], group: 'write'},
  {id: 'tools.stashPop', key: 'p', label: text('tools.stashPop'), contexts: ['stash'], group: 'write'},
  {id: 'tools.stashDrop', key: 'd', label: text('tools.stashDrop'), contexts: ['stash'], group: 'write'},
  {id: 'tools.stashNew', key: 'n', label: text('tools.stashNew'), contexts: ['stash'], group: 'write'},
  {id: 'tools.recover', key: 'b', label: text('tools.recover'), contexts: ['reflog'], group: 'write'},
  {id: 'tools.worktreeAdd', key: 'n', label: text('tools.worktreeAdd'), contexts: ['worktrees'], group: 'write'},
  {id: 'tools.worktreeRemove', key: 'd', label: text('tools.worktreeRemove'), contexts: ['worktrees'], group: 'write'},
  {id: 'tools.submoduleUpdate', key: 'u', label: text('tools.submoduleUpdate'), contexts: ['submodules'], group: 'write'},
  {id: 'tools.tagDelete', key: 'd', label: text('tools.tagDelete'), contexts: ['tags'], group: 'write'},
  {id: 'tools.tagPush', key: 'p', label: text('tools.tagPush'), contexts: ['tags'], group: 'write'},
  {id: 'tools.search', key: '/', label: text('tools.search'), contexts: tools, group: 'inspect'},
  {id: 'tools.select', key: 'Space', label: 'Chọn/bỏ file', contexts: ['working', 'conflicts'], group: 'inspect'},
  {id: 'worktree.open', key: 'z', label: text('worktree.open'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'stash.open', key: 'S', label: text('stash.open'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'reflog.open', key: 'G', label: text('reflog.open'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'worktrees.open', key: 'W', label: text('worktrees.open'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'submodules.open', key: 'U', label: text('submodules.open'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'repo.overview', key: 'Enter', label: text('repo.overview'), contexts: ['workspace'], group: 'navigate'},
  {id: 'repo.menu', key: 'o', label: text('repo.menu'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.merge', key: 'm', label: text('repo.merge'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.mergeChecked', key: 'b', label: text('repo.mergeChecked'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.mergeAll', key: 'B', label: text('repo.mergeAll'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.fetchAll', key: 'F', label: text('repo.fetchAll'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.sync', key: 'f', label: text('repo.sync'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.pull', key: 'p', label: text('repo.pull'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.push', key: 'P', label: text('repo.push'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.add', key: 'a', label: text('repo.add'), contexts: ['workspace'], group: 'app'},
  {id: 'repo.search', key: '/', label: text('repo.search'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.scan', key: 's', label: text('repo.scan'), contexts: ['workspace'], group: 'app'},
  {id: 'repo.info', key: 'i', label: text('repo.info'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.edit', key: 'e', label: text('repo.edit'), contexts: ['workspace'], group: 'app'},
  {id: 'repo.target', key: 't', label: text('repo.target'), contexts: ['workspace'], group: 'app'},
  {id: 'repo.remove', key: 'x', label: text('repo.remove'), contexts: ['workspace'], group: 'app'},
  {id: 'repo.abort', key: 'A', label: text('repo.abort'), contexts: ['workspace'], group: 'write'},
  {id: 'repo.connection', key: 'c', label: text('repo.connection'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.connections', key: 'C', label: text('repo.connections'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.graph', key: 'g', label: text('repo.graph'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.openFolder', key: 'O', label: text('repo.openFolder'), contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'repo.choose', key: 'e', label: text('repo.choose'), contexts: graph, group: 'navigate'},
  {id: 'repo.previous', key: '[', label: text('repo.previous'), contexts: graph, group: 'navigate'},
  {id: 'repo.next', key: ']', label: text('repo.next'), contexts: graph, group: 'navigate'},
  {id: 'repo.logs', key: 'L', label: text('repo.logs'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.allLogs', key: 'l', label: text('repo.allLogs'), contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.workers', key: 'w', label: text('repo.workers'), contexts: ['workspace'], group: 'inspect'},
  {id: 'worker.details', key: 'Enter', label: text('worker.details'), contexts: ['workers'], group: 'inspect'},
  {id: 'logs.repo', key: 'r', label: text('logs.repo'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.level', key: 'v', label: text('logs.level'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.errors', key: 'e', label: text('logs.errors'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.session', key: 's', label: text('logs.session'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.live', key: 'f', label: text('logs.live'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.search', key: '/', label: text('logs.search'), contexts: ['logs'], group: 'inspect'},
  {id: 'logs.storage', key: 'p', label: text('logs.storage'), contexts: ['logs'], group: 'inspect'},
  {id: 'diff.search', key: '/', label: text('diff.search'), contexts: ['commit'], group: 'inspect'},
  {id: 'diff.info', key: 'i', label: text('diff.info'), contexts: ['commit'], group: 'inspect'},
  {id: 'view.refresh', key: 'r', label: text('view.refresh'), contexts: ['workspace', 'graph', 'commit', 'tools', ...tools], group: 'inspect'},
  {id: 'app.commands', key: 'Ctrl+P', label: text('app.commands'), contexts: all, group: 'app'},
  {id: 'app.help', key: '?', label: text('app.help'), contexts: all, group: 'app'},
  {id: 'app.back', key: 'Esc', label: text('app.back'), contexts: all, group: 'navigate'},
  {id: 'app.quit', key: 'q', label: text('app.quit'), contexts: all, group: 'app'},
];
export interface ActionState {context: ActionContext; hasRepo: boolean; hasCommit?: boolean; localBranch?: boolean; protected?: boolean; currentBranch?: boolean; hasTags?: boolean; busy?: boolean; worktree?: string; merged?: boolean}
export function disabledReason(action: Action, state: ActionState): string {
  if (['repo.openFolder', 'repo.pull', 'repo.push'].includes(action.id) && !state.hasRepo) return 'Chưa chọn repository.';
  if (action.id === 'repo.push' && state.protected) return 'Branch được bảo vệ: chỉ xem hoặc pull.';
  if (state.busy && action.group === 'write') return 'Đang có tác vụ Git; chờ hoàn tất.';
  if (action.id.startsWith('tools.') && action.group === 'write' && state.context !== 'tags' && state.protected) return 'Branch hiện tại được bảo vệ, chỉ xem hoặc pull.';
  if (['branch.', 'tag.', 'tags.', 'compare.', 'history.', 'worktree.', 'stash.', 'reflog.', 'worktrees.', 'submodules.'].some(prefix => action.id.startsWith(prefix)) && !state.hasRepo) return 'Chưa chọn repository.';
  if (['branch.delete', 'branch.rename'].includes(action.id)) {
    if (!state.localBranch) return 'Chọn branch local (L hoặc L/R).';
    if (state.protected) return 'Nhánh được bảo vệ, chỉ đọc.';
    if (state.currentBranch) return 'Branch đang checkout; chọn branch khác.';
    if (state.worktree) return `Branch đang dùng ở worktree: ${state.worktree}`;
    if (action.id === 'branch.delete' && state.merged === false) return 'Branch chưa merge đầy đủ; không xóa cưỡng bức.';
  }
  if (['branch.pull', 'branch.push'].includes(action.id)) {
    if (!state.localBranch) return 'Chọn branch local (L hoặc L/R).';
    if (action.id === 'branch.push' && state.protected) return 'Branch được bảo vệ: chỉ xem hoặc pull.';
  }
  if (['tag.create', 'compare.mark', 'compare.open'].includes(action.id) && !state.hasCommit) return 'Chưa có commit được chọn.';
  if (['tag.delete', 'tag.push'].includes(action.id) && !state.hasTags) return 'Commit đang chọn chưa có tag.';
  return '';
}
export function contextActions(context: ActionContext, query = ''): readonly Action[] {
  const matches = queryMatcher(query);
  return actions.filter(action => action.contexts.includes(context) && matches(`${action.id} ${action.label} ${action.key}`));
}
export function actionButtons(context: ActionContext, focus = 0): {key: string; label: string}[] {
  const ids = context === 'workspace' ? ['repo.overview', 'repo.menu', 'repo.pull', 'repo.push', 'repo.merge', 'repo.mergeAll', 'repo.fetchAll', 'repo.sync', 'repo.openFolder', 'repo.add']
    : context === 'graph' ? focus === 0 ? ['branch.commit', 'branch.pull', 'branch.push', 'branch.create', 'branch.delete', 'branch.info', 'repo.openFolder']
      : ['branch.commit', 'tag.create', 'tag.delete', 'tag.push', 'tag.info', 'compare.mark', 'compare.open', 'history.workflow']
    : context === 'settings' ? ['settings.export', 'settings.import', 'settings.savePreset', 'settings.loadPreset', 'settings.keys', 'settings.refresh'] : context === 'workers' ? ['worker.details'] : [];
  const shortLabels: Record<string, string> = {'repo.openFolder': text('repo.openFolder.short'), 'repo.overview': text('repo.overview.short'), 'repo.menu': text('repo.menu.short'), 'repo.merge': text('repo.merge.short'), 'repo.pull': 'Pull', 'repo.push': 'Push'};
  return ids.map(id => { const action = actions.find(action => action.id === id)!; return {key: action.key, label: shortLabels[id] || action.label}; });
}

export function validateBindings(value: unknown): Record<string, string> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Keybindings phải là object action ID → phím.');
  const result: Record<string, string> = {};
  for (const [id, key] of Object.entries(value)) {
    const action = actions.find(action => action.id === id);
    if (!action || action.group === 'navigate' || id === 'app.quit' || id === 'app.commands') throw new Error(`Không thể thay đổi phím cố định hoặc action không tồn tại: ${id}`);
    if (typeof key !== 'string' || !/^[A-Za-z!@#$%^&*()_+=;:,.<>?/-]$/.test(key) || ['q', '?'].includes(key)) throw new Error(`Phím không hợp lệ: ${id}`);
    result[id] = key;
  }
  for (const context of all) {
    const used = new Map<string, string>();
    for (const action of contextActions(context)) {
      const key = result[action.id] || action.key;
      if (used.has(key)) throw new Error(`Trùng phím ${key} trong ${context}: ${used.get(key)} / ${action.id}`);
      used.set(key, action.id);
    }
  }
  return result;
}

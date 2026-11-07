import {text} from './ui-text.ts';
import {queryMatcher} from './search.ts';
import {t} from './i18n.ts';
export type ActionContext = 'workspace' | 'graph' | 'commit' | 'settings' | 'logs' | 'workers' | 'tools' | 'working' | 'conflicts' | 'stash' | 'reflog' | 'worktrees' | 'submodules' | 'tags';
export interface Action {id: string; key: string; label: string; contexts: readonly ActionContext[]; group: 'navigate' | 'inspect' | 'write' | 'app'}
const tools: ActionContext[] = ['working', 'conflicts', 'stash', 'reflog', 'worktrees', 'submodules', 'tags'];
const all: ActionContext[] = ['workspace', 'graph', 'commit', 'settings', 'logs', 'workers', 'tools', ...tools];
const graph: ActionContext[] = ['graph'];
export const actions: readonly Action[] = [
  ...([['workspace', 'Workspace'], ['graph', 'Branch'], ['logs', 'Logs'], ['workers', 'Workers'], ['settings', 'Settings']] as const).map(([page, label], i): Action => ({id: `page.${page}`, key: String(i + 1), label, contexts: all, group: 'navigate'})),
  {id: 'branch.create', key: 'b', get label() { return text('branch.create'); }, contexts: graph, group: 'write'},
  {id: 'branch.delete', key: 'x', get label() { return text('branch.delete'); }, contexts: graph, group: 'write'},
  {id: 'branch.rename', key: 'R', get label() { return text('branch.rename'); }, contexts: graph, group: 'write'},
  {id: 'branch.info', key: 'i', get label() { return text('branch.info'); }, contexts: graph, group: 'inspect'},
  {id: 'branch.commit', key: 'C', get label() { return text('branch.commit'); }, contexts: graph, group: 'write'},
  {id: 'branch.pull', key: 'f', get label() { return text('branch.pull'); }, contexts: graph, group: 'write'},
  {id: 'branch.push', key: 'I', get label() { return text('branch.push'); }, contexts: graph, group: 'write'},
  {id: 'tag.create', key: 'c', get label() { return text('tag.create'); }, contexts: graph, group: 'write'},
  {id: 'tag.delete', key: 'd', get label() { return text('tag.delete'); }, contexts: graph, group: 'write'},
  {id: 'tag.push', key: 'p', get label() { return text('tag.push'); }, contexts: graph, group: 'write'},
  {id: 'tag.info', key: 't', get label() { return text('tag.info'); }, contexts: graph, group: 'inspect'},
  {id: 'tags.list', key: 'T', get label() { return text('tags.list'); }, contexts: ['graph', 'workspace'], group: 'inspect'},
  {id: 'compare.mark', key: 'u', get label() { return text('compare.mark'); }, contexts: graph, group: 'inspect'},
  {id: 'compare.open', key: 'o', get label() { return text('compare.open'); }, contexts: graph, group: 'inspect'},
  {id: 'history.path', key: 'F', get label() { return text('history.path'); }, contexts: graph, group: 'inspect'},
  {id: 'history.workflow', key: 'M', get label() { return text('history.workflow'); }, contexts: graph, group: 'write'},
  {id: 'history.copy', key: 'y', get label() { return text('history.copy'); }, contexts: graph, group: 'inspect'},
  {id: 'history.pr', key: 'P', get label() { return text('history.pr'); }, contexts: graph, group: 'inspect'},
  {id: 'diff.word', key: 'v', get label() { return text('diff.word'); }, contexts: ['commit'], group: 'inspect'},
  {id: 'diff.external', key: 'E', get label() { return text('diff.external'); }, contexts: ['commit'], group: 'inspect'},
  {id: 'graph.next', key: 'n', get label() { return text('graph.next'); }, contexts: ['graph', 'commit'], group: 'inspect'},
  {id: 'graph.previous', key: 'N', get label() { return text('graph.previous'); }, contexts: ['graph', 'commit'], group: 'inspect'},
  {id: 'graph.all', key: 'a', get label() { return text('graph.all'); }, contexts: graph, group: 'inspect'},
  {id: 'graph.mode', key: 'v', get label() { return text('graph.mode'); }, contexts: graph, group: 'inspect'},
  {id: 'graph.search', key: '/', get label() { return text('graph.search'); }, contexts: graph, group: 'inspect'},
  {id: 'app.diagnostics', key: 'D', get label() { return text('app.diagnostics'); }, contexts: all, group: 'app'},
  {id: 'app.custom', key: ':', get label() { return text('app.custom'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'settings.export', key: 'x', get label() { return text('settings.export'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.import', key: 'I', get label() { return text('settings.import'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.savePreset', key: 's', get label() { return text('settings.savePreset'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.loadPreset', key: 'l', get label() { return text('settings.loadPreset'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.keys', key: 'K', get label() { return text('settings.keys'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.refresh', key: 'v', get label() { return text('settings.refresh'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.workers', key: 'w', get label() { return text('settings.workers'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.target', key: 't', get label() { return text('settings.target'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.repoTarget', key: 'b', get label() { return text('settings.repoTarget'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.protected', key: 'p', get label() { return text('settings.protected'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.cache', key: 'c', get label() { return text('settings.cache'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.mouse', key: 'm', get label() { return text('settings.mouse'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.askPush', key: 'a', get label() { return text('settings.askPush'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.language', key: 'n', get label() { return t('Ngôn ngữ / Language'); }, contexts: ['settings'], group: 'app'},
  {id: 'settings.identity', key: 'd', get label() { return text('settings.identity'); }, contexts: ['settings'], group: 'app'},
  {id: 'tools.diff', key: 'Enter', get label() { return text('tools.diff'); }, contexts: tools, group: 'inspect'},
  {id: 'tools.stage', key: 's', get label() { return text('tools.stage'); }, contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.unstage', key: 'u', get label() { return text('tools.unstage'); }, contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.hunk', key: 'h', get label() { return text('tools.hunk'); }, contexts: ['working'], group: 'write'},
  {id: 'tools.commit', key: 'c', get label() { return text('tools.commit'); }, contexts: ['working'], group: 'write'},
  {id: 'tools.saveStash', key: 'S', get label() { return text('tools.saveStash'); }, contexts: ['working'], group: 'write'},
  {id: 'tools.index', key: 'v', get label() { return text('tools.index'); }, contexts: ['working'], group: 'inspect'},
  {id: 'tools.conflicts', key: 'f', get label() { return text('tools.conflicts'); }, contexts: ['working'], group: 'inspect'},
  {id: 'tools.editor', key: 'e', get label() { return text('tools.editor'); }, contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.workflow', key: 'm', get label() { return text('tools.workflow'); }, contexts: ['working', 'conflicts'], group: 'write'},
  {id: 'tools.stashApply', key: 'a', get label() { return text('tools.stashApply'); }, contexts: ['stash'], group: 'write'},
  {id: 'tools.stashPop', key: 'p', get label() { return text('tools.stashPop'); }, contexts: ['stash'], group: 'write'},
  {id: 'tools.stashDrop', key: 'd', get label() { return text('tools.stashDrop'); }, contexts: ['stash'], group: 'write'},
  {id: 'tools.stashNew', key: 'n', get label() { return text('tools.stashNew'); }, contexts: ['stash'], group: 'write'},
  {id: 'tools.recover', key: 'b', get label() { return text('tools.recover'); }, contexts: ['reflog'], group: 'write'},
  {id: 'tools.worktreeAdd', key: 'n', get label() { return text('tools.worktreeAdd'); }, contexts: ['worktrees'], group: 'write'},
  {id: 'tools.worktreeRemove', key: 'd', get label() { return text('tools.worktreeRemove'); }, contexts: ['worktrees'], group: 'write'},
  {id: 'tools.submoduleUpdate', key: 'u', get label() { return text('tools.submoduleUpdate'); }, contexts: ['submodules'], group: 'write'},
  {id: 'tools.tagDelete', key: 'd', get label() { return text('tools.tagDelete'); }, contexts: ['tags'], group: 'write'},
  {id: 'tools.tagPush', key: 'p', get label() { return text('tools.tagPush'); }, contexts: ['tags'], group: 'write'},
  {id: 'tools.search', key: '/', get label() { return text('tools.search'); }, contexts: tools, group: 'inspect'},
  {id: 'tools.select', key: 'Space', get label() { return t('Chọn/bỏ file'); }, contexts: ['working', 'conflicts'], group: 'inspect'},
  {id: 'worktree.open', key: 'z', get label() { return text('worktree.open'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'stash.open', key: 'S', get label() { return text('stash.open'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'reflog.open', key: 'G', get label() { return text('reflog.open'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'worktrees.open', key: 'W', get label() { return text('worktrees.open'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'submodules.open', key: 'U', get label() { return text('submodules.open'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'repo.overview', key: 'Enter', get label() { return text('repo.overview'); }, contexts: ['workspace'], group: 'navigate'},
  {id: 'repo.menu', key: 'o', get label() { return text('repo.menu'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.merge', key: 'm', get label() { return text('repo.merge'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.mergeChecked', key: 'b', get label() { return text('repo.mergeChecked'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.mergeAll', key: 'B', get label() { return text('repo.mergeAll'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.fetchAll', key: 'F', get label() { return text('repo.fetchAll'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.sync', key: 'f', get label() { return text('repo.sync'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.pull', key: 'p', get label() { return text('repo.pull'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.push', key: 'P', get label() { return text('repo.push'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.add', key: 'a', get label() { return text('repo.add'); }, contexts: ['workspace'], group: 'app'},
  {id: 'repo.search', key: '/', get label() { return text('repo.search'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.scan', key: 's', get label() { return text('repo.scan'); }, contexts: ['workspace'], group: 'app'},
  {id: 'repo.attention', key: 'n', get label() { return t('Repo cần chú ý tiếp theo'); }, contexts: ['workspace'], group: 'navigate'},
  {id: 'repo.attentionPrevious', key: 'N', get label() { return t('Repo cần chú ý trước đó'); }, contexts: ['workspace'], group: 'navigate'},
  {id: 'repo.filter', key: 'V', get label() { return t('Lọc repo theo trạng thái'); }, contexts: ['workspace'], group: 'navigate'},
  {id: 'repo.info', key: 'i', get label() { return text('repo.info'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.edit', key: 'e', get label() { return text('repo.edit'); }, contexts: ['workspace'], group: 'app'},
  {id: 'repo.rename', key: 'E', get label() { return text('repo.rename'); }, contexts: ['workspace', 'graph'], group: 'app'},
  {id: 'repo.target', key: 't', get label() { return text('repo.target'); }, contexts: ['workspace'], group: 'app'},
  {id: 'repo.remove', key: 'x', get label() { return text('repo.remove'); }, contexts: ['workspace'], group: 'app'},
  {id: 'repo.abort', key: 'A', get label() { return text('repo.abort'); }, contexts: ['workspace'], group: 'write'},
  {id: 'repo.connection', key: 'c', get label() { return text('repo.connection'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.connections', key: 'C', get label() { return text('repo.connections'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.graph', key: 'g', get label() { return text('repo.graph'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.openFolder', key: 'O', get label() { return text('repo.openFolder'); }, contexts: ['workspace', 'graph'], group: 'inspect'},
  {id: 'repo.choose', key: 'e', get label() { return text('repo.choose'); }, contexts: graph, group: 'navigate'},
  {id: 'repo.previous', key: '[', get label() { return text('repo.previous'); }, contexts: graph, group: 'navigate'},
  {id: 'repo.next', key: ']', get label() { return text('repo.next'); }, contexts: graph, group: 'navigate'},
  {id: 'repo.logs', key: 'L', get label() { return text('repo.logs'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.allLogs', key: 'l', get label() { return text('repo.allLogs'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'repo.workers', key: 'w', get label() { return text('repo.workers'); }, contexts: ['workspace'], group: 'inspect'},
  {id: 'worker.details', key: 'Enter', get label() { return text('worker.details'); }, contexts: ['workers'], group: 'inspect'},
  {id: 'logs.details', key: 'Enter', get label() { return t('Chi tiết log'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.repo', key: 'r', get label() { return text('logs.repo'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.level', key: 'v', get label() { return text('logs.level'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.errors', key: 'e', get label() { return text('logs.errors'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.session', key: 's', get label() { return text('logs.session'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.live', key: 'f', get label() { return text('logs.live'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.search', key: '/', get label() { return text('logs.search'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'logs.storage', key: 'p', get label() { return text('logs.storage'); }, contexts: ['logs'], group: 'inspect'},
  {id: 'diff.open', key: 'Enter', get label() { return t('Mở diff của file'); }, contexts: ['commit'], group: 'inspect'},
  {id: 'diff.search', key: '/', get label() { return text('diff.search'); }, contexts: ['commit'], group: 'inspect'},
  {id: 'diff.info', key: 'i', get label() { return text('diff.info'); }, contexts: ['commit'], group: 'inspect'},
  {id: 'view.refresh', key: 'r', get label() { return text('view.refresh'); }, contexts: ['workspace', 'graph', 'commit', 'tools', ...tools], group: 'inspect'},
  {id: 'app.commands', key: 'Ctrl+P', get label() { return text('app.commands'); }, contexts: all, group: 'app'},
  {id: 'app.help', key: '?', get label() { return text('app.help'); }, contexts: all, group: 'app'},
  {id: 'app.back', key: 'Esc', get label() { return text('app.back'); }, contexts: all, group: 'navigate'},
  {id: 'app.quit', key: 'q', get label() { return text('app.quit'); }, contexts: all, group: 'app'},
];
export interface ActionState {context: ActionContext; hasRepo: boolean; hasCommit?: boolean; localBranch?: boolean; protected?: boolean; currentBranch?: boolean; hasTags?: boolean; busy?: boolean; worktree?: string; merged?: boolean}
export function disabledReason(action: Action, state: ActionState): string {
  if (['repo.openFolder', 'repo.pull', 'repo.push', 'repo.rename'].includes(action.id) && !state.hasRepo) return t('Chưa chọn repository.');
  if (action.id === 'repo.push' && state.protected) return t('Branch được bảo vệ: chỉ xem hoặc pull.');
  if (state.busy && action.group === 'write') return t('Đang có tác vụ Git; chờ hoàn tất.');
  if (action.id.startsWith('tools.') && action.group === 'write' && state.context !== 'tags' && state.protected) return t('Branch hiện tại được bảo vệ, chỉ xem hoặc pull.');
  if (['branch.', 'tag.', 'tags.', 'compare.', 'history.', 'worktree.', 'stash.', 'reflog.', 'worktrees.', 'submodules.'].some(prefix => action.id.startsWith(prefix)) && !state.hasRepo) return t('Chưa chọn repository.');
  if (['branch.delete', 'branch.rename'].includes(action.id)) {
    if (!state.localBranch) return t('Chọn branch local (L hoặc L/R).');
    if (state.protected) return t('Nhánh được bảo vệ, chỉ đọc.');
    if (state.currentBranch) return t('Branch đang checkout; chọn branch khác.');
    if (state.worktree) return t`Branch đang dùng ở worktree: ${state.worktree}`;
    if (action.id === 'branch.delete' && state.merged === false) return t('Branch chưa merge đầy đủ; không xóa cưỡng bức.');
  }
  if (['branch.pull', 'branch.push'].includes(action.id)) {
    if (!state.localBranch) return t('Chọn branch local (L hoặc L/R).');
    if (action.id === 'branch.push' && state.protected) return t('Branch được bảo vệ: chỉ xem hoặc pull.');
  }
  if (['tag.create', 'compare.mark', 'compare.open'].includes(action.id) && !state.hasCommit) return t('Chưa có commit được chọn.');
  if (['tag.delete', 'tag.push'].includes(action.id) && !state.hasTags) return t('Commit đang chọn chưa có tag.');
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
    : context === 'settings' ? ['settings.export', 'settings.import', 'settings.savePreset', 'settings.loadPreset', 'settings.keys', 'settings.refresh', 'settings.language'] : context === 'workers' ? ['worker.details']
    : context === 'logs' ? ['logs.details', 'logs.search', 'logs.repo', 'logs.level', 'logs.errors', 'logs.session', 'logs.live', 'logs.storage']
    : context === 'commit' ? focus === 0 ? ['diff.open', 'diff.search', 'diff.info', 'diff.word', 'diff.external'] : ['diff.search', 'diff.info', 'diff.word', 'diff.external', 'graph.next', 'graph.previous'] : [];
  const shortLabels: Record<string, string> = {'repo.openFolder': text('repo.openFolder.short'), 'repo.overview': text('repo.overview.short'), 'repo.menu': text('repo.menu.short'), 'repo.merge': text('repo.merge.short'), 'repo.pull': 'Pull', 'repo.push': 'Push'};
  return ids.map(id => { const action = actions.find(action => action.id === id)!; return {key: action.key, label: shortLabels[id] || action.label}; });
}

export function validateBindings(value: unknown): Record<string, string> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error(t('Keybindings phải là object action ID → phím.'));
  const result: Record<string, string> = {};
  for (const [id, key] of Object.entries(value)) {
    const action = actions.find(action => action.id === id);
    if (!action || action.group === 'navigate' || id === 'app.quit' || id === 'app.commands') throw new Error(t`Không thể thay đổi phím cố định hoặc action không tồn tại: ${id}`);
    if (typeof key !== 'string' || !/^[A-Za-z!@#$%^&*()_+=;:,.<>?/-]$/.test(key) || ['q', '?'].includes(key)) throw new Error(t`Phím không hợp lệ: ${id}`);
    result[id] = key;
  }
  for (const context of all) {
    const used = new Map<string, string>();
    for (const action of contextActions(context)) {
      const key = result[action.id] || action.key;
      if (used.has(key)) throw new Error(t`Trùng phím ${key} trong ${context}: ${used.get(key)} / ${action.id}`);
      used.set(key, action.id);
    }
  }
  return result;
}

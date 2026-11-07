import {mkdir, readFile, readdir, rename, stat, writeFile} from 'node:fs/promises';
import {existsSync} from 'node:fs';
import {homedir} from 'node:os';
import path from 'node:path';
import {protectedBranchNames, repository} from './git.ts';
import type {Connection} from './git.ts';
import {actions, validateBindings} from './actions.ts';
import {validateCustomCommands} from './custom-commands.ts';
import type {CustomCommand} from './custom-commands.ts';
import {parseLanguage, t} from './i18n.ts';
import type {Language} from './i18n.ts';

export interface RepoContext {checked: boolean; selected: string[]; known: string[]}
export interface RepoInfo {name: string; notes: string; addedAt: string; group?: string; mergeAll?: false; lastSyncAt?: string; lastMergeAt?: string; connection?: Connection; target?: string; context?: RepoContext}
export interface Config {version: 1; repos: string[]; target: string; workerCount?: number; cacheEnabled?: boolean; mouseEnabled?: boolean; askPushAfterMergeAll?: boolean; returnAfterMerge?: boolean; autoSelectNewBranches?: boolean; importRemoteBranches?: boolean; protectedBranches?: string[]; activeRepo?: string; metadata?: Record<string, RepoInfo>; refreshSeconds?: number; autoFetchSeconds?: number; keybindings?: Record<string, string>; customCommands?: CustomCommand[]; theme?: 'dark' | 'light' | 'contrast'; sidePanelPercent?: number; wrapDiff?: boolean; language?: Language; recentCommands?: string[]; repoFilter?: 'all' | 'attention' | 'changes' | 'errors' | `group:${string}`}
/** Ctrl+P keeps this many recently run commands at the top. */
export const recentLimit = 5;
const configHome = process.env.XDG_CONFIG_HOME || path.join(homedir(), '.config');
const preferredConfig = path.join(configHome, 'kapybara-git', 'config.json');
const legacyConfig = path.join(configHome, 'repo-fleet', 'config.json');
// Existing installations retain their repository list and adjacent log files.
export const configFile = process.env.KAPYBARA_GIT_CONFIG || process.env.REPO_FLEET_CONFIG ||
  (!existsSync(preferredConfig) && existsSync(legacyConfig) ? legacyConfig : preferredConfig);

export function parseConfig(data: unknown): Config {
  if (!data || typeof data !== 'object' || !('version' in data) || data.version !== 1 ||
      !('repos' in data) || !Array.isArray(data.repos) || !data.repos.every(p => typeof p === 'string') ||
      !('target' in data) || typeof data.target !== 'string' || !data.target) throw new Error(t('Cấu hình không hợp lệ.'));
  const result: Config = {version: 1, repos: [...new Set(data.repos)], target: data.target};
  if ('protectedBranches' in data) {
    if (!Array.isArray(data.protectedBranches) || !data.protectedBranches.every(name => typeof name === 'string' && name.trim())) throw new Error(t('Danh sách nhánh bảo vệ không hợp lệ.'));
    result.protectedBranches = protectedBranchNames(data.protectedBranches);
  }
  if ('workerCount' in data) {
    if (typeof data.workerCount !== 'number' || !Number.isInteger(data.workerCount) || data.workerCount < 1 || data.workerCount > 4) throw new Error(t('Số worker phải là số nguyên từ 1 đến 4.'));
    result.workerCount = data.workerCount;
  }
  if ('cacheEnabled' in data) {
    if (typeof data.cacheEnabled !== 'boolean') throw new Error(t('Thiết lập cache không hợp lệ.'));
    result.cacheEnabled = data.cacheEnabled;
  }
  if ('mouseEnabled' in data) {
    if (typeof data.mouseEnabled !== 'boolean') throw new Error(t('Thiết lập chuột không hợp lệ.'));
    result.mouseEnabled = data.mouseEnabled;
  }
  if ('askPushAfterMergeAll' in data) {
    if (typeof data.askPushAfterMergeAll !== 'boolean') throw new Error(t('Thiết lập hỏi push sau Merge all không hợp lệ.'));
    result.askPushAfterMergeAll = data.askPushAfterMergeAll;
  }
  if ('returnAfterMerge' in data) {
    if (typeof data.returnAfterMerge !== 'boolean') throw new Error(t('Thiết lập quay lại nhánh sau merge không hợp lệ.'));
    result.returnAfterMerge = data.returnAfterMerge;
  }
  if ('autoSelectNewBranches' in data) {
    if (typeof data.autoSelectNewBranches !== 'boolean') throw new Error(t('Thiết lập tự chọn nhánh mới không hợp lệ.'));
    result.autoSelectNewBranches = data.autoSelectNewBranches;
  }
  if ('importRemoteBranches' in data) {
    if (typeof data.importRemoteBranches !== 'boolean') throw new Error(t('Thiết lập import nhánh remote không hợp lệ.'));
    result.importRemoteBranches = data.importRemoteBranches;
  }
  if ('activeRepo' in data && typeof data.activeRepo === 'string' && result.repos.includes(data.activeRepo)) result.activeRepo = data.activeRepo;
  if ('metadata' in data) {
    if (!data.metadata || typeof data.metadata !== 'object' || Array.isArray(data.metadata)) throw new Error(t('Metadata không hợp lệ.'));
    result.metadata = {};
    for (const root of result.repos) {
      const info: unknown = (data.metadata as Record<string, unknown>)[root];
      if (info === undefined) continue;
      if (!info || typeof info !== 'object' || !('name' in info) || typeof info.name !== 'string' ||
          !('notes' in info) || typeof info.notes !== 'string' || !('addedAt' in info) || typeof info.addedAt !== 'string' ||
          !Number.isFinite(Date.parse(info.addedAt))) throw new Error(t`Thông tin repo không hợp lệ: ${root}`);
      const saved: RepoInfo = {name: info.name.slice(0, 120), notes: info.notes.slice(0, 1000), addedAt: info.addedAt};
      if ('target' in info) {
        if (typeof info.target !== 'string' || !info.target.trim()) throw new Error(t('Nhánh đích của repo không hợp lệ.'));
        saved.target = info.target;
      }
      if ('group' in info) {
        if (typeof info.group !== 'string' || !info.group.trim() || info.group.length > 40 || /[\x00-\x1f\x7f]/.test(info.group)) throw new Error(t('Nhóm repo cần 1–40 ký tự trên một dòng.'));
        saved.group = info.group.trim();
      }
      if ('mergeAll' in info) {
        if (info.mergeAll !== false) throw new Error(t('mergeAll của repo chỉ nhận false.'));
        saved.mergeAll = false;
      }
      if ('context' in info) {
        const context = info.context as RepoContext;
        if (!context || typeof context.checked !== 'boolean' || !Array.isArray(context.selected) || !context.selected.every(b => typeof b === 'string') || !Array.isArray(context.known) || !context.known.every(b => typeof b === 'string')) throw new Error(t('Ngữ cảnh repo không hợp lệ.'));
        saved.context = {checked: context.checked, selected: [...new Set(context.selected)], known: [...new Set(context.known)]};
      }
      for (const key of ['lastSyncAt', 'lastMergeAt'] as const) {
        if (key in info) {
          const value = (info as unknown as Record<string, unknown>)[key];
          if (typeof value !== 'string' || !Number.isFinite(Date.parse(value))) throw new Error(t`Thời gian ${key} không hợp lệ.`);
          saved[key] = value;
        }
      }
      if ('connection' in info) {
        const connection = info.connection as Connection | undefined;
        if (!connection || typeof connection.checkedAt !== 'string' || !Number.isFinite(Date.parse(connection.checkedAt)) ||
            !Array.isArray(connection.remotes) || !connection.remotes.every(r => r && typeof r.name === 'string' && typeof r.online === 'boolean' &&
              typeof r.latencyMs === 'number' && Number.isFinite(r.latencyMs) && (r.error === undefined || typeof r.error === 'string'))) throw new Error(t('Thông tin kết nối không hợp lệ.'));
        saved.connection = connection;
      }
      result.metadata[root] = saved;
    }
  }
  for (const [name, minimum, maximum] of [['refreshSeconds', 5, 300], ['autoFetchSeconds', 30, 3600]] as const) {
    if (name in data) {
      const value = (data as Record<string, unknown>)[name];
      if (typeof value !== 'number' || !Number.isInteger(value) || (value !== 0 && (value < minimum || value > maximum))) throw new Error(t`${name}: dùng 0 để tắt hoặc số giây ${minimum}–${maximum}.`);
      result[name] = value;
    }
  }
  if ('keybindings' in data) result.keybindings = validateBindings(data.keybindings);
  if ('repoFilter' in data) { if (typeof data.repoFilter !== 'string' || !['all', 'attention', 'changes', 'errors'].includes(data.repoFilter) && !/^group:[^\x00-\x1f\x7f]{1,40}$/.test(data.repoFilter)) throw new Error(t('Bộ lọc repo không hợp lệ.')); result.repoFilter = data.repoFilter as Config['repoFilter']; }
  // Unknown or stale IDs are dropped rather than failing the whole configuration.
  if ('recentCommands' in data) { if (!Array.isArray(data.recentCommands)) throw new Error(t('recentCommands cần là danh sách action ID.')); result.recentCommands = [...new Set(data.recentCommands.filter((id): id is string => typeof id === 'string' && actions.some(action => action.id === id)))].slice(0, recentLimit); }
  if ('customCommands' in data) result.customCommands = validateCustomCommands(data.customCommands);
  if ('theme' in data) { if (typeof data.theme !== 'string' || !['dark', 'light', 'contrast'].includes(data.theme)) throw new Error(t('Theme cần dark/light/contrast.')); result.theme = data.theme as Config['theme']; }
  if ('sidePanelPercent' in data) { if (typeof data.sidePanelPercent !== 'number' || !Number.isInteger(data.sidePanelPercent) || data.sidePanelPercent < 20 || data.sidePanelPercent > 45) throw new Error(t('Độ rộng cột trái cần 20–45%.')); result.sidePanelPercent = data.sidePanelPercent; }
  if ('language' in data) { const value = parseLanguage(data.language); if (!value || data.language !== value) throw new Error(t('Ngôn ngữ cần vi hoặc en.')); result.language = value; }
  if ('wrapDiff' in data) { if (typeof data.wrapDiff !== 'boolean') throw new Error(t('wrapDiff cần boolean.')); result.wrapDiff = data.wrapDiff; }
  return result;
}

export async function loadConfig(file = configFile): Promise<Config> {
  try {
    const data: unknown = JSON.parse(await readFile(file, 'utf8'));
    return parseConfig(data);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return {version: 1, repos: [], target: 'dev'};
    throw new Error(t`Không đọc được ${file}: ${error instanceof Error ? error.message : String(error)}`);
  }
}

export function repoInfo(config: Config, root: string): RepoInfo {
  return config.metadata?.[root] || {name: path.basename(root), notes: '', addedAt: new Date().toISOString()};
}

export function mergeTarget(config: Config, root?: string): string { return root ? config.metadata?.[root]?.target || config.target : config.target; }

export function updateRepoInfo(config: Config, root: string, changes: Partial<RepoInfo>): Config {
  if (!config.repos.includes(root)) throw new Error(t('Repo chưa được thêm vào quản lý.'));
  return {...config, metadata: {...config.metadata, [root]: {...repoInfo(config, root), ...changes}}};
}

export function updateRepoInfos(config: Config, updates: readonly {root: string; changes: Partial<RepoInfo>}[]): Config {
  if (!updates.length) return config;
  const roots = new Set(config.repos), metadata = {...config.metadata};
  for (const {root, changes} of updates) {
    if (!roots.has(root)) throw new Error(t('Repo chưa được thêm vào quản lý.'));
    metadata[root] = {...(metadata[root] || repoInfo(config, root)), ...changes};
  }
  return {...config, metadata};
}

export interface WorkspaceContext {
  checked: ReadonlySet<string>;
  selected: ReadonlyMap<string, ReadonlySet<string>>;
  known: ReadonlyMap<string, ReadonlySet<string>>;
  activeRepo?: string;
  /** Repos this session tracks; others (added by another session) keep their saved context. */
  roots?: ReadonlySet<string>;
}
export function updateWorkspaceContext(config: Config, state: WorkspaceContext): Config {
  const updates: {root: string; changes: Partial<RepoInfo>}[] = [];
  const same = (names: string[], values?: ReadonlySet<string>) => names.length === (values?.size || 0) && names.every(name => values?.has(name));
  for (const root of config.repos) {
    if (state.roots && !state.roots.has(root)) continue;
    const previous = config.metadata?.[root]?.context, selected = state.selected.get(root), known = state.known.get(root), checked = state.checked.has(root);
    if (previous && previous.checked === checked && same(previous.selected, selected) && same(previous.known, known)) continue;
    updates.push({root, changes: {context: {checked, selected: [...(selected || [])], known: [...(known || [])]}}});
  }
  const next = updateRepoInfos(config, updates), activeRepo = config.repos.includes(state.activeRepo || '') ? state.activeRepo : undefined;
  return activeRepo !== next.activeRepo ? {...next, activeRepo} : next;
}

export interface ConfigStamp {mtimeMs: number; size: number}
async function stamp(file: string): Promise<ConfigStamp | undefined> {
  try { const info = await stat(file); return {mtimeMs: info.mtimeMs, size: info.size}; } catch { return undefined; }
}
export const configStamp = stamp;
/**
 * Applies `update` to the newest saved configuration instead of this session's copy, so changes
 * written meanwhile by another session (a repo it added, its filter) survive. The file is only
 * read again when its size or modification time differs from what this session last wrote.
 */
export async function updateConfigFile(file: string, memory: Config, known: ConfigStamp | undefined, update: (current: Config) => Config): Promise<{config: Config; stamp?: ConfigStamp}> {
  let base = memory;
  const current = await stamp(file);
  if (current && (!known || current.mtimeMs !== known.mtimeMs || current.size !== known.size)) {
    try { base = await loadConfig(file); } catch { /* unreadable edit: keep this session's copy */ }
  }
  const next = update(base);
  if (next === base) return {config: base, stamp: current};
  await saveConfig(next, file);
  return {config: next, stamp: await stamp(file)};
}

export async function saveConfig(config: Config, file = configFile): Promise<void> {
  await mkdir(path.dirname(file), {recursive: true});
  const temp = `${file}.${process.pid}.tmp`;
  await writeFile(temp, `${JSON.stringify(config, null, 2)}\n`, {mode: 0o600});
  await rename(temp, file);
}

/** Discover root + two directory levels. Never follow symlinks or scan .git/node_modules. */
export async function scanRepos(input: string): Promise<string[]> {
  const found = new Set<string>();
  const queue = [{dir: path.resolve(input), depth: 0}];
  let visited = 0;
  while (queue.length && visited++ < 2000) {
    const item = queue.shift()!;
    let entries;
    try { entries = await readdir(item.dir, {withFileTypes: true}); }
    catch (error) { if (item.depth === 0) throw error; else continue; }
    if (entries.some(e => e.name === '.git')) {
      try { found.add(await repository(item.dir)); } catch { /* inaccessible/non-Git directory */ }
      continue;
    }
    if (item.depth >= 2) continue;
    for (const entry of entries) {
      if (!entry.isDirectory() || entry.name.startsWith('.') || ['node_modules', 'vendor', 'dist', 'build'].includes(entry.name)) continue;
      queue.push({dir: path.join(item.dir, entry.name), depth: item.depth + 1});
    }
  }
  return [...found].sort();
}

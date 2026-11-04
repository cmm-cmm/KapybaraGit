import {mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import path from 'node:path';
import type {RepoStatus} from './git.ts';

export const cachePath = (configFile: string): string => `${configFile}.cache.json`;
const maxAge = 24 * 60 * 60 * 1000;

/** Cached snapshots are for initial display only. All Git writes use fresh reads. */
export async function loadStatusCache(file: string, roots: string[], now = Date.now()): Promise<Map<string, RepoStatus>> {
  const snapshots = new Map<string, RepoStatus>();
  try {
    const data = JSON.parse(await readFile(cachePath(file), 'utf8'));
    if (data?.version !== 1 || !data.repos || typeof data.repos !== 'object') return snapshots;
    for (const root of roots) {
      const entry = data.repos[root], status = entry?.status as RepoStatus | undefined;
      const age = now - Date.parse(entry?.savedAt);
      if (!Number.isFinite(age) || age < 0 || age > maxAge || !status || status.path !== root || typeof status.branch !== 'string' ||
          !Number.isInteger(status.dirty) || status.dirty < 0 || typeof status.operation !== 'string' || !Array.isArray(status.remotes) || !status.remotes.every(r => typeof r === 'string') ||
          !Array.isArray(status.branches) || !status.branches.every(b => b && typeof b.name === 'string' && typeof b.sha === 'string' && typeof b.current === 'boolean' &&
            typeof b.upstream === 'string' && Number.isFinite(b.ahead) && Number.isFinite(b.behind))) continue;
      snapshots.set(root, status);
    }
  } catch { /* A missing or corrupt cache must not prevent startup. */ }
  return snapshots;
}

export async function saveStatusCache(file: string, snapshots: Map<string, RepoStatus>, roots: string[]): Promise<void> {
  const savedAt = new Date().toISOString();
  const data = {version: 1, repos: Object.fromEntries(roots.flatMap(root => snapshots.has(root) ? [[root, {savedAt, status: snapshots.get(root)}]] : []))};
  const destination = cachePath(file), temporary = `${destination}.${process.pid}.tmp`;
  await mkdir(path.dirname(destination), {recursive: true});
  await writeFile(temporary, JSON.stringify(data) + '\n', {mode: 0o600});
  await rename(temporary, destination);
}

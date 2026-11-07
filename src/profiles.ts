import {mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import path from 'node:path';
import {parseConfig} from './store.ts';
import type {Config} from './store.ts';
import {t} from './i18n.ts';

export interface WorkspaceBundle {format: 'kapygit.workspace'; version: 1; config: Config}
export function bundle(config: Config): WorkspaceBundle {
  const copy = parseConfig(JSON.parse(JSON.stringify(config)));
  for (const info of Object.values(copy.metadata || {})) delete info.connection;
  return {format: 'kapygit.workspace', version: 1, config: copy};
}
export function readBundle(value: unknown): Config {
  if (!value || typeof value !== 'object' || !('format' in value) || value.format !== 'kapygit.workspace' || !('version' in value) || value.version !== 1 || !('config' in value)) throw new Error(t('Không phải cấu hình workspace kapygit phiên bản 1.'));
  return parseConfig(value.config);
}
const writes = new Map<string, Promise<void>>();
async function atomic(file: string, value: () => unknown | Promise<unknown>) {
  const key = path.resolve(file), previous = writes.get(key) || Promise.resolve();
  const pending = previous.catch(() => {}).then(async () => {
    const contents = await value();
    await mkdir(path.dirname(key), {recursive: true, mode: 0o700});
    const temporary = key + '.tmp-' + process.pid;
    await writeFile(temporary, JSON.stringify(contents, null, 2) + '\n', {mode: 0o600});
    await rename(temporary, key);
  });
  writes.set(key, pending);
  try { await pending; } finally { if (writes.get(key) === pending) writes.delete(key); }
}
export async function exportWorkspace(file: string, config: Config): Promise<void> { const value = bundle(config); await atomic(file, () => value); }
export async function importWorkspace(file: string): Promise<Config> { return readBundle(JSON.parse(await readFile(file, 'utf8'))); }
export async function listPresets(file: string): Promise<Record<string, WorkspaceBundle>> {
  let value: unknown;
  try { value = JSON.parse(await readFile(file + '.presets.json', 'utf8')); }
  catch (error) { if ((error as NodeJS.ErrnoException).code === 'ENOENT') return {}; throw error; }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error(t('Tệp preset không hợp lệ.'));
  const presets: Record<string, WorkspaceBundle> = Object.create(null) as Record<string, WorkspaceBundle>;
  for (const [name, item] of Object.entries(value)) presets[name] = bundle(readBundle(item));
  return presets;
}
export async function savePreset(file: string, name: string, config: Config): Promise<void> {
  name = name.trim();
  if (!name || name.length > 80 || /[\x00-\x1f]/.test(name)) throw new Error(t('Tên preset cần 1–80 ký tự.'));
  const value = bundle(config);
  await atomic(file + '.presets.json', async () => { const presets = await listPresets(file); presets[name] = value; return presets; });
}

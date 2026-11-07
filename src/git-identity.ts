import {git, GitError, repository} from './git.ts';
import {t} from './i18n.ts';

export type IdentityScope = 'global' | 'local';
export type IdentityKey = 'user.name' | 'user.email';
export interface ConfigValue {value: string; origin: string}
export interface IdentityValues {name: ConfigValue; email: ConfigValue}
export interface GitIdentity {root?: string; global: IdentityValues; local?: IdentityValues; effective?: IdentityValues; localError?: string}

async function readValue(cwd: string, scope: IdentityScope | 'effective', key: IdentityKey): Promise<ConfigValue> {
  try {
    const output = await git(cwd, ['config', ...(scope === 'effective' ? [] : [`--${scope}`]), '--includes', '--null', '--show-origin', '--get', key]);
    const separator = output.indexOf('\0');
    return separator >= 0 ? {origin: output.slice(0, separator), value: output.slice(separator + 1).replace(/\0$/, '')} : {origin: '', value: output};
  } catch (error) {
    if (error instanceof GitError && error.exitCode === 1) return {value: '', origin: ''};
    throw error;
  }
}
async function readValues(cwd: string, scope: IdentityScope | 'effective'): Promise<IdentityValues> {
  const [name, email] = await Promise.all([readValue(cwd, scope, 'user.name'), readValue(cwd, scope, 'user.email')]);
  return {name, email};
}

export async function readIdentity(root?: string): Promise<GitIdentity> {
  let validRoot: string | undefined, localError: string | undefined;
  if (root) {
    try { validRoot = await repository(root); }
    catch { localError = t('Repo không truy cập được. Chọn repo hợp lệ để sửa cấu hình local.'); }
  }
  const cwd = validRoot || process.cwd();
  const global = await readValues(cwd, 'global');
  if (!validRoot) return {root, global, ...(localError ? {localError} : {})};
  const [local, effective] = await Promise.all([readValues(validRoot, 'local'), readValues(validRoot, 'effective')]);
  return {root: validRoot, global, local, effective};
}

export function validateIdentity(key: IdentityKey, input: string): string {
  if (!['user.name', 'user.email'].includes(key)) throw new Error(t('Chỉ hỗ trợ user.name và user.email.'));
  if (/[\x00-\x1f\x7f<>]/.test(input)) throw new Error(t('Không dùng ký tự điều khiển hoặc dấu < > trong danh tính Git.'));
  const value = input.trim();
  if (!value) throw new Error(t`${key} không được để trống.`);
  if (key === 'user.name' && value.length > 120) throw new Error(t('Tên tác giả tối đa 120 ký tự.'));
  if (key === 'user.email' && (value.length > 254 || !/^[^\s@]+@[^\s@]+$/.test(value))) throw new Error(t('Email không hợp lệ. Ví dụ: you@example.com'));
  return value;
}

export async function writeIdentity(scope: IdentityScope, key: IdentityKey, input: string, root?: string): Promise<GitIdentity> {
  if (!['global', 'local'].includes(scope)) throw new Error(t('Phạm vi cấu hình Git không hợp lệ.'));
  const value = validateIdentity(key, input);
  if (scope === 'local' && !root) throw new Error(t('Chọn repo trước khi sửa cấu hình local.'));
  const cwd = scope === 'local' ? await repository(root!) : root ? await repository(root).catch(() => process.cwd()) : process.cwd();
  // One explicit field per operation: Git's own config lock protects the write.
  await git(cwd, ['config', `--${scope}`, '--replace-all', '--', key, value]);
  return readIdentity(root);
}

export async function inheritGlobalIdentity(root: string): Promise<GitIdentity> {
  const cwd = await repository(root);
  for (const key of ['user.name', 'user.email']) {
    try { await git(cwd, ['config', '--local', '--unset-all', key]); }
    catch (error) { if (!(error instanceof GitError && error.exitCode === 5)) throw error; }
  }
  return readIdentity(root);
}

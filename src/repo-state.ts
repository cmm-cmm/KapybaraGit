// What the Workspace list shows about each repository: attention, filters and display names.
import path from 'node:path';
import type {RepoStatus} from './git.ts';
import {t} from './i18n.ts';

export type RepoFilter = 'all' | 'attention' | 'changes' | 'errors';
export const repoFilters: readonly RepoFilter[] = ['all', 'attention', 'changes', 'errors'];
/** Everything the list knows about one repo: its last status read, a failed read, and an offline remote. */
export interface RepoSignals {snapshot?: RepoStatus; failed: boolean; offline: boolean}

/** Uncommitted changes, ahead/behind, a Git operation in progress, an error or an offline remote. */
export function needsAttention({snapshot, failed, offline}: RepoSignals): boolean {
  return failed || offline || !!snapshot?.dirty || !!snapshot?.operation || !!snapshot?.branches.some(branch => branch.ahead || branch.behind);
}
export function matchesFilter(filter: RepoFilter, signals: RepoSignals): boolean {
  if (filter === 'attention') return needsAttention(signals);
  if (filter === 'changes') return !!signals.snapshot?.dirty;
  if (filter === 'errors') return signals.failed || signals.offline || !!signals.snapshot?.operation;
  return true;
}
export function repoFilterLabel(filter: RepoFilter): string {
  return {all: t('tất cả'), attention: t('cần chú ý'), changes: t('có thay đổi'), errors: t('lỗi / offline')}[filter];
}
/** Display names are one line of at most 120 characters; an empty name goes back to the folder name. */
export function displayName(root: string, value: string): string {
  return value.replace(/[\u0000-\u001f\u007f]+/g, ' ').trim().slice(0, 120).trim() || path.basename(root);
}
